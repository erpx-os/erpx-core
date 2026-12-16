//! Native Legal law-corpus HTTP contract.
//!
//! Owner-local transport for the law-corpus command family (official
//! sources, law revisions, applicability, knowledge text). Composition
//! mounts the router, resolves the normal Account session to
//! `LegalAuxiliaryActor`, and calls `execute_lawcorpus` on the serializable
//! Holding transaction unit.
pub use crate::adapters::legal_http_lawcorpus::{
    LAW_CORPUS_BODY_LIMIT, LegalLawCorpusActorFuture, LegalLawCorpusCommandReply,
    LegalLawCorpusHttpBackend, LegalLawCorpusHttpCommandRequest, LegalLawCorpusHttpFuture,
    LegalLawCorpusHttpService, LegalLawCorpusHttpSessionRequest, LegalLawCorpusHttpTarget,
    legal_lawcorpus_router,
};
pub use crate::adapters::postgres_lawcorpus::{
    PgLegalLawCorpus, execute_lawcorpus, legal_lawcorpus, legal_lawcorpus_business_error,
};
