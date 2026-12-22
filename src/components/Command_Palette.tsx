/**
 * @docs ARCHITECTURE:Interface
 *
 * ### AI Context Alignment
 * - **Subsystem**: UI Components / General / Command_Palette
 * - **Primary Entrypoints**: `Command_Palette`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Component state and props flow adhere strictly to unidirectional UI data bindings.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import React, { useState, useEffect, useRef } from 'react';
import type { Agent_Memory_Entry } from '../contracts/agent';
import { motion, AnimatePresence } from 'framer-motion';
import { Search, Command, User, Users, FileText, Settings, Zap, Database, Store, ShoppingBag, Lock } from 'lucide-react';
import { useNavigate } from 'react-router-dom';
import { use_agent_store } from '../stores/agent_store';
import { use_sovereign_store } from '../stores/sovereign_store';
import { agent_api_service } from '../services/agent';
import clsx from 'clsx';
import { i18n } from '../i18n';

interface Command_Item {
    id: string;
    title: string;
    description: string;
    icon: React.ElementType;
    category: 'Agent' | 'Page' | 'Action' | 'Memory';
    action: () => void;
}

/**
 * Command_Palette
 * Global command interface for rapid navigation, agent selection, and neural memory search.
 * Features fuzzy matching and debounced SME data retrieval.
 */
export const Command_Palette: React.FC<{ is_open: boolean; on_close: () => void }> = ({ is_open, on_close }): React.ReactElement | null => {
    const [query, set_query] = useState('');
    const [selected_index, set_selected_index] = useState(0);
    const [memory_results, set_memory_results] = useState<Command_Item[]>([]);
    const [is_searching, set_is_searching] = useState(false);
    const agents = use_agent_store((s) => s.agents);
    const set_selected_agent_id = use_sovereign_store((s) => s.set_selected_agent_id);
    const set_target_agent = use_sovereign_store((s) => s.set_target_agent);
    const set_scope = use_sovereign_store((s) => s.set_scope);
    const navigate = useNavigate();
    const input_ref = useRef<HTMLInputElement>(null);

    // Debounced memory search
    useEffect(() => {
        let is_active = true;
        if (!query || query.length < 3) {
            return;
        }

        const search_memory = async (): Promise<void> => {
            set_is_searching(true);
            try {
                const data = await agent_api_service.search_memory(query);
                if (is_active && data.status === 'success') {
                    const results = data.entries.map((m: Agent_Memory_Entry): Command_Item => ({
                        id: `mem-${m.id}`,
                        title: m.text,
                        description: i18n.t('command.memory_found'),
                        icon: Database,
                        category: 'Memory',
                        action: () => {
                            Promise.resolve(navigate(`/intelligence/map?node=${encodeURIComponent(m.id)}`)).catch(err => console.error('Navigation failed:', err));
                            on_close();
                        }
                    }));
                    set_memory_results(results);
                }
            } catch (err) {
                if (is_active) console.error("Memory search failed:", err);
            } finally {
                if (is_active) set_is_searching(false);
            }
        };
        const timeout = setTimeout(() => { void search_memory(); }, 300);

        return () => {
            is_active = false;
            clearTimeout(timeout);
        };
    }, [query, on_close, navigate]);

    const navigate_to = (path: string): void => {
        Promise.resolve(navigate(path)).catch(err => console.error('Navigation failed:', err));
        on_close();
    };

    const static_items: Command_Item[] = [
        ...(agents || []).map((agent): Command_Item => ({
            id: `agent-${agent.id}`,
            title: agent.name,
            description: agent.role,
            icon: User,
            category: 'Agent' as const,
            action: () => {
                set_selected_agent_id(agent.id);
                set_target_agent?.(agent.name);
                set_scope('agent');
                on_close();
            }
        })),
        { id: 'page-ops', title: i18n.t('command.ops_center'), description: i18n.t('command.main_dashboard'), icon: Zap, category: 'Page', action: () => navigate_to('/') },
        { id: 'page-missions', title: i18n.t('nav.missions', { defaultValue: 'Missions' }), description: i18n.t('command.missions_desc', { defaultValue: 'Swarm mission clusters & objectives' }), icon: Zap, category: 'Page', action: () => navigate_to('/missions') },
        { id: 'page-smb-practice', title: i18n.t('nav.smb_practice', { defaultValue: 'SMB Practice' }), description: i18n.t('command.smb_practice_desc', { defaultValue: 'Mock SMB Digital Twin workspaces' }), icon: Store, category: 'Page', action: () => navigate_to('/smb-practice') },
        { id: 'page-workspaces', title: i18n.t('nav.workspaces', { defaultValue: 'Workspaces' }), description: i18n.t('command.workspaces_desc', { defaultValue: 'Cluster silos & OKF playbooks' }), icon: Database, category: 'Page', action: () => navigate_to('/workspaces') },
        { id: 'page-agents', title: i18n.t('nav.agents', { defaultValue: 'Agent Manager' }), description: i18n.t('command.agents_desc', { defaultValue: 'Manage swarm agent nodes & roles' }), icon: Users, category: 'Page', action: () => navigate_to('/agents') },
        { id: 'page-org', title: i18n.t('command.agent_hierarchy'), description: i18n.t('command.org_chart'), icon: Users, category: 'Page', action: () => navigate_to('/org-chart') },
        { id: 'page-caps', title: i18n.t('command.skills_workflows'), description: i18n.t('command.skills_hub'), icon: Settings, category: 'Page', action: () => navigate_to('/skills') },
        { id: 'page-models', title: i18n.t('nav.models', { defaultValue: 'Model Manager' }), description: i18n.t('command.models_desc', { defaultValue: 'Provider vault & model routing' }), icon: Database, category: 'Page', action: () => navigate_to('/models') },
        { id: 'page-model-store', title: i18n.t('command.model_store'), description: i18n.t('command.model_store_desc'), icon: Store, category: 'Page', action: () => navigate_to('/infra/model-store') },
        { id: 'page-template-store', title: i18n.t('command.template_store'), description: i18n.t('command.template_store_desc'), icon: ShoppingBag, category: 'Page', action: () => navigate_to('/store') },
        { id: 'page-mcp-store', title: i18n.t('nav.mcp_store', { defaultValue: 'MCP Connector Store' }), description: i18n.t('command.mcp_store_desc', { defaultValue: 'Model Context Protocol connectors' }), icon: Store, category: 'Page', action: () => navigate_to('/store?tab=mcp') },
        { id: 'page-engine', title: i18n.t('nav.engine', { defaultValue: 'Engine Kernel' }), description: i18n.t('command.engine_desc', { defaultValue: 'Rust backend health & subsystem status' }), icon: Zap, category: 'Page', action: () => navigate_to('/engine') },
        { id: 'page-oversight', title: i18n.t('nav.oversight', { defaultValue: 'Oversight Dashboard' }), description: i18n.t('command.oversight_desc', { defaultValue: 'Governance approvals & action ledger' }), icon: Lock, category: 'Page', action: () => navigate_to('/oversight') },
        { id: 'page-security', title: i18n.t('command.security_dashboard'), description: i18n.t('command.security_dashboard_desc'), icon: Lock, category: 'Page', action: () => navigate_to('/security') },
        { id: 'page-neural-map', title: i18n.t('nav.neural_map', { defaultValue: 'Neural Map' }), description: i18n.t('command.neural_map_desc', { defaultValue: 'Semantic OKF & memory graph' }), icon: Database, category: 'Page', action: () => navigate_to('/intelligence/map') },
        { id: 'page-scheduled-jobs', title: i18n.t('nav.scheduled_jobs', { defaultValue: 'Scheduled Jobs' }), description: i18n.t('command.scheduled_jobs_desc', { defaultValue: 'Cron automation & recurring missions' }), icon: FileText, category: 'Page', action: () => navigate_to('/scheduled-jobs') },
        { id: 'page-standups', title: i18n.t('nav.standups', { defaultValue: 'Daily Standups' }), description: i18n.t('command.standups_desc', { defaultValue: 'Executive swarm briefings' }), icon: FileText, category: 'Page', action: () => navigate_to('/standups') },
        { id: 'page-benchmarks', title: i18n.t('nav.benchmarks', { defaultValue: 'Benchmark Analytics' }), description: i18n.t('command.benchmarks_desc', { defaultValue: 'Model latency & token cost analytics' }), icon: Zap, category: 'Page', action: () => navigate_to('/benchmarks') },
        { id: 'page-docs', title: i18n.t('nav.docs', { defaultValue: 'Documentation' }), description: i18n.t('command.docs_desc', { defaultValue: 'Architecture guides & protocol references' }), icon: FileText, category: 'Page', action: () => navigate_to('/docs') },
        { id: 'page-settings', title: i18n.t('nav.settings', { defaultValue: 'Settings' }), description: i18n.t('command.settings_desc', { defaultValue: 'System preferences, governance & backup' }), icon: Settings, category: 'Page', action: () => navigate_to('/settings') },
        { id: 'action-clear', title: i18n.t('command.clear_history'), description: i18n.t('command.reset_chat'), icon: FileText, category: 'Action', action: () => { use_sovereign_store.getState().clear_history(); on_close(); } },
    ];

    const filtered_static = static_items.filter((item): boolean =>
        (item.title?.toLowerCase() || '').includes(query.toLowerCase()) ||
        (item.description?.toLowerCase() || '').includes(query.toLowerCase())
    );

    const all_items = [...filtered_static, ...(query.length >= 3 ? memory_results : [])].slice(0, 10);

    useEffect(() => {
        if (is_open) {
            setTimeout(() => input_ref.current?.focus(), 10);
        }
    }, [is_open]);

    const handle_key_down = (e: React.KeyboardEvent): void => {
        if (e.key === 'Escape') {
            on_close();
            return;
        }

        if (all_items.length === 0) return;

        if (e.key === 'ArrowDown') {
            set_selected_index(prev => (prev + 1) % all_items.length);
            e.preventDefault();
        } else if (e.key === 'ArrowUp') {
            set_selected_index(prev => (prev - 1 + all_items.length) % all_items.length);
            e.preventDefault();
        } else if (e.key === 'Enter') {
            all_items[selected_index]?.action();
            e.preventDefault();
        } else if (e.key === 'Tab') {
            // Focus Trap / Cycle results
            if (e.shiftKey) {
                set_selected_index(prev => (prev - 1 + all_items.length) % all_items.length);
            } else {
                set_selected_index(prev => (prev + 1) % all_items.length);
            }
            e.preventDefault();
        }
    };

    const [prev_open, set_prev_open] = useState(is_open);
    if (is_open !== prev_open) {
        set_prev_open(is_open);
        if (!is_open) {
            set_query('');
            set_memory_results([]);
            set_selected_index(0);
        }
    }

    // Global Escape dismissal while open
    useEffect(() => {
        if (!is_open) return;
        const on_global_key = (e: KeyboardEvent) => {
            if (e.key === 'Escape') {
                e.preventDefault();
                on_close();
            }
        };
        document.addEventListener('keydown', on_global_key);
        return () => document.removeEventListener('keydown', on_global_key);
    }, [is_open, on_close]);

    const active_item_id = all_items[selected_index] ? `command-item-${all_items[selected_index].id}` : undefined;

    return (
        <AnimatePresence>
            {is_open && (
                <div className="fixed inset-0 z-[200] flex items-start justify-center pt-[15vh] px-4">
                    <motion.div
                        initial={{ opacity: 0 }}
                        animate={{ opacity: 1 }}
                        exit={{ opacity: 0 }}
                        className="fixed inset-0 bg-zinc-950/40 backdrop-blur-sm z-0"
                        onClick={on_close}
                        aria-hidden="true"
                    />

                    <motion.div
                        role="dialog"
                        aria-modal="true"
                        aria-label={i18n.t('command.search_aria')}
                        initial={{ opacity: 0, scale: 0.95, y: -20 }}
                        animate={{ opacity: 1, scale: 1, y: 0 }}
                        exit={{ opacity: 0, scale: 0.95, y: -20 }}
                        className="relative z-10 w-full max-w-xl bg-[color:var(--color-surface)] border border-[color:var(--color-border)] rounded-2xl shadow-[0_30px_60px_-15px_rgba(0,0,0,0.7)] overflow-hidden"
                    >
                        <div className="p-4 border-b border-[color:var(--color-border)] flex items-center gap-3">
                            <Search className={clsx("transition-colors", is_searching ? "text-green-500 animate-pulse" : "text-zinc-400")} size={20} aria-hidden="true" />
                             <input
                                role="combobox"
                                aria-expanded={all_items.length > 0}
                                aria-controls="command-palette-listbox"
                                aria-activedescendant={active_item_id}
                                aria-label={i18n.t('command.search_aria')}
                                ref={input_ref}
                                type="text"
                                value={query}
                                onChange={e => {
                                    const val = e.target.value;
                                    set_query(val);
                                    set_selected_index(0);
                                    if (val.length < 3) {
                                        set_memory_results([]);
                                    }
                                }}
                                onKeyDown={handle_key_down}
                                placeholder={i18n.t('command.search_placeholder')}
                                className="flex-1 bg-transparent border-none text-zinc-100 placeholder:text-zinc-400 font-medium focus-visible:outline-none"
                            />
                            <div className="px-1.5 py-0.5 rounded border border-[color:var(--color-border)] text-[11px] text-zinc-400 font-mono">
                                {i18n.t('command.esc')}
                            </div>
                        </div>

                        <div id="command-palette-listbox" role="listbox" aria-label={i18n.t('command.search_aria')} className="max-h-[400px] overflow-y-auto p-2 custom-scrollbar">
                            {(all_items || []).map((item, index): React.ReactElement => {
                                const Icon = item.icon;
                                return (
                                    <button
                                        type="button"
                                        key={item.id}
                                        onMouseEnter={() => set_selected_index(index)}
                                        onClick={item.action}
                                        className={clsx(
                                            "w-full flex items-center gap-3 p-3 rounded-xl transition-all text-left group",
                                            index === selected_index ? "bg-zinc-800/80 text-zinc-100 shadow-inner" : "text-zinc-300 hover:text-zinc-100"
                                        )}
                                        role="option"
                                        aria-selected={index === selected_index}
                                        id={`command-item-${item.id}`}
                                    >
                                        <div className={clsx(
                                            "p-2 rounded-lg transition-colors",
                                            index === selected_index ? "bg-zinc-700 text-green-400" : "bg-[color:var(--color-background)] text-zinc-400"
                                        )}>
                                            <Icon size={18} aria-hidden="true" />
                                        </div>
                                        <div className="flex-1 min-w-0">
                                            <div className="text-sm font-bold truncate">{item.title}</div>
                                            <div className="text-[11px] text-zinc-400 font-medium truncate uppercase tracking-wider">{item.description}</div>
                                        </div>
                                        <div className="text-[10px] text-zinc-400 font-mono uppercase tracking-widest">{i18n.t(`command.cat_${item.category.toLowerCase()}`)}</div>
                                    </button>
                                );
                            })}
                            {(all_items || []).length === 0 && (
                                <div className="p-12 text-center text-zinc-400 font-mono text-xs uppercase tracking-widest">
                                    {i18n.t('command.no_results', { query })}
                                </div>
                            )}
                        </div>

                        <div className="p-3 border-t border-[color:var(--color-border)] bg-[color:color-mix(in_srgb,var(--color-background)_50%,transparent)] flex items-center justify-between text-[11px] text-zinc-400 font-bold uppercase tracking-widest">
                            <div className="flex gap-4">
                                <span className="flex items-center gap-1"><Command size={10} aria-hidden="true" /> {i18n.t('command.hint_close')}</span>
                                <span className="flex items-center gap-1">{i18n.t('command.hint_navigate')}</span>
                                <span className="flex items-center gap-1">{i18n.t('command.hint_select')}</span>
                            </div>
                            <span className="text-zinc-400">{i18n.t('command.hub_footer')}</span>
                        </div>
                    </motion.div>
                </div>
            )}
        </AnimatePresence>
    );
};
