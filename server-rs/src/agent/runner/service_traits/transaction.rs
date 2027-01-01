//! @docs ARCHITECTURE:Persistence
//!
//! ### AI Assist Note
//! - **Subsystem**: Sovereign Engine / Agent Runner / service_traits / transaction
//! - **Architecture**: `@docs ARCHITECTURE:Persistence` — State Rollback & Atomic Transactions
//!
//! ### 🔍 Debugging & Observability
//! - **Local Errors**: `StateTransaction rollback partially failed: <msgs>`
//! - **Telemetry Targets**: `tracing::warn!` on implicit drop rollback, `tracing::error!` on op failure.
//!   `test_state_transaction_explicit_rollback`, `test_state_transaction_multi_op_spec_rollback`,
//!   `test_state_transaction_rollback_error_aggregation`

/// Undo operations for state transactions (Fix 2: Formalized Rollback).
#[derive(Debug, Clone)]
#[allow(dead_code, clippy::enum_variant_names)]
pub enum UndoOp {
    RestoreAgentRegistry {
        agent_id: String,
        generation: u64,
        status: String,
        task: Option<String>,
        active_mission: Option<serde_json::Value>,
    },
    RestoreMissionSpec {
        mission_id: String,
        agent_id: String,
        prior_spec: Option<String>,
    },
    RestoreMissionStatus {
        mission_id: String,
        status: crate::agent::types::MissionStatus,
    },
}

impl UndoOp {
    pub async fn execute(
        &self,
        state: &crate::state::AppState,
    ) -> Result<(), crate::error::AppError> {
        match self {
            UndoOp::RestoreAgentRegistry {
                agent_id,
                generation,
                status,
                task,
                active_mission,
            } => {
                let _write = state.comms.agent_write_gate.lock().await;
                let restored = {
                    let _gate = state.comms.execution_gate.lock();
                    if state.comms.agent_generation(agent_id) != *generation {
                        return Ok(());
                    }
                    if let Some(mut entry) = state.registry.agents.get_mut(agent_id) {
                        let agent = entry.value_mut();
                        agent.health.status = status.clone();
                        agent.state.current_task = task.clone();
                        agent.state.active_mission = active_mission.clone();

                        Some(agent.clone())
                    } else {
                        None
                    }
                };
                if let Some(mut agent_clone) = restored {
                    crate::agent::persistence::save_agent_db(
                        &state.resources.pool,
                        &mut agent_clone,
                    )
                    .await?;
                    let _gate = state.comms.execution_gate.lock();
                    if let Some(mut entry) = state.registry.agents.get_mut(agent_id) {
                        if entry.version < agent_clone.version {
                            entry.version = agent_clone.version;
                        }
                    }
                    if state.comms.agent_generation(agent_id) != *generation {
                        return Ok(());
                    }
                }
                let _ = state.comms.telemetry_tx.send(serde_json::json!({
                    "type": "agent:status",
                    "agent_id": agent_id,
                    "mission_id": "",
                    "status": status,
                    "current_task": task
                }));
                Ok(())
            }
            UndoOp::RestoreMissionSpec {
                mission_id,
                agent_id,
                prior_spec,
            } => {
                if let Some(spec) = prior_spec {
                    crate::agent::mission::set_mission_spec(
                        &state.resources.pool,
                        mission_id,
                        agent_id,
                        spec,
                    )
                    .await?;
                } else {
                    sqlx::query::<sqlx::Sqlite>(
                        "DELETE FROM swarm_context WHERE mission_id = ?1 AND agent_id = ?2 AND topic = 'system::spec'"
                    )
                    .bind(mission_id)
                    .bind(agent_id)
                    .execute(&state.resources.pool)
                    .await?;
                }
                Ok(())
            }
            UndoOp::RestoreMissionStatus { mission_id, status } => {
                let status_str = match status {
                    crate::agent::types::MissionStatus::Pending => "pending",
                    crate::agent::types::MissionStatus::SpecReview => "spec_review",
                    crate::agent::types::MissionStatus::Active => "active",
                    crate::agent::types::MissionStatus::Completed => "completed",
                    crate::agent::types::MissionStatus::Failed => "failed",
                    crate::agent::types::MissionStatus::Paused => "paused",
                };
                sqlx::query::<sqlx::Sqlite>(
                    "UPDATE mission_history SET status = ?1, updated_at = ?2 WHERE id = ?3",
                )
                .bind(status_str)
                .bind(chrono::Utc::now())
                .bind(mission_id)
                .execute(&state.resources.pool)
                .await?;
                Ok(())
            }
        }
    }
}

pub struct StateTransaction {
    #[allow(dead_code)]
    manager: std::sync::Arc<dyn super::ports::MissionStateManager>,
    state: std::sync::Arc<crate::state::AppState>,
    agent_id: String,
    mission_id: String,
    generation: u64,
    committed: bool,
    pub(super) undo_ops: Vec<UndoOp>,
}

impl StateTransaction {
    pub fn new(
        manager: std::sync::Arc<dyn super::ports::MissionStateManager>,
        state: std::sync::Arc<crate::state::AppState>,
        agent_id: &str,
        mission_id: &str,
    ) -> Self {
        let generation = state.comms.agent_generation(agent_id);
        let (original_status, original_task, original_active_mission) =
            if let Some(entry) = state.registry.agents.get(agent_id) {
                let agent = entry.value();
                let status = match agent.health.status.as_str() {
                    "active" | "busy" | "thinking" => "idle".to_string(),
                    other => other.to_string(),
                };
                let task = if status == "idle" {
                    None
                } else {
                    agent.state.current_task.clone()
                };
                let active_mission = if status == "idle" {
                    None
                } else {
                    agent.state.active_mission.clone()
                };
                (status, task, active_mission)
            } else {
                ("idle".to_string(), None, None)
            };

        let initial_agent_undo = UndoOp::RestoreAgentRegistry {
            agent_id: agent_id.to_string(),
            generation,
            status: original_status,
            task: original_task,
            active_mission: original_active_mission,
        };

        Self {
            manager,
            state,
            agent_id: agent_id.to_string(),
            mission_id: mission_id.to_string(),
            generation,
            committed: false,
            undo_ops: vec![initial_agent_undo],
        }
    }

    #[allow(dead_code)]
    pub fn record_agent_status_change(
        &mut self,
        _agent_id: &str,
        _status: &str,
        _task: Option<&str>,
    ) {
        // Registry status modifications are captured by the primary registry undo operation
    }

    pub fn record_mission_spec_change(
        &mut self,
        mission_id: &str,
        agent_id: &str,
        prior_spec: Option<String>,
    ) {
        self.undo_ops.push(UndoOp::RestoreMissionSpec {
            mission_id: mission_id.to_string(),
            agent_id: agent_id.to_string(),
            prior_spec,
        });
    }

    #[allow(dead_code)]
    pub fn record_mission_status_change(
        &mut self,
        mission_id: &str,
        status: crate::agent::types::MissionStatus,
    ) {
        self.undo_ops.push(UndoOp::RestoreMissionStatus {
            mission_id: mission_id.to_string(),
            status,
        });
    }

    pub fn commit(mut self) {
        self.committed = true;
    }

    pub async fn rollback(&mut self) -> Result<(), crate::error::AppError> {
        if !self.committed {
            self.committed = true;
            let ops = std::mem::take(&mut self.undo_ops);
            tracing::info!(
                "🔄 [StateTransaction] Explicit rollback triggered for agent {} on mission {}",
                self.agent_id,
                self.mission_id
            );
            let mut errors = Vec::new();
            for op in ops.into_iter().rev() {
                if self.state.comms.agent_generation(&self.agent_id) != self.generation {
                    break;
                }
                if let Err(e) = op.execute(&self.state).await {
                    tracing::error!("❌ [StateTransaction] Rollback operation failed: {:?}", e);
                    errors.push(e);
                }
            }
            if !errors.is_empty() {
                let msgs = errors
                    .into_iter()
                    .map(|e| e.to_string())
                    .collect::<Vec<_>>()
                    .join("; ");
                return Err(crate::error::AppError::InternalServerError(format!(
                    "StateTransaction rollback partially failed: {}",
                    msgs
                )));
            }
        }
        Ok(())
    }
}

impl Drop for StateTransaction {
    fn drop(&mut self) {
        if !self.committed {
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                if self.state.comms.agent_generation(&self.agent_id) != self.generation {
                    return;
                }
                let Ok((rollback_guard, _)) = self.state.comms.begin_execution(&self.agent_id)
                else {
                    return;
                };
                let state = self.state.clone();
                let agent_id = self.agent_id.clone();
                let mission_id = self.mission_id.clone();
                let ops = std::mem::take(&mut self.undo_ops);
                let generation = self.generation;

                handle.spawn(async move {
                    let _rollback_guard = rollback_guard;
                    tracing::warn!(
                        "🚨 [StateTransaction] IMPLICIT ROLLBACK TRIGGERED INSIDE DROP for agent {} on mission {}. Use explicit .rollback() to ensure deterministic sequencing.",
                        agent_id,
                        mission_id
                    );
                    for op in ops.into_iter().rev() {
                        if state.comms.agent_generation(&agent_id) != generation { break; }
                        if let Err(e) = op.execute(&state).await {
                            tracing::error!(
                                "❌ [StateTransaction] Implicit rollback operation failed: {:?}",
                                e
                            );
                        }
                    }
                    let _write = state.comms.agent_write_gate.lock().await;
                    if state.comms.agent_generation(&agent_id) == generation {
                        match sqlx::query::<sqlx::Sqlite>(
                            "UPDATE mission_history SET status = 'failed', updated_at = ?1 \
                             WHERE id = ?2 AND agent_id = ?3 AND status IN ('pending', 'active')"
                        )
                        .bind(chrono::Utc::now())
                        .bind(&mission_id)
                        .bind(&agent_id)
                        .execute(&state.resources.pool)
                        .await
                        {
                            Ok(res) if res.rows_affected() > 0 => {
                                state.emit_event(serde_json::json!({
                                    "type": "mission_update",
                                    "mission_id": &mission_id,
                                    "action": "status_change",
                                    "status": "failed",
                                    "timestamp": chrono::Utc::now().to_rfc3339()
                                }));
                            }
                            Ok(_) => {}
                            Err(e) => {
                                tracing::error!(
                                    "❌ [StateTransaction] Failed to mark implicitly rolled-back mission {} as failed: {:?}",
                                    mission_id,
                                    e
                                );
                            }
                        }
                    }
                });
            } else {
                tracing::error!(
                    "❌ [StateTransaction] Dropped uncommitted transaction outside a Tokio runtime context! Cannot execute async rollback for agent {} on mission {}",
                    self.agent_id,
                    self.mission_id
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::runner::service_traits::mission_state::DefaultMissionStateManager;
    use crate::agent::runner::service_traits::ports::MissionStateManager;
    use crate::agent::types::EngineAgent;
    use crate::state::AppState;
    use std::sync::Arc;

    #[tokio::test]
    async fn test_state_transaction_rollback() {
        let state = Arc::new(AppState::new_minimal_mock().await);
        let agent_id = "test-agent";
        let mission_id = "mission-1";

        let mut agent = EngineAgent::default();
        agent.identity.id = agent_id.to_string();
        agent.health.status = "idle".to_string();
        agent.state.current_task = None;
        state.registry.agents.insert(agent_id.to_string(), agent);

        let manager = Arc::new(DefaultMissionStateManager);

        {
            let _tx = StateTransaction::new(manager.clone(), state.clone(), agent_id, mission_id);
            // Simulate status update during execution
            manager.update_status(&state, agent_id, mission_id, "busy", Some("Running..."));

            let entry = state.registry.agents.get(agent_id).unwrap();
            assert_eq!(entry.value().health.status, "busy");
            assert_eq!(
                entry.value().state.current_task.as_deref(),
                Some("Running...")
            );
            // Drop without committing triggers rollback
        }

        // Poll deterministically for background rollback to complete
        let mut rolled_back = false;
        for _ in 0..100 {
            tokio::task::yield_now().await;
            if let Some(entry) = state.registry.agents.get(agent_id) {
                if entry.value().health.status == "idle"
                    && entry.value().state.current_task.is_none()
                {
                    rolled_back = true;
                    break;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(5)).await;
        }
        assert!(
            rolled_back,
            "Background rollback did not complete within timeout"
        );
    }

    #[tokio::test]
    async fn test_state_transaction_explicit_rollback() {
        let state = Arc::new(AppState::new_minimal_mock().await);
        let agent_id = "test-agent";
        let mission_id = "mission-1";

        let mut agent = EngineAgent::default();
        agent.identity.id = agent_id.to_string();
        agent.health.status = "idle".to_string();
        agent.state.current_task = None;
        state.registry.agents.insert(agent_id.to_string(), agent);

        let manager = Arc::new(DefaultMissionStateManager);

        let mut tx = StateTransaction::new(manager.clone(), state.clone(), agent_id, mission_id);
        manager.update_status(&state, agent_id, mission_id, "busy", Some("Running..."));

        tx.rollback().await.unwrap();

        // Verify status rolled back immediately
        let entry = state.registry.agents.get(agent_id).unwrap();
        assert_eq!(entry.value().health.status, "idle");
        assert_eq!(entry.value().state.current_task, None);
    }

    #[tokio::test]
    async fn test_state_transaction_commit() {
        let state = Arc::new(AppState::new_minimal_mock().await);
        let agent_id = "test-agent";
        let mission_id = "mission-1";

        let mut agent = EngineAgent::default();
        agent.identity.id = agent_id.to_string();
        agent.health.status = "idle".to_string();
        agent.state.current_task = None;
        state.registry.agents.insert(agent_id.to_string(), agent);

        let manager = Arc::new(DefaultMissionStateManager);

        {
            let tx = StateTransaction::new(manager.clone(), state.clone(), agent_id, mission_id);
            manager.update_status(&state, agent_id, mission_id, "busy", Some("Running..."));
            tx.commit();
        }

        // Verify status did NOT roll back since it was committed
        let entry = state.registry.agents.get(agent_id).unwrap();
        assert_eq!(entry.value().health.status, "busy");
        assert_eq!(
            entry.value().state.current_task.as_deref(),
            Some("Running...")
        );
    }

    #[tokio::test]
    async fn stale_rollback_cannot_restore_replacement_or_paused_state() {
        let state = Arc::new(AppState::new_minimal_mock().await);
        let mut agent = EngineAgent::default();
        agent.identity.id = "generation-agent".to_string();
        crate::agent::persistence::save_agent_db(&state.resources.pool, &mut agent)
            .await
            .unwrap();
        state
            .registry
            .agents
            .insert(agent.identity.id.clone(), agent);
        let manager = Arc::new(DefaultMissionStateManager);
        let mut tx = StateTransaction::new(
            manager.clone(),
            state.clone(),
            "generation-agent",
            "same-mission",
        );
        manager.update_status(
            &state,
            "generation-agent",
            "same-mission",
            "busy",
            Some("old work"),
        );
        state
            .comms
            .stop_executions(Some("generation-agent"))
            .await
            .unwrap();
        {
            let mut agent = state.registry.agents.get_mut("generation-agent").unwrap();
            agent.health.status = "suspended".to_string();
            agent.state.current_task = Some("operator pause".to_string());
        }
        state.save_agents().await.unwrap();
        tx.rollback().await.unwrap();
        assert_eq!(
            state
                .registry
                .agents
                .get("generation-agent")
                .unwrap()
                .health
                .status,
            "suspended"
        );
        let saved = crate::agent::persistence::load_agent_by_id_db(
            &state.resources.pool,
            "generation-agent",
        )
        .await
        .unwrap()
        .unwrap();
        assert_eq!(saved.health.status, "suspended");
        assert_eq!(saved.state.current_task.as_deref(), Some("operator pause"));
        state.comms.resume_agent_execution("generation-agent");
        state.comms.advance_agent_generation("generation-agent");
        let stale = StateTransaction::new(
            manager.clone(),
            state.clone(),
            "generation-agent",
            "same-mission",
        );
        state.comms.advance_agent_generation("generation-agent");
        manager.update_status(
            &state,
            "generation-agent",
            "same-mission",
            "busy",
            Some("replacement"),
        );
        drop(stale);
        tokio::task::yield_now().await;
        assert_eq!(
            state
                .registry
                .agents
                .get("generation-agent")
                .unwrap()
                .state
                .current_task
                .as_deref(),
            Some("replacement")
        );
    }

    #[tokio::test]
    async fn test_state_transaction_multi_op_spec_rollback() {
        let state = Arc::new(AppState::new_minimal_mock().await);
        let agent_id = "test-agent";
        let mission_id = "mission-spec-1";

        let mut agent = EngineAgent::default();
        agent.identity.id = agent_id.to_string();
        agent.health.status = "idle".to_string();
        crate::agent::persistence::save_agent_db(&state.resources.pool, &mut agent)
            .await
            .unwrap();
        state.registry.agents.insert(agent_id.to_string(), agent);

        crate::agent::mission::create_mission_with_id(
            &state.resources.pool,
            mission_id,
            agent_id,
            "Test Mission",
            10.0,
        )
        .await
        .unwrap();

        let manager = Arc::new(DefaultMissionStateManager);
        let mut tx = StateTransaction::new(manager.clone(), state.clone(), agent_id, mission_id);

        // 1. Update status
        manager.update_status(&state, agent_id, mission_id, "working", Some("Spec Gen"));

        // 2. Set mission spec and record change with prior_spec = None
        manager
            .set_mission_spec(&state, mission_id, agent_id, "Spec Content v1")
            .await
            .unwrap();
        tx.record_mission_spec_change(mission_id, agent_id, None);

        // Rollback transaction
        tx.rollback().await.unwrap();

        // Check agent status is restored to idle
        let entry = state.registry.agents.get(agent_id).unwrap();
        assert_eq!(entry.value().health.status, "idle");

        // Check spec was deleted since prior_spec was None
        let spec_exists: Option<String> = sqlx::query_scalar(
            "SELECT finding FROM swarm_context WHERE mission_id = ?1 AND agent_id = ?2 AND topic = 'system::spec'"
        )
        .bind(mission_id)
        .bind(agent_id)
        .fetch_optional(&state.resources.pool)
        .await
        .unwrap();

        assert!(spec_exists.is_none());
    }

    #[tokio::test]
    async fn test_state_transaction_rollback_error_aggregation() {
        let state = Arc::new(AppState::new_minimal_mock().await);
        let agent_id = "test-agent-err";
        let mission_id = "mission-err-1";

        let manager = Arc::new(DefaultMissionStateManager);
        let mut tx = StateTransaction::new(manager.clone(), state.clone(), agent_id, mission_id);

        tx.undo_ops.push(UndoOp::RestoreMissionStatus {
            mission_id: "test-mission".to_string(),
            status: crate::agent::types::MissionStatus::Failed,
        });

        // Close pool to force database operations inside undo ops to fail
        state.resources.pool.close().await;

        let res = tx.rollback().await;
        assert!(res.is_err());
        let err_str = res.unwrap_err().to_string();
        assert!(err_str.contains("rollback partially failed"));
    }

    #[tokio::test]
    async fn test_state_transaction_drop_marks_owned_active_mission_failed() {
        let state = Arc::new(AppState::new_minimal_mock().await);
        let agent_id = "drop-agent";
        let mission_owned = "mission-drop-owned";
        let mission_stale = "mission-drop-stale";

        let mut agent = EngineAgent::default();
        agent.identity.id = agent_id.to_string();
        agent.health.status = "idle".to_string();
        crate::agent::persistence::save_agent_db(&state.resources.pool, &mut agent)
            .await
            .unwrap();
        state.registry.agents.insert(agent_id.to_string(), agent);

        crate::agent::mission::create_mission_with_id(
            &state.resources.pool,
            mission_owned,
            agent_id,
            "Owned Active Mission",
            10.0,
        )
        .await
        .unwrap();
        crate::agent::mission::update_mission(
            &state.resources.pool,
            mission_owned,
            crate::agent::types::MissionStatus::Active,
            None,
        )
        .await
        .unwrap();

        let manager = Arc::new(DefaultMissionStateManager);
        {
            let _tx =
                StateTransaction::new(manager.clone(), state.clone(), agent_id, mission_owned);
        }

        // Wait briefly for the spawned Drop rollback task to persist the failed status.
        let mut owned_status = None;
        for _ in 0..50 {
            if let Some(m) =
                crate::agent::mission::get_mission_by_id(&state.resources.pool, mission_owned)
                    .await
                    .unwrap()
            {
                if m.status == crate::agent::types::MissionStatus::Failed {
                    owned_status = Some(m.status);
                    break;
                }
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        assert_eq!(
            owned_status,
            Some(crate::agent::types::MissionStatus::Failed)
        );

        // A stale-generation dropped transaction must NOT fail a replacement run's active mission.
        crate::agent::mission::create_mission_with_id(
            &state.resources.pool,
            mission_stale,
            agent_id,
            "Stale Guarded Mission",
            10.0,
        )
        .await
        .unwrap();
        crate::agent::mission::update_mission(
            &state.resources.pool,
            mission_stale,
            crate::agent::types::MissionStatus::Active,
            None,
        )
        .await
        .unwrap();
        {
            let _stale =
                StateTransaction::new(manager.clone(), state.clone(), agent_id, mission_stale);
            state.comms.advance_agent_generation(agent_id);
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        let stale_mission =
            crate::agent::mission::get_mission_by_id(&state.resources.pool, mission_stale)
                .await
                .unwrap()
                .unwrap();
        assert_eq!(
            stale_mission.status,
            crate::agent::types::MissionStatus::Active
        );
    }
}
