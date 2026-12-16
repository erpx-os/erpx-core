//! Native Legal evidence-preservation HTTP contract (`source.attach`).
//!
//! Composition mounts the router (or supplies the service to the
//! catch-all dispatcher), resolves the normal Account session to
//! `LegalAuxiliaryActor`, and runs `execute_source_attach_command`
//! over a unit whose cross-owner, Files and collaboration ports it
//! binds. Until that binding exists, mount targets with
//! `FailClosedLegalSourcesHttpBackend` so the family fails closed.
pub use crate::adapters::legal_http_sources::{
    FailClosedLegalSourcesHttpBackend, LegalSourcesActorFuture, LegalSourcesCommandReply,
    LegalSourcesHttpBackend, LegalSourcesHttpCommandRequest, LegalSourcesHttpFuture,
    LegalSourcesHttpService, LegalSourcesHttpSessionRequest, LegalSourcesHttpTarget,
    SOURCES_BODY_LIMIT, legal_sources_router,
};
pub use crate::application::legal_sources::{
    FailClosedLegalSourcePorts, LegalPreservedSource, LegalSourceAttachCommand, LegalSourcePorts,
    SOURCE_ATTACH_OPERATION, SOURCE_BYTES_LIMIT, SourceAttach, execute_source_attach_command,
    parse_source_attach_command,
};
