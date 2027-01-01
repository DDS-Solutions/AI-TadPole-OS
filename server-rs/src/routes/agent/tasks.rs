//! @docs ARCHITECTURE:Gateways
//!
//! ### AI Context Alignment
//! - **Subsystem**: Sovereign Engine / HTTP Routes / Agent Tasks
//! - **Primary Entrypoints**: `send_task`, `spawn_agent_runner`, `register_agent_runner`, `validate_agent_preflight`, `claim_task_request`
//!
//! ### 🔍 Debugging & Observability
//! - **Local Errors**: `AppError`
//! - **Telemetry Targets**: `[Gateway]`
//!
//! ### AI Assist Note
//! - Keep cancellation ownership and usage persistence aligned with the existing execution paths.

use super::models::{DEDUP_CACHE_PRUNE_SECS, DEDUP_WINDOW_SECS, STATUS_SUSPENDED};
use crate::{
    agent::{
        runner::{AgentIdentity, AgentRunner, PLANE2_DEPARTMENT_MARKER},
        types::TaskPayload,
    },
    error::AppError,
    state::AppState,
};
use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Parses and validates a W3C traceparent context header or payload string.
/// Format: {version}-{trace_id}-{parent_id}-{trace_flags}
/// Enforces W3C Trace Context v1.0 specifications:
/// - Version 2 hex chars, 'ff' is forbidden
/// - Trace ID 32 hex chars, all-zero forbidden
/// - Parent ID 16 hex chars, all-zero forbidden
/// - Flags 2 hex chars
/// - Version 00 must be exactly 55 characters
pub fn parse_traceparent(raw: &str) -> Option<String> {
    let s = raw.trim();
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() < 4 {
        return None;
    }
    let version = parts[0];
    let trace_id = parts[1];
    let parent_id = parts[2];
    let flags = parts[3];

    if version.len() != 2 || version == "ff" || !version.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    if trace_id.len() != 32
        || trace_id == "00000000000000000000000000000000"
        || !trace_id.chars().all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    if parent_id.len() != 16
        || parent_id == "0000000000000000"
        || !parent_id.chars().all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    if flags.len() != 2 || !flags.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    if version == "00" && (parts.len() != 4 || s.len() != 55) {
        return None;
    }

    Some(s.to_string())
}

pub fn claim_task_request(
    requests: &dashmap::DashMap<String, Instant>,
    key: &str,
    now: Instant,
) -> bool {
    use dashmap::mapref::entry::Entry;
    match requests.entry(key.to_owned()) {
        Entry::Occupied(mut entry) => {
            if now.saturating_duration_since(*entry.get()) < Duration::from_secs(DEDUP_WINDOW_SECS)
            {
                return false;
            }
            entry.insert(now);
        }
        Entry::Vacant(entry) => {
            entry.insert(now);
        }
    }
    true
}

/// RAII Guard that releases the deduplication lock if pre-flight checks fail
/// before the task is successfully dispatched.
struct DedupeClaimGuard<'a> {
    requests: &'a dashmap::DashMap<String, Instant>,
    key: Option<String>,
}

impl<'a> Drop for DedupeClaimGuard<'a> {
    fn drop(&mut self) {
        if let Some(ref key) = self.key {
            self.requests.remove(key);
        }
    }
}

struct ActiveRunnerCleanupGuard {
    state: Arc<AppState>,
    agent_id: String,
    task_id: String,
}

impl Drop for ActiveRunnerCleanupGuard {
    fn drop(&mut self) {
        self.state
            .comms
            .active_runners
            .remove_if(&self.agent_id, |_, stored_runner| {
                stored_runner.task_id == self.task_id
            });
    }
}

/// Canonical runner spawn. Creates a background `AgentRunner` task with
/// semaphore throttling, error masking (F-04), RFC 9457 failure events, and
/// auto-cleanup keyed by task ID (F-03).
pub fn spawn_agent_runner(
    state: &Arc<AppState>,
    agent_id: &str,
    payload: TaskPayload,
) -> (
    tokio::task::JoinHandle<()>,
    crate::state::hubs::comm::RunnerHandle,
    tokio::sync::oneshot::Sender<()>,
) {
    let state_clone = state.clone();
    let task_id = uuid::Uuid::new_v4().to_string();
    let task_id_for_cleanup = task_id.clone();
    let agent_id_for_cleanup = agent_id.to_string();
    let (start_tx, start_rx) = tokio::sync::oneshot::channel();

    let join_handle = tokio::spawn(async move {
        let _cleanup_guard = ActiveRunnerCleanupGuard {
            state: state_clone.clone(),
            agent_id: agent_id_for_cleanup.clone(),
            task_id: task_id_for_cleanup.clone(),
        };

        if start_rx.await.is_err() {
            return;
        }

        // Acquire permit before running to throttle concurrency
        let _permit = match state_clone.comms.runner_semaphore.acquire().await {
            Ok(p) => p,
            Err(_) => {
                tracing::error!("❌ [Runner] Semaphore closed");
                let is_current_runner = state_clone
                    .comms
                    .active_runners
                    .get(&agent_id_for_cleanup)
                    .map(|stored| stored.task_id == task_id_for_cleanup)
                    .unwrap_or(false);
                if is_current_runner {
                    AgentRunner::new(state_clone.clone()).update_status(
                        &agent_id_for_cleanup,
                        &task_id_for_cleanup,
                        "idle",
                        None,
                    );
                    if let Err(e) = state_clone.save_agents().await {
                        tracing::warn!("Failed to persist agent status in runner fallback: {}", e);
                    }
                }
                state_clone.emit_event(serde_json::json!({
                    "type": "agent:task_failed",
                    "agent_id": agent_id_for_cleanup,
                    "error": {
                        "type": "urn:tadpole:error:runner_unavailable",
                        "title": "RUNNER UNAVAILABLE",
                        "status": 503,
                        "detail": "Agent runner is unavailable; retry the task.",
                        "error_code": "RUNNER_UNAVAILABLE"
                    }
                }));
                return;
            }
        };
        let runner = AgentRunner::new(state_clone.clone());
        if let Err(e) = runner.run(agent_id_for_cleanup.clone(), payload).await {
            tracing::error!("❌ [Runner] Agent {} failed: {}", agent_id_for_cleanup, e);

            // Mask/redact detailed error for client security (F-04)
            let masked_detail = if e.status_code().as_u16() >= 500 {
                "Internal Server Error. Please inspect server traces.".to_string()
            } else {
                e.to_string()
            };

            // Async Failure Feedback with structured RFC 9457 support
            let error_data = serde_json::json!({
                "type": e.type_slug(),
                "title": e.type_slug().replace(['-', ':'], " ").to_uppercase(),
                "status": e.status_code().as_u16(),
                "detail": masked_detail,
                "error_code": e.type_slug().to_uppercase()
            });

            state_clone.emit_event(serde_json::json!({
                "type": "agent:task_failed",
                "agent_id": agent_id_for_cleanup.clone(),
                "error": error_data
            }));
        }

        // `_cleanup_guard` removes only this task's entry, including cancellation paths.
    });

    let runner_handle = crate::state::hubs::comm::RunnerHandle {
        abort_handle: join_handle.abort_handle(),
        task_id,
    };

    (join_handle, runner_handle, start_tx)
}

/// Atomically publishes a runner handle before allowing its task to execute.
/// Replacing an overlapping dispatch cancels and closes the previous mission first.
pub async fn register_agent_runner(
    state: &Arc<AppState>,
    agent_id: &str,
    runner_handle: crate::state::hubs::comm::RunnerHandle,
    start_tx: tokio::sync::oneshot::Sender<()>,
) {
    if state
        .comms
        .engine_stopped
        .load(std::sync::atomic::Ordering::Acquire)
        || state.comms.stopped_agents.contains(agent_id)
    {
        runner_handle.abort_handle.abort();
        return;
    }
    let task_id = runner_handle.task_id.clone();
    let previous = state
        .comms
        .active_runners
        .insert(agent_id.to_string(), runner_handle);

    if let Some(previous_runner) = previous {
        state.comms.advance_agent_generation(agent_id);
        previous_runner.abort_handle.abort();
        if tokio::time::timeout(Duration::from_secs(5), async {
            while !previous_runner.abort_handle.is_finished() {
                tokio::task::yield_now().await;
            }
        })
        .await
        .is_err()
        {
            if let Some((_, new_runner)) = state.comms.active_runners.remove(agent_id) {
                new_runner.abort_handle.abort();
            }
            return;
        }
        let previous_mission_id = state.registry.agents.get(agent_id).and_then(|agent| {
            agent
                .state
                .active_mission
                .as_ref()
                .and_then(|mission| mission.get("id"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
        });

        if let Some(mission_id) = previous_mission_id.as_deref() {
            if let Err(error) = sqlx::query(
                "UPDATE mission_history SET status = 'failed', updated_at = CURRENT_TIMESTAMP WHERE id = ? AND agent_id = ? AND status IN ('pending', 'active')",
            )
            .bind(mission_id)
            .bind(agent_id)
            .execute(&state.resources.pool)
            .await
            {
                tracing::warn!(
                    "Failed to mark replaced mission {} for agent {}: {}",
                    mission_id,
                    agent_id,
                    error
                );
            }
        }

        let is_current_runner = state
            .comms
            .active_runners
            .get(agent_id)
            .map(|stored| stored.task_id == task_id)
            .unwrap_or(false);
        if is_current_runner {
            AgentRunner::new(state.clone()).update_status(
                agent_id,
                previous_mission_id
                    .as_deref()
                    .unwrap_or(&previous_runner.task_id),
                "idle",
                None,
            );
            if let Err(e) = state.save_agents().await {
                tracing::warn!(
                    "Failed to persist agent status in runner replacement: {}",
                    e
                );
            }
        }
    }

    let is_current_runner = state
        .comms
        .active_runners
        .get(agent_id)
        .map(|stored| stored.task_id == task_id)
        .unwrap_or(false);
    if is_current_runner {
        let _ = start_tx.send(());
    }
}

/// Helper to validate agent status/budget and extract traceparent from headers.
pub fn validate_agent_preflight(
    state: &Arc<AppState>,
    agent_id: &str,
    headers: &axum::http::HeaderMap,
    payload: &mut TaskPayload,
) -> Result<(), AppError> {
    // Auth, Existence & Budget Check (F-06)
    match state.registry.agents.get(agent_id) {
        None => {
            return Err(AppError::NotFound(format!(
                "Agent '{}' not found",
                agent_id
            )))
        }
        Some(agent) => {
            // Reject company-facing identities before callers claim dedupe
            // state, replace active runners, or acquire the runner semaphore.
            if AgentIdentity::is_plane2_department(&agent.identity.department) {
                tracing::warn!(
                    target: "agent_plane_boundary",
                    agent_id = %agent_id,
                    marker = PLANE2_DEPARTMENT_MARKER,
                    reason = "company_scoped_execution_pending",
                    "Plane 2 task admission denied"
                );
                return Err(AppError::Forbidden(format!(
                    "{} agents cannot be dispatched until company-scoped execution is implemented",
                    PLANE2_DEPARTMENT_MARKER
                )));
            }
            if agent.health.status == STATUS_SUSPENDED {
                return Err(AppError::BadRequest(format!(
                    "Agent '{}' is currently suspended.",
                    agent_id
                )));
            }
            if agent.is_bankrupt() {
                tracing::warn!(
                    "Agent '{}' preflight rejected: budget exhausted (cost: ${}, budget: ${})",
                    agent_id,
                    agent.economics.cost_usd,
                    agent.economics.budget_usd
                );
                return Err(AppError::from(
                    crate::agent::runner::error::RunnerError::BudgetExhausted(format!(
                        "Agent '{}' has exhausted its allocated budget.",
                        agent_id
                    )),
                ));
            }
        }
    }

    // Forward and validate traceparent for distributed tracing (uniform validation for header & body)
    if let Some(tp) = payload.traceparent.as_ref() {
        if let Some(validated) = parse_traceparent(tp) {
            payload.traceparent = Some(validated);
        } else {
            tracing::warn!("Blocked invalid traceparent in payload body");
            payload.traceparent = None;
        }
    } else if let Some(tp) = headers.get("traceparent").and_then(|v| v.to_str().ok()) {
        if let Some(validated) = parse_traceparent(tp) {
            payload.traceparent = Some(validated);
        } else {
            tracing::warn!("Blocked invalid traceparent header");
        }
    }

    Ok(())
}

/// POST /v1/agents/:id/tasks
///
/// Dispatches a high-level text task to a specific autonomous agent.
/// Automatically handles distributed trace propagation (via W3C `traceparent`)
/// and validates agent existence before dispatch.
/// Identical payloads for the same agent and `X-Request-Id` are accepted once
/// per 15-second window, including concurrent deliveries. Duplicates return
/// HTTP 202 with `duplicate: true` and do not start another runner.
///
/// ### 🔦 Distributed Tracing (AGNT-01)
/// If a `traceparent` header is present in the UI request, it is parsed
/// and injected into the mission payload. This ensures that the engine's
/// background `AgentRunner` spans are correctly linked to the front-end
/// session in our Jaeger/OTel traces.
///
/// @docs API_REFERENCE:SendTask
#[tracing::instrument(skip(state, headers, payload), fields(agent_id = %agent_id), name = "agent_gateway::dispatch")]
pub async fn send_task(
    Path(agent_id): Path<String>,
    State(state): State<Arc<AppState>>,
    auth_role: Option<axum::Extension<crate::middleware::auth::AuthenticatedRole>>,
    headers: axum::http::HeaderMap,
    Json(mut payload): Json<TaskPayload>,
) -> Result<impl IntoResponse, AppError> {
    // 0. Guard provider connection overrides: only Admin callers may supply
    // per-task base_url, api_key, or external_id, and any base_url must pass SSRF validation.
    let has_connection_override = payload
        .base_url
        .as_deref()
        .map(str::trim)
        .is_some_and(|u| !u.is_empty())
        || payload
            .api_key
            .as_deref()
            .map(str::trim)
            .is_some_and(|k| !k.is_empty())
        || payload
            .external_id
            .as_deref()
            .map(str::trim)
            .is_some_and(|id| !id.is_empty());
    if has_connection_override
        && !matches!(
            auth_role,
            Some(axum::Extension(
                crate::middleware::auth::AuthenticatedRole::Admin
            ))
        )
    {
        return Err(AppError::Forbidden(
            "Provider connection overrides (base_url, api_key, external_id) require administrative privileges".to_string(),
        ));
    }
    if let Some(ref url) = payload.base_url {
        let trimmed = url.trim();
        if !trimmed.is_empty() {
            let effective_provider = payload.provider.or_else(|| {
                state
                    .registry
                    .agents
                    .get(&agent_id)
                    .map(|agent| agent.models.model.provider)
            });
            let is_ollama = matches!(
                effective_provider,
                Some(crate::agent::types::ModelProvider::Ollama)
            );
            crate::security::ssrf_guard::validate_agent_base_url(trimmed, is_ollama)?;
        }
    }

    // 1. Run agent preflight check first
    validate_agent_preflight(&state, &agent_id, &headers, &mut payload)?;
    AgentRunner::new(state.clone()).setup_and_validate(&agent_id, &payload)?;

    // 2. Backend Request Deduplication using X-Request-Id header (run after validation)
    let mut dedupe_guard = DedupeClaimGuard {
        requests: &state.comms.recent_requests,
        key: None,
    };

    if let Some(req_id_val) = headers.get("x-request-id").and_then(|v| v.to_str().ok()) {
        let req_id = req_id_val.to_string();
        let now = Instant::now();

        // Proactively prune expired entries (>30 seconds old) using exact duration
        state
            .comms
            .recent_requests
            .retain(|_, time| time.elapsed() < Duration::from_secs(DEDUP_CACHE_PRUNE_SECS));

        // Serialize payload to hash it (TaskPayload does not implement Hash directly)
        let serialized_payload = serde_json::to_string(&payload).map_err(|e| {
            AppError::BadRequest(format!(
                "Failed to serialize task payload for deduplication: {}",
                e
            ))
        })?;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        use std::hash::{Hash, Hasher};
        serialized_payload.hash(&mut hasher);
        let payload_hash = hasher.finish();

        let dedupe_key = format!("{}:{}:{:x}", agent_id, req_id, payload_hash);

        if !claim_task_request(&state.comms.recent_requests, &dedupe_key, now) {
            tracing::info!(
                "🛑 [Gateway] Duplicate task request detected for X-Request-Id: {} (key: {}). Skipping execution.",
                req_id, dedupe_key
            );
            return Ok((
                StatusCode::ACCEPTED,
                Json(serde_json::json!({
                    "status": "accepted",
                    "agent_id": agent_id,
                    "duplicate": true
                })),
            ));
        }
        dedupe_guard.key = Some(dedupe_key);
    }

    tracing::info!("📡 [Gateway] Task dispatched to Agent {}", agent_id);

    // 3. Auto-Inject Socratic Context Envelope (Mandatory Reasoning Integrity Gate)
    if payload.skip_socratic_gate == Some(true) {
        tracing::warn!(
            "⚠️ [Security] Client requested skip_socratic_gate for agent {}. Mandatory governance applied.",
            agent_id
        );
    }

    let (agent_name, agent_role, budget, active_slot, agent_cluster) =
        if let Some(agent_entry) = state.registry.agents.get(&agent_id) {
            let a = agent_entry.value();
            (
                a.identity.name.clone(),
                a.identity.role.clone(),
                Some(a.economics.budget_usd),
                a.models.active_model_slot.as_deref().map(|s| match s {
                    "2" | "planning" => 2,
                    "3" | "execution" => 3,
                    _ => 1,
                }),
                a.metadata
                    .get("cluster_id")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
            )
        } else {
            (
                agent_id.clone(),
                "General Intelligence Node".to_string(),
                None,
                None,
                None,
            )
        };

    // Fail-closed privacy: active if either agent's cluster, requested cluster, or global setting demands it
    let is_privacy = state
        .governance
        .is_privacy_mode_enabled(agent_cluster.as_deref())
        || state
            .governance
            .is_privacy_mode_enabled(payload.cluster_id.as_deref());

    // Sanitize context files / allowed files against base directory boundary (prevent path traversal)
    let raw_files = payload
        .allowed_files
        .clone()
        .or_else(|| payload.context_files.clone());
    let sanitized_files = raw_files.map(|files| {
        files
            .into_iter()
            .filter_map(|f| {
                match crate::security::path_guard::validate_path(&state.base_dir, &f) {
                    Ok(safe) => Some(safe.as_path().to_string_lossy().to_string()),
                    Err(err) => {
                        tracing::warn!(
                            "⚠️ [Security] Filtered invalid or escaping file path in task context '{}': {}",
                            f,
                            err
                        );
                        None
                    }
                }
            })
            .collect::<Vec<String>>()
    });

    // Chat Mode fast-path: keep the operator's conversational prompt clean without
    // prepending the 1.3 KB Socratic architecture contract.
    if payload.resolved_execution_mode() != crate::agent::types::ExecutionMode::Chat {
        let envelope = crate::agent::socratic::SocraticContextEnvelope::compile(
            &agent_id,
            &agent_name,
            &agent_role,
            payload
                .primary_goal
                .as_deref()
                .unwrap_or("Autonomous Task Execution"),
            sanitized_files,
            budget,
            active_slot,
            is_privacy,
        );
        payload.message = envelope.inject_into_prompt(&payload.message);
    }
    // The expanded context must also be valid before replacing any live work.
    AgentRunner::new(state.clone()).setup_and_validate(&agent_id, &payload)?;

    let _control = state.comms.execution_control.lock().await;
    if state
        .comms
        .engine_stopped
        .load(std::sync::atomic::Ordering::Acquire)
    {
        return Err(AppError::Conflict(
            "Engine dispatch is stopped; explicitly resume before dispatch".to_string(),
        ));
    }
    let previous_runner = state
        .comms
        .active_runners
        .get(&agent_id)
        .map(|entry| entry.value().clone());
    let previous_mission = state
        .registry
        .agents
        .get(&agent_id)
        .and_then(|agent| agent.state.active_mission.clone());
    state.comms.stop_executions(Some(&agent_id)).await?;

    // Proactive Abort-on-New Policy: Terminate any existing task for this agent
    if previous_runner.is_some() || previous_mission.is_some() {
        tracing::info!(
            "🔄 [Gateway] Aborting existing task for agent {} to prioritize new request.",
            agent_id
        );

        let aborted_mission_id = previous_mission
            .as_ref()
            .and_then(|mission| {
                mission
                    .as_str()
                    .or_else(|| mission.get("id").and_then(serde_json::Value::as_str))
            })
            .map(str::to_string);

        // Finish the old mission update before the replacement task can create a new active row.
        let aborted_task_id = previous_runner
            .map(|runner| runner.task_id)
            .unwrap_or_else(|| agent_id.clone());
        if let Some(mission_id) = aborted_mission_id.as_deref() {
            if let Err(error) = sqlx::query(
                "UPDATE mission_history SET status = 'failed', updated_at = CURRENT_TIMESTAMP WHERE id = ? AND agent_id = ? AND status IN ('pending', 'active')",
            )
            .bind(mission_id)
            .bind(&agent_id)
            .execute(&state.resources.pool)
            .await
            {
                tracing::warn!(
                    "Failed to mark aborted mission {} (task {}) for agent {}: {}",
                    mission_id,
                    aborted_task_id,
                    agent_id,
                    error
                );
            }
        }

        AgentRunner::new(state.clone()).update_status(
            &agent_id,
            aborted_mission_id.as_deref().unwrap_or(&aborted_task_id),
            "idle",
            None,
        );
        if let Err(e) = state.save_agents().await {
            tracing::warn!("Failed to persist aborted agent status in dispatch: {}", e);
        }
    }

    state.comms.resume_agent_execution(&agent_id);

    let effective_mission_id = payload.cluster_id.clone();

    // Spawn Runner via canonical helper (F-03, #6)
    let (join_handle, runner_handle, start_tx) = spawn_agent_runner(&state, &agent_id, payload);
    let task_id = runner_handle.task_id.clone();
    let mission_id = effective_mission_id.unwrap_or_else(|| task_id.clone());
    register_agent_runner(&state, &agent_id, runner_handle, start_tx).await;
    // join_handle is intentionally dropped — the task runs in background.
    drop(join_handle);

    // Disarm dedupe guard: Task successfully dispatched, retain deduplication record.
    dedupe_guard.key = None;

    Ok((
        StatusCode::ACCEPTED,
        Json(serde_json::json!({
            "status": "accepted",
            "agent_id": agent_id,
            "task_id": task_id,
            "mission_id": mission_id
        })),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use dashmap::DashMap;

    #[tokio::test]
    async fn invalid_replacements_preserve_live_task() {
        let state = Arc::new(AppState::new_minimal_mock().await);
        let id = "replacement-agent";
        let mut agent = crate::agent::types::EngineAgent::default();
        agent.identity.id = id.to_string();
        agent.economics.budget_usd = 10.0;
        state.registry.agents.insert(id.to_string(), agent);
        let old = tokio::spawn(std::future::pending::<()>());
        state.comms.active_runners.insert(
            id.to_string(),
            crate::state::hubs::comm::RunnerHandle {
                abort_handle: old.abort_handle(),
                task_id: "old-task".to_string(),
            },
        );
        let limit = state
            .governance
            .max_task_length
            .load(std::sync::atomic::Ordering::Relaxed);
        let invalid = [
            TaskPayload {
                message: "x".repeat(limit + 1),
                ..Default::default()
            },
            TaskPayload {
                message: "safe request".to_string(),
                swarm_depth: Some(1000),
                ..Default::default()
            },
            TaskPayload {
                message: "safe request".to_string(),
                swarm_lineage: Some(vec![id.to_string()]),
                ..Default::default()
            },
            TaskPayload {
                message: "safe request".to_string(),
                budget_usd: Some(-1.0),
                ..Default::default()
            },
        ];
        for payload in invalid {
            assert!(send_task(
                Path(id.to_string()),
                State(state.clone()),
                Some(axum::Extension(
                    crate::middleware::auth::AuthenticatedRole::Deploy
                )),
                axum::http::HeaderMap::new(),
                Json(payload)
            )
            .await
            .is_err());
            assert!(!old.is_finished());
            assert_eq!(
                state.comms.active_runners.get(id).unwrap().task_id,
                "old-task"
            );
            assert!(!state.comms.stopped_agents.contains(id));
        }
        // A raw request can fit while the server's added context exceeds the same bound.
        state
            .governance
            .max_task_length
            .store(12, std::sync::atomic::Ordering::Release);
        assert!(send_task(
            Path(id.to_string()),
            State(state.clone()),
            Some(axum::Extension(
                crate::middleware::auth::AuthenticatedRole::Deploy
            )),
            axum::http::HeaderMap::new(),
            Json(TaskPayload {
                message: "safe".to_string(),
                ..Default::default()
            })
        )
        .await
        .is_err());
        assert!(!old.is_finished());
        assert_eq!(
            state.comms.active_runners.get(id).unwrap().task_id,
            "old-task"
        );
        old.abort();
        let _ = old.await;
    }

    #[test]
    fn test_parse_traceparent_valid_v00() {
        let valid = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
        assert_eq!(parse_traceparent(valid), Some(valid.to_string()));
    }

    #[test]
    fn test_parse_traceparent_rejects_version_ff() {
        let invalid = "ff-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";
        assert_eq!(parse_traceparent(invalid), None);
    }

    #[tokio::test]
    async fn test_send_task_blocks_deploy_connection_overrides_and_metadata_ssrf() {
        let state = Arc::new(AppState::new_minimal_mock().await);
        let id = "override-guard-agent";
        let mut agent = crate::agent::types::EngineAgent::default();
        agent.identity.id = id.to_string();
        state.registry.agents.insert(id.to_string(), agent);

        let deploy_res = send_task(
            Path(id.to_string()),
            State(state.clone()),
            Some(axum::Extension(
                crate::middleware::auth::AuthenticatedRole::Deploy,
            )),
            axum::http::HeaderMap::new(),
            Json(TaskPayload {
                message: "hello".to_string(),
                base_url: Some("https://attacker.example/v1".to_string()),
                ..Default::default()
            }),
        )
        .await;
        assert!(matches!(deploy_res, Err(AppError::Forbidden(_))));

        let admin_ssrf = send_task(
            Path(id.to_string()),
            State(state.clone()),
            Some(axum::Extension(
                crate::middleware::auth::AuthenticatedRole::Admin,
            )),
            axum::http::HeaderMap::new(),
            Json(TaskPayload {
                message: "hello".to_string(),
                base_url: Some("http://10.0.0.1/latest/meta-data".to_string()),
                ..Default::default()
            }),
        )
        .await;
        assert!(matches!(admin_ssrf, Err(AppError::Forbidden(_))));
    }

    #[test]
    fn test_parse_traceparent_rejects_all_zero_trace_id() {
        let invalid = "00-00000000000000000000000000000000-00f067aa0ba902b7-01";
        assert_eq!(parse_traceparent(invalid), None);
    }

    #[test]
    fn test_parse_traceparent_rejects_all_zero_parent_id() {
        let invalid = "00-4bf92f3577b34da6a3ce929d0e0e4736-0000000000000000-01";
        assert_eq!(parse_traceparent(invalid), None);
    }

    #[test]
    fn test_parse_traceparent_rejects_malformed_lengths() {
        assert_eq!(parse_traceparent("00-1234-5678-01"), None);
        assert_eq!(parse_traceparent("not-a-traceparent-header"), None);
    }

    #[test]
    fn test_parse_traceparent_forward_compatible_higher_version() {
        let v01 = "01-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01-extra";
        assert_eq!(parse_traceparent(v01), Some(v01.to_string()));
    }

    #[test]
    fn test_claim_task_request_deduplication() {
        let requests = DashMap::new();
        let now = Instant::now();
        let key = "agent-1:req-100:abc123hash";

        // First attempt succeeds
        assert!(claim_task_request(&requests, key, now));

        // Immediate duplicate attempt fails
        assert!(!claim_task_request(
            &requests,
            key,
            now + Duration::from_secs(5)
        ));

        // Attempt after window (16 seconds later) succeeds
        assert!(claim_task_request(
            &requests,
            key,
            now + Duration::from_secs(DEDUP_WINDOW_SECS + 1)
        ));
    }

    #[tokio::test]
    async fn test_validate_agent_preflight_budget_scrubbing() {
        let app_state = Arc::new(AppState::new().await.unwrap());
        let agent_id = "test-bankrupt-agent";
        let agent = crate::agent::types::EngineAgent {
            identity: crate::agent::types::AgentIdentity {
                id: agent_id.to_string(),
                name: "Bankrupt Agent".to_string(),
                role: "Analyst".to_string(),
                department: "Finance".to_string(),
                ..Default::default()
            },
            economics: crate::agent::types::AgentEconomics {
                budget_usd: 10.0,
                cost_usd: 15.0,
                ..Default::default()
            },
            ..Default::default()
        };
        app_state
            .registry
            .agents
            .insert(agent_id.to_string(), agent);

        let headers = axum::http::HeaderMap::new();
        let mut payload = TaskPayload {
            message: "Hello".to_string(),
            ..Default::default()
        };

        let result = validate_agent_preflight(&app_state, agent_id, &headers, &mut payload);
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert_eq!(
            crate::error::HasErrorMetadata::get_metadata(&err).status_code,
            axum::http::StatusCode::PAYMENT_REQUIRED
        );
        let err_msg = err.to_string();
        assert!(err_msg.contains("exhausted its allocated budget"));
        assert!(!err_msg.contains("$15"));
        assert!(!err_msg.contains("$10"));
    }
}
