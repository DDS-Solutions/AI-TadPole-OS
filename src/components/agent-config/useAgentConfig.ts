/**
 * @docs ARCHITECTURE:Logic
 *
 * ### AI Assist Note
 * - Review changes preserve origin security and propagate confirmed operation outcomes.
 *
 * ### AI Context Alignment
 * - **Subsystem**: UI Components / Agent-Config / useAgentConfig
 * - **Primary Entrypoints**: `useAgentConfig`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Component state and props flow adhere strictly to unidirectional UI data bindings.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: `[ConfigPanel]`
 */

import { useReducer, useMemo, useCallback, useEffect, useRef } from 'react';
import { config_reducer } from '../../hooks/useAgentForm';
import { tadpole_os_service } from '../../services/tadpoleos_service';
import { event_bus } from '../../services/event_bus';
import { use_role_store } from '../../stores/role_store';
import { use_model_store } from '../../stores/model_store';
import { use_agent_store } from '../../stores/agent_store';
import { resolve_agent_model_config, resolve_provider, parse_active_model_slot } from '../../utils/model_utils';
import { ValidationUtils } from '../../utils/validation_utils';
import { i18n } from '../../i18n';
import type { Agent, AgentPatch, Role_Definition, Agent_Model_Slot_Key, Department } from '../../contracts/agent';
import type { Agent_Model_Slot_State } from '../../types';
import { buildAgentFormState, serializeFormState } from '../../domain/agents/form_state';
import { get_settings } from '../../stores/settings_store';

const slugify_blueprint_id = (value: string) =>
    value
        .trim()
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, '-')
        .replace(/^-+|-+$/g, '')
    || 'role-blueprint';

const EMPTY_AGENT: Agent = {
    id: '',
    name: '',
    role: '',
    department: 'Operations',
    status: 'idle',
    model: 'gemini-1.5-flash',
    skills: [],
    workflows: [],
    cost_usd: 0,
    budget_usd: 0,
    theme_color: '#10b981',
    category: 'user',
    tokens_used: 0
};

/**
 * useAgentConfig
 * Primary hook for managing the state and actions of the agent configuration interface.
 * Orchestrates identity, model slots, capabilities, and governance.
 */
export function useAgentConfig(
    agent: Agent | undefined,
    on_update: (id: string, updates: AgentPatch) => void | boolean | Promise<void | boolean>,
    on_close: () => void
) {
    // Phase 3: Use authoritative form state builder
    const initial_state = useMemo(() => {
        if (!agent) return buildAgentFormState(EMPTY_AGENT);
        return buildAgentFormState(agent);
    }, [agent]);

    const [state, dispatch] = useReducer(config_reducer, initial_state);
    const models = use_model_store((s) => s.models);
    const hydratedRef = useRef(false);

    // Phase 4: Sync empty model slots once model store hydrates
    useEffect(() => {
        if (models.length > 0 && !hydratedRef.current) {
            const slots: Agent_Model_Slot_Key[] = ['primary', 'secondary', 'tertiary'];
            slots.forEach(slotKey => {
                const slot = state.slots[slotKey];
                if (!slot.model) {
                    const provider_models = models.filter(m => m.provider === slot.provider);
                    if (provider_models.length > 0) {
                        dispatch({ type: 'UPDATE_SLOT', slot: slotKey, field: 'model', value: provider_models[0].name });
                    }
                }
            });
            hydratedRef.current = true;
        }
    }, [models, state.slots]);

    const lastAgentRef = useRef<Agent | undefined>(agent);

    // Phase 5: Reactive synchronization from parent agent prop changes back to form state reducer
    useEffect(() => {
        if (!agent) return;
        const lastAgent = lastAgentRef.current;
        lastAgentRef.current = agent;

        if (!lastAgent || agent === lastAgent) return; // Skip on initial mount or identical reference

        // Quick check: if only telemetry/tokens changed, skip heavy slot diffing
        const configKeysChanged = (
            agent.id !== lastAgent.id ||
            agent.active_model_slot !== lastAgent.active_model_slot ||
            agent.model !== lastAgent.model ||
            agent.model_2 !== lastAgent.model_2 ||
            agent.model_3 !== lastAgent.model_3 ||
            agent.model_config !== lastAgent.model_config ||
            agent.model_config2 !== lastAgent.model_config2 ||
            agent.model_config3 !== lastAgent.model_config3 ||
            agent.voice_id !== lastAgent.voice_id ||
            agent.voice_engine !== lastAgent.voice_engine ||
            agent.stt_engine !== lastAgent.stt_engine
        );
        if (!configKeysChanged) return;

        if (agent.voice_id !== lastAgent.voice_id && agent.voice_id !== undefined) {
            dispatch({ type: 'UPDATE_VOICE', field: 'voice_id', value: agent.voice_id });
        }
        if (agent.voice_engine !== lastAgent.voice_engine && agent.voice_engine !== undefined) {
            dispatch({ type: 'UPDATE_VOICE', field: 'voice_engine', value: agent.voice_engine });
        }
        if (agent.stt_engine !== lastAgent.stt_engine && agent.stt_engine !== undefined) {
            dispatch({ type: 'UPDATE_VOICE', field: 'stt_engine', value: agent.stt_engine });
        }

        // 1. Synchronize active tab slot selection using a slot index map
        const SLOT_INDEX_MAP: Record<number, Agent_Model_Slot_Key> = {
            1: 'primary',
            2: 'secondary',
            3: 'tertiary'
        };
        const expected_tab = (agent.active_model_slot ? SLOT_INDEX_MAP[parse_active_model_slot(agent.active_model_slot)] : undefined) ?? 'primary';
        if (parse_active_model_slot(agent.active_model_slot) !== parse_active_model_slot(lastAgent.active_model_slot)) {
            dispatch({ type: 'SET_TAB', payload: expected_tab });
        }

        // 2. Parameterized synchronization for primary, secondary, and tertiary model slots
        const getSlotModel = (a: Agent, s: Agent_Model_Slot_Key) => s === 'primary' ? a.model : s === 'secondary' ? a.model_2 : a.model_3;
        const getSlotConfig = (a: Agent, s: Agent_Model_Slot_Key) => s === 'primary' ? a.model_config : s === 'secondary' ? a.model_config2 : a.model_config3;
        const DEFAULT_TEMPS: Record<Agent_Model_Slot_Key, number> = { primary: 0.7, secondary: 0.5, tertiary: 0.9 };

        const slotKeys: Agent_Model_Slot_Key[] = ['primary', 'secondary', 'tertiary'];
        slotKeys.forEach(slotKey => {
            const agentModel = getSlotModel(agent, slotKey);
            const lastAgentModel = getSlotModel(lastAgent, slotKey);

            const config = getSlotConfig(agent, slotKey);
            const lastConfig = getSlotConfig(lastAgent, slotKey);

            if (agentModel !== lastAgentModel) {
                dispatch({ type: 'UPDATE_SLOT', slot: slotKey, field: 'model', value: agentModel || '' });
            }

            const expectedProvider = config?.provider || resolve_provider(agentModel || '');
            const lastExpectedProvider = lastConfig?.provider || resolve_provider(lastAgentModel || '');
            if (expectedProvider !== lastExpectedProvider) {
                dispatch({ type: 'UPDATE_SLOT', slot: slotKey, field: 'provider', value: expectedProvider });
            }

            const expectedPrompt = config?.systemPrompt || '';
            const lastPrompt = lastConfig?.systemPrompt || '';
            if (expectedPrompt !== lastPrompt) {
                dispatch({ type: 'UPDATE_SLOT', slot: slotKey, field: 'system_prompt', value: expectedPrompt });
            }

            const defaultTemp = DEFAULT_TEMPS[slotKey];
            const expectedTemp = config?.temperature ?? defaultTemp;
            const lastTemp = lastConfig?.temperature ?? defaultTemp;
            if (expectedTemp !== lastTemp) {
                dispatch({ type: 'UPDATE_SLOT', slot: slotKey, field: 'temperature', value: expectedTemp });
            }

            const expectedDepth = config?.reasoningDepth ?? 1;
            const lastDepth = lastConfig?.reasoningDepth ?? 1;
            if (expectedDepth !== lastDepth) {
                dispatch({ type: 'UPDATE_SLOT', slot: slotKey, field: 'reasoning_depth', value: expectedDepth });
            }

            const expectedAct = config?.actThreshold ?? 0.9;
            const lastAct = lastConfig?.actThreshold ?? 0.9;
            if (expectedAct !== lastAct) {
                dispatch({ type: 'UPDATE_SLOT', slot: slotKey, field: 'act_threshold', value: expectedAct });
            }
        });
    }, [agent]);

    const add_role = use_role_store((s) => s.add_role);

    const handleRoleChange = useCallback((new_role: string) => {
        dispatch({ type: 'RESET_ROLE', role: new_role });
    }, []);

    const handleProviderChange = useCallback((slot: Agent_Model_Slot_Key, val: string) => {
        dispatch({ type: 'UPDATE_SLOT', slot, field: 'provider', value: val });
        const provider_models = use_model_store.getState().models.filter(m => m.provider === val);
        if (provider_models.length > 0) {
            dispatch({ type: 'UPDATE_SLOT', slot, field: 'model', value: provider_models[0].name });
        } else {
            dispatch({ type: 'UPDATE_SLOT', slot, field: 'model', value: '' });
        }
    }, []);

    const handleSave = useCallback(async () => {
        const { identity, governance } = state;

        if (!ValidationUtils.is_valid_name(identity.name)) {
            event_bus.emit_log({ source: 'System', text: 'Invalid Neural Name: 2-64 characters required.', severity: 'warning' });
            return;
        }

        if (governance.budget_usd < 0) {
            event_bus.emit_log({ source: 'System', text: 'Fiscal Burn limit must be non-negative.', severity: 'warning' });
            return;
        }

        dispatch({ type: 'SET_UI', field: 'saving', value: true });
        try {
            // Phase 3: Use authoritative form state serializer
            const updates = serializeFormState(state);

            // Preserve specific metadata and category from original if missing
            if (agent?.metadata) {
                updates.metadata = { ...agent.metadata, ...updates.metadata };
            }
            if (agent?.category) {
                updates.category = agent.category;
            }

            const saved = await on_update(agent?.id || 'new', updates);
            if (saved === false) throw new Error('Agent save was not confirmed.');
            on_close();

            event_bus.emit_log({
                source: 'System',
                text: i18n.t('agent_config.agent_updated', { name: identity.name }),
                severity: 'success'
            });
        } catch (error) {
            console.error('[ConfigPanel] Save Failed:', error);
            event_bus.emit_log({
                source: 'System',
                text: i18n.t('agent_config.save_failed'),
                severity: 'error'
            });
        } finally {
            dispatch({ type: 'SET_UI', field: 'saving', value: false });
        }
    }, [state, agent, on_update, on_close]);

    const handlePause = useCallback(async () => {
        if (!agent?.id) return;
        try {
            const success = await tadpole_os_service.pause_agent(agent.id);
            if (success) {
                await on_update(agent.id, { status: 'suspended' });
                event_bus.emit_log({
                    source: 'System',
                    text: i18n.t('agent_config.agent_paused', { name: state.identity.name }),
                    severity: 'info'
                });
            } else {
                event_bus.emit_log({
                    source: 'System',
                    text: i18n.t('agent_config.pause_failed') || 'Failed to pause agent.',
                    severity: 'error'
                });
            }
        } catch (error) {
            console.error('[ConfigPanel] Pause Failed:', error);
            event_bus.emit_log({
                source: 'System',
                text: 'Error pausing agent.',
                severity: 'error'
            });
        }
    }, [agent, state.identity.name, on_update]);

    const handleResume = useCallback(async () => {
        if (!agent?.id) return;
        try {
            const success = await tadpole_os_service.resume_agent(agent.id);
            if (success) {
                await on_update(agent.id, { status: 'idle' });
                event_bus.emit_log({
                    source: 'System',
                    text: i18n.t('agent_config.agent_resumed', { name: state.identity.name }),
                    severity: 'success'
                });
            } else {
                event_bus.emit_log({
                    source: 'System',
                    text: i18n.t('agent_config.resume_failed') || 'Failed to resume agent.',
                    severity: 'error'
                });
            }
        } catch (error) {
            console.error('[ConfigPanel] Resume Failed:', error);
            event_bus.emit_log({
                source: 'System',
                text: 'Error resuming agent.',
                severity: 'error'
            });
        }
    }, [agent, state.identity.name, on_update]);

    const handleSendMessage = useCallback(async () => {
        if (!state.ui.direct_message.trim() || !agent?.id) return;
        try {
            const live_agent = use_agent_store.getState().agents.find(a => a.id === agent.id) || agent;
            const settings = get_settings();
            const { model_id, provider } = resolve_agent_model_config(live_agent, settings.default_model, settings.default_provider);
            await tadpole_os_service.send_command(agent.id, state.ui.direct_message, model_id, provider);
            event_bus.emit_log({ source: 'User', text: `→ ${state.identity.name}: ${state.ui.direct_message}`, severity: 'info' });
            dispatch({ type: 'SET_UI', field: 'direct_message', value: '' });
        } catch (error) {
            console.error('[ConfigPanel] Send command failed:', error);
            event_bus.emit_log({
                source: 'System',
                text: 'Failed to send message to agent.',
                severity: 'error'
            });
        }
    }, [state.ui.direct_message, state.identity.name, agent]);

    const handlePromote = useCallback(() => {
        if (!state.ui.new_role_name.trim()) {
            event_bus.emit_log({ text: i18n.t('agent_config.enter_role_name'), severity: 'warning', source: 'System' });
            return;
        }

        void (async () => {
            const blueprint_name = state.ui.new_role_name.trim();
            const active_slot = state.slots[state.active_tab];
            let synced_to_backend = true;

            const dept = state.identity.department;
            const department = (dept || 'Operations') as Department;

            const blueprint: Role_Definition = {
                id: slugify_blueprint_id(blueprint_name),
                name: blueprint_name,
                department,
                description: active_slot.system_prompt || `${state.identity.role} blueprint for ${state.identity.name}`,
                skills: active_slot.skills,
                workflows: active_slot.workflows,
                mcp_tools: state.mcp_tools,
                requires_oversight: state.governance.requires_oversight,
                model_id: active_slot.model,
                created_at: new Date().toISOString()
            };

            try {
                await tadpole_os_service.save_role_blueprint(blueprint);
            } catch (error) {
                synced_to_backend = false;
                console.error('[ConfigPanel] Role blueprint sync failed:', error);
                event_bus.emit_log({
                    text: `${i18n.t('agent_config.save_failed') || 'Save failed.'} Blueprint was kept local only.`,
                    severity: 'warning',
                    source: 'System'
                });
            }

            add_role(blueprint);
            void use_role_store.getState().fetch_blueprints();

            event_bus.emit_log({
                text: synced_to_backend
                    ? i18n.t('agent_config.role_saved', { name: blueprint_name })
                    : `Blueprint "${blueprint_name}" saved locally only.`,
                severity: synced_to_backend ? 'success' : 'info',
                source: 'System'
            });

            dispatch({ type: 'RESET_ROLE', role: blueprint_name });
            dispatch({ type: 'SET_UI', field: 'show_promote', value: false });
            dispatch({ type: 'SET_UI', field: 'new_role_name', value: '' });
        })();
    }, [state, add_role]);

    const handleUpdateIdentity = useCallback(
        (field: 'name' | 'role' | 'department', value: string) => {
            dispatch({ type: 'UPDATE_IDENTITY', field, value });
        },
        [dispatch],
    );

    const handleUpdateThemeColor = useCallback(
        (color: string) => {
            dispatch({ type: 'SET_UI', field: 'theme_color', value: color });
        },
        [dispatch],
    );

    const handleSetTab = useCallback(
        (tab: Agent_Model_Slot_Key) => {
            dispatch({ type: 'SET_TAB', payload: tab });
        },
        [dispatch],
    );

    const handleUpdateSlotField = useCallback(
        <K extends keyof Agent_Model_Slot_State>(
            slot: Agent_Model_Slot_Key,
            field: K,
            value: Agent_Model_Slot_State[K],
        ) => {
            dispatch({ type: 'UPDATE_SLOT', slot, field, value } as unknown as Parameters<
                typeof dispatch
            >[0]);
        },
        [dispatch],
    );

    const handleToggleSkill = useCallback(
        (slot: Agent_Model_Slot_Key, kind: 'skills' | 'workflows', value: string) => {
            dispatch({ type: 'TOGGLE_SKILL', slot, kind, value });
        },
        [dispatch],
    );

    const handleAddConnector = useCallback(
        (uri: string) => {
            const type = uri.startsWith('http') ? 'http' : uri.startsWith('ws') ? 'ws' : 'fs';
            dispatch({ type: 'ADD_CONNECTOR', payload: { type, uri } });
            event_bus.emit_log({
                text:
                    i18n.t('agent_config.connector_added', { uri }) ||
                    `FileSystem connection established: ${uri}`,
                severity: 'info',
                source: 'System',
            });
        },
        [dispatch],
    );

    const handleRemoveConnector = useCallback(
        (uri: string) => {
            dispatch({ type: 'REMOVE_CONNECTOR', uri });
            event_bus.emit_log({
                text:
                    i18n.t('agent_config.connector_removed', { uri }) ||
                    `FileSystem connection purged: ${uri}`,
                severity: 'info',
                source: 'System',
            });
        },
        [dispatch],
    );

    const handleUpdateGovernance = useCallback(
        (field: string, value: unknown) => {
            dispatch({ type: 'UPDATE_GOVERNANCE', field, value } as unknown as Parameters<
                typeof dispatch
            >[0]);
        },
        [dispatch],
    );

    const handleUpdateVoice = useCallback(
        (field: 'voice_id' | 'voice_engine' | 'stt_engine', value: string) => {
            dispatch({ type: 'UPDATE_VOICE', field, value });
        },
        [dispatch],
    );

    return {
        state,
        dispatch,
        handleRoleChange,
        handleProviderChange,
        handleSave,
        handlePause,
        handleResume,
        handleSendMessage,
        handlePromote,
        handleUpdateIdentity,
        handleUpdateThemeColor,
        handleSetTab,
        handleUpdateSlotField,
        handleToggleSkill,
        handleAddConnector,
        handleRemoveConnector,
        handleUpdateGovernance,
        handleUpdateVoice,
    };
}
