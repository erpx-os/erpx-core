//! Portable Workflow approval oversight reads.
//!
//! This slice owns the bounded open-approval queue and the immutable approval
//! evidence read used by approval administration. It returns only Workflow
//! approval rows and the command receipt/audit/outbox rows linked by their
//! approval decisions. Business-record state, staff authority and names remain
//! owner ports resolved by composition; no business row is read or written here.
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use serde::Serialize;
use std::collections::BTreeSet;

pub const MAX_QUEUE: usize = 50;
pub const MAX_STEPS: usize = 64;
pub const MAX_HISTORY: usize = 512;
pub const MAX_RECEIPTS: usize = 512;
pub const MAX_AUDIT: usize = 1_024;
pub const MAX_OUTBOX: usize = 512;
pub const MAX_TEXT: usize = 64 * 1024;
pub const MAX_REASON: usize = 2_000;

fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}
pub fn permission_required() -> BusinessError {
    forbidden(
        "APPROVAL_EVIDENCE_PERMISSION_REQUIRED",
        "Your selected role does not grant approval administration.",
    )
}
pub fn scope_forbidden() -> BusinessError {
    forbidden(
        "APPROVAL_EVIDENCE_SCOPE_FORBIDDEN",
        "Approval evidence is available only in a Holding-wide Company context.",
    )
}
pub fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "APPROVAL_EVIDENCE_REQUEST_INVALID",
        "Review the approval evidence request and try again.",
    )
}
pub fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "APPROVAL_EVIDENCE_SOURCE_INVALID",
        "The approval evidence source is not available.",
    )
}
pub fn readback_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "APPROVAL_EVIDENCE_READBACK_INVALID",
        "The approval evidence was not persisted as expected.",
    )
}
pub fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "APPROVAL_EVIDENCE_NOT_FOUND",
        "No approval evidence exists for this Company record.",
    )
}

/// Current render authority captured by composition. This is not a grant: the
/// composition backend resolves the live Account/assignment and the owner read
/// revalidates the Company, Holding scope and administration permission.
#[derive(Clone, Debug)]
pub struct ApprovalOversightActor {
    pub user_id: UserId,
    pub holding_id: HoldingId,
    pub company_id: CompanyId,
    pub branch_id: Option<RecordId>,
    pub department_id: Option<RecordId>,
    pub assignment_id: AssignmentId,
    pub scope_kind: String,
    pub permissions: Vec<String>,
}

impl ApprovalOversightActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    pub fn require_read(&self) -> Result<(), BusinessError> {
        if !self.has("organization.manage") {
            return Err(permission_required());
        }
        if self.scope_kind != "holding" || self.branch_id.is_some() || self.department_id.is_some()
        {
            return Err(scope_forbidden());
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalKind {
    Expense,
    Leave,
    LeaveCancellation,
    Task,
    Overtime,
}

impl ApprovalKind {
    pub fn parse(value: &str) -> Result<Self, BusinessError> {
        match value {
            "expense" => Ok(Self::Expense),
            "leave" => Ok(Self::Leave),
            "leave_cancellation" => Ok(Self::LeaveCancellation),
            "task" => Ok(Self::Task),
            "overtime" => Ok(Self::Overtime),
            _ => Err(request_invalid()),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Expense => "expense",
            Self::Leave => "leave",
            Self::LeaveCancellation => "leave_cancellation",
            Self::Task => "task",
            Self::Overtime => "overtime",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ApprovalEvidenceQuery {
    pub kind: ApprovalKind,
    pub record_id: String,
}

impl ApprovalEvidenceQuery {
    pub fn new(kind: &str, record_id: &str) -> Result<Self, BusinessError> {
        let kind = ApprovalKind::parse(kind)?;
        if record_id.is_empty() || record_id.chars().count() > 200 || !valid_identifier(record_id) {
            return Err(request_invalid());
        }
        RecordId::new(record_id.to_owned()).map_err(|_| request_invalid())?;
        Ok(Self {
            kind,
            record_id: record_id.to_owned(),
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ApprovalQueueRow {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub record_type: String,
    pub record_id: String,
    pub state: String,
    pub blocked_reason: Option<String>,
    pub version: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ApprovalQueue {
    pub evaluated_at: i64,
    pub approvals: Vec<ApprovalQueueRow>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ApprovalEvidenceInstance {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub record_type: String,
    pub record_id: String,
    pub phase: String,
    pub cycle: i64,
    pub requester_user_id: String,
    pub assignee_user_id: Option<String>,
    pub state: String,
    pub current_step: i64,
    pub blocked_reason: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ApprovalEvidenceStep {
    pub id: String,
    pub instance_id: String,
    pub ordinal: i64,
    pub approver_user_id: String,
    pub authority: String,
    pub state: String,
    pub approver_pool_json: Option<String>,
    pub required_role: Option<String>,
    pub stage: Option<String>,
    pub route_snapshot_json: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ApprovalEvidenceDecision {
    pub id: String,
    pub instance_id: String,
    pub step_id: Option<String>,
    pub action: String,
    pub actor_user_id: String,
    pub previous_approver_user_id: Option<String>,
    pub approver_user_id: Option<String>,
    pub reason: String,
    pub reviewed_version: i64,
    pub command_id: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ApprovalCommandReceipt {
    pub command_id: String,
    pub operation: String,
    pub actor_id: String,
    pub record_id: String,
    pub request_hash: String,
    pub result_json: Option<String>,
    pub created_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ApprovalAuditEvent {
    pub id: String,
    pub command_id: String,
    pub actor_id: String,
    pub assignment_id: String,
    pub action: String,
    pub record_type: String,
    pub record_id: String,
    pub record_version: i64,
    pub purpose: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ApprovalOutboxEvent {
    pub id: String,
    pub command_id: String,
    pub event_type: String,
    pub aggregate_type: String,
    pub aggregate_id: String,
    pub aggregate_version: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ApprovalEvidence {
    pub instance: ApprovalEvidenceInstance,
    pub steps: Vec<ApprovalEvidenceStep>,
    pub history: Vec<ApprovalEvidenceDecision>,
    pub receipts: Vec<ApprovalCommandReceipt>,
    pub audit: Vec<ApprovalAuditEvent>,
    pub outbox: Vec<ApprovalOutboxEvent>,
}

fn valid_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && value
            .chars()
            .all(|character| !character.is_control() && !character.is_whitespace())
}
fn valid_optional_identifier(value: &Option<String>) -> bool {
    value.as_deref().is_none_or(valid_identifier)
}
fn valid_reason(value: &str) -> bool {
    value.chars().count() <= MAX_REASON && !value.contains('\0')
}
fn valid_optional_reason(value: &Option<String>) -> bool {
    value.as_deref().is_none_or(valid_reason)
}
fn valid_json(value: &Option<String>) -> bool {
    value.as_deref().is_none_or(|value| {
        value.chars().count() <= MAX_TEXT && serde_json::from_str::<serde_json::Value>(value).is_ok()
    })
}
fn valid_pool(value: &Option<String>) -> bool {
    value.as_deref().is_none_or(|value| {
        value.chars().count() <= MAX_TEXT && serde_json::from_str::<Vec<String>>(value).is_ok()
    })
}
fn valid_timestamp(value: i64) -> bool {
    (0..=9_007_199_254_740_991).contains(&value)
}
fn valid_version(value: i64) -> bool {
    (1..=9_007_199_254_740_991).contains(&value)
}
fn valid_counter(value: i64) -> bool {
    (0..=9_007_199_254_740_991).contains(&value)
}
fn valid_hash(value: &str) -> bool {
    value.chars().count() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}
fn valid_kind(value: &str) -> bool {
    matches!(
        value,
        "expense" | "leave" | "leave_cancellation" | "task" | "overtime"
    )
}
fn valid_phase(value: &str) -> bool {
    matches!(value, "request" | "start" | "completion")
}
fn valid_instance_state(value: &str) -> bool {
    matches!(
        value,
        "pending" | "blocked" | "approved" | "rejected" | "cancelled" | "superseded"
    )
}
fn valid_step_state(value: &str) -> bool {
    matches!(value, "pending" | "approved" | "rejected")
}
fn valid_authority(value: &str) -> bool {
    matches!(value, "named" | "department" | "hr_admin" | "holding_owner")
}
fn valid_action(value: &str) -> bool {
    matches!(
        value,
        "approve" | "reject" | "cancel" | "revise" | "reroute" | "initialize" | "override"
    )
}
fn non_increasing(values: impl Iterator<Item = i64>) -> bool {
    let mut previous = i64::MAX;
    for value in values {
        if value > previous {
            return false;
        }
        previous = value;
    }
    true
}
fn increasing(values: impl Iterator<Item = i64>) -> bool {
    let mut previous = -1;
    for value in values {
        if value < previous {
            return false;
        }
        previous = value;
    }
    true
}

fn covers_scope(
    actor: &ApprovalOversightActor,
    branch_id: &Option<String>,
    department_id: &Option<String>,
) -> bool {
    match actor.scope_kind.as_str() {
        "holding" => actor.branch_id.is_none() && actor.department_id.is_none(),
        "branch" => match (&actor.branch_id, branch_id) {
            (Some(actor_branch), Some(row_branch)) => actor_branch.as_str() == row_branch,
            _ => false,
        },
        "department" => match (&actor.department_id, department_id) {
            (Some(actor_dept), Some(row_dept)) => actor_dept.as_str() == row_dept,
            _ => false,
        },
        _ => false,
    }
}

pub fn validate_queue(
    rows: Vec<ApprovalQueueRow>,
    actor: &ApprovalOversightActor,
) -> Result<ApprovalQueue, BusinessError> {
    if rows.len() > MAX_QUEUE {
        return Err(source_invalid());
    }
    let mut ids = BTreeSet::new();
    let mut records = BTreeSet::new();
    for row in &rows {
        if row.company_id != actor.company_id.as_str()
            || !covers_scope(actor, &row.branch_id, &row.department_id)
            || !valid_identifier(&row.id)
            || !valid_kind(&row.record_type)
            || !valid_identifier(&row.record_id)
            || !matches!(row.state.as_str(), "pending" | "blocked")
            || !valid_version(row.version)
            || !valid_timestamp(row.created_at)
            || !valid_optional_identifier(&row.branch_id)
            || !valid_optional_identifier(&row.department_id)
            || (row.state == "blocked" && row.blocked_reason.as_deref().is_none_or(str::is_empty))
            || !valid_optional_reason(&row.blocked_reason)
        {
            return Err(source_invalid());
        }
        if !ids.insert(row.id.clone())
            || !records.insert((row.record_type.clone(), row.record_id.clone()))
        {
            return Err(source_invalid());
        }
    }
    if !non_increasing(rows.iter().map(|row| row.created_at)) {
        return Err(source_invalid());
    }
    Ok(ApprovalQueue {
        evaluated_at: 0,
        approvals: rows,
    })
}

fn validate_instance(
    instance: &ApprovalEvidenceInstance,
    actor: &ApprovalOversightActor,
    query: &ApprovalEvidenceQuery,
) -> Result<(), BusinessError> {
    if instance.company_id != actor.company_id.as_str()
        || !covers_scope(actor, &instance.branch_id, &instance.department_id)
        || instance.record_type != query.kind.as_str()
        || instance.record_id != query.record_id
        || !valid_identifier(&instance.id)
        || !valid_optional_identifier(&instance.branch_id)
        || !valid_optional_identifier(&instance.department_id)
        || !valid_phase(&instance.phase)
        || !valid_counter(instance.cycle)
        || !valid_identifier(&instance.requester_user_id)
        || !valid_optional_identifier(&instance.assignee_user_id)
        || !valid_instance_state(&instance.state)
        || !valid_counter(instance.current_step)
        || !valid_version(instance.version)
        || !valid_timestamp(instance.created_at)
        || !valid_timestamp(instance.updated_at)
        || !valid_optional_reason(&instance.blocked_reason)
        || (instance.state == "blocked"
            && instance.blocked_reason.as_deref().is_none_or(str::is_empty))
    {
        return Err(source_invalid());
    }
    Ok(())
}

fn validate_steps(
    steps: &[ApprovalEvidenceStep],
    instance: &ApprovalEvidenceInstance,
) -> Result<(), BusinessError> {
    if steps.len() > MAX_STEPS {
        return Err(source_invalid());
    }
    let mut ids = BTreeSet::new();
    let mut ordinals = BTreeSet::new();
    let mut previous = -1;
    for step in steps {
        if step.instance_id != instance.id
            || !valid_identifier(&step.id)
            || !valid_counter(step.ordinal)
            || step.ordinal < previous
            || !valid_identifier(&step.approver_user_id)
            || !valid_authority(&step.authority)
            || !valid_step_state(&step.state)
            || !valid_pool(&step.approver_pool_json)
            || !valid_json(&step.route_snapshot_json)
            || !step
                .required_role
                .as_deref()
                .is_none_or(|value| value.chars().count() <= 200 && !value.contains('\0'))
            || !step
                .stage
                .as_deref()
                .is_none_or(|value| value.chars().count() <= 200 && !value.contains('\0'))
            || !ids.insert(step.id.clone())
            || !ordinals.insert(step.ordinal)
        {
            return Err(source_invalid());
        }
        previous = step.ordinal;
    }
    Ok(())
}

fn validate_history(
    history: &[ApprovalEvidenceDecision],
    instance: &ApprovalEvidenceInstance,
) -> Result<(), BusinessError> {
    if history.len() > MAX_HISTORY {
        return Err(source_invalid());
    }
    let mut ids = BTreeSet::new();
    let mut commands = BTreeSet::new();
    if !increasing(history.iter().map(|decision| decision.created_at)) {
        return Err(source_invalid());
    }
    for decision in history {
        if decision.instance_id != instance.id
            || !valid_identifier(&decision.id)
            || !valid_optional_identifier(&decision.step_id)
            || !valid_action(&decision.action)
            || !valid_identifier(&decision.actor_user_id)
            || !valid_optional_identifier(&decision.previous_approver_user_id)
            || !valid_optional_identifier(&decision.approver_user_id)
            || !valid_reason(&decision.reason)
            || !valid_counter(decision.reviewed_version)
            || !valid_identifier(&decision.command_id)
            || !valid_timestamp(decision.created_at)
            || !ids.insert(decision.id.clone())
        {
            return Err(source_invalid());
        }
        commands.insert(decision.command_id.clone());
    }
    if commands.len() > MAX_RECEIPTS {
        return Err(source_invalid());
    }
    Ok(())
}

fn validate_receipts(
    receipts: &[ApprovalCommandReceipt],
    instance: &ApprovalEvidenceInstance,
    command_ids: &BTreeSet<String>,
) -> Result<(), BusinessError> {
    if receipts.len() > MAX_RECEIPTS {
        return Err(source_invalid());
    }
    let mut ids = BTreeSet::new();
    if !increasing(receipts.iter().map(|receipt| receipt.created_at)) {
        return Err(source_invalid());
    }
    for receipt in receipts {
        if !command_ids.contains(&receipt.command_id)
            || !valid_identifier(&receipt.command_id)
            || !valid_identifier(&receipt.operation)
            || !valid_identifier(&receipt.actor_id)
            || receipt.record_id != instance.record_id
            || !valid_hash(&receipt.request_hash)
            || !valid_json(&receipt.result_json)
            || !valid_timestamp(receipt.created_at)
            || !ids.insert(receipt.command_id.clone())
        {
            return Err(source_invalid());
        }
    }
    Ok(())
}

fn validate_audit(
    audit: &[ApprovalAuditEvent],
    instance: &ApprovalEvidenceInstance,
    command_ids: &BTreeSet<String>,
) -> Result<(), BusinessError> {
    if audit.len() > MAX_AUDIT {
        return Err(source_invalid());
    }
    let mut ids = BTreeSet::new();
    if !increasing(audit.iter().map(|event| event.created_at)) {
        return Err(source_invalid());
    }
    for event in audit {
        if !command_ids.contains(&event.command_id)
            || !valid_identifier(&event.id)
            || !valid_identifier(&event.command_id)
            || !valid_identifier(&event.actor_id)
            || !valid_identifier(&event.assignment_id)
            || !valid_identifier(&event.action)
            || event.record_id != instance.record_id
            || !valid_counter(event.record_version)
            || !valid_identifier(&event.purpose)
            || !valid_timestamp(event.created_at)
            || !ids.insert(event.id.clone())
        {
            return Err(source_invalid());
        }
    }
    Ok(())
}

fn validate_outbox(
    outbox: &[ApprovalOutboxEvent],
    instance: &ApprovalEvidenceInstance,
    command_ids: &BTreeSet<String>,
) -> Result<(), BusinessError> {
    if outbox.len() > MAX_OUTBOX {
        return Err(source_invalid());
    }
    let mut ids = BTreeSet::new();
    if !increasing(outbox.iter().map(|event| event.created_at)) {
        return Err(source_invalid());
    }
    for event in outbox {
        if !command_ids.contains(&event.command_id)
            || !valid_identifier(&event.id)
            || !valid_identifier(&event.command_id)
            || !valid_identifier(&event.event_type)
            || !valid_identifier(&event.aggregate_type)
            || event.aggregate_id != instance.record_id
            || !valid_counter(event.aggregate_version)
            || !valid_timestamp(event.created_at)
            || !ids.insert(event.id.clone())
        {
            return Err(source_invalid());
        }
    }
    Ok(())
}

pub fn validate_evidence(
    evidence: ApprovalEvidence,
    actor: &ApprovalOversightActor,
    query: &ApprovalEvidenceQuery,
) -> Result<ApprovalEvidence, BusinessError> {
    validate_instance(&evidence.instance, actor, query)?;
    validate_steps(&evidence.steps, &evidence.instance)?;
    validate_history(&evidence.history, &evidence.instance)?;
    let command_ids = evidence
        .history
        .iter()
        .map(|decision| decision.command_id.clone())
        .collect::<BTreeSet<_>>();
    validate_receipts(&evidence.receipts, &evidence.instance, &command_ids)?;
    validate_audit(&evidence.audit, &evidence.instance, &command_ids)?;
    validate_outbox(&evidence.outbox, &evidence.instance, &command_ids)?;
    Ok(evidence)
}

pub fn validate_actor(actor: &ApprovalOversightActor) -> Result<(), BusinessError> {
    actor.require_read()?;
    if !valid_identifier(actor.user_id.as_str())
        || !valid_identifier(actor.holding_id.as_str())
        || !valid_identifier(actor.company_id.as_str())
        || !valid_identifier(actor.assignment_id.as_str())
        || !valid_optional_identifier(&actor.branch_id.as_ref().map(|id| id.as_str().to_owned()))
        || !valid_optional_identifier(
            &actor
                .department_id
                .as_ref()
                .map(|id| id.as_str().to_owned()),
        )
        || actor.permissions.len() > 512
        || actor
            .permissions
            .iter()
            .any(|permission| !valid_identifier(permission))
    {
        return Err(request_invalid());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_bounds_count_unicode_scalars() {
        assert!(valid_identifier(&"é".repeat(200)));
        assert!(!valid_identifier(&"é".repeat(201)));
        assert!(valid_reason(&"é".repeat(MAX_REASON)));
        assert!(!valid_reason(&"é".repeat(MAX_REASON + 1)));
        assert!(valid_hash(&"f".repeat(64)));
        assert!(!valid_hash(&"é".repeat(64)));
    }

    fn oversight_actor() -> ApprovalOversightActor {
        ApprovalOversightActor {
            user_id: UserId::new("oversight-admin").unwrap(),
            holding_id: HoldingId::new("h001").unwrap(),
            company_id: CompanyId::new("company-a").unwrap(),
            branch_id: None,
            department_id: None,
            assignment_id: AssignmentId::new("assignment-oversight").unwrap(),
            scope_kind: "holding".into(),
            permissions: vec!["organization.manage".into()],
        }
    }

    fn actor_bearing_evidence(company_id: &str) -> ApprovalEvidence {
        ApprovalEvidence {
            instance: ApprovalEvidenceInstance {
                id: "approval-1".into(),
                company_id: company_id.into(),
                branch_id: None,
                department_id: None,
                record_type: "expense".into(),
                record_id: "expense-1".into(),
                phase: "request".into(),
                cycle: 1,
                requester_user_id: "requester-a".into(),
                assignee_user_id: Some("assignee-a".into()),
                state: "pending".into(),
                current_step: 0,
                blocked_reason: None,
                version: 2,
                created_at: 100,
                updated_at: 200,
            },
            steps: vec![ApprovalEvidenceStep {
                id: "step-0".into(),
                instance_id: "approval-1".into(),
                ordinal: 0,
                approver_user_id: "approver-a".into(),
                authority: "named".into(),
                state: "pending".into(),
                approver_pool_json: Some("[\"approver-a\",\"approver-b\"]".into()),
                required_role: None,
                stage: None,
                route_snapshot_json: None,
            }],
            history: vec![ApprovalEvidenceDecision {
                id: "decision-1".into(),
                instance_id: "approval-1".into(),
                step_id: None,
                action: "initialize".into(),
                actor_user_id: "actor-a".into(),
                previous_approver_user_id: Some("previous-a".into()),
                approver_user_id: Some("approver-a".into()),
                reason: "Initialize route".into(),
                reviewed_version: 1,
                command_id: "approval:initialize:1".into(),
                created_at: 110,
            }],
            receipts: vec![ApprovalCommandReceipt {
                command_id: "approval:initialize:1".into(),
                operation: "approval.initialize".into(),
                actor_id: "actor-a".into(),
                record_id: "expense-1".into(),
                request_hash: "a".repeat(64),
                result_json: Some("{\"state\":\"pending\"}".into()),
                created_at: 110,
            }],
            audit: vec![ApprovalAuditEvent {
                id: "audit-1".into(),
                command_id: "approval:initialize:1".into(),
                actor_id: "actor-a".into(),
                assignment_id: "assignment-a".into(),
                action: "approval.initialize".into(),
                record_type: "expense_approval".into(),
                record_id: "expense-1".into(),
                record_version: 1,
                purpose: "approval.initialize".into(),
                created_at: 110,
            }],
            outbox: vec![ApprovalOutboxEvent {
                id: "outbox-1".into(),
                command_id: "approval:initialize:1".into(),
                event_type: "approval.initialize".into(),
                aggregate_type: "expense_approval".into(),
                aggregate_id: "expense-1".into(),
                aggregate_version: 1,
                created_at: 110,
            }],
        }
    }

    #[test]
    fn cross_company_evidence_with_actor_details_is_rejected() {
        let oversight = oversight_actor();
        let query = ApprovalEvidenceQuery::new("expense", "expense-1").unwrap();
        let own = validate_evidence(actor_bearing_evidence("company-a"), &oversight, &query)
            .unwrap();
        assert_eq!(own.instance.requester_user_id, "requester-a");
        assert_eq!(own.history[0].actor_user_id, "actor-a");
        let error = validate_evidence(actor_bearing_evidence("company-b"), &oversight, &query)
            .unwrap_err();
        assert_eq!(error.code, "APPROVAL_EVIDENCE_SOURCE_INVALID");
    }

    #[test]
    fn cross_company_queue_row_is_rejected() {
        let oversight = oversight_actor();
        let own = validate_queue(
            vec![ApprovalQueueRow {
                id: "approval-1".into(),
                company_id: "company-a".into(),
                branch_id: None,
                department_id: None,
                record_type: "expense".into(),
                record_id: "expense-1".into(),
                state: "pending".into(),
                blocked_reason: None,
                version: 1,
                created_at: 100,
            }],
            &oversight,
        )
        .unwrap();
        assert_eq!(own.approvals.len(), 1);
        let error = validate_queue(
            vec![ApprovalQueueRow {
                id: "approval-1".into(),
                company_id: "company-b".into(),
                branch_id: None,
                department_id: None,
                record_type: "expense".into(),
                record_id: "expense-1".into(),
                state: "pending".into(),
                blocked_reason: None,
                version: 1,
                created_at: 100,
            }],
            &oversight,
        )
        .unwrap_err();
        assert_eq!(error.code, "APPROVAL_EVIDENCE_SOURCE_INVALID");
    }

    fn scoped_row(branch_id: Option<&str>, department_id: Option<&str>) -> ApprovalQueueRow {
        ApprovalQueueRow {
            id: "approval-1".into(),
            company_id: "company-a".into(),
            branch_id: branch_id.map(str::to_owned),
            department_id: department_id.map(str::to_owned),
            record_type: "expense".into(),
            record_id: "expense-1".into(),
            state: "pending".into(),
            blocked_reason: None,
            version: 1,
            created_at: 100,
        }
    }

    #[test]
    fn out_of_scope_queue_and_evidence_are_rejected() {
        let mut branch_actor = oversight_actor();
        branch_actor.scope_kind = "branch".into();
        branch_actor.branch_id = Some(RecordId::new("branch-1").unwrap());
        assert!(validate_queue(vec![scoped_row(Some("branch-1"), None)], &branch_actor).is_ok());
        assert_eq!(
            validate_queue(vec![scoped_row(Some("branch-2"), None)], &branch_actor)
                .unwrap_err()
                .code,
            "APPROVAL_EVIDENCE_SOURCE_INVALID"
        );
        assert_eq!(
            validate_queue(vec![scoped_row(None, None)], &branch_actor)
                .unwrap_err()
                .code,
            "APPROVAL_EVIDENCE_SOURCE_INVALID"
        );

        let mut dept_actor = oversight_actor();
        dept_actor.scope_kind = "department".into();
        dept_actor.department_id = Some(RecordId::new("dept-1").unwrap());
        assert!(
            validate_queue(vec![scoped_row(Some("branch-9"), Some("dept-1"))], &dept_actor)
                .is_ok()
        );
        assert_eq!(
            validate_queue(vec![scoped_row(Some("branch-9"), Some("dept-2"))], &dept_actor)
                .unwrap_err()
                .code,
            "APPROVAL_EVIDENCE_SOURCE_INVALID"
        );

        assert!(validate_queue(vec![scoped_row(Some("branch-2"), Some("dept-2"))], &oversight_actor()).is_ok());

        let query = ApprovalEvidenceQuery::new("expense", "expense-1").unwrap();
        let mut foreign_branch = actor_bearing_evidence("company-a");
        foreign_branch.instance.branch_id = Some("branch-2".into());
        assert_eq!(
            validate_evidence(foreign_branch, &branch_actor, &query)
                .unwrap_err()
                .code,
            "APPROVAL_EVIDENCE_SOURCE_INVALID"
        );
        let mut own_branch = actor_bearing_evidence("company-a");
        own_branch.instance.branch_id = Some("branch-1".into());
        assert!(validate_evidence(own_branch, &branch_actor, &query).is_ok());
    }
}
