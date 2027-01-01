//! @docs ARCHITECTURE:Runner
//!
//! ### AI Assist Note
//! - **Subsystem**: Agent context / ordered runtime preparation
//! - Preserve ordered preparation, workspace/privacy scope and shared usage accounting.
//!
//! ### 🔍 Debugging & Observability
//! - Failures retain their existing AppError or nonfatal tracing behavior.

use super::super::{AgentRunner, RunContext};
use crate::agent::sanitizer::Sanitizer;
use crate::agent::types::TaskPayload;
use crate::error::AppError;

impl AgentRunner {
    /// Prepares the runtime context, including remote memory (RAG) synchronization.
    pub(crate) async fn prepare_run_context(
        &self,
        agent_id: &str,
        payload: &TaskPayload,
        mission_id: &str,
        depth: u32,
        lineage: &[String],
        generation: u64,
    ) -> Result<RunContext, AppError> {
        let mut ctx = self
            .resolve_agent_context(agent_id, payload, mission_id, depth, lineage)
            .await?;
        ctx.execution_generation = Some(generation);

        // Sync the new budget back to mission_history so frontend/logs stay aligned.
        // Moved here from resolve_agent_context to keep context resolution strictly read-only (SRP).
        if mission_id != "system-internal" && !mission_id.is_empty() {
            if let Ok(Some(m)) =
                crate::agent::mission::get_mission_by_id(&self.state.resources.pool, mission_id)
                    .await
            {
                if ctx.mission_state.budget_usd > m.budget_usd {
                    if let Err(e) =
                        sqlx::query("UPDATE mission_history SET budget_usd = ?1 WHERE id = ?2")
                            .bind(ctx.mission_state.budget_usd)
                            .bind(mission_id)
                            .execute(&self.state.resources.pool)
                            .await
                    {
                        tracing::error!(
                            mission_id = %mission_id,
                            error = %e,
                            "❌ [Runner] Failed to sync updated budget_usd to mission_history"
                        );
                    }
                }
            }
        }

        ctx.structured_output = payload.structured_output.unwrap_or(false);

        if ctx.execution_mode.creates_mission() {
            // Auto-mount fresh playbooks to workspace on tracked mission execution
            if let Err(e) = crate::system::okf_gate::mount_playbooks_to_workspace(
                &self.state.resources.pool,
                &ctx.mission_state.mission_id,
                &ctx.env.workspace_root,
            )
            .await
            {
                tracing::warn!(
                    "⚠️ [OKF Gate] Failed to mount playbooks to workspace: {:?}",
                    e
                );
            }
            let backlog = self
                .state
                .registry
                .mission_backlogs
                .entry(mission_id.to_string())
                .or_insert_with(|| {
                    std::sync::Arc::new(parking_lot::Mutex::new(
                        crate::agent::backlog::MissionBacklog::new(mission_id),
                    ))
                })
                .clone();
            ctx.backlog = Some(backlog);

            // --- 🏗️ [System 2] Relational Code Indexing ---
            // Keep prior brainstorm handoff context intact; only attach a bounded blueprint summary
            // for non-CEO tactical nodes when recent_findings is absent or compact.
            let mut blueprint_summary = String::new();
            if ctx.identity.agent_id != crate::agent::constants::AGENT_CEO {
                let blueprint = self
                    .state
                    .resources
                    .get_blueprint(ctx.env.workspace_root.clone())
                    .await?;
                let serialized = serde_json::to_string(&*blueprint).unwrap_or_default();
                let max_bp = 1200;
                blueprint_summary = if serialized.len() > max_bp {
                    let mut end = max_bp;
                    while end > 0 && !serialized.is_char_boundary(end) {
                        end -= 1;
                    }
                    format!("{}... [truncated]", &serialized[..end])
                } else {
                    serialized
                };
            }
            if !blueprint_summary.is_empty() {
                let existing = ctx.recent_findings.clone().unwrap_or_default();
                if existing.is_empty() {
                    ctx.recent_findings = Some(format!(
                        "### 🏗️ Codebase Blueprint (System 2 Index)\n{}",
                        blueprint_summary
                    ));
                } else if !existing.contains("Prior Brainstorm Context") {
                    ctx.recent_findings = Some(format!(
                        "{}\n\n### 🏗️ Codebase Blueprint (System 2 Index)\n{}",
                        existing, blueprint_summary
                    ));
                }
            }

            // 1. Process Mission History & Summarization (4k Threshold)
            self.collect_mission_summary(&ctx, mission_id)
                .await
                .apply(&mut ctx);
        }

        // Use the same redacted message for every provider-backed preparation
        // step. The original payload remains available to the local runner, but
        // must not reach embeddings or planning before the prompt sanitizer.
        let sanitized_message = Sanitizer::sanitize_for_prompt(&payload.message);

        // 2. Synchronize Remote Memory (Hybrid RAG) — skipped in pure Chat mode for minimal latency
        if ctx.execution_mode != crate::agent::types::ExecutionMode::Chat {
            self.collect_rag_memory(&ctx, &sanitized_message)
                .await
                .apply(&mut ctx);
        }

        // Agent of Nine (CEO / ID 1) delegates directly to Tadpole Alpha (ID 2) via issue_alpha_directive
        // and never executes a Conductor DAG itself — skip wasted planning inference on ID 1.
        if ctx.mission_state.depth == 0
            && !ctx.safe_mode
            && ctx.identity.agent_id != crate::agent::constants::AGENT_CEO
            && !Self::is_fast_path_query(&sanitized_message)
        {
            if Self::is_conductor_plan_required(&sanitized_message) {
                match self.generate_conductor_plan(&ctx, &sanitized_message).await {
                    Ok((plan, planning_usage)) => {
                        ctx.conductor_plan = Some(plan);
                        ctx.planning_usage = planning_usage;
                    }
                    Err((e, planning_usage)) => {
                        // Invalid plans still consumed model tokens and must remain in
                        // the parent mission's cost/usage accounting.
                        ctx.planning_usage = planning_usage;
                        tracing::warn!("⚠️ [Conductor] Failed to generate Conductor plan: {:?}", e);
                    }
                }
            } else {
                tracing::debug!(
                    "🎯 [Conductor] Single-agent/localized task detected. Bypassing Conductor DAG planning."
                );
            }
        }

        Ok(ctx)
    }
}
