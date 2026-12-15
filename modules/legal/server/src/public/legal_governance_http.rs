//! Native Legal governance HTTP contract.
//!
//! Owner-local transport for the governance command family (intake forms,
//! intake application, signing authorities). Composition mounts the router,
//! resolves the normal Account session to `LegalAuxiliaryActor`, and calls
//! `execute_governance` on the serializable Holding transaction unit.
pub use crate::adapters::legal_http_governance::{
    GOVERNANCE_BODY_LIMIT, LegalGovernanceActorFuture, LegalGovernanceCommandReply,
    LegalGovernanceHttpBackend, LegalGovernanceHttpCommandRequest, LegalGovernanceHttpFuture,
    LegalGovernanceHttpService, LegalGovernanceHttpSessionRequest, LegalGovernanceHttpTarget,
    legal_governance_router,
};
pub use crate::adapters::postgres_governance::{
    PgLegalGovernance, execute_governance, legal_governance, legal_governance_business_error,
};
