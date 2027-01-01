/**
 * @docs ARCHITECTURE:Interface
 *
 * ### AI Context Alignment
 * - **Subsystem**: UI Components / Skills / Skill_Edit_Modal
 * - **Primary Entrypoints**: `Skill_Edit_Modal`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Component state and props flow adhere strictly to unidirectional UI data bindings.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import React, { useId, useState } from 'react';
import { Code, AlertTriangle } from 'lucide-react';
import { i18n } from '../../i18n';
import type { Skill_Definition } from '../../stores/skill_store';
import { Modal_Shell } from '../ui';

interface Skill_Edit_Modal_Props {
    is_open: boolean;
    on_close: () => void;
    editing_skill: Partial<Skill_Definition>;
    set_editing_skill: (skill: Partial<Skill_Definition>) => void;
    schema_error: string | null;
    set_schema_error: (error: string | null) => void;
    skill_save_error: string | null;
    is_saving: boolean;
    on_save: () => void;
}

export const Skill_Edit_Modal: React.FC<Skill_Edit_Modal_Props> = ({
    is_open,
    on_close,
    editing_skill,
    set_editing_skill,
    schema_error,
    set_schema_error,
    skill_save_error,
    is_saving,
    on_save
}) => {
    const serialized_schema = typeof editing_skill.schema === 'string'
        ? editing_skill.schema
        : JSON.stringify(editing_skill.schema ?? {}, null, 2);
    const sync_key = `${is_open ? 'open' : 'closed'}::${editing_skill.name ?? ''}::${serialized_schema}`;
    const [prev_sync_key, set_prev_sync_key] = useState(sync_key);
    const [schema_text, set_schema_text] = useState(serialized_schema);

    if (sync_key !== prev_sync_key) {
        set_prev_sync_key(sync_key);
        if (is_open) {
            set_schema_text(serialized_schema);
        }
    }

    const title_id = useId();

    return (
        <Modal_Shell
            is_open={is_open}
            on_close={on_close}
            aria_labelledby={title_id}
            className="bg-[color:var(--color-background)] border border-[color:var(--color-border)] w-full max-w-2xl rounded-2xl shadow-2xl flex flex-col max-h-[90vh] overflow-hidden"
        >
                <div className="neural-grid opacity-10" />
                <div className="p-5 border-b border-[color:var(--color-border)] flex justify-between items-center shrink-0 relative z-10 bg-[color:color-mix(in_srgb,var(--color-background)_50%,transparent)]">
                    <h2 id={title_id} className="text-lg font-bold text-zinc-100 flex items-center gap-2">
                        <Code className="text-green-500" /> {editing_skill?.name ? i18n.t('skills.modal_edit_skill') : i18n.t('skills.modal_create_skill')}
                    </h2>
                    <button type="button" onClick={on_close} aria-label={i18n.t('common.close', { defaultValue: 'Close' })} className="text-zinc-400 hover:text-zinc-100 p-1 rounded focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-green-500">✕</button>
                </div>
                <div className="p-6 overflow-y-auto space-y-5 custom-scrollbar relative z-10 bg-[color:color-mix(in_srgb,var(--color-background)_80%,transparent)]">
                    <div>
                        <label className="block text-[10px] text-zinc-500 font-bold mb-2 uppercase tracking-[0.1em]">{i18n.t('skills.label_skill_name')}</label>
                        <input
                            type="text"
                            value={editing_skill.name || ''}
                            onChange={e => set_editing_skill({ ...editing_skill, name: e.target.value.replace(/\s+/g, '_') })}
                            className="w-full bg-[color:var(--color-surface)] border border-[color:var(--color-border)] rounded p-3 text-zinc-200 font-mono text-sm focus:border-green-500 focus:ring-1 focus:ring-green-500/50 outline-none transition-all placeholder:text-zinc-700"
                            placeholder={i18n.t('chat.placeholder_skill_name')}
                        />
                    </div>
                    <div>
                        <label className="block text-[10px] text-zinc-500 font-bold mb-2 uppercase tracking-[0.1em]">{i18n.t('skills.label_llm_desc')}</label>
                        <textarea
                            value={editing_skill.description || ''}
                            onChange={e => set_editing_skill({ ...editing_skill, description: e.target.value })}
                            className="w-full bg-[color:var(--color-surface)] border border-[color:var(--color-border)] rounded p-3 text-zinc-300 focus:border-green-500 focus:ring-1 focus:ring-green-500/50 outline-none transition-all resize-y min-h-[80px] text-sm placeholder:text-zinc-700"
                            placeholder={i18n.t('chat.placeholder_skill_desc')}
                        />
                    </div>
                    <div>
                        <label className="block text-[10px] text-zinc-500 font-bold mb-2 uppercase tracking-[0.1em]">{i18n.t('skills.label_exec_cmd')}</label>
                        <input
                            type="text"
                            value={editing_skill.execution_command || ''}
                            onChange={e => set_editing_skill({ ...editing_skill, execution_command: e.target.value })}
                            className="w-full bg-[color:var(--color-surface)] border border-[color:var(--color-border)] rounded p-3 text-emerald-400 font-mono text-sm focus:border-green-500 focus:ring-1 focus:ring-green-500/50 outline-none transition-all placeholder:text-zinc-700"
                            placeholder={i18n.t('chat.placeholder_exec_cmd')}
                        />
                        <p className="mt-1.5 text-[9px] text-zinc-600 font-mono leading-relaxed">{i18n.t('skills.hint_exec_cmd')}</p>
                    </div>
                    <div>
                        <label className="flex items-center justify-between text-[10px] text-zinc-500 font-bold mb-2 uppercase tracking-[0.1em]">
                            <span>{i18n.t('skills.label_params_schema')}</span>
                            {schema_error && <p className="mt-1 text-[10px] text-red-400 font-bold">{i18n.t('skills.error_invalid_json')}: {schema_error}</p>}
                        </label>
                        <textarea
                            value={schema_text}
                            onChange={(e) => {
                                const raw = e.target.value;
                                set_schema_text(raw);
                                try {
                                    const val = JSON.parse(raw);
                                    if (val && typeof val === 'object' && !Array.isArray(val)) {
                                        set_editing_skill({ ...editing_skill, schema: val as Record<string, unknown> });
                                        set_schema_error(null);
                                    } else {
                                        set_schema_error('Schema must be a JSON object');
                                    }
                                } catch {
                                    set_schema_error('Invalid JSON');
                                }
                            }}
                            className={`w-full bg-[color:var(--color-surface)] border rounded p-3 font-mono text-xs focus-visible:outline-none focus-visible:ring-2 transition-all resize-y min-h-[150px] custom-scrollbar ${schema_error ? 'border-red-500/50 text-red-400 focus-visible:border-red-500 focus-visible:ring-red-500/50' : 'border-[color:var(--color-border)] text-zinc-300 focus-visible:border-green-500 focus-visible:ring-green-500/50'}`}
                            spellCheck="false"
                        />
                    </div>
                </div>
                <div className="p-5 border-t border-[color:var(--color-border)] flex justify-end gap-3 shrink-0 relative z-10 bg-[color:var(--color-background)]/90 items-center">
                    {skill_save_error && <div className="text-xs text-red-400 font-mono mr-auto flex items-center gap-1"><AlertTriangle className="w-3.5 h-3.5" /> {skill_save_error}</div>}
                    <button type="button" onClick={on_close} className="px-5 py-2 text-xs font-bold text-zinc-400 hover:text-zinc-100 transition-colors">{i18n.t('skills.btn_cancel')}</button>
                    <button type="button" onClick={on_save} disabled={is_saving || !!schema_error || !editing_skill.name || !editing_skill.execution_command} className="bg-green-600 hover:bg-green-500 text-white px-6 py-2 rounded-lg text-xs font-bold transition-colors shadow-lg shadow-green-500/20 disabled:opacity-50">{is_saving ? i18n.t('skills.btn_saving') : i18n.t('skills.btn_save_skill')}</button>
                </div>
        </Modal_Shell>
    );
};
