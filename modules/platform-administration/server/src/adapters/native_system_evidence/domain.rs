//! Pure types, validation and invariants for the native system-evidence bind.
//!
//! The TypeScript authority is `application/system-evidence.ts` plus
//! `domain/system-evidence.ts` in this crate: one strict input, three owner
//! targets, Company scope with fresh MFA, the target permission, a locked
//! owner row, attachment preparation, then the owner version advance. No SQL
//! execution and no transport live in this module; lock/advance statement text
//! is the registered identity control-plan rendering (`pc_system_evidence_*`).

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

pub const MAX_COMPANY: usize = 200;
pub const MAX_ID: usize = 200;
pub const MAX_USER: usize = 200;
pub const MAX_SETS: usize = 20;
pub const REASON_MIN: usize = 3;
pub const REASON_MAX: usize = 2_000;

/// `SELECT version,status ... FOR UPDATE` per target, binds `(id, company_id)`.
pub const LOCK_IAM_REVIEW_SQL: &str =
    "SELECT version,status FROM iam_reviews WHERE id=$1 AND company_id=$2 FOR UPDATE";
pub const LOCK_IAM_MIGRATION_SQL: &str =
    "SELECT version,status FROM iam_migrations WHERE id=$1 AND company_id=$2 FOR UPDATE";
pub const LOCK_PEOPLE_PROVISION_OPERATION_SQL: &str = "SELECT version,status FROM people_provision_operations WHERE id=$1 AND company_id=$2 FOR UPDATE";
/// Owner version advance per target; the provisioning form also stamps
/// `updated_at=$3` with the bind time, mirroring the retained transaction.
pub const ADVANCE_IAM_REVIEW_SQL: &str =
    "UPDATE iam_reviews SET version=version+1 WHERE id=$1 AND company_id=$2";
pub const ADVANCE_IAM_MIGRATION_SQL: &str =
    "UPDATE iam_migrations SET version=version+1 WHERE id=$1 AND company_id=$2";
pub const ADVANCE_PEOPLE_PROVISION_OPERATION_SQL: &str = "UPDATE people_provision_operations SET version=version+1,updated_at=$3 WHERE id=$1 AND company_id=$2";
/// Workflow command receipt replay/insert (same columns the retained
/// `iamCommand` receipt ledger and the release-acceptance writes use).
pub const RECEIPT_SELECT_SQL: &str =
    "SELECT operation,actor_id,record_id,request_hash,result_json FROM command_receipts WHERE command_id=$1";
pub const RECEIPT_INSERT_SQL: &str = "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING";

pub fn valid_company(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_COMPANY
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_ID
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

/// The three retained evidence owners (`systemEvidenceOwners` in TS).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SystemEvidenceTarget {
    IamReview,
    IamMigration,
    PeopleProvisionOperation,
}

impl SystemEvidenceTarget {
    pub fn purpose(self) -> &'static str {
        match self {
            Self::IamReview => "sanitized_review_evidence",
            Self::IamMigration => "migration_evidence",
            Self::PeopleProvisionOperation => "sanitized_provisioning_evidence",
        }
    }

    pub fn permission(self) -> &'static str {
        match self {
            Self::IamReview | Self::IamMigration => "iam.manage",
            Self::PeopleProvisionOperation => "iam.directory.apply",
        }
    }

    /// Retained files `targetType` (`systemEvidenceOwners` keys).
    pub fn target_type(self) -> &'static str {
        match self {
            Self::IamReview => "iam_review",
            Self::IamMigration => "iam_migration",
            Self::PeopleProvisionOperation => "people_provision_operation",
        }
    }

    /// Retained files `bindingType`: `<targetType>_evidence`.
    pub fn binding_type(self) -> String {
        format!("{}_evidence", self.target_type())
    }

    /// Retained files component reference: `<targetType>:evidence`.
    pub fn component_ref(self) -> String {
        format!("{}:evidence", self.target_type())
    }

    /// `<targetType>.evidence.bind`, the retained command operation name.
    pub fn operation(self) -> &'static str {
        match self {
            Self::IamReview => "iam_review.evidence.bind",
            Self::IamMigration => "iam_migration.evidence.bind",
            Self::PeopleProvisionOperation => "people_provision_operation.evidence.bind",
        }
    }

    pub fn lock_sql(self) -> &'static str {
        match self {
            Self::IamReview => LOCK_IAM_REVIEW_SQL,
            Self::IamMigration => LOCK_IAM_MIGRATION_SQL,
            Self::PeopleProvisionOperation => LOCK_PEOPLE_PROVISION_OPERATION_SQL,
        }
    }

    pub fn advance_sql(self) -> &'static str {
        match self {
            Self::IamReview => ADVANCE_IAM_REVIEW_SQL,
            Self::IamMigration => ADVANCE_IAM_MIGRATION_SQL,
            Self::PeopleProvisionOperation => ADVANCE_PEOPLE_PROVISION_OPERATION_SQL,
        }
    }

    /// Only the provisioning advance carries the transaction clock.
    pub fn advance_takes_now(self) -> bool {
        matches!(self, Self::PeopleProvisionOperation)
    }

    pub fn all() -> [Self; 3] {
        [
            Self::IamReview,
            Self::IamMigration,
            Self::PeopleProvisionOperation,
        ]
    }
}

/// Strict retained input: exactly `expectedVersion`, `attachmentSetIds`,
/// `reason` (zod `.strict()`), version a positive integer, 1..=20 bounded
/// set ids, reason trimmed to 3..=2000 characters.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SystemEvidenceInput {
    pub expected_version: i64,
    pub attachment_set_ids: Vec<String>,
    pub reason: String,
}

impl SystemEvidenceInput {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = raw.as_object().ok_or_else(input_invalid)?;
        if object.len() != 3
            || !object.contains_key("expectedVersion")
            || !object.contains_key("attachmentSetIds")
            || !object.contains_key("reason")
        {
            return Err(input_invalid());
        }
        let expected_version = object["expectedVersion"]
            .as_i64()
            .filter(|version| *version > 0)
            .ok_or_else(input_invalid)?;
        let sets = object["attachmentSetIds"]
            .as_array()
            .ok_or_else(input_invalid)?;
        if sets.is_empty() || sets.len() > MAX_SETS {
            return Err(input_invalid());
        }
        let mut attachment_set_ids = Vec::with_capacity(sets.len());
        for set in sets {
            let set = set
                .as_str()
                .filter(|set| valid_id(set))
                .ok_or_else(input_invalid)?;
            attachment_set_ids.push(set.to_owned());
        }
        let reason = object["reason"].as_str().ok_or_else(input_invalid)?.trim();
        let reason_len = reason.chars().count();
        if !(REASON_MIN..=REASON_MAX).contains(&reason_len) {
            return Err(input_invalid());
        }
        Ok(Self {
            expected_version,
            attachment_set_ids,
            reason: reason.to_owned(),
        })
    }
}

pub fn valid_user(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_USER
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

/// D2 widened WorkContext facts (retained TS passes the full
/// `WorkContext` to `prepareAttachmentBinding`): everything the files
/// dispatcher actor needs beyond the owner-gate facts, minted from the
/// sealed selected context in the same closure. `assignment_scope` and
/// `scope_kind` both carry the assignment scope kind (composition
/// `dispatch_actor` precedent); `email` has no sealed-context source
/// and stays empty until a sourced value exists.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SystemEvidenceWorkFacts {
    pub holding_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub role: String,
    pub modules: Vec<String>,
    pub assignment_scope: String,
    pub scope_kind: String,
    pub person_user_ids: Vec<String>,
    pub session_id: String,
}

/// Session-derived actor facts the composition backend resolves before the
/// owner transaction; the router never mints them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SystemEvidenceActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub permissions: Vec<String>,
    /// Fresh-MFA horizon (epoch millis); `None` is never fresh. Pool
    /// callers mint this directly; the authorized executor replaces it
    /// with the Control `pc_fresh_mfa` probe horizon before the bind
    /// (D1-B: the directory-sync horizon in `command_iam_metadata`
    /// is never consulted there).
    pub fresh_until: Option<i64>,
    /// D2 widened WorkContext facts for the files-prepare port.
    pub work: SystemEvidenceWorkFacts,
}

impl SystemEvidenceActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

pub fn input_invalid() -> BusinessError {
    BusinessError::invalid(
        "SYSTEM_EVIDENCE_INPUT_INVALID",
        "Invalid sanitized evidence binding.",
    )
}

pub fn company_scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_SCOPE_REQUIRED",
        "Choose an authorized company scope for this operation.",
    )
}

pub fn fresh_mfa_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FRESH_MFA_REQUIRED",
        "Sign in and verify MFA before changing access.",
    )
}

pub fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

pub fn owner_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "SYSTEM_EVIDENCE_OWNER_NOT_FOUND",
        "The evidence owner is unavailable in this Company.",
    )
}

/// Retained `iamCommand` receipt refusal: this key belongs to another request.
pub fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This key belongs to another request.",
    )
}

/// No files attachment-prepare port is wired: fail closed, never advance
/// the owner version without a prepared binding.
pub fn attachment_binding_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_BINDING_COMPOSITION_REQUIRED",
        "Sanitized attachment binding is owned by the files composition layer.",
    )
}

pub fn stale_version() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "STALE_VERSION",
        "Reload the owner before binding its sanitized evidence.",
    )
}

/// `assertCompanyScope` + `requireFreshMfa` boundary: a valid Company scope
/// and a fresh-MFA horizon in the future are both required.
pub fn require_company_with_fresh_mfa(
    actor: &SystemEvidenceActor,
    now: i64,
) -> Result<(), BusinessError> {
    if !valid_company(&actor.company_id) {
        return Err(company_scope_required());
    }
    match actor.fresh_until {
        Some(until) if until > now => Ok(()),
        _ => Err(fresh_mfa_required()),
    }
}

pub fn require_permission(
    actor: &SystemEvidenceActor,
    target: SystemEvidenceTarget,
) -> Result<(), BusinessError> {
    if valid_user(&actor.user_id) && actor.has_permission(target.permission()) {
        Ok(())
    } else {
        Err(permission_required())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StoredReceipt<'a> {
    pub operation: &'a str,
    pub actor_id: &'a str,
    pub record_id: &'a str,
    pub request_hash: &'a str,
}

pub fn require_receipt_replay(
    actor: &SystemEvidenceActor,
    operation: &str,
    record_id: &str,
    stored: &StoredReceipt<'_>,
    expected_hash: &str,
) -> Result<(), BusinessError> {
    if stored.operation == operation
        && stored.actor_id == actor.user_id
        && stored.record_id == record_id
        && stored.request_hash == expected_hash
    {
        Ok(())
    } else {
        Err(idempotency_conflict())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn targets_carry_the_retained_purpose_permission_and_sql() {
        assert_eq!(
            SystemEvidenceTarget::IamReview.purpose(),
            "sanitized_review_evidence"
        );
        assert_eq!(SystemEvidenceTarget::IamReview.permission(), "iam.manage");
        assert_eq!(
            SystemEvidenceTarget::IamMigration.purpose(),
            "migration_evidence"
        );
        assert_eq!(
            SystemEvidenceTarget::PeopleProvisionOperation.purpose(),
            "sanitized_provisioning_evidence"
        );
        assert_eq!(
            SystemEvidenceTarget::PeopleProvisionOperation.permission(),
            "iam.directory.apply"
        );
        assert_eq!(
            LOCK_PEOPLE_PROVISION_OPERATION_SQL,
            "SELECT version,status FROM people_provision_operations WHERE id=$1 AND company_id=$2 FOR UPDATE"
        );
        assert_eq!(
            ADVANCE_PEOPLE_PROVISION_OPERATION_SQL,
            "UPDATE people_provision_operations SET version=version+1,updated_at=$3 WHERE id=$1 AND company_id=$2"
        );
        assert!(SystemEvidenceTarget::PeopleProvisionOperation.advance_takes_now());
        assert!(!SystemEvidenceTarget::IamReview.advance_takes_now());
        assert_eq!(
            SystemEvidenceTarget::PeopleProvisionOperation.target_type(),
            "people_provision_operation"
        );
        assert_eq!(
            SystemEvidenceTarget::PeopleProvisionOperation.binding_type(),
            "people_provision_operation_evidence"
        );
        assert_eq!(
            SystemEvidenceTarget::PeopleProvisionOperation.component_ref(),
            "people_provision_operation:evidence"
        );
        assert_eq!(
            attachment_binding_required().code,
            "ATTACHMENT_BINDING_COMPOSITION_REQUIRED"
        );
        assert_eq!(attachment_binding_required().kind, FailureKind::Unavailable);
    }

    #[test]
    fn work_facts_default_empty_and_ride_the_actor() {
        let facts = SystemEvidenceWorkFacts {
            holding_id: "holding-1".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            role: "holding_owner".into(),
            modules: vec!["admin".into()],
            assignment_scope: "holding".into(),
            scope_kind: "holding".into(),
            person_user_ids: vec!["user-1".into(), "user-alias".into()],
            session_id: "session-1".into(),
        };
        assert_eq!(SystemEvidenceWorkFacts::default().holding_id, "");
        let actor = SystemEvidenceActor {
            company_id: "company-1".into(),
            user_id: "user-1".into(),
            assignment_id: "assignment-1".into(),
            permissions: vec!["iam.manage".into()],
            fresh_until: None,
            work: facts.clone(),
        };
        assert_eq!(actor.work, facts);
        assert_eq!(actor.work.session_id, "session-1");
        assert_eq!(actor.work.person_user_ids.len(), 2);
    }

    #[test]
    fn input_parse_is_strict_and_bounded() {
        let ok = SystemEvidenceInput::parse(&json!({
            "expectedVersion": 3,
            "attachmentSetIds": ["set-1"],
            "reason": "  Sanitized evidence attached.  "
        }))
        .unwrap();
        assert_eq!(ok.expected_version, 3);
        assert_eq!(ok.reason, "Sanitized evidence attached.");
        for raw in [
            json!({"expectedVersion": 0, "attachmentSetIds": ["s"], "reason": "abc"}),
            json!({"expectedVersion": 1.5, "attachmentSetIds": ["s"], "reason": "abc"}),
            json!({"expectedVersion": 1, "attachmentSetIds": [], "reason": "abc"}),
            json!({"expectedVersion": 1, "attachmentSetIds": ["s"], "reason": "ab"}),
            json!({"expectedVersion": 1, "attachmentSetIds": ["s"], "reason": "abc", "x": 1}),
            json!({"expectedVersion": 1, "attachmentSetIds": ["bad'id"], "reason": "abc"}),
        ] {
            assert_eq!(
                SystemEvidenceInput::parse(&raw).unwrap_err().code,
                "SYSTEM_EVIDENCE_INPUT_INVALID"
            );
        }
    }

    #[test]
    fn receipt_replay_binds_persisted_actor_operation_and_record() {
        assert_eq!(
            RECEIPT_SELECT_SQL,
            "SELECT operation,actor_id,record_id,request_hash,result_json FROM command_receipts WHERE command_id=$1"
        );
        let actor = SystemEvidenceActor {
            company_id: "company-1".into(),
            user_id: "user-1".into(),
            assignment_id: "assignment-1".into(),
            permissions: vec!["iam.manage".into()],
            fresh_until: Some(1),
            work: SystemEvidenceWorkFacts::default(),
        };
        let operation = SystemEvidenceTarget::IamReview.operation();
        let record_id = "3f6d8f2a-0000-4000-8000-000000000001";
        let stored = StoredReceipt {
            operation,
            actor_id: "user-1",
            record_id,
            request_hash: "hash-1",
        };
        assert!(require_receipt_replay(&actor, operation, record_id, &stored, "hash-1").is_ok());
        for stored in [
            StoredReceipt {
                actor_id: "user-2",
                ..stored
            },
            StoredReceipt {
                operation: SystemEvidenceTarget::IamMigration.operation(),
                ..stored
            },
            StoredReceipt {
                record_id: "3f6d8f2a-0000-4000-8000-000000000002",
                ..stored
            },
        ] {
            let error =
                require_receipt_replay(&actor, operation, record_id, &stored, "hash-1")
                    .unwrap_err();
            assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
        let error = require_receipt_replay(&actor, operation, record_id, &stored, "hash-2")
            .unwrap_err();
        assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
    }
}
