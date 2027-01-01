> [!IMPORTANT]
> **AI Context & Knowledge Heritage**
> - **Subsystem**: Core Directives / engagement_report
> - **Architecture**: `@docs ARCHITECTURE:Documentation`
> - **Failure Path**: Information drift, legacy terminology, or documentation mismatch.
> - **Observability**: Traceability via `execution/parity_guard.py` (`[engagement_report]`)

# 📈 Directive: Engagement Report (SOP-MKT-07)

## 🎯 Primary Objective
Monitor and report on the overall "Signal Strength" of the Tadpole OS ecosystem. This directive provides the high-level metrics needed for strategic resource allocation.

### Execution Script
Run with workspace-relative paths only:
`python execution/generate_engagement_report.py --db data/tadpole.db --output reports`
Outputs `reports/ENGAGEMENT_SUMMARY_[DATE].md`.

### Dual-Plane Boundary (`FR-11`)
This directive targets internal **Plane 1** Tadpole OS telemetry. For external client/SMB engagement reporting (**Plane 2: SMB-Digital-Twin**, planned), use synthetic inputs only and stop at preview until company-scoped storage exists.

---

## 📊 Key Performance Indicators (KPIs)

### 1. Swarm Growth
- **Metric**: Total active agents and clusters created over the reporting period.
- **Metric**: "Recruitment Pulse" — average depth of autonomous sub-agent recruitment.

### 2. Community Velocity
- **Metric**: New contributors to workspace skills (`.agent/skills/`) and starter directives.
- **Metric**: Social media engagement (mentions, shares, stars).

### 3. Technical Usage
- **Metric**: Most used "dynamic skills" and "standard workflows."
- **Metric**: Aggregate token efficiency (Output Tokens / Input Tokens) across the cluster.

---

## 🛠️ Data Aggregation SOP

### 1. Backend Ingestion
- **Source**: `tadpole.db` benchmarks and oversight logs.
- **Action**: Extract performance deltas since the last `engagement_report.md`.

### 2. Strategic Synthesis
- **Action**: Identify "Dormant Potential." Which features are under-utilized relative to their performance value?

---

## 📝 Reporting Protocol
Generate the `ENGAGEMENT_SUMMARY_[DATE].md` in the `reports/` directory. The report must be presented to the Oversight Board (authorized users) during the monthly `ops_review.md`.