> [!IMPORTANT]
> **AI Context & Knowledge Heritage**
> - **Subsystem**: Core Directives / security_audit
> - **Architecture**: `@docs ARCHITECTURE:Documentation`
> - **Failure Path**: Information drift, legacy terminology, or documentation mismatch.
> - **Observability**: Traceability via `execution/parity_guard.py` (`[security_audit]`)

# 🛡️ Directive: Security Audit (SOP-SEC-01)

## 🎯 Primary Objective
Perform a comprehensive, non-bypassable security audit of the Tadpole OS engine and its supporting infrastructure. Your goal is to identify vulnerabilities, secret leakages, or architectural drifts that compromise the integrity of the Sovereign Swarm.

---

## 🏗️ Audit Layers

### 1. Engine Integrity (Rust Backend)
- **Tool**: `cargo clippy --workspace --all-targets`
- **Focus**: 
  - Ensure all `Result` and `Option` types are handled without unsafe `unwrap()`.
  - Verify that `parking_lot` is used for all sync mutexes to prevent poisoning.
  - Audit `server-rs/src/security/scanner.rs` to ensure secret signatures are up to date.

### 2. Sandbox Verification (Filesystem)
- **SOP**: Manually inspect `server-rs/src/adapter/filesystem.rs`.
- **Constraint**: Verify that all paths are canonicalized using `std::fs::canonicalize` BEFORE any `starts_with(workspace_root)` check (SEC-04).
- **Test**: Attempt to create a mock symlink in a scratch directory to verify the sandbox blocks escape attempts.

### 3. Financial Gating (Budget Guard)
- **Goal**: Zero unauthorized token spend.
- **Audit**: Verify `server-rs/src/security/metering.rs`. Ensure that `check_budget` aggregates BOTH the SQLite persistence layer AND the in-memory `DashMap` buffers.
- **Budget Exhaustion Behavior** *(IDENTITY.md Directive #7)*: Verify that `BudgetGuard` denies an estimated provider call that exceeds an agent or mission quota and reports `BUDGET_EXHAUSTED`. Do not expect a system-wide pause, budget snapshot, alert, or STASIS lockout; those runtime behaviors are not implemented. Track them as open requirements if they are in the audit scope.

### 4. Merkle Audit Trail
- **Goal**: Chain of custody non-repudiation.
- **Action**: Run `verify_chain()` on `server-rs/src/security/audit/`. Check for any broken cryptographic links in the `tadpole.db` audit ledger.

### 5. Dual-Plane Permission Firewall & Workspace Isolation *(IDENTITY.md Directive #1 — FR-11 & NFR-1)*
- **Goal**: Assess the required separation between **Plane 1 (`Engine-Maintenance`)** and planned **Plane 2 (`SMB-Digital-Twin`)** without presenting pending controls as implemented.
- **Audit**:
  1. Inspect the server runner and record its exact stored-department marker check. Other labels do not trigger the guard; do not treat a role name or skill declaration as proof of zero code-editing, git, or shell privileges.
  2. Verify whether company-scoped practice/tenant workspaces are implemented. If not, record `NFR-1` as pending rather than treating `data/business/workspaces/` naming or separate files as proof of isolation.
  3. Confirm zero customer PII or live business records appear in git history or `directives/LONG_TERM_MEMORY.md`.
  4. Keep live company workflows disabled until company-scoped authorization and storage are implemented and verified; use synthetic inputs and stop at preview.

---

## 🚦 Triage Levels
- [ ] **CRITICAL**: Immediate sandbox escape, unredacted API keys in logs, or bypass of Budget Guard.
- [ ] **HIGH**: Unsafe `unwrap()` in core engine pathways, or missing Unified Oversight Gate (`OVR-01`) checks.
- [ ] **MEDIUM**: Standard linting errors or minor documentation drift.

## 📝 Reporting Protocol
All findings must be logged to `reports/security_audit_[TIMESTAMP].md` in the current workspace. Each entry must provide a "Remediation Path" and a specific file-link to the offending code block.
