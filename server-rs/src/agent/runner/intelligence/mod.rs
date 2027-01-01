//! @docs ARCHITECTURE:Runner
//!
//! ### AI Assist Note
//! - Grouped execution context owns identity, mission state and environment; retain scope across callers.
//!
//! ### AI Context Alignment
//! - **Subsystem**: Sovereign Engine / Agent Runner / mod
//!
//! ### ⚠️ Invariants & Non-Negotiables
//! - `[Structural]` Type-safe state handling and bounded execution without unhandled panics.
//!
//! ### 🔍 Debugging & Observability
//! - **Local Errors**: none
//! - **Telemetry Targets**: none declared

pub mod fast_path;
pub mod hierarchy;
pub mod loop_detector;
pub mod monologue;
pub mod sentinel;
pub mod slot;
pub mod specification;
pub mod step_telemetry;
pub mod turn;

pub use hierarchy::resolve_hierarchy_label;
pub use loop_detector::DoomLoopDetector;

#[cfg(test)]
pub mod tests;

use crate::agent::runner::{AgentRunner, IntelligenceOutput, RunContext};
use crate::agent::types::TaskPayload;
use crate::error::AppError;

/// Result type for a single agent turn.
#[derive(Debug, Clone)]
pub enum TurnOutcome {
    /// Turn completed, continue to next turn
    Continue,
    /// Mission completed with final output
    Completed(IntelligenceOutput),
    /// Budget exceeded, halt with partial output
    BudgetExceeded(IntelligenceOutput),
}

impl AgentRunner {
    /// Handles the prompt generation, provider calls, and tool execution loop.
    pub(crate) async fn execute_intelligence_loop(
        &self,
        ctx: &RunContext,
        payload: &TaskPayload,
    ) -> Result<IntelligenceOutput, (AppError, Option<crate::agent::types::TokenUsage>)> {
        self.workflow_coordinator
            .execute_workflow(self, ctx, payload)
            .await
    }
}

/// Returns true when the agent should route straight into `Reasoning` in active Swarm mode
/// instead of stalling in tool-less Unified Technical Specification (UTS) generation.
/// Applies to `AGENT_CEO` (depth 0) and any delegated child mission (`depth > 0`) since the
/// parent already scoped the task and cannot interactively approve a Spec Review gate.
pub(crate) fn should_bypass_spec_generation(agent_id: &str, depth: u32, safe_mode: bool) -> bool {
    !safe_mode && (agent_id == crate::agent::constants::AGENT_CEO || depth > 0)
}

pub struct MissionWorkflowCoordinator {
    pub state: std::sync::Arc<crate::state::AppState>,
    #[allow(dead_code)]
    pub prompt_service: std::sync::Arc<dyn super::service_traits::PromptService>,
    pub mission_state_manager: std::sync::Arc<dyn super::service_traits::MissionStateManager>,
}

impl MissionWorkflowCoordinator {
    pub async fn execute_workflow(
        &self,
        runner: &AgentRunner,
        ctx: &RunContext,
        payload: &TaskPayload,
    ) -> Result<IntelligenceOutput, (AppError, Option<crate::agent::types::TokenUsage>)> {
        <Self as super::service_traits::WorkflowCoordinator>::execute_workflow(
            self, runner, ctx, payload,
        )
        .await
    }
}

#[async_trait::async_trait]
impl super::service_traits::WorkflowCoordinator for MissionWorkflowCoordinator {
    async fn execute_workflow(
        &self,
        runner: &AgentRunner,
        ctx: &RunContext,
        payload: &TaskPayload,
    ) -> Result<IntelligenceOutput, (AppError, Option<crate::agent::types::TokenUsage>)> {
        // --- 🛡️ [Anti-Injection Escaping] ---
        let sanitized_message =
            crate::agent::sanitizer::Sanitizer::sanitize_for_prompt(&payload.message);
        let mut sanitized_payload = payload.clone();
        sanitized_payload.message = sanitized_message;

        // --- 🛡️ [StateTransaction Boundary] ---
        let mut state_tx = crate::agent::runner::service_traits::StateTransaction::new(
            self.mission_state_manager.clone(),
            self.state.clone(),
            &ctx.identity.agent_id,
            &ctx.mission_state.mission_id,
        );

        // NOTE: All state-touching operations below this point are inside the
        // StateTransaction boundary. If commit() is never reached, the
        // status/task will be rolled back automatically via Drop.

        // --- [Mythos RAII Guard] ---
        let _turn_guard =
            hierarchy::ReasoningTurnGuard::new(ctx.identity.agent_id.clone(), self.state.clone());

        let hierarchy_label = resolve_hierarchy_label(&ctx.identity.agent_id, &ctx.identity.role);

        runner.broadcast_agent(
            ctx,
            &format!("starting task ({})...", hierarchy_label),
            "info",
        );
        runner.update_status(
            &ctx.identity.agent_id,
            &ctx.mission_state.mission_id,
            "thinking",
            Some("Consulting intelligence model..."),
        );

        // --- 📑 [System 2] Specification Check (Fix 6: AgentMissionState dispatch) ---
        let spec = crate::agent::mission::get_mission_context(
            &self.state.resources.pool,
            &ctx.mission_state.mission_id,
        )
        .await
        .map_err(|e| (e, None))?;

        let is_fast_path = AgentRunner::is_fast_path_query(&sanitized_payload.message);
        // Agent of Nine (ID 1) in active Swarm mode routes straight into Reasoning so it can
        // immediately invoke `issue_alpha_directive` to Tadpole Alpha (ID 2) instead of stalling
        // in tool-less Spec Review on turn 1. Delegated directives to Tadpole Alpha (depth > 0)
        // also skip UTS so execution/delegation begins immediately.
        let mission_state = if should_bypass_spec_generation(
            &ctx.identity.agent_id,
            ctx.mission_state.depth,
            ctx.safe_mode,
        ) {
            super::service_traits::AgentMissionState::Reasoning
        } else {
            super::service_traits::AgentMissionState::resolve(&spec, ctx.safe_mode, is_fast_path)
        };
        let output = match mission_state {
            super::service_traits::AgentMissionState::SpecificationGeneration => {
                runner
                    .handle_specification_generation_phase(ctx, &sanitized_payload, &mut state_tx)
                    .await
            }
            _ => runner.handle_reasoning_phase(ctx, &sanitized_payload).await,
        };

        match output {
            Ok(out) => {
                state_tx.commit();
                Ok(out)
            }
            Err(e) => {
                if let Err(rollback_err) = state_tx.rollback().await {
                    tracing::error!(
                        "❌ [StateTransaction] Explicit rollback failed: {:?}",
                        rollback_err
                    );
                }
                Err(e)
            }
        }
    }
}
