/**
 * @docs ARCHITECTURE:Interface
 *
 * ### AI Context Alignment
 * - **Subsystem**: UI Components / Layout / Ticker_Header
 * - **Primary Entrypoints**: `Ticker_Header`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Component state and props flow adhere strictly to unidirectional UI data bindings.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import React, { useState } from 'react';
import { Pause, Play } from 'lucide-react';
import { useSwarmMetrics, type SwarmMetric } from '../../hooks/use_swarm_metrics';
import { Tooltip } from '../ui';

/**
 * Ticker_Header
 * Primary telemetry scrolling ticker for the OS header.
 *
 * Features:
 * - Pure CSS marquee animation (respects prefers-reduced-motion automatically, zero framer-motion boot cost)
 * - WCAG 2.2.2 pause/play toggle and hover-pause
 * - Duplicate visual tracks marked aria-hidden so screen readers announce each metric once
 */
export const Ticker_Header: React.FC = React.memo(() => {
    const raw_metrics = useSwarmMetrics();
    const metrics = Array.isArray(raw_metrics) ? raw_metrics : [];
    const [is_paused, set_is_paused] = useState(false);

    const velocity = 50; // pixels per second (approximate)
    const calculated_duration = metrics.length > 0 ? Math.max(20, (metrics.length * 150) / velocity) : 45;

    const render_track = (hidden: boolean) => (
        <div
            aria-hidden={hidden || undefined}
            className="inline-flex items-center gap-12 whitespace-nowrap flex-nowrap pr-12 select-none h-full"
        >
            {metrics.map((m: SwarmMetric) => (
                <div key={m.label} className="inline-flex items-center gap-12 whitespace-nowrap flex-nowrap">
                    <div className="h-6 w-px bg-zinc-800/80" />
                    <Tooltip content={m.tooltip} position="bottom">
                        <div className="inline-flex items-center gap-2 cursor-help group whitespace-nowrap flex-nowrap">
                            <m.icon size={12} className={`${m.color} opacity-75 group-hover:opacity-100 transition-opacity`} />
                            <span className="text-[11px] font-bold text-zinc-400 uppercase tracking-tight whitespace-nowrap">
                                {m.label}
                            </span>
                            <span className="text-[11px] font-mono text-zinc-200 font-black tabular-nums whitespace-nowrap">
                                {m.value}
                            </span>
                        </div>
                    </Tooltip>
                </div>
            ))}
        </div>
    );

    return (
        <div className="w-full relative flex items-center overflow-hidden pointer-events-auto border-b border-[color:var(--color-border)]/80 bg-[color:var(--color-background)] h-8 shrink-0 z-20">
            {/* Edge Fading */}
            <div className="absolute inset-y-0 left-0 w-12 bg-gradient-to-r from-[color:var(--color-background)] via-[color:var(--color-background)]/90 to-transparent z-10 pointer-events-none" />
            <div className="absolute inset-y-0 right-8 w-12 bg-gradient-to-l from-[color:var(--color-background)] via-[color:var(--color-background)]/90 to-transparent z-10 pointer-events-none" />

            <div className="flex-1 overflow-hidden h-full flex items-center">
                <div
                    className="inline-flex items-center whitespace-nowrap flex-nowrap h-full animate-marquee pause-on-hover"
                    style={{
                        animationDuration: `${calculated_duration}s`,
                        animationPlayState: is_paused ? 'paused' : undefined,
                    }}
                >
                    {render_track(false)}
                    {render_track(true)}
                </div>
            </div>

            <button
                type="button"
                onClick={() => set_is_paused((prev) => !prev)}
                aria-label={is_paused ? 'Resume telemetry ticker' : 'Pause telemetry ticker'}
                aria-pressed={is_paused}
                title={is_paused ? 'Resume ticker' : 'Pause ticker'}
                className="relative z-20 h-full px-2.5 flex items-center justify-center text-zinc-400 hover:text-zinc-100 bg-[color:var(--color-background)] border-l border-[color:var(--color-border)]/60 transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-green-500"
            >
                {is_paused ? <Play size={11} /> : <Pause size={11} />}
            </button>
        </div>
    );
});
