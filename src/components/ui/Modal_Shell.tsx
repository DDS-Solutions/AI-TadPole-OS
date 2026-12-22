/**
 * @docs ARCHITECTURE:Interface
 *
 * ### AI Context Alignment
 * - **Subsystem**: UI Components / Ui / Modal_Shell
 * - **Primary Entrypoints**: `Modal_Shell`, `Modal_Shell_Props`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Accessible modal shell enforcing portal isolation, dialog ARIA semantics, Escape dismissal, Tab focus trapping, and focus restoration.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import React, { useEffect, useRef } from 'react';
import { createPortal } from 'react-dom';
import clsx from 'clsx';
import { Z_INDEX_MAP } from './theme_tokens';

export interface Modal_Shell_Props {
    is_open: boolean;
    on_close: () => void;
    aria_label?: string;
    aria_labelledby?: string;
    className?: string;
    backdrop_class_name?: string;
    close_on_backdrop?: boolean;
    children: React.ReactNode;
}

const FOCUSABLE_SELECTOR =
    'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])';

export const Modal_Shell: React.FC<Modal_Shell_Props> = ({
    is_open,
    on_close,
    aria_label,
    aria_labelledby,
    className,
    backdrop_class_name,
    close_on_backdrop = true,
    children,
}) => {
    const dialog_ref = useRef<HTMLDivElement>(null);
    const previous_active_ref = useRef<HTMLElement | null>(null);
    const on_close_ref = useRef(on_close);
    useEffect(() => {
        on_close_ref.current = on_close;
    }, [on_close]);

    useEffect(() => {
        if (!is_open) return;

        previous_active_ref.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;

        const focus_timer = setTimeout(() => {
            const container = dialog_ref.current;
            if (!container) return;
            if (!container.contains(document.activeElement)) {
                const first = container.querySelector<HTMLElement>(FOCUSABLE_SELECTOR);
                (first || container).focus();
            }
        }, 10);

        const handle_key_down = (e: KeyboardEvent) => {
            const modals = document.querySelectorAll('[role="dialog"], [role="alertdialog"]');
            const is_topmost = !modals.length || modals[modals.length - 1] === dialog_ref.current;
            if (!is_topmost) return;

            if (e.key === 'Escape') {
                e.preventDefault();
                on_close_ref.current();
                return;
            }

            if (e.key === 'Tab' && dialog_ref.current) {
                const focusables = Array.from(dialog_ref.current.querySelectorAll<HTMLElement>(FOCUSABLE_SELECTOR));
                if (focusables.length === 0) {
                    e.preventDefault();
                    return;
                }
                const first = focusables[0];
                const last = focusables[focusables.length - 1];
                if (e.shiftKey) {
                    if (document.activeElement === first || !dialog_ref.current.contains(document.activeElement)) {
                        last.focus();
                        e.preventDefault();
                    }
                } else {
                    if (document.activeElement === last || !dialog_ref.current.contains(document.activeElement)) {
                        first.focus();
                        e.preventDefault();
                    }
                }
            }
        };

        document.addEventListener('keydown', handle_key_down);

        return () => {
            clearTimeout(focus_timer);
            document.removeEventListener('keydown', handle_key_down);
            const prev = previous_active_ref.current;
            if (prev && typeof prev.focus === 'function' && document.contains(prev)) {
                prev.focus();
            }
        };
    }, [is_open]);

    if (!is_open) return null;

    return createPortal(
        <div
            className={clsx(
                'fixed inset-0 flex items-center justify-center p-4 bg-zinc-950/75 backdrop-blur-md animate-in fade-in duration-200',
                backdrop_class_name
            )}
            style={{ zIndex: Z_INDEX_MAP.dialog }}
            onClick={() => {
                if (close_on_backdrop) on_close();
            }}
        >
            <div
                ref={dialog_ref}
                role="dialog"
                aria-modal="true"
                aria-label={aria_label}
                aria-labelledby={aria_labelledby}
                tabIndex={-1}
                onClick={(e) => e.stopPropagation()}
                className={clsx('relative outline-none', className)}
            >
                {children}
            </div>
        </div>,
        document.getElementById('portal-root') || document.body
    );
};
