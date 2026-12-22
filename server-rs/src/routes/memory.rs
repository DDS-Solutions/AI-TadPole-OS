//! @docs ARCHITECTURE:Networking
//!
//! ### AI Context Alignment
//! - **Subsystem**: Sovereign Engine / HTTP Routes / memory
//!
//! ### ⚠️ Invariants & Non-Negotiables
//! - `[Structural]` Type-safe state handling and bounded execution without unhandled panics.
//!
//! ### 🔍 Debugging & Observability
//! - **Local Errors**: none
//! - **Telemetry Targets**: none declared
//! - **Witness Tests**: none declared

#[cfg(feature = "vector-memory")]
use crate::agent::memory::VectorMemory;
use crate::error::AppError;
use crate::state::AppState;
#[cfg(feature = "vector-memory")]
use axum::extract::Path;
use axum::extract::{Query, State};
use axum::{http::StatusCode, response::IntoResponse, Json};
#[cfg(feature = "vector-memory")]
use futures::StreamExt;
#[cfg(feature = "vector-memory")]
use lancedb::query::{ExecutableQuery, QueryBase};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Escapes single quotes for safe embedding in LanceDB/DataFusion string literals.
#[allow(dead_code)]
fn escape_lancedb_string_literal(value: &str) -> String {
    value.replace('\'', "''")
}

/// Resolves the canonical workspaces root from app state.
/// Prioritizes `data/state/workspaces`, falling back to legacy `data/workspaces` if present.
#[allow(dead_code)]
fn workspaces_root(base_dir: &std::path::Path) -> Result<std::path::PathBuf, AppError> {
    let state_workspaces = base_dir.join("data").join("state").join("workspaces");
    if state_workspaces.exists() {
        return Ok(state_workspaces);
    }
    let legacy_workspaces = base_dir.join("data").join("workspaces");
    if legacy_workspaces.exists() {
        return Ok(legacy_workspaces);
    }
    crate::utils::security::validate_path(base_dir, "data/state/workspaces")
        .map(|path| path.to_path_buf())
        .or_else(|_| Ok(state_workspaces))
}

/// Robustly resolves the path to an agent's memory store by scanning workspaces.
#[cfg(feature = "vector-memory")]
fn resolve_agent_memory_path(
    base_dir: &std::path::Path,
    agent_id: &str,
) -> Option<std::path::PathBuf> {
    let _safe_agent_id = crate::utils::security::sanitize_id(agent_id);
    let workspaces_dir = workspaces_root(base_dir).ok()?;

    if !workspaces_dir.exists() {
        return None;
    }

    // Single-pass resolution using recursive searching or shallow walking
    if let Ok(entries) = std::fs::read_dir(&workspaces_dir) {
        for entry in entries.flatten() {
            let entry_path = entry.path();
            if entry_path.is_dir() {
                let agents_base = entry_path.join("agents");
                if let Ok(valid_agent_dir) =
                    crate::utils::security::validate_path(&agents_base, &_safe_agent_id)
                {
                    let potential_path = valid_agent_dir.join("memory.lance");
                    if potential_path.exists() {
                        return Some(potential_path);
                    }
                }
            }
        }
    }
    None
}

/// Lists all valid agent memory stores (agent_id, db_path) across all clusters and workspaces.
#[cfg(feature = "vector-memory")]
fn list_all_memory_stores(base_dir: &std::path::Path) -> Vec<(String, std::path::PathBuf)> {
    let mut stores = Vec::new();
    let workspaces_dir = match workspaces_root(base_dir) {
        Ok(d) => d,
        Err(_) => return stores,
    };

    if !workspaces_dir.exists() {
        return stores;
    }

    if let Ok(workspace_entries) = std::fs::read_dir(&workspaces_dir) {
        for workspace in workspace_entries.flatten() {
            let agents_dir = workspace.path().join("agents");
            if agents_dir.exists() {
                if let Ok(agent_entries) = std::fs::read_dir(&agents_dir) {
                    for agent in agent_entries.flatten() {
                        let agent_id = agent.file_name().to_string_lossy().to_string();
                        let db_path = agent.path().join("memory.lance");
                        if db_path.exists() {
                            stores.push((agent_id, db_path));
                        }
                    }
                }
            }
        }
    }
    stores
}

#[cfg(feature = "vector-memory")]
fn list_all_memory_paths(base_dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    list_all_memory_stores(base_dir)
        .into_iter()
        .map(|(_, p)| p)
        .collect()
}

/// A single entry retrieved from the agent's long-term vector database.
#[allow(dead_code)]
#[derive(Serialize)]
pub struct MemoryEntry {
    /// Semantic Row ID.
    pub id: String,
    /// The actual text content of the memory.
    pub text: String,
    /// Originating mission ID.
    pub mission_id: String,
    /// Unix timestamp of creation.
    pub timestamp: i64,
}

#[cfg(feature = "vector-memory")]
fn memory_entries_from_batch(
    batch: &arrow_array::RecordBatch,
) -> Result<Vec<MemoryEntry>, AppError> {
    use arrow_array::{Int64Array, StringArray};

    let id_col = batch
        .column_by_name("id")
        .and_then(|c| c.as_any().downcast_ref::<StringArray>())
        .ok_or_else(|| {
            AppError::InternalServerError("Missing 'id' column in memory batch".to_string())
        })?;

    let text_col = batch
        .column_by_name("text")
        .and_then(|c| c.as_any().downcast_ref::<StringArray>())
        .ok_or_else(|| {
            AppError::InternalServerError("Missing 'text' column in memory batch".to_string())
        })?;

    let mission_col = batch
        .column_by_name("mission_id")
        .and_then(|c| c.as_any().downcast_ref::<StringArray>())
        .ok_or_else(|| {
            AppError::InternalServerError("Missing 'mission_id' column in memory batch".to_string())
        })?;

    let ts_col = batch
        .column_by_name("timestamp")
        .and_then(|c| c.as_any().downcast_ref::<Int64Array>())
        .ok_or_else(|| {
            AppError::InternalServerError("Missing 'timestamp' column in memory batch".to_string())
        })?;

    let mut entries = Vec::with_capacity(batch.num_rows());
    for i in 0..batch.num_rows() {
        entries.push(MemoryEntry {
            id: id_col.value(i).to_string(),
            text: text_col.value(i).to_string(),
            mission_id: mission_col.value(i).to_string(),
            timestamp: ts_col.value(i),
        });
    }
    Ok(entries)
}

/// Standardized response for agent memory retrieval.
#[allow(dead_code)]
#[derive(Serialize)]
pub struct MemoryResponse {
    /// Request status ("success", "error").
    pub status: String,
    /// List of retrieved memory entries.
    pub entries: Vec<MemoryEntry>,
}

/// Request payload for persisting new semantic memories.
#[allow(dead_code)]
#[derive(serde::Deserialize)]
pub struct SaveMemoryRequest {
    /// The raw text content to be vectorized and stored.
    pub text: String,
}

/// GET /v1/agents/:agent_id/memories
///
/// Retrieves semantic memories for a specific agent by scanning its local
/// workspace's LanceDB vector store.
///
/// @docs API_REFERENCE:GetAgentMemory
#[cfg(feature = "vector-memory")]
pub async fn get_agent_memory(
    Path(agent_id): Path<String>,
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, AppError> {
    let base_dir = state.base_dir.clone();
    let agent_id_for_resolve = agent_id.clone();
    let memory_path = tokio::task::spawn_blocking(move || {
        resolve_agent_memory_path(&base_dir, &agent_id_for_resolve)
    })
    .await
    .map_err(|e| AppError::InternalServerError(e.to_string()))?;

    let memory_path = match memory_path {
        Some(path) => path,
        None => {
            if !state.registry.agents.contains_key(&agent_id) {
                return Err(AppError::NotFound(format!("Agent {} not found", agent_id)));
            }
            return Ok((
                StatusCode::OK,
                Json(MemoryResponse {
                    status: "uninitialized".to_string(),
                    entries: vec![],
                }),
            ));
        }
    };

    let path_str = memory_path.to_string_lossy().to_string();

    match VectorMemory::connect(&path_str, "memories").await {
        Ok(memory) => {
            memory.ensure_table().await.map_err(|e| {
                tracing::error!("LanceDB ensure_table failed for agent {}: {}", agent_id, e);
                AppError::InternalServerError(format!("Memory table initialization failed: {}", e))
            })?;

            let conn = lancedb::connect(&format!("file://{}", path_str))
                .execute()
                .await
                .map_err(|e| {
                    AppError::InternalServerError(format!("Memory connect failed: {}", e))
                })?;

            let table =
                conn.open_table("memories").execute().await.map_err(|e| {
                    AppError::InternalServerError(format!("Open table failed: {}", e))
                })?;

            let mut results = table
                .query()
                .limit(100)
                .execute()
                .await
                .map_err(|e| AppError::InternalServerError(format!("Query failed: {}", e)))?;

            let mut entries = Vec::new();
            while let Some(batch_result) = results.next().await {
                if let Ok(batch) = batch_result {
                    if let Ok(mut batch_entries) = memory_entries_from_batch(&batch) {
                        entries.append(&mut batch_entries);
                    }
                }
            }
            entries.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
            return Ok((
                StatusCode::OK,
                Json(MemoryResponse {
                    status: "success".to_string(),
                    entries,
                }),
            ));
        }
        Err(e) => {
            tracing::error!("Failed to connect to memory: {}", e);
            Err(AppError::InternalServerError(format!(
                "Failed to connect to memory: {}",
                e
            )))
        }
    }
}

/// DELETE /v1/agents/:agent_id/memories/:row_id
#[cfg(feature = "vector-memory")]
pub async fn delete_agent_memory(
    Path((agent_id, row_id)): Path<(String, String)>,
    State(state): State<Arc<AppState>>,
    _admin: crate::middleware::auth::RequireAdmin,
) -> Result<impl IntoResponse, AppError> {
    let memory_path = resolve_agent_memory_path(&state.base_dir, &agent_id)
        .ok_or_else(|| AppError::NotFound(format!("Memory for agent {} not found", agent_id)))?;

    let path_str = memory_path.to_string_lossy().to_string();

    let conn = lancedb::connect(&format!("file://{}", path_str))
        .execute()
        .await
        .map_err(|e| AppError::InternalServerError(format!("Memory connect failed: {}", e)))?;

    let table = conn
        .open_table("memories")
        .execute()
        .await
        .map_err(|e| AppError::InternalServerError(format!("Open table failed: {}", e)))?;

    let escaped_row_id = escape_lancedb_string_literal(&row_id);
    let predicate = format!("id = '{}'", escaped_row_id);
    table
        .delete(&predicate)
        .await
        .map_err(|e| AppError::InternalServerError(format!("Failed to delete record: {}", e)))?;

    Ok((
        StatusCode::OK,
        Json(serde_json::json!({"status": "success"})),
    ))
}

/// POST /v1/agents/:agent_id/memories
#[cfg(feature = "vector-memory")]
pub async fn save_agent_memory(
    Path(agent_id): Path<String>,
    State(state): State<Arc<AppState>>,
    _admin: crate::middleware::auth::RequireAdmin,
    Json(payload): Json<SaveMemoryRequest>,
) -> Result<impl IntoResponse, AppError> {
    let cluster_id = std::env::var("CLUSTER_ID").unwrap_or_else(|_| "default".to_string());
    let _safe_cluster_id = crate::utils::security::sanitize_id(&cluster_id);

    // Drop DashMap guard before awaiting provider resolution
    let provider_context = {
        let agent_ctx = state
            .registry
            .agents
            .get(&agent_id)
            .ok_or_else(|| AppError::NotFound(format!("Agent {} not found", agent_id)))?;
        agent_ctx.resolve_provider_context(state.base_dir.clone(), Some(&cluster_id))?
    };

    // Use unified provider abstraction
    let runner = crate::agent::runner::AgentRunner::new(state.clone());
    let provider = runner
        .resolve_provider(&provider_context, (*state.resources.http_client).clone())
        .await;
    let embedding = provider
        .embed(&payload.text)
        .await
        .map_err(|e| AppError::InternalServerError(format!("Embedding failed: {}", e)))?;

    // Sanitize agent_id for path safety
    let safe_id = crate::utils::security::sanitize_id(&agent_id);

    // Security (Alert #25): Anchor the path construction and validate against workspace boundaries
    let agents_base = workspaces_root(&state.base_dir)?
        .join(&_safe_cluster_id)
        .join("agents");

    let agent_dir = crate::utils::security::validate_path(&agents_base, &safe_id)
        .map_err(|e| AppError::BadRequest(format!("Invalid agent path: {}", e)))?;

    tokio::fs::create_dir_all(&agent_dir)
        .await
        .map_err(|e| AppError::InternalServerError(format!("Failed to create directory: {}", e)))?;
    let path = agent_dir.join("memory.lance");
    let path_str = path.to_string_lossy().to_string();

    match VectorMemory::connect(&path_str, "memories").await {
        Ok(memory) => {
            let id = uuid::Uuid::new_v4().to_string();
            memory
                .add_memory(&id, &payload.text, "manual", embedding)
                .await
                .map_err(|e| {
                    AppError::InternalServerError(format!("Failed to persist memory: {}", e))
                })?;

            Ok((
                StatusCode::OK,
                Json(serde_json::json!({"status": "success", "id": id})),
            ))
        }
        Err(e) => {
            tracing::error!("Failed to connect to memory: {}", e);
            Err(AppError::InternalServerError(
                "Failed to connect to memory store".to_string(),
            ))
        }
    }
}

#[allow(dead_code)]
#[derive(serde::Deserialize)]
pub struct SearchRequest {
    pub query: String,
    /// Optional mission ID to provide contextual boost (affinity Tier 1).
    pub mission_id: Option<String>,
    /// Optional agent ID to restrict search scope to a specific agent's memory store.
    pub agent_id: Option<String>,
}

/// GET /v1/search/memory?query=...&mission_id=...&agent_id=...
#[cfg(feature = "vector-memory")]
pub async fn global_search(
    State(state): State<Arc<AppState>>,
    axum::extract::Query(params): axum::extract::Query<SearchRequest>,
) -> Result<impl IntoResponse, AppError> {
    if params.query.is_empty() {
        return Ok((
            StatusCode::OK,
            Json(serde_json::json!({
                "status": "success",
                "entries": []
            })),
        ));
    }

    let runner = crate::agent::runner::AgentRunner::new(state.clone());
    let mut all_results = Vec::new();
    let scoring_config = crate::types::rag_scoring::ScoringConfig::default();

    if let Some(ref requested_agent_id) = params.agent_id {
        // Scoped search for a single target agent (drop DashMap guard before awaiting)
        let safe_agent_id = crate::utils::security::sanitize_id(requested_agent_id);
        let provider_context = {
            let agent_ctx =
                state.registry.agents.get(&safe_agent_id).ok_or_else(|| {
                    AppError::NotFound(format!("Agent {} not found", safe_agent_id))
                })?;
            agent_ctx.resolve_provider_context(state.base_dir.clone(), None)?
        };
        let provider = runner
            .resolve_provider(&provider_context, (*state.resources.http_client).clone())
            .await;

        let query_vec = provider.embed(&params.query).await.map_err(|e| {
            AppError::InternalServerError(format!("Search embedding failed: {}", e))
        })?;

        let all_stores = list_all_memory_stores(&state.base_dir);
        for (store_agent_id, db_path) in all_stores {
            if store_agent_id != safe_agent_id {
                continue;
            }

            match VectorMemory::connect(&db_path.to_string_lossy(), "memories").await {
                Ok(mem) => match mem.search_knowledge_full(query_vec.clone(), 5).await {
                    Ok(hits) => {
                        for mut hit in hits {
                            let mfs = crate::types::rag_scoring::calculate_mfs(
                                hit.distance,
                                &hit.mission_id,
                                params.mission_id.as_deref(),
                                hit.timestamp,
                                &scoring_config,
                            );
                            hit.score = Some(mfs);
                            all_results.push(hit);
                        }
                    }
                    Err(e) => {
                        tracing::warn!(
                            "Failed to search vector memory at {}: {}",
                            db_path.display(),
                            e
                        );
                    }
                },
                Err(e) => {
                    tracing::warn!(
                        "Failed to connect to vector memory at {}: {}",
                        db_path.display(),
                        e
                    );
                }
            }
        }
    } else {
        // Global search across all stores: group stores by agent_id and embed with matching provider
        let all_stores = list_all_memory_stores(&state.base_dir);
        let mut agent_query_vecs: std::collections::HashMap<String, Vec<f32>> =
            std::collections::HashMap::new();

        for (store_agent_id, db_path) in all_stores {
            let query_vec = if let Some(v) = agent_query_vecs.get(&store_agent_id) {
                v.clone()
            } else {
                let provider_context = {
                    let Some(agent_ctx) = state.registry.agents.get(&store_agent_id) else {
                        tracing::warn!(
                            "Agent {} for memory store at {} not found in registry, skipping",
                            store_agent_id,
                            db_path.display()
                        );
                        continue;
                    };
                    match agent_ctx.resolve_provider_context(state.base_dir.clone(), None) {
                        Ok(ctx) => ctx,
                        Err(e) => {
                            tracing::warn!(
                                "Failed to resolve provider context for agent {}: {}",
                                store_agent_id,
                                e
                            );
                            continue;
                        }
                    }
                };
                let provider = runner
                    .resolve_provider(&provider_context, (*state.resources.http_client).clone())
                    .await;

                match provider.embed(&params.query).await {
                    Ok(v) => {
                        agent_query_vecs.insert(store_agent_id.clone(), v.clone());
                        v
                    }
                    Err(e) => {
                        tracing::warn!(
                            "Failed to embed search query for agent {}: {}",
                            store_agent_id,
                            e
                        );
                        continue;
                    }
                }
            };

            match VectorMemory::connect(&db_path.to_string_lossy(), "memories").await {
                Ok(mem) => match mem.search_knowledge_full(query_vec, 5).await {
                    Ok(hits) => {
                        for mut hit in hits {
                            let mfs = crate::types::rag_scoring::calculate_mfs(
                                hit.distance,
                                &hit.mission_id,
                                params.mission_id.as_deref(),
                                hit.timestamp,
                                &scoring_config,
                            );
                            hit.score = Some(mfs);
                            all_results.push(hit);
                        }
                    }
                    Err(e) => {
                        tracing::warn!(
                            "Failed to search vector memory at {}: {}",
                            db_path.display(),
                            e
                        );
                    }
                },
                Err(e) => {
                    tracing::warn!(
                        "Failed to connect to vector memory at {}: {}",
                        db_path.display(),
                        e
                    );
                }
            }
        }
    }

    // Sort by final score descending
    all_results.sort_by(|a, b| {
        let score_a = a.score.as_ref().map(|s| s.final_score).unwrap_or(0.0);
        let score_b = b.score.as_ref().map(|s| s.final_score).unwrap_or(0.0);
        score_b
            .partial_cmp(&score_a)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    Ok((
        StatusCode::OK,
        Json(serde_json::json!({
            "status": "success",
            "entries": all_results
        })),
    ))
}

#[derive(serde::Deserialize)]
pub struct Bm25SearchQuery {
    pub q: String,
    pub limit: Option<usize>,
}

/// Shared cached BM25 engine registry keyed by root directories so the 30s TTL index
/// cache is reused across requests rather than rebuilt per HTTP call.
fn get_cached_bm25_engine(
    root_dirs: Vec<std::path::PathBuf>,
) -> Arc<crate::services::bm25_memory::Bm25MemoryEngine> {
    static BM25_ENGINES: once_cell::sync::Lazy<
        parking_lot::Mutex<
            std::collections::HashMap<
                Vec<std::path::PathBuf>,
                Arc<crate::services::bm25_memory::Bm25MemoryEngine>,
            >,
        >,
    > = once_cell::sync::Lazy::new(|| parking_lot::Mutex::new(std::collections::HashMap::new()));

    let mut guard = BM25_ENGINES.lock();
    if guard.len() > 16 && !guard.contains_key(&root_dirs) {
        guard.clear();
    }
    guard
        .entry(root_dirs.clone())
        .or_insert_with(|| {
            Arc::new(crate::services::bm25_memory::Bm25MemoryEngine::new(
                root_dirs,
            ))
        })
        .clone()
}

/// ### ⚡ BM25 Lexical Memory Search Endpoint
/// Performs zero-cloud, sub-millisecond BM25 relevance search over `.agent/memory/`, `directives/`, and `docs/`.
pub async fn bm25_search_handler(
    Query(query): Query<Bm25SearchQuery>,
) -> Result<impl IntoResponse, AppError> {
    let limit = query.limit.unwrap_or(10).clamp(1, 100);
    let root_dirs = vec![
        std::path::PathBuf::from(".agent/memory"),
        std::path::PathBuf::from("directives"),
        std::path::PathBuf::from("docs"),
    ];

    let engine = get_cached_bm25_engine(root_dirs);
    let q = query.q.clone();
    let results = tokio::task::spawn_blocking(move || engine.search(&q, limit))
        .await
        .map_err(|e| AppError::InternalServerError(format!("BM25 search task failed: {e}")))?;

    Ok((
        StatusCode::OK,
        Json(serde_json::json!({
            "status": "success",
            "count": results.len(),
            "query": query.q,
            "results": results,
        })),
    ))
}

/// ### 🕸️ Markdown Memory Graph Export Endpoint
/// Returns a JSON export of the Markdown Multi-Parent DAG (inclusion links and cross-references)
/// formatted for the Neural Map visualizer (`Neural_Map.tsx`).
pub async fn get_markdown_memory_graph_handler(
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, AppError> {
    let base_memory = state.resources.base_dir.join(".agent").join("memory");
    let memory_dir = if base_memory.exists() {
        base_memory
    } else {
        std::path::PathBuf::from(".agent/memory")
    };
    let export = tokio::task::spawn_blocking(move || {
        crate::intelligence::markdown_graph::MarkdownMemoryGraph::build_from_directory(&memory_dir)
            .map(|graph| graph.export_graph())
    })
    .await
    .map_err(|e| AppError::InternalServerError(format!("Memory graph task failed: {e}")))?
    .map_err(|e| AppError::InternalServerError(format!("Failed to build memory graph: {e}")))?;

    Ok((
        StatusCode::OK,
        Json(serde_json::json!({
            "status": "success",
            "source": "markdown_concept_notes",
            "nodes": export.nodes,
            "edges": export.edges,
            "node_count": export.nodes.len(),
            "edge_count": export.edges.len(),
        })),
    ))
}

#[derive(Debug, Deserialize)]
pub struct HybridSearchQuery {
    pub q: String,
    pub top_k: Option<usize>,
}

/// GET /v1/memory/search/hybrid
///
/// Executes a three-way hybrid retrieval (BM25 + TrustGraph + Knowledge Store)
/// and fuses results via Reciprocal Rank Fusion (RRF).
pub async fn hybrid_rag_search_handler(
    Query(query): Query<HybridSearchQuery>,
    State(state): State<Arc<AppState>>,
) -> Result<impl IntoResponse, AppError> {
    use crate::services::rag_fusion::{fuse_search_results, RagCandidate, RagEngineWeights};
    let top_k = query.top_k.unwrap_or(10).clamp(1, 100);
    let weights = RagEngineWeights::default();

    if query.q.trim().is_empty() {
        return Ok((
            StatusCode::OK,
            Json(serde_json::json!({
                "status": "success",
                "query": query.q,
                "count": 0,
                "results": []
            })),
        ));
    }

    // 1. BM25 Retrieval (scoped to curated knowledge roots, offloaded via spawn_blocking)
    let root_dirs = vec![
        state.resources.base_dir.join(".agent").join("memory"),
        state.resources.base_dir.join("directives"),
        state.resources.base_dir.join("docs"),
    ];
    let bm25_engine = get_cached_bm25_engine(root_dirs);
    let q = query.q.clone();
    let bm25_limit = top_k.saturating_mul(2);
    let bm25_hits = tokio::task::spawn_blocking(move || bm25_engine.search(&q, bm25_limit))
        .await
        .map_err(|e| AppError::InternalServerError(format!("BM25 hybrid task failed: {e}")))?;
    let bm25_candidates: Vec<RagCandidate> = bm25_hits
        .into_iter()
        .map(|hit| RagCandidate {
            id: hit.file_path,
            title: hit.title,
            content: hit.snippet,
            relative_path: Some(hit.relative_path),
            source: "bm25".to_string(),
            metadata: None,
        })
        .collect();

    // 2. TrustGraph Retrieval
    let search_pattern = format!("%{}%", query.q);
    let graph_rows = sqlx::query(
        "SELECT id, name, type, description FROM graph_entities WHERE name LIKE ? OR description LIKE ? LIMIT ?"
    )
    .bind(&search_pattern)
    .bind(&search_pattern)
    .bind((top_k * 2) as i64)
    .fetch_all(&state.resources.pool)
    .await
    .unwrap_or_default();

    let graph_candidates: Vec<RagCandidate> = graph_rows
        .into_iter()
        .map(|row| {
            use sqlx::Row;
            let id: String = row.get("id");
            let name: String = row.get("name");
            let node_type: String = row.get("type");
            let desc: Option<String> = row.get("description");
            RagCandidate {
                id,
                title: format!("[{}] {}", node_type, name),
                content: desc.unwrap_or_default(),
                relative_path: None,
                source: "trustgraph".to_string(),
                metadata: Some(serde_json::json!({"type": node_type})),
            }
        })
        .collect();

    // 3. Knowledge / Memory Retrieval
    let mem_rows = match sqlx::query(
        "SELECT id, title, topic, text FROM knowledge_store_meta
         WHERE (title LIKE ? OR text LIKE ? OR topic LIKE ?)
           AND (ttl IS NULL OR ttl > unixepoch())
         LIMIT ?",
    )
    .bind(&search_pattern)
    .bind(&search_pattern)
    .bind(&search_pattern)
    .bind((top_k * 2) as i64)
    .fetch_all(&state.resources.pool)
    .await
    {
        Ok(rows) => rows,
        Err(e) => {
            tracing::warn!(
                "⚠️ [Memory] Hybrid knowledge_store_meta query failed: {}",
                e
            );
            Vec::new()
        }
    };

    let knowledge_candidates: Vec<RagCandidate> = mem_rows
        .into_iter()
        .map(|row| {
            use sqlx::Row;
            let id: String = row.try_get("id").unwrap_or_default();
            let title: Option<String> = row.try_get("title").ok().flatten();
            let topic: String = row
                .try_get("topic")
                .unwrap_or_else(|_| "general".to_string());
            let text: Option<String> = row.try_get("text").ok().flatten();
            let display_title = match title.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                Some(t) => format!("[{}] {}", topic, t),
                None => format!("[{}] {}", topic, id),
            };
            RagCandidate {
                id,
                title: display_title,
                content: text.unwrap_or_default(),
                relative_path: None,
                source: "knowledge".to_string(),
                metadata: Some(serde_json::json!({"topic": topic})),
            }
        })
        .collect();

    // 4. Fuse with Reciprocal Rank Fusion
    let fused = fuse_search_results(
        &knowledge_candidates,
        &bm25_candidates,
        &graph_candidates,
        &weights,
        top_k,
    );

    Ok((
        StatusCode::OK,
        Json(serde_json::json!({
            "status": "success",
            "query": query.q,
            "sources": ["bm25", "trustgraph", "knowledge_meta"],
            "count": fused.len(),
            "results": fused
        })),
    ))
}

#[cfg(test)]
mod tests {
    use super::{escape_lancedb_string_literal, workspaces_root};

    #[test]
    fn escapes_single_quotes_for_predicate_safety() {
        assert_eq!(escape_lancedb_string_literal("abc"), "abc");
        assert_eq!(escape_lancedb_string_literal("a'b"), "a''b");
        assert_eq!(
            escape_lancedb_string_literal("x' OR 1=1 --"),
            "x'' OR 1=1 --"
        );
    }

    #[test]
    fn workspaces_root_anchors_under_base_dir() {
        let temp_dir = tempfile::tempdir().unwrap();
        let base_dir = temp_dir.path().to_path_buf();

        let expected_dir = base_dir.join("data").join("workspaces");
        std::fs::create_dir_all(&expected_dir).unwrap();
        let expected = expected_dir.canonicalize().unwrap();

        assert_eq!(
            workspaces_root(&base_dir).unwrap().canonicalize().unwrap(),
            expected
        );
    }

    #[test]
    fn test_search_request_deserialization_with_agent_id() {
        let json_with_agent =
            r#"{"query":"find something","mission_id":"m-1","agent_id":"agent-alpha"}"#;
        let req: super::SearchRequest = serde_json::from_str(json_with_agent).unwrap();
        assert_eq!(req.query, "find something");
        assert_eq!(req.mission_id, Some("m-1".to_string()));
        assert_eq!(req.agent_id, Some("agent-alpha".to_string()));

        let json_without_agent = r#"{"query":"global query"}"#;
        let req2: super::SearchRequest = serde_json::from_str(json_without_agent).unwrap();
        assert_eq!(req2.query, "global query");
        assert_eq!(req2.agent_id, None);
    }

    #[tokio::test]
    #[cfg(feature = "vector-memory")]
    async fn test_get_agent_memory_registry_check_and_uninitialized() {
        use crate::state::AppState;
        use axum::extract::{Path, State};
        use std::sync::Arc;

        let state = Arc::new(AppState::new_mock().await);

        // 1. Non-existent agent must return NotFound (404)
        let non_existent_result = super::get_agent_memory(
            Path("non-existent-agent-xyz".to_string()),
            State(state.clone()),
        )
        .await;
        assert!(matches!(
            non_existent_result,
            Err(crate::error::AppError::NotFound(_))
        ));

        // 2. Register an agent without initialized memory directory
        let agent = crate::agent::types::EngineAgent {
            identity: crate::agent::types::AgentIdentity {
                id: "test-agent-init".to_string(),
                name: "Tester".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };
        state
            .registry
            .agents
            .insert("test-agent-init".to_string(), agent);

        let registered_result =
            super::get_agent_memory(Path("test-agent-init".to_string()), State(state)).await;
        assert!(registered_result.is_ok());
        let response = registered_result.unwrap().into_response();
        assert_eq!(response.status(), axum::http::StatusCode::OK);
    }

    #[tokio::test]
    async fn test_hybrid_rag_search_retrieves_knowledge_store_meta_text_column() {
        use axum::extract::{Query, State};
        use axum::response::IntoResponse;
        use std::sync::Arc;

        let state = Arc::new(crate::state::AppState::new_minimal_mock().await);
        sqlx::query(
            "INSERT INTO knowledge_store_meta (id, text, content_hash, topic, confidence, human_confirmed, created_at, updated_at, title)
             VALUES ('ks-hybrid-1', 'Quantum lattice backup recovery protocol', 'hash-qlb-1', 'architecture', 0.9, 1, 1700000000, 1700000000, NULL)",
        )
        .execute(&state.resources.pool)
        .await
        .unwrap();

        let resp = super::hybrid_rag_search_handler(
            Query(super::HybridSearchQuery {
                q: "Quantum lattice".to_string(),
                top_k: Some(5),
            }),
            State(state),
        )
        .await
        .expect("hybrid search must succeed")
        .into_response();

        assert_eq!(resp.status(), axum::http::StatusCode::OK);
        let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024)
            .await
            .unwrap();
        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let results = body["results"].as_array().expect("results array");
        assert!(
            results.iter().any(|r| r["id"] == "ks-hybrid-1"),
            "expected knowledge_store_meta entry in hybrid results, got {:?}",
            body
        );
    }
}
