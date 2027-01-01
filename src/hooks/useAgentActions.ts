/**
 * @docs ARCHITECTURE:UI-Hooks
 *
 * ### AI Context Alignment
 * - **Subsystem**: Frontend React Hooks / useAgentActions
 * - **Primary Entrypoints**: `useAgentActions`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Single source of truth for agent creation, role assignment, multi-slot model changes, skill dispatch, and deletion across Ops_Dashboard and Org_Chart.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import { useCallback } from 'react';
import { agent_api_service } from '../services/agent';
import { agent_service } from '../services/agent_service';
import { event_bus } from '../services/event_bus';
import { use_agent_store } from '../stores/agent_store';
import { use_role_store } from '../stores/role_store';
import { use_workspace_store } from '../stores/workspace_store';
import { get_settings } from '../stores/settings_store';
import { resolve_provider, resolve_agent_model_config, parse_active_model_slot } from '../utils/model_utils';
import { i18n } from '../i18n';
import type { Agent } from '../types';
import type { Mission_Cluster } from '../stores/workspace_store';

const DEFAULT_MODEL = 'gemini-1.5-flash';
const DEFAULT_BRAND_COLOR = '#10b981';

const SLOT_MAP = {
    1: { model: 'model' as const, config: 'model_config' as const },
    2: { model: 'model_2' as const, config: 'model_config2' as const },
    3: { model: 'model_3' as const, config: 'model_config3' as const },
} as const;

interface UseAgentActionsOptions {
    agents?: Agent[];
    clusters?: Mission_Cluster[];
    update_agent?: (id: string, updates: Partial<Agent>) => Promise<boolean>;
    add_agent?: (agent: Agent) => Promise<boolean>;
    delete_agent?: (id: string) => Promise<void | boolean>;
    on_deleted?: (id: string) => void;
    source_tag?: string;
}

export function useAgentActions(options: UseAgentActionsOptions = {}) {
    const { agents: prop_agents, clusters: prop_clusters, update_agent, add_agent, delete_agent, on_deleted, source_tag = 'AgentActions' } = options;

    const handle_agent_update = useCallback(async (agent_id: string, updates: Partial<Agent>): Promise<boolean> => {
        try {
            if (update_agent) {
                return await update_agent(agent_id, updates);
            }
            return await agent_service.update_agent(agent_id, updates);
        } catch (err) {
            console.error(`[${source_tag}] handle_agent_update failed:`, err);
            return false;
        }
    }, [update_agent, source_tag]);

    const handle_create_agent = useCallback(async (params: Partial<Agent>): Promise<boolean> => {
        try {
            const generated_id =
                typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
                    ? `agent-${crypto.randomUUID().substring(0, 8)}`
                    : `agent-${Date.now().toString(36)}`;
            const new_agent: Agent = {
                id: generated_id,
                name: params.name || i18n.t('ops.placeholder_name'),
                role: params.role || 'assistant',
                department: params.department || 'Operations',
                status: 'idle',
                tokens_used: 0,
                model: params.model || get_settings()?.default_model || DEFAULT_MODEL,
                skills: params.skills || [],
                workflows: params.workflows || [],
                cost_usd: 0,
                budget_usd: params.budget_usd || 0,
                theme_color: params.theme_color || DEFAULT_BRAND_COLOR,
                last_pulse: new Date().toISOString(),
                category: 'user',
                ...params,
            };

            const success = add_agent
                ? await add_agent(new_agent)
                : await use_agent_store.getState().add_agent(new_agent);
            if (success) {
                event_bus.emit_log({
                    text: i18n.t('ops.event_agent_init', { name: new_agent.name }),
                    severity: 'success',
                    source: 'System',
                });
            }
            return success;
        } catch (error) {
            console.error(`[${source_tag}] Failed to create agent:`, error);
            event_bus.emit_log({ text: i18n.t('ops.event_agent_fail'), severity: 'error', source: 'System' });
            return false;
        }
    }, [add_agent, source_tag]);

    const handle_role_change = useCallback((agent_id: string, new_role: string) => {
        const roles = use_role_store.getState().roles;
        const new_actions = roles[new_role];
        void handle_agent_update(agent_id, {
            role: new_role,
            ...(new_actions ? { skills: new_actions.skills, workflows: new_actions.workflows } : { skills: [], workflows: [] }),
        });
    }, [handle_agent_update]);

    const handle_skill_trigger = useCallback(async (agent_id: string, skill: string, slot?: 1 | 2 | 3) => {
        const store_agents = use_agent_store.getState().agents;
        const resolved_agents = prop_agents && prop_agents.length > 0 ? prop_agents : store_agents;
        const initial_agent = resolved_agents.find((a) => a.id === agent_id);
        if (!initial_agent) return;

        const target_slot = slot !== undefined ? slot : parse_active_model_slot(initial_agent.active_model_slot);

        void handle_agent_update(agent_id, {
            status: 'active' as const,
            current_task: i18n.t('ops.event_executing', { skill }),
            active_model_slot: target_slot,
        });

        try {
            const fresh_agent = store_agents.find((a) => a.id === agent_id) || initial_agent;
            const target_agent = { ...fresh_agent, active_model_slot: target_slot };
            const settings = get_settings();
            const { model_id, provider } = resolve_agent_model_config(target_agent, settings.default_model, settings.default_provider);
            const clusters = prop_clusters ?? use_workspace_store.getState().clusters;
            const agent_cluster = clusters.find((c) => c.collaborators.includes(agent_id));

            const success = await agent_api_service.send_command(
                agent_id,
                skill,
                model_id,
                provider,
                agent_cluster?.id,
                fresh_agent.department || 'Operations',
                agent_cluster?.budget_usd
            );

            if (!success) {
                void handle_agent_update(agent_id, { status: 'idle', current_task: undefined });
            }
        } catch (err) {
            console.error(`[${source_tag}] Failed to trigger skill:`, err);
            void handle_agent_update(agent_id, { status: 'idle', current_task: undefined });
            event_bus.emit_log({
                text: i18n.t('ops.event_trigger_fail', { skill, name: initial_agent.name, error: String(err) }),
                severity: 'error',
                source: 'System',
            });
        }
    }, [handle_agent_update, prop_agents, prop_clusters, source_tag]);

    const handle_model_change_by_slot = useCallback((agent_id: string, new_model: string, slot: 1 | 2 | 3 = 1) => {
        const resolved_agents = prop_agents && prop_agents.length > 0 ? prop_agents : use_agent_store.getState().agents;
        const agent = resolved_agents.find((a) => a.id === agent_id);
        if (!agent) return;
        const provider = resolve_provider(new_model);
        const { model: model_key, config: config_key } = SLOT_MAP[slot];
        const current_config = agent[config_key];
        const model_config = current_config
            ? { ...current_config, modelId: new_model, provider }
            : { modelId: new_model, provider };

        void handle_agent_update(agent_id, {
            [model_key]: new_model,
            [config_key]: model_config,
        });
    }, [handle_agent_update, prop_agents]);

    const handle_model_change = useCallback((id: string, m: string) => handle_model_change_by_slot(id, m, 1), [handle_model_change_by_slot]);
    const handle_model_2_change = useCallback((id: string, m: string) => handle_model_change_by_slot(id, m, 2), [handle_model_change_by_slot]);
    const handle_model_3_change = useCallback((id: string, m: string) => handle_model_change_by_slot(id, m, 3), [handle_model_change_by_slot]);

    const handle_delete_agent = useCallback(async (id: string) => {
        try {
            if (delete_agent) {
                await delete_agent(id);
            } else {
                await use_agent_store.getState().delete_agent(id);
            }
            on_deleted?.(id);
        } catch (error) {
            console.error(`[${source_tag}] Failed to delete agent:`, error);
        }
    }, [delete_agent, on_deleted, source_tag]);

    return {
        handle_agent_update,
        handle_create_agent,
        handle_role_change,
        handle_skill_trigger,
        handle_model_change_by_slot,
        handle_model_change,
        handle_model_2_change,
        handle_model_3_change,
        handle_delete_agent,
    };
}
