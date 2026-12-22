/**
 * @docs ARCHITECTURE:UI-Hooks
 *
 * ### AI Assist Note
 * - Review changes preserve origin security and propagate confirmed operation outcomes.
 *
 * ### AI Context Alignment
 * - **Subsystem**: Frontend React Hooks / useOversightDashboard
 * - **Primary Entrypoints**: `useOversightDashboard`, `OversightStats`, `UseOversightDashboardHook`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` React hook lifecycle adheres to Rules of Hooks without conditional execution branches.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: `[OversightDashboard]`
 */

import { useState, useEffect, useMemo, useCallback, useRef } from 'react';
import { system_api_service } from '../services/system_api_service';
import { useEngineStatus } from './use_engine_status';
import { use_agent_store } from '../stores/agent_store';
import { use_notification_store } from '../stores/notification_store';
import { event_bus } from '../services/event_bus';
import { MOCK_PENDING, MOCK_LEDGER, type OversightEntry, type LedgerEntry } from '../data/mock_oversight';
import { i18n } from '../i18n';

export interface OversightConfirmDialogState {
    is_open: boolean;
    title: string;
    message: string;
    confirm_label?: string;
    variant: 'danger' | 'warning' | 'info' | 'success';
    required_confirm_text?: string;
    on_confirm: () => void;
    on_cancel: () => void;
}

export interface OversightStats {
    pending: number;
    approved: number;
    rejected: number;
}

export interface UseOversightDashboardHook {
    pending: OversightEntry[];
    ledger: LedgerEntry[];
    stats: OversightStats;
    filter: string;
    is_simulated: boolean;
    selected_cluster_id: string;
    is_online: boolean;
    dispatch_paused: boolean | null;
    engine_control_pending: boolean;
    confirm_dialog: OversightConfirmDialogState;
    
    // Actions
    set_filter: (filter: string) => void;
    set_selected_cluster_id: (id: string) => void;
    set_is_simulated: (simulated: boolean) => void;
    handle_decide: (id: string, decision: 'approved' | 'rejected') => Promise<void>;
    handle_kill_switch: () => Promise<void>;
    handle_kill_engine: () => Promise<void>;
    handle_resume_engine: () => Promise<void>;
    resolve_agent_name: (id: string) => string;
    
    // Filtered data
    filtered_ledger: LedgerEntry[];
    filtered_pending: OversightEntry[];
}

export function useOversightDashboard(): UseOversightDashboardHook {
    const { is_online } = useEngineStatus();
    const [dispatch_paused, set_dispatch_paused] = useState<boolean | null>(null);
    const [engine_control_pending, set_engine_control_pending] = useState(false);
    const control_revision = useRef(0);
    const control_pending = useRef(false);

    useEffect(() => {
        if (!is_online) return;
        let is_mounted = true;
        let refreshing = false;
        const refresh = async () => {
            if (refreshing || !is_mounted) return;
            refreshing = true;
            const revision = control_revision.current;
            try {
                const health = await system_api_service.engine.get_engine_status();
                if (is_mounted && revision === control_revision.current && !control_pending.current) {
                    set_dispatch_paused(typeof health?.dispatch_paused === 'boolean' ? health.dispatch_paused : null);
                }
            } catch (error: unknown) {
                if (is_mounted && (error as Error)?.name !== 'AbortError') {
                    console.debug('[OversightDashboard] Engine stop status unavailable:', error);
                }
            } finally {
                refreshing = false;
            }
        };
        void refresh();
        const interval = setInterval(() => { void refresh(); }, 5000);
        return () => {
            is_mounted = false;
            clearInterval(interval);
        };
    }, [is_online]);

    const [pending, set_pending] = useState<OversightEntry[]>(() => {
        const saved = localStorage.getItem('tadpole_oversight_pending');
        if (saved) {
            try { return JSON.parse(saved); } catch (err) { console.debug('[OversightDashboard] Failed to parse pending from localStorage:', err); return []; }
        }
        return [];
    });

    const [ledger, set_ledger] = useState<LedgerEntry[]>(() => {
        const saved = localStorage.getItem('tadpole_oversight_ledger');
        if (saved) {
            try { return JSON.parse(saved); } catch (err) { console.debug('[OversightDashboard] Failed to parse ledger from localStorage:', err); return []; }
        }
        return [];
    });

    const [filter, set_filter] = useState('');
    const [is_simulated, set_is_simulated] = useState(false);
    const [has_attempted_fetch, set_has_attempted_fetch] = useState(false);
    const pending_attempted_ref = useRef(false);
    const ledger_attempted_ref = useRef(false);
    const pending_in_flight_ref = useRef(false);
    const ledger_in_flight_ref = useRef(false);
    const [selected_cluster_id, set_selected_cluster_id] = useState<string>('all');
    const [confirm_dialog, set_confirm_dialog] = useState<OversightConfirmDialogState>({
        is_open: false,
        title: '',
        message: '',
        variant: 'danger',
        on_confirm: () => {},
        on_cancel: () => {},
    });

    const close_confirm_dialog = useCallback(() => {
        set_confirm_dialog((prev) => ({ ...prev, is_open: false }));
    }, []);

    // Persistence
    useEffect(() => {
        if (pending.length > 0 || has_attempted_fetch) {
            localStorage.setItem('tadpole_oversight_pending', JSON.stringify(pending));
        }
    }, [pending, has_attempted_fetch]);

    useEffect(() => {
        if (ledger.length > 0 || has_attempted_fetch) {
            localStorage.setItem('tadpole_oversight_ledger', JSON.stringify(ledger));
        }
    }, [ledger, has_attempted_fetch]);

    const is_demo_enabled = useCallback(() => {
        return typeof import.meta !== 'undefined' && (import.meta.env?.VITE_DEMO_MODE === 'true' || import.meta.env?.VITE_ENABLE_MOCK_OVERSIGHT === 'true');
    }, []);

    const fetch_pending = useCallback(async () => {
        if ((is_simulated && !is_demo_enabled()) || pending_in_flight_ref.current) return;
        pending_in_flight_ref.current = true;
        try {
            const pending_data = await system_api_service.oversight.get_pending_oversight();
            set_pending(pending_data);
            set_is_simulated(false);
            pending_attempted_ref.current = true;
            set_has_attempted_fetch(true);
        } catch (err) {
            console.debug('[OversightDashboard] Failed to fetch pending oversight from engine:', err);
            if (!pending_attempted_ref.current) {
                if (is_demo_enabled()) {
                    set_pending(MOCK_PENDING);
                    set_is_simulated(true);
                }
                pending_attempted_ref.current = true;
                set_has_attempted_fetch(true);
            }
        } finally {
            pending_in_flight_ref.current = false;
        }
    }, [is_simulated, is_demo_enabled]);

    const fetch_ledger = useCallback(async () => {
        if ((is_simulated && !is_demo_enabled()) || ledger_in_flight_ref.current) return;
        ledger_in_flight_ref.current = true;
        try {
            const ledger_data = await system_api_service.oversight.get_oversight_ledger();
            set_ledger(ledger_data);
            set_is_simulated(false);
            ledger_attempted_ref.current = true;
            set_has_attempted_fetch(true);
        } catch (err) {
            console.debug('[OversightDashboard] Failed to fetch ledger from engine:', err);
            if (!ledger_attempted_ref.current) {
                if (is_demo_enabled()) {
                    set_ledger(MOCK_LEDGER);
                    set_is_simulated(true);
                }
                ledger_attempted_ref.current = true;
                set_has_attempted_fetch(true);
            }
        } finally {
            ledger_in_flight_ref.current = false;
        }
    }, [is_simulated, is_demo_enabled]);

    useEffect(() => {
        let timer: ReturnType<typeof setTimeout> | null = null;
        if (is_simulated) {
            if ((!pending_attempted_ref.current || !ledger_attempted_ref.current) && is_demo_enabled()) {
                timer = setTimeout(() => {
                    set_pending(prev => (prev.length === 0 ? MOCK_PENDING : prev));
                    set_ledger(prev => (prev.length === 0 ? MOCK_LEDGER : prev));
                    pending_attempted_ref.current = true;
                    ledger_attempted_ref.current = true;
                    set_has_attempted_fetch(true);
                }, 0);
            }
            return () => {
                if (timer) clearTimeout(timer);
            };
        }

        // Initial load
        timer = setTimeout(() => {
            void fetch_pending();
            void fetch_ledger();
        }, 0);

        return () => {
            if (timer) clearTimeout(timer);
        };
    }, [is_simulated, fetch_pending, fetch_ledger, is_demo_enabled]);

    useEffect(() => {
        if (is_simulated) {
            if (!is_demo_enabled()) return;
            const interval = setInterval(() => {
                if (document.visibilityState === 'visible') {
                    set_pending(prev => (prev.length === 0 ? MOCK_PENDING : prev));
                    set_ledger(prev => (prev.length === 0 ? MOCK_LEDGER : prev));
                }
            }, 5000);
            return () => clearInterval(interval);
        }

        const pending_interval = setInterval(() => {
            if (document.visibilityState === 'visible') void fetch_pending();
        }, 3000); // Poll pending approvals every 3s

        const ledger_interval = setInterval(() => {
            if (document.visibilityState === 'visible') void fetch_ledger();
        }, 30000); // Poll decision history ledger every 30s

        return () => {
            clearInterval(pending_interval);
            clearInterval(ledger_interval);
        };
    }, [fetch_pending, fetch_ledger, is_simulated, is_demo_enabled]);

    const stats = useMemo(() => ({
        pending: pending.length,
        approved: ledger.filter((entry) => entry.decision === 'approved').length,
        rejected: ledger.filter((entry) => entry.decision === 'rejected').length
    }), [pending, ledger]);

    const resolve_agent_name = useCallback((id: string) => {
        const live_agents = use_agent_store.getState().agents || [];
        const live_agent = live_agents.find(a => a.id === id || a.id.split('-').pop() === id);
        return live_agent?.name || id;
    }, []);

    const handle_decide = async (id: string, decision: 'approved' | 'rejected') => {
        if (is_simulated) {
            const entry = pending.find(p => p.id === id);
            if (entry) {
                set_ledger(prev => [{ ...entry, decision, timestamp: new Date().toISOString() }, ...prev]);
                set_pending(prev => prev.filter(p => p.id !== id));
            }
            return;
        }

        try {
            await system_api_service.oversight.decide_oversight(id, decision);
            set_pending(prev => prev.filter(p => p.id !== id));
            void fetch_ledger();
        } catch (error) {
            console.error('Failed to decide oversight:', error);
            const err_msg = error instanceof Error ? error.message : String(error);
            // Emit once through event_bus (which pipes error entries into Toast_Center via useLayoutServices)
            event_bus.emit_log({
                source: 'System',
                text: `Oversight decision (${decision}) failed for ${id}: ${err_msg}`,
                severity: 'error',
            });
        }
    };

    const execute_kill_switch = useCallback(async () => {
        if (!is_online || control_pending.current) return;
        if (is_simulated) {
            set_pending([]);
            return;
        }
        try {
            control_pending.current = true;
            control_revision.current++;
            set_engine_control_pending(true);
            const result = await system_api_service.engine.kill_agents();
            set_dispatch_paused(result.dispatch_paused === true ? true : null);
            use_notification_store.getState().add_notification({
                title: 'Emergency Freeze Active',
                message: i18n.t('oversight.agents_halted'),
                severity: 'warning',
                persistent: false,
            });
        } catch {
            use_notification_store.getState().add_notification({
                title: 'Emergency Freeze Failed',
                message: i18n.t('oversight.halt_agents_failed'),
                severity: 'error',
                persistent: false,
            });
        } finally {
            control_pending.current = false;
            set_engine_control_pending(false);
        }
    }, [is_online, is_simulated]);

    const handle_kill_switch = async () => {
        if (!is_online || control_pending.current) return;
        set_confirm_dialog({
            is_open: true,
            title: i18n.t('oversight.confirm_halt_title', { defaultValue: 'Emergency Freeze All Agents' }),
            message: i18n.t('oversight.confirm_halt_agents'),
            confirm_label: i18n.t('oversight.btn_halt_agents', { defaultValue: 'Freeze Agents' }),
            variant: 'danger',
            on_confirm: () => {
                close_confirm_dialog();
                void execute_kill_switch();
            },
            on_cancel: close_confirm_dialog,
        });
    };

    const execute_resume_engine = useCallback(async () => {
        if (!is_online || control_pending.current) return;
        if (is_simulated) {
            set_dispatch_paused(false);
            return;
        }
        control_pending.current = true;
        control_revision.current++;
        set_engine_control_pending(true);
        try {
            const result = await system_api_service.engine.resume_engine();
            if (result.dispatch_paused !== false) throw new Error('Engine did not confirm resumed dispatch.');
            set_dispatch_paused(false);
            use_notification_store.getState().add_notification({
                title: 'Engine Dispatch Resumed',
                message: i18n.t('oversight.engine_resumed', { defaultValue: 'Engine dispatch resumed.' }),
                severity: 'success',
                persistent: false,
            });
        } catch {
            use_notification_store.getState().add_notification({
                title: 'Resume Failed',
                message: i18n.t('oversight.resume_engine_failed', { defaultValue: 'Failed to resume engine dispatch.' }),
                severity: 'error',
                persistent: false,
            });
        } finally {
            control_pending.current = false;
            set_engine_control_pending(false);
        }
    }, [is_online, is_simulated]);

    const handle_resume_engine = async () => {
        if (!is_online || control_pending.current) return;
        if (is_simulated) {
            set_dispatch_paused(false);
            return;
        }
        set_confirm_dialog({
            is_open: true,
            title: i18n.t('oversight.confirm_resume_title', { defaultValue: 'Resume Engine Dispatch' }),
            message: i18n.t('oversight.confirm_resume_engine', { defaultValue: 'Resume engine dispatch after the emergency stop?' }),
            confirm_label: i18n.t('oversight.btn_resume_engine', { defaultValue: 'Resume Dispatch' }),
            variant: 'warning',
            on_confirm: () => {
                close_confirm_dialog();
                void execute_resume_engine();
            },
            on_cancel: close_confirm_dialog,
        });
    };

    const execute_kill_engine = useCallback(async () => {
        try {
            await system_api_service.engine.shutdown_engine({ wait_for_termination: true });
            use_notification_store.getState().add_notification({
                title: 'Engine Shutdown Initiated',
                message: i18n.t('oversight.engine_shutting_down'),
                severity: 'warning',
                persistent: true,
            });
        } catch (e: unknown) {
            use_notification_store.getState().add_notification({
                title: 'Engine Shutdown Failed',
                message: i18n.t('oversight.kill_engine_failed', { error: e instanceof Error ? e.message : 'Unknown error' }),
                severity: 'error',
                persistent: false,
            });
        }
    }, []);

    const handle_kill_engine = async () => {
        set_confirm_dialog({
            is_open: true,
            title: i18n.t('oversight.confirm_kill_engine_title', { defaultValue: 'Shutdown Sovereign Engine' }),
            message: i18n.t('oversight.confirm_kill_engine'),
            confirm_label: i18n.t('oversight.btn_shutdown_engine', { defaultValue: 'Shutdown Engine' }),
            variant: 'danger',
            required_confirm_text: 'SHUTDOWN',
            on_confirm: () => {
                close_confirm_dialog();
                void execute_kill_engine();
            },
            on_cancel: close_confirm_dialog,
        });
    };

    const filtered_ledger = useMemo(() => {
        return ledger
            .filter(l => {
                const tool_call = l.tool_call || l;
                const matches_cluster = selected_cluster_id === 'all' || 
                    l.mission_id === selected_cluster_id ||
                    tool_call.mission_id === selected_cluster_id ||
                    tool_call.cluster_id === selected_cluster_id;
                const raw_agent_id = tool_call.agent_id || l.agent_id || '';
                const resolved_name = resolve_agent_name(raw_agent_id).toLowerCase();
                const search_lower = filter.toLowerCase();
                const matches_search =
                    raw_agent_id.toLowerCase().includes(search_lower) ||
                    resolved_name.includes(search_lower) ||
                    (tool_call.skill || l.skill || '').toLowerCase().includes(search_lower) ||
                    (tool_call.description || l.description || '').toLowerCase().includes(search_lower) ||
                    JSON.stringify(tool_call.params || l.params || {}).toLowerCase().includes(search_lower);
                return matches_cluster && matches_search;
            })
            .sort((a, b) => new Date(b.timestamp).getTime() - new Date(a.timestamp).getTime());
    }, [ledger, selected_cluster_id, filter, resolve_agent_name]);

    const filtered_pending = useMemo(() => {
        return pending.filter(p => {
            const tool_call = p.tool_call || p;
            return selected_cluster_id === 'all' || 
                p.mission_id === selected_cluster_id ||
                tool_call.mission_id === selected_cluster_id ||
                tool_call.cluster_id === selected_cluster_id;
        });
    }, [pending, selected_cluster_id]);

    return {
        pending,
        ledger,
        stats,
        filter,
        is_simulated,
        selected_cluster_id,
        is_online,
        dispatch_paused,
        engine_control_pending,
        confirm_dialog,
        set_filter,
        set_selected_cluster_id,
        set_is_simulated,
        handle_decide,
        handle_kill_switch,
        handle_kill_engine,
        handle_resume_engine,
        resolve_agent_name,
        filtered_ledger,
        filtered_pending
    };
}
