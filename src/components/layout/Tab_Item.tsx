/**
 * @docs ARCHITECTURE:Interface
 *
 * ### AI Context Alignment
 * - **Subsystem**: UI Components / Layout / Tab_Item
 * - **Primary Entrypoints**: `Tab_Item`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Component state and props flow adhere strictly to unidirectional UI data bindings.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import React from 'react';
import {
    X,
    ExternalLink,
    Minimize2,
    LayoutDashboard,
} from 'lucide-react';
import clsx from 'clsx';
import { TAB_ICONS } from './tab_icons';
import { type Tab, use_tab_store } from '../../stores/tab_store';
import { Tooltip } from '../ui';
import { i18n } from '../../i18n';

interface Tab_Item_Props {
    tab: Tab;
    is_active: boolean;
}



/**
 * Tab_Item
 * Individual tab component with persistence and detachment logic.
 * Refactored for strict snake_case compliance.
 */
export const Tab_Item = React.memo(({ tab, is_active }: Tab_Item_Props) => {
    const set_active_tab = use_tab_store((s) => s.set_active_tab);
    const close_tab = use_tab_store((s) => s.close_tab);
    const toggle_tab_detachment = use_tab_store((s) => s.toggle_tab_detachment);
    
    // Dynamically resolve icon if it exists
    const Icon_Component = TAB_ICONS[tab.icon || 'LayoutDashboard'] ?? LayoutDashboard;

    const handle_close = (e: React.MouseEvent) => {
        e.stopPropagation();
        close_tab(tab.id);
    };

    const handle_detach = (e: React.MouseEvent) => {
        e.stopPropagation();
        toggle_tab_detachment(tab.id);
    };

    return (
        <div
            role="tab"
            aria-selected={is_active}
            tabIndex={0}
            onClick={() => set_active_tab(tab.id)}
            onKeyDown={(e) => {
                if (e.key === 'Enter' || e.key === ' ') {
                    e.preventDefault();
                    set_active_tab(tab.id);
                }
            }}
            className={clsx(
                "group relative flex items-center gap-2 px-4 py-2 min-w-[120px] max-w-[200px] cursor-pointer transition-all duration-200 border-r border-[color:var(--color-surface)]",
                is_active 
                    ? "bg-[color:var(--color-surface)] text-zinc-100" 
                    : "text-zinc-500 hover:bg-[color:var(--color-surface)]/40 hover:text-zinc-300"
            )}
        >
            {/* Active Indicator Bar */}
            {is_active && (
                <div className="absolute top-0 left-0 right-0 h-[2px] bg-zinc-400" />
            )}

            <div className={clsx(
                "flex-shrink-0 transition-colors",
                is_active ? "text-zinc-300" : "text-zinc-600 group-hover:text-zinc-400"
            )}>
                <Icon_Component size={14} />
            </div>

            <span className="text-xs font-medium truncate flex-1 tracking-tight">
                {tab.title}
            </span>

            <div className="flex items-center gap-0.5 opacity-0 group-hover:opacity-100 group-focus-within:opacity-100 transition-all">
                <Tooltip content={tab.is_detached ? i18n.t('layout.recall_sector') : i18n.t('layout.pop_out_sector')} position="top">
                    <button
                        onClick={handle_detach}
                        aria-label={tab.is_detached ? i18n.t('layout.recall_sector') : i18n.t('layout.pop_out_sector')}
                        className={clsx(
                            "p-0.5 rounded-md hover:bg-zinc-800 transition-all",
                            is_active ? "text-zinc-500 hover:text-zinc-200" : "text-zinc-700 hover:text-zinc-400"
                        )}
                    >
                        {tab.is_detached ? <Minimize2 size={12} /> : <ExternalLink size={12} />}
                    </button>
                </Tooltip>

                <button
                    onClick={handle_close}
                    aria-label={i18n.t('layout.close_sector')}
                    title={i18n.t('layout.close_sector')}
                    className={clsx(
                        "p-0.5 rounded-md hover:bg-zinc-800 transition-all",
                        is_active ? "text-zinc-500 hover:text-zinc-200" : "text-zinc-700 hover:text-zinc-400"
                    )}
                >
                    <X size={12} />
                </button>
            </div>
        </div>
    );
});
