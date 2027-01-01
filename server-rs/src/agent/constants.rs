//! @docs ARCHITECTURE:Registry
//!
//! ### AI Context Alignment
//! - **Subsystem**: Sovereign Engine / Agent Runner / constants
//!
//! ### ⚠️ Invariants & Non-Negotiables
//! - `[Structural]` Type-safe state handling and bounded execution without unhandled panics.
//!
//! ### 🔍 Debugging & Observability
//! - **Local Errors**: none
//! - **Telemetry Targets**: none declared
//! - **Witness Tests**: none declared

pub const AGENT_CEO: &str = "1";

/// Tadpole Alpha (ID 2): consolidated COO and Swarm Mission Commander.
/// Receives directives from Agent of Nine (ID 1) and recruits specialists directly.
pub const AGENT_ALPHA: &str = "2";

/// Legacy alias pointing to Tadpole Alpha (ID 2) after 2-hop consolidation.
pub const AGENT_COO: &str = "2";
