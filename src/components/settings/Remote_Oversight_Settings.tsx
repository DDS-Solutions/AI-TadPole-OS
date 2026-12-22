/**
 * @docs ARCHITECTURE:UI-Components
 *
 * ### AI Context Alignment
 * - **Subsystem**: UI Components / Settings / Remote_Oversight_Settings
 * - **Primary Entrypoints**: `Remote_Oversight_Settings`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Component state and props flow adhere strictly to unidirectional UI data bindings.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import React, { useState, useCallback, useEffect, useRef } from 'react';
import { ShieldCheck, Wifi, Radio, Globe } from 'lucide-react';
import { PairedDevicesList, type CompanionDevice } from './remote/PairedDevicesList';
import { CompanionAuditLog, type CompanionAuditEntry } from './remote/CompanionAuditLog';
import { DevicePairingModal } from './remote/DevicePairingModal';
import { useLocalStorage } from '../../hooks/useLocalStorage';
import { api_request } from '../../services/base_api_service';

interface RemoteDeviceDto {
    id: string;
    name: string;
    user_name?: string;
    public_key: string;
    decision_public_key?: string;
    paired_at: string;
    status: string;
}

interface RemoteDevicesResponse {
    devices: RemoteDeviceDto[];
}

interface RemoteBridgeConfigResponse {
    enabled: boolean;
    lan_ip: string;
    tailscale_ip: string;
    server_port: number;
}

interface RemoteAuditResponse {
    entries: CompanionAuditEntry[];
}

interface PairingTokenResponse {
    token: string;
    expires_in_seconds: number;
    node_ip?: string;
}

const format_public_key = (public_key: string): string => {
    const normalized = public_key.replace(/^ed25519:/, '');
    if (normalized.length <= 12) return `ed25519:${normalized}`;
    return `ed25519:${normalized.slice(0, 6)}...${normalized.slice(-6)}`;
};

const map_remote_device = (device: RemoteDeviceDto): CompanionDevice => ({
    id: device.id,
    name: device.name,
    userName: device.user_name || '',
    pairedAt: device.paired_at,
    key: format_public_key(device.public_key),
    status: device.decision_public_key ? `${device.status || 'Authorized'} (HW Biometric)` : (device.status || 'Authorized')
});

const describe_error = (error: unknown, fallback: string): string =>
    error instanceof Error && error.message ? error.message : fallback;

const DEFAULT_FALLBACK_HOST = 'tadpole.local:8000';

export const Remote_Oversight_Settings: React.FC = () => {
    const [is_bridge_enabled, set_is_bridge_enabled] = useState<boolean>(true);
    const [is_config_loaded, set_is_config_loaded] = useState<boolean>(false);
    const [is_toggling_bridge, set_is_toggling_bridge] = useState<boolean>(false);
    // Separate explicit user overrides (localStorage) from live server-discovered endpoints (MED-3)
    const [lan_override, set_lan_override] = useLocalStorage<string>('tadpole_remote_lan_ip', '');
    const [tailscale_override, set_tailscale_override] = useLocalStorage<string>('tadpole_remote_tailscale_ip', '');
    const [discovered_lan_ip, set_discovered_lan_ip] = useState<string>(
        (import.meta.env.VITE_LAN_IP as string) || ''
    );
    const [discovered_tailscale_ip, set_discovered_tailscale_ip] = useState<string>(
        (import.meta.env.VITE_TAILSCALE_IP as string) || ''
    );
    const [pairing_mode, set_pairing_mode] = useLocalStorage<'lan' | 'tailscale'>('tadpole_remote_pairing_mode', 'lan');
    const [paired_devices, set_paired_devices] = useState<CompanionDevice[]>([]);
    const [audit_logs, set_audit_logs] = useState<CompanionAuditEntry[]>([]);
    const [error_message, set_error_message] = useState<string>('');
    const pairing_baseline = useRef<Map<string, string>>(new Map());

    const active_lan_ip = lan_override || discovered_lan_ip;
    const active_tailscale_ip = tailscale_override || discovered_tailscale_ip;

    // Pairing modal step state: 'closed' | 'config' | 'qr'
    const [pairing_modal_step, set_pairing_modal_step] = useState<'closed' | 'config' | 'qr'>('closed');
    const [pairing_token, set_pairing_token] = useState<string>('');
    const [pairing_expires_at, set_pairing_expires_at] = useState<number>(0);

    // Input state for pairing request dialog
    const [device_name_input, set_device_name_input] = useState<string>('Android Companion (Pixel 8)');
    const [user_name_input, set_user_name_input] = useState<string>('Sovereign Operator');

    // Edit device modal state
    const [editing_device, set_editing_device] = useState<CompanionDevice | null>(null);
    const [edit_name_input, set_edit_name_input] = useState<string>('');
    const [edit_user_input, set_edit_user_input] = useState<string>('');

    const qr_target_ip = pairing_mode === 'lan'
        ? (active_lan_ip || DEFAULT_FALLBACK_HOST)
        : (active_tailscale_ip || DEFAULT_FALLBACK_HOST);

    const fetch_paired_devices = useCallback(async (): Promise<CompanionDevice[]> => {
        const response = await api_request<RemoteDevicesResponse>('/v1/remote/devices');
        const devices = response.devices.map(map_remote_device);
        set_paired_devices(devices);
        return devices;
    }, []);

    const fetch_audit_logs = useCallback(async (): Promise<void> => {
        try {
            const response = await api_request<RemoteAuditResponse>('/v1/remote/audit');
            if (Array.isArray(response?.entries)) {
                set_audit_logs(response.entries.map(entry => ({
                    ...entry,
                    key: entry.key ? format_public_key(entry.key) : undefined,
                })));
            }
        } catch {
            // Non-fatal: keep existing audit view if backend audit query is unavailable
        }
    }, []);

    useEffect(() => {
        let is_active = true;
        void Promise.allSettled([
            api_request<RemoteDevicesResponse>('/v1/remote/devices'),
            api_request<RemoteBridgeConfigResponse>('/v1/remote/config'),
            api_request<RemoteAuditResponse>('/v1/remote/audit'),
        ]).then(([devices_res, config_res, audit_res]) => {
            if (!is_active) return;
            if (devices_res.status === 'fulfilled') {
                set_paired_devices(devices_res.value.devices.map(map_remote_device));
            } else {
                set_error_message(describe_error(devices_res.reason, 'Unable to load paired companion devices.'));
            }
            if (config_res.status === 'fulfilled') {
                set_is_bridge_enabled(Boolean(config_res.value.enabled));
                if (config_res.value.lan_ip) {
                    set_discovered_lan_ip(config_res.value.lan_ip);
                }
                set_discovered_tailscale_ip(config_res.value.tailscale_ip || '');
            }
            set_is_config_loaded(true);
            if (audit_res.status === 'fulfilled' && Array.isArray(audit_res.value?.entries)) {
                set_audit_logs(audit_res.value.entries.map(entry => ({
                    ...entry,
                    key: entry.key ? format_public_key(entry.key) : undefined,
                })));
            }
        });
        return () => {
            is_active = false;
        };
    }, []);

    const handle_toggle_bridge = useCallback(async () => {
        if (is_toggling_bridge) return;
        const next_enabled = !is_bridge_enabled;
        set_error_message('');
        set_is_toggling_bridge(true);
        set_is_bridge_enabled(next_enabled);
        try {
            const response = await api_request<RemoteBridgeConfigResponse>('/v1/remote/config', {
                method: 'PUT',
                body: JSON.stringify({ enabled: next_enabled }),
            });
            set_is_bridge_enabled(Boolean(response.enabled));
        } catch (error) {
            set_is_bridge_enabled(!next_enabled);
            set_error_message(describe_error(error, 'Unable to update remote bridge state on server.'));
        } finally {
            set_is_toggling_bridge(false);
        }
    }, [is_bridge_enabled, is_toggling_bridge]);

    const mint_pairing_challenge = useCallback(async (): Promise<void> => {
        const response = await api_request<PairingTokenResponse>('/v1/remote/pairing-token');
        if (!response.token.startsWith('TP-PAIR-')) {
            throw new Error('The server returned an invalid pairing challenge.');
        }
        const ttl_secs = Number(response.expires_in_seconds) > 0 ? Number(response.expires_in_seconds) : 180;
        set_pairing_token(response.token);
        set_pairing_expires_at(Date.now() + ttl_secs * 1000);
    }, []);

    const handle_open_pairing_flow = useCallback(async () => {
        if (!is_bridge_enabled) {
            set_error_message('Enable the Zero-Trust Remote Companion Bridge before pairing a new device.');
            return;
        }
        set_error_message('');
        try {
            const devices = await fetch_paired_devices();
            pairing_baseline.current = new Map(devices.map(device => [device.id, device.pairedAt]));
            set_pairing_modal_step('config');
        } catch (error) {
            set_error_message(describe_error(error, 'Unable to load paired devices before pairing.'));
        }
    }, [fetch_paired_devices, is_bridge_enabled]);

    const handle_proceed_to_qr = useCallback(async () => {
        set_error_message('');
        try {
            await mint_pairing_challenge();
            set_pairing_modal_step('qr');
        } catch (error) {
            set_error_message(describe_error(error, 'Unable to create a server pairing challenge.'));
        }
    }, [mint_pairing_challenge]);

    const handle_regenerate_pairing_token = useCallback(async () => {
        set_error_message('');
        try {
            await mint_pairing_challenge();
        } catch (error) {
            set_error_message(describe_error(error, 'Unable to regenerate pairing challenge.'));
        }
    }, [mint_pairing_challenge]);

    const find_newly_paired_device = (devices: CompanionDevice[]): CompanionDevice | undefined =>
        devices.find(device => {
            const previous_paired_at = pairing_baseline.current.get(device.id);
            return previous_paired_at === undefined || previous_paired_at !== device.pairedAt;
        });

    const handle_complete_pairing_scan = useCallback(async () => {
        set_error_message('');
        try {
            const devices = await fetch_paired_devices();
            const paired_device = find_newly_paired_device(devices);
            if (!paired_device) {
                set_error_message('No completed companion pairing was found. Scan the QR code, then refresh pairing status.');
                return;
            }
            await fetch_audit_logs();
            set_pairing_modal_step('closed');
        } catch (error) {
            set_error_message(describe_error(error, 'Unable to confirm companion pairing.'));
        }
    }, [fetch_audit_logs, fetch_paired_devices]);

    // Auto-poll paired devices while QR modal is visible so pairing closes automatically once scanned
    useEffect(() => {
        if (pairing_modal_step !== 'qr') return;
        let is_active = true;
        const interval_id = window.setInterval(() => {
            void api_request<RemoteDevicesResponse>('/v1/remote/devices')
                .then(async response => {
                    if (!is_active) return;
                    const devices = response.devices.map(map_remote_device);
                    const matched = find_newly_paired_device(devices);
                    if (matched) {
                        set_paired_devices(devices);
                        await fetch_audit_logs();
                        if (is_active) set_pairing_modal_step('closed');
                    }
                })
                .catch(() => {
                    // Ignore transient polling failures while waiting for scan
                });
        }, 2000);
        return () => {
            is_active = false;
            window.clearInterval(interval_id);
        };
    }, [fetch_audit_logs, pairing_modal_step]);

    const handle_edit_device = useCallback((device: CompanionDevice) => {
        set_editing_device(device);
        set_edit_name_input(device.name);
        set_edit_user_input(device.userName);
    }, []);

    const handle_save_edit_device = useCallback(async () => {
        if (!editing_device) return;
        const updatedName = edit_name_input.trim() || editing_device.name;
        const updatedUser = edit_user_input.trim();
        set_error_message('');
        try {
            const updated = await api_request<RemoteDeviceDto>(`/v1/remote/devices/${encodeURIComponent(editing_device.id)}`, {
                method: 'PUT',
                body: JSON.stringify({ device_name: updatedName, user_name: updatedUser })
            });
            const authoritative_device = map_remote_device(updated);
            set_paired_devices(prev =>
                prev.map(device => device.id === authoritative_device.id ? authoritative_device : device)
            );
            await fetch_audit_logs();
            set_editing_device(null);
        } catch (error) {
            set_error_message(describe_error(error, 'Unable to update the paired device.'));
        }
    }, [editing_device, edit_name_input, edit_user_input, fetch_audit_logs]);

    const handle_revoke_device = useCallback(async (id: string) => {
        const target = paired_devices.find(d => d.id === id);
        if (!target) return;
        set_error_message('');
        try {
            await api_request(`/v1/remote/revoke/${encodeURIComponent(id)}`, { method: 'POST' });
            set_paired_devices(prev => prev.filter(device => device.id !== id));
            await fetch_audit_logs();
        } catch (error) {
            set_error_message(describe_error(error, 'Unable to revoke the paired device.'));
        }
    }, [fetch_audit_logs, paired_devices]);

    return (
        <div className="space-y-6">
            <h2 className="text-sm font-bold text-zinc-500 uppercase tracking-widest flex items-center gap-2">
                <Radio className="w-4 h-4 text-emerald-400" />
                Remote Oversight & Mobile Mesh Settings
            </h2>

            {error_message && (
                <div role="alert" className="rounded-xl border border-rose-500/30 bg-rose-500/10 px-4 py-3 text-xs text-rose-300">
                    {error_message}
                </div>
            )}

            {/* Zero-Trust Remote Bridge Card */}
            <div className="bg-zinc-900/60 backdrop-blur-xl border border-white/5 rounded-2xl p-6 shadow-2xl space-y-5 relative overflow-hidden">
                <div className="absolute top-0 left-0 w-full h-px bg-gradient-to-r from-transparent via-emerald-500/30 to-transparent" />

                <div className="flex flex-col sm:flex-row sm:items-center justify-between gap-4 border-b border-zinc-800/80 pb-5">
                    <div className="flex items-center gap-3">
                        <div className="p-2 rounded-xl bg-emerald-500/10 border border-emerald-500/20 text-emerald-400">
                            <ShieldCheck className="w-5 h-5" />
                        </div>
                        <div>
                            <h3 className="text-base font-semibold text-zinc-100 tracking-tight">
                                Zero-Trust Remote Companion Bridge
                            </h3>
                            <p className="text-xs text-zinc-400 mt-0.5">
                                Enables authenticated bidirectional RPC commands and push telemetry to authorized Android/iOS companion devices.
                            </p>
                        </div>
                    </div>

                    <div className="flex items-center gap-3">
                        <span className={`inline-flex items-center gap-1.5 px-3 py-1 rounded-full text-xs font-mono border ${
                            is_bridge_enabled
                                ? 'bg-emerald-500/10 text-emerald-400 border-emerald-500/20'
                                : 'bg-zinc-800 text-zinc-400 border-zinc-700'
                        }`}>
                            <span className={`w-1.5 h-1.5 rounded-full ${is_bridge_enabled ? 'bg-emerald-400 animate-pulse' : 'bg-zinc-500'}`} />
                            {is_bridge_enabled ? 'Active / Listening' : 'Disabled'}
                        </span>
                        <button
                            disabled={!is_config_loaded || is_toggling_bridge}
                            onClick={() => void handle_toggle_bridge()}
                            className={`px-3 py-1.5 text-xs font-semibold rounded-xl border transition-all cursor-pointer disabled:opacity-50 ${
                                is_bridge_enabled
                                    ? 'bg-zinc-800 hover:bg-zinc-800 text-zinc-300 border-zinc-700'
                                    : 'bg-emerald-600 hover:bg-emerald-500 text-white border-emerald-500 shadow-lg shadow-emerald-950/40'
                            }`}
                        >
                            {is_bridge_enabled ? 'Disable Bridge' : 'Enable Bridge'}
                        </button>
                    </div>
                </div>

                {/* Network Pairing Mode & Endpoint Configuration */}
                <div className="grid grid-cols-1 md:grid-cols-2 gap-5 pt-1">
                    <div className="space-y-3">
                        <label className="block text-xs font-semibold text-zinc-400 uppercase tracking-wider">
                            Pairing Network Target
                        </label>
                        <div className="grid grid-cols-2 gap-2">
                            <button
                                onClick={() => set_pairing_mode('lan')}
                                className={`flex items-center justify-center gap-2 p-3 rounded-xl border text-xs font-semibold transition-all cursor-pointer ${
                                    pairing_mode === 'lan'
                                        ? 'bg-emerald-500/15 border-emerald-500/40 text-emerald-400 shadow-md shadow-emerald-950/20'
                                        : 'bg-zinc-950/40 border-zinc-800 text-zinc-400 hover:text-zinc-200 hover:border-zinc-700'
                                }`}
                            >
                                <Wifi className="w-4 h-4" />
                                <span>Local LAN Wi-Fi</span>
                            </button>
                            <button
                                onClick={() => set_pairing_mode('tailscale')}
                                className={`flex items-center justify-center gap-2 p-3 rounded-xl border text-xs font-semibold transition-all cursor-pointer ${
                                    pairing_mode === 'tailscale'
                                        ? 'bg-cyan-500/15 border-cyan-500/40 text-cyan-400 shadow-md shadow-cyan-950/20'
                                        : 'bg-zinc-950/40 border-zinc-800 text-zinc-400 hover:text-zinc-200 hover:border-zinc-700'
                                }`}
                            >
                                <Globe className="w-4 h-4" />
                                <span>Tailscale Mesh</span>
                            </button>
                        </div>
                    </div>

                    <div className="space-y-3">
                        <label className="block text-xs font-semibold text-zinc-400 uppercase tracking-wider">
                            Active Host Endpoint Address
                        </label>
                        <div className="relative">
                            <input
                                type="text"
                                value={pairing_mode === 'lan' ? active_lan_ip : active_tailscale_ip}
                                onChange={(e) => {
                                    if (pairing_mode === 'lan') set_lan_override(e.target.value);
                                    else set_tailscale_override(e.target.value);
                                }}
                                placeholder={pairing_mode === 'tailscale' ? 'https://node.tailnet.ts.net or 100.x.y.z:8000' : 'http://tadpole.local:8000 or 192.168.1.x:8000'}
                                className="w-full px-3.5 py-2.5 bg-zinc-950/40 border border-zinc-800 rounded-xl text-sm font-mono text-zinc-100 focus:outline-none focus:border-emerald-500/50 focus:ring-1 focus:ring-emerald-500/30 transition-all"
                            />
                        </div>
                    </div>
                </div>
            </div>

            {/* Paired Devices List Sub-Component */}
            <PairedDevicesList
                devices={paired_devices}
                onOpenPairing={handle_open_pairing_flow}
                onEditDevice={handle_edit_device}
                onRevokeDevice={handle_revoke_device}
            />

            {/* Companion Security Audit Log Sub-Component (Server Merkle-backed) */}
            <CompanionAuditLog logs={audit_logs} />

            {/* Modals Sub-Component */}
            <DevicePairingModal
                pairingStep={pairing_modal_step}
                pairingToken={pairing_token}
                pairingExpiresAt={pairing_expires_at}
                qrTargetIp={qr_target_ip}
                deviceNameInput={device_name_input}
                userNameInput={user_name_input}
                onDeviceNameChange={set_device_name_input}
                onUserNameChange={set_user_name_input}
                onClosePairing={() => set_pairing_modal_step('closed')}
                onProceedToQr={handle_proceed_to_qr}
                onBackToConfig={() => set_pairing_modal_step('config')}
                onRegenerateToken={handle_regenerate_pairing_token}
                onCompletePairing={handle_complete_pairing_scan}
                editingDevice={editing_device}
                editNameInput={edit_name_input}
                editUserInput={edit_user_input}
                onEditNameChange={set_edit_name_input}
                onEditUserChange={set_edit_user_input}
                onCloseEdit={() => set_editing_device(null)}
                onSaveEdit={handle_save_edit_device}
            />
        </div>
    );
};
