> [!IMPORTANT]
> **AI Context & Knowledge Heritage**
> - **Subsystem**: Core Directives / newsletter_draft
> - **Architecture**: `@docs ARCHITECTURE:Documentation`
> - **Failure Path**: Information drift, legacy terminology, or documentation mismatch.
> - **Observability**: Traceability via `execution/parity_guard.py` (`[newsletter_draft]`)

# 📧 Directive: Newsletter Draft (SOP-MKT-02)

## 🎯 Primary Objective
Synthesize a high-fidelity newsletter that positions Tadpole OS as a leader in autonomous agent infrastructure. Content must be technical, insightful, and "Sovereign" in tone.

> [!NOTE]
> **Dual-Plane Boundary (`FR-11`)**: Drafts for external SMB clients (**Plane 2: SMB-Digital-Twin**, planned) must use **synthetic inputs and stop at preview** until company-scoped authorization exists. Every external newsletter draft requires human **Oversight Gate** approval before release.

---

## 🖋️ Content Architecture

### 1. The "Standout" Lead
- **Source**: `LONG_TERM_MEMORY.md` & `reports/benchmarks/*.json`.
- **Focus**: Highlight one major architectural victory or performance breakthrough from the last sprint.

### 2. Swarm Wisdom
- **Source**: Agent 99 mission debriefs.
- **Content**: Share a "lesson learned" from the swarm's autonomous missions this month.

### 3. Registry Updates
- **Content**: Announce new skills, workflows, or provider integrations (e.g., "DeepSeek-V3 Native Support").

### 4. Community CTA
- **Goal**: Drive engagement toward the Template Store or GitHub repository.

---

## 🛠️ Composition & Review

### 1. Drafting Gate
- **Tone**: Professional, technical, authoritative. Avoid "Marketing-speak" (superlatives without data).
- **SEO**: Ensure keywords from `search_optimization.md` are integrated naturally.

### 2. Final Sanity Check
- **Verification**: Check all technical claims against `API_REFERENCE.md`.
- **Approval**: Mandatory Oversight Gate before "Schedule for Release."

---

## 📈 Success Verification
Track open rates and click-through metrics for the "Wisdom" section specifically to gauge audience appetite for technical depth.