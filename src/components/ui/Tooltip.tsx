/**
 * @docs ARCHITECTURE:Interface
 *
 * ### AI Context Alignment
 * - **Subsystem**: UI Components / Ui / Tooltip
 * - **Primary Entrypoints**: `Tooltip`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Component state and props flow adhere strictly to unidirectional UI data bindings.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import React, { useState, useRef, useEffect, useId, useCallback } from 'react';
import { createPortal } from 'react-dom';
import clsx from 'clsx';
import { Z_INDEX_MAP } from './theme_tokens';
import { useViewportPosition } from '../../hooks/use_viewport_position';

interface Tooltip_Props {
    content: string | React.ReactNode;
    children: React.ReactNode;
    position?: 'top' | 'bottom' | 'left' | 'right';
    delay?: number;
    class_name?: string;
    popup_class_name?: string;
}

/**
 * Tooltip
 * Accessible glassmorphic tooltip with hover + keyboard focus support, Escape dismissal,
 * viewport edge detection, portal rendering, and zero framer-motion bundle weight.
 */
export const Tooltip: React.FC<Tooltip_Props> = ({
    content,
    children,
    position = 'top',
    delay = 300,
    class_name,
    popup_class_name
}) => {
    const [is_visible, set_is_visible] = useState(false);
    const trigger_ref = useRef<HTMLDivElement>(null);
    const tooltip_ref = useRef<HTMLDivElement>(null);
    const timeout_ref = useRef<ReturnType<typeof setTimeout> | null>(null);
    const tooltip_id = useId();

    const { coords, actual_position, update_position } = useViewportPosition({
        trigger_ref,
        content_ref: tooltip_ref,
        position,
        is_visible,
        offset: 8,
        padding: 8
    });

    const hide_tooltip = useCallback(() => {
        if (timeout_ref.current) {
            clearTimeout(timeout_ref.current);
            timeout_ref.current = null;
        }
        set_is_visible(false);
    }, []);

    // Clean up pending delay timer on unmount
    useEffect(() => {
        return () => {
            if (timeout_ref.current) {
                clearTimeout(timeout_ref.current);
                timeout_ref.current = null;
            }
        };
    }, []);

    // Re-calculate position on resize; hide on scroll or Escape (WCAG 1.4.13)
    useEffect(() => {
        if (!is_visible) return;
        const handle_scroll = () => set_is_visible(false);
        const handle_key = (e: KeyboardEvent) => {
            if (e.key === 'Escape') set_is_visible(false);
        };

        window.addEventListener('scroll', handle_scroll, true);
        window.addEventListener('resize', update_position);
        window.addEventListener('keydown', handle_key);
        return () => {
            window.removeEventListener('scroll', handle_scroll, true);
            window.removeEventListener('resize', update_position);
            window.removeEventListener('keydown', handle_key);
        };
    }, [is_visible, update_position]);

    const show_with_delay = () => {
        if (timeout_ref.current) clearTimeout(timeout_ref.current);
        timeout_ref.current = setTimeout(() => {
            update_position();
            set_is_visible(true);
        }, delay);
    };

    const show_immediately = () => {
        if (timeout_ref.current) {
            clearTimeout(timeout_ref.current);
            timeout_ref.current = null;
        }
        update_position();
        set_is_visible(true);
    };

    return (
        <div
            ref={trigger_ref}
            className={clsx("inline-block", class_name)}
            aria-describedby={is_visible ? tooltip_id : undefined}
            onMouseEnter={show_with_delay}
            onMouseLeave={hide_tooltip}
            onFocus={show_immediately}
            onBlur={hide_tooltip}
        >
            {children}
            {is_visible && createPortal(
                <div
                    id={tooltip_id}
                    ref={tooltip_ref}
                    role="tooltip"
                    style={{
                        position: 'fixed',
                        left: coords.x,
                        top: coords.y,
                        transform: actual_position === 'top' ? 'translate(-50%, -100%)' :
                            actual_position === 'bottom' ? 'translate(-50%, 0)' :
                                actual_position === 'left' ? 'translate(-100%, -50%)' :
                                    'translate(0, -50%)',
                        zIndex: Z_INDEX_MAP.tooltip,
                        pointerEvents: 'none',
                    }}
                    className={clsx(
                        "px-2.5 py-1.5 bg-[color:var(--color-surface)]/95 backdrop-blur-md border border-zinc-500/20 rounded-lg text-[11px] font-bold text-zinc-100 shadow-2xl w-max max-w-xs break-words animate-in fade-in duration-150",
                        typeof content === 'string' && content.length <= 40 && !content.includes('\n')
                            ? "whitespace-nowrap uppercase tracking-widest"
                            : "whitespace-normal normal-case tracking-normal leading-snug",
                        popup_class_name
                    )}
                >
                    <div className="relative z-10">
                        {content}
                    </div>
                    <div className="absolute inset-0 bg-green-500/5 blur-md rounded-lg -z-10" />
                </div>,
                document.getElementById('portal-root') || document.body
            )}
        </div>
    );
};
