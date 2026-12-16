//! Stable owner ports for the native PMS feature catalogue.
//!
//! Composition mounts the router with exact registered Holding
//! targets, resolves the Account session and work context, binds the
//! cross-owner readiness/release/engineering/inventory fact ports and
//! the workflow replay fingerprint, and runs the rollout command
//! unit. This module mints no authority, acceptance or receipt; the
//! PostgreSQL adapter executes only the retained rollout read,
//! `pms_w001` upsert, version guard and command receipt statements.
pub use crate::adapters::feature_catalogue_http::{
    FeatureCatalogueChangeRequest, FeatureCatalogueHttpBackend, FeatureCatalogueHttpFuture,
    FeatureCatalogueHttpTarget, FeatureCatalogueRequest, feature_catalogue_router,
};
pub use crate::adapters::feature_catalogue_postgres::{
    FEATURE_ROLLOUT_OPERATION, PgFeatureCatalogueRead, PgFeatureRolloutWriter, ROLLOUT_LIST_SQL,
    ROLLOUT_UPSERT_SQL, ROLLOUT_VERSION_SQL, registry_entries,
};
pub use crate::application::feature_catalogue::{
    FeatureCatalogueFactsPort, FeatureCatalogueReadRepository, FeatureReleaseAcceptancePort,
    FeatureRolloutWriter, change_company_feature_rollout, company_feature_catalogue,
    production_environment,
};
pub use crate::domain::feature_catalogue::{
    FeatureCatalogueExternalFacts, FeatureCatalogueView, FeatureRegistryEntry,
    FeatureRolloutChangeInput, FeatureRolloutChangeResult, FeatureRolloutRow, LEGAL_SCOPE_VERSION,
    PRODUCTION_SCOPE_VERSION, acceptance_required, catalogue_view, company_required,
    feature_not_found, future_gate, has_live_destination, idempotency_conflict, is_release_module,
    module_delivery, needs_acceptance, normalize_change, permission_required, request_invalid,
    resolve_feature_state, version_conflict,
};
