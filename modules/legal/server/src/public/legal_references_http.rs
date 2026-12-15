//! Native Legal reference HTTP contract.
//!
//! Owner-local transport for the `reference.add` command. Composition
//! mounts the router, resolves the normal Account session to
//! `LegalAuxiliaryActor`, supplies its cross-owner target reader, and
//! calls `execute_references` on the serializable Holding transaction
//! unit.
pub use crate::adapters::legal_http_references::{
    LEGAL_REFERENCES_BODY_LIMIT, LegalReferencesActorFuture, LegalReferencesCommandReply,
    LegalReferencesHttpBackend, LegalReferencesHttpCommandRequest, LegalReferencesHttpFuture,
    LegalReferencesHttpService, LegalReferencesHttpSessionRequest, LegalReferencesHttpTarget,
    legal_references_router,
};
pub use crate::adapters::postgres_references::{
    LegalReferenceTargetReader, PgLegalReferences, execute_references, legal_references,
    legal_references_business_error,
};
