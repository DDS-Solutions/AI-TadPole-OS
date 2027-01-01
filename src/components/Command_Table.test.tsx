/**
 * @docs ARCHITECTURE:UI-Components
 *
 * ### AI Context Alignment
 * - **Subsystem**: UI Components / General / Command_Table.test
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Component state and props flow adhere strictly to unidirectional UI data bindings.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import { render, screen, fireEvent } from '@testing-library/react';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import '@testing-library/jest-dom';
import { Command_Table } from './Command_Table';
import { calculate_utilization, format_cost_usd } from '../utils/command_table_utils';
import { use_agent_store } from '../stores/agent_store';
import { use_sovereign_store } from '../stores/sovereign_store';
import { useEngineStatus } from '../hooks/use_engine_status';

// Mock dependencies
vi.mock('../stores/agent_store', () => {
    const fn = Object.assign(vi.fn(), {
        getState: vi.fn(),
    });
    return {
        use_agent_store: fn,
    };
});

vi.mock('../stores/sovereign_store', () => ({
    use_sovereign_store: vi.fn(),
}));

vi.mock('../hooks/use_engine_status', () => ({
    useEngineStatus: vi.fn(),
}));

vi.mock('../i18n', () => ({
    i18n: {
        t: (key: string, options?: any) => {
            if (key === 'command.nodes_online') return `Nodes Online: ${options?.count}`;
            if (key === 'command.version') return `Version: ${options?.ver}`;
            if (key === 'command.latency') return `Latency: ${options?.val}`;
            if (key === 'common_units.ms') return 'ms';
            if (key === 'command.col_department' || key === 'command.col_sector') return 'Department';
            return options?.defaultValue || key;
        },
    }
}));

describe('Command_Table Component', () => {
    const mock_agents = [
        { id: '1', name: 'Agent Alpha', status: 'active', cost_usd: 0.05, budget_usd: 1.0, tokens_used: 1000, theme_color: '#00ff00', department: 'RECON' },
        { id: '2', name: 'Agent Beta', status: 'idle', cost_usd: 1.2, budget_usd: 1.0, tokens_used: 5000, theme_color: '#ff0000', department: 'INTEL' },
    ];

    const mock_engine = {
        latency: 0.42,
        active_agents: 2,
    };

    const mock_sovereign = {
        set_scope: vi.fn(),
        set_detached: vi.fn(),
        set_selected_agent_id: vi.fn(),
        set_target_agent: vi.fn(),
    };

    beforeEach(() => {
        vi.clearAllMocks();
        (use_agent_store as any).mockImplementation((selector?: (s: any) => any) => {
            const state = { agents: mock_agents };
            return typeof selector === 'function' ? selector(state) : state;
        });
        (use_agent_store as any).getState.mockReturnValue({ agents: mock_agents });
        (use_sovereign_store as any).mockImplementation((selector?: (s: any) => any) =>
            typeof selector === 'function' ? selector(mock_sovereign) : mock_sovereign
        );
        (useEngineStatus as any).mockReturnValue(mock_engine);
    });

    it('renders agent table with telemetry data', () => {
        render(<Command_Table />);
        
        expect(screen.getByText('Department')).toBeInTheDocument();
        expect(screen.getByText('Agent Alpha')).toBeInTheDocument();
        expect(screen.getByText('Agent Beta')).toBeInTheDocument();
        expect(screen.getByText('1,000')).toBeInTheDocument();
        expect(screen.getByText('5,000')).toBeInTheDocument();
    });

    it('displays live engine status in the footer', () => {
        render(<Command_Table />);
        
        expect(screen.getByText('Nodes Online: 2')).toBeInTheDocument();
        expect(screen.getByText('Latency: 0.42ms')).toBeInTheDocument();
        expect(screen.getByText(/Version: \d+\.\d+\.\d+/)).toBeInTheDocument();
    });

    it('calculates utilization and handles budget overflow', () => {
        render(<Command_Table />);
        
        // Agent Alpha: 0.05 / 1.0 = 5%
        expect(screen.getByText('5.0%')).toBeInTheDocument();
        
        // Agent Beta: 1.2 / 1.0 = 120%
        expect(screen.getByText('120.0%')).toBeInTheDocument();
    });

    it('triggers join_chat when clicking message button', () => {
        render(<Command_Table />);
        
        const join_buttons = screen.getAllByRole('button');
        fireEvent.click(join_buttons[0]);
        
        expect(mock_sovereign.set_selected_agent_id).toHaveBeenCalledWith('2');
        expect(mock_sovereign.set_target_agent).toHaveBeenCalledWith('Agent Beta');
        expect(mock_sovereign.set_scope).toHaveBeenCalledWith('agent');
        expect(mock_sovereign.set_detached).toHaveBeenCalledWith(false);
    });

    it('calculates utilization with zero-budget safety', () => {
        expect(calculate_utilization(0.05, 1.0)).toBe(5.0);
        expect(calculate_utilization(5.0, 0)).toBe(100);
        expect(calculate_utilization(0, 0)).toBe(0);
    });

    it('formats sub-cent costs with micro-precision', () => {
        expect(format_cost_usd(0.000025)).toBe('2.50e-5');
        expect(format_cost_usd(1.2345)).toBe('1.2345');
    });
});
