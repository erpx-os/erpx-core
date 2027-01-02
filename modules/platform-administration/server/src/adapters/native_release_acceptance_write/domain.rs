//! Pure types, validation and invariants for the native release-acceptance
//! writes. The TypeScript authority is `application/release-acceptance.ts`
//! plus `domain/release-acceptance.ts` in this crate: submit, independent
//! review, revoke and sanitized-evidence bind for a Company release. No SQL
//! execution and no transport live here; statement text is the registered
//! owner-write / lock-plan rendering. Reads stay in
//! `native_release_acceptance_read`; this module is the write half.

use crate::adapters::release_predicate::ReleaseScopeVersion;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};

pub const MAX_COMPANY: usize = 200;
pub const MAX_ID: usize = 200;
pub const MAX_USER: usize = 200;
pub const REASON_MIN: usize = 3;
pub const REASON_MAX: usize = 2_000;
pub const MAX_EVIDENCE_FILES: usize = 30;
pub const MAX_SETS: usize = 20;

/// `pl_release_acceptance_insert`, binds `(id,company_id,scope_version,
/// software_version,configuration_revision,setup_version,evidence_sha256,
/// evidence_json,requested_by,reason,created_at,updated_at)`.
pub const INSERT_ACCEPTANCE_SQL: &str = "INSERT INTO company_release_acceptances(id,company_id,scope_version,software_version,configuration_revision,setup_version,evidence_sha256,evidence_json,requested_by,reason,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)";
/// `pl_release_gate_review_upsert`, binds `(company_id,release_id,
/// criterion_id,state,reviewer_id,assignment_id,permission,reason,reviewed_at)`.
pub const UPSERT_GATE_REVIEW_SQL: &str = "INSERT INTO company_release_gate_reviews(company_id,release_id,criterion_id,state,reviewer_id,assignment_id,permission,reason,reviewed_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT(release_id,criterion_id) DO UPDATE SET state=excluded.state,reviewer_id=excluded.reviewer_id,assignment_id=excluded.assignment_id,permission=excluded.permission,reason=excluded.reason,reviewed_at=excluded.reviewed_at";
/// `pl_release_version_step`, binds `(version,updated_at,company_id,id)`.
pub const STEP_RELEASE_VERSION_SQL: &str =
    "UPDATE company_release_acceptances SET version=$1,updated_at=$2 WHERE company_id=$3 AND id=$4";
/// `pl_release_revoke`, binds `(revoked_at,version,updated_at,company_id,id)`.
pub const REVOKE_RELEASE_SQL: &str =
    "UPDATE company_release_acceptances SET revoked_at=$1,version=$2,updated_at=$3 WHERE company_id=$4 AND id=$5";
/// `pl_lock_release_row` rendered with `$n` binds `(company_id,id)`.
pub const LOCK_RELEASE_ROW_SQL: &str =
    "SELECT id FROM company_release_acceptances WHERE company_id=$1 AND id=$2 FOR UPDATE";
/// `pl_release_revision_init` / `pl_legal_release_revision_init`, binds `(company_id)`.
pub const INIT_RELEASE_REVISION_SQL: &str =
    "INSERT INTO company_release_revisions(company_id,revision) VALUES($1,0) ON CONFLICT DO NOTHING";
pub const INIT_LEGAL_RELEASE_REVISION_SQL: &str =
    "INSERT INTO company_legal_release_revisions(company_id,revision) VALUES($1,0) ON CONFLICT DO NOTHING";
/// Workflow command receipt replay/insert (same columns the retained
/// `replayCommand` / `executeReleaseCommand` ledger writes).
pub const RECEIPT_SELECT_SQL: &str =
    "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1";
pub const RECEIPT_INSERT_SQL: &str = "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING";

pub fn valid_company(value: &str) -> bool {
    valid_identifier(value, MAX_COMPANY)
}

pub fn valid_id(value: &str) -> bool {
    valid_identifier(value, MAX_ID)
}

fn valid_identifier(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.chars().count() <= max
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

pub fn parse_scope(value: &str) -> Result<ReleaseScopeVersion, BusinessError> {
    match value {
        "thai-hotel-v1-crm-analytics" => Ok(ReleaseScopeVersion::Production),
        "legal-th-operations-v1" => Ok(ReleaseScopeVersion::Legal),
        _ => Err(input_invalid()),
    }
}

/// Every criterion id known to either scope (`allReleaseCriteria`).
pub fn criterion_permission(id: &str) -> Option<&'static str> {
    ReleaseScopeVersion::Production
        .criteria()
        .iter()
        .chain(ReleaseScopeVersion::Legal.criteria().iter())
        .find(|(candidate, _)| *candidate == id)
        .map(|(_, permission)| *permission)
}

fn parse_reason(value: &Value) -> Result<String, BusinessError> {
    let reason = value.as_str().ok_or_else(input_invalid)?.trim();
    if !(REASON_MIN..=REASON_MAX).contains(&reason.chars().count()) {
        return Err(input_invalid());
    }
    Ok(reason.to_owned())
}

fn exact<'a>(object: &'a serde_json::Map<String, Value>, keys: &[&str]) -> Result<&'a serde_json::Map<String, Value>, BusinessError> {
    if object.len() != keys.len() || keys.iter().any(|key| !object.contains_key(*key)) {
        return Err(input_invalid());
    }
    Ok(object)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EvidenceFile {
    pub reference: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EvidenceEntry {
    pub criterion_id: String,
    pub summary: String,
    pub files: Vec<EvidenceFile>,
}

impl EvidenceEntry {
    fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = exact(raw.as_object().ok_or_else(input_invalid)?, &["criterionId", "summary", "files"])?;
        let criterion_id = object["criterionId"].as_str().ok_or_else(input_invalid)?.to_owned();
        if criterion_permission(&criterion_id).is_none() {
            return Err(input_invalid());
        }
        let files_raw = object["files"].as_array().ok_or_else(input_invalid)?;
        if files_raw.is_empty() || files_raw.len() > MAX_EVIDENCE_FILES {
            return Err(input_invalid());
        }
        let mut files = Vec::with_capacity(files_raw.len());
        for file in files_raw {
            let file = exact(file.as_object().ok_or_else(input_invalid)?, &["reference", "sha256"])?;
            let reference = file["reference"].as_str().ok_or_else(input_invalid)?.trim();
            if reference.is_empty() || reference.chars().count() > 1_000 {
                return Err(input_invalid());
            }
            let sha256 = file["sha256"].as_str().ok_or_else(input_invalid)?;
            if sha256.chars().count() != 64
                || !sha256.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
            {
                return Err(input_invalid());
            }
            files.push(EvidenceFile { reference: reference.to_owned(), sha256: sha256.to_owned() });
        }
        Ok(Self { criterion_id, summary: parse_reason(&object["summary"])?, files })
    }

    /// The retained parsed evidence in zod field order.
    pub fn value(&self) -> Value {
        json!({
            "criterionId": self.criterion_id,
            "summary": self.summary,
            "files": self.files.iter().map(|file| json!({"reference": file.reference, "sha256": file.sha256})).collect::<Vec<_>>(),
        })
    }
}

/// Strict `releaseSubmitSchema`, including the superRefine: evidence for
/// every criterion of the scope exactly once, and no other criterion.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SubmitInput {
    pub scope: ReleaseScopeVersion,
    pub software_version: String,
    pub expected_configuration_revision: i64,
    pub expected_setup_version: i64,
    pub reason: String,
    pub evidence: Vec<EvidenceEntry>,
}

impl SubmitInput {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = exact(raw.as_object().ok_or_else(input_invalid)?, &[
            "scopeVersion", "softwareVersion", "expectedConfigurationRevision",
            "expectedSetupVersion", "reason", "evidence",
        ])?;
        let scope = parse_scope(object["scopeVersion"].as_str().ok_or_else(input_invalid)?)?;
        let software_version = object["softwareVersion"].as_str().ok_or_else(input_invalid)?.to_owned();
        let software_len = software_version.chars().count();
        if software_version.is_empty() || software_len > 100 {
            return Err(input_invalid());
        }
        let expected_configuration_revision = strict_int(&object["expectedConfigurationRevision"])?;
        if expected_configuration_revision < 0 {
            return Err(input_invalid());
        }
        let expected_setup_version = strict_int(&object["expectedSetupVersion"])?;
        if expected_setup_version < 1 {
            return Err(input_invalid());
        }
        let evidence_raw = object["evidence"].as_array().ok_or_else(input_invalid)?;
        let mut evidence = Vec::with_capacity(evidence_raw.len());
        for entry in evidence_raw {
            evidence.push(EvidenceEntry::parse(entry)?);
        }
        let criteria = scope.criteria();
        if evidence.len() != criteria.len()
            || evidence.iter().any(|entry| !criteria.iter().any(|(id, _)| *id == entry.criterion_id))
        {
            return Err(input_invalid());
        }
        for (index, entry) in evidence.iter().enumerate() {
            if evidence[..index].iter().any(|prior| prior.criterion_id == entry.criterion_id) {
                let _ = entry;
                return Err(input_invalid());
            }
        }
        Ok(Self {
            scope, software_version, expected_configuration_revision,
            expected_setup_version, reason: parse_reason(&object["reason"])?, evidence,
        })
    }

    pub fn evidence_json(&self) -> String {
        Value::Array(self.evidence.iter().map(EvidenceEntry::value).collect()).to_string()
    }
}

/// Strict `releaseReviewSchema`; state is `pending` or `passed`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReviewInput {
    pub expected_version: i64,
    pub criterion_id: String,
    pub state: String,
    pub reason: String,
}

impl ReviewInput {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = exact(raw.as_object().ok_or_else(input_invalid)?, &[
            "expectedVersion", "criterionId", "state", "reason",
        ])?;
        let expected_version = positive_int(&object["expectedVersion"])?;
        let criterion_id = object["criterionId"].as_str().ok_or_else(input_invalid)?.to_owned();
        if criterion_permission(&criterion_id).is_none() {
            return Err(input_invalid());
        }
        let state = object["state"].as_str().ok_or_else(input_invalid)?.to_owned();
        if state != "pending" && state != "passed" {
            return Err(input_invalid());
        }
        Ok(Self { expected_version, criterion_id, state, reason: parse_reason(&object["reason"])? })
    }
}

/// Strict `releaseRevokeSchema`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RevokeInput {
    pub expected_version: i64,
    pub reason: String,
}

impl RevokeInput {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = exact(raw.as_object().ok_or_else(input_invalid)?, &["expectedVersion", "reason"])?;
        Ok(Self {
            expected_version: positive_int(&object["expectedVersion"])?,
            reason: parse_reason(&object["reason"])?,
        })
    }
}

/// Strict retained `systemEvidenceInput` for the release evidence bind.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EvidenceBindInput {
    pub expected_version: i64,
    pub attachment_set_ids: Vec<String>,
    pub reason: String,
}

impl EvidenceBindInput {
    pub fn parse(raw: &Value) -> Result<Self, BusinessError> {
        let object = exact(raw.as_object().ok_or_else(input_invalid)?, &[
            "expectedVersion", "attachmentSetIds", "reason",
        ])?;
        let sets = object["attachmentSetIds"].as_array().ok_or_else(input_invalid)?;
        if sets.is_empty() || sets.len() > MAX_SETS {
            return Err(input_invalid());
        }
        let mut attachment_set_ids = Vec::with_capacity(sets.len());
        for set in sets {
            let set = set.as_str().filter(|set| !set.is_empty()).ok_or_else(input_invalid)?;
            attachment_set_ids.push(set.to_owned());
        }
        Ok(Self {
            expected_version: positive_int(&object["expectedVersion"])?,
            attachment_set_ids,
            reason: parse_reason(&object["reason"])?,
        })
    }
}

fn strict_int(value: &Value) -> Result<i64, BusinessError> {
    value.as_i64().filter(|_| value.is_i64()).ok_or_else(input_invalid)
}

fn positive_int(value: &Value) -> Result<i64, BusinessError> {
    match strict_int(value) {
        Ok(n) if n > 0 => Ok(n),
        _ => Err(input_invalid()),
    }
}

/// Session-derived actor facts the composition backend resolves before the
/// owner transaction; the router never mints them. `company_scope` is the
/// retained `companyScope` (holding scope, no branch/department).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReleaseAcceptanceActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub company_scope: bool,
    pub permissions: Vec<String>,
    /// Compiled artifact `softwareVersion` (`release-artifact.json`).
    pub software_version: String,
}

impl ReleaseAcceptanceActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    pub fn same_person(&self, other_user_id: &str) -> bool {
        !self.user_id.is_empty() && self.user_id == other_user_id
    }
}

pub fn input_invalid() -> BusinessError {
    BusinessError::invalid(
        "RELEASE_ACCEPTANCE_INPUT_INVALID",
        "Invalid release acceptance request.",
    )
}

pub fn authority_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "RELEASE_REVIEW_AUTHORITY_REQUIRED",
        "Use an active Company assignment with the required review permission.",
    )
}

pub fn build_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "RELEASE_BUILD_REQUIRED",
        "Submit from an isolated production release build.",
    )
}

pub fn inputs_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "RELEASE_INPUTS_CHANGED",
        "Review the current build, Company setup and configuration before submitting.",
    )
}

/// Retained `releaseAcceptance` Company-scope refusal.
pub fn company_workspace_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "RELEASE_REVIEW_AUTHORITY_REQUIRED",
        "Open the Company workspace.",
    )
}

/// Retained `releaseAcceptance` refusal when no criterion permission holds.
pub fn review_assignment_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "RELEASE_REVIEW_AUTHORITY_REQUIRED",
        "A release review assignment is required.",
    )
}

pub fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "RELEASE_NOT_FOUND", "Release not found.")
}

pub fn criterion_scope() -> BusinessError {
    BusinessError::invalid(
        "RELEASE_CRITERION_SCOPE",
        "Choose a criterion belonging to this release scope.",
    )
}

pub fn superseded() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "RELEASE_SUPERSEDED",
        "Review the latest release submission.",
    )
}

pub fn independent_review_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "INDEPENDENT_REVIEW_REQUIRED",
        "A different person must review the submitted release evidence.",
    )
}

pub fn stale_version() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "STALE_VERSION",
        "Reload the release before reviewing it.",
    )
}

pub fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

/// `requireReviewer(permission)`: Company scope plus the permission.
pub fn require_reviewer(actor: &ReleaseAcceptanceActor, permission: &str) -> Result<(), BusinessError> {
    if valid_company(&actor.company_id)
        && actor.company_scope
        && !actor.user_id.is_empty()
        && actor.user_id.chars().count() <= MAX_USER
        && actor.has_permission(permission)
    {
        Ok(())
    } else {
        Err(authority_required())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn evidence(scope: ReleaseScopeVersion) -> Value {
        Value::Array(scope.criteria().iter().map(|(id, _)| json!({
            "criterionId": id,
            "summary": "Evidence supplied for this criterion.",
            "files": [{"reference": "evidence/report.txt", "sha256": "a".repeat(64)}],
        })).collect())
    }

    #[test]
    fn submit_parse_requires_every_scope_criterion_exactly_once() {
        let ok = SubmitInput::parse(&json!({
            "scopeVersion": "legal-th-operations-v1",
            "softwareVersion": "release-1",
            "expectedConfigurationRevision": 0,
            "expectedSetupVersion": 1,
            "reason": "Ready for independent review.",
            "evidence": evidence(ReleaseScopeVersion::Legal),
        })).unwrap();
        assert_eq!(ok.scope, ReleaseScopeVersion::Legal);
        assert!(ok.evidence_json().contains("\"criterionId\":\"legal_workflows\""));
        // Production criterion inside a legal submission is out of scope.
        let mut wrong = evidence(ReleaseScopeVersion::Legal);
        wrong.as_array_mut().unwrap()[0] = json!({
            "criterionId": "hotel", "summary": "Evidence supplied here.",
            "files": [{"reference": "r", "sha256": "b".repeat(64)}]});
        assert_eq!(SubmitInput::parse(&json!({
            "scopeVersion": "legal-th-operations-v1", "softwareVersion": "release-1",
            "expectedConfigurationRevision": 0, "expectedSetupVersion": 1,
            "reason": "Ready for independent review.", "evidence": wrong,
        })).unwrap_err().code, "RELEASE_ACCEPTANCE_INPUT_INVALID");
    }

    #[test]
    fn inputs_are_strict_and_bounded() {
        for raw in [
            json!({"expectedVersion": 0, "criterionId": "hotel", "state": "passed", "reason": "A valid reason here."}),
            json!({"expectedVersion": 1, "criterionId": "nope", "state": "passed", "reason": "A valid reason here."}),
            json!({"expectedVersion": 1, "criterionId": "hotel", "state": "failed", "reason": "A valid reason here."}),
            json!({"expectedVersion": 1, "criterionId": "hotel", "state": "passed", "reason": "ab"}),
            json!({"expectedVersion": 1, "criterionId": "hotel", "state": "passed", "reason": "A valid reason here.", "x": 1}),
            json!({"expectedVersion": 1.5, "criterionId": "hotel", "state": "passed", "reason": "A valid reason here."}),
        ] {
            assert_eq!(ReviewInput::parse(&raw).unwrap_err().code, "RELEASE_ACCEPTANCE_INPUT_INVALID");
        }
        assert_eq!(criterion_permission("thai_payroll"), Some("payroll.approve"));
        assert_eq!(criterion_permission("legal_ai"), Some("legal.manage"));
        assert_eq!(ReleaseScopeVersion::Production.criteria().len(), 15);
        assert_eq!(ReleaseScopeVersion::Legal.criteria().len(), 7);
    }

    #[test]
    fn receipt_select_matches_caller_single_bind_and_conflict_contract() {
        assert_eq!(
            RECEIPT_SELECT_SQL,
            "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1"
        );
        assert!(!RECEIPT_SELECT_SQL.contains("$2"));
        assert_eq!(idempotency_conflict().code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(idempotency_conflict().kind, FailureKind::Conflict);
        assert!(RECEIPT_INSERT_SQL.contains("ON CONFLICT(command_id) DO NOTHING"));
    }

    #[test]
    fn reviewer_user_bound_counts_unicode_scalars() {
        let actor = |user_id: String| ReleaseAcceptanceActor {
            company_id: "company-001".into(),
            user_id,
            assignment_id: "assignment-1".into(),
            company_scope: true,
            permissions: vec!["release.review".into()],
            software_version: "release-1".into(),
        };
        assert!(require_reviewer(&actor("ก".repeat(MAX_USER)), "release.review").is_ok());
        assert!(require_reviewer(&actor("ก".repeat(MAX_USER + 1)), "release.review").is_err());
        assert!(require_reviewer(&actor("😀".repeat(MAX_USER)), "release.review").is_ok());
        assert!(require_reviewer(&actor("user-1".into()), "release.other").is_err());
    }
}
