/**
 * @docs ARCHITECTURE:TestSuites
 *
 * ### AI Context Alignment
 * - **Subsystem**: Frontend React Hooks / use_chat_window.test
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` React hook lifecycle adheres to Rules of Hooks without conditional execution branches.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import { describe, it, expect, vi, beforeEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import { useChatWindow } from './use_chat_window';
import { use_sovereign_store } from '../stores/sovereign_store';

// Mock stores
vi.mock('../stores/sovereign_store', () => ({
    use_sovereign_store: vi.fn(),
}));

describe('useChatWindow', () => {
    const mock_set_detached = vi.fn();
    
    beforeEach(() => {
        vi.clearAllMocks();
        (use_sovereign_store as any).mockImplementation((selector?: (s: any) => any) => {
            const state = {
                is_detached: false,
                set_detached: mock_set_detached,
            };
            return typeof selector === 'function' ? selector(state) : state;
        });

        // Mock window dimensions
        Object.defineProperty(window, 'innerHeight', { writable: true, configurable: true, value: 1000 });
        Object.defineProperty(window, 'innerWidth', { writable: true, configurable: true, value: 1920 });
    });

    it('should initialize with default states', () => {
        const { result } = renderHook(() => useChatWindow());
        
        expect(result.current.is_minimized).toBe(false);
        expect(result.current.x_open.get()).toBe(0);
        expect(result.current.y_open.get()).toBe(0);
    });

    it('should toggle detachment via sovereign store', () => {
        const { result } = renderHook(() => useChatWindow());
        
        act(() => {
            result.current.toggle_detach();
        });

        expect(mock_set_detached).toHaveBeenCalledWith(true);
    });

    it('should perform minimize transform and reset open positions', () => {
        const { result } = renderHook(() => useChatWindow());
        
        // Move window first
        result.current.x_open.set(-100);
        result.current.y_open.set(-100);

        act(() => {
            result.current.perform_minimize_transform();
        });

        expect(result.current.is_minimized).toBe(true);
        // Position on minimize depends on the logic in the hook (viewport-relative)
        expect(result.current.x_min.get()).not.toBe(0);
    });

    it('should reset minimized state when maximizing', () => {
        const { result } = renderHook(() => useChatWindow());
        
        act(() => {
            result.current.perform_minimize_transform();
        });
        expect(result.current.is_minimized).toBe(true);

        act(() => {
            result.current.perform_maximize_transform();
        });
        expect(result.current.is_minimized).toBe(false);
    });

    it('should log telemetry on transform actions', () => {
        const console_spy = vi.spyOn(console, 'debug');
        const { result } = renderHook(() => useChatWindow());

        act(() => {
            result.current.perform_minimize_transform();
        });

        expect(console_spy).toHaveBeenCalledWith(expect.stringContaining('[useChatWindow] Initiating minimize transform'));
    });

    it('should clamp positions on window resize event', async () => {
        vi.useFakeTimers();
        const { result } = renderHook(() => useChatWindow());

        result.current.x_open.set(-5000);
        result.current.y_open.set(-5000);

        act(() => {
            window.dispatchEvent(new Event('resize'));
        });

        act(() => {
            vi.advanceTimersByTime(160);
        });

        expect(result.current.x_open.get()).toBeGreaterThan(-5000);
        expect(result.current.y_open.get()).toBeGreaterThan(-5000);

        vi.useRealTimers();
    });

    it('should clamp bounds directly when clamp_open_bounds is called', () => {
        const { result } = renderHook(() => useChatWindow());

        result.current.x_open.set(-9999);
        result.current.y_open.set(-9999);

        act(() => {
            result.current.clamp_open_bounds();
        });

        // Window height = 1000, width = 1920
        // CHAT_PANEL_HEIGHT = 600, PADDING = 48 -> max_neg_y_open = -(1000 - 600 - 48) = -352
        expect(result.current.y_open.get()).toBe(-352);
        // Positive overflow should clamp to 0
        result.current.y_open.set(100);
        act(() => {
            result.current.clamp_open_bounds();
        });
        expect(result.current.y_open.get()).toBe(0);
    });

    it('should clamp bounds directly when clamp_min_bounds is called', () => {
        const { result } = renderHook(() => useChatWindow());

        result.current.x_min.set(-9999);
        result.current.y_min.set(-9999);

        act(() => {
            result.current.clamp_min_bounds();
        });

        // BUTTON_HEIGHT = 48, PADDING = 48 -> max_neg_y_min = -(1000 - 48 - 48) = -904
        expect(result.current.y_min.get()).toBe(-904);
        result.current.y_min.set(50);
        act(() => {
            result.current.clamp_min_bounds();
        });
        expect(result.current.y_min.get()).toBe(0);
    });
});
