//! Portable Talent candidate and privacy contract.
pub use crate::candidate::adapters_candidate::PgTalentCandidates;
pub use crate::candidate::application_candidate::{
    CandidateFuture, TalentCandidateCommandRepository, TalentCandidateReadRepository,
    candidate_privacy_workspace, candidate_privacy_workspace_with_purchase,
    change_candidate_privacy, change_candidate_privacy_with_legacy_session, create_candidate,
};
pub use crate::candidate::domain_candidate::{
    CREATE_OPERATION, CandidateReceipt, CandidateRequest, CandidateRow, CreatePlan,
    ERASE_PERMISSION, HOLD_PERMISSION, MAX_EMAIL, MAX_LEGAL_NAME, MAX_PHONE, MAX_PRIVACY_EVENTS,
    MAX_PRIVACY_REASON, MIN_PRIVACY_REASON, PrivacyAction, PrivacyEventRow, PrivacyPlan,
    PrivacyPurchase, PrivacyRequest, RELEASE_PERMISSION, ValidatedCandidate, ValidatedPrivacy,
    WITHDRAW_PERMISSION, access_changed, candidate_changed, candidate_id, candidate_not_found,
    company_hr_scope_required, create_identity, create_plan, erased_email, erasure_blocked,
    idempotency_conflict, is_erased,
    privacy_forbidden, privacy_identity, privacy_plan, privacy_state, privacy_view,
    privacy_view_with_purchase, readback_invalid, redacted_name, request_invalid,
    require_privacy_permission,
    require_privacy_scope, require_privacy_view, retention_invalid, self_approval, source_invalid,
};
pub use crate::requisition::domain_requisition::TalentActor;
