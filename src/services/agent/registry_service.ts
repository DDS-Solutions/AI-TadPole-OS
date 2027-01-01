/**
 * @docs ARCHITECTURE:Services
 *
 * ### AI Context Alignment
 * - **Subsystem**: Frontend Service Layer / registry_service
 * - **Primary Entrypoints**: `AgentRegistryService`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Asynchronous service calls normalize response envelopes and propagate typed errors.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import type { Agent, AgentPatch, AgentDto } from '../../contracts/agent';
import { api_request, map_api_error } from '../base_api_service';
import { track_operation } from '../../utils/telemetry';
import { serialize_agent_update } from '../../domain/agents/serializers';

const AGENTS_CACHE_TTL_MS = 5_000;

export class AgentRegistryService {
    private readonly api_request_fn: typeof api_request;
    private agents_cache_promise: Promise<AgentDto[]> | null = null;
    private agents_cache_expires_at = 0;

    constructor(api_request_fn: typeof api_request) {
        this.api_request_fn = api_request_fn;
    }

    public invalidate_agents_cache(): void {
        this.agents_cache_promise = null;
        this.agents_cache_expires_at = 0;
    }

    public get_agents(options: RequestInit & { force?: boolean } = {}): Promise<AgentDto[]> {
        const signal = options.signal || undefined;
        if (signal?.aborted) {
            return Promise.reject(new DOMException('The user aborted a request.', 'AbortError'));
        }

        // Cancellation belongs to each caller, not to the shared registry request.
        const promise = this.get_agents_internal(Boolean(options.force));

        if (!signal) {
            return promise;
        }

        return new Promise<AgentDto[]>((resolve, reject) => {
            const onAbort = () => {
                reject(new DOMException('The user aborted a request.', 'AbortError'));
            };

            signal.addEventListener('abort', onAbort);

            promise.then(
                (res) => {
                    signal.removeEventListener('abort', onAbort);
                    resolve(res);
                },
                (err) => {
                    signal.removeEventListener('abort', onAbort);
                    reject(err);
                }
            );
        });
    }

    private get_agents_internal(force = false): Promise<AgentDto[]> {
        if (!force && this.agents_cache_promise && Date.now() < this.agents_cache_expires_at) {
            return this.agents_cache_promise;
        }

        const request = track_operation('AgentAPI', 'Fetching agent registry...', async () => {
            try {
                type Agent_List_Envelope = { data?: AgentDto[] } | AgentDto[];
                const result = await this.api_request_fn<Agent_List_Envelope>('/v1/agents?per_page=500', {
                    method: 'GET'
                });

                if (result && typeof result === 'object' && !Array.isArray(result) && 'data' in result) {
                    return result.data ?? [];
                }

                return Array.isArray(result) ? result : [];
            } catch (err) {
                throw map_api_error(err);
            }
        });

        this.agents_cache_promise = request;
        this.agents_cache_expires_at = Date.now() + AGENTS_CACHE_TTL_MS;
        void request.then(
            () => {
                if (this.agents_cache_promise === request) {
                    this.agents_cache_expires_at = Date.now() + AGENTS_CACHE_TTL_MS;
                }
            },
            () => {
                // An invalidated request may fail after a newer request has been cached.
                if (this.agents_cache_promise === request) {
                    this.agents_cache_promise = null;
                    this.agents_cache_expires_at = 0;
                }
            }
        );
        return request;
    }

    public async update_agent(agent_id: string, patch: AgentPatch): Promise<boolean> {
        return track_operation('AgentAPI', `Updating configuration for agent: ${agent_id.toUpperCase()}`, async () => {
            try {
                const body = serialize_agent_update(patch);
                await this.api_request_fn(`/v1/agents/${encodeURIComponent(agent_id)}`, {
                    method: 'PUT',
                    body: JSON.stringify(body)
                });
                this.invalidate_agents_cache();
                return true;
            } catch (err) {
                throw map_api_error(err);
            }
        });
    }

    public async create_agent(agent: Agent): Promise<boolean> {
        try {
            const body = {
                ...serialize_agent_update(agent),
                id: agent.id,
                description: agent.description || "New Agent Node",
                status: agent.status || "idle",
                created_at: agent.created_at || new Date().toISOString(),
            };

            await this.api_request_fn('/v1/agents', {
                method: 'POST',
                body: JSON.stringify(body)
            });
            this.invalidate_agents_cache();
            return true;
        } catch (err) {
            throw map_api_error(err);
        }
    }

    public async delete_agent(agent_id: string): Promise<boolean> {
        try {
            await this.api_request_fn(`/v1/agents/${encodeURIComponent(agent_id)}`, { method: 'DELETE' });
            this.invalidate_agents_cache();
            return true;
        } catch (err) {
            throw map_api_error(err);
        }
    }

    public async pause_agent(agent_id: string): Promise<boolean> {
        try {
            await this.api_request_fn(`/v1/agents/${encodeURIComponent(agent_id)}/pause`, { method: 'POST' });
            this.invalidate_agents_cache();
            return true;
        } catch (err) {
            throw map_api_error(err);
        }
    }

    public async resume_agent(agent_id: string): Promise<boolean> {
        try {
            await this.api_request_fn(`/v1/agents/${encodeURIComponent(agent_id)}/resume`, { method: 'POST' });
            this.invalidate_agents_cache();
            return true;
        } catch (err) {
            throw map_api_error(err);
        }
    }

    public async reset_agent(agent_id: string): Promise<{ status: string; message: string }> {
        try {
            const result = await this.api_request_fn<{ status: string; message: string }>(`/v1/agents/${encodeURIComponent(agent_id)}/reset`, {
                method: 'POST'
            });
            this.invalidate_agents_cache();
            return result;
        } catch (err) {
            throw map_api_error(err);
        }
    }
}

// Metadata: [AgentRegistryService]
// Telemetry: [AgentAPI]
