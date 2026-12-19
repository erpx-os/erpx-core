//! Native auxiliary Legal reads, retention commands and trust HTTP contracts.
//!
//! Composition mounts these owner ports in the exact registered Holding target
//! and supplies the current Account session plus one serializable Holding unit.
//! The retained TypeScript GET surface is replaced only for the reads exported
//! here; `UNPORTED_READS` is empty for JSON reads — the binary
//! submission/document downloads live in `public::legal_downloads`.
pub use crate::adapters::citation_source::{
    CurrentLegalCitationSource, LegalCitationDocument, RetainedLegalCitationAudit,
    inspect_legal_citation_source, lock_legal_citation_sources,
};
pub use crate::adapters::legal_http_auxiliary::{
    LegalAuxiliaryHttpBackend, LegalAuxiliaryHttpFuture, LegalAuxiliaryHttpRequest,
    LegalAuxiliaryHttpService, LegalAuxiliaryHttpTarget, LegalAuxiliaryQueryWire, UNPORTED_READS,
    legal_auxiliary_router,
};
pub use crate::adapters::legal_http_retention::{
    LegalRetentionActorFuture, LegalRetentionCommandReply, LegalRetentionHttpBackend,
    LegalRetentionHttpCommandRequest, LegalRetentionHttpFuture, LegalRetentionHttpService,
    LegalRetentionHttpSessionRequest, LegalRetentionHttpTarget, RETENTION_BODY_LIMIT,
    legal_retention_router,
};
pub use crate::adapters::postgres_auxiliary_reads::{
    PgLegalAuxiliaryReads, legal_auxiliary_business_error, require_auxiliary_transaction,
};
pub use crate::adapters::postgres_purchase_controls::{
    LEGAL_PURCHASE_CAPABILITIES, PgLegalPurchaseControls,
};
pub use crate::adapters::postgres_retention::{
    PgLegalRetention, execute_retention, legal_retention, legal_retention_business_error,
};
pub use crate::application::auxiliary::{
    LegalAuxiliaryError, LegalAuxiliaryFuture, LegalAuxiliaryReadPorts, LegalPurchaseControlsPort,
    parse_auxiliary_path, public_register_value, read_auxiliary, validate_citation_ingress,
    with_purchases,
};
pub use crate::application::retention::{
    DestructionRequest, LegalRetentionPorts, RetentionCommand, RetentionDestructionRow,
    RetentionError,
    RetentionFuture, RetentionPolicyRow, execute_retention_command, parse_retention_command,
};
pub use crate::domain::auxiliary::{
    AI_HISTORY_PERMISSION, AUXILIARY_CHUNK_LIMIT, AUXILIARY_ID_MAX, AUXILIARY_JOB_LIMIT,
    AUXILIARY_ROW_LIMIT, AiHistoryAuthority, AiHistoryPurchaseMode, EXPORT_PERMISSION,
    EXPORT_ROW_MAX, FEATURE_PAGE_MAX, FEATURE_PAGE_SIZE, FEATURE_PREDICATE_MAX, FEATURE_SEARCH_MAX,
    FEATURE_SPECS, HOLD_PERMISSION, LEGAL_REGISTER_TABLES, LEGAL_RELEASE_CRITERIA,
    LEGAL_RELEASE_SCOPE_VERSION, LegalAuxiliaryActor, LegalAuxiliaryRead, LegalFeatureQuery,
    LegalPeoplePurpose, LegalPeopleQuery, LegalRetentionAction, PEOPLE_SEARCH_MAX, READ_PERMISSION,
    REASON_MAX, REASON_MIN, RELEASE_ACCEPTANCE_PERMISSIONS, ReleaseInputs, RETENTION_DAYS_MAX,
    RETENTION_POLICY_PERMISSION, RETENTION_RECORD_PERMISSION, RUNTIME_HEALTH_NOTICE,
    RUNTIME_HEALTH_PERMISSION, STALE_AFTER_MILLIS, TRUST_VIEW_PERMISSION, authorize_ai_history,
    authorize_read, auxiliary_command_selected, bangkok_date, feature_groups, iso8601_from_millis,
    legal_release_input_blockers, parse_as_of, parse_feature_query, parse_identifier,
    parse_people_query, parse_search, people_scope, provider_gated, provider_unavailable,
    register_table, release_acceptance_authority, resolve_ai_history_purchase_mode,
    runtime_task_stale, valid_runtime_health_feature_predicate, visibility_for,
    visibility_predicate,
};
