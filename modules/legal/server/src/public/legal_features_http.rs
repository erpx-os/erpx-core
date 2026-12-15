//! Native Legal feature-workflow HTTP contract.
//!
//! Owner-local transport for the feature command family (create, update and
//! transition across the ten retained workflow categories). Composition
//! mounts the router, resolves the normal Account session to
//! `LegalAuxiliaryActor`, and calls `execute_features` on the serializable
//! Holding transaction unit.
pub use crate::adapters::legal_http_features::{
    FEATURES_BODY_LIMIT, LegalFeaturesActorFuture, LegalFeaturesCommandReply,
    LegalFeaturesHttpBackend, LegalFeaturesHttpCommandRequest, LegalFeaturesHttpFuture,
    LegalFeaturesHttpService, LegalFeaturesHttpSessionRequest, LegalFeaturesHttpTarget,
    legal_features_router,
};
pub use crate::adapters::postgres_features::{
    PgLegalFeatures, execute_features, legal_features, legal_features_business_error,
};
