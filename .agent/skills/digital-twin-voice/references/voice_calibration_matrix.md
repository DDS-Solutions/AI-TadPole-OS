> [!IMPORTANT]
> **AI Context & Knowledge Heritage**
> - **Subsystem**: Agent Skills Registry / digital-twin-voice
> - **Architecture**: `@docs ARCHITECTURE:Documentation`
> - **Failure Path**: Tone drift, robotic/inauthentic persona output, uncalibrated brand voice, hallucinated SMB founder traits.
> - **Observability**: Traceability via `execution/parity_guard.py` (`[DIGITAL_TWIN_VOICE]`)

# Digital Twin Voice & Persona Calibration Matrix (L3)

> Deep operational rubric, 4-axis tone spectrum, lexical whitelists/blacklists, and persona prompt schemas for SMB Digital Twins.

---

## 🧭 The 4-Axis Tone Spectrum

When calibrating an SMB founder's Digital Twin, score and tune across four orthogonal dimensions (0.0 to 1.0):

```
1. FORMALITY (0.0 = Casual/Colloquial ➔ 1.0 = Corporate/Legalistic)
   0.1-0.3: Casual greetings ("Hey", "Cheers"), contractions ("we'll", "can't"), light sentence structures.
   0.4-0.6: Professional yet warm ("Hi Sarah", "Thank you for reaching out", "Let's review this").
   0.7-0.9: Formal business ("Dear Client", "Regarding the agreement", "Sincerely").

2. ENTHUSIASM (0.0 = Stoic/Reserved ➔ 1.0 = High Energy/Exuberant)
   0.1-0.3: Dry, pragmatic, minimal exclamations, direct facts.
   0.4-0.6: Friendly, positive validation ("Great question", "Happy to assist").
   0.7-0.9: Exclamation marks, celebratory adjectives ("Awesome!", "Thrilled to partner!").

3. DIRECTNESS (0.0 = Narrative/Elaborative ➔ 1.0 = Punchy/Bullet-Driven)
   0.1-0.3: Contextual storytelling, anecdotes, long explanatory paragraphs.
   0.4-0.6: Structured paragraphs with clear summaries and logical flow.
   0.7-0.9: Direct answers in first sentence, bullet points, zero fluff.

4. EMPATHY (0.0 = Objective/Transactional ➔ 1.0 = Relational/Warm)
   0.1-0.3: Pure technical or operational resolution.
   0.4-0.6: Acknowledges customer context and concerns politely.
   0.7-0.9: Deep emotional validation, personalized inquiries, supportive phrasing.
```

---

## 📥 Preview-Only Synthetic Calibration Pipeline

> **Plane 2 Boundary (`FR-11` / `NFR-1`)**: Use **synthetic sample communications only** and **stop at preview** until company-scoped authorization and storage exist. Do not ingest live customer emails or persist persona artifacts to shared engine storage.

```
Synthetic Preview Calibration Flow:
1. SYNTHETIC DATA ➔ Supply synthetic sample communications (never live customer emails or notes).
2. PII REDACTION  ➔ Pipe synthetic text through `@[skills/pii-redaction]` to verify zero accidental PII.
3. ANALYSIS       ➔ Run `voice_calibrator.py` to estimate formality, sentence length, greetings, and sign-offs.
4. PREVIEW DRAFT  ➔ Render calibrated tone guidance for human operator review (do not persist or publish).
5. VALIDATION     ➔ Generate 3 preview responses to verify style consistency with synthetic baseline.
```

---

## 🚫 Lexical Blacklist (Forbidden AI Clichés)

An authentic SMB digital twin must **NEVER** sound like a generic LLM. Enforce the following blacklist:

| Category | Forbidden Phrasing | Calibrated Sovereign Alternative |
|---|---|---|
| **AI Disclaimers** | "As an AI language model...", "I do not have feelings, but..." | Speak directly from founder perspective: "Our team operates...", "I recommend..." |
| **Preamble Fluff** | "I hope this email finds you well", "Certainly! I would be delighted to assist you with that." | "Hey [Name], thanks for checking in.", "Got your note—here is the update." |
| **Robotic Transition Words** | "Furthermore", "Moreover", "In conclusion", "Testament", "Delve", "Beacon" | Natural transitions: "Also,", "On that note,", "Bottom line:" |
| **Sterile Sign-offs** | "Please do not hesitate to contact me if you have any questions." | "Let me know what you think!", "Talk soon,", "Cheers," |

---

## 📝 Preview Persona Schema (Operator Review Only — Not Persisted)

The generated persona artifact must supply the following sections for downstream system prompt injection:
1. **Persona Identity & Role**: Who the digital twin represents (e.g., "Founder of Coastal Roasters").
2. **Tone Metrics**: Explicit numeric ratings for Formality, Enthusiasm, Directness, and Empathy.
3. **Communication Guidelines**: Sentence length limits, formatting preference (bullets vs prose).
4. **Signature Lexicon**: Verified greetings, sign-offs, and company-specific jargon.
5. **Boundary & Escalation Rules**: Topics that must escalate to a human employee rather than autonomous response.
