//! Native Legal signing HTTP contract.
//!
//! Owner-local transport for the signing command family (envelope send
//! refusal, signer view, sign/decline refusals). Composition mounts the
//! router, resolves the normal Account session to `LegalAuxiliaryActor`,
//! and calls `execute_signing` on the serializable Holding transaction
//! unit.
pub use crate::adapters::legal_http_signing::{
    LegalSigningActorFuture, LegalSigningCommandReply, LegalSigningHttpBackend,
    LegalSigningHttpCommandRequest, LegalSigningHttpFuture, LegalSigningHttpService,
    LegalSigningHttpSessionRequest, LegalSigningHttpTarget, SIGNING_BODY_LIMIT,
    legal_signing_router,
};
pub use crate::adapters::postgres_signing::{
    PgLegalSigning, execute_signing, execute_signing_with_purchase_controls, legal_signing,
    legal_signing_business_error,
};
