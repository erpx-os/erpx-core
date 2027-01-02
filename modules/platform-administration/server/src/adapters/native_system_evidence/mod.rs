//! Native system-evidence bind for platform_administration.
//!
//! Owner-local successor of the retained TypeScript
//! `application/system-evidence.ts` orchestration under the retained
//! `iamCommand` receipt ledger: strict input, Company scope with fresh
//! MFA, target permission, command replay, locked owner row, attachment
//! preparation (files composition port), the owner version advance, then
//! the receipt store.
//! Routes: IAM review/migration evidence and technology provisioning
//! evidence POSTs under a registered Holding.

mod application;
mod backend;
mod domain;
mod files;
mod http;
mod postgres;

pub use application::{
    EvidencePrepare, StoredReplay, SystemEvidenceFuture, SystemEvidencePorts,
    authorize_company_with_mfa, authorize_permission, bind_system_evidence, conflict_error,
    fingerprint,
};
pub use backend::{
    AuthorizedEvidenceExecutor, EvidenceExecuteFuture, EvidenceExecuteRequest, EvidenceExecutor,
    FreshMfaProbe, PgFreshMfaProbe, PgSystemEvidenceBackend, UnavailableFreshMfaProbe,
    actor_from_context, evidence_access, evidence_workspace, fresh_mfa_values, iso_now, mint_actor,
    resolve_actor_freshness, work_facts_from_context,
};
pub use domain::{
    ADVANCE_IAM_MIGRATION_SQL, ADVANCE_IAM_REVIEW_SQL, ADVANCE_PEOPLE_PROVISION_OPERATION_SQL,
    LOCK_IAM_MIGRATION_SQL, LOCK_IAM_REVIEW_SQL, LOCK_PEOPLE_PROVISION_OPERATION_SQL, MAX_COMPANY,
    MAX_ID, MAX_SETS, MAX_USER, RECEIPT_INSERT_SQL, RECEIPT_SELECT_SQL, SystemEvidenceActor,
    SystemEvidenceInput, SystemEvidenceTarget, SystemEvidenceWorkFacts,
    attachment_binding_required, company_scope_required, fresh_mfa_required, idempotency_conflict,
    input_invalid, owner_not_found, permission_required, require_company_with_fresh_mfa,
    require_permission, stale_version, valid_company, valid_id, valid_user,
};
pub use files::{
    FilesPrepareRequest, PgSystemEvidenceFilesPrepare, SystemEvidenceFilesPrepare,
    UnavailableFilesPrepare, evidence_binding_request, unavailable_error,
};
pub use http::{
    SystemEvidenceBindCommand, SystemEvidenceHttpBackend, SystemEvidenceHttpFuture,
    SystemEvidenceHttpRequest, SystemEvidenceHttpResponse, SystemEvidenceHttpTarget,
    system_evidence_router,
};
pub use postgres::{
    PgSystemEvidenceBind, SystemEvidenceBindOnPool, bind_system_evidence_on_pool,
    bind_system_evidence_on_pool_with_prepare,
};
