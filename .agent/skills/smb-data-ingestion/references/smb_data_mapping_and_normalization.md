# SMB Data Mapping, Normalization & Ingestion Schemas

> [!IMPORTANT]
> **AI Context & Knowledge Heritage**
> - **Subsystem**: Agent Skills Registry / smb-data-ingestion / references
> - **Architecture**: `@docs ARCHITECTURE:Documentation`
> - **Observability**: Traceability via `execution/parity_guard.py` (`[SKILL]`)

## 1. Normalization Rules for Legacy SMB Data

| Raw Source Type | Example Raw Input | Normalized Output Format |
|---|---|---|
| **Currency** | `"$1,429.50"`, `"(45.00)"`, `"1.250,00 €"` | Numeric decimal (`1429.50`, `-45.00`) |
| **Dates** | `"10/24/2026"`, `"24-Oct-26"`, `"2026.10.24"` | ISO 8601 (`"2026-10-24T00:00:00Z"`) |
| **Phone Numbers** | `"(555) 123-4567"`, `"555.123.4567"` | E.164 (`"+15551234567"`) |
| **Booleans** | `"Y"`, `"yes"`, `"1"`, `"true"`, `"T"` | Boolean (`true` / `false`) |
| **Free-text Notes** | Freeform synthetic sample text | Scrubbed via `pii-redaction` before preview output |

---

## 2. Preview-Only Validation Pipeline & Quality Gates

> **Plane 2 Boundary (`FR-11` / `NFR-1`)**: The current generic runner supports **synthetic preview validation only** with zero live database writes until company-scoped authorization and isolated tenant storage exist.

```
[SYNTHETIC SAMPLE: CSV / XLSX / JSON]
               │
               ▼
   [ENCODING DETECTION (UTF-8 / Windows-1252)]
               │
               ▼
   [HEADER FUZZY MAPPING (Domain Glossary)]
               │
               ▼
   [TYPE COERCION & DATE/CURRENCY NORMALIZATION]
               │
               ▼
   [PII REDACTION ON UNSTRUCTURED FIELDS]
               │
               ▼
   [STOP AT PREVIEW / QUARANTINE REPORT (NO LIVE WRITES)]
```

---

## 3. Planned Future Company-Scoped Storage Invariants (Pending Plane 2 Runtime)
- Future company-scoped imports must wrap batch writes in an atomic transaction with rollback on error.
- Use parameterized bindings (`?` or `$1`) to eliminate SQL injection hazards.
- Retain an audit trail of row count validated vs rows quarantined due to schema issues.
