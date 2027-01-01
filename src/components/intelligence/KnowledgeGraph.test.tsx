/**
 * @docs ARCHITECTURE:UI-Components
 *
 * ### AI Context Alignment
 * - **Subsystem**: UI Components / Intelligence / KnowledgeGraph.test
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Component state and props flow adhere strictly to unidirectional UI data bindings.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import React from 'react';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { KnowledgeGraph } from './KnowledgeGraph';
import { intelligence_api_service } from '../../services/intelligence_api_service';

// Mock react-force-graph-2d
vi.mock('react-force-graph-2d', () => ({
    default: React.forwardRef(({ graphData }: any, ref: any) => {
        React.useImperativeHandle(ref, () => ({
            centerAt: vi.fn(),
            zoom: vi.fn().mockReturnValue(1),
            zoomToFit: vi.fn(),
            graphData: () => graphData,
        }));
        return (
            <div data-testid="mock-graph-canvas">
                <div data-testid="graph-nodes-count">{graphData?.nodes?.length ?? 0}</div>
            </div>
        );
    }),
}));

// Mock intelligence API service
vi.mock('../../services/intelligence_api_service', () => ({
    intelligence_api_service: {
        get_code_graph: vi.fn(),
        get_markdown_memory_graph: vi.fn(),
        get_blast_radius: vi.fn(),
        get_knowledge_peers: vi.fn(),
        get_knowledge: vi.fn().mockResolvedValue([]),
        confirm_knowledge: vi.fn().mockResolvedValue({ status: 'confirmed' }),
    },
}));

describe('KnowledgeGraph Component', () => {
    beforeEach(() => {
        vi.clearAllMocks();
        vi.mocked(intelligence_api_service.get_code_graph).mockResolvedValue({
            nodes: [
                { name: 'AppRouter', path: 'src/router.rs', kind: 'struct', signature: '', start_line: 1, end_line: 10, docstring: null, docstring_range: null },
                { name: 'AuthHandler', path: 'src/auth.rs', kind: 'function', signature: '', start_line: 1, end_line: 10, docstring: null, docstring_range: null },
            ],
            links: [
                { source: 'src/router.rs:AppRouter', target: 'src/auth.rs:AuthHandler' },
            ],
            anomalies: [],
        });
        vi.mocked(intelligence_api_service.get_markdown_memory_graph).mockResolvedValue({
            status: 'ok',
            nodes: [
                {
                    id: 'mem-1',
                    title: 'system_architecture.md',
                    path: '/repo/.agent/memory/system.md',
                    relative_path: '.agent/memory/system.md',
                },
            ],
            edges: [],
        });
    });

    it('renders the graph HUD with Symbols, Memory, and Knowledge mode buttons', async () => {
        render(<KnowledgeGraph />);

        await waitFor(() => {
            expect(screen.getByRole('button', { name: /symbols/i })).toBeDefined();
            expect(screen.getByRole('button', { name: /memory/i })).toBeDefined();
            expect(screen.getByRole('button', { name: /knowledge/i })).toBeDefined();
        });
    });

    it('switches between Symbols and Memory view modes on user interaction', async () => {
        render(<KnowledgeGraph />);

        // Click Memory mode (wait for HUD to mount after initial loading completes)
        const memoryBtn = await screen.findByRole('button', { name: /memory/i });
        fireEvent.click(memoryBtn);

        await waitFor(() => {
            expect(intelligence_api_service.get_markdown_memory_graph).toHaveBeenCalledWith(expect.any(AbortSignal));
        });
        expect(await screen.findByText(/Markdown Memory DAG/i)).toBeDefined();
        expect(await screen.findByText(/1 Documents/i)).toBeDefined();
    });

    it('switches to Knowledge mode and calls get_knowledge', async () => {
        vi.mocked(intelligence_api_service.get_knowledge).mockResolvedValue([
            {
                id: 'k-1',
                title: 'PostgreSQL Connection Pooling',
                topic: 'database/pooling',
                concept_type: 'database',
                text: 'Pool connections for efficiency.',
                cluster_id: null,
                source_node_id: null,
                source_agent_id: null,
                content_hash: 'hash-k-1',
                confidence: 0.9,
                human_confirmed: false,
                ttl: null,
                created_at: 1735689600,
                access_count: 1,
                resource_uri: null,
                description: null,
                tags: null,
            },
        ]);

        render(<KnowledgeGraph />);

        const knowledgeBtn = await screen.findByRole('button', { name: /knowledge/i });
        fireEvent.click(knowledgeBtn);

        await waitFor(() => {
            expect(intelligence_api_service.get_knowledge).toHaveBeenCalledWith(
                { limit: 200 },
                expect.any(AbortSignal),
            );
        });
        expect(await screen.findByText(/Semantic OKF Graph/i)).toBeDefined();
        expect(await screen.findByText(/1 Concepts/i)).toBeDefined();
    });

    it('clears stale nodes and renders an alert when switching modes fails', async () => {
        vi.mocked(intelligence_api_service.get_markdown_memory_graph).mockRejectedValueOnce(
            new Error('memory backend unavailable'),
        );

        render(<KnowledgeGraph />);

        const memoryBtn = await screen.findByRole('button', { name: /memory/i });
        fireEvent.click(memoryBtn);

        expect(await screen.findByRole('alert')).toBeDefined();
        expect(await screen.findByText(/0 Documents/i)).toBeDefined();

        // User can still switch modes via ViewportHUD to recover
        fireEvent.click(screen.getByRole('button', { name: /symbols/i }));
        expect(await screen.findByText(/2 Symbols/i)).toBeDefined();
        expect(screen.queryByRole('alert')).toBeNull();
    });
});
