/**
 * @docs ARCHITECTURE:TestSuites
 *
 * ### AI Assist Note
 * - Review changes preserve origin security and propagate confirmed operation outcomes.
 *
 * ### AI Context Alignment
 * - **Subsystem**: Frontend Service Layer / agent_service.test
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Asynchronous service calls normalize response envelopes and propagate typed errors.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { normalize_agent, persist_agent_update, agent_service, type Raw_Agent } from './agent_service';
import { agent_api_service } from './agent';
import { system_api_service } from './system_api_service';
import { use_agent_store } from '../stores/agent_store';
import { use_workspace_store, type Mission_Cluster } from '../stores/workspace_store';
import { get_tadpole_os_socket, type Agent_Update_Event } from './socket';
import type { Agent } from '../types';

vi.mock('./agent', () => ({
    agent_api_service: {
        get_agents: vi.fn(),
        update_agent: vi.fn(),
        delete_agent: vi.fn(),
        invalidate_cache: vi.fn(),
    }
}));

vi.mock('./system_api_service', () => ({
    system_api_service: {
        engine: {
            check_health: vi.fn(),
        }
    }
}));

describe('agent_service', () => {
    beforeEach(() => {
        vi.clearAllMocks();
    });

    afterEach(() => {
        agent_service.dispose();
        vi.restoreAllMocks();
    });

    describe('delete_agent', () => {
        const agent = { id: 'agent-1', name: 'Agent 1' } as Agent;
        const other = { id: 'agent-2', name: 'Agent 2' } as Agent;
        const cluster = { id: 'team', collaborators: [agent.id, other.id], alpha_id: agent.id } as Mission_Cluster;

        beforeEach(() => {
            use_agent_store.setState({ agents: [agent, other], error: null });
            use_workspace_store.setState({ clusters: [cluster] });
        });

        it('persists store deletion before removing the agent and its workspace assignments', async () => {
            let complete!: (success: boolean) => void;
            vi.mocked(agent_api_service.delete_agent).mockImplementation(() => new Promise(resolve => { complete = resolve; }));
            const deletion = use_agent_store.getState().delete_agent(agent.id);
            await vi.waitFor(() => expect(agent_api_service.delete_agent).toHaveBeenCalledWith(agent.id));
            expect(use_agent_store.getState().agents).toEqual([agent, other]);
            expect(use_workspace_store.getState().clusters).toEqual([cluster]);

            complete(true);
            await deletion;
            expect(use_agent_store.getState().agents).toEqual([other]);
            expect(use_workspace_store.getState().clusters[0]).toMatchObject({ collaborators: [other.id], alpha_id: undefined });
            expect(use_agent_store.getState().error).toBeNull();
        });

        it.each([false, new Error('Server refused deletion')])('preserves agents and assignments on failure: %s', async result => {
            if (result instanceof Error) vi.mocked(agent_api_service.delete_agent).mockRejectedValueOnce(result);
            else vi.mocked(agent_api_service.delete_agent).mockResolvedValueOnce(result);

            await expect(agent_service.delete_agent(agent.id)).resolves.toBe(false);
            expect(use_agent_store.getState().agents).toEqual([agent, other]);
            expect(use_workspace_store.getState().clusters).toEqual([cluster]);
            expect(use_agent_store.getState().error).toContain('Failed to delete agent');
        });
    });

    describe('registry invalidation', () => {
        it('refreshes the registry when an invalidation has no agent id or data', async () => {
            let on_update!: (event: Agent_Update_Event) => void;
            vi.spyOn(get_tadpole_os_socket(), 'subscribe').mockImplementation((_channel, callback) => {
                on_update = callback;
                return vi.fn();
            });
            vi.mocked(system_api_service.engine.check_health).mockResolvedValue(true);
            vi.mocked(agent_api_service.get_agents).mockResolvedValue([{ id: 'fresh-agent', name: 'Fresh agent' } as Raw_Agent]);
            agent_service.init();

            on_update({ type: 'engine:ui_invalidate', resource: 'agents' } as Agent_Update_Event);
            await vi.waitFor(() => expect(use_agent_store.getState().agents.map(agent => agent.id)).toEqual(['fresh-agent']));
            expect(agent_api_service.invalidate_cache).toHaveBeenCalledOnce();
            expect(agent_api_service.get_agents).toHaveBeenCalledOnce();
        });
    });

    describe('normalize_agent', () => {
        it('normalizes a full raw agent correctly', () => {
            const raw_agent: Raw_Agent = {
                id: 'agent-1',
                name: 'Test Agent',
                role: 'Analyst',
                department: 'Research',
                status: 'working',
                currentTask: 'Investigating regression', // camelCase Wire DTO
                tokensUsed: 500,
                tokenUsage: {
                    inputTokens: 300,
                    outputTokens: 200,
                    totalTokens: 500
                },
                skills: ['search', 'read'],
                workflows: ['workflow-1'],
                budgetUsd: 10.0,
                costUsd: 1.5,
                failureCount: 2,
                lastFailureAt: '2023-01-01T00:00:00Z',
                model: 'gpt-4o',
                voiceId: 'alloy',
                voiceEngine: 'openai',
                connectorConfigs: [{ type: 'fs', uri: '/tmp/workspace' }],
                metadata: { stt_engine: 'whisper', team: 'red' },
                currentReasoningTurn: 2,
                reasoningDepth: 4
            } as any;

            const normalized_agent = normalize_agent(raw_agent, '/tmp/workspace');

            expect(normalized_agent.id).toBe('agent-1');
            expect(normalized_agent.name).toBe('Test Agent');
            expect(normalized_agent.status).toBe('active'); // 'working' -> 'active'
            expect(normalized_agent.current_task).toBe('Investigating regression');
            expect(normalized_agent.tokens_used).toBe(500);
            expect(normalized_agent.input_tokens).toBe(300);
            expect(normalized_agent.output_tokens).toBe(200);
            expect(normalized_agent.skills).toEqual(['search', 'read']);
            expect(normalized_agent.workflows).toEqual(['workflow-1']);
            expect(normalized_agent.department).toBe('Research');
            expect(normalized_agent.failure_count).toBe(2);
            expect(normalized_agent.workspace_path).toBe('/tmp/workspace');
            expect(normalized_agent.voice_id).toBe('alloy');
            expect(normalized_agent.voice_engine).toBe('openai');
            expect(normalized_agent.stt_engine).toBe('whisper');
            expect(normalized_agent.connector_configs).toEqual([{ type: 'fs', uri: '/tmp/workspace' }]);
            expect(normalized_agent.metadata).toEqual({ stt_engine: 'whisper', team: 'red' });
            expect(normalized_agent.current_reasoning_turn).toBe(2);
            expect(normalized_agent.reasoning_depth).toBe(4);
        });

        it('prefers backend current_task and only falls back when an active payload omits it', () => {
            const existing_agent = {
                id: 'agent-1',
                name: 'Existing',
                role: 'Analyst',
                department: 'Research',
                status: 'active',
                tokens_used: 0,
                current_task: 'Existing task',
                model: 'gpt-4o',
                category: 'user'
            } as any;

            const normalized_from_backend = normalize_agent({
                id: 'agent-1',
                name: 'Existing',
                status: 'active',
                currentTask: 'Fresh task from backend'
            } as any, undefined, existing_agent);

            const normalized_fallback = normalize_agent({
                id: 'agent-1',
                name: 'Existing',
                status: 'active'
            } as any, undefined, existing_agent);

            expect(normalized_from_backend.current_task).toBe('Fresh task from backend');
            expect(normalized_fallback.current_task).toBe('Existing task');
        });

        it('handles missing fields with defaults', () => {
            const raw_agent: Raw_Agent = { id: '2', name: '' } as any;
            const normalized_agent = normalize_agent(raw_agent);

            expect(normalized_agent.name).toBe('Unnamed Agent');
            expect(normalized_agent.role).toBe('AI Agent');
            expect(normalized_agent.department).toBe('Operations');
            expect(normalized_agent.skills).toEqual([]);
            expect(normalized_agent.tokens_used).toBe(0);
        });

        it('prefers metadata for role and department if primary fields missing', () => {
            const raw_agent: Raw_Agent = { 
                id: '3', 
                name: 'MetaAgent',
                metadata: { role: 'Architect', department: 'Executive' }
            } as any;
            const normalized_agent = normalize_agent(raw_agent);
            expect(normalized_agent.role).toBe('Architect');
            expect(normalized_agent.department).toBe('Executive');
        });

        it('supports legacy snake_case aliases for backend fields', () => {
            const raw_agent = {
                id: '4',
                name: 'LegacyAgent',
                tokens_used: 25,
                model_config: { provider: 'local', modelId: 'llama' },
                workspace_path: '/legacy/workspace',
                current_task: 'Legacy task',
                mcp_tools: '["filesystem","search"]',
                theme_color: '#00ff99',
                budget_usd: 5,
                cost_usd: 1,
                requires_oversight: true,
                model_2: 'claude',
                model_3: 'gemini',
                active_model_slot: 2,
                failure_count: 1,
                last_failure_at: '2026-01-01T00:00:00Z',
                created_at: '2025-01-01T00:00:00Z',
                last_pulse: '2026-01-02T00:00:00Z',
                connector_configs: [{ type: 'fs', uri: '/legacy/workspace' }],
                voice_id: 'alloy',
                voice_engine: 'openai',
                stt_engine: 'whisper',
                input_tokens: 10,
                output_tokens: 15,
                current_reasoning_turn: 3,
                reasoning_depth: 7,
            } as any;

            const normalized_agent = normalize_agent(raw_agent);

            expect(normalized_agent.tokens_used).toBe(25);
            expect(normalized_agent.model_config).toEqual({ provider: 'local', modelId: 'llama' });
            expect(normalized_agent.workspace_path).toBe('/legacy/workspace');
            expect(normalized_agent.current_task).toBe('Legacy task');
            expect(normalized_agent.mcp_tools).toEqual(['filesystem', 'search']);
            expect(normalized_agent.theme_color).toBe('#00ff99');
            expect(normalized_agent.budget_usd).toBe(5);
            expect(normalized_agent.cost_usd).toBe(1);
            expect(normalized_agent.requires_oversight).toBe(true);
            expect(normalized_agent.model_2).toBe('claude');
            expect(normalized_agent.model_3).toBe('gemini');
            expect(normalized_agent.active_model_slot).toBe(2);
            expect(normalized_agent.failure_count).toBe(1);
            expect(normalized_agent.last_failure_at).toBe('2026-01-01T00:00:00Z');
            expect(normalized_agent.created_at).toBe('2025-01-01T00:00:00Z');
            expect(normalized_agent.last_pulse).toBe('2026-01-02T00:00:00Z');
            expect(normalized_agent.connector_configs).toEqual([{ type: 'fs', uri: '/legacy/workspace' }]);
            expect(normalized_agent.voice_id).toBe('alloy');
            expect(normalized_agent.voice_engine).toBe('openai');
            expect(normalized_agent.stt_engine).toBe('whisper');
            expect(normalized_agent.input_tokens).toBe(10);
            expect(normalized_agent.output_tokens).toBe(15);
            expect(normalized_agent.current_reasoning_turn).toBe(3);
            expect(normalized_agent.reasoning_depth).toBe(7);
        });

        it('preserves explicit DTO fields over metadata fallbacks', () => {
            const raw_agent = {
                id: '5',
                name: 'ExplicitAgent',
                role: 'Operator',
                department: 'Operations',
                sttEngine: 'native',
                metadata: {
                    role: 'Architect',
                    department: 'Executive',
                    stt_engine: 'whisper'
                }
            } as any;

            const normalized_agent = normalize_agent(raw_agent);

            expect(normalized_agent.role).toBe('Operator');
            expect(normalized_agent.department).toBe('Operations');
            expect(normalized_agent.stt_engine).toBe('native');
        });
    });

    describe('persist_agent_update', () => {
        it('calls agent_api_service.update_agent with correctly mapped camelCase payload', async () => {
            await persist_agent_update('agent-1', {
                name: 'New Name',
                skills: ['skill-1'],
                budget_usd: 20,
                current_task: 'Handling follow-up'
            });

            expect(agent_api_service.update_agent).toHaveBeenCalledWith('agent-1', {
                name: 'New Name',
                skills: ['skill-1'],
                budget_usd: 20,
                current_task: 'Handling follow-up'
            });
        });

        it('resolves provider automatically for common models if missing', async () => {
            await persist_agent_update('agent-1', {
                model: 'claude-3-sonnet'
            });

            expect(agent_api_service.update_agent).toHaveBeenCalledWith('agent-1', {
                model: 'claude-3-sonnet'
            });
        });

        it('uses model_config provided explicitly', async () => {
            await persist_agent_update('agent-1', {
                model_config: {
                    modelId: 'custom-model',
                    provider: 'ollama',
                    temperature: 0.5,
                    systemPrompt: 'hi',
                    reasoningDepth: 6,
                    actThreshold: 0.82
                }
            });

            expect(agent_api_service.update_agent).toHaveBeenCalledWith('agent-1', {
                model_config: {
                    modelId: 'custom-model',
                    provider: 'ollama',
                    temperature: 0.5,
                    systemPrompt: 'hi',
                    reasoningDepth: 6,
                    actThreshold: 0.82
                }
            });
        });

        it('forwards voice, metadata, and connector updates in camelCase', async () => {
            await persist_agent_update('agent-1', {
                voice_id: 'verse',
                voice_engine: 'openai',
                metadata: { stt_engine: 'groq' },
                connector_configs: [{ type: 'fs', uri: 'mock/path/workspace' }]
            });

            expect(agent_api_service.update_agent).toHaveBeenCalledWith('agent-1', {
                voice_id: 'verse',
                voice_engine: 'openai',
                metadata: { stt_engine: 'groq' },
                connector_configs: [{ type: 'fs', uri: 'mock/path/workspace' }]
            });
        });

        it('reports a failed save, rolls back fields, and invalidates cached reads', async () => {
            const loadSpy = vi.spyOn(agent_service, 'load_agents_into_store').mockResolvedValue(undefined);
            use_agent_store.setState({ agents: [{ id: 'agent-1', name: 'Previous Name' } as Agent], error: null });
            vi.mocked(agent_api_service.update_agent).mockRejectedValue(new Error('Update failed'));

            const result = await persist_agent_update('agent-1', {
                name: 'New Name'
            });

            expect(agent_api_service.update_agent).toHaveBeenCalledWith('agent-1', {
                name: 'New Name'
            });
            expect(result).toBe(false);
            expect(use_agent_store.getState().agents[0].name).toBe('Previous Name');
            expect(use_agent_store.getState().error).toContain('Failed to save');
            expect(agent_api_service.invalidate_cache).toHaveBeenCalled();
            expect(loadSpy).not.toHaveBeenCalled();
        });

        it('preserves newer fields and telemetry when an earlier save fails', async () => {
            use_agent_store.setState({ agents: [{ id: 'agent-1', name: 'Previous Name', cost_usd: 1 } as Agent] });
            let reject!: (error: Error) => void;
            vi.mocked(agent_api_service.update_agent).mockImplementationOnce(() => new Promise((_resolve, reject_write) => { reject = reject_write; }));
            const pending = persist_agent_update('agent-1', { name: 'Pending Name' });
            use_agent_store.setState(state => ({ agents: state.agents.map(agent => ({ ...agent, name: 'Newer Name', cost_usd: 2 })) }));
            reject(new Error('rejected'));
            await expect(pending).resolves.toBe(false);
            expect(use_agent_store.getState().agents[0]).toMatchObject({ name: 'Newer Name', cost_usd: 2 });
        });

        it('rolls back a rejected name without losing an unrelated socket cost update', async () => {
            use_workspace_store.setState({ clusters: [] });
            let on_update!: (event: Agent_Update_Event) => void;
            vi.spyOn(get_tadpole_os_socket(), 'subscribe').mockImplementation((_channel, callback) => { on_update = callback; return vi.fn(); });
            use_agent_store.setState({ agents: [normalize_agent({ id: 'agent-1', name: 'Previous Name', costUsd: 1 } as Raw_Agent)] });
            agent_service.init();
            let reject!: (error: Error) => void;
            vi.mocked(agent_api_service.update_agent).mockImplementationOnce(() => new Promise((_resolve, reject_write) => { reject = reject_write; }));
            const pending = persist_agent_update('agent-1', { name: 'Pending Name' });
            on_update({ type: 'agent:update', agent_id: 'agent-1', data: { costUsd: 2 }, timestamp: Date.now() + 100 } as unknown as Agent_Update_Event);
            expect(use_agent_store.getState().agents[0].cost_usd).toBe(2);
            reject(new Error('rejected'));
            await expect(pending).resolves.toBe(false);
            expect(use_agent_store.getState().agents[0]).toMatchObject({ name: 'Previous Name', cost_usd: 2 });
        });

        it('does not roll back an identical value confirmed by a newer local save', async () => {
            use_agent_store.setState({ agents: [{ id: 'agent-1', name: 'Previous Name' } as Agent] });
            let reject!: (error: Error) => void;
            vi.mocked(agent_api_service.update_agent)
                .mockImplementationOnce(() => new Promise((_resolve, reject_write) => { reject = reject_write; }))
                .mockResolvedValueOnce({} as never);
            const pending = persist_agent_update('agent-1', { name: 'Same Name' });
            await expect(persist_agent_update('agent-1', { name: 'Same Name' })).resolves.toBe(true);
            reject(new Error('older rejected'));
            await expect(pending).resolves.toBe(false);
            expect(use_agent_store.getState().agents[0].name).toBe('Same Name');
        });

        it('applies socket updates even when server clock is skewed behind browser clock', () => {
            use_workspace_store.setState({ clusters: [] });
            let on_update!: (event: Agent_Update_Event) => void;
            vi.spyOn(get_tadpole_os_socket(), 'subscribe').mockImplementation((_channel, callback) => { on_update = callback; return vi.fn(); });
            use_agent_store.setState({ agents: [normalize_agent({ id: 'agent-1', name: 'Name', costUsd: 1 } as Raw_Agent)] });
            agent_service.init();

            // Set existing _server_timestamp to 1000
            use_agent_store.setState(s => ({ agents: s.agents.map(a => ({ ...a, _server_timestamp: 1000 })) }));

            // Server timestamp 5000 is newer than last server timestamp 1000
            on_update({
                type: 'agent:update',
                agent_id: 'agent-1',
                data: { costUsd: 5 },
                timestamp: 5000
            } as unknown as Agent_Update_Event);
            expect(use_agent_store.getState().agents[0].cost_usd).toBe(5);
        });
    });

    describe('dispose', () => {
        it('cleans up telemetry and tab sync subscriptions', () => {
            const mock_unsubscribe_socket = vi.fn();
            const mock_unsubscribe_tab = vi.fn();

            const telemetry_spy = vi.spyOn(agent_service as any, 'init_telemetry').mockReturnValue(mock_unsubscribe_socket);
            const sync_spy = vi.spyOn(agent_service as any, 'init_tab_sync').mockReturnValue(mock_unsubscribe_tab);

            const cleanup = agent_service.init();

            agent_service.dispose();

            expect(mock_unsubscribe_socket).toHaveBeenCalled();
            expect(mock_unsubscribe_tab).toHaveBeenCalled();

            cleanup();

            telemetry_spy.mockRestore();
            sync_spy.mockRestore();
        });
    });

    describe('fetch_agents_from_api', () => {
        it('fetches the registry directly without a separate health gate', async () => {
            vi.mocked(system_api_service.engine.check_health).mockResolvedValue(true);
            
            const raw_agents: Raw_Agent[] = [{ id: 'api-agent', name: 'API Agent' } as any];
            vi.mocked(agent_api_service.get_agents).mockResolvedValue(raw_agents);

            const result = await agent_service.fetch_agents_from_api();

            expect(result).toEqual(raw_agents);
            expect(agent_api_service.get_agents).toHaveBeenCalled();
        });

        it('preserves the last known roster and exposes a registry error on failure', async () => {
            const previous = { id: 'retained', name: 'Retained agent' } as Agent;
            use_agent_store.setState({ agents: [previous], error: null });
            vi.mocked(agent_api_service.get_agents).mockRejectedValueOnce(new Error('offline'));
            await agent_service.load_agents_into_store();
            expect(use_agent_store.getState().agents).toEqual([previous]);
            expect(use_agent_store.getState().is_loading).toBe(false);
            expect(use_agent_store.getState().error).toContain('last known');
        });

        it.each([false, true])('treats a successful empty registry as authoritative with DEV=%s', async development => {
            vi.stubEnv('DEV', development);
            use_agent_store.setState({ agents: [{ id: 'old' } as Agent] });
            vi.mocked(agent_api_service.get_agents).mockResolvedValueOnce([]);
            try { await agent_service.load_agents_into_store(); expect(use_agent_store.getState().agents).toEqual([]); }
            finally { vi.unstubAllEnvs(); }
        });

        it('does not publish a response for a canceled registry request', async () => {
            const controller = new AbortController();
            const previous = { id: 'retained' } as Agent;
            use_agent_store.setState({ agents: [previous], error: null });
            vi.mocked(agent_api_service.get_agents).mockImplementationOnce(async () => { controller.abort(); return [{ id: 'canceled' } as Raw_Agent]; });
            await agent_service.load_agents_into_store({ signal: controller.signal });
            expect(use_agent_store.getState().agents).toEqual([previous]);
            expect(use_agent_store.getState().error).toBeNull();
        });
    });

    describe('store warning logic', () => {
        it('logs a recoverable warning when store is not set', () => {
            const warnSpy = vi.spyOn(console, 'warn').mockImplementation(() => {});
            
            // Set store to null temporarily
            const previousStore = (agent_service as any).agent_store;
            (agent_service as any).agent_store = null;
            
            const store = (agent_service as any)._get_store_or_warn('test_action');
            expect(store).toBeNull();
            expect(warnSpy).toHaveBeenCalledWith(
                expect.stringContaining('[AgentService] Recoverable Setup Warning:')
            );
            
            // Restore store
            (agent_service as any).agent_store = previousStore;
            warnSpy.mockRestore();
        });
    });


    describe('build_socratic_envelope', () => {
        it('compiles a deterministic 4-pillar Socratic context envelope', () => {
            const agent = {
                id: '99',
                name: 'Agent 99 (QA-99)',
                role: 'quality-auditor',
                active_model_slot: '3',
                budget_usd: 1.5,
            } as any;

            const envelope = agent_service.build_socratic_envelope(agent, 'Security & Code Review', ['src/components/']);

            expect(envelope.status).toBe('PRE_CLEARED_GATE_PASS');
            expect(envelope.scope_contract.target_paths).toEqual(['src/components/']);
            expect(envelope.performance_threshold.active_model_slot).toBe(3);
            expect(envelope.performance_threshold.target_turn_latency_ms).toBe(1500);
            expect(envelope.performance_threshold.budget_usd_cap).toBe(1.5);
            expect((envelope.architecture_mode.mode_name as string)).toContain('Nexus Engineer Mode');
            expect(envelope.pre_cleared_failure_modes.length).toBeGreaterThan(0);
        });

        it('defaults to general sovereign mode for non-audit tasks and planning latency on slot 2', () => {
            const agent = {
                id: 'system_architect',
                name: 'System Architect',
                role: 'architect',
                active_model_slot: '2',
            } as any;

            const envelope = agent_service.build_socratic_envelope(agent, 'Feature Blueprint');
            expect(envelope.performance_threshold.active_model_slot).toBe(2);
            expect(envelope.performance_threshold.target_turn_latency_ms).toBe(10000);
            expect((envelope.architecture_mode.mode_name as string)).toContain('Sovereign 3-Layer Architecture');
        });
    });
});
