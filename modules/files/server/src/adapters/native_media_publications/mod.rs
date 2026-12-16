//! Native owner slice for `GET|POST /api/v1/holdings/{holding_slug}/media-publications`.
//!
//! The axum router owns the bounded list/create semantics and the complete
//! payload. `domain` holds pure validation, `application` owns the create flow,
//! `postgres` executes the owner SQL and `http` is the transport. No TypeScript
//! business fallback and no caller-supplied SQL exist in this slice. The
//! TypeScript Next handler remains in place until the lead flips the gateway.

mod application;
mod domain;
mod file_store;
mod http;
mod postgres;

pub use application::{
    CreateRequest, PreparedCreate, PublicationActor, PublicationEnvironment, PublicationFileStore,
    PublicationFuture, PublicationManagePort, PublicationObject, PublicationStore, SourceLink,
    create_publication, create_publication_authorized, resolve_can_manage,
};
pub use domain::{
    CreatePublicationInput, PublicationList, PublicationRow, is_known_nonpublishable_source,
    is_publishable_purpose, is_publishable_source, is_publishable_target, stable_id,
};
pub use file_store::{MinioPublicationConfig, MinioPublicationFileStore};
pub use http::{
    MediaPublicationsTarget, media_publications_router, media_publications_router_bundle,
    media_publications_router_for_holdings,
};
pub use postgres::{LIST_APPROVED_SQL, LIST_MANAGE_SQL, PgPublicationStore};
