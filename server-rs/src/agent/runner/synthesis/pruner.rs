//! @docs ARCHITECTURE:Runner
//!
//! ### AI Context Alignment
//! - **Subsystem**: Sovereign Engine / Agent Runner / pruner
//!
//! ### AI Assist Note
//! - Enforce bounded token budgets against model context window without unhandled panics.
//!
//! ### 🔍 Debugging & Observability
//! - **Local Errors**: none
//! - **Telemetry Targets**: none declared

use crate::agent::model_routing::is_local_model_config;
use crate::agent::runner::RunContext;
use crate::agent::tokenizer::TokenizerService;

pub(crate) const LOCAL_PROMPT_SAFE_BUDGET_TOKENS: usize = 3_000;
pub(crate) const LOCAL_PROMPT_HARD_BUDGET_TOKENS: usize = 4_000;
pub(crate) const LOCAL_IDENTITY_MAX_BYTES: usize = 1_500;
pub(crate) const LOCAL_MEMORY_MAX_BYTES: usize = 1_000;
pub(crate) const LOCAL_REPO_MAP_MAX_BYTES: usize = 1_000;
pub(crate) const LOCAL_DIRECTIVES_MAX_BYTES: usize = 1_500;
pub(crate) const LOCAL_REVIEWS_MAX_BYTES: usize = 800;
pub(crate) const LOCAL_GLOBAL_INTEL_MAX_BYTES: usize = 1_200;
pub(crate) const LOCAL_FINDINGS_MAX_BYTES: usize = 1_200;
pub(crate) const LOCAL_SWARM_CTX_MAX_BYTES: usize = 1_500;
pub(crate) const LOCAL_WORKING_MEMORY_MAX_BYTES: usize = 800;
pub(crate) const LOCAL_HISTORY_MAX_BYTES: usize = 1_000;
pub(crate) const LOCAL_GRAPH_CTX_MAX_BYTES: usize = 800;

/// Bounds large static governance documents on local endpoints so CPU inference
/// stays responsive while preserving the ability to read the full file on demand.
pub(crate) fn bound_for_local(
    ctx: &RunContext,
    text: &str,
    max_bytes: usize,
    label: &str,
) -> String {
    if !is_local_model_config(&ctx.model_config) || text.len() <= max_bytes {
        return text.to_string();
    }
    let truncated = safe_truncate(text, max_bytes);
    format!("{truncated} (local context budget; read {label} if needed)")
}

/// Handles context pruning based on model-aware token count (TPM Protection).
pub fn prune_context(
    ctx: &RunContext,
    identity: &str,
    memory: &str,
    repo_map: &str,
    swarm_context_str: &str,
    extra_context: &[&str],
) -> (String, String) {
    let model_id = &ctx.model_config.model_id;
    let context_window = ctx.model_config.context_window.unwrap_or(128_000) as usize;
    let is_local = is_local_model_config(&ctx.model_config);
    // Base prompt budget on model context window, reserving 25% headroom for input payload and
    // output generation. Local endpoints additionally enforce a bounded prompt budget so large
    // advertised context windows do not cause multi-minute CPU prefill stalls.
    let effective_limit = if is_local {
        context_window.min(LOCAL_PROMPT_HARD_BUDGET_TOKENS)
    } else {
        context_window
    };
    let safe_limit = if is_local {
        ((context_window as f32 * 0.75) as usize).min(LOCAL_PROMPT_SAFE_BUDGET_TOKENS)
    } else {
        (context_window as f32 * 0.75) as usize
    };

    let mut pruned_repo_map = if is_local && repo_map.len() > LOCAL_REPO_MAP_MAX_BYTES {
        bound_for_local(
            ctx,
            repo_map,
            LOCAL_REPO_MAP_MAX_BYTES,
            "repository map via list_files",
        )
    } else {
        repo_map.to_string()
    };
    let mut pruned_swarm_context = swarm_context_str.to_string();

    let extra_combined = extra_context.join("");
    let get_total_tokens = |repo: &str, swarm: &str| {
        let combined = format!("{}{}{}{}{}", identity, memory, repo, swarm, extra_combined);
        TokenizerService::count_tokens(model_id, &combined)
    };

    let mut current_tokens = get_total_tokens(&pruned_repo_map, &pruned_swarm_context);

    if current_tokens > safe_limit {
        tracing::warn!(
            "⚠️ [Pruning] Context size {} tokens exceeds safe limit {} for model {} (context_window={}). Applying semantic weights.",
            current_tokens,
            safe_limit,
            model_id,
            context_window
        );

        // 1. Prune Repo Map (Weight: 0.8)
        if current_tokens > safe_limit {
            let weight = ctx.resource_weights.get("repo_map").cloned().unwrap_or(0.8);
            if weight < 1.0 {
                pruned_repo_map =
                    "⚠️ Repo Map pruned due to context limits. Use 'list_files' for discovery."
                        .to_string();
                current_tokens = get_total_tokens(&pruned_repo_map, &pruned_swarm_context);
            }
        }

        // 2. Prune Swarm Context (Weight: 1.0)
        if current_tokens > safe_limit {
            let target_len = (pruned_swarm_context.len() as f32 * 0.5) as usize;
            if target_len > 500 {
                pruned_swarm_context = safe_truncate(&pruned_swarm_context, target_len);
                current_tokens = get_total_tokens(&pruned_repo_map, &pruned_swarm_context);
            }
        }

        // 3. Emergency Truncation
        if current_tokens > effective_limit {
            tracing::error!(
                "🚨 [Pruning] EMERGENCY: Context still exceeds limit ({} > {}). Hard truncating swarm context.",
                current_tokens,
                effective_limit
            );
            pruned_swarm_context = safe_truncate(&pruned_swarm_context, 500);
            let final_tokens = get_total_tokens(&pruned_repo_map, &pruned_swarm_context);
            if final_tokens > effective_limit {
                tracing::warn!(
                    "⚠️ [Pruning] Context remains at {} tokens after emergency truncation (identity + memory = {} tokens).",
                    final_tokens,
                    TokenizerService::count_tokens(model_id, &format!("{}{}", identity, memory))
                );
            }
        }
    }

    (pruned_repo_map, pruned_swarm_context)
}

/// UTF-8-safe truncation that walks backward to a valid character boundary.
pub fn safe_truncate(text: &str, len: usize) -> String {
    if text.len() <= len {
        return text.to_string();
    }
    let mut cut = len.min(text.len());
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    format!("{}... [TRUNCATED]", &text[..cut])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_safe_truncate_ascii() {
        let text = "Hello world this is a test";
        assert_eq!(safe_truncate(text, 5), "Hello... [TRUNCATED]");
        assert_eq!(safe_truncate(text, 100), text);
    }

    #[test]
    fn test_safe_truncate_multibyte_utf8() {
        // CJK and emoji strings with multi-byte characters
        let cjk_text = "你好世界，这是一个测试";
        // Each Chinese character is 3 bytes. Slicing at byte 4 would land inside the 2nd char.
        let truncated = safe_truncate(cjk_text, 4);
        assert_eq!(truncated, "你... [TRUNCATED]");

        let emoji_text = "🚀🦀🤖✨🔥";
        // Each emoji is 4 bytes. Slicing at byte 6 would land inside the 2nd emoji.
        let truncated_emoji = safe_truncate(emoji_text, 6);
        assert_eq!(truncated_emoji, "🚀... [TRUNCATED]");
    }

    #[test]
    fn test_prune_context_enforces_local_budget_despite_large_context_window() {
        use crate::agent::types::ModelProvider;

        let mut ctx = RunContext::default();
        ctx.model_config.provider = ModelProvider::Ollama;
        ctx.model_config.model_id = "local-256k-model".to_string();
        ctx.model_config.context_window = Some(256_000);

        let large_repo_map = "module_entry ".repeat(2_500);
        let swarm_context = "shared_finding ".repeat(700);
        let moderate_extra = "skill_summary ".repeat(300);

        // Tier 1: pre-cap keeps repo_map bounded even before exceeding safe_limit.
        let (capped_repo, _) = prune_context(
            &ctx,
            "identity",
            "memory",
            &large_repo_map,
            &swarm_context,
            &[moderate_extra.as_str()],
        );
        assert!(capped_repo.contains("[TRUNCATED]"));
        assert!(capped_repo.len() < LOCAL_REPO_MAP_MAX_BYTES + 120);

        // Tier 2: when total tokens still exceed local safe_limit (3_000 << 0.75 * 256_000),
        // repo_map is pruned completely.
        let heavy_extra = "skill_summary ".repeat(2_500);
        let (pruned_repo, _) = prune_context(
            &ctx,
            "identity",
            "memory",
            &large_repo_map,
            &swarm_context,
            &[heavy_extra.as_str()],
        );
        assert!(
            pruned_repo.contains("Repo Map pruned due to context limits"),
            "Expected local budget to prune repo_map even with 256k context_window, got len={}",
            pruned_repo.len()
        );
    }

    #[test]
    fn test_bound_for_local_caps_only_local_endpoints() {
        use crate::agent::types::ModelProvider;

        let big_doc = "governance rule ".repeat(300);
        let mut local_ctx = RunContext::default();
        local_ctx.model_config.provider = ModelProvider::Ollama;
        let capped = bound_for_local(
            &local_ctx,
            &big_doc,
            LOCAL_IDENTITY_MAX_BYTES,
            "directives/IDENTITY.md",
        );
        assert!(capped.contains("[TRUNCATED]"));
        assert!(capped.contains("directives/IDENTITY.md"));
        assert!(capped.len() < LOCAL_IDENTITY_MAX_BYTES + 120);

        let mut cloud_ctx = RunContext::default();
        cloud_ctx.model_config.provider = ModelProvider::Openai;
        let uncapped = bound_for_local(
            &cloud_ctx,
            &big_doc,
            LOCAL_IDENTITY_MAX_BYTES,
            "directives/IDENTITY.md",
        );
        assert_eq!(uncapped, big_doc);
    }
}
