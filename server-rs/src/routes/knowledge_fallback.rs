//! @docs ARCHITECTURE:IKS
//!
//! ### AI Context Alignment
//! - **Subsystem**: Sovereign Engine / HTTP Routes / knowledge_fallback
//!
//! ### ⚠️ Invariants & Non-Negotiables
//! - `[Structural]` Type-safe state handling and bounded execution without unhandled panics.
//!
//! ### 🔍 Debugging & Observability
//! - **Local Errors**: `AppError::BadRequest`, `AppError::InternalServerError`
//! - **Telemetry Targets**: none declared
//! - **Witness Tests**: `server-rs/src/agent/knowledge_store/tests.rs`

use crate::agent::knowledge_store::types::{AddKnowledgeRequest, KnowledgeEntry};
use crate::agent::knowledge_store::KnowledgeStore;
use crate::error::AppError;
use crate::state::AppState;
use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Deserialize)]
pub struct ListKnowledgeParams {
    pub topic: Option<String>,
    pub cluster_id: Option<String>,
    pub concept_type: Option<String>,
    pub limit: Option<i64>,
    pub offset: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct KnowledgeWriteResponse {
    pub id: String,
    pub dedup_hit: bool,
}

#[derive(Debug, Deserialize)]
pub struct FallbackSearchQuery {
    pub q: Option<String>,
    pub limit: Option<i64>,
}

/// GET /knowledge (SQLite Fallback)
pub async fn list_knowledge_fallback(
    State(state): State<Arc<AppState>>,
    Query(params): Query<ListKnowledgeParams>,
) -> Result<Json<Vec<KnowledgeEntry>>, AppError> {
    let limit = params.limit.unwrap_or(50).clamp(1, 200);
    let offset = params.offset.unwrap_or(0).max(0);
    let store = KnowledgeStore::new(state.resources.pool.clone());
    let entries = store
        .list(
            params.topic.as_deref(),
            params.cluster_id.as_deref(),
            params.concept_type.as_deref(),
            limit,
            offset,
        )
        .await?;
    Ok(Json(entries))
}

/// GET /knowledge/search (SQLite Fallback)
pub async fn search_knowledge_fallback(
    State(state): State<Arc<AppState>>,
    Query(params): Query<FallbackSearchQuery>,
) -> Result<Json<Vec<KnowledgeEntry>>, AppError> {
    let limit = params.limit.unwrap_or(10).clamp(1, 100);
    let query_str = params.q.unwrap_or_default();
    let pattern = format!("%{}%", query_str);

    let rows = sqlx::query(
        r#"SELECT id, text, content_hash, topic, cluster_id, source_node_id,
                  source_agent_id, confidence, ttl, human_confirmed,
                  created_at, access_count,
                  concept_type, title, description, resource_uri, tags, security_tier, parent_id
           FROM knowledge_store_meta
           WHERE (title LIKE ? OR text LIKE ? OR topic LIKE ? OR description LIKE ?)
             AND (ttl IS NULL OR ttl > unixepoch())
           ORDER BY confidence DESC, created_at DESC
           LIMIT ?"#,
    )
    .bind(&pattern)
    .bind(&pattern)
    .bind(&pattern)
    .bind(&pattern)
    .bind(limit)
    .fetch_all(&state.resources.pool)
    .await
    .map_err(|e| AppError::InternalServerError(format!("[IKS-Fallback] Search failed: {}", e)))?;

    let entries = rows
        .into_iter()
        .map(KnowledgeStore::entry_from_row)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| {
            AppError::InternalServerError(format!("[IKS-Fallback] Decode failed: {}", e))
        })?;

    Ok(Json(entries))
}

/// GET /knowledge/{id}/peers (SQLite Fallback)
pub async fn get_knowledge_peers_fallback(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(params): Query<ListKnowledgeParams>,
) -> Result<Json<Vec<KnowledgeEntry>>, AppError> {
    let limit = params.limit.unwrap_or(5).clamp(1, 100) as usize;
    let store = KnowledgeStore::new(state.resources.pool.clone());
    let target = store.get_by_id_internal(&id, false).await?;

    let peers = if let Some(entry) = target {
        let same_concept = store
            .list(None, None, Some(&entry.concept_type), (limit + 1) as i64, 0)
            .await?;
        same_concept
            .into_iter()
            .filter(|e| e.id != id)
            .take(limit)
            .collect()
    } else {
        Vec::new()
    };

    Ok(Json(peers))
}

/// POST /knowledge/{id}/confirm (SQLite Fallback)
pub async fn confirm_knowledge_fallback(
    State(state): State<Arc<AppState>>,
    _admin: crate::middleware::auth::RequireAdmin,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    let store = KnowledgeStore::new(state.resources.pool.clone());
    store.confirm(&id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// DELETE /knowledge/{id} (SQLite Fallback)
#[derive(Debug, Deserialize)]
pub struct DeleteParams {
    pub force: Option<bool>,
}

pub async fn delete_knowledge_fallback(
    State(state): State<Arc<AppState>>,
    _admin: crate::middleware::auth::RequireAdmin,
    Path(id): Path<String>,
    Query(params): Query<DeleteParams>,
) -> Result<StatusCode, AppError> {
    let store = KnowledgeStore::new(state.resources.pool.clone());
    let force = params.force.unwrap_or(false);
    store.remove(&id, force).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// POST /knowledge (SQLite Fallback)
pub async fn write_knowledge_fallback(
    State(state): State<Arc<AppState>>,
    _admin: crate::middleware::auth::RequireAdmin,
    Json(req): Json<AddKnowledgeRequest>,
) -> Result<(StatusCode, Json<KnowledgeWriteResponse>), AppError> {
    let store = KnowledgeStore::new(state.resources.pool.clone());
    let hash = KnowledgeStore::sha256_hash(&req.topic, req.cluster_id.as_deref(), &req.text);
    let dedup_hit = store.get_by_hash(&hash).await?.is_some();

    let entry = store
        .add_entry(req, (*state.resources.http_client).clone())
        .await?;

    let status = if dedup_hit {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };

    Ok((
        status,
        Json(KnowledgeWriteResponse {
            id: entry.id,
            dedup_hit,
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_write_knowledge_fallback_enforces_bounds_and_confidence_clamp() {
        let state = Arc::new(AppState::new_minimal_mock().await);

        // 1. Empty text must be rejected with BadRequest
        let empty_req = AddKnowledgeRequest {
            text: "   ".to_string(),
            topic: "security".to_string(),
            cluster_id: None,
            source_node_id: None,
            source_agent_id: Some("agent-1".to_string()),
            confidence: Some(1.0),
            ttl_days: Some(30),
            concept_type: None,
            title: None,
            description: None,
            resource_uri: None,
            tags: None,
            security_tier: None,
            parent_id: None,
        };
        assert!(matches!(
            write_knowledge_fallback(
                State(state.clone()),
                crate::middleware::auth::RequireAdmin,
                Json(empty_req)
            )
            .await,
            Err(AppError::BadRequest(_))
        ));

        // 2. Out-of-bounds ttl_days must be rejected without overflowing i64
        let overflow_req = AddKnowledgeRequest {
            text: "Valid knowledge fact".to_string(),
            topic: "security".to_string(),
            cluster_id: None,
            source_node_id: None,
            source_agent_id: Some("agent-1".to_string()),
            confidence: Some(1.0),
            ttl_days: Some(i64::MAX),
            concept_type: None,
            title: None,
            description: None,
            resource_uri: None,
            tags: None,
            security_tier: None,
            parent_id: None,
        };
        assert!(matches!(
            write_knowledge_fallback(
                State(state.clone()),
                crate::middleware::auth::RequireAdmin,
                Json(overflow_req)
            )
            .await,
            Err(AppError::BadRequest(_))
        ));

        // 3. Unconfirmed agent write with confidence 1.0 must clamp to MAX_UNCONFIRMED_CONFIDENCE (0.80)
        let clamp_req = AddKnowledgeRequest {
            text: "Unconfirmed agent claim".to_string(),
            topic: "security".to_string(),
            cluster_id: None,
            source_node_id: None,
            source_agent_id: Some("agent-1".to_string()),
            confidence: Some(1.0),
            ttl_days: Some(30),
            concept_type: None,
            title: None,
            description: None,
            resource_uri: None,
            tags: None,
            security_tier: Some("invalid-tier".to_string()),
            parent_id: None,
        };
        let (status, Json(resp)) = write_knowledge_fallback(
            State(state.clone()),
            crate::middleware::auth::RequireAdmin,
            Json(clamp_req),
        )
        .await
        .expect("valid write should succeed");
        assert_eq!(status, StatusCode::CREATED);
        assert!(!resp.dedup_hit);

        let store = KnowledgeStore::new(state.resources.pool.clone());
        let saved = store
            .get_by_id_internal(&resp.id, false)
            .await
            .unwrap()
            .expect("saved entry must exist");
        assert!(
            (saved.confidence - crate::agent::knowledge_store::types::MAX_UNCONFIRMED_CONFIDENCE)
                .abs()
                < 1e-5,
            "expected clamped confidence 0.80, got {}",
            saved.confidence
        );
        assert_eq!(saved.security_tier, "BRONZE_ADHOC");
    }
}
