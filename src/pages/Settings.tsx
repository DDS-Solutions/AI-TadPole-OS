/**
 * @docs ARCHITECTURE:UI-Pages
 *
 * ### AI Context Alignment
 * - **Subsystem**: UI Pages / Settings
 * - **Primary Entrypoints**: `Settings`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Component state and props flow adhere strictly to unidirectional UI data bindings.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import React from 'react';
import { Save } from 'lucide-react';
import { useNavigate } from 'react-router-dom';
import { use_model_store } from '../stores/model_store';
import { useSettingsManager } from '../hooks/useSettingsManager';
import { Tooltip } from '../components/ui';
import { i18n } from '../i18n';

// Modular Components
import { Connection_Settings } from '../components/settings/Connection_Settings';
import { Remote_Oversight_Settings } from '../components/settings/Remote_Oversight_Settings';
import { Appearance_Settings } from '../components/settings/Appearance_Settings';
import { Agent_Defaults_Settings } from '../components/settings/Agent_Defaults_Settings';
import { Governance_Settings } from '../components/settings/Governance_Settings';
import { Backup_Settings } from '../components/settings/Backup_Settings';
import { Architecture_Settings } from '../components/settings/Architecture_Settings';
import { Intelligence_Store_Banner } from '../components/settings/Intelligence_Store_Banner';
import { Template_Store_Banner } from '../components/settings/Template_Store_Banner';

/**
 * Settings Page
 * 
 * ### ⚙️ System Configuration
 * The central orchestration hub for environmental variables and engine tuning. 
 * Refactored to Container-Presentational pattern.
 */
export default function Settings(): React.ReactElement {
    const navigate = useNavigate();
    const models = use_model_store(state => state.models);
    const {
        settings,
        is_saved,
        is_saving,
        is_dirty,
        validation_error,
        handle_change,
        handle_numeric_change,
        update_setting,
        handle_save
    } = useSettingsManager();

    return (
        <div className="max-w-4xl mx-auto p-6 space-y-8 relative">
            {/* GEO Optimization: Structured Data & Semantic Header */}
            <script type="application/ld+json">
                {JSON.stringify({
                    "@context": "https://schema.org",
                    "@type": "SoftwareApplication",
                    "name": "Tadpole OS System Settings",
                    "description": "Global configuration and environmental tuning hub for the Tadpole OS. Manage neural preferences, API vault synchronization, and governance caps.",
                    "author": { "@type": "Organization", "name": "Sovereign Engineering" },
                    "applicationCategory": "Configuration Tool",
                    "operatingSystem": "Tadpole OS"
                })}
            </script>
            <h1 className="sr-only">Tadpole OS System Configuration & Environmental Governance</h1>

            {/* Sticky Header Actions */}
            <div className="sticky top-0 z-20 -mx-6 px-6 py-3 bg-[color:var(--color-background)]/90 backdrop-blur-md border-b border-[color:var(--color-border)]/60 flex items-center justify-between gap-3">
                <div className="text-xs font-mono text-zinc-400">
                    {is_dirty ? 'Unsaved changes pending' : is_saved ? 'All changes synced' : 'System configuration'}
                </div>
                <Tooltip content={i18n.t('settings.tooltip_save')} position="left">
                    <button
                        type="button"
                        disabled={is_saving}
                        onClick={handle_save}
                        className={`flex items-center gap-2 px-4 py-2 rounded-lg font-bold transition-all shadow-sm disabled:opacity-50 disabled:cursor-not-allowed ${is_saved ? 'bg-emerald-500 text-white' : validation_error ? 'bg-red-600 text-white' : 'bg-zinc-100 text-zinc-900 hover:bg-white'}`}
                    >
                        <Save size={16} />
                        {is_saving ? 'Saving...' : is_saved ? i18n.t('settings.saved') : validation_error ? i18n.t('settings.fix_errors') : i18n.t('settings.save_changes')}
                    </button>
                </Tooltip>
            </div>

            <Connection_Settings 
                settings={settings}
                handle_change={handle_change}
                validation_error={validation_error}
            />

            <Remote_Oversight_Settings />

            <Appearance_Settings 
                settings={settings}
                handle_change={handle_change}
            />

            <Agent_Defaults_Settings 
                settings={settings}
                models={models}
                handle_change={handle_change}
            />

            <Governance_Settings 
                settings={settings}
                handle_change={handle_change}
            />

            <Backup_Settings 
                settings={settings}
                handle_change={handle_change}
                update_setting={update_setting}
            />

            <Architecture_Settings 
                settings={settings}
                handle_numeric_change={handle_numeric_change}
            />

            <Intelligence_Store_Banner 
                on_browse={() => navigate('/infra/model-store')}
                is_scanning={false}
            />

            <Template_Store_Banner 
                on_open_store={() => navigate('/store')}
            />
        </div>
    );
}
