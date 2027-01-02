//! Pure Records policy for native employee-request evidence binding.
//! Only submit and resolve may bind Files evidence; every other action fails
//! closed before the Files owner port is invoked.
use crate::domain::employee_request_source::{
    EmployeeRequestGuard, EmployeeRequestRow, approval_decision_str, guard_for,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub const TARGET_TYPE: &str = "employee_request";
pub const COMPONENT_KIND: &str = "action";
pub const EVIDENCE_FIELD: &str = "attachmentSetIds";
pub const MAX_ATTACHMENT_SETS: usize = 20;
pub const MAX_SET_ID_BYTES: usize = 200;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AttachmentAction {
    Submit,
    Resolve,
}

impl AttachmentAction {
    /// No sets means no Files call; a non-empty set on any other action is a
    /// caller error and never reaches the Files ledger.
    pub fn parse(action: &str, ids: &[String]) -> Result<Option<Self>, BusinessError> {
        if ids.is_empty() {
            return Ok(None);
        }
        if ids.len() > MAX_ATTACHMENT_SETS
            || ids
                .iter()
                .any(|id| id.is_empty() || id.chars().count() > MAX_SET_ID_BYTES)
        {
            return Err(invalid());
        }
        match action {
            "submit" => Ok(Some(Self::Submit)),
            "resolve" => Ok(Some(Self::Resolve)),
            _ => Err(BusinessError::new(
                FailureKind::InvalidInput,
                "REQUEST_ATTACHMENT_ACTION",
                "Bind request evidence when submitting or recording fulfillment.",
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Submit => "submit",
            Self::Resolve => "resolve",
        }
    }

    pub fn binding_type(self) -> &'static str {
        match self {
            Self::Submit => "request_submission",
            Self::Resolve => "request_fulfillment",
        }
    }

    pub fn component_ref(self) -> String {
        format!("request:{}", self.as_str())
    }

    pub fn purposes(self) -> &'static [&'static str] {
        match self {
            Self::Submit => &["request_evidence", "it_request_evidence"],
            Self::Resolve => &["fulfillment"],
        }
    }
}

/// Retained binding identity: `${id}:${action}:${newVersion}`.
pub fn binding_id(id: &str, action: AttachmentAction, version: i64) -> String {
    format!("{}:{}:{}", id, action.as_str(), version)
}

/// Contract version of the attachment-read facts/policy projection below.
pub const ATTACHMENT_READ_CONTRACT_VERSION: &str =
    "records.employee-request-attachment-read.v1";

/// Purposes registered for `employee_request` attachments (Files policy
/// registry: `record`/`action` components). A content read with any other
/// purpose has no policy and fails closed before owner facts are trusted.
pub const REGISTERED_PURPOSES: &[&str] =
    &["request_evidence", "it_request_evidence", "fulfillment"];

/// States in which the requester may still edit the request
/// (retained `editable` in `domain/employee-requests.ts`).
const EDITABLE_STATES: &[&str] = &["draft", "returned"];
/// States in which the assigned handler may add fulfillment evidence
/// (retained `employeeRequestUpload` work states).
const WORK_STATES: &[&str] = &["queued", "in_progress", "waiting_requester"];

fn policy_unknown() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "ATTACHMENT_POLICY_UNKNOWN",
        "This file purpose is not registered for the selected record and context.",
    )
}

fn evidence_locked() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "REQUEST_EVIDENCE_LOCKED",
        "Files can be added while preparing the request or carrying out the assigned work.",
    )
}

fn purpose_invalid(allowed_purpose: &str) -> BusinessError {
    // Retained message: `Use ${allowedPurpose.replaceAll("_", " ")} for this stage.`
    let message = match allowed_purpose {
        "request_evidence" => "Use request evidence for this stage.",
        _ => "Use fulfillment for this stage.",
    };
    BusinessError::new(FailureKind::InvalidInput, "EVIDENCE_PURPOSE_INVALID", message)
}

/// Whether `purpose` is a registered `employee_request` attachment purpose.
pub fn is_registered_attachment_purpose(purpose: &str) -> bool {
    REGISTERED_PURPOSES.contains(&purpose)
}

/// Fail closed unless `purpose` is registered for `employee_request`.
/// Mirrors the Files policy-registry resolution (`attachmentPolicy`) that
/// runs before the owner branch in the retained TypeScript oracle.
pub fn require_registered_attachment_purpose(purpose: &str) -> Result<(), BusinessError> {
    if is_registered_attachment_purpose(purpose) {
        Ok(())
    } else {
        Err(policy_unknown())
    }
}

/// Retained `employee_requests` facts for a Files attachment-content read.
///
/// These are Records-owned row facts plus the exact evidence guard tuple;
/// they are not a visibility grant. Request visibility and approver
/// eligibility (`requestAccess`: designated approver / superior override,
/// service workspace + membership, owner, team member, approval pool,
/// prior decision) are composition-owned because they need Support,
/// People/Payroll, Organization and Workflow facts plus the caller's
/// same-person identity semantics. The composition authority must apply
/// that gate on the same connection and pass the resulting `own` /
/// `assigned` relationship facts to [`EmployeeRequestAttachmentFacts::upload_policy`]
/// or [`EmployeeRequestAttachmentFacts::require_upload_purpose`].
/// `approval_json` is retained verbatim so the caller can apply its
/// approver-pool/decision checks; [`Self::approval_decision`] only parses
/// the retained `decision` string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmployeeRequestAttachmentFacts {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub kind: String,
    pub category: String,
    pub state: String,
    pub version: i64,
    pub evidence_version: i64,
    pub requester_user_id: String,
    pub created_by: String,
    /// Retained service team id, for the caller's team-handler visibility
    /// check (`requestAccess` member fact).
    pub team_id: Option<String>,
    pub assignee_user_id: Option<String>,
    pub approval_json: String,
    /// Exact retained guard tuple `(id, company, branch, department,
    /// version, state, evidence_version, items_json)`; revalidate it (or
    /// the equivalent `records_guard_employee_request_version` binds
    /// `[id, company_id, version, state, evidence_version]`) after
    /// deferred effects before relying on these facts.
    pub guard: EmployeeRequestGuard,
}

impl EmployeeRequestAttachmentFacts {
    pub fn from_row(row: &EmployeeRequestRow) -> Self {
        Self {
            id: row.id.clone(),
            company_id: row.company_id.clone(),
            branch_id: row.branch_id.clone(),
            department_id: row.department_id.clone(),
            kind: row.kind.clone(),
            category: row.category.clone(),
            state: row.state.clone(),
            version: row.version,
            evidence_version: row.evidence_version,
            requester_user_id: row.requester_user_id.clone(),
            created_by: row.created_by.clone(),
            team_id: row.team_id.clone(),
            assignee_user_id: row.assignee_user_id.clone(),
            approval_json: row.approval_json.clone(),
            guard: guard_for(row),
        }
    }

    /// The `decision` string retained in `approval_json`, parsed exactly
    /// as the retained readers do. Malformed JSON fails closed.
    pub fn approval_decision(&self) -> Result<String, BusinessError> {
        approval_decision_str(&self.approval_json)
    }

    /// Pure retained upload policy (`employeeRequestUpload` in
    /// `application/employee-requests.ts`, as projected natively):
    /// the owner may add evidence while the request is editable
    /// (`draft`/`returned`), the assigned handler while work is queued,
    /// in progress or waiting on the requester, and the owner may reply
    /// while waiting. `own` is requester-or-creator under the caller's
    /// same-person identity semantics; `assigned` is team membership plus
    /// the caller being the retained assignee. An actor with none of
    /// edit/work/reply — including a pure approver — is locked.
    pub fn upload_policy(
        &self,
        own: bool,
        assigned: bool,
    ) -> Result<AttachmentUploadPolicy, BusinessError> {
        let can_edit = own && EDITABLE_STATES.contains(&self.state.as_str());
        let can_work = assigned && WORK_STATES.contains(&self.state.as_str());
        let can_reply = own && self.state == "waiting_requester";
        if !can_edit && !can_work && !can_reply {
            return Err(evidence_locked());
        }
        let allowed_purpose = if can_edit {
            "request_evidence"
        } else {
            "fulfillment"
        };
        let allowed_purposes: &'static [&'static str] =
            if can_edit && self.category == "it" {
                &["request_evidence", "it_request_evidence"]
            } else if can_edit {
                &["request_evidence"]
            } else {
                &["fulfillment"]
            };
        Ok(AttachmentUploadPolicy {
            can_edit,
            can_work,
            can_reply,
            allowed_purpose,
            allowed_purposes,
        })
    }

    /// [`Self::upload_policy`] plus the retained purpose check: a supplied
    /// purpose outside the stage's allowed purposes fails with
    /// `EVIDENCE_PURPOSE_INVALID` (`Use <allowed purpose> for this stage.`).
    /// A non-read attachment operation must run this check; a plain
    /// content *read* does not (retained Files policy only invokes the
    /// upload branch for non-read operations), but should still run
    /// [`require_registered_attachment_purpose`] on the linked purpose.
    pub fn require_upload_purpose(
        &self,
        own: bool,
        assigned: bool,
        purpose: Option<&str>,
    ) -> Result<AttachmentUploadPolicy, BusinessError> {
        let policy = self.upload_policy(own, assigned)?;
        if let Some(purpose) = purpose
            && !policy.allowed_purposes.contains(&purpose)
        {
            return Err(purpose_invalid(policy.allowed_purpose));
        }
        Ok(policy)
    }
}

/// Typed projection of the retained native `uploadPolicy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AttachmentUploadPolicy {
    pub can_edit: bool,
    pub can_work: bool,
    pub can_reply: bool,
    pub allowed_purpose: &'static str,
    pub allowed_purposes: &'static [&'static str],
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "REQUEST_ATTACHMENT_INVALID",
        "Choose one to twenty bounded file sets for this request action.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_submit_and_resolve_bind_bounded_sets() {
        let ids = vec!["set-1".to_owned()];
        assert_eq!(AttachmentAction::parse("submit", &ids).unwrap(), Some(AttachmentAction::Submit));
        assert_eq!(AttachmentAction::parse("resolve", &ids).unwrap(), Some(AttachmentAction::Resolve));
        assert_eq!(AttachmentAction::parse("approve", &[]).unwrap(), None);
        assert!(AttachmentAction::parse("approve", &ids).is_err());
        assert!(AttachmentAction::parse("submit", &vec!["".to_owned()]).is_err());
        let many: Vec<_> = (0..MAX_ATTACHMENT_SETS + 1).map(|i| format!("set-{i}")).collect();
        assert!(AttachmentAction::parse("submit", &many).is_err());
    }

    #[test]
    fn set_id_bound_counts_unicode_scalars() {
        let at_bound = vec!["\u{00e9}".repeat(MAX_SET_ID_BYTES)];
        assert_eq!(
            AttachmentAction::parse("submit", &at_bound).unwrap(),
            Some(AttachmentAction::Submit)
        );
        let wide = vec!["\u{1f600}".repeat(MAX_SET_ID_BYTES)];
        assert!(AttachmentAction::parse("submit", &wide).is_ok());
        let over_bound = vec!["\u{00e9}".repeat(MAX_SET_ID_BYTES + 1)];
        assert!(AttachmentAction::parse("submit", &over_bound).is_err());
    }

    #[test]
    fn contract_values_match_retained_employee_request_policy() {
        assert_eq!(AttachmentAction::Submit.binding_type(), "request_submission");
        assert_eq!(AttachmentAction::Resolve.binding_type(), "request_fulfillment");
        assert_eq!(AttachmentAction::Submit.component_ref(), "request:submit");
        assert_eq!(AttachmentAction::Resolve.component_ref(), "request:resolve");
        assert_eq!(AttachmentAction::Submit.purposes(), &["request_evidence", "it_request_evidence"]);
        assert_eq!(AttachmentAction::Resolve.purposes(), &["fulfillment"]);
        assert_eq!(binding_id("request-1", AttachmentAction::Submit, 2), "request-1:submit:2");
    }

    fn make_facts(state: &str, category: &str) -> EmployeeRequestAttachmentFacts {
        EmployeeRequestAttachmentFacts::from_row(&EmployeeRequestRow {
            id: "request-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: Some("dept".into()),
            kind: "service".into(),
            category: category.into(),
            state: state.into(),
            version: 3,
            evidence_version: 2,
            items_json: "[]".into(),
            approval_json: "{\"decision\":\"pending\"}".into(),
            title: "Help".into(),
            currency: "".into(),
            requester_user_id: "requester".into(),
            created_by: "creator".into(),
            team_id: Some("team".into()),
            assignee_user_id: Some("handler".into()),
            purchase_order_id: None,
            updated_at: 42,
            needed_date: None,
            blocked_reason: None,
        })
    }

    #[test]
    fn facts_carry_the_scope_version_and_evidence_guard_tuple() {
        let facts = make_facts("in_progress", "it");
        assert_eq!(facts.company_id, "company");
        assert_eq!(facts.branch_id.as_deref(), Some("branch"));
        assert_eq!(facts.department_id.as_deref(), Some("dept"));
        assert_eq!(facts.version, 3);
        assert_eq!(facts.evidence_version, 2);
        assert_eq!(facts.guard.version, 3);
        assert_eq!(facts.guard.state, "in_progress");
        assert_eq!(facts.guard.evidence_version, 2);
        assert_eq!(facts.guard.items_json, "[]");
        assert_eq!(facts.approval_decision().unwrap(), "pending");
        let mut malformed = make_facts("draft", "it");
        malformed.approval_json = "not json".into();
        assert_eq!(
            malformed.approval_decision().unwrap_err().code,
            "REQUEST_SOURCE_INVALID"
        );
    }

    #[test]
    fn upload_policy_matches_the_retained_edit_work_reply_stages() {
        // Owner preparing an editable IT request: request evidence purposes.
        let policy = make_facts("draft", "it").upload_policy(true, false).unwrap();
        assert!(policy.can_edit && !policy.can_work && !policy.can_reply);
        assert_eq!(policy.allowed_purpose, "request_evidence");
        assert_eq!(
            policy.allowed_purposes,
            &["request_evidence", "it_request_evidence"]
        );
        // Owner preparing a non-IT request: only the primary purpose.
        let policy = make_facts("returned", "purchasing").upload_policy(true, false).unwrap();
        assert_eq!(policy.allowed_purposes, &["request_evidence"]);
        // Assigned handler carrying out work: fulfillment only.
        let policy = make_facts("in_progress", "it").upload_policy(false, true).unwrap();
        assert!(!policy.can_edit && policy.can_work && !policy.can_reply);
        assert_eq!(policy.allowed_purpose, "fulfillment");
        assert_eq!(policy.allowed_purposes, &["fulfillment"]);
        // Owner replying while waiting on the requester: fulfillment.
        let policy = make_facts("waiting_requester", "it").upload_policy(true, false).unwrap();
        assert!(!policy.can_edit && !policy.can_work && policy.can_reply);
        assert_eq!(policy.allowed_purpose, "fulfillment");
    }

    #[test]
    fn upload_policy_locks_approvers_strangers_and_terminal_stages() {
        // A pure approver (neither own nor assigned) cannot add evidence,
        // even while the request awaits their decision.
        let locked = make_facts("awaiting_approval", "it").upload_policy(false, false).unwrap_err();
        assert_eq!(locked.kind, FailureKind::Forbidden);
        assert_eq!(locked.code, "REQUEST_EVIDENCE_LOCKED");
        // Assigned but wrong stage, and owner after resolution, are locked.
        assert_eq!(
            make_facts("resolved", "it").upload_policy(false, true).unwrap_err().code,
            "REQUEST_EVIDENCE_LOCKED"
        );
        assert_eq!(
            make_facts("closed", "it").upload_policy(true, true).unwrap_err().code,
            "REQUEST_EVIDENCE_LOCKED"
        );
        // Assigned handler in a work state is not locked by awaiting copy.
        assert!(make_facts("queued", "equipment").upload_policy(false, true).is_ok());
    }

    #[test]
    fn purpose_check_rejects_off_stage_purposes_with_the_retained_message() {
        let facts = make_facts("draft", "it");
        assert!(facts
            .require_upload_purpose(true, false, Some("it_request_evidence"))
            .is_ok());
        assert!(facts.require_upload_purpose(true, false, None).is_ok());
        let denied = facts
            .require_upload_purpose(true, false, Some("fulfillment"))
            .unwrap_err();
        assert_eq!(denied.kind, FailureKind::InvalidInput);
        assert_eq!(denied.code, "EVIDENCE_PURPOSE_INVALID");
        assert_eq!(denied.message, "Use request evidence for this stage.");
        let denied = make_facts("in_progress", "it")
            .require_upload_purpose(false, true, Some("request_evidence"))
            .unwrap_err();
        assert_eq!(denied.code, "EVIDENCE_PURPOSE_INVALID");
        assert_eq!(denied.message, "Use fulfillment for this stage.");
    }

    #[test]
    fn only_registered_employee_request_purposes_pass_the_read_gate() {
        for purpose in REGISTERED_PURPOSES {
            assert!(is_registered_attachment_purpose(purpose));
            assert!(require_registered_attachment_purpose(purpose).is_ok());
        }
        for purpose in ["", "bogus", "Request_Evidence", "support_evidence"] {
            assert!(!is_registered_attachment_purpose(purpose));
            let denied = require_registered_attachment_purpose(purpose).unwrap_err();
            assert_eq!(denied.kind, FailureKind::InvalidInput);
            assert_eq!(denied.code, "ATTACHMENT_POLICY_UNKNOWN");
        }
    }
}
