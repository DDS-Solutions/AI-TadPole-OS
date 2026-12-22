/**
 * @docs ARCHITECTURE:State
 *
 * ### AI Context Alignment
 * - **Subsystem**: Frontend State Store / skill_store
 * - **Primary Entrypoints**: `use_skill_store`, `Skill_Definition`, `Workflow_Definition`, `Hook_Definition`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Store mutations maintain immutable state transitions and notify subscribers deterministically.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import { mission_api_service } from '../services/mission_api_service';
import type { Skill_Manifest } from '../services/mission_api_service';
import { log_error } from '../services/system_utils';
import { create } from 'zustand';

export interface Skill_Definition {
    name: string;
    description: string;
    execution_command: string;
    schema: Record<string, unknown>;
    category: 'user' | 'ai' | 'agent_generated';
    security_score?: number;
    security_severity?: string;
    security_report?: {
        risk_score: number;
        risk_severity: string;
        risk_recommendation: string;
        filtered_findings: Array<{
            rule_id: string;
            severity: string;
            location?: string;
            finding?: string;
            explanation?: string;
        }>;
    };
}

export interface Workflow_Definition {
    name: string;
    content: string;
    category: 'user' | 'ai';
}

export interface Hook_Definition {
    name: string;
    description: string;
    hook_type: string;
    content: string;
    active: boolean;
    category: 'user' | 'ai';
}

export interface Mcp_Tool_Stats {
    invocations: number;
    success_count: number;
    failure_count: number;
    avg_latency_ms: number;
}

export interface Mcp_Tool_Hub_Definition {
    name: string;
    description: string;
    input_schema: Record<string, unknown>;
    source: string;
    stats: Mcp_Tool_Stats;
    category: 'user' | 'ai';
    is_pulsing?: boolean;
}


export interface Skill_State {
    manifests: Skill_Manifest[];
    scripts: Skill_Definition[];
    workflows: Workflow_Definition[];
    hooks: Hook_Definition[];
    mcp_tools: Mcp_Tool_Hub_Definition[];
    is_loading: boolean;
    loading_skills: boolean;
    loading_mcp: boolean;
    initialized_skills: boolean;
    initialized_mcp: boolean;
    error: string | null;
}

export interface Skill_Actions {
    fetch_skills: () => Promise<void>;
    fetch_mcp_tools: () => Promise<void>;
    save_skill_script: (skill: Skill_Definition) => Promise<boolean>;
    delete_skill_script: (name: string) => Promise<boolean>;
    save_workflow: (workflow: Workflow_Definition) => Promise<boolean>;
    delete_workflow: (name: string) => Promise<boolean>;
    save_hook: (hook: Hook_Definition) => Promise<boolean>;
    delete_hook: (name: string) => Promise<boolean>;
    handle_pulse: (tool_name: string, status: 'success' | 'error' | string, latency: number) => void;
}

const pulse_timers = new Map<string, ReturnType<typeof setTimeout>>();

export const use_skill_store = create<Skill_State & Skill_Actions>()((set, get) => ({
    manifests: [],
    scripts: [],
    workflows: [],
    hooks: [],
    mcp_tools: [],
    is_loading: false,
    loading_skills: false,
    loading_mcp: false,
    initialized_skills: false,
    initialized_mcp: false,
    error: null,

    fetch_mcp_tools: async () => {
        set({ loading_mcp: true, is_loading: true, error: null });
        try {
            const data = await mission_api_service.get_mcp_tools();
            set((s) => ({
                mcp_tools: data as Mcp_Tool_Hub_Definition[],
                loading_mcp: false,
                is_loading: s.loading_skills,
                initialized_mcp: true
            }));
        } catch (_error: unknown) {
            set((s) => ({
                error: _error instanceof Error ? _error.message : String(_error),
                loading_mcp: false,
                is_loading: s.loading_skills
            }));
        }
    },

    fetch_skills: async () => {
        set({ loading_skills: true, is_loading: true, error: null });
        try {
            const data = await mission_api_service.get_unified_skills();

            const p_data = data as { manifests?: Skill_Manifest[]; scripts?: Skill_Definition[]; workflows?: Workflow_Definition[]; hooks?: Hook_Definition[] };

            set((s) => ({
                manifests: (p_data.manifests || []).sort((a, b) => a.name.localeCompare(b.name)),
                scripts: (p_data.scripts || []).sort((a, b) => a.name.localeCompare(b.name)),
                workflows: (p_data.workflows || []).sort((a, b) => a.name.localeCompare(b.name)),
                hooks: (p_data.hooks || []).sort((a, b) => a.name.localeCompare(b.name)),
                loading_skills: false,
                is_loading: s.loading_mcp,
                initialized_skills: true
            }));
        } catch (_error: unknown) {
            const message = _error instanceof Error ? _error.message : String(_error);
            set((s) => ({ error: message, loading_skills: false, is_loading: s.loading_mcp }));
            log_error('SkillStore', 'Unified Skills Retrieval Failed', _error);
        }
    },

    save_skill_script: async (skill) => {
        set({ error: null });
        try {
            await mission_api_service.save_skill_script(skill.name, skill);
            await get().fetch_skills();
            return true;
        } catch (error: unknown) {
            const message = error instanceof Error ? error.message : String(error);
            set({ error: message });
            log_error('SkillStore', 'Skill Save Failed', error);
            return false;
        }
    },

    delete_skill_script: async (name) => {
        set({ error: null });
        try {
            await mission_api_service.delete_skill_script(name);
            await get().fetch_skills();
            return true;
        } catch (error: unknown) {
            const message = error instanceof Error ? error.message : String(error);
            set({ error: message });
            log_error('SkillStore', 'Skill Deletion Failed', error);
            return false;
        }
    },

    save_workflow: async (workflow) => {
        set({ error: null });
        try {
            await mission_api_service.save_workflow(workflow.name, workflow);
            await get().fetch_skills();
            return true;
        } catch (error: unknown) {
            const message = error instanceof Error ? error.message : String(error);
            set({ error: message });
            log_error('SkillStore', 'Workflow Save Failed', error);
            return false;
        }
    },

    delete_workflow: async (name) => {
        set({ error: null });
        try {
            await mission_api_service.delete_workflow(name);
            await get().fetch_skills();
            return true;
        } catch (error: unknown) {
            const message = error instanceof Error ? error.message : String(error);
            set({ error: message });
            log_error('SkillStore', 'Workflow Deletion Failed', error);
            return false;
        }
    },

    save_hook: async (hook) => {
        set({ error: null });
        try {
            await mission_api_service.save_hook(hook.name, hook);
            await get().fetch_skills();
            return true;
        } catch (error: unknown) {
            const message = error instanceof Error ? error.message : String(error);
            set({ error: message });
            log_error('SkillStore', 'Hook Save Failed', error);
            return false;
        }
    },

    delete_hook: async (name) => {
        set({ error: null });
        try {
            await mission_api_service.delete_hook(name);
            await get().fetch_skills();
            return true;
        } catch (error: unknown) {
            const message = error instanceof Error ? error.message : String(error);
            set({ error: message });
            log_error('SkillStore', 'Hook Deletion Failed', error);
            return false;
        }
    },

    handle_pulse: (tool_name: string, status: 'success' | 'error' | string, latency: number) => {
        const { mcp_tools } = get();
        const updated_tools = (mcp_tools || []).map(t => {
            if (t.name === tool_name) {
                const new_stats = { ...t.stats };
                new_stats.invocations += 1;
                if (status === 'success') new_stats.success_count += 1;
                else new_stats.failure_count += 1;

                // Simple moving average match with backend
                new_stats.avg_latency_ms = new_stats.avg_latency_ms === 0 ? latency : Math.round((new_stats.avg_latency_ms + latency) / 2);

                return { ...t, stats: new_stats, is_pulsing: true };
            }
            return t;
        });

        set({ mcp_tools: updated_tools });

        // Reset pulsing after 1 second (clearing any existing timer for this tool)
        const existing_timer = pulse_timers.get(tool_name);
        if (existing_timer) clearTimeout(existing_timer);

        const timer = setTimeout(() => {
            pulse_timers.delete(tool_name);
            const current_tools = get().mcp_tools;
            set({
                mcp_tools: (current_tools || []).map(t =>
                    t.name === tool_name ? { ...t, is_pulsing: false } : t
                )
            });
        }, 1000);
        pulse_timers.set(tool_name, timer);
    }
}));


import { register_store_for_test_reset } from '../utils/store_registry';

register_store_for_test_reset(() => {
    pulse_timers.forEach((timer) => clearTimeout(timer));
    pulse_timers.clear();
    use_skill_store.setState(use_skill_store.getInitialState(), true);
});
