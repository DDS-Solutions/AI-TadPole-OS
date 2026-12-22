/**
 * @docs ARCHITECTURE:UI-Services
 *
 * ### AI Context Alignment
 * - **Subsystem**: Frontend Service Layer / socket_manager
 * - **Primary Entrypoints**: `SocketManager`
 *
 * ### AI Assist Note
 * - Re-evaluate operator origin restrictions whenever infrastructure settings change.
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Asynchronous service calls normalize response envelopes and propagate typed errors.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: `[Tadpole_OS]`
 */

import { get_settings, use_settings_store } from '../../stores/settings_store';
import { WebSocketConnection } from './transport/websocket_connection';
import { ReconnectionPolicy } from './transport/reconnection_policy';
import { ConnectionMetrics } from './observability/connection_metrics';
import { LogChannel } from './channels/log_channel';
import { AgentUpdateChannel } from './channels/agent_update_channel';
import { TraceChannel } from './channels/trace_channel';
import { HealthChannel } from './channels/health_channel';
import { AudioStreamChannel } from './channels/audio_stream_channel';
import { SwarmPulseChannel } from './channels/swarm_pulse_channel';
import { HandoffChannel } from './channels/handoff_channel';
import { McpPulseChannel } from './channels/mcp_pulse_channel';
import { BaseChannel } from './channels/channel';
import type { Connection_State, State_Listener } from './types/connection_state';
import type { 
    Incoming_Socket_Message, 
    Agent_Update_Event, 
    Engine_Health_Event, 
    Handoff_Event, 
    Mcp_Pulse_Event 
} from './types/events';
import type { Swarm_Pulse } from '../../types';

interface SocketChannelPayloads {
    agentUpdates: Agent_Update_Event;
    health: Engine_Health_Event;
    handoff: Handoff_Event;
    status: Connection_State;
    pulse: Mcp_Pulse_Event;
    audio_stream: ArrayBuffer;
    swarm_pulse: Swarm_Pulse;
    raw: Record<string, unknown>;
}

function is_swarm_pulse(value: unknown): value is Swarm_Pulse {
    if (!value || typeof value !== 'object') return false;
    const pulse = value as Partial<Swarm_Pulse>;
    return typeof pulse.timestamp === 'number'
        && Array.isArray(pulse.nodes)
        && Array.isArray(pulse.edges);
}

// RawChannel matches all messages for debugging/raw logging
class RawChannel extends BaseChannel<Record<string, unknown>> {
    readonly name = 'raw';
    matches(): boolean { return true; }
    handle(message: Incoming_Socket_Message): void {
        this.emit(message as unknown as Record<string, unknown>);
    }
}

export class SocketManager {
    private connection: WebSocketConnection | null = null;
    private connection_references = 0;
    private disconnect_timeout: ReturnType<typeof setTimeout> | null = null;
    private settings_unsubscribe: (() => void) | null = null;
    private recovery_poll_timeout: ReturnType<typeof setTimeout> | null = null;
    private recovery_poll_delay = 2500;
    
    private last_url = '';
    private last_key = '';
    private last_allowed_origins = '';
    private last_allow_private_network = false;

    // Channels
    private log_channel = new LogChannel();
    private agent_update_channel = new AgentUpdateChannel();
    private trace_channel = new TraceChannel();
    private health_channel = new HealthChannel();
    private audio_stream_channel = new AudioStreamChannel();
    private swarm_pulse_channel = new SwarmPulseChannel();
    private handoff_channel = new HandoffChannel();
    private mcp_pulse_channel = new McpPulseChannel();
    private raw_channel = new RawChannel();

    private status_listeners = new Set<State_Listener>();
    private metrics = new ConnectionMetrics();

    constructor() {
        // Dynamic registration for JSON channel routing
        this.channels = [
            this.log_channel,
            this.agent_update_channel,
            this.trace_channel,
            this.health_channel,
            this.handoff_channel,
            this.mcp_pulse_channel,
            this.raw_channel
        ];
    }

    private channels: Array<{
        matches(msg: Incoming_Socket_Message): boolean;
        handle(msg: Incoming_Socket_Message): void;
        clear(): void;
    }>;

    public get_connection_state(): Connection_State {
        return this.connection ? this.connection.get_state() : 'disconnected';
    }

    public subscribe<K extends keyof SocketChannelPayloads>(
        channel: K,
        listener: (data: SocketChannelPayloads[K]) => void
    ): () => void {
        let unsubscribe_func: () => void;

        switch (channel) {
            case 'agentUpdates':
                unsubscribe_func = this.subscribe_agent_updates(listener as (update: Agent_Update_Event) => void);
                break;
            case 'health':
                unsubscribe_func = this.subscribe_health(listener as (health: Engine_Health_Event) => void);
                break;
            case 'handoff':
                unsubscribe_func = this.subscribe_handoff(listener as (handoff: Handoff_Event) => void);
                break;
            case 'status':
                unsubscribe_func = this.subscribe_status(listener as State_Listener);
                break;
            case 'pulse':
                unsubscribe_func = this.subscribe_pulse(listener as (pulse: Mcp_Pulse_Event) => void);
                break;
            case 'audio_stream':
                unsubscribe_func = this.subscribe_audio_stream(listener as (chunk: ArrayBuffer) => void);
                break;
            case 'swarm_pulse':
                unsubscribe_func = this.subscribe_swarm_pulse(listener as (pulse: Swarm_Pulse) => void);
                break;
            case 'raw':
                unsubscribe_func = this.subscribe_raw(listener as (event: Record<string, unknown>) => void);
                break;
            default:
                unsubscribe_func = () => {};
                break;
        }

        if (this.disconnect_timeout) {
            clearTimeout(this.disconnect_timeout);
            this.disconnect_timeout = null;
        }

        // Increment refcount before connect() so synchronous error transitions still start recovery polling.
        this.connection_references++;
        this.connect();

        return () => {
            unsubscribe_func();
            this.connection_references = Math.max(0, this.connection_references - 1);

            if (this.connection_references <= 0) {
                if (this.disconnect_timeout) {
                    clearTimeout(this.disconnect_timeout);
                }
                this.disconnect_timeout = setTimeout(() => {
                    this.disconnect_timeout = null;
                    if (this.connection_references <= 0) {
                        this.disconnect();
                    }
                }, 1000);
            }
        };
    }

    public subscribe_status(listener: State_Listener): () => void {
        this.status_listeners.add(listener);
        listener(this.get_connection_state());
        return () => {
            this.status_listeners.delete(listener);
        };
    }

    public subscribe_agent_updates(listener: (update: Agent_Update_Event) => void): () => void {
        return this.agent_update_channel.subscribe(listener);
    }

    public subscribe_health(listener: (health: Engine_Health_Event) => void): () => void {
        return this.health_channel.subscribe(listener);
    }

    public subscribe_handoff(listener: (handoff: Handoff_Event) => void): () => void {
        return this.handoff_channel.subscribe(listener);
    }

    public subscribe_pulse(listener: (pulse: Mcp_Pulse_Event) => void): () => void {
        return this.mcp_pulse_channel.subscribe(listener);
    }

    public subscribe_audio_stream(listener: (chunk: ArrayBuffer) => void): () => void {
        return this.audio_stream_channel.subscribe(listener);
    }

    public subscribe_swarm_pulse(listener: (pulse: Swarm_Pulse) => void): () => void {
        return this.swarm_pulse_channel.subscribe(listener);
    }

    public subscribe_raw(listener: (event: Record<string, unknown>) => void): () => void {
        return this.raw_channel.subscribe(listener);
    }

    public send_json(data: Record<string, unknown>): boolean {
        if (this.connection) {
            return this.connection.send_json(data);
        }
        return false;
    }

    public set_agent_name_cache(agents: Array<{ id: string; name: string }>): void {
        this.log_channel.set_agent_name_cache(agents);
    }

    private get_websocket_url(): string {
        const { tadpole_os_url } = get_settings();
        const raw_url = (tadpole_os_url || 'http://localhost:8000').trim();
        const sanitized_url = raw_url.replace(/\/$/, '');
        const ws_prefix = sanitized_url.startsWith('https') ? 'wss' : 'ws';
        const protocol_replaced = sanitized_url.replace(/^https?/, ws_prefix);
        return `${protocol_replaced}/v1/engine/ws`;
    }

    private get_websocket_token(): string {
        const { tadpole_os_api_key } = get_settings();
        return tadpole_os_api_key.trim();
    }

    public connect(is_reconnect = false): void {
        if (is_reconnect && !this.connection) return;

        // Lazy store subscription on first connect
        if (!this.settings_unsubscribe) {
            const initial = get_settings();
            this.last_url = initial.tadpole_os_url;
            this.last_key = initial.tadpole_os_api_key;
            this.last_allowed_origins = JSON.stringify(initial.allowed_origins || []);
            this.last_allow_private_network = Boolean(initial.allow_private_network);

            this.settings_unsubscribe = use_settings_store.subscribe((state) => {
                const { tadpole_os_url, tadpole_os_api_key, allowed_origins, allow_private_network } = state.settings;
                const origins_key = JSON.stringify(allowed_origins || []);
                const allow_private = Boolean(allow_private_network);

                if (
                    tadpole_os_url !== this.last_url
                    || tadpole_os_api_key !== this.last_key
                    || origins_key !== this.last_allowed_origins
                    || allow_private !== this.last_allow_private_network
                ) {
                    this.last_url = tadpole_os_url;
                    this.last_key = tadpole_os_api_key;
                    this.last_allowed_origins = origins_key;
                    this.last_allow_private_network = allow_private;

                    console.debug(`[Tadpole_OS] Infrastructure settings changed. Reconnecting...`);
                    this.disconnect();
                    if (this.connection_references > 0) {
                        this.connect();
                    }
                }
            });
        }

        if (!this.connection) {
            this.connection = new WebSocketConnection(
                () => this.get_websocket_url(),
                () => this.get_websocket_token(),
                new ReconnectionPolicy(),
                this.metrics,
                undefined,
                undefined,
                () => ({
                    allowed_origins: get_settings().allowed_origins,
                    allow_private_network: Boolean(get_settings().allow_private_network)
                })
            );

            this.connection.on_state_change((state) => {
                this.status_listeners.forEach(cb => cb(state));
                if (state === 'error' && this.connection_references > 0) {
                    this.start_recovery_poll();
                } else {
                    this.stop_recovery_poll();
                }
            });

            this.connection.on_message((msg) => {
                this.channels.forEach(channel => {
                    if (channel.matches(msg)) {
                        channel.handle(msg);
                    }
                });
            });

            this.connection.on_binary((type, payload) => {
                if (type === 'audio' && payload instanceof ArrayBuffer) {
                    this.audio_stream_channel.handle_binary(payload);
                } else if (type === 'pulse' && is_swarm_pulse(payload)) {
                    this.swarm_pulse_channel.handle_binary(payload);
                }
            });
        }

        this.connection.connect(is_reconnect);
    }

    private start_recovery_poll(): void {
        if (this.recovery_poll_timeout) return;
        this.schedule_recovery_poll();
    }

    private schedule_recovery_poll(): void {
        this.recovery_poll_timeout = setTimeout(() => {
            this.poll_recovery().catch((error: unknown) => {
                console.error('[Tadpole_OS] Recovery polling failed:', error);
                this.stop_recovery_poll();
            });
        }, this.recovery_poll_delay);
    }

    private async poll_recovery(): Promise<void> {
        if (this.get_connection_state() !== 'error' || this.connection_references <= 0) {
            this.stop_recovery_poll();
            return;
        }
        try {
            const { tadpole_os_service } = await import('../tadpoleos_service');
            const pending = await tadpole_os_service.get_pending_oversight();
            if (this.get_connection_state() !== 'error' || this.connection_references <= 0) {
                this.stop_recovery_poll();
                return;
            }
            if (Array.isArray(pending)) {
                for (const item of pending) {
                    if (item && item.skill === 'ask_user_question') {
                        const params = (item.params || {}) as Record<string, unknown>;
                        const question_event: Incoming_Socket_Message = {
                            type: 'agent:user_question_requested',
                            id: item.id,
                            question_id: item.id,
                            agent_id: item.agent_id || 'Agent',
                            question: (params.question || item.description || 'Pending question') as string,
                            options: (params.options || []) as string[],
                            context: (params.context || '') as string,
                            mission_id: item.mission_id
                        };
                        this.channels.forEach(channel => {
                            if (channel.matches(question_event)) {
                                channel.handle(question_event);
                            }
                        });
                    }
                }
            }
            this.recovery_poll_delay = Math.min(30000, this.recovery_poll_delay * 2);
        } catch {
            this.recovery_poll_delay = Math.min(30000, this.recovery_poll_delay * 2);
        }

        if (this.get_connection_state() === 'error' && this.connection_references > 0) {
            this.schedule_recovery_poll();
        } else {
            this.stop_recovery_poll();
        }
    }

    private stop_recovery_poll(): void {
        if (this.recovery_poll_timeout) {
            clearTimeout(this.recovery_poll_timeout);
            this.recovery_poll_timeout = null;
        }
        this.recovery_poll_delay = 2500;
    }

    public disconnect(): void {
        this.stop_recovery_poll();
        if (this.connection) {
            this.connection.disconnect();
            this.connection = null;
        }
    }

    public destroy(): void {
        this.stop_recovery_poll();
        this.disconnect();
        if (this.settings_unsubscribe) {
            this.settings_unsubscribe();
            this.settings_unsubscribe = null;
        }
        if (this.disconnect_timeout) {
            clearTimeout(this.disconnect_timeout);
            this.disconnect_timeout = null;
        }
        
        this.channels.forEach(c => c.clear());
        this.audio_stream_channel.clear();
        this.swarm_pulse_channel.clear();
        this.status_listeners.clear();
        this.metrics.reset();
        
        this.connection = null;
        this.connection_references = 0;
    }
}
