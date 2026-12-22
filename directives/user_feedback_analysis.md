> [!IMPORTANT]
> **AI Context & Knowledge Heritage**
> - **Subsystem**: Core Directives / user_feedback_analysis
> - **Architecture**: `@docs ARCHITECTURE:Documentation`
> - **Failure Path**: Information drift, legacy terminology, or documentation mismatch.
> - **Observability**: Traceability via `execution/parity_guard.py` (`[user_feedback_analysis]`)

# 🗣️ Directive: User Feedback Analysis (SOP-MKT-06)

## 🎯 Primary Objective
Transform raw user feedback into structured product intelligence. This directive ensures that the "Voice of the Customer" is a first-class citizen in the sprint planning process.

### Execution Script
Run with workspace-relative paths only:
`python execution/analyze_user_feedback.py --input .tmp/feedback_buffer.txt --output reports`
Outputs `reports/USER_FEEDBACK_[MONTH].md`.

### Privacy & Dual-Plane Guardrail (`FR-11`)
Redact all personal identifiers (emails, handles, tokens) using `@[skills/pii-redaction]` before writing temporary buffers or reports. For external SMB customer feedback (**Plane 2: SMB-Digital-Twin**, planned), use synthetic inputs only and stop at preview until company-scoped storage exists; require human Oversight Gate review before sharing external summaries.

---

## 🏗️ Analysis Workflow

### 1. Ingestion
- **Sources**: GitHub Issues, Discord technical support threads, and direct outreach.
- **Action**: Aggregate redacted text data into a temporary `.tmp/feedback_buffer.txt`.

### 2. Categorization
- **Categories**: 
  - **Feature Request**: New functionality.
  - **Bug Report**: Regression or failure.
  - **UI/UX**: Friction in the dashboard.
  - **Documentation**: Missing or unclear SOPs.

### 3. Sentiment Scoring
- **Action**: Use a local LLM to score each entry from -1.0 (Critical Frustration) to +1.0 (Evangelist).
- **Metric**: Calculate "Average Sentiment Velocity" over a 7-day window.

---

## 📈 Prioritization (The Quadrant)
- **High Impact / High Sentiment**: "Love the feature, please expand." (Focus here for growth).
- **High Impact / Low Sentiment**: "System crashed during mission." (Focus here for stability).

---

## 📊 Output Protocol
Report monthly findings in `reports/USER_FEEDBACK_[MONTH].md`. Include a "Top 3 Actionable Fixes" list for the next `product_sync.md`.

## 🚦 Quality Gate
Ensure and distinguish between "Self-Selection Bias" (vocal minority) and "General User Friction" (data-driven patterns).