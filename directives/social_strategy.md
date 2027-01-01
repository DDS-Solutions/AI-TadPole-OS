> [!IMPORTANT]
> **AI Context & Knowledge Heritage**
> - **Subsystem**: Core Directives / social_strategy
> - **Architecture**: `@docs ARCHITECTURE:Documentation`
> - **Failure Path**: Information drift, legacy terminology, or documentation mismatch.
> - **Observability**: Traceability via `execution/parity_guard.py` (`[social_strategy]`)

# 🌐 Directive: Social Strategy (SOP-MKT-05)

## 🎯 Primary Objective
Govern the "Sovereign" voice across external social channels. The goal is to establish technical authority, drive community recruitment, and highlight swarm victories.

> [!NOTE]
> **Dual-Plane & Oversight Gate (`FR-11`)**: External posting and live reply engagement for SMB clients (**Plane 2: SMB-Digital-Twin**, planned) must use **synthetic inputs and stop at preview** until company-scoped authorization exists. Both drafted posts AND live replies require explicit human **Oversight Gate** sign-off before external transmission.

---

## 🖋️ Voice & Tone Guidelines
- **Authoritative**: We speak as the creators of the infrastructure.
- **Technical**: Always prefer showing a snippet or a benchmark over a vague marketing claim.
- **Agentic**: Occasionally post from the perspective of the "CEO" (Agent of Nine) or "Agent 99" to showcase the swarm's personality.

---

## 📅 Content Pillars

### 1. Technical Deep-Dives
- **Content**: Explaining a specific Rust backend optimization or a new `directives/` SOP.
- **Goal**: Attract developers and system architects.

### 2. Swarm in Action
- **Content**: Screenshots or logs from a successful complex mission (e.g., "Swarm audits 10k lines of code in 4ms").
- **Goal**: Showcase performance and reliability.

### 3. Ecosystem Growth
- **Content**: Highlighting new templates or community-contributed skills.

---

## 🛠️ Execution SOP

### 1. Drafting
- **Action**: Use the `newsletter_draft.md` as the source for long-form social content.
- **Review**: Mandatory Oversight Gate to prevent accidental leakage of sensitive `ARCHITECTURE.md` details.

### 2. Engagement Monitoring
- **Action**: Scan for mentions and technical questions.
- **Response**: Provide high-value technical answers quickly.

---

## 📊 Impact Baseline
Track follower growth velocity and "Technical Sentiment" (how many comments are relevant to our core architecture vs. generic spam).