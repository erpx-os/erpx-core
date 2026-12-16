//! Native release-acceptance writes for platform_administration.
//!
//! Owner-local successor of the retained TypeScript
//! `application/release-acceptance.ts` write orchestration (submit,
//! independent review, revoke, sanitized-evidence bind) over the existing
//! native reads in `native_release_acceptance_read`. Routes: the GET
//! status and four POSTs under `business-readiness/releases` of a
//! registered Holding (`release_acceptance_router` catch-all; the POST-only
//! `release_acceptance_write_router` routes are unchanged). The status
//! assembly runs over the private read ports; the private read router
//! itself is unchanged.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    OP_EVIDENCE, OP_REVIEW, OP_REVOKE, OP_SUBMIT, CommitEvidence, ReleaseAcceptanceStatusPorts,
    ReleaseAcceptanceWriteFuture, ReleaseAcceptanceWritePorts, ReleaseInputs, authorize,
    bind_release_evidence, fingerprint, input_blockers, release_acceptance_status,
    release_acceptance_status_value,
    review_release_acceptance, revoke_release_acceptance, submit_release_acceptance,
};
pub use domain::{
    EvidenceBindInput, EvidenceEntry, EvidenceFile, INSERT_ACCEPTANCE_SQL,
    INIT_LEGAL_RELEASE_REVISION_SQL, INIT_RELEASE_REVISION_SQL, LOCK_RELEASE_ROW_SQL,
    RECEIPT_INSERT_SQL, RECEIPT_SELECT_SQL, REVOKE_RELEASE_SQL, ReviewInput,
    ReleaseAcceptanceActor, RevokeInput, STEP_RELEASE_VERSION_SQL, SubmitInput,
    UPSERT_GATE_REVIEW_SQL, authority_required, build_required, company_workspace_required,
    criterion_permission, criterion_scope, idempotency_conflict, independent_review_required,
    input_invalid, inputs_changed, not_found, parse_scope, require_reviewer,
    review_assignment_required, stale_version, superseded, valid_company, valid_id,
};
pub use http::{
    ReleaseAcceptanceWriteCommand, ReleaseAcceptanceWriteHttpBackend,
    ReleaseAcceptanceWriteHttpFuture, ReleaseAcceptanceWriteHttpRequest,
    ReleaseAcceptanceWriteHttpResponse, ReleaseAcceptanceWriteHttpTarget,
    ReleaseAcceptanceWriteKind, release_acceptance_router, release_acceptance_write_router,
};
pub use postgres::{
    PgReleaseAcceptanceWrite, bind_release_evidence_on_pool, review_release_acceptance_on_pool,
    revoke_release_acceptance_on_pool, submit_release_acceptance_on_pool,
};
