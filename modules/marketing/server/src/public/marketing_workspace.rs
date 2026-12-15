//! Public surface for the production Marketing workspace backend.
//!
//! Composition constructs `PgMarketingWorkspaceBackend` with the
//! registered Holding pool and binds `MarketingWorkspacePorts` plus
//! the `MarketingWorkspaceActorResolver`, then mounts it as the
//! exact-path `GET .../marketing` router's workspace backend. The
//! unbound defaults fail closed.
pub use crate::adapters::marketing_workspace::{
    MarketingPurchaseEnvelope, MarketingWorkspaceActorFuture, MarketingWorkspaceActorResolver,
    MarketingWorkspacePorts, PgMarketingWorkspaceBackend, UnboundWorkspaceActorResolver,
    UnboundWorkspacePorts, workspace,
};
