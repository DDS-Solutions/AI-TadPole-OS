/**
 * @docs ARCHITECTURE:Relational_Knowledge
 *
 * ### AI Context Alignment
 * - **Subsystem**: Frontend Utilities / model_utils
 * - **Primary Entrypoints**: `resolve_technical_model_id`, `resolve_provider`, `parse_active_model_slot`, `resolve_agent_model_config`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Deterministic internal state integrity and strict interface contract compliance.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: `[ModelUtils]`
 */

import type { Agent } from '../types';

/**
 * Normalized model map (lowercase keys for case-insensitive resolution).
 */
const MODEL_MAP: Record<string, string> = {
    // Groq
    "llama 3.3 70b (groq)": "llama-3.3-70b-versatile",
    "mixtral 8x7b (groq)": "mixtral-8x7b-32768",

    // Google
    "gemini 3 pro": "gemini-3-pro-preview",
    "gemini 3.5 pro": "gemini-3.5-pro",
    "gemini 3.5 flash": "gemini-3.5-flash",
    "gemini 3.1 pro": "gemini-3.1-pro-preview",
    "gemini 3.1 flash": "gemini-3.1-flash-preview",
    "gemini 1.5 pro": "gemini-1.5-pro",

    // OpenAI
    "gpt-5.5 pro": "gpt-5.5-pro",
    "gpt-5.5": "gpt-5.5",
    "gpt-5.3 codex": "gpt-5.3-codex",
    "gpt-5.2": "gpt-5.2-preview",
    "o4-mini": "o4-mini-2026-02",

    // Anthropic
    "claude fable 5": "claude-5-fable",
    "claude mythos 5": "claude-5-mythos",
    "claude opus 4.8": "claude-4.8-opus",
    "claude sonnet 4.5": "claude-4.5-sonnet",
    "claude sonnet 4": "claude-4-sonnet",

    // DeepSeek
    "deepseek v3.2": "deepseek-v3.2",
    "deepseek r1": "deepseek-r1",

    // Mistral
    "mistral medium 3": "mistral-medium-3",
    "mixtral 8x22b": "mixtral-8x22b",
    "pixtral 12b": "pixtral-12b-2409",

    // Meta / Local / Other
    "llama 4 maverick": "llama-4-maverick",
    "llama 4 scout": "llama-4-scout",
    "llama 3.3 70b": "llama-3.3-70b-instruct",
    "nemotron 3 ultra": "nemotron-3-ultra",
    "mai thinking-1": "mai-thinking-1",
    "mai code-1-flash": "mai-code-1-flash",
    "mai image-2.5": "mai-image-2.5",
    "kimi k2.6": "kimi-k2.6",
    "grok 4.1": "grok-4.1",
    "qwen 3": "qwen-3",
    "glm-4.7": "glm-4.7",
    "ernie 5.0": "ernie-5.0",
    "mercury-2": "0c217af4-0621-4d1c-9ceb-29340da09a07",
    "gemma4:31b-cloud": "gemma4:31b-cloud",
    "gemma4-31b-cloud": "gemma4:31b-cloud",
};

/**
 * Resolves a friendly model name into its technical ID (case-insensitive).
 */
export function resolve_technical_model_id(model_name: string | undefined): string {
    if (!model_name) return 'unknown';
    const normalized = model_name.toLowerCase().trim();
    return MODEL_MAP[normalized] || model_name;
}

const OPENROUTER_VENDOR_PREFIXES = [
    'openrouter/',
    'google/',
    'anthropic/',
    'meta-llama/',
    'mistralai/',
    'deepseek/',
    'qwen/',
    'x-ai/',
    'openai/',
    'cohere/',
    'nvidia/',
    'nousresearch/',
];

const OPENROUTER_ROUTING_SUFFIXES = [':free', ':nitro', ':floor', ':exacto', ':extended', ':online'];

function is_openrouter_model_slug(lower: string): boolean {
    return (
        OPENROUTER_ROUTING_SUFFIXES.some(suffix => lower.endsWith(suffix)) ||
        OPENROUTER_VENDOR_PREFIXES.some(prefix => lower.startsWith(prefix))
    );
}

/**
 * Resolves the provider for a given model ID based on naming conventions.
 */
export function resolve_provider(model_id: string): string {
    const lower = (model_id || '').toLowerCase().trim();

    // 1. Explicit provider prefix routing (e.g. "openai:gpt-4")
    if (lower.includes(':')) {
        const parts = lower.split(':');
        const prefix = parts[0];
        const known_providers = ['openai', 'anthropic', 'google', 'gemini', 'groq', 'mistral', 'deepseek', 'xai', 'ollama-cloud', 'ollama', 'openrouter'];
        if (known_providers.includes(prefix)) {
            return prefix === 'gemini' ? 'google' : prefix;
        }
    }

    // 2. Cloud-hosted Ollama routing (explicit -cloud / :cloud suffix)
    if (lower.includes('ollama-cloud') || lower.includes('-cloud') || lower.includes(':cloud')) return 'ollama-cloud';

    // 3. OpenRouter Routing (explicit keywords, :free/:nitro suffixes, or vendor/model slugs)
    // Must precede local gemma4 matching so slugs like "google/gemma-4-31b-it" stay on OpenRouter.
    if (lower.includes('openrouter') || lower.includes('stealth') || is_openrouter_model_slug(lower)) return 'openrouter';

    // 4. Local Gemma 4 / Ollama routing
    if (lower.includes('gemma4') || lower.includes('gemma-4')) return 'ollama';

    // 4. Core Provider Keywords
    if (lower.includes('gpt') || lower.includes('o4')) return 'openai';
    if (lower.includes('claude')) return 'anthropic';
    if (lower.includes('gemini')) return 'google';

    // 4. Secondary Vendors
    if (lower.includes('mistral') || lower.includes('pixtral') || lower.includes('mixtral')) return 'mistral';
    if (lower.includes('deepseek')) return 'deepseek';
    if (lower.includes('llama')) {
        if (lower.includes('groq') || lower.includes('versatile') || lower.includes('instant') || lower.includes('specdec')) return 'groq';
        return 'meta';
    }
    if (lower.includes('grok')) return 'xai';
    if (lower.includes('groq')) return 'groq';
    if (lower.includes('qwen')) return 'alibaba';
    if (lower.includes('inception') || lower.includes('mercury')) return 'inception';
    if (lower.includes('ollama') || lower.includes('phi')) return 'ollama';

    // 5. Fallback
    if (lower.includes('global default')) return 'ollama';
    return 'google';
}

export function parse_active_model_slot(val: unknown): 1 | 2 | 3 {
    if (typeof val === 'number') {
        if (val === 2) return 2;
        if (val === 3) return 3;
        return 1;
    }
    if (typeof val === 'string') {
        const trimmed = val.trim().toLowerCase();
        if (trimmed === '2' || trimmed === 'planning' || trimmed === 'secondary') return 2;
        if (trimmed === '3' || trimmed === 'execution' || trimmed === 'tertiary') return 3;
        if (trimmed === '1' || trimmed === 'default' || trimmed === 'primary') return 1;
        const num = parseInt(trimmed, 10);
        if (num === 2) return 2;
        if (num === 3) return 3;
    }
    return 1;
}

/**
 * Resolves the active model ID and provider for an agent based on its current slot.
 * Always respects the model/provider configured on the agent card; falls back to
 * the Settings Default Intelligence Model only when the card slot is unconfigured.
 */
export function resolve_agent_model_config(
    agent: Agent,
    global_default_model?: string,
    global_default_provider?: string
): { model_id: string, provider: string } {
    const active_slot = parse_active_model_slot(agent.active_model_slot);
    const default_model = global_default_model?.trim() || undefined;
    const resolve_default_provider = (model_id: string) =>
        global_default_provider?.trim() || resolve_provider(model_id);

    // DRY Slot Resolution for Slots 2 (planning) & 3 (execution)
    const slot_configs = [
        { slot: 2, config: agent.model_config2, fallback: agent.model_2 },
        { slot: 3, config: agent.model_config3, fallback: agent.model_3 },
    ];

    for (const item of slot_configs) {
        if (active_slot === item.slot && (item.config || item.fallback)) {
            const raw_slot_model = item.config?.modelId?.trim() || item.fallback?.trim();
            if (raw_slot_model) {
                const model_id = resolve_technical_model_id(raw_slot_model);
                const provider = item.config?.provider?.trim() || resolve_provider(model_id);
                console.debug(`[ModelUtils] Agent ${agent.name}: Slot ${item.slot} active → model=${model_id}, provider=${provider}`);
                return { model_id, provider };
            }
            if (default_model) {
                const model_id = resolve_technical_model_id(default_model);
                const provider = resolve_default_provider(model_id);
                console.debug(`[ModelUtils] Agent ${agent.name}: Slot ${item.slot} unconfigured → Settings default model=${model_id}, provider=${provider}`);
                return { model_id, provider };
            }
        }
    }

    // Slot 1 Logic — respect explicit agent card selection before Settings fallback
    const config = agent.model_config;
    const config_model_id = config?.modelId?.trim();
    const agent_model_id = agent.model?.trim();
    const card_model = config_model_id || agent_model_id || '';
    const model_str = card_model.toLowerCase();
    const is_unconfigured = model_str === '' || model_str === 'unknown';

    if (is_unconfigured && default_model) {
        const model_id = resolve_technical_model_id(default_model);
        const provider = resolve_default_provider(model_id);
        console.debug(`[ModelUtils] Agent ${agent.name}: Slot 1 unconfigured → Settings default model=${model_id}, provider=${provider}`);
        return { model_id, provider };
    }

    const is_custom_model = model_str.includes(':') || model_str.includes('/') || model_str.startsWith('ollama');
    const is_legacy_placeholder = !is_custom_model && !config?.apiKey && model_str === 'gemini-1.5-flash' && (!config?.provider || config.provider === 'google');

    let raw_id = card_model || default_model || '';
    let provider: string;
    if (is_legacy_placeholder && default_model) {
        console.debug(`[ModelUtils] Agent ${agent.name}: Placeholder default overridden by Settings default: ${default_model}`);
        raw_id = default_model;
        provider = resolve_default_provider(resolve_technical_model_id(raw_id));
    } else {
        const resolved = resolve_technical_model_id(raw_id);
        provider = config?.provider?.trim() || (raw_id ? resolve_provider(resolved) : (global_default_provider?.trim() || ''));
    }

    const model_id = resolve_technical_model_id(raw_id);
    console.debug(`[ModelUtils] Agent ${agent.name}: Slot 1 → model=${model_id}, provider=${provider} (config.modelId=${config_model_id}, agent.model=${agent_model_id})`);
    return { model_id, provider };
}

/**
 * Returns the display name of the model currently active in the agent's slots.
 */
export function get_active_model_name(agent: Agent): string {
    const slot = parse_active_model_slot(agent.active_model_slot);
    if (slot === 2) return agent.model_2 || agent.model || 'Unknown';
    if (slot === 3) return agent.model_3 || agent.model || 'Unknown';
    return agent.model || 'Unknown';
}

/**
 * Returns a Tailwind color class based on the model or provider.
 */
export function get_model_color(model_name: string): string {
    if (!model_name || typeof model_name !== 'string') return 'text-zinc-400 border-[color:var(--color-border)] bg-[color:var(--color-surface)]';
    const lower = model_name.toLowerCase();

    // Ollama Cloud / Gemma4 - Amber
    if (lower.includes('ollama-cloud') || lower.includes('gemma4') || lower.includes('-cloud')) {
        return 'text-amber-400 border-amber-900 bg-amber-900/10';
    }

    // OpenRouter - Violet
    if (lower.includes('openrouter') || lower.includes('stealth') || is_openrouter_model_slug(lower)) {
        return 'text-violet-400 border-violet-900 bg-violet-900/10';
    }

    // OpenAI - Emerald/Green
    if (lower.includes('gpt') || lower.includes('o4')) return 'text-emerald-400 border-emerald-900 bg-emerald-900/10';

    // Anthropic - Zinc
    if (lower.includes('claude')) return 'text-zinc-400 border-[color:var(--color-surface)] bg-[color:var(--color-surface)]/10';
    if (lower.includes('gemini')) return 'text-green-400 border-blue-900 bg-blue-900/10';
    if (lower.includes('groq') || lower.includes('llama')) return 'text-amber-400 border-amber-900 bg-amber-900/10';
    if (lower.includes('deepseek')) return 'text-cyan-400 border-cyan-900 bg-cyan-900/10';
    if (lower.includes('grok')) return 'text-zinc-100 border-zinc-700 bg-zinc-800/50';

    return 'text-zinc-400 border-[color:var(--color-border)] bg-[color:var(--color-surface)]';
}

/**
 * Resolves a prioritized chain of fallback model configurations from the agent card
 * and optional Settings Default Intelligence Model (never a hardcoded vendor model).
 */
export function resolve_fallback_provider_chain(
    agent: Agent,
    primary_model?: string,
    global_default_model?: string,
    global_default_provider?: string
): Array<{ model: string; provider: string }> {
    const chain: Array<{ model: string; provider: string }> = [];
    const primary = primary_model || get_active_model_name(agent);

    const push_unique = (raw_model: string | undefined, explicit_provider?: string) => {
        const trimmed = raw_model?.trim();
        if (!trimmed || trimmed.toLowerCase() === 'unknown') return;
        const model = resolve_technical_model_id(trimmed);
        if (chain.some(c => c.model === model)) return;
        chain.push({
            model,
            provider: explicit_provider?.trim() || resolve_provider(model),
        });
    };

    const active_slot = parse_active_model_slot(agent.active_model_slot);
    const primary_provider = active_slot === 2
        ? agent.model_config2?.provider
        : active_slot === 3
            ? agent.model_config3?.provider
            : agent.model_config?.provider;
    push_unique(primary, primary_provider);

    push_unique(agent.model_config2?.modelId || agent.model_2, agent.model_config2?.provider);
    push_unique(agent.model_config3?.modelId || agent.model_3, agent.model_config3?.provider);
    push_unique(agent.model_config?.modelId || agent.model, agent.model_config?.provider);

    // Final safety net: user's Settings Default Intelligence Model (no hardcoded cloud model)
    push_unique(global_default_model, global_default_provider);

    return chain;
}
