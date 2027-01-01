#!/usr/bin/env python3
"""
@docs ARCHITECTURE:Infrastructure:Execution

### AI Context Alignment
- **Subsystem**: Infrastructure Automation / verify_directives
- **Primary Entrypoints**: `run_audit`, `main`

### ⚠️ Non-Negotiables
- `[Structural]` Read-only Tier 1 static & parser-contract verification for `directives/`.

### 🔍 Debugging & Observability
- **Local Errors**: none
- **Telemetry Targets**: `[verify_directives]`
"""

from __future__ import annotations

import argparse
import json
import sys
from collections import Counter
from pathlib import Path
from typing import Any

WORKSPACE_ROOT = Path(__file__).resolve().parent.parent
if str(WORKSPACE_ROOT / "execution") not in sys.path:
    sys.path.insert(0, str(WORKSPACE_ROOT / "execution"))

from lib.directive_checks import (  # noqa: E402
    audit_directive_file,
    build_repo_context,
    check_cross_file_duplicates,
)


def _configure_stdio() -> None:
    if hasattr(sys.stdout, "reconfigure"):
        sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    if hasattr(sys.stderr, "reconfigure"):
        sys.stderr.reconfigure(encoding="utf-8", errors="replace")


def run_audit(root: Path) -> dict[str, Any]:
    ctx = build_repo_context(root)
    directives_dir = root / "directives"
    files = sorted(directives_dir.rglob("*.md")) if directives_dir.exists() else []
    file_results = [audit_directive_file(p, ctx) for p in files]
    cross_issues = check_cross_file_duplicates(files, ctx)

    sev_counts: Counter[str] = Counter()
    cat_counts: Counter[str] = Counter()
    status_counts: Counter[str] = Counter()
    for entry in file_results:
        status_counts[entry["status"]] += 1
        for f in entry["findings"]:
            sev_counts[f["severity"]] += 1
            cat_counts[f["category"]] += 1
    for issue in cross_issues:
        sev_counts[issue["severity"]] += 1
        cat_counts[issue["category"]] += 1

    return {
        "schema_version": 1,
        "tier": "tier1_static_and_parser_contract",
        "workspace_root": str(root),
        "repo_version": ctx.version,
        "total_files": len(file_results),
        "status_counts": dict(status_counts),
        "severity_counts": dict(sev_counts),
        "category_counts": dict(cat_counts),
        "cross_file_issues": cross_issues,
        "files": file_results,
    }


def print_summary(report: dict[str, Any], verbose: bool) -> None:
    sc = report["status_counts"]
    sevc = report["severity_counts"]
    print(
        f"[verify_directives] Scanned {report['total_files']} directives "
        f"(PASS={sc.get('PASS', 0)}, WARN={sc.get('WARN', 0)}, FAIL={sc.get('FAIL', 0)})"
    )
    print(
        f"[verify_directives] Findings: CRITICAL={sevc.get('CRITICAL', 0)} "
        f"HIGH={sevc.get('HIGH', 0)} MEDIUM={sevc.get('MEDIUM', 0)} LOW={sevc.get('LOW', 0)}"
    )
    if report["cross_file_issues"]:
        print("\n--- Cross-File / Seed Issues ---")
        for issue in report["cross_file_issues"]:
            print(f"  [{issue['severity']}] ({issue['category']}) {issue['message']}")

    print("\n--- Failing / Warning Directives ---")
    for entry in report["files"]:
        if entry["status"] == "PASS" and not verbose:
            continue
        meta = entry["meta"]
        print(
            f"  [{entry['status']}] {entry['path']} "
            f"(steps={meta['parsed_steps']}, fenced={meta['fenced_steps']})"
        )
        for f in entry["findings"]:
            loc = f":L{f['line']}" if "line" in f else ""
            print(f"      - [{f['severity']}] ({f['category']}{loc}) {f['message']}")


def main() -> int:
    _configure_stdio()
    parser = argparse.ArgumentParser(description="Tier 1 directive alignment & parser contract audit.")
    parser.add_argument("--root", type=Path, default=WORKSPACE_ROOT, help="Repository root path.")
    parser.add_argument(
        "--out",
        type=Path,
        default=WORKSPACE_ROOT / ".tmp" / "directives_tier1_report.json",
        help="Output path for structured JSON scorecard.",
    )
    parser.add_argument(
        "--report-only",
        action="store_true",
        help="Always exit 0 after generating the baseline report.",
    )
    parser.add_argument("--verbose", action="store_true", help="Include PASS files in console output.")
    args = parser.parse_args()

    report = run_audit(args.root.resolve())
    args.out.parent.mkdir(parents=True, exist_ok=True)
    args.out.write_text(json.dumps(report, indent=2), encoding="utf-8")
    print_summary(report, args.verbose)
    print(f"\n[verify_directives] JSON scorecard written to {args.out}")

    has_blocking = (
        report["severity_counts"].get("CRITICAL", 0) > 0
        or report["severity_counts"].get("HIGH", 0) > 0
    )
    return 0 if (args.report_only or not has_blocking) else 1


if __name__ == "__main__":
    raise SystemExit(main())
