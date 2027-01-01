//! @docs ARCHITECTURE:Runner
//!
//! ### AI Assist Note
//! - Grouped execution context owns identity, mission state and environment; retain scope across callers.
//!
//! ### AI Context Alignment
//! - **Subsystem**: Sovereign Engine / Agent Runner / fragments
//!
//! ### ⚠️ Invariants & Non-Negotiables
//! - `[Structural]` Type-safe state handling and bounded execution without unhandled panics.
//!
//! ### 🔍 Debugging & Observability
//! - **Local Errors**: none
//! - **Telemetry Targets**: none declared

use crate::agent::constants::*;
use crate::agent::model_routing::is_local_model_config;
use crate::agent::runner::synthesis::pruner::safe_truncate;
use crate::agent::runner::RunContext;
use crate::agent::types::RoleAuthorityLevel;
use crate::state::AppState;

const LOCAL_SKILL_DESC_MAX_CHARS: usize = 180;
const LOCAL_SKILL_EXPANDED_MAX_CHARS: usize = 1_000;
const LOCAL_SKILL_CONSTRAINT_MAX_ITEMS: usize = 4;
const LOCAL_SKILL_CONSTRAINT_MAX_CHARS: usize = 140;
const LOCAL_MAX_EXPANDED_SKILLS: usize = 2;
const LOCAL_SKILL_FRAGMENTS_MAX_BYTES: usize = 1_800;
const LOCAL_WORKFLOW_SUMMARY_MAX_CHARS: usize = 160;
const LOCAL_WORKFLOW_EXPANDED_MAX_CHARS: usize = 1_000;
const LOCAL_MAX_EXPANDED_WORKFLOWS: usize = 2;
const LOCAL_WORKFLOW_FRAGMENTS_MAX_BYTES: usize = 1_500;
const LOCAL_CLUSTER_DIR_MAX_BYTES: usize = 1_500;

fn compact_specialist_entry(raw: &str) -> String {
    // Converts `- id (Role: foo, Dept: bar): desc [Skills: ... | Workflows: ...]`
    // into `- id (foo)` so all specialists fit concisely in local context budgets.
    let trimmed = raw.trim();
    if let Some((prefix, _)) = trimmed.split_once("): ") {
        if let Some((head, role_part)) = prefix.split_once(" (Role: ") {
            let role = role_part
                .split_once(", Dept:")
                .map_or(role_part, |(r, _)| r)
                .trim();
            return format!("{} ({})", head.trim(), role);
        }
        return format!("{})", prefix);
    }
    truncate_chars(trimmed, 80)
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    let mut chars = trimmed.chars();
    let prefix: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{prefix}...")
    } else {
        prefix
    }
}

fn is_explicitly_referenced(name: &str, payload_message: &str) -> bool {
    let target = name.trim().to_lowercase();
    if target.is_empty() {
        return false;
    }
    payload_message
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric() && c != '-' && c != '_')
        .any(|token| token == target)
}

fn extract_workflow_summary(content: &str) -> String {
    let mut in_frontmatter = false;
    let mut in_html_comment = false;
    for (idx, raw_line) in content.lines().enumerate() {
        let mut line = raw_line.trim();
        if idx == 0 && line == "---" {
            in_frontmatter = true;
            continue;
        }
        if in_frontmatter {
            if line == "---" {
                in_frontmatter = false;
            }
            continue;
        }
        // Skip single-line and multi-line HTML comment blocks (e.g. `<!-- ... -->`).
        loop {
            if in_html_comment {
                if let Some(end_idx) = line.find("-->") {
                    in_html_comment = false;
                    line = line[end_idx + 3..].trim();
                    continue;
                }
                line = "";
                break;
            }
            if let Some(start_idx) = line.find("<!--") {
                if start_idx == 0 {
                    if let Some(end_rel) = line[4..].find("-->") {
                        line = line[4 + end_rel + 3..].trim();
                        continue;
                    }
                    in_html_comment = true;
                    line = "";
                    break;
                }
                // Keep any prose before an inline comment start; skip remainder if unclosed.
                if !line[start_idx + 4..].contains("-->") {
                    in_html_comment = true;
                }
                line = line[..start_idx].trim();
            }
            break;
        }
        if line.is_empty() || line.starts_with('>') || line == "---" {
            continue;
        }
        let cleaned = line.trim_start_matches('#').trim();
        if !cleaned.is_empty() {
            return truncate_chars(cleaned, LOCAL_WORKFLOW_SUMMARY_MAX_CHARS);
        }
    }
    "Summary unavailable; invoke by name to expand.".to_string()
}

pub fn get_hierarchy_label(level: RoleAuthorityLevel) -> &'static str {
    match level {
        RoleAuthorityLevel::Executive => "EXECUTIVE (Tier 0)",
        RoleAuthorityLevel::Management => "ORCHESTRATOR (Tier 1)",
        RoleAuthorityLevel::Specialist => "SPECIALIST (Tier 2)",
        RoleAuthorityLevel::Observer => "AUDITOR (Tier 3)",
    }
}

/// Checks if an execution context has orchestrator/commander authority.
pub fn is_orchestrator(ctx: &RunContext) -> bool {
    ctx.identity.agent_id == AGENT_CEO
        || ctx.identity.agent_id == AGENT_ALPHA
        || ctx.identity.authority_level == RoleAuthorityLevel::Executive
        || ctx.identity.authority_level == RoleAuthorityLevel::Management
        || {
            let role_lower = ctx.identity.role.to_lowercase();
            matches!(
                role_lower.as_str(),
                "ceo" | "coo" | "cto" | "commander" | "alpha" | "orchestrator"
            ) || role_lower.split(|c: char| !c.is_alphanumeric()).any(|w| {
                matches!(
                    w,
                    "ceo" | "coo" | "cto" | "commander" | "alpha" | "orchestrator"
                )
            })
        }
}

pub fn generate_swarm_protocols(ctx: &RunContext, state: &AppState) -> String {
    let mut swarm_protocols = state.resources.acl.get_role_protocols(
        &ctx.identity.agent_id,
        &ctx.identity.role,
        ctx.identity.authority_level,
    );

    // Add shared/invariant swarm rules
    if ctx.model_config.supports_native_tools() {
        swarm_protocols.push("NO NARRATION: Do not explain strategy or tool options. CALL THE TOOLS. Text-only responses are MISSION FAILURE.".to_string());
    } else {
        swarm_protocols.push("STRUCTURED SYNTHESIS: Native tool calling is not supported by this model engine. Provide rigorous, direct, factual textual analysis without fictitious tool call syntax.".to_string());
    }
    swarm_protocols
        .push("COMPLETION: Complete ALL steps autonomously before reporting back.".to_string());
    swarm_protocols.push("OVERSIGHT TRUST: Never ask for permission. The system handles approval flows automatically.".to_string());
    swarm_protocols.push("SOURCE OF TRUTH: Prioritize codebase tools (read_codebase_file) over general RAG for code queries.".to_string());
    swarm_protocols.push("TOKEN HYGIENE: For large codebase files (>100 lines), you MUST use 'grep_search' or 'list_file_symbols' (Phase 1) to identify target line ranges first, then use 'read_codebase_file' or 'read_file' with 'start_line' and 'end_line' specified (Phase 2). Reading entire large files directly is FORBIDDEN and causes context collapse. NOTE: 'list_file_symbols' and 'get_symbol_body' only accept paths to individual source files; passing directory paths will result in an Access Denied error. Use 'list_files' or 'grep_search' for directories.".to_string());
    swarm_protocols.push(format!("RECURSION PROTECTION: You are FORBIDDEN from recruiting agents in your LINEAGE ({:?}) or YOURSELF ({}).", ctx.mission_state.lineage, ctx.identity.agent_id));
    swarm_protocols.push("GROUNDING INVARIANT: You are strictly FORBIDDEN from asserting that an audit, report, or phase has concluded unless you have verified the artifact exists on disk using read tools. Never fabricate status, reports, or non-existent API versions.".to_string());

    // Delegation Mandate for Orchestrators/Commanders lacking direct shell execution permissions
    if !ctx.skills.contains(&"execute_shell".to_string()) && is_orchestrator(ctx) {
        swarm_protocols.push(
            "DELEGATION MANDATE: As Swarm Commander/Orchestrator, direct shell ('execute_shell') and file search ('grep_search') tools are restricted for your role. You MUST use 'spawn_subagent' or 'send_mission_directive' to recruit or delegate file and shell operations to specialized execution worker nodes (e.g. 'coder' or 'audit_specialist').".to_string(),
        );
    }

    swarm_protocols
        .iter()
        .enumerate()
        .map(|(i, p)| format!("{}. {}", i + 1, p))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Container for structural components of the system prompt.
#[derive(Debug, Clone)]
pub struct StructuralComponents {
    pub cluster_directory: String,
    pub filesystem_bias_mandate: String,
    pub lineage_display: String,
    pub is_orchestrator: bool,
    pub safe_mode_prefix: String,
    pub tool_mode_prefix: String,
}

pub fn generate_structural_components(ctx: &RunContext, state: &AppState) -> StructuralComponents {
    let cluster_specialists = state.registry.list_active_specialists();
    let orchestrator_flag = is_orchestrator(ctx);

    // --- Cluster Directory ---
    let use_local_compact = is_local_model_config(&ctx.model_config);
    let cluster_directory = if use_local_compact && !orchestrator_flag {
        "Subagent recruitment disabled for specialist role; report results to Tadpole Alpha (ID: 2)."
            .to_string()
    } else if cluster_specialists.is_empty() {
        "No specialized agents currently registered in the cluster pool. You are encouraged to recruit a NEW specialist ID (e.g. 'researcher', 'coder') if needed.".to_string()
    } else if use_local_compact {
        let mut compact: Vec<String> = cluster_specialists
            .into_iter()
            .map(|entry| compact_specialist_entry(&entry))
            .collect();
        compact.sort();
        let joined = compact.join("\n");
        if joined.len() > LOCAL_CLUSTER_DIR_MAX_BYTES {
            safe_truncate(&joined, LOCAL_CLUSTER_DIR_MAX_BYTES)
        } else {
            joined
        }
    } else {
        cluster_specialists
            .into_iter()
            .map(|id| {
                if orchestrator_flag {
                    id
                } else {
                    match id.as_str() {
                        AGENT_CEO => "[SYSTEM_EXECUTIVE]".to_string(),
                        AGENT_ALPHA => "[SYSTEM_COMMANDER]".to_string(),
                        other => other.to_string(),
                    }
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    // --- Mission Bias ---
    let filesystem_bias_mandate = if has_file_system_capability(ctx) {
        "DATA_ACCESS: PERMITTED. You represent a specialist with localized I/O authority."
            .to_string()
    } else {
        "DATA_ACCESS: RESTRICTED. Direct filesystem mutation is disabled. Use swarm recruitment for I/O.".to_string()
    };

    // --- Lineage Display ---
    let lineage_display = if ctx.mission_state.lineage.is_empty() {
        "None (You are the root node)".to_string()
    } else {
        let path_parts: Vec<String> = ctx
            .mission_state
            .lineage
            .iter()
            .map(|id| {
                if orchestrator_flag {
                    id.clone()
                } else {
                    match id.as_str() {
                        AGENT_CEO => "EXECUTIVE".to_string(),
                        AGENT_ALPHA => "COMMANDER".to_string(),
                        _ => id.clone(),
                    }
                }
            })
            .collect();
        path_parts.join(" -> ")
    };

    // --- Prefixes ---
    let safe_mode_prefix = match ctx.execution_mode {
        crate::agent::types::ExecutionMode::Chat => {
            "🔒 CHAT MODE (TOOLS FORBIDDEN): You are in lightweight conversational brainstorm mode. \
             Do NOT attempt to call any tools, do NOT start a mission, and do NOT delegate to sub-agents. \
             Respond directly with clear, concise natural language.\n"
                .to_string()
        }
        crate::agent::types::ExecutionMode::Plan => {
            "🔍 PLAN MODE (READ-ONLY RESEARCH): You are in read-only planning mode. \
             You may use read-only inspection tools to verify codebase facts and formulate a plan, \
             but file mutations, shell execution, and swarm delegation are strictly forbidden.\n"
                .to_string()
        }
        crate::agent::types::ExecutionMode::Swarm if ctx.safe_mode => {
            "🔍 PLAN MODE (READ-ONLY): Mutations and swarm delegation are disabled.\n".to_string()
        }
        crate::agent::types::ExecutionMode::Swarm => {
            "🔓 SWARM MODE (ACTIVE): You have authority to propose, delegate, and execute mutations within your workspace scope under Oversight governance.\n".to_string()
        }
    };

    let tool_mode_prefix = if ctx.analysis {
        "🛠️ TOOL EVOLUTION: You are in ANALYSIS mode. Propose architectural changes.".to_string()
    } else {
        "⚙️ TOOL REFINEMENT: Standard operation.".to_string()
    };

    StructuralComponents {
        cluster_directory,
        filesystem_bias_mandate,
        lineage_display,
        is_orchestrator: orchestrator_flag,
        safe_mode_prefix,
        tool_mode_prefix,
    }
}

pub fn has_file_system_capability(ctx: &RunContext) -> bool {
    is_orchestrator(ctx)
        || ctx.skills.iter().any(|s| {
            matches!(
                s.as_str(),
                "filesystem"
                    | "read_file"
                    | "write_file"
                    | "list_files"
                    | "delete_file"
                    | "clean-code"
                    | "rust-pro"
                    | "code-review-graph"
                    | "code-review"
                    | "code-review-checklist"
                    | "tdd-workflow"
                    | "lint-and-validate"
                    | "systematic-debugging"
                    | "verify-changes"
                    | "research"
                    | "domain-modeling"
                    | "architecture"
                    | "bash-linux"
                    | "powershell-windows"
                    | "python-patterns"
                    | "adg-governance"
            )
        })
}

pub fn generate_skill_fragments(
    ctx: &RunContext,
    state: &AppState,
    payload_message: &str,
) -> String {
    let use_local_compact = is_local_model_config(&ctx.model_config);
    let mut expanded_count = 0usize;
    let mut skill_fragments = Vec::new();
    for skill_name in &ctx.skills {
        if let Some(skill_entry) = state.registry.skills.skills.get(skill_name) {
            let skill = skill_entry.value();
            if use_local_compact {
                let desc = if skill.description.trim().is_empty() {
                    "See skill name for scope.".to_string()
                } else {
                    truncate_chars(&skill.description, LOCAL_SKILL_DESC_MAX_CHARS)
                };
                let mut block = format!("- **[{}]**: {}", skill.name, desc);
                let referenced = is_explicitly_referenced(&skill.name, payload_message)
                    || is_explicitly_referenced(skill_name, payload_message);
                if referenced && expanded_count < LOCAL_MAX_EXPANDED_SKILLS {
                    if let Some(instructions) = &skill.full_instructions {
                        expanded_count += 1;
                        block.push_str(&format!(
                            "\n  Instructions: {}",
                            truncate_chars(instructions, LOCAL_SKILL_EXPANDED_MAX_CHARS)
                        ));
                    }
                }
                if let Some(constraints) = &skill.negative_constraints {
                    if !constraints.is_empty() {
                        let compact_constraints = constraints
                            .iter()
                            .take(LOCAL_SKILL_CONSTRAINT_MAX_ITEMS)
                            .map(|c| truncate_chars(c, LOCAL_SKILL_CONSTRAINT_MAX_CHARS))
                            .collect::<Vec<_>>()
                            .join("; ");
                        block.push_str(&format!("\n  Prohibited: {}", compact_constraints));
                    }
                }
                skill_fragments.push(block);
            } else {
                if let Some(instructions) = &skill.full_instructions {
                    skill_fragments.push(format!(
                        "### [{}] Full Instructions:\n{}",
                        skill.name, instructions
                    ));
                }
                if let Some(constraints) = &skill.negative_constraints {
                    if !constraints.is_empty() {
                        skill_fragments.push(format!(
                            "### [{}] Negative Constraints (PROHIBITED USES):\n- {}",
                            skill.name,
                            constraints.join("\n- ")
                        ));
                    }
                }
            }
        } else {
            tracing::debug!(
                "ℹ️ [Synthesis] Skill '{}' in context for agent {} not found in skills registry",
                skill_name,
                ctx.identity.agent_id
            );
        }
    }
    if skill_fragments.is_empty() {
        String::new()
    } else if use_local_compact {
        let joined = skill_fragments.join("\n");
        let bounded = if joined.len() > LOCAL_SKILL_FRAGMENTS_MAX_BYTES {
            safe_truncate(&joined, LOCAL_SKILL_FRAGMENTS_MAX_BYTES)
        } else {
            joined
        };
        format!(
            "\nSKILL INDEX (L1 Progressive Disclosure; name a skill to expand instructions):\n{}\n",
            bounded
        )
    } else {
        format!(
            "\nSKILL-SPECIFIC DEEP INSTRUCTIONS:\n{}\n",
            skill_fragments.join("\n\n")
        )
    }
}

pub fn generate_workflow_fragments(
    ctx: &RunContext,
    state: &AppState,
    payload_message: &str,
) -> String {
    let use_local_compact = is_local_model_config(&ctx.model_config);
    let mut expanded_count = 0usize;
    let mut workflow_fragments = Vec::new();
    for workflow_name in &ctx.workflows {
        if let Some(wf_entry) = state.registry.skills.workflows.get(workflow_name) {
            let wf = wf_entry.value();
            if use_local_compact {
                let referenced = is_explicitly_referenced(&wf.name, payload_message)
                    || is_explicitly_referenced(workflow_name, payload_message);
                if referenced && expanded_count < LOCAL_MAX_EXPANDED_WORKFLOWS {
                    expanded_count += 1;
                    workflow_fragments.push(format!(
                        "### [{}] Workflow Procedure:\n{}",
                        wf.name,
                        truncate_chars(&wf.content, LOCAL_WORKFLOW_EXPANDED_MAX_CHARS)
                    ));
                } else {
                    workflow_fragments.push(format!(
                        "- **[{}]**: {}",
                        wf.name,
                        extract_workflow_summary(&wf.content)
                    ));
                }
            } else {
                workflow_fragments.push(format!(
                    "### [{}] Workflow Procedure:\n{}",
                    wf.name, wf.content
                ));
            }
        } else {
            tracing::debug!(
                "ℹ️ [Synthesis] Workflow '{}' in context for agent {} not found in workflows registry",
                workflow_name,
                ctx.identity.agent_id
            );
        }
    }
    if workflow_fragments.is_empty() {
        String::new()
    } else if use_local_compact {
        let joined = workflow_fragments.join("\n");
        let bounded = if joined.len() > LOCAL_WORKFLOW_FRAGMENTS_MAX_BYTES {
            safe_truncate(&joined, LOCAL_WORKFLOW_FRAGMENTS_MAX_BYTES)
        } else {
            joined
        };
        format!(
            "\nWORKFLOW INDEX (L1 Progressive Disclosure; reference a workflow name to expand):\n{}\n",
            bounded
        )
    } else {
        format!(
            "\nWORKFLOW-SPECIFIC PROCEDURES:\n{}\n",
            workflow_fragments.join("\n\n")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_orchestrator() {
        let mut ctx = RunContext::default();
        ctx.identity.agent_id = "1".to_string();
        assert!(is_orchestrator(&ctx));

        ctx.identity.agent_id = "analyst".to_string();
        ctx.identity.role = "Data Analyst".to_string();
        assert!(!is_orchestrator(&ctx));

        ctx.identity.role = "Swarm Mission Commander".to_string();
        assert!(is_orchestrator(&ctx));

        // Must NOT match roles with 'coo' as a substring like 'Coordinator'
        ctx.identity.role = "Coordinator".to_string();
        assert!(!is_orchestrator(&ctx));

        ctx.identity.role = "coo_lead".to_string();
        assert!(is_orchestrator(&ctx));
    }

    #[tokio::test]
    async fn test_generate_swarm_protocols_toolless_model() {
        let state = AppState::new_minimal_mock().await;
        let mut ctx = RunContext::default();
        ctx.model_config.model_id = "phi3-mini".to_string();
        let protocols = generate_swarm_protocols(&ctx, &state);
        assert!(!protocols.contains("Text-only responses are MISSION FAILURE"));
        assert!(protocols.contains("STRUCTURED SYNTHESIS"));

        ctx.model_config.model_id = "gpt-4o".to_string();
        let protocols_with_tools = generate_swarm_protocols(&ctx, &state);
        assert!(protocols_with_tools.contains("Text-only responses are MISSION FAILURE"));
    }

    #[test]
    fn test_has_file_system_capability_engineering_skills() {
        let mut ctx = RunContext::default();
        ctx.identity.agent_id = "specialist-1".to_string();
        ctx.identity.role = "Security Auditor".to_string();
        assert!(!has_file_system_capability(&ctx));

        ctx.skills.push("rust-pro".to_string());
        assert!(has_file_system_capability(&ctx));

        ctx.skills.clear();
        ctx.skills.push("code-review-graph".to_string());
        assert!(has_file_system_capability(&ctx));

        ctx.skills.clear();
        ctx.skills.push("clean-code".to_string());
        assert!(has_file_system_capability(&ctx));
    }

    #[tokio::test]
    async fn test_local_endpoint_uses_progressive_disclosure_for_skills_and_workflows() {
        use crate::agent::script_skills::{SkillDefinition, WorkflowDefinition};
        use crate::agent::types::ModelProvider;

        let state = AppState::new_minimal_mock().await;
        let long_body = "Detailed procedure step. ".repeat(180);
        state.registry.skills.skills.insert(
            "coordinator-mode".to_string(),
            SkillDefinition {
                id: Some("coordinator-mode".to_string()),
                name: "coordinator-mode".to_string(),
                description: "Coordinates parallel specialist workers safely.".to_string(),
                execution_command: String::new(),
                schema: serde_json::json!({}),
                oversight_required: false,
                doc_url: None,
                tags: None,
                full_instructions: Some(long_body.clone()),
                negative_constraints: Some(vec!["Never bypass oversight".to_string()]),
                verification_script: None,
                category: "core".to_string(),
                security_score: None,
                security_severity: None,
                security_report: None,
            },
        );
        state.registry.skills.workflows.insert(
            "orchestrate".to_string(),
            WorkflowDefinition {
                id: Some("orchestrate".to_string()),
                name: "orchestrate".to_string(),
                content: format!(
                    "---\ndescription: test\n---\n> [!IMPORTANT]\n# Orchestrate Swarm\n{long_body}"
                ),
                doc_url: None,
                tags: None,
                category: "core".to_string(),
            },
        );

        let mut local_ctx = RunContext::default();
        local_ctx.model_config.provider = ModelProvider::Ollama;
        local_ctx.model_config.model_id = "local-test-model".to_string();
        local_ctx.skills = vec!["coordinator-mode".to_string()];
        local_ctx.workflows = vec!["orchestrate".to_string()];

        let compact_skills =
            generate_skill_fragments(&local_ctx, &state, "call get_system_metrics");
        let compact_workflows =
            generate_workflow_fragments(&local_ctx, &state, "call get_system_metrics");
        assert!(compact_skills.contains("coordinator-mode"));
        assert!(compact_skills.contains("Coordinates parallel specialist workers safely."));
        assert!(compact_skills.contains("Never bypass oversight"));
        assert!(!compact_skills.contains("Detailed procedure step."));
        assert!(compact_workflows.contains("orchestrate"));
        assert!(compact_workflows.contains("Orchestrate Swarm"));
        assert!(!compact_workflows.contains("Detailed procedure step."));
        assert!(compact_skills.len() + compact_workflows.len() < 900);

        let expanded_workflow =
            generate_workflow_fragments(&local_ctx, &state, "run /orchestrate now");
        assert!(expanded_workflow.contains("Detailed procedure step."));
        assert!(expanded_workflow.len() < 2_100);

        let mut cloud_ctx = local_ctx.clone();
        cloud_ctx.model_config.provider = ModelProvider::Openai;
        cloud_ctx.model_config.base_url = None;
        let cloud_skills = generate_skill_fragments(&cloud_ctx, &state, "call get_system_metrics");
        let cloud_workflows =
            generate_workflow_fragments(&cloud_ctx, &state, "call get_system_metrics");
        assert!(cloud_skills.contains(&long_body));
        assert!(cloud_workflows.contains(&long_body));
    }

    #[test]
    fn test_extract_workflow_summary_skips_multiline_html_comments() {
        let content = "---\ndescription: demo\n---\n<!--\nmulti-line header\nstill inside comment\n-->\n# Real Workflow Heading\nDetails follow.";
        assert_eq!(extract_workflow_summary(content), "Real Workflow Heading");

        let inline = "<!-- short --> Visible Summary Line";
        assert_eq!(extract_workflow_summary(inline), "Visible Summary Line");
    }

    #[tokio::test]
    async fn test_local_skill_expansion_cap_and_hard_byte_cap() {
        use crate::agent::script_skills::SkillDefinition;
        use crate::agent::types::ModelProvider;

        let state = AppState::new_minimal_mock().await;
        let mut names = Vec::new();
        for i in 0..15 {
            let name = format!("skill-{i:02}");
            state.registry.skills.skills.insert(
                name.clone(),
                SkillDefinition {
                    id: Some(name.clone()),
                    name: name.clone(),
                    description: "Verbose skill summary for testing hard local byte caps. "
                        .repeat(4),
                    execution_command: String::new(),
                    schema: serde_json::json!({}),
                    oversight_required: false,
                    doc_url: None,
                    tags: None,
                    full_instructions: Some(format!("MARKER_{i:02} ") + &"instruction ".repeat(90)),
                    negative_constraints: None,
                    verification_script: None,
                    category: "core".to_string(),
                    security_score: None,
                    security_severity: None,
                    security_report: None,
                },
            );
            names.push(name);
        }

        let mut ctx = RunContext::default();
        ctx.model_config.provider = ModelProvider::Ollama;
        ctx.model_config.model_id = "local-test".to_string();
        ctx.skills = names;

        // 3 explicitly referenced skills -> only first 2 expand
        let out = generate_skill_fragments(&ctx, &state, "use skill-00 skill-01 skill-02");
        assert!(out.contains("MARKER_00"));
        assert!(out.contains("MARKER_01"));
        assert!(!out.contains("MARKER_02"));

        // Hard byte cap prevents unbounded local prompt growth across 15 skills
        assert!(
            out.len() <= LOCAL_SKILL_FRAGMENTS_MAX_BYTES + 120,
            "Expected skill index capped near {} bytes, got {}",
            LOCAL_SKILL_FRAGMENTS_MAX_BYTES,
            out.len()
        );
    }

    #[tokio::test]
    async fn test_local_cluster_directory_omitted_for_specialists_and_compacted_for_orchestrators()
    {
        use crate::agent::types::{EngineAgent, ModelProvider};

        let state = AppState::new_minimal_mock().await;
        for i in 0..40 {
            let id = if i == 0 {
                "coder".to_string()
            } else {
                format!("spec-{i:02}")
            };
            let mut a = EngineAgent::default();
            a.identity.id = id.clone();
            a.identity.role = "engineer".to_string();
            a.identity.department = "Engineering".to_string();
            a.identity.description = "Verbose description ".repeat(15);
            a.capabilities.skills = vec!["rust-pro".to_string(), "clean-code".to_string()];
            state.registry.agents.insert(id, a);
        }

        let mut specialist_ctx = RunContext::default();
        specialist_ctx.identity.agent_id = "coder".to_string();
        specialist_ctx.identity.role = "designer".to_string();
        specialist_ctx.model_config.provider = ModelProvider::Ollama;
        let spec_comp = generate_structural_components(&specialist_ctx, &state);
        assert!(spec_comp.cluster_directory.len() < 120);
        assert!(spec_comp.cluster_directory.contains("disabled"));

        let mut orch_ctx = specialist_ctx.clone();
        orch_ctx.identity.agent_id = AGENT_ALPHA.to_string();
        orch_ctx.identity.role = "coo".to_string();
        let orch_comp = generate_structural_components(&orch_ctx, &state);
        assert!(orch_comp.cluster_directory.contains("- coder (engineer)"));
        assert!(!orch_comp.cluster_directory.contains("Verbose description"));
        assert!(orch_comp.cluster_directory.len() <= LOCAL_CLUSTER_DIR_MAX_BYTES + 120);
    }
}
