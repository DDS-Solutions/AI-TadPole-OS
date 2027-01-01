# LanceDB Vector Memory & Semantic Retrieval Architecture (L3 Reference)

> **AI Context & Knowledge Heritage**
> - **Subsystem**: Agent Skills Registry / vector-memory-lancedb / References
> - **Architecture**: `@docs ARCHITECTURE:Documentation`
> - **Failure Path**: Embedding dimension mismatch, drift threshold collapse, unindexed vector scans, table fragmentation.
> - **Observability**: Traceability via `execution/parity_guard.py` (`[SKILL]`)

This document details the configuration, embedding pipeline, hybrid search, and maintenance routines for Tadpole OS's local LanceDB vector memory.

---

## 1. Live Rust System Invariants & Thresholds

Tadpole OS compiles LanceDB behind `#[cfg(feature = "vector-memory")]` (`default = []` in `server-rs/Cargo.toml`) and enforces these exact runtime contracts:
- **`LANCEDB_DEDUPE_THRESHOLD`** (default **`0.2`**, **L2 distance**): In `server-rs/src/agent/runner/finalize/memory.rs`, `check_memory_duplicate` suppresses insertion when nearest-neighbor L2 distance `*dist < limit_dist`. Lower values are stricter; never pass cosine-similarity values like `0.85`/`0.92`.
- **`LANCEDB_DRIFT_THRESHOLD`** (default **`0.85`**, **cosine distance**): In `server-rs/src/agent/runner/analysis.rs`, `detect_behavioral_drift` logs a SEC-06 drift alert when `cosine_distance(action_vec, identity_vec) > drift_threshold`.
- **Live Arrow Schema (`server-rs/src/agent/memory.rs`)**: 5 columns — `id (Utf8)`, `text (Utf8)`, `mission_id (Utf8)`, `timestamp (Int64)`, `vector (FixedSizeList<Float32, 768>)` — across tables `memories`, `scope`, `vault_entries`, and `knowledge_store`.
- **Embedding Pipeline & Privacy Shield**: Uses cloud Gemini `text-embedding-004` (768-dim) and is strictly bypassed when `PRIVACY_MODE=true`.
- **SQL Predicate Escaping**: Always escape single quotes (`id.replace('\'', "''")`) before interpolating into LanceDB filter clauses (`table.delete`, `only_if`).

---

## 2. Optional Offline Python Inspection Schema (Matching Live Rust Columns)

```python
import lancedb
import pyarrow as pa

schema = pa.schema([
    pa.field("id", pa.string()),
    pa.field("text", pa.string()),
    pa.field("mission_id", pa.string()),
    pa.field("timestamp", pa.int64()),
    pa.field("vector", pa.list_(pa.float32(), 768)),
])

db = lancedb.connect("data/agents/<agent_id>/memory")
tbl = db.create_table("memories", schema=schema, exist_ok=True)
```

---

## 3. Hybrid Semantic & Full-Text Search (RRF)

When querying for exact symbols, function signatures, or error codes alongside semantic queries:

```python
# Hybrid search: Combines dense vector distance with BM25 full-text rank
results = tbl.search(query_text, query_type="hybrid") \
    .vector(query_vector) \
    .where("metadata LIKE '%core%'", prefilter=True) \
    .limit(5) \
    .to_arrow()
```

---

## 4. Maintenance & Compaction Routines

Ingesting numerous small batches causes file fragmentation and degrades query performance. Run compaction periodically:

```python
# 1. Compact small fragments into optimized parquet chunks
tbl.compact_files()

# 2. Prune old transaction logs and deleted rows (older than 7 days)
tbl.cleanup_old_versions(older_than=timedelta(days=7))
```

---

## 5. Deduplication Gate Before Write (L2 Distance, Default `0.2`)

```python
def upsert_with_dedupe(tbl, doc_id: str, text: str, mission_id: str, ts: int, vector: list[float], limit_dist: float = 0.2):
    # Matches live Rust VectorMemory::check_memory_duplicate (L2 distance < limit_dist)
    nearest = tbl.search(vector).limit(1).to_arrow()
    if len(nearest) > 0:
        dist = nearest["_distance"][0].as_py()
        if dist < limit_dist:
            return nearest["id"][0].as_py()

    tbl.add([{"id": doc_id, "text": text, "mission_id": mission_id, "timestamp": ts, "vector": vector}])
    return doc_id
```
