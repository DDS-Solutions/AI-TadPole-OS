"""
@docs ARCHITECTURE:Infrastructure:Execution

### AI Context Alignment
- **Subsystem**: Infrastructure Automation / skill_checks
- **Primary Entrypoints**: `build_skill_repo_context`, `audit_skill_dir`, `check_global_skill_issues`

### ⚠️ Non-Negotiables
- `[Structural]` Read-only Tier 1 static, L1/L2/L3, script, and codebase-alignment audit for `.agent/skills/`.

### 🔍 Debugging & Observability
- **Local Errors**: none
- **Telemetry Targets**: none declared
"""

from __future__ import annotations

import ast
import json
import os
import re
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any

import yaml

from lib.parity_router import normalize_path, scan_router

KEBAB_RE = re.compile(r"^[a-z0-9]+(?:-[a-z0-9]+)*$")
VALID_PRIORITIES = frozenset({"CRITICAL", "HIGH", "MEDIUM", "LOW"})
ADG_V1_WITNESS_RE = re.compile(r"^\s*(?:[-*]|//)?\s*\*{0,2}Witness Tests\*{0,2}\s*:", re.MULTILINE)
WIN_ABS_PATH_RE = re.compile(r"[A-Za-z]:\\{1,2}(?:TadpoleOS-Dev|[A-Za-z0-9_.-]+\\{1,2})")
BACKTICK_RE = re.compile(r"`([^`\r\n]+)`")
MD_LINK_RE = re.compile(r"\[[^\]]+\]\(([^)\s]+)\)")
ROUTE_REF_RE = re.compile(r"(?:`|\b(?:GET|POST|PUT|PATCH|DELETE)\s+)(/(?:v1|a2a)/[A-Za-z0-9_/:{}-]+|/health/readiness)")
SEC_ID_RE = re.compile(r"\b(SEC-\d{2})\b")

CHECKED_PATH_PREFIXES = (
    "server-rs/src/",
    "src/types/",
    "src/stores/",
    "src/routes/",
    "src/components/",
    "src/pages/",
    "execution/",
    "docs/adr/",
    "docs/API.md",
    ".agent/memory/",
    "CONTEXT.md",
)

PLANE2_SKILLS = frozenset({"digital-twin-voice", "smb-data-ingestion"})
PLANE2_LEAK_RE = re.compile(
    r"(?:10-50 historical emails|PARAMETERIZED INSERT INTO SQLITE|BEGIN TRANSACTION|"
    r"Prior to ingesting customer emails|Ingesting business records and CRM exports|"
    r"prior to storage)",
    re.IGNORECASE,
)


@dataclass
class SkillFinding:
    severity: str
    category: str
    message: str
    file: str
    line: int | None = None

    def to_dict(self) -> dict[str, Any]:
        out: dict[str, Any] = {
            "severity": self.severity,
            "category": self.category,
            "file": self.file,
            "message": self.message,
        }
        if self.line is not None:
            out["line"] = self.line
        return out


@dataclass
class SkillRepoContext:
    root: Path
    live_routes: set[str] = field(default_factory=set)
    security_ids: set[str] = field(default_factory=set)
    skill_dirs: set[str] = field(default_factory=set)
    codec_strict_frontmatter: bool = False


def _load_security_ids(root: Path) -> set[str]:
    reg_path = root / "docs" / "SECURITY_REGISTRY.json"
    if not reg_path.exists():
        return set()
    data = json.loads(reg_path.read_text(encoding="utf-8"))
    entries = data.get("policies", data) if isinstance(data, dict) else {}
    if isinstance(entries, dict):
        return {str(k) for k in entries if str(k).startswith("SEC-")}
    return set()


def build_skill_repo_context(root: Path) -> SkillRepoContext:
    routes = {
        normalize_path(r["path"])
        for r in scan_router(root / "server-rs" / "src" / "router.rs")
        if isinstance(r, dict) and "path" in r
    }
    routes.add("/health")
    skills_root = root / ".agent" / "skills"
    skill_dirs = {p.name for p in skills_root.iterdir() if p.is_dir()} if skills_root.exists() else set()
    codec_path = root / "server-rs" / "src" / "agent" / "script_skills" / "codec.rs"
    codec_text = codec_path.read_text(encoding="utf-8", errors="ignore") if codec_path.exists() else ""
    strict_fm = "starts_with(\"---\")" in codec_text or "strip_prefix(\"---\")" in codec_text
    return SkillRepoContext(
        root=root,
        live_routes=routes,
        security_ids=_load_security_ids(root),
        skill_dirs=skill_dirs,
        codec_strict_frontmatter=strict_fm,
    )


def _route_matches(route: str, live_routes: set[str]) -> bool:
    norm = normalize_path(route)
    if norm in live_routes:
        return True
    parts = norm.strip("/").split("/")
    for live in live_routes:
        lp = live.strip("/").split("/")
        if len(parts) == len(lp) and all(b == "{PARAM}" or b == a for a, b in zip(parts, lp)):
            return True
    return False


def _extract_frontmatter(content: str) -> tuple[dict[str, Any] | None, str, str | None]:
    stripped = content.lstrip("\ufeff")
    if not stripped.startswith("---\n") and not stripped.startswith("---\r\n"):
        return None, content, "SKILL.md does not begin with leading YAML frontmatter (`---`)."
    parts = re.split(r"^---\s*$", stripped, maxsplit=2, flags=re.MULTILINE)
    if len(parts) < 3:
        return None, content, "Unclosed YAML frontmatter block."
    try:
        meta = yaml.safe_load(parts[1]) or {}
    except yaml.YAMLError as exc:
        return None, parts[2], f"Invalid YAML frontmatter: {exc}"
    if not isinstance(meta, dict):
        return None, parts[2], "YAML frontmatter must deserialize to a mapping."
    return meta, parts[2], None


def _check_frontmatter(skill_name: str, rel: str, content: str) -> tuple[list[SkillFinding], dict[str, Any]]:
    findings: list[SkillFinding] = []
    meta, body, err = _extract_frontmatter(content)
    words = len(body.split())
    if err or meta is None:
        findings.append(SkillFinding("CRITICAL", "frontmatter", err or "Missing frontmatter", rel, 1))
        return findings, {"words": words, "name": None}

    name = str(meta.get("name", "")).strip()
    desc = str(meta.get("description", "")).strip()
    priority = str(meta.get("priority", "")).strip()
    if not name or not KEBAB_RE.match(name) or len(name) > 64:
        findings.append(SkillFinding("CRITICAL", "l1_name", f"Invalid L1 name '{name}' (must be kebab-case <=64 chars).", rel, 2))
    elif name != skill_name:
        findings.append(SkillFinding("HIGH", "name_dir_mismatch", f"Frontmatter name '{name}' does not match directory '{skill_name}'.", rel, 2))
    if not desc or len(desc) > 1024:
        findings.append(SkillFinding("HIGH", "l1_description", f"Description missing or exceeds 1024 chars ({len(desc)}).", rel, 3))
    if words > 5000:
        findings.append(SkillFinding("HIGH", "l2_word_budget", f"L2 body exceeds 5,000-word budget ({words} words).", rel))
    if priority and priority not in VALID_PRIORITIES:
        findings.append(SkillFinding("LOW", "priority_casing", f"Non-canonical priority '{priority}' (use UPPERCASE CRITICAL/HIGH/MEDIUM/LOW).", rel))
    return findings, {"words": words, "name": name, "priority": priority}


def _check_sec_id_context(sec_id: str, line: str, rel: str, line_no: int, ctx: SkillRepoContext, out: list[SkillFinding]) -> None:
    low = line.lower()
    if ctx.security_ids and sec_id not in ctx.security_ids:
        out.append(SkillFinding("HIGH", "unknown_sec_id", f"Unknown security policy `{sec_id}`.", rel, line_no))
    elif sec_id == "SEC-03" and any(k in low for k in ("capability", "ceiling", "permission", "tauri command")):
        out.append(SkillFinding("HIGH", "wrong_sec_id", "`SEC-03` is CSWSH origin whitelist; capability/permission guard is `SEC-06`/`SEC-01`.", rel, line_no))
    elif sec_id == "SEC-02" and any(k in low for k in ("safepath", "sandbox", "traverse", "path")):
        out.append(SkillFinding("HIGH", "wrong_sec_id", "`SEC-02` is in-memory credential isolation; filesystem sandboxing is `SEC-04`.", rel, line_no))


def _check_markdown_doc(skill_name: str, md_path: Path, ctx: SkillRepoContext) -> list[SkillFinding]:
    findings: list[SkillFinding] = []
    rel = md_path.relative_to(ctx.root).as_posix()
    content = md_path.read_text(encoding="utf-8", errors="replace")
    is_template_example = "app-builder/references/templates/" in rel
    if skill_name == "mobile-design-android" and md_path.name == "platform-ios.md":
        findings.append(SkillFinding("MEDIUM", "cross_platform_leak", "Stranded iOS reference inside mobile-design-android.", rel))
    for idx, line in enumerate(content.splitlines(), start=1):
        if WIN_ABS_PATH_RE.search(line):
            findings.append(SkillFinding("HIGH", "hardcoded_path", "Hardcoded Windows absolute path detected.", rel, idx))
        if skill_name in PLANE2_SKILLS and PLANE2_LEAK_RE.search(line):
            findings.append(SkillFinding("HIGH", "plane2_contradiction", f"Plane 2 skill contains live-ingestion/persistence instruction: {line.strip()[:90]}", rel, idx))
        for sec_id in SEC_ID_RE.findall(line):
            _check_sec_id_context(sec_id, line, rel, idx, ctx, findings)
        for route in ROUTE_REF_RE.findall(line):
            if not is_template_example and not _route_matches(route, ctx.live_routes):
                findings.append(SkillFinding("HIGH", "missing_route", f"Referenced route `{route}` not found in server-rs router.", rel, idx))
        if not is_template_example:
            _check_line_paths_and_links(line, idx, md_path, rel, ctx, findings)
    return findings


def _check_line_paths_and_links(line: str, idx: int, md_path: Path, rel: str, ctx: SkillRepoContext, out: list[SkillFinding]) -> None:
    for token in BACKTICK_RE.findall(line):
        tok = token.strip()
        if any(c in tok for c in ("<", ">", "[", "]", "{", "}", "*", " ", "...")):
            continue
        if tok.startswith(CHECKED_PATH_PREFIXES) and not (ctx.root / tok.rstrip("/")).exists():
            out.append(SkillFinding("HIGH", "missing_path", f"Referenced path `{tok}` does not exist in repository.", rel, idx))
    for link in MD_LINK_RE.findall(line):
        if link.startswith(("http://", "https://", "#", "mailto:")):
            continue
        target = link.split("#", 1)[0]
        if target and not any(c in target for c in ("<", ">", "[", "]")) and not (md_path.parent / target).exists():
            out.append(SkillFinding("HIGH", "broken_link", f"Broken markdown link `{link}`.", rel, idx))


def _check_skill_scripts(skill_name: str, skill_dir: Path, ctx: SkillRepoContext) -> tuple[list[SkillFinding], int]:
    findings: list[SkillFinding] = []
    scripts = sorted((skill_dir / "scripts").glob("*.py")) if (skill_dir / "scripts").exists() else []
    for script in scripts:
        rel = script.relative_to(ctx.root).as_posix()
        content = script.read_text(encoding="utf-8", errors="replace")
        try:
            ast.parse(content, filename=rel)
        except SyntaxError as exc:
            findings.append(SkillFinding("CRITICAL", "script_syntax", f"Python syntax error: {exc}", rel, exc.lineno))
        if ADG_V1_WITNESS_RE.search(content[:700]):
            findings.append(SkillFinding("MEDIUM", "adg_v1_header", "Forbidden ADG v1 `Witness Tests:` claim in script header.", rel))
        if "--test" not in content:
            findings.append(SkillFinding("HIGH", "missing_self_test", "Skill helper script lacks `--test` self-test entrypoint.", rel))
        if "# Simulated for now" in content:
            findings.append(SkillFinding("HIGH", "simulated_stub", "Script discards real command output (`# Simulated for now`).", rel))
        if "others/agent-skills/" in content:
            findings.append(SkillFinding("HIGH", "dead_script", "Orphaned migration script referencing non-existent `others/agent-skills/`.", rel))
        if "docs/API.md" in content and not (ctx.root / "docs" / "API.md").exists():
            findings.append(SkillFinding("MEDIUM", "missing_path", "Script references non-existent `docs/API.md`.", rel))
        if skill_name == "mobile-design-android" and "SF Pro" in content:
            findings.append(SkillFinding("LOW", "cross_platform_leak", "Android audit script checks for iOS `SF Pro` font.", rel))
    return findings, len(scripts)


def audit_skill_dir(skill_dir: Path, ctx: SkillRepoContext) -> dict[str, Any]:
    skill_name = skill_dir.name
    skill_md = skill_dir / "SKILL.md"
    rel = skill_md.relative_to(ctx.root).as_posix()
    findings: list[SkillFinding] = []
    if not skill_md.exists():
        findings.append(SkillFinding("CRITICAL", "missing_skill_md", "Skill directory missing SKILL.md.", rel))
        return {"skill": skill_name, "status": "FAIL", "meta": {}, "findings": [f.to_dict() for f in findings]}

    content = skill_md.read_text(encoding="utf-8", errors="replace")
    fm_findings, meta = _check_frontmatter(skill_name, rel, content)
    findings.extend(fm_findings)
    findings.extend(_check_markdown_doc(skill_name, skill_md, ctx))
    refs_dir = skill_dir / "references"
    ref_files = sorted(refs_dir.rglob("*.md")) if refs_dir.exists() else []
    for ref_md in ref_files:
        findings.extend(_check_markdown_doc(skill_name, ref_md, ctx))
    script_findings, script_count = _check_skill_scripts(skill_name, skill_dir, ctx)
    findings.extend(script_findings)

    meta["scripts_count"] = script_count
    meta["references_count"] = len(ref_files)
    sevs = {f.severity for f in findings}
    status = "FAIL" if (sevs & {"CRITICAL", "HIGH"}) else ("WARN" if findings else "PASS")
    return {"skill": skill_name, "status": status, "meta": meta, "findings": [f.to_dict() for f in findings]}


def _check_map_agent_skills(ctx: SkillRepoContext, issues: list[dict[str, Any]]) -> None:
    map_path = ctx.root / "execution" / "map_agent_skills.py"
    if not map_path.exists():
        return
    txt = map_path.read_text(encoding="utf-8", errors="ignore")
    if "plane1-lifecycle" not in txt:
        issues.append({"severity": "MEDIUM", "category": "unmapped_skill", "file": "execution/map_agent_skills.py", "message": "`plane1-lifecycle` is omitted from map_agent_skills.py."})
    # Check non-Plane-2 branches only (strip Section 3b Plane 2 handler)
    non_plane2 = re.sub(r"# 3b\.[^\n]*\n.*?(?=# 4\.|\Z)", "", txt, flags=re.DOTALL)
    if '"digital-twin-voice"' in non_plane2 or '"smb-data-ingestion"' in non_plane2:
        issues.append({"severity": "HIGH", "category": "plane2_assignment_leak", "file": "execution/map_agent_skills.py", "message": "Plane 2 skills (`digital-twin-voice` / `smb-data-ingestion`) are assigned to non-Plane-2 agent roles."})


def _has_manifest_collision(ctx: SkillRepoContext) -> list[str]:
    collisions: list[str] = []
    for rel in ("data/skills", "server-rs/data/skills"):
        d = ctx.root / rel
        if not d.exists():
            continue
        for manifest in d.glob("*/skill.json"):
            try:
                name = str(json.loads(manifest.read_text(encoding="utf-8")).get("name", ""))
            except (OSError, json.JSONDecodeError):
                continue
            if name in ctx.skill_dirs:
                collisions.append(f"{manifest.relative_to(ctx.root).as_posix()} ({name})")
    return collisions


def check_global_skill_issues(ctx: SkillRepoContext) -> list[dict[str, Any]]:
    issues: list[dict[str, Any]] = []
    skills_root = ctx.root / ".agent" / "skills"
    if (skills_root / "README.md").exists():
        issues.append({"severity": "LOW", "category": "stray_file", "file": ".agent/skills/README.md", "message": "Stray legacy README.md inside .agent/skills/."})
    if not ctx.codec_strict_frontmatter:
        issues.append({"severity": "MEDIUM", "category": "codec_frontmatter", "file": "server-rs/src/agent/script_skills/codec.rs", "message": "parse_skill_md scans for any `---` horizontal rule instead of requiring leading frontmatter."})
    for col in _has_manifest_collision(ctx):
        issues.append({"severity": "MEDIUM", "category": "manifest_collision", "file": col, "message": f"Manifest {col} collides in name with `.agent/skills/`."})
    adg_linter = skills_root / "adg-governance" / "scripts" / "adg_linter.py"
    if adg_linter.exists() and r"\*{0,2}" not in adg_linter.read_text(encoding="utf-8", errors="ignore"):
        issues.append({"severity": "HIGH", "category": "defective_linter", "file": ".agent/skills/adg-governance/scripts/adg_linter.py", "message": "adg_linter regex misses bold Markdown `- **Witness Tests**:` headers."})
    _check_map_agent_skills(ctx, issues)
    for rel in ("server-rs/data/agents.json", "data/agents.json"):
        p = ctx.root / rel
        if not p.exists():
            continue
        try:
            agents = json.loads(p.read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError):
            continue
        if isinstance(agents, list):
            stale = {
                str(sk)
                for ag in agents if isinstance(ag, dict)
                for sk in (ag.get("skills") or [])
                if str(sk) not in ctx.skill_dirs and os.path.sep not in str(sk)
            }
            if stale:
                issues.append({"severity": "MEDIUM", "category": "agent_skill_drift", "file": rel, "message": f"{len(stale)} assigned skill name(s) in {rel} are not present under .agent/skills/."})
    return issues
