> [!IMPORTANT]
> **AI Context & Knowledge Heritage**
> - **Subsystem**: Core Directives / customer_incident_review
> - **Architecture**: `@docs ARCHITECTURE:Documentation`
> - **Failure Path**: Information drift, legacy terminology, or documentation mismatch.
> - **Observability**: Traceability via `execution/parity_guard.py` (`[customer_incident_review]`)

# 🛠️ Directive: Customer Incident Review (SOP-OPS-05)

## 🎯 Primary Objective
Govern the post-incident communication and remediation process with external users. This directive ensures that every system failure is transformed into a "Trust-Rebuilding" opportunity.

> [!NOTE]
> **Dual-Plane & Oversight Gate (`FR-11`)**: External customer communications, credits, and incident post-mortems involving SMB client data (**Plane 2: SMB-Digital-Twin**, planned) are **preview-only with synthetic inputs** until company-scoped authorization and storage exist. Never issue credits, promise access, or transmit external customer emails without explicit human **Oversight Gate** approval.

---

## 🏗️ Review Roadmap

### 1. Incident Reconstruction
- **Source**: `incident_response.md` logs and Merkle audit trail.
- **Action**: Use Agent 99 to synthesize a "Non-Technical" summary of the event (Impact, Duration, Root Cause).

### 2. Remediation Verification
- **Check**: Verify that the technical fix has been deployed and verified via `quality_gate_review.md`.
- **Constraint**: Zero "Ghost Fixes." Every remediation must be backed by a new automated test case in the `Test Suite`.

### 3. Impact Analysis
- **Metric**: How many users were affected? What was the "Aggregate Frustration Score" (see `user_feedback_analysis.md`)?

---

## 🛠️ Communication SOP

### 1. Transparency Report
- **Deliverable**: `reports/INCIDENT_POSTMORTEM_[ID].md`.
- **Tone**: Humble, technical, and transparent. Avoid corporate obfuscation.

### 2. Loyalty Recovery
- **Action**: Offer a "Resource Credit" or a specialized "Premium Skill" access to affected high-value clusters.

---

## 📊 Success Verification
Successful review is confirmed when the affected user provides positive sentiment feedback on the remediation and the `incident_response.md` log for the event is marked as "Resolved & Hardened."