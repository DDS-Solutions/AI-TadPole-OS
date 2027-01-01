/**
 * @docs ARCHITECTURE:State
 *
 * ### AI Context Alignment
 * - **Subsystem**: Frontend State Store / trace_store
 * - **Primary Entrypoints**: `use_trace_store`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Store mutations maintain immutable state transitions and notify subscribers deterministically.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import { create } from 'zustand';
import { event_bus } from '../services/event_bus';
import type { Trace_Span, Trace_Node } from '../types';
export type { Trace_Span, Trace_Node } from '../types';

interface Trace_Store_State {
    spans: Record<string, Trace_Span>;
    active_trace_id: string | null;

    // Actions
    add_span: (span: Trace_Span) => void;
    update_span: (id: string, updates: Partial<Trace_Span>) => void;
    touch_activity: (id: string) => void;
    reap_stale_spans: (now?: number) => number;
    set_active_trace: (trace_id: string) => void;

    // Selectors
    get_trace_tree: (trace_id: string, source_spans?: Record<string, Trace_Span>) => Trace_Node[];
    clear_trace: (trace_id: string) => void;
    clear_all: () => void;
}

const MAX_SPANS = 2000;
let is_internal_emit = false;
let span_count = 0;

const prune_excess_spans = (spans: Record<string, Trace_Span>): Record<string, Trace_Span> => {
    const keys = Object.keys(spans);
    span_count = keys.length;
    if (keys.length <= MAX_SPANS) return spans;
    const now = Date.now();
    const to_remove = keys.length - MAX_SPANS;
    const pruned = { ...spans };
    let removed = 0;

    // 1. Prune completed/errored spans first
    for (const k of keys) {
        if (removed >= to_remove) break;
        const s = pruned[k];
        if (s.status === 'success' || s.status === 'error') {
            delete pruned[k];
            removed++;
        }
    }

    // 2. If still over cap, reap expired orphaned 'running' spans so memory stays strictly bounded
    if (removed < to_remove) {
        for (const k of keys) {
            if (removed >= to_remove) break;
            const s = pruned[k];
            if (!s || s.status !== 'running') continue;
            const ttl_ms = (s.timeout_seconds || 60) * 1000;
            const last_act = s.last_activity_at || s.start_time;
            if (now - last_act >= ttl_ms) {
                delete pruned[k];
                removed++;
            }
        }
    }

    // 3. Hard burst cap fallback: evict oldest remaining spans if still over MAX_SPANS
    if (removed < to_remove) {
        const remaining = Object.keys(pruned).sort(
            (a, b) => (pruned[a].start_time || 0) - (pruned[b].start_time || 0)
        );
        for (const k of remaining) {
            if (removed >= to_remove) break;
            delete pruned[k];
            removed++;
        }
    }

    span_count = Object.keys(pruned).length;
    return pruned;
};

const attributes_equal = (
    a?: Record<string, unknown>,
    b?: Record<string, unknown>
): boolean => {
    if (a === b) return true;
    if (!a || !b) return false;
    const keys_a = Object.keys(a);
    const keys_b = Object.keys(b);
    if (keys_a.length !== keys_b.length) return false;
    return keys_a.every((k) => Object.is(a[k], b[k]));
};

const has_span_changed = (prev: Trace_Span, next: Trace_Span): boolean => {
    return (
        prev.status !== next.status
        || prev.end_time !== next.end_time
        || prev.name !== next.name
        || prev.parent_id !== next.parent_id
        || prev.trace_id !== next.trace_id
        || prev.mission_id !== next.mission_id
        || prev.agent_id !== next.agent_id
        || prev.last_activity_at !== next.last_activity_at
        || prev.timeout_seconds !== next.timeout_seconds
        || prev.http_status !== next.http_status
        || prev.error !== next.error
        || prev.error_reason !== next.error_reason
        || prev['error.reason'] !== next['error.reason']
        || !attributes_equal(prev.attributes, next.attributes)
    );
};

const NOISY_TRACE_SPANS = new Set([
    'system::health',
    'security::audit_verify_n',
    'governance::list_pending',
]);

const resolve_auto_active_trace = (
    current_active: string | null,
    span: Trace_Span
): string | null => {
    if (current_active || !span.trace_id || !span.trace_id.trim()) return current_active;
    if (span.name && NOISY_TRACE_SPANS.has(span.name)) return current_active;
    if (span.agent_id === 'system' || span.mission_id === 'system') return current_active;
    if (span.name && (span.name.startsWith('system_api:') || span.name.startsWith('circuit_breaker:'))) {
        return current_active;
    }
    if (span.name === 'http_request') {
        const uri = typeof span.attributes?.uri === 'string' ? span.attributes.uri : '';
        if (uri.startsWith('/v1/engine/health') || uri.startsWith('/v1/oversight/pending')) {
            return current_active;
        }
    }
    const is_mission_or_agent = Boolean(
        span.agent_id ||
        span.mission_id ||
        (span.name && (
            span.name.startsWith('AgentExecution') ||
            span.name.startsWith('run_with_output') ||
            span.name.startsWith('ToolOrchestration') ||
            span.name.startsWith('tool_execution') ||
            span.name.startsWith('agent_gateway::')
        ))
    );
    return is_mission_or_agent ? span.trace_id : current_active;
};

/**
 * use_trace_store
 * Centralized observability store for system traces and agent execution telemetry.
 */
export const use_trace_store = create<Trace_Store_State>((set, get) => ({
    spans: {},
    active_trace_id: null,

    add_span: (span: Trace_Span): void => {
        const enriched: Trace_Span = {
            ...span,
            last_activity_at: span.last_activity_at || span.start_time || Date.now()
        };
        set((state) => {
            const is_new = !state.spans[span.id];
            if (is_new) span_count++;
            const next_spans = {
                ...state.spans,
                [span.id]: enriched
            };
            return {
                spans: span_count > MAX_SPANS ? prune_excess_spans(next_spans) : next_spans,
                active_trace_id: resolve_auto_active_trace(state.active_trace_id, enriched)
            };
        });
        is_internal_emit = true;
        try {
            event_bus.emit_trace(enriched);
        } finally {
            is_internal_emit = false;
        }
    },

    update_span: (id: string, updates: Partial<Trace_Span>): void => {
        let updated: Trace_Span | undefined;
        set((state) => {
            const existing = state.spans[id];
            if (!existing) return state;
            updated = {
                ...existing,
                ...updates,
                last_activity_at: updates.last_activity_at || Date.now()
            };
            return {
                spans: {
                    ...state.spans,
                    [id]: updated
                }
            };
        });
        if (updated) {
            is_internal_emit = true;
            try {
                event_bus.emit_trace(updated);
            } finally {
                is_internal_emit = false;
            }
        }
    },

    touch_activity: (id: string): void => {
        set((state) => {
            const existing = state.spans[id];
            if (!existing || existing.status !== 'running') return state;
            return {
                spans: {
                    ...state.spans,
                    [id]: { ...existing, last_activity_at: Date.now() }
                }
            };
        });
    },

    reap_stale_spans: (now: number = Date.now()): number => {
        let reaped_count = 0;
        const reaped_spans: Trace_Span[] = [];
        set((state) => {
            const new_spans = { ...state.spans };
            let has_mutations = false;

            Object.keys(new_spans).forEach((id) => {
                const s = new_spans[id];
                if (s.status === 'running') {
                    const ttl_ms = (s.timeout_seconds || 60) * 1000;
                    const last_act = s.last_activity_at || s.start_time;
                    if (now - last_act >= ttl_ms) {
                        new_spans[id] = {
                            ...s,
                            status: 'error',
                            end_time: now,
                            attributes: {
                                ...s.attributes,
                                error: 'SPAN_TIMEOUT_REAPED',
                                'error.reason': `Span exceeded ${s.timeout_seconds || 60}s inactivity threshold without closure`
                            }
                        };
                        has_mutations = true;
                        reaped_count += 1;
                        reaped_spans.push(new_spans[id]);
                    }
                }
            });

            return has_mutations ? { spans: new_spans } : state;
        });

        if (reaped_spans.length > 0) {
            is_internal_emit = true;
            try {
                reaped_spans.forEach(s => event_bus.emit_trace(s));
            } finally {
                is_internal_emit = false;
            }
        }
        return reaped_count;
    },

    set_active_trace: (trace_id: string): void => { set({ active_trace_id: trace_id }); },

    get_trace_tree: (trace_id: string, source_spans?: Record<string, Trace_Span>): Trace_Node[] => {
        const spans = source_spans ?? get().spans;
        const trace_spans = Object.values(spans).filter(s => s.trace_id === trace_id);

        // Build an O(1) lookup map
        const node_map: Record<string, Trace_Node> = {};
        trace_spans.forEach(s => {
            node_map[s.id] = { ...s, children: [] };
        });

        const root_nodes: Trace_Node[] = [];

        // Build the tree
        Object.values(node_map).forEach(node => {
            if (node.parent_id && node_map[node.parent_id]) {
                node_map[node.parent_id].children.push(node);
            } else {
                root_nodes.push(node);
            }
        });

        return root_nodes;
    },

    clear_trace: (trace_id: string): void => {
        set((state) => {
            const new_spans = { ...state.spans };
            Object.keys(new_spans).forEach(id => {
                if (new_spans[id].trace_id === trace_id) {
                    delete new_spans[id];
                }
            });
            span_count = Object.keys(new_spans).length;
            return {
                spans: new_spans,
                active_trace_id: state.active_trace_id === trace_id ? null : state.active_trace_id
            };
        });
    },

    clear_all: (): void => {
        span_count = 0;
        set({ spans: {}, active_trace_id: null });
    }
}));

// Initialize Hub Synchronization
event_bus.subscribe_traces?.((span: unknown) => {
    if (is_internal_emit) return;
    const trace_span = span as Trace_Span;
    if (!trace_span || !trace_span.id) return;
    const state = use_trace_store.getState();
    const existing = state.spans[trace_span.id];
    
    // Simple conflict resolution: Only update if the span is new or has changed.
    // If the incoming trace is a partial update, merge it with existing span properties.
    const merged = existing ? { ...existing, ...trace_span } : trace_span;
    if (!existing || has_span_changed(existing, merged)) {
        use_trace_store.setState((curr) => {
            if (!curr.spans[trace_span.id]) span_count++;
            const next_spans = {
                ...curr.spans,
                [trace_span.id]: merged
            };
            return {
                spans: span_count > MAX_SPANS ? prune_excess_spans(next_spans) : next_spans,
                active_trace_id: resolve_auto_active_trace(curr.active_trace_id, merged)
            };
        });
    }
});


import { register_store_for_test_reset } from '../utils/store_registry';

register_store_for_test_reset(() => {
    span_count = 0;
    use_trace_store.setState(use_trace_store.getInitialState(), true);
});
