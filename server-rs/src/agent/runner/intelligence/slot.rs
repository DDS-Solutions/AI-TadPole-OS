//! @docs ARCHITECTURE:Runner
//!
//! ### AI Context Alignment
//! - **Subsystem**: Sovereign Engine / Agent Runner / slot
//!
//! ### 🔍 Debugging & Observability
//! - **Local Errors**: none
//! - **Telemetry Targets**: none declared

use crate::agent::runner::{AgentRunner, RunContext};

impl AgentRunner {
    pub(crate) fn activate_model_slot(
        &self,
        ctx: &RunContext,
        active_ctx: &mut RunContext,
        preferred_kind: super::super::service_traits::SlotKind,
        phase_label: &str,
    ) -> super::super::service_traits::SlotKind {
        let effective_cluster_id = ctx
            .mission_state
            .cluster_id
            .as_deref()
            .or(Some(&ctx.mission_state.mission_id));
        let effective_preferred = if ctx.execution_mode == crate::agent::types::ExecutionMode::Chat
        {
            super::super::service_traits::SlotKind::Default
        } else {
            preferred_kind
        };
        let selection = self.model_router.select_model_slot(
            &self.state,
            &ctx.agent_models,
            effective_preferred,
            effective_cluster_id,
        );
        if selection.kind != super::super::service_traits::SlotKind::Default
            || selection.privacy_local_override
        {
            let mut next_cfg = selection.config.clone();
            // Never copy cloud model IDs or remote connection fields back onto a Privacy Shield override.
            let same_provider = next_cfg.provider == active_ctx.model_config.provider;
            if !selection.privacy_local_override {
                if next_cfg.model_id.trim().is_empty() {
                    next_cfg.model_id = active_ctx.model_config.model_id.clone();
                }
                if same_provider {
                    if next_cfg.api_key.is_none() {
                        next_cfg.api_key = active_ctx.model_config.api_key.clone();
                    }
                    if next_cfg.base_url.as_deref().unwrap_or("").trim().is_empty() {
                        next_cfg.base_url = active_ctx.model_config.base_url.clone();
                    }
                    if next_cfg.custom_headers.is_none() {
                        next_cfg.custom_headers = active_ctx.model_config.custom_headers.clone();
                    }
                    if next_cfg.rpm.is_none() {
                        next_cfg.rpm = active_ctx.model_config.rpm;
                    }
                    if next_cfg.tpm.is_none() {
                        next_cfg.tpm = active_ctx.model_config.tpm;
                    }
                    if next_cfg.rpd.is_none() {
                        next_cfg.rpd = active_ctx.model_config.rpd;
                    }
                    if next_cfg.tpd.is_none() {
                        next_cfg.tpd = active_ctx.model_config.tpd;
                    }
                    if next_cfg.context_window.is_none() {
                        next_cfg.context_window = active_ctx.model_config.context_window;
                    }
                    if next_cfg.extra_parameters.is_none() {
                        next_cfg.extra_parameters =
                            active_ctx.model_config.extra_parameters.clone();
                    }
                }
            }
            if next_cfg.skills.is_none() {
                next_cfg.skills = active_ctx.model_config.skills.clone();
            }
            if next_cfg.workflows.is_none() {
                next_cfg.workflows = active_ctx.model_config.workflows.clone();
            }
            if next_cfg.mcp_tools.is_none() {
                next_cfg.mcp_tools = active_ctx.model_config.mcp_tools.clone();
            }
            active_ctx.model_config = next_cfg;
            active_ctx.provider_name = active_ctx.model_config.provider.to_string().to_lowercase();
            let msg = if selection.privacy_local_override {
                format!(
                    "Orchestrator: Privacy Shield active; using Local Slot ({}) for {}",
                    active_ctx.model_config.model_id, phase_label
                )
            } else {
                format!(
                    "Orchestrator: Switching slot ({}) for {}",
                    active_ctx.model_config.model_id, phase_label
                )
            };
            self.broadcast_agent(ctx, &msg, "pulse");
        }
        selection.kind
    }

    pub(crate) fn apply_slot_override(&self, active_ctx: &mut RunContext, slot: &str) {
        let Some(agent_entry) = self
            .state
            .registry
            .agents
            .get(&active_ctx.identity.agent_id)
        else {
            return;
        };
        let a = agent_entry.value();
        let slot_cfg = match slot {
            "planning"
                if a.models
                    .planning_slot
                    .as_ref()
                    .is_some_and(|s| !s.model_id.trim().is_empty()) =>
            {
                a.models.planning_slot.as_ref()
            }
            "execution"
                if a.models
                    .execution_slot
                    .as_ref()
                    .is_some_and(|s| !s.model_id.trim().is_empty()) =>
            {
                a.models.execution_slot.as_ref()
            }
            _ => Some(&a.models.model),
        };
        if let Some(cfg) = slot_cfg {
            active_ctx.model_config = cfg.clone();
            active_ctx.provider_name = cfg.provider.to_string().to_lowercase();
            tracing::info!("🔄 [Builder-Debugger Swap] Active context model config updated to slot '{}' (model: {})", slot, cfg.model_id);
        }
    }
}
