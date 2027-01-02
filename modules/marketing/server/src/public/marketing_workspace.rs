//! Public surface for the production Marketing workspace backend.
//!
//! Composition constructs `PgMarketingWorkspaceBackend` with the
//! registered Holding pool and binds `MarketingWorkspacePorts` plus
//! the `MarketingWorkspaceActorResolver`, then mounts it as the
//! exact-path `GET .../marketing` router's workspace backend. The
//! unbound defaults fail closed.
pub use crate::workspace::adapters::marketing_workspace::{
    MarketingActorFacts, MarketingActorFactsFuture, MarketingActorIdentityPort,
    MarketingActorIdentityRequest, MarketingExpectedSelection, MarketingPurchaseEnvelope,
    MarketingWorkspaceActorFuture, MarketingWorkspaceActorResolver, MarketingWorkspacePorts,
    PgMarketingWorkspaceBackend, SessionMarketingActorResolver, UnboundWorkspaceActorResolver,
    UnboundWorkspacePorts, marketing_actor_from_facts, workspace,
};
