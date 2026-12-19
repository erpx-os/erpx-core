//! Portable Identity Access user-administration policy.
//!
//! Suspend, restore-proposal and company-session revocation for one target
//! user in the actor's Company. This slice owns the bounded command shapes,
//! plans and receipts; it never reaches a database, HTTP request or clock.
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use serde::Deserialize;
use serde_json::{Value, json};

pub const MAX_REASON: usize = 1_000;
pub const MAX_SESSIONS: usize = 4_096;
pub const SUSPEND_OPERATION: &str = "identity.suspend";
pub const RESTORE_OPERATION: &str = "identity.restore.propose";
pub const SESSIONS_OPERATION: &str = "user.sessions.revoke";
pub const RESTORE_REVIEW_KIND: &str = "identity.restore";

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}
fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}
pub fn access_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IAM_ACCESS_CHANGED",
        "Your current identity or selected role changed. Reload before retrying.",
    )
}
pub fn permission_required() -> BusinessError {
    forbidden(
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this operation.",
    )
}
pub fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "IAM_USER_ACCESS_REQUEST_INVALID",
        "Review the user access request and try again.",
    )
}
pub fn idempotency_conflict() -> BusinessError {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "This Idempotency-Key was already used for a different user access command.",
    )
}
pub fn readback_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "IAM_USER_ACCESS_READBACK_INVALID",
        "The user access change was not persisted as submitted.",
    )
}
pub fn company_scope_required() -> BusinessError {
    forbidden(
        "COMPANY_SCOPE_REQUIRED",
        "This user access command requires company administration scope.",
    )
}
pub fn self_access_change() -> BusinessError {
    forbidden(
        "SELF_ACCESS_CHANGE",
        "Another administrator must change your access.",
    )
}
pub fn fresh_mfa_required() -> BusinessError {
    forbidden(
        "FRESH_MFA_REQUIRED",
        "Verify an authenticator code in My access before this sensitive change.",
    )
}
pub fn user_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "USER_NOT_FOUND",
        "User not found in this company.",
    )
}
pub fn identity_changed(message: &'static str) -> BusinessError {
    conflict("IDENTITY_CHANGED", message)
}
pub fn protected_administrator() -> BusinessError {
    conflict(
        "PROTECTED_ADMINISTRATOR",
        "Revoke the administrator role through the protected assignment workflow first.",
    )
}
pub fn protected_identity() -> BusinessError {
    conflict(
        "PROTECTED_IDENTITY",
        "Emergency access requires an independent review.",
    )
}

/// Current authority facts captured by the composition root, mirroring
/// `AssignmentActor` plus the verified person and fresh-MFA facts the
/// restore proposal requires. The repository rechecks authority inside
/// its serializable unit.
#[derive(Clone, Debug)]
pub struct UserAccessActor {
    pub user_id: UserId,
    pub session_id: RecordId,
    pub holding_id: HoldingId,
    pub company_id: CompanyId,
    pub assignment_id: AssignmentId,
    pub scope_kind: String,
    pub role: Option<String>,
    pub role_revision: Option<i64>,
    pub assignment_version: Option<i64>,
    pub identity_version: Option<i64>,
    pub authority_revision: Option<i64>,
    pub permissions: Vec<String>,
    pub person_id: Option<String>,
    pub platform: bool,
    pub emergency_until: Option<i64>,
    pub expires_at: i64,
    pub fresh_mfa: bool,
}

impl UserAccessActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
    pub fn require_write(&self, now: i64) -> Result<(), BusinessError> {
        if now >= self.expires_at {
            return Err(conflict(
                "WORK_CONTEXT_CHANGED",
                "Your selected work context changed. Choose a current role again.",
            ));
        }
        let permission = if self.platform {
            "platform.iam.manage"
        } else {
            "iam.manage"
        };
        if !self.has(permission) {
            return Err(permission_required());
        }
        Ok(())
    }
    pub fn require_company_scope(&self) -> Result<(), BusinessError> {
        if self.platform {
            return Ok(());
        }
        if self.scope_kind != "holding" {
            return Err(company_scope_required());
        }
        Ok(())
    }
    pub fn authority_json(&self) -> String {
        json!({
            "assignmentId": self.assignment_id.as_str(),
            "companyId": self.company_id.as_str(),
            "scopeKind": self.scope_kind,
            "role": self.role,
            "roleRevision": self.role_revision,
            "assignmentVersion": self.assignment_version,
            "identityVersion": self.identity_version,
            "revision": self.authority_revision,
            "permissions": self.permissions,
            "sessionId": self.session_id.as_str(),
            "platform": self.platform,
            "emergencyUntil": self.emergency_until,
            "expiresAt": self.expires_at,
        })
        .to_string()
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct VersionedUserCommand {
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct ValidatedVersionedUserCommand {
    pub expected_version: i64,
    pub reason: String,
}

fn trim_unicode(value: &str) -> &str {
    value.trim_matches(|character: char| {
        matches!(
            character,
            '\u{0009}'..='\u{000d}'
                | '\u{0020}'
                | '\u{00a0}'
                | '\u{1680}'
                | '\u{2000}'..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
        )
    })
}

impl VersionedUserCommand {
    pub fn validate(self) -> Result<ValidatedVersionedUserCommand, BusinessError> {
        let reason = trim_unicode(&self.reason).to_owned();
        if self.expected_version < 1
            || self.expected_version > 1_000_000_000
            || !(3..=MAX_REASON).contains(&reason.encode_utf16().count())
            || reason.chars().any(char::is_control)
        {
            return Err(request_invalid());
        }
        Ok(ValidatedVersionedUserCommand {
            expected_version: self.expected_version,
            reason,
        })
    }
}

#[derive(Clone, Debug)]
pub struct MemberLockRow {
    pub version: i64,
    pub login_policy: Option<String>,
}

#[derive(Clone, Debug)]
pub struct SuspendPlan {
    pub user_id: String,
    pub company_id: String,
    pub expected_version: i64,
    pub reason: String,
    pub now: i64,
}

#[derive(Clone, Debug)]
pub struct RestorePlan {
    pub review_id: String,
    pub user_id: String,
    pub company_id: String,
    pub version: i64,
    pub reason: String,
    pub now: i64,
}

impl RestorePlan {
    pub fn payload(&self, actor: &UserAccessActor) -> Value {
        json!({
            "userId": self.user_id,
            "version": self.version,
            "authorizingAssignmentId": actor.assignment_id.as_str(),
        })
    }
    pub fn result(&self) -> Value {
        json!({
            "id": self.review_id,
            "status": "pending",
            "message": "Submitted for independent review.",
        })
    }
}

#[derive(Clone, Debug)]
pub struct SessionsPlan {
    pub user_id: String,
    pub company_id: String,
    pub session_ids: Vec<String>,
    pub now: i64,
}

impl SessionsPlan {
    pub fn result(&self) -> Value {
        json!({
            "revoked": self.session_ids.len(),
            "message": "Company sessions revoked. The user must sign in again.",
        })
    }
}

#[derive(Clone, Debug)]
pub struct ReceiptSnapshot {
    pub request_hash: String,
    pub result_json: Option<String>,
    pub operation: String,
    pub actor_id: String,
    pub record_id: String,
    pub authority_json: String,
}

pub fn review_id(key: &str) -> String {
    format!("iam-review-{key}")
}

fn identity(actor: &UserAccessActor, key: &str, operation: &str, payload: Value) -> String {
    json!({
        "actor": actor.user_id.as_str(),
        "assignment": actor.assignment_id.as_str(),
        "company": actor.company_id.as_str(),
        "operation": operation,
        "key": key,
        "payload": payload,
    })
    .to_string()
}

pub fn suspend_identity(
    actor: &UserAccessActor,
    key: &str,
    user_id: &str,
    input: &ValidatedVersionedUserCommand,
) -> String {
    identity(
        actor,
        key,
        SUSPEND_OPERATION,
        json!({
            "userId": user_id,
            "expectedVersion": input.expected_version,
            "reason": input.reason,
        }),
    )
}

pub fn restore_identity(
    actor: &UserAccessActor,
    key: &str,
    user_id: &str,
    input: &ValidatedVersionedUserCommand,
) -> String {
    identity(
        actor,
        key,
        RESTORE_OPERATION,
        json!({
            "userId": user_id,
            "expectedVersion": input.expected_version,
            "reason": input.reason,
        }),
    )
}

pub fn sessions_identity(actor: &UserAccessActor, key: &str, user_id: &str) -> String {
    identity(actor, key, SESSIONS_OPERATION, json!({ "userId": user_id }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versioned_command_bounds_match_the_version_input_contract() {
        let valid = |version: i64, reason: &str| {
            VersionedUserCommand {
                expected_version: version,
                reason: reason.to_owned(),
            }
            .validate()
            .is_ok()
        };
        assert!(valid(1, "Suspend this account"));
        assert!(valid(1_000_000_000, &"x".repeat(1_000)));
        assert!(!valid(0, "Suspend this account"));
        assert!(!valid(1, "ab"));
        assert!(!valid(1, &"x".repeat(1_001)));
        assert!(!valid(1, "bad\u{0007}reason"));
    }

    #[test]
    fn restore_result_matches_the_review_proposal_shape() {
        let plan = RestorePlan {
            review_id: "iam-review-key-1".into(),
            user_id: "target".into(),
            company_id: "company".into(),
            version: 2,
            reason: "Restore this account".into(),
            now: 10,
        };
        assert_eq!(
            plan.result(),
            json!({
                "id": "iam-review-key-1",
                "status": "pending",
                "message": "Submitted for independent review.",
            })
        );
        assert_eq!(review_id("k"), "iam-review-k");
    }

    fn actor(permissions: &[&str], platform: bool) -> UserAccessActor {
        UserAccessActor {
            user_id: UserId::new("actor".to_owned()).unwrap(),
            session_id: RecordId::new("session-1".to_owned()).unwrap(),
            holding_id: HoldingId::new("holding-1".to_owned()).unwrap(),
            company_id: CompanyId::new(if platform {
                "platform".to_owned()
            } else {
                "company".to_owned()
            })
            .unwrap(),
            assignment_id: AssignmentId::new("assignment-actor".to_owned()).unwrap(),
            scope_kind: if platform {
                "platform".into()
            } else {
                "holding".into()
            },
            role: Some("platform_admin".into()),
            role_revision: Some(1),
            assignment_version: Some(1),
            identity_version: None,
            authority_revision: None,
            permissions: permissions.iter().map(|value| value.to_string()).collect(),
            person_id: None,
            platform,
            emergency_until: None,
            expires_at: 1_000_000,
            fresh_mfa: true,
        }
    }

    #[test]
    fn platform_actor_passes_company_scope_holding_actor_keeps_the_rule() {
        assert!(
            actor(&["platform.iam.manage"], true)
                .require_company_scope()
                .is_ok()
        );
        assert!(
            actor(&["iam.manage"], false)
                .require_company_scope()
                .is_ok()
        );
        let mut branch = actor(&["iam.manage"], false);
        branch.scope_kind = "branch".into();
        assert_eq!(
            branch.require_company_scope().unwrap_err().code,
            "COMPANY_SCOPE_REQUIRED"
        );
    }

    #[test]
    fn platform_write_requires_the_platform_permission_name() {
        assert!(
            actor(&["platform.iam.manage"], true)
                .require_write(500)
                .is_ok()
        );
        assert_eq!(
            actor(&["platform.iam.read"], true)
                .require_write(500)
                .unwrap_err()
                .code,
            "PERMISSION_REQUIRED"
        );
        assert_eq!(
            actor(&["iam.manage"], true)
                .require_write(500)
                .unwrap_err()
                .code,
            "PERMISSION_REQUIRED"
        );
        assert!(actor(&["iam.manage"], false).require_write(500).is_ok());
    }

    #[test]
    fn authority_json_binds_the_platform_flag() {
        let value: Value =
            serde_json::from_str(&actor(&["platform.iam.manage"], true).authority_json()).unwrap();
        assert_eq!(value["platform"], json!(true));
        assert_eq!(value["companyId"], json!("platform"));
    }
}
