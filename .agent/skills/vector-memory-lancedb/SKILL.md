---
name: vector-memory-lancedb
description: "Dense vector memory, LanceDB Rust table schemas, L2 distance deduplication, cosine behavioral drift detection, and hybrid RAG retrieval."
when_to_use: "When working with LanceDB vector storage, generating embeddings, configuring semantic memory search, tuning deduplication thresholds, or compacting vector fragments."
allowed-tools: Read, Write, Edit, Glob, Grep, RunCommand
version: "2.2.0"
priority: CRITICAL
---

> [!IMPORTANT]
> **AI Context & Knowledge Heritage**
> - **Subsystem**: Agent Skills Registry / vector-memory-lancedb
> - **Architecture**: `@docs ARCHITECTURE:Documentation`
> - **Failure Path**: Embedding dimension mismatch, vector index corruption, high drift queries, fragment file bloat.
> - **Observability**: Traceability via `execution/parity_guard.py` (`[SKILL]`)

# LanceDB Vector Memory & Semantic Retrieval Protocol

> **Purpose**: Manage embedded vector storage, enforce deduplication thresholds, execute hybrid dense+FTS retrieval, and power fast semantic RAG memory in Tadpole OS.  
> **Skill Synergy & Boundaries**:
> - **Relational Data & SQLite / SQLx**: Delegates to [`database-design`](../database-design/SKILL.md).
> - **Local LLM Models (Gemma 4)**: Delegates to [`gemma4-local`](../gemma4-local/SKILL.md).
> - **Workflow Bindings**: Integrated into [`/refactor`](../../workflows/refactor.md) and [`/debug`](../../workflows/debug.md).

---

## 🎯 Progressive Disclosure & L3 Reference Index

Read **REQUIRED** core standards below; consult deep **L3 Reference Guides** on demand:

| L3 Reference Guide / Tool | Purpose | Trigger / When to Load |
|---|---|---|
| [`references/lancedb_vector_rag_recipes.md`](./references/lancedb_vector_rag_recipes.md) | Live Rust Arrow schema (`server-rs/src/agent/memory.rs`), L2 dedupe vs cosine drift thresholds, Privacy Mode bypass, SQL filter escaping, and optional Python maintenance recipes | Setting up vector tables or tuning semantic query recall |
| [`scripts/vector_memory_validator.py`](./scripts/vector_memory_validator.py) | Deterministic L2 dedupe (`0.2`), cosine drift (`0.85`), and cosine similarity boundary checker | Verifying embedding distance calculations or self-test validation |

---

## 🏛️ Core Architectural Invariants

1. **Optional Feature Gate & Live Tables**: Vector memory is compiled behind `#[cfg(feature = "vector-memory")]` (`default = []` in `server-rs/Cargo.toml`). Live tables in `server-rs/src/agent/memory.rs` use the 5-column Arrow schema `(id: Utf8, text: Utf8, mission_id: Utf8, timestamp: Int64, vector: FixedSizeList<Float32, 768>)` across `memories`, `scope`, `vault_entries`, and `knowledge_store`.
2. **Strict Dimensionality & Privacy Shield**: Live embeddings use Gemini `text-embedding-004` (768 dimensions) and are **strictly bypassed when `PRIVACY_MODE=true`** to prevent outbound cloud leakage.
3. **Deduplication Threshold (`LANCEDB_DEDUPE_THRESHOLD`)**: Live Rust (`server-rs/src/agent/runner/finalize/memory.rs`) compares raw **L2 distance** (`*dist < limit_dist`, default **`0.2`** — lower is stricter). **Never set this to `0.85` or `0.92`**, which causes nearly all valid memories to be dropped as false duplicates.
4. **Behavioral Drift Threshold (`LANCEDB_DRIFT_THRESHOLD`)**: Live Rust (`server-rs/src/agent/runner/analysis.rs`) compares **cosine distance** between agent output and `IDENTITY.md` (`dist > drift_threshold`, default **`0.85`**) for SEC-06 behavioral drift alerts — not retrieval fallback.
5. **SQL Filter Escaping & Maintenance**: Always escape single quotes (`id.replace('\'', "''")`) in LanceDB filter predicates (`table.delete(...)`, `only_if(...)`). Periodic compaction (`compact_files()` / `cleanup_old_versions()`) is an optional maintenance pattern for large stores (not yet automated in the Rust runner).

---

## 🛡️ Socratic Gate: Vector Ingestion & Query Tuning

Before executing vector operations:
1. **Model & Dimension Consistency**: Is the embedding model consistent across writes and reads?
2. **Batch Processing**: Are bulk document ingestions batched rather than committed per-record?
3. **Payload Sanitization**: Are text chunks stripped of raw secrets or sensitive tokens before embedding?
4. **Exact Symbol Lookup**: If the query contains an exact code identifier, is full-text search enabled alongside dense vector search?

---

## ⚠️ Anti-Patterns & Sovereign Remedies

| Anti-Pattern | Operational Risk | Sovereign Remedy |
|---|---|---|
| Ingesting mismatched vector lengths | Crashes LanceDB table writes | Enforce fixed length schema verification before insert |
| Ingesting duplicates without dedupe check | Table bloat and degraded semantic recall | Check `LANCEDB_DEDUPE_THRESHOLD` before write |
| Pure vector search on exact symbol names | Misses exact identifier matches | Use hybrid search (Dense + BM25) with RRF |
| Uncompacted fragmented parquet files | Latency degradation over time | Schedule `compact_files()` and `cleanup_old_versions()` |
| In-memory post-filtering on large tables | High memory allocation and slow response | Pushdown predicate filter: `tbl.search().where(...)` |

---

## 🛠️ Verification & Execution Commands

```powershell
# Run self-test suite
python .agent/skills/vector-memory-lancedb/scripts/vector_memory_validator.py --test
```
