//! Native Identity Access user-administration commands (suspend, restore
//! proposal, company-session revocation).
pub use crate::adapters::user_access_postgres::{PgUserAccess, live_session_ids};
pub use crate::application::user_access::{
    UserAccessFuture, UserAccessRepository, restore_user, revoke_user_sessions, suspend_user,
};
pub use crate::domain::user_access::{
    MAX_REASON, MAX_SESSIONS, MemberLockRow, RESTORE_OPERATION, RESTORE_REVIEW_KIND,
    ReceiptSnapshot, RestorePlan, SESSIONS_OPERATION, SUSPEND_OPERATION, SessionsPlan, SuspendPlan,
    UserAccessActor, ValidatedVersionedUserCommand, VersionedUserCommand, access_changed,
    company_scope_required, fresh_mfa_required, idempotency_conflict, identity_changed,
    permission_required, protected_administrator, protected_identity, readback_invalid,
    request_invalid, restore_identity, review_id, self_access_change, sessions_identity,
    suspend_identity, user_not_found,
};
