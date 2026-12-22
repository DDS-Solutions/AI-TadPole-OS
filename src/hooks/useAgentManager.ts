/**
 * @docs ARCHITECTURE:UI-Hooks
 *
 * ### AI Assist Note
 * - Review changes preserve origin security and propagate confirmed operation outcomes.
 *
 * ### AI Context Alignment
 * - **Subsystem**: Frontend React Hooks / useAgentManager
 * - **Primary Entrypoints**: `useAgentManager`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` React hook lifecycle adheres to Rules of Hooks without conditional execution branches.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import { useState, useEffect, useMemo, useCallback } from 'react';
import { use_agent_store } from '../stores/agent_store';
import { agent_service } from '../services/agent_service';
import { use_role_store } from '../stores/role_store';
import { use_notification_store } from '../stores/notification_store';
import { get_settings } from '../stores/settings_store';
import { resolve_provider } from '../utils/model_utils';
import { i18n } from '../i18n';
import type { Agent, Department } from '../types';

export function useAgentManager() {
    const agents = use_agent_store(s => s.agents);
    const registry_error = use_agent_store(s => s.error);
    const roles = use_role_store(s => s.roles);

    const [selected_agent, set_selected_agent] = useState<Agent | null>(null);
    const [is_creating, set_is_creating] = useState(false);
    const [search_query, set_search_query] = useState('');
    const [filter_role, set_filter_role] = useState<string>('all');
    const [active_tab, set_active_tab] = useState<'user' | 'ai'>('user');

    useEffect(() => {
        if (agents.length === 0) {
            void agent_service.load_agents_into_store();
        }
    }, [agents.length]);

    const handle_update_agent = useCallback(async (id: string, updates: Partial<Agent>): Promise<boolean> => {
        if (is_creating) {
            if (!selected_agent) return false;
            // Optimistic add & backend persistence
            const new_agent = { ...selected_agent, category: active_tab, ...updates } as Agent;
            if (!await use_agent_store.getState().add_agent(new_agent)) return false;
            agent_service.broadcast_update(new_agent.id, new_agent);
            
            set_is_creating(false);
            set_selected_agent(null);
        } else {
            if (!await agent_service.update_agent(id, updates)) return false;
            if (selected_agent && selected_agent.id === id) {
                set_selected_agent(prev => prev ? { ...prev, ...updates } : null);
            }
        }
        return true;
    }, [is_creating, selected_agent, active_tab]);

    const handle_delete_agent = useCallback(async (id: string) => {
        try {
            await use_agent_store.getState().delete_agent(id);
            if (selected_agent && selected_agent.id === id) {
                set_selected_agent(null);
                set_is_creating(false);
            }
        } catch (err) {
            use_notification_store.getState().add_notification({
                title: 'Delete Agent Failed',
                message: err instanceof Error ? err.message : String(err),
                severity: 'error',
                persistent: false,
            });
        }
    }, [selected_agent]);

    const handle_add_new_click = useCallback(() => {
        const settings = get_settings();
        const max_agents = Math.max(25, settings?.max_agents || 25);
        if (agents.length >= max_agents) {
            use_notification_store.getState().add_notification({
                title: 'Agent Capacity Reached',
                message: i18n.t('agent_manager.error_limit_reached'),
                severity: 'warning',
                persistent: false,
            });
            return;
        }
        const new_agent: Agent = {
            id: `node_${crypto.randomUUID ? crypto.randomUUID().substring(0, 8) : Date.now().toString(36)}`,
            name: i18n.t('agent_manager.placeholder_name'),
            role: active_tab === 'ai' ? `AI-${i18n.t('agent_manager.placeholder_role')}` : i18n.t('agent_manager.placeholder_role'),
            status: "idle",
            category: active_tab,
            model: settings.default_model,
            skills: [],
            workflows: [],
            tokens_used: 0,
            input_tokens: 0,
            output_tokens: 0,
            cost_usd: 0,
            budget_usd: 1.0,
            description: "",
            active_model_slot: 1,
            mcp_tools: [],
            requires_oversight: false,
            failure_count: 0,
            connector_configs: [],
            metadata: {},
            department: i18n.t('agent_manager.default_dept') as Department,
            theme_color: active_tab === 'user' ? "#22c55e" : "#10b981",
            model_config: {
                modelId: settings.default_model,
                provider: settings.default_provider || resolve_provider(settings.default_model),
                temperature: settings.default_temperature,
                systemPrompt: "",
                skills: [],
                workflows: []
            }
        };

        set_is_creating(true);
        set_selected_agent(new_agent);
    }, [agents.length, active_tab]);

    const matches_agent_tab = useCallback((agent: Agent, tab: 'user' | 'ai') => {
        if (tab === 'user') return agent.category === 'user';
        return (
            agent.category === 'ai' ||
            agent.metadata?.has_participated_in_swarm === true ||
            Boolean(agent.active_mission)
        );
    }, []);

    const filtered_agents = useMemo(() => {
        const list = agents.filter(agent => {
            const matches_tab = matches_agent_tab(agent, active_tab);
            const matches_search = agent.name.toLowerCase().includes(search_query.toLowerCase()) ||
                agent.role.toLowerCase().includes(search_query.toLowerCase());
            const matches_role = filter_role === 'all' || filter_role === 'health_status' || agent.role === filter_role;
            return matches_tab && matches_search && matches_role;
        });

        if (filter_role === 'health_status') {
            return [...list].sort((a, b) => {
                const fail_a = a.failure_count || 0;
                const fail_b = b.failure_count || 0;
                if (fail_b !== fail_a) {
                    return fail_b - fail_a; // Worst health (e.g. 5) to best health (0)
                }
                if (a.last_failure_at && b.last_failure_at) {
                    return new Date(b.last_failure_at).getTime() - new Date(a.last_failure_at).getTime();
                }
                if (a.last_failure_at) return -1;
                if (b.last_failure_at) return 1;
                return (a.name || '').localeCompare(b.name || '');
            });
        }

        return list;
    }, [agents, active_tab, search_query, filter_role, matches_agent_tab]);

    const filter_roles = useMemo(() => {
        const all_role_names = Object.keys(roles).sort();
        return Array.from(new Set([
            ...all_role_names,
            ...agents.filter(a => matches_agent_tab(a, active_tab)).map(a => a.role)
        ])).sort();
    }, [roles, agents, active_tab, matches_agent_tab]);

    return {
        agents: filtered_agents,
        registry_error,
        total_agents: agents.length,
        user_agents_count: agents.filter(a => matches_agent_tab(a, 'user')).length,
        ai_agents_count: agents.filter(a => matches_agent_tab(a, 'ai')).length,
        selected_agent,
        is_creating,
        search_query,
        filter_role,
        active_tab,
        filter_roles,
        
        set_selected_agent,
        set_is_creating,
        set_search_query,
        set_filter_role,
        set_active_tab,
        
        handle_update_agent,
        handle_add_new_click,
        handle_delete_agent
    };
}
