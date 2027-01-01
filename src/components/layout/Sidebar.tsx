/**
 * @docs ARCHITECTURE:Interface
 *
 * ### AI Context Alignment
 * - **Subsystem**: UI Components / Layout / Sidebar
 * - **Primary Entrypoints**: `Sidebar`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Component state and props flow adhere strictly to unidirectional UI data bindings.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import { NavLink } from 'react-router-dom';
import { LayoutDashboard, Users, Target, BookOpen, Settings, Shield, Scale, Clock, FlaskConical } from 'lucide-react';
import clsx from 'clsx';
import { Intelligence_Nav } from '../Intelligence_Nav';
import { Asset_Nav } from '../Asset_Nav';
import { Tooltip } from '../ui';
import { i18n } from '../../i18n';

interface SidebarProps {
    nav_item_class: (props: { isActive: boolean }) => string;
}

export function Sidebar({ nav_item_class }: SidebarProps) {
    const CORE_OPS_ITEMS = [
        { to: '/dashboard', icon: LayoutDashboard, label: 'sidebar.ops_nav', tooltip: 'sidebar.ops_tooltip', end: true },
        { to: '/org-chart', icon: Users, label: 'sidebar.hierarchy_nav', tooltip: 'sidebar.hierarchy_tooltip' },
        { to: '/missions', icon: Target, label: 'sidebar.missions_nav', tooltip: 'sidebar.missions_tooltip' },
        { to: '/smb-practice', icon: FlaskConical, label: 'sidebar.smb_practice_nav', tooltip: 'sidebar.smb_practice_tooltip' },
        { to: '/scheduled-jobs', icon: Clock, label: 'sidebar.scheduled_jobs_nav', tooltip: 'sidebar.scheduled_jobs_tooltip' },
        { to: '/oversight', icon: Scale, label: 'sidebar.oversight_nav', tooltip: 'sidebar.oversight_tooltip' },
        { to: '/security', icon: Shield, label: 'sidebar.security_nav', tooltip: 'sidebar.security_tooltip' }
    ];

    return (
        <aside className="w-16 lg:w-[260px] bg-[color:var(--color-background)] border-r border-[color:var(--color-border)] flex flex-col z-20 transition-all duration-300">
            <div className="p-4 lg:p-6 border-b border-[color:var(--color-border)] flex items-center gap-3 justify-center lg:justify-start">
                <Tooltip content={i18n.t('sidebar.root_tooltip')} position="right">
                    <div className="w-10 h-10 rounded-xl flex items-center justify-center overflow-hidden bg-[color:var(--color-surface)]/50 border border-[color:var(--color-border)] shrink-0 shadow-lg group cursor-pointer">
                        <img 
                            src="/assets/logo.png" 
                            alt={i18n.t('sidebar.brand_name')}
                            className="w-8 h-8 object-contain transition-transform duration-500 group-hover:scale-110"
                        />
                    </div>
                </Tooltip>
                <span className="font-bold text-lg tracking-tight hidden lg:block text-zinc-100">{i18n.t('sidebar.brand_name')}</span>
            </div>

            <nav aria-label="Primary navigation" className="flex-1 p-3 space-y-4 mt-4 overflow-y-auto custom-scrollbar">
                {/* CORE OPERATIONS */}
                <div className="space-y-1">
                    <div className="text-[11px] font-bold text-zinc-400 uppercase tracking-widest mb-2 px-2 hidden lg:block">{i18n.t('sidebar.core_ops_label')}</div>
                    {CORE_OPS_ITEMS.map((item) => (
                        <Tooltip key={item.to} content={i18n.t(item.tooltip)} position="right">
                            <NavLink to={item.to} end={item.end} aria-label={i18n.t(item.label)} className={nav_item_class}>
                                <item.icon size={18} aria-hidden="true" />
                                <span className="hidden lg:block">{i18n.t(item.label)}</span>
                            </NavLink>
                        </Tooltip>
                    ))}
                </div>

                {/* COMMUNICATION & ASSETS */}
                <Asset_Nav nav_item_class={nav_item_class} />

                {/* INTELLIGENCE LAYER */}
                <Intelligence_Nav nav_item_class={nav_item_class} />

                <div className="pt-2 border-t border-[color:var(--color-border)] mx-2"></div>

                <Tooltip content={i18n.t('sidebar.docs_tooltip')} position="right">
                    <NavLink to="/docs" aria-label={i18n.t('sidebar.docs_nav')} className={nav_item_class}>
                        <BookOpen size={18} aria-hidden="true" />
                        <span className="hidden lg:block">{i18n.t('sidebar.docs_nav')}</span>
                    </NavLink>
                </Tooltip>
            </nav>

            {/* Social Proof / Certification Badge */}
            <div className="p-4 border-t border-[color:var(--color-surface)] bg-[color:color-mix(in_srgb,var(--color-background)_80%,transparent)] backdrop-blur-sm hidden lg:block">
                <Tooltip content={i18n.t('sidebar.node_v_tooltip')} position="top">
                    <div className="flex items-center gap-2 p-3 rounded-xl bg-emerald-500/5 border border-emerald-500/10 hover:border-emerald-500/30 transition-all group cursor-default">
                        <Shield className="w-5 h-5 text-emerald-500 group-hover:animate-pulse" aria-hidden="true" />
                        <div className="flex flex-col">
                            <span className="text-[10px] font-bold text-emerald-400 uppercase tracking-widest leading-none">{i18n.t('sidebar.node_certified')}</span>
                            <span className="text-[10px] text-zinc-400 font-mono mt-1">{i18n.t('sidebar.node_version')}</span>
                        </div>
                    </div>
                </Tooltip>
            </div>

            <div className="p-4 border-t border-[color:var(--color-border)]">
                <Tooltip content={i18n.t('sidebar.settings_tooltip')} position="right">
                    <NavLink to="/settings" aria-label={i18n.t('sidebar.settings_nav')} className={({ isActive: is_active }) => clsx(
                        "flex items-center gap-3 p-2 rounded-md font-medium cursor-pointer transition-all duration-200 text-sm justify-center lg:justify-start",
                        is_active ? "bg-zinc-800 text-zinc-100 shadow-inner border border-zinc-700/50" : "text-zinc-400 hover:bg-zinc-800/50 hover:text-zinc-200"
                    )}>
                        <Settings size={18} aria-hidden="true" />
                        <span className="hidden lg:block">{i18n.t('sidebar.settings_nav')}</span>
                    </NavLink>
                </Tooltip>
            </div>
        </aside>
    );
}
