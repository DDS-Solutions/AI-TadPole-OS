/**
 * @docs ARCHITECTURE:UI-Components
 *
 * ### AI Context Alignment
 * - **Subsystem**: UI Components / Settings / Backup_Settings.test
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { Backup_Settings } from './Backup_Settings';
import type { Tadpole_Settings } from '../../stores/settings_store';
import { backup_api } from '../../services/system/backup_api';

vi.mock('../../services/system/backup_api', () => ({
    backup_api: {
        get_status: vi.fn(),
        configure: vi.fn(),
        trigger: vi.fn(),
    },
}));

const mocked_backup_api = vi.mocked(backup_api);

const baseSettings: Tadpole_Settings = {
    tadpole_os_url: 'http://127.0.0.1:8000',
    tadpole_os_api_key: 'test-admin-token',
    backup_mode: 'local',
    backup_path: 'backups/local',
    backup_enabled: true,
} as Tadpole_Settings;

describe('Backup_Settings', () => {
    beforeEach(() => {
        vi.clearAllMocks();
    });

    it('renders FAILED status badge when server reports FAILED and does not claim HEALTHY', async () => {
        mocked_backup_api.get_status.mockResolvedValueOnce({
            enabled: true,
            destination_type: 'local',
            destination_path: 'backups/local',
            has_passphrase: true,
            last_run_timestamp: 1700000000,
            last_status: 'FAILED: disk full',
            total_snapshots: 1,
            total_size_bytes: 1024 * 1024,
            retention_hours: 48,
        });

        render(
            <Backup_Settings
                settings={baseSettings}
                handle_change={vi.fn()}
                update_setting={vi.fn()}
            />
        );

        await waitFor(() => {
            expect(screen.getByText('FAILED')).toBeInTheDocument();
        });
        expect(screen.queryByText('HEALTHY')).not.toBeInTheDocument();
    });

    it('surfaces RFC 9457 detail error from /configure and aborts /trigger', async () => {
        mocked_backup_api.get_status.mockResolvedValueOnce({
            enabled: false,
            destination_type: 'local',
            destination_path: '',
            has_passphrase: false,
            last_run_timestamp: null,
            last_status: null,
            total_snapshots: 0,
            total_size_bytes: 0,
            retention_hours: 48,
        });
        mocked_backup_api.configure.mockRejectedValueOnce({
            status: 403,
            title: 'Forbidden',
            detail: 'Backup path must reside within an authorized backup directory.',
        });

        render(
            <Backup_Settings
                settings={baseSettings}
                handle_change={vi.fn()}
                update_setting={vi.fn()}
            />
        );

        const triggerBtn = await screen.findByRole('button', { name: /Backup Now/i });
        fireEvent.click(triggerBtn);

        await waitFor(() => {
            expect(
                screen.getByText(/Backup path must reside within an authorized backup directory\./)
            ).toBeInTheDocument();
        });

        // Must NOT call /trigger when /configure rejected the request
        expect(mocked_backup_api.configure).toHaveBeenCalledTimes(1);
        expect(mocked_backup_api.trigger).not.toHaveBeenCalled();
    });

    it('surfaces 403 admin requirement on initial status fetch and executes happy-path backup trigger', async () => {
        mocked_backup_api.get_status
            .mockRejectedValueOnce({
                status: 403,
                detail: 'Administrative privileges required',
            })
            .mockResolvedValueOnce({
                enabled: true,
                destination_type: 'local',
                destination_path: 'backups/local',
                has_passphrase: true,
                last_run_timestamp: 1700000000,
                last_status: 'HEALTHY',
                total_snapshots: 2,
                total_size_bytes: 2 * 1024 * 1024,
                retention_hours: 48,
            });
        mocked_backup_api.configure.mockResolvedValueOnce({
            enabled: true,
            destination_type: 'local',
            destination_path: 'backups/local',
            has_passphrase: true,
            last_run_timestamp: null,
            last_status: null,
            total_snapshots: 0,
            total_size_bytes: 0,
            retention_hours: 48,
        });
        mocked_backup_api.trigger.mockResolvedValueOnce({
            snapshot_filename: 'tadpole-snapshot-20261120.tadpole-snap.enc',
        });

        render(
            <Backup_Settings
                settings={baseSettings}
                handle_change={vi.fn()}
                update_setting={vi.fn()}
            />
        );

        await waitFor(() => {
            expect(screen.getByText('Administrative privileges required')).toBeInTheDocument();
        });

        const triggerBtn = screen.getByRole('button', { name: /Backup Now/i });
        fireEvent.click(triggerBtn);

        await waitFor(() => {
            expect(screen.getByText(/tadpole-snapshot-20261120\.tadpole-snap\.enc/)).toBeInTheDocument();
            expect(screen.getByText('HEALTHY')).toBeInTheDocument();
        });
        expect(mocked_backup_api.get_status).toHaveBeenCalledTimes(2);
        expect(mocked_backup_api.configure).toHaveBeenCalledTimes(1);
        expect(mocked_backup_api.trigger).toHaveBeenCalledTimes(1);
    });
});
