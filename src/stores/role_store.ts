/**
 * @docs ARCHITECTURE:State
 *
 * ### AI Context Alignment
 * - **Subsystem**: Frontend State Store / role_store
 * - **Primary Entrypoints**: `use_role_store`, `Role_State`, `Role_Actions`
 *
 * ### ⚠️ Invariants & Non-Negotiables
 * - `[Structural]` Store mutations maintain immutable state transitions and notify subscribers deterministically.
 *
 * ### 🔍 Debugging & Observability
 * - **Local Errors**: none
 * - **Telemetry Targets**: none declared
 */

import { create } from 'zustand';
import { persist } from 'zustand/middleware';
import { DEFAULT_ROLE_ACTIONS as INITIAL_ROLES_RAW } from '../constants/default_roles';
import { tadpole_os_service } from '../services/tadpoleos_service';
import { log_error } from '../services/system_utils';

import type { Role } from '../contracts/role/domain';


/**
 * Role_State
 * State structure for the neural role registry.
 */
export interface Role_State {
    /** Map of role IDs (slugs) to their corresponding technical definitions */
    roles: Record<string, Role>;
}

/**
 * Role_Actions
 * Operations available to modify the system-level role library.
 */
export interface Role_Actions {
    add_role: (definition: Role) => void;
    update_role: (id: string, definition: Partial<Role>) => void;
    delete_role: (id: string) => void;
    set_roles: (roles: Role[]) => void;
    fetch_blueprints: () => Promise<void>;
}

// Helper to convert old mock data to new shape during initialization
const normalize_initial_roles = (): Record<string, Role> => {
    const normalized: Record<string, Role> = {};
    Object.entries(INITIAL_ROLES_RAW).forEach(([name, raw]) => {
        const id = name.toLowerCase().replace(/\s+/g, '-');
        normalized[id] = {
            id,
            name,
            department: 'Operations',
            description: `Standard ${name} role.`,
            skills: raw.skills || [],
            workflows: raw.workflows || [],
            mcp_tools: [],
            requires_oversight: false,
            created_at: new Date().toISOString()
        };
    });
    return normalized;
};

/**
 * use_role_store
 * 
 * A reactive, persistent store for managing agent "Blueprints."
 * This store serves as the organizational governance layer, allowing users
 * to define, promote, and customize technical roles for the agent swarm.
 */
export const use_role_store = create<Role_State & Role_Actions>()(
    persist(
        (set) => ({
            roles: normalize_initial_roles(),

            add_role: (definition) => {
                set((state) => ({
                    roles: { ...state.roles, [definition.id]: definition }
                }));
            },

            update_role: (id, updates) => {
                set((state) => {
                    const existing = state.roles[id];
                    if (!existing) return state;
                    return {
                        roles: { 
                            ...state.roles, 
                            [id]: { ...existing, ...updates } 
                        }
                    };
                });
            },

            delete_role: (id) => {
                set((state) => {
                    const new_roles = { ...state.roles };
                    delete new_roles[id];
                    return { roles: new_roles };
                });
            },

            set_roles: (roles_list) => {
                const new_roles: Record<string, Role> = {};
                roles_list.forEach(r => {
                    new_roles[r.id] = r;
                });
                set({ roles: new_roles });
            },

            fetch_blueprints: async () => {
                try {
                    const blueprints = await tadpole_os_service.get_role_blueprints();
                    if (blueprints && blueprints.length > 0) {
                        set((state) => {
                            const new_roles = { ...state.roles };
                            blueprints.forEach((bp) => {
                                new_roles[bp.id] = bp;
                            });
                            return { roles: new_roles };
                        });
                    }
                } catch (err) {
                    log_error('RoleStore', 'Blueprint hydration failed', err);
                }
            }
        }),
        {
            name: 'tadpole-roles-storage-v2', // Versioned to trigger fresh hydration or use migrate
            version: 2,
            migrate: (persistedState: unknown, version: number) => {
                if (version === 1) {
                    // Migration from v1 (Record<string, {skills, workflows}>) to v2
                    const old_state = persistedState as { roles?: Record<string, { id?: string; name?: string; skills?: string[]; workflows?: string[] }> };
                    const old_roles = old_state?.roles || {};
                    const new_roles: Record<string, Role> = {};
                    
                    Object.entries(old_roles).forEach(([name, raw]: [string, { skills?: string[]; workflows?: string[] }]) => {
                        const id = name.toLowerCase().replace(/\s+/g, '-');
                        new_roles[id] = {
                            id,
                            name,
                            department: 'Operations',
                            description: `Migrated ${name} role.`,
                            skills: raw.skills || [],
                            workflows: raw.workflows || [],
                            mcp_tools: [],
                            requires_oversight: false,
                            created_at: new Date().toISOString()
                        };
                    });
                    return { roles: new_roles };
                }
                return persistedState;
            }
        }
    )
);


import { register_store_for_test_reset } from '../utils/store_registry';

register_store_for_test_reset(() => {
    use_role_store.setState(use_role_store.getInitialState(), true);
});
