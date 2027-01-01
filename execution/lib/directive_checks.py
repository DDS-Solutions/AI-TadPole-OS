"""
@docs ARCHITECTURE:Infrastructure:Execution

### AI Context Alignment
- **Subsystem**: Infrastructure Automation / directive_checks
- **Primary Entrypoints**: `build_repo_context`, `audit_directive_file`, `check_cross_file_duplicates`

### ⚠️ Non-Negotiables
- `[Structural]` Read-only static contract analysis matching `server-rs/src/agent/workflows.rs`.

### 🔍 Debugging & Observability
- **Local Errors**: none
- **Telemetry Targets**: none declared
"""

from __future__ import annotations

import json
import os
import re
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

from lib.parity_router import normalize_path, scan_router

GOVERNANCE_DOCS = frozenset({
    "IDENTITY.md",
    "LONG_TERM_MEMORY.md",
    "FAULT_REGISTRY.md",
    "GEMINI.md",
    "documentation_policy.md",
})

WORKFLOW_NAME_RE = re.compile(r"^[A-Za-z0-9_-]+$")
BACKTICK_RE = re.compile(r"`([^`\r\n]+)`")
MD_LINK_RE = re.compile(r"\[[^\]]+\]\(([^)\s]+)\)")
NPM_RUN_RE = re.compile(r"\bnpm run ([a-zA-Z0-9:_-]+)")
SKILL_REF_RE = re.compile(r"@\[skills/([a-zA-Z0-9_-]+)\]")
API_ROUTE_RE = re.compile(r"\b(?:GET|POST|PUT|PATCH|DELETE)\s+(/(?:api|v1|a2a)/[A-Za-z0-9_/:{}-]+)")
SEC_ID_RE = re.compile(r"\b(SEC-\d{2})\b")
WIN_ABS_PATH_RE = re.compile(r"[A-Za-z]:\\{1,2}(?:TadpoleOS-Dev|[A-Za-z0-9_.-]+\\{1,2})")
VERSION_REF_RE = re.compile(r"IDENTITY\.md(?:\s+Sync:|\s+)?\s*v(\d+\.\d+\.\d+)")

PATH_PREFIXES = (
    "server-rs/",
    "src/",
    "execution/",
    "scripts/",
    "docs/",
    "clients/",
    "apps/",
    "directives/",
    "data/",
    "tools/",
    "tests/",
)

EPHEMERAL_PREFIXES = (
    "data/workspaces/",
    "data/business/",
    "data/swarm/",
    "data/tadpole.db",
    "reports/",
    ".tmp/",
)

DRIFTED_SYMBOLS = {
    "playwright_navigate": "Not in BUILTIN_TOOLS (requires external Playwright MCP)",
    "playwright_extract_text": "Not in BUILTIN_TOOLS (requires external Playwright MCP)",
    "playwright_screenshot": "Not in BUILTIN_TOOLS (requires external Playwright MCP)",
    "view_file": "Not a Rust runner tool (runner uses `read_file`)",
    "read_url_content": "Not in BUILTIN_TOOLS (runner uses `fetch_url`)",
    "health_watchdog": "Symbol does not exist in server-rs",
    "identity_anonymization": "Symbol does not exist in server-rs",
    "security:new": "Event tag does not exist in server-rs",
    "is_allowed_origin": "Symbol does not exist in server-rs",
    "tadpole-os-templates": "Repository/template artifact not found in workspace",
    "/anneal": "No `/anneal` runtime command exists",
}

BUSINESS_RISK_RE = re.compile(
    r"\b(?:ERP|QuickBooks|NetSuite|SAP|payment gateway|billing dashboard|"
    r"client contract|litigation|GDPR|HIPAA|email marketing|Twitter/X|LinkedIn|"
    r"Resource Credit|customer outreach|newsletter|Compliance_Filing)\b",
    re.IGNORECASE,
)

PLANE2_GUARD_RE = re.compile(
    r"(?:Plane 2|SMB-Digital-Twin|FR-11|synthetic inputs|stop at preview)",
    re.IGNORECASE,
)

HITL_GUARD_RE = re.compile(
    r"(?:Oversight Gate|human approval|human-in-the-loop|HITL|attorney review|manual approval)",
    re.IGNORECASE,
)


@dataclass
class Finding:
    severity: str
    category: str
    message: str
    line: int | None = None

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {
            "severity": self.severity,
            "category": self.category,
            "message": self.message,
        }
        if self.line is not None:
            out["line"] = self.line
        return out


@dataclass
class RepoContext:
    root: Path
    version: str
    npm_scripts: set[str] = field(default_factory=set)
    skills: set[str] = field(default_factory=set)
    builtin_tools: set[str] = field(default_factory=set)
    live_routes: set[str] = field(default_factory=set)
    security_ids: dict[str, str] = field(default_factory=dict)
    legacy_workflows: set[str] = field(default_factory=set)
    agent_workflow_refs: dict[str, list[str]] = field(default_factory=dict)
    registry_filters_governance: bool = False
    parser_tracks_fences: bool = False


def _load_builtin_tools(root: Path) -> set[str]:
    registry_path = root / "server-rs" / "src" / "agent" / "runner" / "tools" / "registry.rs"
    if not registry_path.exists():
        return set()
    text = registry_path.read_text(encoding="utf-8", errors="ignore")
    match = re.search(r"BUILTIN_TOOLS:\s*&\[&str\]\s*=\s*&\[(.*?)\];", text, re.DOTALL)
    if not match:
        return set()
    return set(re.findall(r'"([a-zA-Z0-9_]+)"', match.group(1)))


def _load_security_ids(root: Path) -> dict[str, str]:
    reg_path = root / "docs" / "SECURITY_REGISTRY.json"
    if not reg_path.exists():
        return {}
    data = json.loads(reg_path.read_text(encoding="utf-8"))
    entries = data.get("policies", data) if isinstance(data, dict) else {}
    if isinstance(entries, list):
        return {
            str(item.get("id", "")): str(item.get("name", item.get("title", "")))
            for item in entries
            if isinstance(item, dict) and item.get("id")
        }
    if isinstance(entries, dict):
        return {
            str(k): str(v.get("name", v.get("title", ""))) if isinstance(v, dict) else str(v)
            for k, v in entries.items()
            if str(k).startswith("SEC-")
        }
    return {}


def _load_agent_workflow_refs(root: Path) -> dict[str, list[str]]:
    refs: dict[str, list[str]] = {}
    for rel in ("server-rs/data/agents.json", "data/agents.json"):
        path = root / rel
        if not path.exists():
            continue
        try:
            agents = json.loads(path.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            continue
        if not isinstance(agents, list):
            continue
        for agent in agents:
            if not isinstance(agent, dict):
                continue
            workflows = agent.get("workflows") or (agent.get("capabilities") or {}).get("workflows") or []
            for wf in workflows:
                refs.setdefault(str(wf), []).append(rel)
    return refs


def build_repo_context(root: Path) -> RepoContext:
    version_data = json.loads((root / "version.json").read_text(encoding="utf-8"))
    pkg_data = json.loads((root / "package.json").read_text(encoding="utf-8"))
    skills_dir = root / ".agent" / "skills"
    skills = {p.parent.name for p in skills_dir.glob("*/SKILL.md")} if skills_dir.exists() else set()
    routes = {
        normalize_path(r["path"])
        for r in scan_router(root / "server-rs" / "src" / "router.rs")
        if isinstance(r, dict) and "path" in r
    }
    legacy_dir = root / "data" / "workflows"
    legacy_workflows = {p.name for p in legacy_dir.glob("*.md")} if legacy_dir.exists() else set()
    sources_rs = root / "server-rs" / "src" / "agent" / "script_skills" / "sources.rs"
    workflows_rs = root / "server-rs" / "src" / "agent" / "workflows.rs"
    filters_gov = sources_rs.exists() and "is_governance_directive_stem" in sources_rs.read_text(encoding="utf-8", errors="ignore")
    tracks_fences = workflows_rs.exists() and "in_code_fence" in workflows_rs.read_text(encoding="utf-8", errors="ignore")
    return RepoContext(
        root=root,
        version=str(version_data.get("version", "")),
        npm_scripts=set((pkg_data.get("scripts") or {}).keys()),
        skills=skills,
        builtin_tools=_load_builtin_tools(root),
        live_routes=routes,
        security_ids=_load_security_ids(root),
        legacy_workflows=legacy_workflows,
        agent_workflow_refs=_load_agent_workflow_refs(root),
        registry_filters_governance=filters_gov,
        parser_tracks_fences=tracks_fences,
    )


def _exact_case_exists(base: Path, rel_str: str) -> bool:
    candidate = (base / rel_str).resolve()
    if not candidate.exists():
        return False
    cur = base.resolve()
    for part in Path(rel_str).parts:
        if part in ("", "."):
            continue
        if part == "..":
            cur = cur.parent
            continue
        try:
            entries = set(os.listdir(cur))
        except OSError:
            return False
        if part not in entries:
            return False
        cur = cur / part
    return True


def _parse_fences_and_steps(lines: list[str]) -> tuple[int, int, int | None, int]:
    in_fence = False
    open_fence_line: int | None = None
    total_steps = 0
    fenced_steps = 0
    for idx, line in enumerate(lines, start=1):
        stripped = line.strip()
        if stripped.startswith("```"):
            in_fence = not in_fence
            open_fence_line = idx if in_fence else None
            continue
        if stripped.startswith("## ") or stripped.startswith("### "):
            total_steps += 1
            if in_fence:
                fenced_steps += 1
    return total_steps, fenced_steps, open_fence_line, len(lines)


def check_parser_and_naming(rel_path: str, content: str, ctx: RepoContext) -> tuple[list[Finding], dict[str, Any]]:
    findings: list[Finding] = []
    p = Path(rel_path)
    is_top_level = p.parent == Path("directives")
    stem = p.stem
    lines = content.splitlines()
    total_steps, fenced_steps, open_fence_line, line_count = _parse_fences_and_steps(lines)
    valid_name = bool(WORKFLOW_NAME_RE.match(stem))

    if is_top_level and not valid_name:
        findings.append(Finding("CRITICAL", "parser_name", f"Filename stem '{stem}' fails workflows.rs validate_workflow_name (spaces/disallowed chars)."))
    if is_top_level and p.name in GOVERNANCE_DOCS and not ctx.registry_filters_governance:
        findings.append(Finding("HIGH", "registry_leakage", f"Governance doc '{p.name}' lives in directives/ root and is exposed as an editable workflow in GET /v1/skills."))
    if is_top_level and total_steps == 0:
        sev = "HIGH" if p.name in GOVERNANCE_DOCS else "CRITICAL"
        findings.append(Finding(sev, "parser_steps", "0 '##'/'###' headings found; parse_workflow_markdown returns 400 BadRequest."))
    if open_fence_line is not None:
        findings.append(Finding("CRITICAL", "unclosed_fence", f"Unclosed fenced code block opened at line {open_fence_line}; {fenced_steps} template headings leak as live workflow steps.", line=open_fence_line))
    elif fenced_steps > 0 and not ctx.parser_tracks_fences:
        findings.append(Finding("MEDIUM", "fenced_heading", f"{fenced_steps} heading(s) inside fenced code blocks are parsed as workflow steps by workflows.rs."))
    if content.lstrip().startswith("---\nexecution_contract:"):
        findings.append(Finding("MEDIUM", "unused_contract", "YAML `execution_contract` frontmatter has zero runtime consumers.", line=1))
    win_line = next((i for i, ln in enumerate(lines, 1) if WIN_ABS_PATH_RE.search(ln)), None)
    if win_line is not None:
        findings.append(Finding("HIGH", "hardcoded_path", "Hardcoded Windows absolute path violates workspace-relative rule.", line=win_line))
    if is_top_level and p.name in ctx.legacy_workflows and not valid_name:
        findings.append(Finding("HIGH", "legacy_reseed", f"Legacy copy exists in data/workflows/{p.name}; seed.rs will auto-reseed it on startup."))

    meta = {
        "top_level": is_top_level,
        "governance_doc": p.name in GOVERNANCE_DOCS,
        "valid_workflow_name": is_top_level and valid_name,
        "parsed_steps": total_steps,
        "fenced_steps": fenced_steps,
        "line_count": line_count,
    }
    return findings, meta


def _check_factual_drift_line(line: str, idx: int, ctx: RepoContext, findings: list[Finding]) -> None:
    pattern = r"(?:(?:no|not present).*(?:sovereign_audit\.py|awaken\.py)|(?:sovereign_audit\.py|awaken\.py).*(?:not present|does not exist))"
    if re.search(pattern, line, re.IGNORECASE):
        for script_name in sorted(set(re.findall(r"(sovereign_audit\.py|awaken\.py)", line))):
            if (ctx.root / "execution" / script_name).exists():
                findings.append(Finding("HIGH", "factual_drift", f"Claims `{script_name}` is absent, but `execution/{script_name}` exists on disk.", line=idx))
    if "validation_gates.py" in line and "execution/orchestration/validation_gates.py" not in line:
        findings.append(Finding("HIGH", "missing_path_prefix", "`validation_gates.py` invoked without `execution/orchestration/` path prefix.", line=idx))


def check_headers_and_sync(rel_path: str, content: str, ctx: RepoContext) -> list[Finding]:
    findings: list[Finding] = []
    stem = Path(rel_path).stem
    lines = content.splitlines()
    if "AI Context & Knowledge Heritage" not in content[:800]:
        findings.append(Finding("MEDIUM", "missing_header", "Missing standard `AI Context & Knowledge Heritage` header."))
    for idx, line in enumerate(lines[:20], start=1):
        if "[MISMATCH]" in line:
            findings.append(Finding("HIGH", "header_mismatch", "Observability header contains literal `[MISMATCH]` tag.", line=idx))
        tag_match = re.search(r"parity_guard\.py`\s*\(`\[([^\]]+)\]`\)", line)
        if tag_match and tag_match.group(1) not in (stem, "MISMATCH"):
            findings.append(Finding("LOW", "tag_drift", f"Observability tag `[{tag_match.group(1)}]` does not match filename stem `{stem}`.", line=idx))
    for idx, line in enumerate(lines, start=1):
        for ver in VERSION_REF_RE.findall(line):
            if ctx.version and ver != ctx.version:
                findings.append(Finding("HIGH", "version_drift", f"References IDENTITY.md v{ver} but version.json is {ctx.version}.", line=idx))
        _check_factual_drift_line(line, idx, ctx, findings)
    return findings


def _check_backtick_token(token: str, line_no: int, ctx: RepoContext, findings: list[Finding]) -> None:
    if token in DRIFTED_SYMBOLS:
        findings.append(Finding("HIGH", "drifted_symbol", f"`{token}`: {DRIFTED_SYMBOLS[token]}.", line=line_no))
        return
    if any(ch in token for ch in ("<", ">", "[", "]", "{", "}", "*", " ", "...")):
        return
    if not token.startswith(PATH_PREFIXES):
        return
    if token.startswith(EPHEMERAL_PREFIXES):
        return
    target = ctx.root / token.rstrip("/")
    if not target.exists():
        findings.append(Finding("HIGH", "missing_path", f"Referenced path `{token}` does not exist in repository.", line=line_no))


def _route_matches_live(route: str, live_routes: set[str]) -> bool:
    norm = normalize_path(route)
    if norm in live_routes:
        return True
    parts = norm.strip("/").split("/")
    for live in live_routes:
        live_parts = live.strip("/").split("/")
        if len(parts) != len(live_parts):
            continue
        if all(lp == "{PARAM}" or lp == p for p, lp in zip(parts, live_parts)):
            return True
    return False


def check_codebase_references(rel_path: str, content: str, ctx: RepoContext) -> list[Finding]:
    findings: list[Finding] = []
    file_dir = (ctx.root / rel_path).parent
    for idx, line in enumerate(content.splitlines(), start=1):
        for token in BACKTICK_RE.findall(line):
            _check_backtick_token(token.strip(), idx, ctx, findings)
        for link in MD_LINK_RE.findall(line):
            if link.startswith(("http://", "https://", "#", "mailto:")):
                continue
            target_part = link.split("#", 1)[0]
            if not target_part or any(c in target_part for c in ("<", ">", "[", "]")):
                continue
            if not (file_dir / target_part).exists():
                findings.append(Finding("HIGH", "broken_link", f"Markdown link `{link}` target does not exist.", line=idx))
            elif not _exact_case_exists(file_dir, target_part):
                findings.append(Finding("MEDIUM", "case_mismatch", f"Markdown link `{link}` has case mismatch on disk (breaks on Linux/macOS).", line=idx))
        for script in NPM_RUN_RE.findall(line):
            if script not in ctx.npm_scripts:
                findings.append(Finding("HIGH", "missing_npm_script", f"`npm run {script}` is not defined in package.json.", line=idx))
        for skill in SKILL_REF_RE.findall(line):
            if skill not in ctx.skills:
                findings.append(Finding("HIGH", "missing_skill", f"Skill `@[skills/{skill}]` not found under .agent/skills/.", line=idx))
        for route in API_ROUTE_RE.findall(line):
            norm = normalize_path(route)
            if not _route_matches_live(route, ctx.live_routes):
                findings.append(Finding("HIGH", "missing_route", f"API endpoint `{route}` (normalized `{norm}`) not found in server-rs router.", line=idx))
        for sec_id in SEC_ID_RE.findall(line):
            if ctx.security_ids and sec_id not in ctx.security_ids:
                findings.append(Finding("HIGH", "unknown_sec_id", f"Security ID `{sec_id}` not found in docs/SECURITY_REGISTRY.json.", line=idx))
            elif sec_id == "SEC-03" and "canonicalize" in line.lower():
                findings.append(Finding("HIGH", "wrong_sec_id", "`SEC-03` cited for filesystem canonicalization (SEC-03 is CSWSH origin whitelist; filesystem sandbox is SEC-04).", line=idx))
    return findings


def check_plane2_and_safety(rel_path: str, content: str) -> list[Finding]:
    findings: list[Finding] = []
    if Path(rel_path).name in GOVERNANCE_DOCS:
        return findings
    if not BUSINESS_RISK_RE.search(content):
        return findings
    has_plane2 = bool(PLANE2_GUARD_RE.search(content))
    has_hitl = bool(HITL_GUARD_RE.search(content))
    if not has_plane2 and not has_hitl:
        findings.append(Finding(
            "HIGH",
            "plane2_unguarded",
            "Business/external-action directive lacks both Plane 2 (FR-11/preview-only) and HITL Oversight Gate guardrails.",
        ))
    elif not has_plane2:
        findings.append(Finding(
            "MEDIUM",
            "plane2_missing_boundary",
            "Business/external-action directive has HITL language but lacks explicit Plane 2 / FR-11 preview-only boundary.",
        ))
    return findings


def check_cross_file_duplicates(files: list[Path], ctx: RepoContext) -> list[dict[str, Any]]:
    by_norm: dict[str, list[str]] = {}
    issues: list[dict[str, Any]] = []
    for f in files:
        rel = f.relative_to(ctx.root).as_posix()
        norm = re.sub(r"[\s_-]+", "", f.stem.lower())
        by_norm.setdefault(norm, []).append(rel)
    for norm, paths in sorted(by_norm.items()):
        if len(paths) > 1:
            issues.append({
                "severity": "CRITICAL",
                "category": "duplicate_directive",
                "normalized_key": norm,
                "files": sorted(paths),
                "message": f"Duplicate directive stems collide after normalization: {', '.join(sorted(paths))}",
            })
    for wf_name, sources in sorted(ctx.agent_workflow_refs.items()):
        if not WORKFLOW_NAME_RE.match(wf_name):
            issues.append({
                "severity": "CRITICAL",
                "category": "agent_broken_workflow_ref",
                "workflow_name": wf_name,
                "files": sorted(set(sources)),
                "message": f"Seeded agent references invalid workflow name '{wf_name}' (fails validate_workflow_name).",
            })
    return issues


def audit_directive_file(file_path: Path, ctx: RepoContext) -> dict[str, Any]:
    rel = file_path.relative_to(ctx.root).as_posix()
    content = file_path.read_text(encoding="utf-8", errors="replace")
    findings, meta = check_parser_and_naming(rel, content, ctx)
    findings.extend(check_headers_and_sync(rel, content, ctx))
    findings.extend(check_codebase_references(rel, content, ctx))
    findings.extend(check_plane2_and_safety(rel, content))
    severities = {f.severity for f in findings}
    status = "FAIL" if (severities & {"CRITICAL", "HIGH"}) else ("WARN" if findings else "PASS")
    return {
        "path": rel,
        "status": status,
        "meta": meta,
        "findings": [f.to_dict() for f in findings],
    }
