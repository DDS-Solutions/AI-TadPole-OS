/**
 * @docs ARCHITECTURE:TestSuites
 *
 * ### AI Context Alignment
 * - **Subsystem**: Frontend Utilities / model_utils.test
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Deterministic internal state integrity and strict interface contract compliance.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import { describe, it, expect } from 'vitest';
import { resolve_technical_model_id, resolve_provider, resolve_agent_model_config, get_model_color, parse_active_model_slot, resolve_fallback_provider_chain } from './model_utils';
import type { Agent } from '../types';

describe('model_utils', () => {
    describe('parse_active_model_slot', () => {
        it('parses numeric slot values', () => {
            expect(parse_active_model_slot(1)).toBe(1);
            expect(parse_active_model_slot(2)).toBe(2);
            expect(parse_active_model_slot(3)).toBe(3);
        });

        it('parses numeric string slot values', () => {
            expect(parse_active_model_slot('1')).toBe(1);
            expect(parse_active_model_slot('2')).toBe(2);
            expect(parse_active_model_slot('3')).toBe(3);
        });

        it('parses Rust backend slot names (default=1, planning=2, execution=3)', () => {
            expect(parse_active_model_slot('default')).toBe(1);
            expect(parse_active_model_slot('planning')).toBe(2);
            expect(parse_active_model_slot('execution')).toBe(3);
        });

        it('parses UI slot names (primary, secondary, tertiary)', () => {
            expect(parse_active_model_slot('primary')).toBe(1);
            expect(parse_active_model_slot('secondary')).toBe(2);
            expect(parse_active_model_slot('tertiary')).toBe(3);
        });

        it('fallbacks to slot 1 for unknown or undefined inputs', () => {
            expect(parse_active_model_slot(undefined)).toBe(1);
            expect(parse_active_model_slot(null)).toBe(1);
            expect(parse_active_model_slot('unknown')).toBe(1);
        });
    });
    describe('resolve_technical_model_id', () => {
        it('resolves mapped names correctly', () => {
            expect(resolve_technical_model_id('Gemini 1.5 Pro')).toBe('gemini-1.5-pro');
            expect(resolve_technical_model_id('GPT-5.2')).toBe('gpt-5.2-preview');
        });

        it('returns original name if no mapping found', () => {
            expect(resolve_technical_model_id('Custom Model')).toBe('Custom Model');
        });

        it('returns unknown for empty/null input', () => {
            expect(resolve_technical_model_id(undefined)).toBe('unknown');
            expect(resolve_technical_model_id('')).toBe('unknown');
        });
    });

    describe('resolve_provider', () => {
        it('identifies core providers', () => {
            expect(resolve_provider('gpt-4')).toBe('openai');
            expect(resolve_provider('claude-3')).toBe('anthropic');
            expect(resolve_provider('gemini-pro')).toBe('google');
            expect(resolve_provider('ollama:llama3')).toBe('ollama');
            expect(resolve_provider('gemma4:12b')).toBe('ollama');
            expect(resolve_provider('gemma4:31b-cloud')).toBe('ollama-cloud');
            expect(resolve_provider('minimax-m3:cloud')).toBe('ollama-cloud');
            expect(resolve_provider('ollama-cloud:some-model')).toBe('ollama-cloud');
            expect(resolve_provider('openai:gpt-4o')).toBe('openai');
            expect(resolve_provider('anthropic:claude-3.5-sonnet')).toBe('anthropic');
            expect(resolve_provider('google:gemini-1.5')).toBe('google');
        });

        it('identifies secondary vendors', () => {
            expect(resolve_provider('mistral-large')).toBe('mistral');
            expect(resolve_provider('deepseek-v3')).toBe('deepseek');
            expect(resolve_provider('grok-2')).toBe('xai');
        });

        it('handles groq/llama ambiguity', () => {
            expect(resolve_provider('llama-3-groq')).toBe('groq');
            expect(resolve_provider('llama-3-vanilla')).toBe('meta');
        });

        it('identifies OpenRouter vendor/model slugs and routing suffixes', () => {
            expect(resolve_provider('google/gemma-4-31b-it')).toBe('openrouter');
            expect(resolve_provider('google/gemma-4-31b-it:free')).toBe('openrouter');
            expect(resolve_provider('anthropic/claude-3.5-sonnet')).toBe('openrouter');
            expect(resolve_provider('meta-llama/llama-3.3-70b-instruct:free')).toBe('openrouter');
        });

        it('fallbacks to google by default', () => {
            expect(resolve_provider('mystery-ai')).toBe('google');
        });
    });

    describe('resolve_agent_model_config', () => {
        const base_agent: Partial<Agent> = {
            name: 'Test Agent',
            model: 'gemini-1.5-flash',
            active_model_slot: 1
        };

        it('resolves basic agent config', () => {
            const config = resolve_agent_model_config(base_agent as Agent);
            expect(config.model_id).toBe('gemini-1.5-flash');
            expect(config.provider).toBe('google');
        });

        it('respects global overrides for default agents', () => {
            const config = resolve_agent_model_config(base_agent as Agent, 'ollama:phi3');
            expect(config.model_id).toBe('ollama:phi3');
            expect(config.provider).toBe('ollama');
        });

        it('handles multi-slot overrides (Slot 2)', () => {
            const agent: Partial<Agent> = {
                ...base_agent,
                active_model_slot: 2,
                model_2: 'claude-3-sonnet',
                model_config2: { modelId: 'claude-3-sonnet', provider: 'anthropic', apiKey: 'key' }
            };
            const config = resolve_agent_model_config(agent as Agent);
            expect(config.model_id).toBe('claude-3-sonnet');
            expect(config.provider).toBe('anthropic');
        });

        it('handles multi-slot overrides (Slot 3)', () => {
            const agent: Partial<Agent> = {
                ...base_agent,
                active_model_slot: 3,
                model_3: 'gpt-4',
                model_config3: { modelId: 'gpt-4', provider: 'openai', apiKey: 'key' }
            };
            const config = resolve_agent_model_config(agent as Agent);
            expect(config.model_id).toBe('gpt-4');
            expect(config.provider).toBe('openai');
        });

        it('resolves slot 2 model using fallback model_2 even if model_config2 is undefined', () => {
            const agent: Partial<Agent> = {
                name: 'Elon',
                model: 'gemini-1.5-pro',
                model_2: 'gpt-4o-2024-08-06',
                model_3: 'claude-3-5-sonnet',
                active_model_slot: 2,
                // model_config2 is intentionally UNDEFINED
            };
            const config = resolve_agent_model_config(agent as Agent);
            expect(config.model_id).toBe('gpt-4o-2024-08-06');
            expect(config.provider).toBe('openai');
        });

        it('dynamically switches resolved model when active_model_slot updates mid-turn', () => {
            const agent: Partial<Agent> = {
                ...base_agent,
                status: 'thinking',
                model: 'gemini-1.5-pro',
                model_2: 'gpt-4o',
                model_3: 'claude-3-5-sonnet',
                active_model_slot: 1,
                model_config2: { modelId: 'gpt-4o', provider: 'openai' },
                model_config3: { modelId: 'claude-3-5-sonnet', provider: 'anthropic' }
            };

            // Initial slot 1
            expect(resolve_agent_model_config(agent as Agent).model_id).toBe('gemini-1.5-pro');

            // Switch to Slot 2 mid-turn
            agent.active_model_slot = 2;
            expect(resolve_agent_model_config(agent as Agent).model_id).toBe('gpt-4o');
            expect(resolve_agent_model_config(agent as Agent).provider).toBe('openai');

            // Switch to Slot 3 mid-turn
            agent.active_model_slot = 3;
            expect(resolve_agent_model_config(agent as Agent).model_id).toBe('claude-3-5-sonnet');
            expect(resolve_agent_model_config(agent as Agent).provider).toBe('anthropic');
        });
    });

    describe('get_model_color', () => {
        it('returns correct Tailwind classes for known providers', () => {
            expect(get_model_color('gpt-4')).toContain('emerald');
            expect(get_model_color('claude')).toContain('zinc');
            expect(get_model_color('gemini')).toContain('green');
            expect(get_model_color('llama')).toContain('amber');
            expect(get_model_color('deepseek')).toContain('cyan');
        });

        it('returns fallback for unknown models', () => {
            expect(get_model_color('mystery')).toBe('text-zinc-400 border-[color:var(--color-border)] bg-[color:var(--color-surface)]');
        });
    });

    describe('resolve_fallback_provider_chain', () => {
        it('respects explicit agent card selection even if Settings default is set', () => {
            const explicit_agent: Partial<Agent> = {
                name: 'Agent of Nine',
                model: 'gemma4:12b',
                active_model_slot: 'execution' as unknown as 3,
                model_config: { modelId: 'gemma4:12b', provider: 'ollama' },
                model_config2: { modelId: 'planning-model', provider: 'ollama' },
                model_config3: { modelId: 'execution-model', provider: 'ollama' },
            };
            const resolved = resolve_agent_model_config(explicit_agent as Agent, 'gemma4:e4b', 'ollama');
            expect(resolved.model_id).toBe('execution-model');
            expect(resolved.provider).toBe('ollama');
        });

        it('falls back to Settings default model when agent card slot is unconfigured', () => {
            const empty_agent: Partial<Agent> = {
                name: 'Unconfigured Node',
                model: '',
                active_model_slot: 1,
            };
            const resolved = resolve_agent_model_config(empty_agent as Agent, 'gemma4:12b', 'ollama');
            expect(resolved.model_id).toBe('gemma4:12b');
            expect(resolved.provider).toBe('ollama');
        });

        it('resolves primary and secondary model fallbacks using Settings default without hardcoded cloud model', () => {
            const agent: Partial<Agent> = {
                model: 'claude-3-5-sonnet',
                model_2: 'gpt-4o',
                model_3: 'gemma4:12b',
                active_model_slot: 1
            };

            const chain = resolve_fallback_provider_chain(agent as Agent, undefined, 'gemma4:e4b', 'ollama');
            expect(chain.length).toBe(4);
            expect(chain[0].model).toBe('claude-3-5-sonnet');
            expect(chain[0].provider).toBe('anthropic');
            expect(chain[1].model).toBe('gpt-4o');
            expect(chain[1].provider).toBe('openai');
            expect(chain[2]).toEqual({ model: 'gemma4:12b', provider: 'ollama' });
            expect(chain[3]).toEqual({ model: 'gemma4:e4b', provider: 'ollama' });
        });
    });
});
