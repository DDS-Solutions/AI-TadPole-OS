/**
 * @docs ARCHITECTURE:Testing
 *
 * ### AI Context Alignment
 * - **Subsystem**: UI Components / Settings / Remote_Oversight_Settings.test
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Component state and props flow adhere strictly to unidirectional UI data bindings.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { api_request } from '../../services/base_api_service';
import { Remote_Oversight_Settings } from './Remote_Oversight_Settings';

vi.mock('../../services/base_api_service', async (importOriginal) => ({
    ...await importOriginal<typeof import('../../services/base_api_service')>(),
    api_request: vi.fn()
}));

const mocked_api_request = vi.mocked(api_request);

const sample_device = {
    id: 'android-pixel-1',
    name: 'Pixel 8 Pro',
    user_name: 'Alice',
    public_key: 'ed25519:abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789',
    decision_public_key: 'ed25519:1111111111111111111111111111111111111111111111111111111111111111',
    paired_at: '1700000100',
    status: 'Authorized',
};

describe('Remote_Oversight_Settings Component', () => {
    beforeEach(() => {
        localStorage.clear();
        mocked_api_request.mockReset();
        mocked_api_request.mockImplementation((path: string, options?: RequestInit) => {
            if (path.endsWith('/v1/remote/config')) {
                if (options?.method === 'PUT') {
                    const parsed = JSON.parse(String(options.body));
                    return Promise.resolve({
                        enabled: parsed.enabled,
                        lan_ip: '10.0.0.1:8000',
                        tailscale_ip: '10.0.0.1:8000',
                        server_port: 8000,
                    } as never);
                }
                return Promise.resolve({
                    enabled: true,
                    lan_ip: '10.0.0.1:8000',
                    tailscale_ip: '10.0.0.1:8000',
                    server_port: 8000,
                } as never);
            }
            if (path.endsWith('/v1/remote/pairing-token')) {
                return Promise.resolve({
                    token: 'TP-PAIR-test-token-001',
                    expires_in_seconds: 180,
                    node_ip: '10.0.0.1:8000',
                } as never);
            }
            if (path.endsWith('/v1/remote/audit')) {
                return Promise.resolve({ entries: [] } as never);
            }
            if (path.startsWith('/v1/remote/devices/') && options?.method === 'PUT') {
                const body = JSON.parse(String(options.body));
                return Promise.resolve({
                    ...sample_device,
                    name: body.device_name,
                    user_name: body.user_name,
                } as never);
            }
            if (path.startsWith('/v1/remote/revoke/') && options?.method === 'POST') {
                return Promise.resolve({ status: 'revoked' } as never);
            }
            return Promise.resolve({ devices: [] } as never);
        });
    });

    afterEach(() => {
        vi.clearAllMocks();
    });

    it('hydrates server config endpoints and renders bridge controls', async () => {
        render(<Remote_Oversight_Settings />);

        expect(await screen.findByDisplayValue('10.0.0.1:8000')).toBeDefined();
        expect(screen.getByText(/Zero-Trust Remote Companion Bridge/i)).toBeDefined();
        expect(screen.getByText(/Active \/ Listening/i)).toBeDefined();
    });

    it('toggles bridge state via PUT /v1/remote/config and rolls back on failure', async () => {
        const user = userEvent.setup();
        render(<Remote_Oversight_Settings />);
        await screen.findByDisplayValue('10.0.0.1:8000');

        await user.click(screen.getByRole('button', { name: /Disable Bridge/i }));
        expect(await screen.findByText(/Disabled/i)).toBeDefined();
        expect(mocked_api_request).toHaveBeenCalledWith(
            '/v1/remote/config',
            expect.objectContaining({ method: 'PUT', body: JSON.stringify({ enabled: false }) })
        );

        // Now simulate server failure when re-enabling
        mocked_api_request.mockRejectedValueOnce(new Error('Disk write error'));
        await user.click(screen.getByRole('button', { name: /Enable Bridge/i }));
        expect(await screen.findByRole('alert')).toHaveTextContent(/Disk write error/i);
        expect(screen.getByText(/Disabled/i)).toBeDefined();
    });

    it('toggles pairing mode between LAN and Tailscale using discovered endpoints', async () => {
        render(<Remote_Oversight_Settings />);
        await screen.findByDisplayValue('10.0.0.1:8000');

        const tailscale_btn = screen.getByText(/Tailscale Mesh/i).closest('button');
        expect(tailscale_btn).toBeDefined();

        fireEvent.click(tailscale_btn!);
        expect(localStorage.getItem('tadpole_remote_pairing_mode')).toContain('tailscale');
        expect(await screen.findByDisplayValue('10.0.0.1:8000')).toBeDefined();
    });

    it('completes QR pairing flow including re-pairing an existing device ID', async () => {
        const user = userEvent.setup();
        let paired_timestamp = '1700000100';
        mocked_api_request.mockImplementation((path: string) => {
            if (path.endsWith('/v1/remote/config')) {
                return Promise.resolve({
                    enabled: true,
                    lan_ip: '10.0.0.1:8000',
                    tailscale_ip: '10.0.0.1:8000',
                    server_port: 8000,
                } as never);
            }
            if (path.endsWith('/v1/remote/pairing-token')) {
                return Promise.resolve({ token: 'TP-PAIR-fresh-challenge', expires_in_seconds: 180 } as never);
            }
            if (path.endsWith('/v1/remote/audit')) {
                return Promise.resolve({ entries: [] } as never);
            }
            return Promise.resolve({
                devices: [{ ...sample_device, paired_at: paired_timestamp }],
            } as never);
        });

        render(<Remote_Oversight_Settings />);
        await screen.findByText('Pixel 8 Pro');

        await user.click(screen.getByRole('button', { name: /Display Pairing QR Code/i }));
        expect(await screen.findByText(/Configure Companion Device Details/i)).toBeDefined();

        await user.click(screen.getByRole('button', { name: /Generate QR Code/i }));
        expect(await screen.findByText(/TP-PAIR-fresh-challenge/i)).toBeDefined();
        expect(screen.getByText(/Expires in/i)).toBeDefined();

        // Simulate same device ID re-pairing with a newer paired_at timestamp
        paired_timestamp = '1700000999';
        await user.click(screen.getByRole('button', { name: /Refresh Pairing Status/i }));

        await waitFor(() => {
            expect(screen.queryByText(/Scan QR Code to Complete Pairing/i)).toBeNull();
        });
    });

    it('edits and revokes a paired companion device via authoritative server endpoints', async () => {
        const user = userEvent.setup();
        mocked_api_request.mockImplementation((path: string, options?: RequestInit) => {
            if (path.endsWith('/v1/remote/config')) {
                return Promise.resolve({
                    enabled: true,
                    lan_ip: '10.0.0.1:8000',
                    tailscale_ip: '10.0.0.1:8000',
                    server_port: 8000,
                } as never);
            }
            if (path.endsWith('/v1/remote/audit')) {
                return Promise.resolve({ entries: [] } as never);
            }
            if (path.startsWith('/v1/remote/devices/') && options?.method === 'PUT') {
                const body = JSON.parse(String(options.body));
                return Promise.resolve({
                    ...sample_device,
                    name: body.device_name,
                    user_name: body.user_name,
                } as never);
            }
            if (path.startsWith('/v1/remote/revoke/') && options?.method === 'POST') {
                return Promise.resolve({ status: 'revoked' } as never);
            }
            return Promise.resolve({ devices: [sample_device] } as never);
        });

        render(<Remote_Oversight_Settings />);
        await screen.findByText('Pixel 8 Pro');
        expect(screen.getByText(/HW Biometric/i)).toBeDefined();

        // Edit device metadata
        await user.click(screen.getByRole('button', { name: /Edit Device & User Details/i }));
        const name_input = screen.getByLabelText(/Edit Device Name/i);
        await user.clear(name_input);
        await user.type(name_input, 'Pixel 9 Ops');
        await user.click(screen.getByRole('button', { name: /Save Changes/i }));
        expect(await screen.findByText('Pixel 9 Ops')).toBeDefined();

        // Revoke device
        await user.click(screen.getByRole('button', { name: /Revoke Device Access/i }));
        await waitFor(() => {
            expect(screen.queryByText('Pixel 9 Ops')).toBeNull();
        });
        expect(mocked_api_request).toHaveBeenCalledWith(
            '/v1/remote/revoke/android-pixel-1',
            expect.objectContaining({ method: 'POST' })
        );
    });

    it('renders server-backed Merkle audit entries and blocks pairing while bridge is disabled', async () => {
        const user = userEvent.setup();
        mocked_api_request.mockImplementation((path: string) => {
            if (path.endsWith('/v1/remote/config')) {
                return Promise.resolve({
                    enabled: false,
                    lan_ip: '10.0.0.1:8000',
                    tailscale_ip: '',
                    server_port: 8000,
                } as never);
            }
            if (path.endsWith('/v1/remote/audit')) {
                return Promise.resolve({
                    entries: [{
                        id: 'aud-1',
                        action: 'DEVICE_PAIRED',
                        deviceName: 'Pixel 8 Pro',
                        userName: 'Alice',
                        key: 'ed25519:abcdef0123456789abcdef0123456789',
                        timestamp: '2026-12-21T22:00:00Z',
                    }],
                } as never);
            }
            return Promise.resolve({ devices: [] } as never);
        });

        render(<Remote_Oversight_Settings />);
        expect(await screen.findByText('Pixel 8 Pro')).toBeDefined();
        expect(screen.getByText(/Disabled/i)).toBeDefined();

        await user.click(screen.getByRole('button', { name: /Display Pairing QR Code/i }));
        expect(await screen.findByRole('alert')).toHaveTextContent(/Enable the Zero-Trust Remote Companion Bridge/i);
    });
});
