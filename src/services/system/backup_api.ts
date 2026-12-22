/**
 * @docs ARCHITECTURE:Services
 *
 * ### AI Context Alignment
 * - **Subsystem**: Frontend Service Layer / System / backup_api
 * - **Primary Entrypoints**: `backup_api`, `BackupStatusData`, `BackupConfigurePayload`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Routes all `/v1/system/backup/*` calls through centralized `api_request` auth, origin, and error normalization.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import { api_request } from '../base_api_service';
import { get_settings } from '../../stores/settings_store';

export interface BackupStatusData {
    enabled: boolean;
    destination_type: 'local' | 'cloud_sync';
    destination_path: string;
    has_passphrase: boolean;
    last_run_timestamp: number | null;
    last_status: string | null;
    total_snapshots: number;
    total_size_bytes: number;
    retention_hours: number;
}

export interface BackupConfigurePayload {
    enabled: boolean;
    destination_type: 'local' | 'cloud_sync';
    destination_path: string;
    passphrase?: string;
}

export interface BackupTriggerResponse {
    snapshot_filename: string;
}

function admin_auth_headers(): Record<string, string> | undefined {
    const admin_key = get_settings().tadpole_os_admin_key?.trim();
    return admin_key ? { Authorization: `Bearer ${admin_key}` } : undefined;
}

export const backup_api = {
    get_status: (options?: { signal?: AbortSignal }): Promise<BackupStatusData> =>
        api_request<BackupStatusData>('/v1/system/backup/status', {
            method: 'GET',
            headers: admin_auth_headers(),
            signal: options?.signal,
        }),

    configure: (payload: BackupConfigurePayload): Promise<BackupStatusData> =>
        api_request<BackupStatusData>('/v1/system/backup/configure', {
            method: 'POST',
            headers: admin_auth_headers(),
            body: JSON.stringify(payload),
        }),

    trigger: (): Promise<BackupTriggerResponse> =>
        api_request<BackupTriggerResponse>('/v1/system/backup/trigger', {
            method: 'POST',
            headers: admin_auth_headers(),
        }),
};
