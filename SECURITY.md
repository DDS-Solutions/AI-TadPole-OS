> [!IMPORTANT]
> **AI Context & Knowledge Heritage**
> - **Subsystem**: Project Root / SECURITY
> - **Architecture**: `@docs ARCHITECTURE:Documentation`
> - **Failure Path**: Information drift, legacy terminology, or documentation mismatch.
> - **Observability**: Traceability via `execution/parity_guard.py` (`[SECURITY]`)

# Tadpole OS — Security Policy

> **Canonical Security Documentation**: This root file serves as the repository's vulnerability reporting policy. All architecture controls, RBAC boundaries, backup cryptography, and threat models are maintained in a single canonical location to prevent documentation drift:
> - **[Security Architecture & Controls (`docs/SECURITY.md`)](docs/SECURITY.md)** — Dual-token RBAC, step-up admin auth, Backup V2 encryption, Privacy Shield, Command Guard, and monitoring setup.
> - **[Zero-Trust Security Model (`docs/Security_Model.md`)](docs/Security_Model.md)** — Threat boundaries, execution sandboxing, Ed25519 capability signing, and oversight guardrails.
> - **[Security Registry (`docs/SECURITY_REGISTRY.json`)](docs/SECURITY_REGISTRY.json)** — Machine-verified security invariants and remediation tracking.

## Supported Versions

Security updates are applied to the current `1.1.x` release line on `main`.

| Version | Supported |
| :--- | :--- |
| `1.1.x` | Yes |
| `< 1.1.0` | No |

## Reporting Vulnerabilities

**Do not report security vulnerabilities in public GitHub issues.**

If you discover a security vulnerability in Tadpole OS, please report it privately via [GitHub Security Advisories](https://github.com/DDS-Solutions/AI-TadPole-OS/security/advisories/new) or through the designated DDS Solutions security channel referenced in [SUPPORT.md](SUPPORT.md).

Please include:
1. Affected component (`server-rs`, desktop shell `src-tauri`, frontend `src/`, or companion app).
2. Clear reproduction steps or proof-of-concept.
3. Estimated impact and any suggested remediation.
