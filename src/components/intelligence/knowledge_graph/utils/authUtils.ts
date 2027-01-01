/**
 * @docs ARCHITECTURE:UI-Components
 *
 * ### AI Context Alignment
 * - **Subsystem**: UI Components / Intelligence / authUtils
 * - **Primary Entrypoints**: `get_session_role`, `is_user_authorized`, `redact_sensitive_info`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Component state and props flow adhere strictly to unidirectional UI data bindings.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import { get_settings } from '../../../../stores/settings_store';

export const get_session_role = (): string => {
    const settings = get_settings();
    if (settings.tadpole_os_admin_key?.trim()) return 'Admin';
    if (settings.tadpole_os_api_key?.trim()) return 'Operator';
    return 'Viewer';
};

/**
 * Checks if the user is authorized to modify memory.
 * Fails closed unless an authenticated administrative credential is active;
 * the backend authoritatively enforces `RequireAdmin` on memory mutations.
 */
export const is_user_authorized = (): boolean => {
    return get_session_role() === 'Admin';
};

/**
 * Redacts potentially sensitive system user paths or identifiers from logs/anomalies.
 */
export const redact_sensitive_info = (text: string): string => {
    if (!text) return '';
    // Redact standard Windows user profile paths
    let redacted = text.replace(/[cC]:\\Users\\[^\\]+/gi, 'C:\\Users\\<Redacted>');
    // Redact typical Linux/macOS home paths
    redacted = redacted.replace(/\/home\/[^/]+/gi, '/home/<Redacted>');
    redacted = redacted.replace(/\/Users\/[^/]+/gi, '/Users/<Redacted>');
    return redacted;
};
