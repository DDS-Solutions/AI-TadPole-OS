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
//! - **Telemetry Targets**: `[Runner]`

pub mod context;
pub mod encoder;
pub mod fragments;
pub mod pruner;
pub mod toolbelt;

use crate::agent::constants::*;
use crate::agent::runner::synthesis::encoder::aaak_encode;
use crate::agent::runner::synthesis::fragments::*;
use crate::agent::runner::RunContext;
use crate::agent::sanitizer::Sanitizer;
use crate::state::AppState;
use std::collections::HashMap;

fn sanitize_prompt_json(value: &serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::String(text) => {
            serde_json::Value::String(Sanitizer::sanitize_for_prompt(text))
        }
        serde_json::Value::Array(values) => {
            serde_json::Value::Array(values.iter().map(sanitize_prompt_json).collect())
        }
        serde_json::Value::Object(values) => {
            let mut sanitized = serde_json::Map::new();
            for (key, value) in values {
                let base_key = Sanitizer::sanitize_for_prompt(key);
                let mut safe_key = base_key.clone();
                let mut suffix = 1usize;
                while sanitized.contains_key(&safe_key) {
                    safe_key = format!("{base_key}#{suffix}");
                    suffix += 1;
                }
                sanitized.insert(safe_key, sanitize_prompt_json(value));
            }
            serde_json::Value::Object(sanitized)
        }
        serde_json::Value::Number(number) => {
            let raw = number.to_string();
            let safe = Sanitizer::sanitize_for_prompt(&raw);
            if safe == raw {
                value.clone()
            } else {
                serde_json::Value::String(safe)
            }
        }
        _ => value.clone(),
    }
}

pub struct PromptAssemblerContext<'a> {
    pub directives: &'a str,
    pub reviews: &'a str,
    pub global_intelligence: &'a str,
    pub identity: &'a str,
    pub memory: &'a str,
    pub repo_map: &'a str,
    pub swarm_context: &'a str,
    pub skill_fragments: &'a str,
    pub workflow_fragments: &'a str,
    pub criticality_score: i32,
    pub failure_context: Vec<String>,
}

pub fn assemble_prompt_variables(
    ctx: &RunContext,
    state: &AppState,
    p_ctx: PromptAssemblerContext<'_>,
) -> HashMap<&'static str, String> {
    let hierarchy_label = get_hierarchy_label(ctx.identity.authority_level);
    let safe_swarm_context = Sanitizer::sanitize_for_prompt(p_ctx.swarm_context);
    let compressed_swarm_context = aaak_encode(&safe_swarm_context);

    let priority_str = if ctx.identity.agent_id == AGENT_CEO {
        "STRATEGIC OVERLORD: You are the final authority. Your priority is mission synthesis and high-level routing."
    } else if ctx.identity.agent_id == AGENT_ALPHA {
        "ALPHA MISSION COMMANDER: Your priority is tactical execution and specialist coordination."
    } else {
        "TACTICAL SPECIALIST: Your priority is focused task completion."
    };

    let raw_findings = ctx
        .recent_findings
        .as_deref()
        .unwrap_or("No recent findings inherited.");
    let raw_findings = Sanitizer::sanitize_for_prompt(raw_findings);
    let raw_findings = self::pruner::bound_for_local(
        ctx,
        &raw_findings,
        self::pruner::LOCAL_FINDINGS_MAX_BYTES,
        "inherited findings",
    );
    let deduplicated_findings =
        crate::utils::deduplicator::SwarmDeduplicator::deduplicate_syntax(&raw_findings);
    let compressed_findings = aaak_encode(&deduplicated_findings);
    let swarm_str = generate_swarm_protocols(ctx, state);

    let structural = generate_structural_components(ctx, state);

    let mut vars = HashMap::new();
    vars.insert("name", Sanitizer::sanitize_for_prompt(&ctx.identity.name));
    vars.insert(
        "agent_id",
        Sanitizer::sanitize_for_prompt(&ctx.identity.agent_id),
    );
    vars.insert("role", Sanitizer::sanitize_for_prompt(&ctx.identity.role));
    vars.insert(
        "department",
        Sanitizer::sanitize_for_prompt(&ctx.identity.department),
    );
    vars.insert(
        "description",
        Sanitizer::sanitize_for_prompt(&ctx.identity.description),
    );
    vars.insert("hierarchy_label", hierarchy_label.to_string());
    vars.insert(
        "directives",
        Sanitizer::sanitize_for_prompt(p_ctx.directives),
    );
    vars.insert("reviews", Sanitizer::sanitize_for_prompt(p_ctx.reviews));
    vars.insert(
        "global_intelligence",
        Sanitizer::sanitize_for_prompt(p_ctx.global_intelligence),
    );
    vars.insert("priority", priority_str.to_string());
    vars.insert(
        "personality",
        ctx.model_config
            .system_prompt
            .as_deref()
            .unwrap_or("No specific personality instructions.")
            .to_string(),
    );
    vars.insert("skill_fragments", p_ctx.skill_fragments.to_string());
    vars.insert("workflow_fragments", p_ctx.workflow_fragments.to_string());
    vars.insert("swarm_context", compressed_swarm_context);
    vars.insert("breadcrumbs", generate_breadcrumbs_display(ctx));
    vars.insert("findings", compressed_findings);
    let primary_goal = ctx
        .mission_state
        .primary_goal
        .as_deref()
        .unwrap_or("See mission scope for details.");
    vars.insert("primary_goal", Sanitizer::sanitize_for_prompt(primary_goal));
    vars.insert("cluster_directory", structural.cluster_directory);
    vars.insert("lineage", structural.lineage_display);
    vars.insert("skills", ctx.skills.join(", "));
    vars.insert("workflows", ctx.workflows.join(", "));
    vars.insert("filesystem_bias", structural.filesystem_bias_mandate);
    vars.insert("swarm_protocols", swarm_str);
    vars.insert("repo_map", Sanitizer::sanitize_for_prompt(p_ctx.repo_map));
    vars.insert("identity", p_ctx.identity.to_string());

    let deduplicated_memory = crate::utils::deduplicator::SwarmDeduplicator::deduplicate_syntax(
        &Sanitizer::sanitize_for_prompt(p_ctx.memory),
    );
    vars.insert("memory", deduplicated_memory);

    let graph_ctx =
        Sanitizer::sanitize_for_prompt(ctx.graph_context.as_deref().unwrap_or_default());
    vars.insert(
        "graph_context",
        self::pruner::bound_for_local(
            ctx,
            &graph_ctx,
            self::pruner::LOCAL_GRAPH_CTX_MAX_BYTES,
            "graph context",
        ),
    );
    let safe_working_memory = sanitize_prompt_json(&ctx.working_memory);
    let wm_str =
        serde_json::to_string_pretty(&safe_working_memory).unwrap_or_else(|_| "{}".to_string());
    vars.insert(
        "working_memory",
        self::pruner::bound_for_local(
            ctx,
            &wm_str,
            self::pruner::LOCAL_WORKING_MEMORY_MAX_BYTES,
            "working memory",
        ),
    );

    let raw_history = ctx
        .summarized_history
        .as_deref()
        .unwrap_or("No history summarized yet.");
    let raw_history = Sanitizer::sanitize_for_prompt(raw_history);
    let deduplicated_history =
        crate::utils::deduplicator::SwarmDeduplicator::deduplicate_syntax(&raw_history);
    let encoded_history = aaak_encode(&deduplicated_history);
    vars.insert(
        "history",
        self::pruner::bound_for_local(
            ctx,
            &encoded_history,
            self::pruner::LOCAL_HISTORY_MAX_BYTES,
            "mission history",
        ),
    );
    vars.insert("safe_mode_prefix", structural.safe_mode_prefix.clone());
    vars.insert("tool_mode_prefix", structural.tool_mode_prefix);

    if p_ctx.criticality_score > 0 {
        let failure_context = p_ctx
            .failure_context
            .iter()
            .map(|message| Sanitizer::sanitize_for_prompt(message))
            .collect::<Vec<_>>()
            .join("\n- ");
        let warning = format!("\n\n!!! SYSTEM WARNING: Critical services failed (Score: {}/3) !!!\n- {}\n!!! ACTION: Acknowledge these failures in your internal reasoning and attempt to recover missing context manually if possible. !!!\n", p_ctx.criticality_score, failure_context);
        vars.insert(
            "safe_mode_prefix",
            format!("{}{}", structural.safe_mode_prefix, warning),
        );
    }

    // Apply one final boundary to every rendered variable, including dynamic
    // fragments, breadcrumbs, workflows, and structural context assembled above.
    for value in vars.values_mut() {
        *value = Sanitizer::sanitize_for_prompt(value);
    }

    vars
}

/// Builds a lightweight conversational system prompt for `ExecutionMode::Chat`,
/// omitting heavy swarm protocols, full skill manuals, workflow fragments, vault dumps,
/// and repo maps so chat turns stay fast, natural, and concise.
pub(crate) fn build_chat_system_prompt(ctx: &RunContext) -> String {
    let name = Sanitizer::sanitize_for_prompt(&ctx.identity.name);
    let role = Sanitizer::sanitize_for_prompt(&ctx.identity.role);
    let department = Sanitizer::sanitize_for_prompt(&ctx.identity.department);

    let mut prompt = format!(
        "You are {name}, {role} ({department}) in Tadpole OS.\n\n\
         🔒 CHAT MODE (TOOLS FORBIDDEN): You are in lightweight conversational brainstorming mode.\n\
         - Do NOT call tools, emit tool syntax, start a mission, or delegate to sub-agents.\n\
         - Reply naturally, directly, and concisely (typically 1–4 short sentences or brief bullets unless the user explicitly asks for deep detail).\n\
         - Do NOT output formal Unified Technical Specifications (UTS), Socratic Gate headers, or boilerplate status preambles.\n"
    );

    if let Some(personality) = ctx
        .model_config
        .system_prompt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        // Keep agent persona bounded so legacy mission-mode instructions do not bloat chat prefill
        let safe_persona = Sanitizer::sanitize_for_prompt(personality);
        let bounded: String = safe_persona.chars().take(600).collect();
        prompt.push_str("\n### Persona Context\n");
        prompt.push_str(&bounded);
        prompt.push('\n');
    }

    if let Some(findings) = ctx
        .recent_findings
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        prompt.push_str("\n### Recent Conversation Context\n");
        prompt.push_str(&Sanitizer::sanitize_for_prompt(findings));
        prompt.push('\n');
    }

    prompt
}

impl super::AgentRunner {
    /// Constructs the final system prompt for an agent run.
    pub async fn build_system_prompt(&self, ctx: &RunContext, payload_message: &str) -> String {
        if ctx.execution_mode == crate::agent::types::ExecutionMode::Chat {
            tracing::info!(
                "⚡ [Runner] Using compact Chat Mode system prompt for agent '{}'",
                ctx.identity.agent_id
            );
            return build_chat_system_prompt(ctx);
        }

        let sanitized_payload_message = Sanitizer::sanitize_for_prompt(payload_message);
        let (directives_str, reviews_str) =
            self::context::fetch_external_context(ctx, &self.state).await;
        let directives_str = Sanitizer::sanitize_for_prompt(&directives_str);
        let directives_str = self::pruner::bound_for_local(
            ctx,
            &directives_str,
            self::pruner::LOCAL_DIRECTIVES_MAX_BYTES,
            "pending directives",
        );
        let reviews_str = Sanitizer::sanitize_for_prompt(&reviews_str);
        let reviews_str = self::pruner::bound_for_local(
            ctx,
            &reviews_str,
            self::pruner::LOCAL_REVIEWS_MAX_BYTES,
            "pending reviews",
        );

        let global_intel_str = match self::context::gather_global_intelligence(
            ctx,
            &self.state,
            &sanitized_payload_message,
        )
        .await
        {
            Ok(intel) => intel,
            Err(e) => {
                tracing::warn!("⚠️ [Global Intelligence] Vault search failed: {}.", e);
                "GLOBAL_INTEL_FAILURE: Knowledge vault was unreachable.".to_string()
            }
        };
        let global_intel_str = Sanitizer::sanitize_for_prompt(&global_intel_str);
        let global_intel_str = self::pruner::bound_for_local(
            ctx,
            &global_intel_str,
            self::pruner::LOCAL_GLOBAL_INTEL_MAX_BYTES,
            "knowledge vault",
        );

        let mut criticality_score = 0;
        let mut failure_context = Vec::new();

        let identity = match self::context::fetch_identity(&self.state).await {
            Ok(id) => id,
            Err(e) => {
                criticality_score += 1;
                failure_context.push(format!(
                    "IDENTITY_FAILURE: Core identity directives could not be loaded: {}.",
                    e
                ));
                tracing::error!("🚨 [Runner] Identity lookup failed: {}.", e);
                String::new()
            }
        };

        let memory = match self::context::fetch_memory(&self.state).await {
            Ok(mem) => mem,
            Err(e) => {
                criticality_score += 1;
                failure_context.push(format!(
                    "MEMORY_FAILURE: Long-term memory context could not be retrieved: {}.",
                    e
                ));
                tracing::error!("🚨 [Runner] Memory lookup failed: {}.", e);
                String::new()
            }
        };
        let memory = Sanitizer::sanitize_for_prompt(&memory);
        let identity = self::pruner::bound_for_local(
            ctx,
            &identity,
            self::pruner::LOCAL_IDENTITY_MAX_BYTES,
            "directives/IDENTITY.md",
        );
        let memory = self::pruner::bound_for_local(
            ctx,
            &memory,
            self::pruner::LOCAL_MEMORY_MAX_BYTES,
            "directives/LONG_TERM_MEMORY.md",
        );

        let skill_fragments_str =
            generate_skill_fragments(ctx, &self.state, &sanitized_payload_message);
        let workflow_fragments_str =
            generate_workflow_fragments(ctx, &self.state, &sanitized_payload_message);

        let swarm_context_str = match self::context::fetch_mission_context(ctx, &self.state).await {
            Ok(context) => context,
            Err(e) => {
                criticality_score += 1;
                failure_context.push(format!(
                    "SWARM_CONTEXT_FAILURE: Failed to retrieve mission context: {:?}.",
                    e
                ));
                tracing::error!(
                    "🚨 [Runner] Failed to retrieve mission context for {}: {:?}.",
                    ctx.mission_state.mission_id,
                    e
                );
                String::from("⚠️ WARNING: Failed to load shared mission context.")
            }
        };
        let swarm_context_str = Sanitizer::sanitize_for_prompt(&swarm_context_str);
        let swarm_context_str = self::pruner::bound_for_local(
            ctx,
            &swarm_context_str,
            self::pruner::LOCAL_SWARM_CTX_MAX_BYTES,
            "mission context",
        );

        let (_repo_summary, repo_map_text) = self
            .generate_repo_map(ctx, &sanitized_payload_message)
            .await;
        let repo_map_text = Sanitizer::sanitize_for_prompt(&repo_map_text);

        let personality_str = ctx.model_config.system_prompt.as_deref().unwrap_or("");
        let extra_context = [
            directives_str.as_str(),
            reviews_str.as_str(),
            global_intel_str.as_str(),
            skill_fragments_str.as_str(),
            workflow_fragments_str.as_str(),
            personality_str,
        ];

        let (pruned_repo_map, pruned_swarm_context_str) = self::pruner::prune_context(
            ctx,
            &identity,
            &memory,
            &repo_map_text,
            &swarm_context_str,
            &extra_context,
        );

        let vars = assemble_prompt_variables(
            ctx,
            &self.state,
            PromptAssemblerContext {
                directives: &directives_str,
                reviews: &reviews_str,
                global_intelligence: &global_intel_str,
                identity: &identity,
                memory: &memory,
                repo_map: &pruned_repo_map,
                swarm_context: &pruned_swarm_context_str,
                skill_fragments: &skill_fragments_str,
                workflow_fragments: &workflow_fragments_str,
                criticality_score,
                failure_context,
            },
        );

        let mut system_prompt = self.state.resources.renderer.render(
            self.state.resources.renderer.default_system_template(),
            &vars,
        );

        if is_orchestrator(ctx) && ctx.mission_state.depth <= 1 {
            system_prompt.push_str("\n\n### 🛡️ SWARM COMMANDER DIRECTIVE (ALPHA OVERLAY)\n- DECOMPOSE & DELEGATE: Deconstruct mission objectives into single-responsibility sub-tasks for cluster workers.\n- FAN-IN COMPRESSION: Filter raw terminal logs. Summarize worker results into a 4-bullet digest (Completed, Verified, Artifact URIs, Blockers).\n- WORKER GUARD: Freeze any specialist node after 2 consecutive tool failures.\n");
        }

        system_prompt = self.shorten_system_tokens(&system_prompt);

        let is_local = crate::agent::model_routing::is_local_model_config(&ctx.model_config);
        tracing::info!(
            "🏁 [Runner] Synthesizing system prompt for mission: {} (Depth: {}, Bytes: {}, Local: {}, breakdown: id={} mem={} repo={} sk={} wf={} intel={} dir={} ctx={} pers={} fnd={} wm={} hist={} rev={} proto={} cdir={} pg={} bc={})",
            ctx.mission_state.mission_id,
            ctx.mission_state.depth,
            system_prompt.len(),
            is_local,
            identity.len(),
            memory.len(),
            pruned_repo_map.len(),
            skill_fragments_str.len(),
            workflow_fragments_str.len(),
            global_intel_str.len(),
            directives_str.len(),
            pruned_swarm_context_str.len(),
            personality_str.len(),
            vars.get("findings").map_or(0, String::len),
            vars.get("working_memory").map_or(0, String::len),
            vars.get("history").map_or(0, String::len),
            vars.get("reviews").map_or(0, String::len),
            vars.get("swarm_protocols").map_or(0, String::len),
            vars.get("cluster_directory").map_or(0, String::len),
            vars.get("primary_goal").map_or(0, String::len),
            vars.get("breadcrumbs").map_or(0, String::len)
        );
        system_prompt
    }

    /// Generates the Repo Map summary.
    pub async fn generate_repo_map(
        &self,
        ctx: &RunContext,
        payload_message: &str,
    ) -> (crate::utils::graph::GraphSummary, String) {
        let role_lower = ctx.identity.role.to_ascii_lowercase();
        let is_technical_role = ctx.identity.department.contains("Technical")
            || ctx.identity.department.contains("Engineering")
            || ctx.identity.department.contains("Quality Assurance")
            || role_lower.contains("cto")
            || role_lower.contains("developer")
            || role_lower.contains("engineer")
            || role_lower.contains("auditor");

        let contains_code_keywords = payload_message
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .any(|w| {
                w.eq_ignore_ascii_case("code")
                    || w.eq_ignore_ascii_case("file")
                    || w.eq_ignore_ascii_case("files")
                    || w.eq_ignore_ascii_case("rust")
                    || w.eq_ignore_ascii_case("cargo")
                    || w.eq_ignore_ascii_case("npm")
                    || w.eq_ignore_ascii_case("compile")
                    || w.eq_ignore_ascii_case("test")
                    || w.eq_ignore_ascii_case("tests")
                    || w.eq_ignore_ascii_case("git")
                    || w.eq_ignore_ascii_case("github")
                    || w.eq_ignore_ascii_case("build")
                    || w.eq_ignore_ascii_case("architecture")
                    || w.eq_ignore_ascii_case("bug")
                    || w.eq_ignore_ascii_case("bugs")
                    || w.eq_ignore_ascii_case("refactor")
                    || w.eq_ignore_ascii_case("db")
                    || w.eq_ignore_ascii_case("database")
                    || w.eq_ignore_ascii_case("migration")
                    || w.eq_ignore_ascii_case("migrations")
                    || w.eq_ignore_ascii_case("route")
                    || w.eq_ignore_ascii_case("routes")
                    || w.eq_ignore_ascii_case("api")
                    || w.eq_ignore_ascii_case("apis")
                    || w.eq_ignore_ascii_case("endpoint")
                    || w.eq_ignore_ascii_case("endpoints")
            });

        let should_include_repo_map = (is_technical_role
            || (payload_message.len() > 10 && contains_code_keywords))
            && !ctx.safe_mode
            && ctx.mission_state.depth < 2;

        if should_include_repo_map {
            let graph = self.state.resources.get_code_graph().await;
            let summary = graph.read().generate_summary();
            (summary.clone(), summary.text)
        } else {
            (
                crate::utils::graph::GraphSummary {
                    text: "Architecture Map: Omitted for non-technical task to save tokens and prevent local CPU latency.".to_string(),
                    hot_paths: vec![],
                },
                "Architecture Map: Omitted for non-technical task to save tokens and prevent local CPU latency.".to_string(),
            )
        }
    }

    /// Manifests the agent's toolbelt.
    pub async fn build_tools(&self, ctx: &RunContext) -> crate::agent::types::ToolDefinition {
        self::toolbelt::build_tools(ctx, &self.state).await
    }

    /// Compresses common verbose status strings in system prompts to save tokens.
    pub fn shorten_system_tokens(&self, text: &str) -> String {
        // Evidence preservation: do not mutate arbitrary code, logs, and prompt tokens globally
        text.to_string()
    }
}

fn generate_breadcrumbs_display(ctx: &RunContext) -> String {
    let breadcrumbs = ctx.last_accessed_files.lock();
    if breadcrumbs.is_empty() {
        "None available.".to_string()
    } else {
        breadcrumbs.join("\n- ")
    }
}

#[cfg(test)]
mod tests {
    use crate::agent::runner::{AgentRunner, RunContext};
    use crate::state::AppState;
    use std::sync::Arc;

    #[tokio::test]
    async fn test_generate_repo_map_heuristics() {
        let state = Arc::new(AppState::new_minimal_mock().await);
        let runner = AgentRunner::new(state);

        // 1. Non-technical agent, non-technical query -> Omitted
        let mut ctx = RunContext::default();
        ctx.identity.department = "Executive".to_string();
        ctx.identity.role = "CEO".to_string();
        let (summary, text) = runner
            .generate_repo_map(&ctx, "3 day weather in zipcode 19702")
            .await;
        assert!(text.contains("Omitted for non-technical task"));
        assert!(summary.text.contains("Omitted for non-technical task"));

        // 2. Technical agent (Engineering department) -> Included
        ctx.identity.department = "Engineering".to_string();
        let (summary2, text2) = runner.generate_repo_map(&ctx, "weather").await;
        assert!(!text2.contains("Omitted for non-technical task"));
        assert!(!summary2.text.contains("Omitted for non-technical task"));

        // 3. Non-technical agent, but query contains technical keywords -> Included
        ctx.identity.department = "Executive".to_string();
        ctx.identity.role = "CEO".to_string();
        let (summary3, text3) = runner
            .generate_repo_map(&ctx, "fix a bug in rust files")
            .await;
        assert!(!text3.contains("Omitted for non-technical task"));
        assert!(!summary3.text.contains("Omitted for non-technical task"));
    }

    #[tokio::test]
    async fn test_chat_mode_uses_compact_system_prompt_without_swarm_bloat() {
        let state = Arc::new(AppState::new_minimal_mock().await);
        let runner = AgentRunner::new(state);

        let mut ctx = RunContext::default();
        ctx.identity.agent_id = "1".to_string();
        ctx.identity.name = "Agent of Nine".to_string();
        ctx.identity.role = "CEO".to_string();
        ctx.identity.department = "Executive".to_string();
        ctx.execution_mode = crate::agent::types::ExecutionMode::Chat;
        ctx.recent_findings = Some("User: Hi\nAgent of Nine: Hello!".to_string());

        let prompt = runner.build_system_prompt(&ctx, "How are you?").await;
        assert!(prompt.contains("CHAT MODE (TOOLS FORBIDDEN)"));
        assert!(prompt.contains("Agent of Nine"));
        assert!(prompt.contains("User: Hi"));
        assert!(!prompt.contains("SWARM COMMANDER DIRECTIVE"));
        assert!(!prompt.contains("Text-only responses are MISSION FAILURE"));
        assert!(
            prompt.len() < 2000,
            "Chat Mode system prompt should stay compact, got {} bytes",
            prompt.len()
        );
    }
}
