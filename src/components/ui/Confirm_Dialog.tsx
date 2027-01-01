/**
 * @docs ARCHITECTURE:Interface
 *
 * ### AI Context Alignment
 * - **Subsystem**: UI Components / Ui / Confirm_Dialog
 * - **Primary Entrypoints**: `Confirm_Dialog`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Component state and props flow adhere strictly to unidirectional UI data bindings.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import React, { useCallback, useEffect, useId, useRef, useState } from 'react';
import { createPortal } from 'react-dom';
import { i18n } from '../../i18n';
import { THEME_TOKENS, Z_INDEX_MAP } from './theme_tokens';

export interface Confirm_Dialog_Props {
    is_open: boolean;
    title: string;
    message: string;
    confirm_label?: string;
    cancel_label?: string;
    variant?: 'danger' | 'warning' | 'info' | 'success';
    /** Optional phrase the operator must type before the confirm button unlocks (e.g. "SHUTDOWN"). */
    required_confirm_text?: string;
    on_confirm: () => void;
    on_cancel: () => void;
}

export const Confirm_Dialog: React.FC<Confirm_Dialog_Props> = ({
    is_open,
    title,
    message,
    confirm_label = i18n.t('common.confirm'),
    cancel_label = i18n.t('common.cancel'),
    variant = 'danger',
    required_confirm_text,
    on_confirm,
    on_cancel,
}) => {
    const dialog_ref = useRef<HTMLDivElement>(null);
    const cancel_btn_ref = useRef<HTMLButtonElement>(null);
    const confirm_btn_ref = useRef<HTMLButtonElement>(null);
    const typed_input_ref = useRef<HTMLInputElement>(null);
    const previous_active_ref = useRef<HTMLElement | null>(null);
    const [typed_value, set_typed_value] = useState('');
    const [prev_open, set_prev_open] = useState(is_open);
    if (is_open !== prev_open) {
        set_prev_open(is_open);
        if (is_open) {
            set_typed_value('');
        }
    }

    const title_id = useId();
    const message_id = useId();
    const variantStyle = THEME_TOKENS[variant] || THEME_TOKENS.info;

    const is_confirm_disabled = Boolean(
        required_confirm_text && typed_value.trim() !== required_confirm_text
    );

    const handle_key_down = useCallback(
        (e: KeyboardEvent) => {
            const modals = document.querySelectorAll('[role="dialog"], [role="alertdialog"]');
            const is_topmost = !modals.length || modals[modals.length - 1] === dialog_ref.current;
            if (!is_topmost) return;

            if (e.key === 'Escape') {
                e.preventDefault();
                on_cancel();
                return;
            }

            if (e.key === 'Enter') {
                const active = document.activeElement;
                // Never fire on_confirm if Cancel is focused or typed confirmation hasn't been satisfied.
                if (cancel_btn_ref.current && (active === cancel_btn_ref.current || cancel_btn_ref.current.contains(active))) {
                    return;
                }
                if (confirm_btn_ref.current && active === confirm_btn_ref.current) {
                    // Let native button click handle Enter without double-invoking on_confirm.
                    return;
                }
                if (!is_confirm_disabled) {
                    e.preventDefault();
                    on_confirm();
                }
                return;
            }

            if (e.key === 'Tab' && dialog_ref.current) {
                const focusableElements = Array.from(
                    dialog_ref.current.querySelectorAll<HTMLElement>(
                        'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])'
                    )
                );
                if (focusableElements.length === 0) return;
                const firstElement = focusableElements[0];
                const lastElement = focusableElements[focusableElements.length - 1];

                if (e.shiftKey) {
                    if (document.activeElement === firstElement || !dialog_ref.current.contains(document.activeElement)) {
                        lastElement.focus();
                        e.preventDefault();
                    }
                } else {
                    if (document.activeElement === lastElement || !dialog_ref.current.contains(document.activeElement)) {
                        firstElement.focus();
                        e.preventDefault();
                    }
                }
            }
        },
        [is_confirm_disabled, on_cancel, on_confirm]
    );

    useEffect(() => {
        if (!is_open) return;

        previous_active_ref.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;

        const timer = setTimeout(() => {
            if (required_confirm_text && typed_input_ref.current) {
                typed_input_ref.current.focus();
            } else if (variant === 'danger' && cancel_btn_ref.current) {
                // Default focus to Cancel for destructive confirmations to prevent accidental Enter execution.
                cancel_btn_ref.current.focus();
            } else {
                confirm_btn_ref.current?.focus();
            }
        }, 10);

        return () => {
            clearTimeout(timer);
            const prev = previous_active_ref.current;
            if (prev && typeof prev.focus === 'function' && document.contains(prev)) {
                prev.focus();
            }
        };
    }, [is_open, required_confirm_text, variant]);

    useEffect(() => {
        if (!is_open) return;
        document.addEventListener('keydown', handle_key_down);
        return () => {
            document.removeEventListener('keydown', handle_key_down);
        };
    }, [is_open, handle_key_down]);

    if (!is_open) return null;

    return createPortal(
        <div
            className="fixed inset-0 flex items-center justify-center bg-zinc-950/60 backdrop-blur-sm animate-in fade-in duration-200"
            style={{ zIndex: Z_INDEX_MAP.dialog }}
            onClick={on_cancel}
        >
            <div
                ref={dialog_ref}
                role="dialog"
                aria-modal="true"
                aria-labelledby={title_id}
                aria-describedby={message_id}
                onClick={(e) => e.stopPropagation()}
                className="sovereign-card max-w-[420px] w-[90%] shadow-2xl animate-in zoom-in-95 slide-in-from-bottom-4 duration-300"
            >
                <h3 id={title_id} className={`text-base font-bold mb-2 uppercase tracking-tight ${variantStyle.split(' ')[0]}`}>
                    {title}
                </h3>
                <p id={message_id} className="text-sm text-zinc-300 mb-5 leading-relaxed">
                    {message}
                </p>
                {required_confirm_text && (
                    <div className="mb-5">
                        <label htmlFor={`${title_id}-confirm-input`} className="block text-[11px] font-mono text-zinc-400 mb-1.5">
                            Type <span className="font-bold text-red-400">{required_confirm_text}</span> to confirm:
                        </label>
                        <input
                            id={`${title_id}-confirm-input`}
                            ref={typed_input_ref}
                            type="text"
                            value={typed_value}
                            onChange={(e) => set_typed_value(e.target.value)}
                            placeholder={required_confirm_text}
                            autoComplete="off"
                            className="w-full px-3 py-2 rounded-lg bg-zinc-950 border border-zinc-700 text-xs font-mono text-zinc-100 placeholder:text-zinc-500 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-red-500"
                        />
                    </div>
                )}
                <div className="flex gap-3 justify-end">
                    <button
                        ref={cancel_btn_ref}
                        type="button"
                        onClick={on_cancel}
                        className="px-4 py-2 bg-zinc-800 text-zinc-300 border border-zinc-700 rounded-lg text-xs font-bold uppercase tracking-wider hover:bg-zinc-700 transition-all active:scale-95 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-green-500"
                    >
                        {cancel_label}
                    </button>
                    <button
                        ref={confirm_btn_ref}
                        type="button"
                        disabled={is_confirm_disabled}
                        onClick={on_confirm}
                        className={`px-4 py-2 border rounded-lg text-xs font-bold uppercase tracking-wider transition-all active:scale-95 disabled:opacity-40 disabled:cursor-not-allowed focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-green-500 ${variantStyle}`}
                    >
                        {confirm_label}
                    </button>
                </div>
            </div>
        </div>,
        document.getElementById('portal-root') || document.body
    );
};
