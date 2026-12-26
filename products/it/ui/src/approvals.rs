use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::{command_key, error_code, error_message, escape, valid_command_key};
use erpx_client::{Context, Transport};
use serde_json::Value;

use crate::port::{ItError, format_millis, people_text_ok};

pub(crate) const CSS: &str = concat!(include_str!("it.css"), include_str!("administration.css"));
const SIGN_IN_TEXT: &str = "Sign-in required — your session has expired, or this area is not open to your access. Sign in again, then try again. Approval administration also requires the organization.manage permission in a holding-wide Company context.";
const STALE_TEXT: &str =
    "Your work context changed while loading. Reload, then review the current approvals again.";
pub(crate) const CTX_HEADERS: [&str; 6] = [
    "x-erpx-context-company",
    "x-erpx-context-assignment",
    "x-erpx-context-revision",
    "x-erpx-context-assignment-version",
    "x-erpx-workspace-branch",
    "x-erpx-workspace-department",
];
pub(crate) const MAX_SAFE: i64 = 9_007_199_254_740_991;
pub const APPROVAL_KINDS: [&str; 5] =
    ["expense", "leave", "leave_cancellation", "task", "overtime"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QueueRow {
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalQueue {
    pub evaluated_at: i64,
    pub approvals: Vec<QueueRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceInstance {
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceStep {
    pub id: String,
    pub ordinal: i64,
    pub approver_user_id: String,
    pub authority: String,
    pub state: String,
    pub stage: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EvidenceDecision {
    pub id: String,
    pub action: String,
    pub actor_user_id: String,
    pub previous_approver_user_id: Option<String>,
    pub approver_user_id: Option<String>,
    pub reason: String,
    pub reviewed_version: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandReceipt {
    pub command_id: String,
    pub operation: String,
    pub actor_id: String,
    pub record_id: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditEvent {
    pub id: String,
    pub action: String,
    pub actor_id: String,
    pub record_type: String,
    pub record_id: String,
    pub record_version: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutboxEvent {
    pub id: String,
    pub command_id: String,
    pub event_type: String,
    pub aggregate_type: String,
    pub aggregate_id: String,
    pub aggregate_version: i64,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApprovalEvidence {
    pub evaluated_at: i64,
    pub instance: EvidenceInstance,
    pub steps: Vec<EvidenceStep>,
    pub history: Vec<EvidenceDecision>,
    pub receipts: Vec<CommandReceipt>,
    pub audit: Vec<AuditEvent>,
    pub outbox: Vec<OutboxEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RerouteInput {
    pub instance_id: String,
    pub record_id: String,
    pub expected_version: i64,
    pub instance_version: i64,
    pub approver_user_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RerouteReceipt {
    pub id: String,
    pub instance_id: String,
    pub version: i64,
}

pub type ApprovalFut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ItError>> + Send + 'a>>;

pub trait ApprovalPort: Send + Sync {
    fn list_queue<'a>(&'a self) -> ApprovalFut<'a, ApprovalQueue>;
    fn get_evidence<'a>(
        &'a self,
        kind: &'a str,
        record_id: &'a str,
    ) -> ApprovalFut<'a, ApprovalEvidence>;
    fn reroute_approval<'a>(
        &'a self,
        input: &'a RerouteInput,
        key: &'a str,
    ) -> ApprovalFut<'a, RerouteReceipt> {
        let _ = (input, key);
        Box::pin(async {
            Err(ItError::Invalid(
                "approval reroute is not available on this access path".to_owned(),
            ))
        })
    }
    fn scope_stamp(&self) -> String {
        String::new()
    }
}

pub struct HttpApprovalPort<T: Transport> {
    base: String,
    slug: String,
    headers: Vec<(String, String)>,
    context: Option<Context>,
    transport: T,
}

impl<T: Transport> HttpApprovalPort<T> {
    pub fn new(
        base_url: impl Into<String>,
        holding_slug: impl Into<String>,
        headers: Vec<(String, String)>,
        transport: T,
    ) -> Self {
        Self {
            base: base_url.into().trim_end_matches('/').to_owned(),
            slug: holding_slug.into(),
            headers,
            context: None,
            transport,
        }
    }

    pub fn with_context(mut self, context: Context) -> Self {
        self.context = Some(context);
        self
    }

    pub fn scope_stamp(&self) -> String {
        ctx_stamp(&self.slug, self.context.as_ref())
    }

    fn company(&self) -> Option<String> {
        self.context
            .as_ref()
            .map(|context| context.company().to_owned())
    }

    fn send_headers(&self) -> Vec<(String, String)> {
        ctx_headers(&self.headers, self.context.as_ref())
    }

    fn queue_url(&self) -> String {
        format!(
            "{}/api/v1/holdings/{}/workflow/approvals",
            self.base,
            escape(&self.slug)
        )
    }

    fn evidence_url(&self, kind: &str, record_id: &str) -> String {
        format!(
            "{}/{}/{}/evidence",
            self.queue_url(),
            escape(kind),
            escape(record_id)
        )
    }

    fn reroute_url(&self, instance_id: &str) -> String {
        format!(
            "{}/api/v1/holdings/{}/approvals/{}/reroute",
            self.base,
            escape(&self.slug),
            escape(instance_id)
        )
    }

    fn check_slug(&self) -> Result<(), ItError> {
        if self.slug.is_empty() {
            return Err(ItError::Invalid("holding slug is required".into()));
        }
        Ok(())
    }
}

impl<T: Transport + Send + Sync> ApprovalPort for HttpApprovalPort<T> {
    fn scope_stamp(&self) -> String {
        HttpApprovalPort::scope_stamp(self)
    }

    fn list_queue<'a>(&'a self) -> ApprovalFut<'a, ApprovalQueue> {
        Box::pin(async move {
            self.check_slug()?;
            let reply = self
                .transport
                .get(&self.queue_url(), &self.send_headers())
                .map_err(ItError::Unavailable)?;
            if (200..300).contains(&reply.status) {
                return parse_queue(&reply.body, self.company().as_deref());
            }
            if reply.status == 404
                && error_code(&reply.body).is_none()
                && error_message(&reply.body).is_none()
            {
                return Err(ItError::Unavailable(
                    "approval route is not available through the gateway; reload when the gateway route is active"
                        .into(),
                ));
            }
            Err(map_status(reply.status, &reply.body))
        })
    }

    fn get_evidence<'a>(
        &'a self,
        kind: &'a str,
        record_id: &'a str,
    ) -> ApprovalFut<'a, ApprovalEvidence> {
        Box::pin(async move {
            self.check_slug()?;
            if !evidence_query_ok(kind, record_id) {
                return Err(ItError::Invalid(
                    "approval kind or record is invalid".into(),
                ));
            }
            let reply = self
                .transport
                .get(&self.evidence_url(kind, record_id), &self.send_headers())
                .map_err(ItError::Unavailable)?;
            if (200..300).contains(&reply.status) {
                return parse_evidence(&reply.body, kind, record_id, self.company().as_deref());
            }
            if reply.status == 404
                && error_code(&reply.body).is_none()
                && error_message(&reply.body).is_none()
            {
                return Err(ItError::Unavailable(
                    "approval route is not available through the gateway; reload when the gateway route is active"
                        .into(),
                ));
            }
            Err(map_status(reply.status, &reply.body))
        })
    }

    fn reroute_approval<'a>(
        &'a self,
        input: &'a RerouteInput,
        key: &'a str,
    ) -> ApprovalFut<'a, RerouteReceipt> {
        Box::pin(async move {
            self.check_slug()?;
            check_reroute_input(input)?;
            if !valid_command_key(key) {
                return Err(ItError::Invalid("idempotency key is invalid".into()));
            }
            let body = serde_json::json!({
                "approverUserId": input.approver_user_id,
                "expectedVersion": input.expected_version,
                "instanceVersion": input.instance_version,
                "reason": input.reason.trim(),
            })
            .to_string();
            let mut headers = ctx_headers(&self.headers, self.context.as_ref());
            headers.retain(|(name, _)| {
                !name.eq_ignore_ascii_case("content-type")
                    && !name.eq_ignore_ascii_case("idempotency-key")
            });
            headers.push(("content-type".to_owned(), "application/json".to_owned()));
            headers.push(("idempotency-key".to_owned(), key.to_owned()));
            let reply = self
                .transport
                .post(&self.reroute_url(&input.instance_id), &headers, &body)
                .map_err(ItError::Uncertain)?;
            if (200..300).contains(&reply.status) {
                return parse_reroute_receipt(
                    &reply.body,
                    &input.instance_id,
                    &input.record_id,
                    input.expected_version,
                );
            }
            if reply.status >= 500 {
                return Err(reroute_uncertain());
            }
            Err(map_status(reply.status, &reply.body))
        })
    }
}

pub(crate) fn map_status(status: u16, body: &str) -> ItError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 => ItError::Unauthorized,
        403 => ItError::Denied(message),
        404 => ItError::NotFound,
        400 | 422
            if matches!(
                error_code(body).as_deref(),
                Some(
                    "APPROVAL_EVIDENCE_PERMISSION_REQUIRED"
                        | "APPROVAL_EVIDENCE_SCOPE_FORBIDDEN"
                        | "APPROVAL_EVIDENCE_SCOPE_REQUIRED"
                        | "COMPANY_READINESS_ACCESS_REQUIRED"
                        | "COMPANY_AUTHORITY_REQUIRED"
                )
            ) =>
        {
            ItError::Denied(message)
        }
        400 | 422 => ItError::Invalid(message),
        409 => ItError::Conflict(message),
        _ => ItError::Unavailable(message),
    }
}

fn bad() -> ItError {
    ItError::Unavailable("invalid approval evidence".into())
}

pub(crate) fn data_of(body: &str) -> Result<Value, ItError> {
    let root: Value =
        serde_json::from_str(body).map_err(|error| ItError::Unavailable(error.to_string()))?;
    root.get("data")
        .cloned()
        .ok_or_else(|| ItError::Unavailable("missing data envelope".into()))
}

pub(crate) fn ident(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value
            .chars()
            .all(|character| !character.is_control() && !character.is_whitespace())
}

pub fn evidence_query_ok(kind: &str, record_id: &str) -> bool {
    APPROVAL_KINDS.contains(&kind) && ident(record_id)
}

pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "expense" => "Expense claim",
        "leave" => "Leave request",
        "leave_cancellation" => "Leave cancellation",
        "task" => "Task",
        "overtime" => "Overtime",
        _ => "Approval",
    }
}

pub(crate) fn text_of(row: &Value, key: &str, max: usize) -> Option<String> {
    let value = row.get(key)?.as_str()?;
    if value.is_empty() || value.len() > max || value.chars().any(char::is_control) {
        return None;
    }
    Some(value.to_owned())
}

pub(crate) fn ident_of(row: &Value, key: &str) -> Option<String> {
    let value = text_of(row, key, 200)?;
    if ident(&value) { Some(value) } else { None }
}

pub(crate) fn opt_ident_of(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(_) => ident_of(row, key).map(Some),
    }
}

fn reason_of(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(value) => {
            let text = value.as_str()?;
            if text.len() > 2000 || text.contains('\0') {
                return None;
            }
            Some(Some(text.to_owned()))
        }
    }
}

pub(crate) fn num_of(row: &Value, key: &str, min: i64) -> Option<i64> {
    row.get(key)
        .and_then(Value::as_i64)
        .filter(|value| (min..=MAX_SAFE).contains(value))
}

pub(crate) fn bool_of(row: &Value, key: &str) -> Option<bool> {
    row.get(key).and_then(Value::as_bool)
}

pub(crate) fn opt_text_of(row: &Value, key: &str, max: usize) -> Option<Option<String>> {
    match row.get(key) {
        None | Some(Value::Null) => Some(None),
        Some(_) => text_of(row, key, max).map(Some),
    }
}

pub(crate) fn ctx_stamp(slug: &str, context: Option<&Context>) -> String {
    match context {
        Some(context) => [
            slug.to_owned(),
            context.company().to_owned(),
            context.assignment().to_owned(),
            context.revision().to_string(),
            context.assignment_version().to_string(),
            context.branch().unwrap_or_default().to_owned(),
            context.department().unwrap_or_default().to_owned(),
        ]
        .join("\u{1f}"),
        None => slug.to_owned(),
    }
}

pub(crate) fn ctx_headers(
    headers: &[(String, String)],
    context: Option<&Context>,
) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = headers
        .iter()
        .filter(|(name, _)| {
            !CTX_HEADERS
                .iter()
                .any(|seen| seen.eq_ignore_ascii_case(name))
        })
        .cloned()
        .collect();
    if let Some(context) = context {
        out.push((CTX_HEADERS[0].to_owned(), context.company().to_owned()));
        out.push((CTX_HEADERS[1].to_owned(), context.assignment().to_owned()));
        out.push((CTX_HEADERS[2].to_owned(), context.revision().to_string()));
        out.push((
            CTX_HEADERS[3].to_owned(),
            context.assignment_version().to_string(),
        ));
        if let Some(branch) = context.branch() {
            out.push((CTX_HEADERS[4].to_owned(), branch.to_owned()));
        }
        if let Some(department) = context.department() {
            out.push((CTX_HEADERS[5].to_owned(), department.to_owned()));
        }
    }
    if !out
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("accept"))
    {
        out.push(("accept".to_owned(), "application/json".to_owned()));
    }
    out
}

fn same_company(row: &Value, company: Option<&str>) -> Option<String> {
    let found = ident_of(row, "company_id")?;
    if company.is_some_and(|held| held != found) {
        return None;
    }
    Some(found)
}

pub fn parse_queue(body: &str, company: Option<&str>) -> Result<ApprovalQueue, ItError> {
    let data = data_of(body)?;
    let evaluated_at = num_of(&data, "evaluatedAt", 0).ok_or_else(bad)?;
    let rows = data
        .get("approvals")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    if rows.len() > 50 {
        return Err(bad());
    }
    let mut approvals = Vec::new();
    let mut previous = i64::MAX;
    for row in rows {
        let item = QueueRow {
            id: ident_of(row, "id").ok_or_else(bad)?,
            company_id: same_company(row, company).ok_or_else(bad)?,
            branch_id: opt_ident_of(row, "branch_id").ok_or_else(bad)?,
            department_id: opt_ident_of(row, "department_id").ok_or_else(bad)?,
            record_type: ident_of(row, "record_type").ok_or_else(bad)?,
            record_id: ident_of(row, "record_id").ok_or_else(bad)?,
            state: ident_of(row, "state").ok_or_else(bad)?,
            blocked_reason: reason_of(row, "blocked_reason").ok_or_else(bad)?,
            version: num_of(row, "version", 1).ok_or_else(bad)?,
            created_at: num_of(row, "created_at", 0).ok_or_else(bad)?,
        };
        if !APPROVAL_KINDS.contains(&item.record_type.as_str())
            || !matches!(item.state.as_str(), "pending" | "blocked")
            || (item.state == "blocked" && item.blocked_reason.as_deref().is_none_or(str::is_empty))
            || item.created_at > previous
            || approvals.iter().any(|seen: &QueueRow| {
                seen.id == item.id
                    || (seen.record_type == item.record_type && seen.record_id == item.record_id)
            })
        {
            return Err(bad());
        }
        previous = item.created_at;
        approvals.push(item);
    }
    Ok(ApprovalQueue {
        evaluated_at,
        approvals,
    })
}

pub fn find_row<'a>(queue: &'a ApprovalQueue, kind: &str, record_id: &str) -> Option<&'a QueueRow> {
    queue
        .approvals
        .iter()
        .find(|row| row.record_type == kind && row.record_id == record_id)
}

pub fn blocked_count(queue: &ApprovalQueue) -> usize {
    queue
        .approvals
        .iter()
        .filter(|row| row.state == "blocked")
        .count()
}

pub fn visible_rows(queue: &ApprovalQueue, query: &str) -> Vec<QueueRow> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return queue.approvals.clone();
    }
    queue
        .approvals
        .iter()
        .filter(|row| {
            row.record_type.to_lowercase().contains(&needle)
                || row.record_id.to_lowercase().contains(&needle)
                || row.id.to_lowercase().contains(&needle)
                || row.state.to_lowercase().contains(&needle)
                || row
                    .blocked_reason
                    .as_deref()
                    .is_some_and(|reason| reason.to_lowercase().contains(&needle))
        })
        .cloned()
        .collect()
}

fn arr_of<'a>(approval: &'a Value, key: &str, max: usize) -> Result<&'a Vec<Value>, ItError> {
    let rows = approval
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    if rows.len() > max {
        return Err(bad());
    }
    Ok(rows)
}

pub fn parse_evidence(
    body: &str,
    kind: &str,
    record_id: &str,
    company: Option<&str>,
) -> Result<ApprovalEvidence, ItError> {
    if !evidence_query_ok(kind, record_id) {
        return Err(bad());
    }
    let data = data_of(body)?;
    let evaluated_at = num_of(&data, "evaluatedAt", 0).ok_or_else(bad)?;
    let approval = data.get("approval").ok_or_else(bad)?;
    let raw = approval.get("instance").ok_or_else(bad)?;
    let instance = EvidenceInstance {
        id: ident_of(raw, "id").ok_or_else(bad)?,
        company_id: same_company(raw, company).ok_or_else(bad)?,
        branch_id: opt_ident_of(raw, "branch_id").ok_or_else(bad)?,
        department_id: opt_ident_of(raw, "department_id").ok_or_else(bad)?,
        record_type: ident_of(raw, "record_type").ok_or_else(bad)?,
        record_id: ident_of(raw, "record_id").ok_or_else(bad)?,
        phase: ident_of(raw, "phase").ok_or_else(bad)?,
        cycle: num_of(raw, "cycle", 0).ok_or_else(bad)?,
        requester_user_id: ident_of(raw, "requester_user_id").ok_or_else(bad)?,
        assignee_user_id: opt_ident_of(raw, "assignee_user_id").ok_or_else(bad)?,
        state: ident_of(raw, "state").ok_or_else(bad)?,
        current_step: num_of(raw, "current_step", 0).ok_or_else(bad)?,
        blocked_reason: reason_of(raw, "blocked_reason").ok_or_else(bad)?,
        version: num_of(raw, "version", 1).ok_or_else(bad)?,
        created_at: num_of(raw, "created_at", 0).ok_or_else(bad)?,
        updated_at: num_of(raw, "updated_at", 0).ok_or_else(bad)?,
    };
    if instance.record_type != kind
        || instance.record_id != record_id
        || !matches!(instance.phase.as_str(), "request" | "start" | "completion")
        || !matches!(
            instance.state.as_str(),
            "pending" | "blocked" | "approved" | "rejected" | "cancelled" | "superseded"
        )
        || (instance.state == "blocked"
            && instance.blocked_reason.as_deref().is_none_or(str::is_empty))
    {
        return Err(bad());
    }
    let mut steps = Vec::new();
    for row in arr_of(approval, "steps", 64)? {
        let step = EvidenceStep {
            id: ident_of(row, "id").ok_or_else(bad)?,
            ordinal: num_of(row, "ordinal", 0).ok_or_else(bad)?,
            approver_user_id: ident_of(row, "approver_user_id").ok_or_else(bad)?,
            authority: ident_of(row, "authority").ok_or_else(bad)?,
            state: ident_of(row, "state").ok_or_else(bad)?,
            stage: opt_ident_of(row, "stage").ok_or_else(bad)?,
        };
        if !matches!(step.state.as_str(), "pending" | "approved" | "rejected")
            || !matches!(
                step.authority.as_str(),
                "named" | "department" | "hr_admin" | "holding_owner"
            )
            || steps.iter().any(|seen: &EvidenceStep| seen.id == step.id)
        {
            return Err(bad());
        }
        steps.push(step);
    }
    let mut history = Vec::new();
    for row in arr_of(approval, "history", 512)? {
        let decision = EvidenceDecision {
            id: ident_of(row, "id").ok_or_else(bad)?,
            action: ident_of(row, "action").ok_or_else(bad)?,
            actor_user_id: ident_of(row, "actor_user_id").ok_or_else(bad)?,
            previous_approver_user_id: opt_ident_of(row, "previous_approver_user_id")
                .ok_or_else(bad)?,
            approver_user_id: opt_ident_of(row, "approver_user_id").ok_or_else(bad)?,
            reason: reason_of(row, "reason")
                .ok_or_else(bad)?
                .unwrap_or_default(),
            reviewed_version: num_of(row, "reviewed_version", 1).ok_or_else(bad)?,
            created_at: num_of(row, "created_at", 0).ok_or_else(bad)?,
        };
        if !matches!(
            decision.action.as_str(),
            "approve" | "reject" | "cancel" | "revise" | "reroute" | "initialize" | "override"
        ) || history
            .iter()
            .any(|seen: &EvidenceDecision| seen.id == decision.id)
        {
            return Err(bad());
        }
        history.push(decision);
    }
    let mut receipts = Vec::new();
    for row in arr_of(approval, "receipts", 512)? {
        let receipt = CommandReceipt {
            command_id: ident_of(row, "command_id").ok_or_else(bad)?,
            operation: ident_of(row, "operation").ok_or_else(bad)?,
            actor_id: ident_of(row, "actor_id").ok_or_else(bad)?,
            record_id: ident_of(row, "record_id").ok_or_else(bad)?,
            created_at: num_of(row, "created_at", 0).ok_or_else(bad)?,
        };
        let hash = text_of(row, "request_hash", 64).ok_or_else(bad)?;
        if hash.len() != 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(bad());
        }
        receipts.push(receipt);
    }
    let mut audit = Vec::new();
    for row in arr_of(approval, "audit", 1024)? {
        let event = AuditEvent {
            id: ident_of(row, "id").ok_or_else(bad)?,
            action: ident_of(row, "action").ok_or_else(bad)?,
            actor_id: ident_of(row, "actor_id").ok_or_else(bad)?,
            record_type: ident_of(row, "record_type").ok_or_else(bad)?,
            record_id: ident_of(row, "record_id").ok_or_else(bad)?,
            record_version: num_of(row, "record_version", 1).ok_or_else(bad)?,
            created_at: num_of(row, "created_at", 0).ok_or_else(bad)?,
        };
        if audit.iter().any(|seen: &AuditEvent| seen.id == event.id) {
            return Err(bad());
        }
        audit.push(event);
    }
    let mut outbox = Vec::new();
    for row in arr_of(approval, "outbox", 512)? {
        let event = OutboxEvent {
            id: ident_of(row, "id").ok_or_else(bad)?,
            command_id: ident_of(row, "command_id").ok_or_else(bad)?,
            event_type: ident_of(row, "event_type").ok_or_else(bad)?,
            aggregate_type: ident_of(row, "aggregate_type").ok_or_else(bad)?,
            aggregate_id: ident_of(row, "aggregate_id").ok_or_else(bad)?,
            aggregate_version: num_of(row, "aggregate_version", 1).ok_or_else(bad)?,
            created_at: num_of(row, "created_at", 0).ok_or_else(bad)?,
        };
        if outbox.iter().any(|seen: &OutboxEvent| seen.id == event.id) {
            return Err(bad());
        }
        outbox.push(event);
    }
    Ok(ApprovalEvidence {
        evaluated_at,
        instance,
        steps,
        history,
        receipts,
        audit,
        outbox,
    })
}

pub fn new_reroute_input(
    row: &QueueRow,
    evidence: &ApprovalEvidence,
    approver_user_id: &str,
    reason: &str,
) -> Option<RerouteInput> {
    let instance = &evidence.instance;
    if row.record_type != instance.record_type || row.record_id != instance.record_id {
        return None;
    }
    if !APPROVAL_KINDS.contains(&instance.record_type.as_str()) {
        return None;
    }
    if instance.state != "pending" {
        return None;
    }
    if row.version != instance.version
        || !(1..=MAX_SAFE).contains(&instance.version)
        || !ident(&instance.id)
    {
        return None;
    }
    let current = evidence
        .steps
        .iter()
        .find(|step| step.ordinal == instance.current_step)?;
    if !ident(approver_user_id) || approver_user_id == current.approver_user_id {
        return None;
    }
    if approver_user_id == instance.requester_user_id && instance.phase != "completion" {
        return None;
    }
    if instance
        .assignee_user_id
        .as_deref()
        .is_some_and(|assignee| assignee == approver_user_id)
    {
        return None;
    }
    if matches!(
        instance.record_type.as_str(),
        "leave" | "leave_cancellation" | "overtime"
    ) && evidence
        .steps
        .iter()
        .any(|step| step.id != current.id && step.approver_user_id == approver_user_id)
    {
        return None;
    }
    if !people_text_ok(reason, 3, 1000) {
        return None;
    }
    Some(RerouteInput {
        instance_id: instance.id.clone(),
        record_id: instance.record_id.clone(),
        expected_version: row.version,
        instance_version: instance.version,
        approver_user_id: approver_user_id.to_owned(),
        reason: reason.trim().to_owned(),
    })
}

pub fn reroute_key(input: &RerouteInput) -> String {
    let expected = input.expected_version.to_string();
    let instance = input.instance_version.to_string();
    command_key(
        "it-approval-reroute",
        &[
            &input.instance_id,
            &expected,
            &instance,
            &input.approver_user_id,
            &input.reason,
        ],
    )
}

fn check_reroute_input(input: &RerouteInput) -> Result<(), ItError> {
    let invalid = |text: &str| ItError::Invalid(text.to_owned());
    if !ident(&input.instance_id) {
        return Err(invalid("approval instance is invalid"));
    }
    if !ident(&input.record_id) {
        return Err(invalid("approval record is invalid"));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version)
        || !(1..=MAX_SAFE).contains(&input.instance_version)
    {
        return Err(invalid("approval version is out of range; reload the approval"));
    }
    if !ident(&input.approver_user_id) {
        return Err(invalid("replacement approver is invalid"));
    }
    if !people_text_ok(&input.reason, 3, 1000) {
        return Err(invalid("reroute reason needs 3 to 1,000 characters"));
    }
    Ok(())
}

fn reroute_uncertain() -> ItError {
    ItError::Uncertain(
        "reroute result could not be read; reload the approval before trying again".into(),
    )
}

pub fn parse_reroute_receipt(
    body: &str,
    instance_id: &str,
    record_id: &str,
    expected_version: i64,
) -> Result<RerouteReceipt, ItError> {
    let data = data_of(body).map_err(|_| reroute_uncertain())?;
    let id = ident_of(&data, "id").ok_or_else(reroute_uncertain)?;
    let found_instance = ident_of(&data, "instanceId").ok_or_else(reroute_uncertain)?;
    let version = num_of(&data, "version", 1).ok_or_else(reroute_uncertain)?;
    let want_version = expected_version.checked_add(1).ok_or_else(reroute_uncertain)?;
    if id != record_id || found_instance != instance_id || version != want_version {
        return Err(reroute_uncertain());
    }
    Ok(RerouteReceipt {
        id,
        instance_id: found_instance,
        version,
    })
}

pub fn error_line(error: &ItError) -> String {
    error_line_with(error, SIGN_IN_TEXT, "That approval record was not found.")
}

pub(crate) fn error_line_with(error: &ItError, sign_in: &str, not_found: &str) -> String {
    if let Some(text) = crate::screens::offline_text(error) {
        return text;
    }
    match error {
        ItError::Unauthorized => sign_in.to_owned(),
        ItError::Denied(message) if !message.trim().is_empty() => message.clone(),
        ItError::Denied(_) => "Permission denied.".to_owned(),
        ItError::NotFound => not_found.to_owned(),
        ItError::Unavailable(message) => message.clone(),
        ItError::Invalid(message) => message.clone(),
        ItError::Conflict(message) => message.clone(),
        ItError::Uncertain(message) => message.clone(),
    }
}

pub fn retryable(error: &ItError) -> bool {
    crate::screens::retryable(error)
}

pub(crate) fn stale_text(text: &str) -> ItError {
    ItError::Unavailable(text.to_owned())
}

fn stale() -> ItError {
    stale_text(STALE_TEXT)
}

pub(crate) fn stamp_guard<T>(
    stamp: &str,
    now: &str,
    outcome: Result<T, ItError>,
) -> Result<T, ItError> {
    if stamp != now {
        Err(stale())
    } else {
        outcome
    }
}

pub(crate) fn head(title: &str, eyebrow: &str) -> Element {
    rsx! {
        div { class: "it-head",
            p { class: "it-eyebrow", "{eyebrow}" }
            h1 { class: "it-title", "{title}" }
        }
    }
}

pub(crate) fn fail_block(
    error: &ItError,
    retry: Callback<()>,
    sign_in: &str,
    not_found: &str,
) -> Element {
    if *error == ItError::Unauthorized {
        rsx! {
            div { class: "it-signin", role: "alert",
                p { class: "it-signin-title", "Sign-in required" }
                p { class: "it-muted", "{sign_in}" }
                button {
                    class: "it-btn it-btn-ghost",
                    onclick: move |_| retry.call(()),
                    "Try again"
                }
            }
        }
    } else {
        rsx! {
            div { class: "it-load-error",
                p { class: "it-error", role: "alert", "{error_line_with(error, sign_in, not_found)}" }
                if retryable(error) || matches!(error, ItError::Conflict(_)) {
                    button {
                        class: "it-btn it-btn-ghost",
                        onclick: move |_| retry.call(()),
                        "Try again"
                    }
                }
            }
        }
    }
}

pub(crate) fn field_row(label: &str, value: &str) -> Element {
    rsx! {
        div { class: "it-field",
            dt { "{label}" }
            dd { "{value}" }
        }
    }
}

fn row_sub(row: &QueueRow) -> String {
    match &row.blocked_reason {
        Some(reason) if !reason.is_empty() => format!("Blocked · {reason}"),
        _ => format!("{} · version {}", row.state, row.version),
    }
}

fn decision_title(decision: &EvidenceDecision) -> String {
    let label = match decision.action.as_str() {
        "override" => "Decision on behalf of assigned approver",
        "reroute" => "Approver changed",
        other => other,
    };
    format!("{label} · {}", decision.actor_user_id)
}

fn decision_reason(decision: &EvidenceDecision) -> String {
    if decision.reason.is_empty() {
        "No additional note".to_owned()
    } else {
        decision.reason.clone()
    }
}

fn decision_route(decision: &EvidenceDecision) -> String {
    format!(
        "{} → {}",
        decision
            .previous_approver_user_id
            .as_deref()
            .unwrap_or("Previous approver"),
        decision
            .approver_user_id
            .as_deref()
            .unwrap_or("New approver")
    )
}

#[allow(non_snake_case)]
pub fn ApprovalList(port: Arc<dyn ApprovalPort>, holding_slug: String) -> Element {
    let stamp = port.scope_stamp();
    rsx! {
        div { key: "{stamp}",
            { ApprovalOversight(port, holding_slug, None) }
        }
    }
}

#[allow(non_snake_case)]
pub fn ApprovalRecord(
    port: Arc<dyn ApprovalPort>,
    holding_slug: String,
    kind: String,
    record_id: String,
) -> Element {
    let stamp = port.scope_stamp();
    rsx! {
        div { key: "{stamp}",
            { ApprovalOversight(port, holding_slug, Some((kind, record_id))) }
        }
    }
}

#[derive(Clone, PartialEq)]
struct RerouteAttempt {
    input: RerouteInput,
    key: String,
}

#[allow(non_snake_case)]
fn ApprovalOversight(
    port: Arc<dyn ApprovalPort>,
    holding_slug: String,
    initial: Option<(String, String)>,
) -> Element {
    let mut bound = use_signal(|| port.clone());
    if bound.read().scope_stamp() != port.scope_stamp() {
        bound.set(port.clone());
    }
    let list = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = p.scope_stamp();
            let outcome = p.list_queue().await;
            stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)
        }
    });
    let mut picked = use_signal(|| initial);
    let evidence = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = p.scope_stamp();
            match picked.read().clone() {
                Some((kind, record_id)) => {
                    let outcome = p.get_evidence(&kind, &record_id).await;
                    stamp_guard(&stamp, &bound.read().scope_stamp(), outcome.map(Some))
                }
                None => Ok(None),
            }
        }
    });
    let mut query = use_signal(String::new);
    let got_list = list.read();
    let queue: Option<ApprovalQueue> = (*got_list).as_ref().and_then(|r| r.as_ref().ok()).cloned();
    let list_error = (*got_list).as_ref().and_then(|r| r.as_ref().err()).cloned();
    let waiting = (*got_list).is_none();
    let want = picked.read().clone();
    let query_text = query.read().clone();
    let rows: Vec<QueueRow> = queue
        .as_ref()
        .map(|page| visible_rows(page, &query_text))
        .unwrap_or_default();
    let blocked = queue.as_ref().map(blocked_count).unwrap_or(0);
    let blocked_caption = if blocked == 0 {
        "No blocked approval routes in the visible queue"
    } else {
        "Resolve missing configuration or replace an unavailable approver"
    };
    let open = queue.as_ref().map(|page| page.approvals.len()).unwrap_or(0);
    let retry_list = Callback::new(move |_: ()| {
        let mut r = list;
        r.restart();
    });
    let retry_evidence = Callback::new(move |_: ()| {
        let mut r = evidence;
        r.restart();
    });
    let attempt = use_signal(|| None::<RerouteAttempt>);
    let notice = use_signal(|| None::<String>);
    let failed = use_signal(|| None::<ItError>);
    let trans = use_resource(move || {
        let p = bound.read().clone();
        async move {
            let stamp = p.scope_stamp();
            let current = attempt.read().clone();
            match current {
                Some(RerouteAttempt { input, key }) => {
                    let outcome = p.reroute_approval(&input, &key).await;
                    Some((key, stamp_guard(&stamp, &bound.read().scope_stamp(), outcome)))
                }
                None => None,
            }
        }
    });
    use_effect(move || {
        let current = attempt.read().clone();
        let Some(current) = current else {
            return;
        };
        let outcome = (*trans.read()).clone();
        let Some(Some((came_key, result))) = outcome else {
            return;
        };
        if came_key != current.key {
            return;
        }
        let mut a = attempt;
        a.set(None);
        match result {
            Ok(receipt) => {
                let mut m = notice;
                m.set(Some(format!(
                    "Approval rerouted to {} · {} · version {}",
                    current.input.approver_user_id,
                    receipt.id,
                    receipt.version
                )));
                let mut f = failed;
                f.set(None);
                let mut l = list;
                l.restart();
                let mut e = evidence;
                e.restart();
            }
            Err(error) => {
                let mut f = failed;
                f.set(Some(error));
            }
        }
    });
    let reload_both = Callback::new(move |_: ()| {
        let mut l = list;
        l.restart();
        let mut e = evidence;
        e.restart();
    });
    let replacement = use_signal(String::new);
    let reroute_reason = use_signal(String::new);
    let touch = Callback::new(move |_: ()| {
        let mut m = notice;
        m.set(None);
        let mut f = failed;
        f.set(None);
    });
    let reroute_busy = attempt.read().is_some();
    let notice_now = notice.read().clone();
    let failed_now = failed.read().clone();
    let replacement_now = replacement.read().clone();
    let reroute_reason_now = reroute_reason.read().clone();
    let got_evidence = evidence.read();
    let evidence_error = (*got_evidence)
        .as_ref()
        .and_then(|r| r.as_ref().err())
        .cloned();
    let evidence_data: Option<ApprovalEvidence> = (*got_evidence)
        .as_ref()
        .and_then(|r| r.as_ref().ok())
        .and_then(|v| v.clone())
        .filter(|found| {
            want.as_ref().is_some_and(|(kind, record_id)| {
                found.instance.record_type == *kind && found.instance.record_id == *record_id
            })
        });
    let evidence_waiting = want.is_some() && (*got_evidence).is_none();
    let queue_row = queue.as_ref().and_then(|page| {
        want.as_ref()
            .and_then(|(kind, record_id)| find_row(page, kind, record_id))
            .cloned()
    });
    let reroute_built = evidence_data.as_ref().and_then(|found| {
        queue_row.as_ref().and_then(|row| {
            new_reroute_input(row, found, &replacement_now, &reroute_reason_now)
        })
    });
    rsx! {
        div { class: "it-root",
            style { "{CSS}" }
            {head("Approval oversight", &format!("IT · {holding_slug}"))}
            p { class: "it-muted",
                "Open approval issues in your holding-wide Company scope. Blocked routes need configuration or an eligible independent approver; decisions stay with the original work."
            }
            if let Some(page) = &queue {
                div { class: "it-tiles",
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Open approvals" }
                        span { class: "it-tile-value", "{page.approvals.len()}" }
                        span { class: "it-tile-caption", "Evaluated {format_millis(page.evaluated_at)}" }
                    }
                    div { class: "it-tile",
                        span { class: "it-tile-label", "Blocked routes" }
                        span { class: "it-tile-value", "{blocked}" }
                        span { class: "it-tile-caption", "{blocked_caption}" }
                    }
                }
            }
            section { class: "it-card", aria_label: "Approval issues",
                h2 { class: "it-h2", "Approval issues" }
                if waiting {
                    p { class: "it-muted", "Loading…" }
                }
                if let Some(error) = &list_error {
                    {fail_block(error, retry_list, SIGN_IN_TEXT, "That approval record was not found.")}
                }
                if queue.is_some() {
                    div { class: "it-search",
                        label { class: "it-search-label", for: "it-approval-filter", "Filter loaded issues" }
                        input {
                            id: "it-approval-filter",
                            class: "it-search-input",
                            value: "{query_text}",
                            oninput: move |event| query.set(event.value()),
                        }
                    }
                    if open == 0 {
                        div { class: "it-empty",
                            p { class: "it-empty-title", "No open approval issues" }
                            p { class: "it-muted", "No open approval issues in your scope." }
                        }
                    } else if rows.is_empty() {
                        p { class: "it-muted", "No loaded issues match the filter." }
                    }
                    div { class: "it-rows",
                        for row in rows.clone() {
                            {
                                let pick_kind = row.record_type.clone();
                                let pick_id = row.record_id.clone();
                                let active = want.as_ref().is_some_and(|(kind, record_id)| *kind == pick_kind && *record_id == pick_id);
                                rsx! {
                                    button {
                                        key: "{row.id}",
                                        class: if active { "it-row it-row-active" } else { "it-row" },
                                        aria_pressed: if active { "true" } else { "false" },
                                        onclick: move |_| {
                                            picked.set(Some((pick_kind.clone(), pick_id.clone())));
                                            let mut f = failed;
                                            f.set(None);
                                            let mut m = notice;
                                            m.set(None);
                                            let mut r = evidence;
                                            r.restart();
                                        },
                                        span {
                                            span { class: "it-row-title", "{kind_label(&row.record_type)} · {row.record_id}" }
                                            span { class: "it-row-sub", "{row_sub(&row)}" }
                                        }
                                        span { class: "it-row-amount", "{format_millis(row.created_at)}" }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if want.is_some() {
                section { class: "it-card", aria_label: "Approval evidence",
                    h2 { class: "it-h2", "Approval evidence" }
                    if evidence_waiting {
                        p { class: "it-muted", "Loading…" }
                    }
                    if let Some(error) = &evidence_error {
                        if *error == ItError::NotFound {
                            div { class: "it-empty",
                                p { class: "it-empty-title", "Approval issue unavailable" }
                                p { class: "it-muted", "This item may have moved on or may no longer be accessible." }
                                button {
                                    class: "it-btn it-btn-ghost",
                                    onclick: move |_| {
                                        let mut r = evidence;
                                        r.restart();
                                    },
                                    "Try again"
                                }
                            }
                        } else {
                            {fail_block(error, retry_evidence, SIGN_IN_TEXT, "That approval record was not found.")}
                        }
                    }
                    if let Some(found) = &evidence_data {
                        {evidence_view(found)}
                        if let Some(notice_text) = &notice_now {
                            p { class: "it-muted", role: "status", "{notice_text}" }
                        }
                        if let Some(error) = &failed_now {
                            if matches!(error, ItError::Uncertain(_) | ItError::Unavailable(_)) {
                                div { class: "it-load-error",
                                    p { class: "it-error", role: "alert", "{error_line(error)}" }
                                    p { class: "it-muted", "Reload the approval before trying again; a repeated reroute with the same details replays safely instead of applying twice." }
                                    button {
                                        class: "it-btn it-btn-ghost",
                                        onclick: move |_| reload_both.call(()),
                                        "Reload approval"
                                    }
                                }
                            } else {
                                {fail_block(error, reload_both, SIGN_IN_TEXT, "That approval record was not found.")}
                            }
                        }
                        {reroute_panel(found, queue_row.as_ref(), replacement, reroute_reason, attempt, touch, reroute_busy, reroute_built.clone())}
                    }
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn reroute_panel(
    found: &ApprovalEvidence,
    row: Option<&QueueRow>,
    replacement: Signal<String>,
    reason: Signal<String>,
    attempt: Signal<Option<RerouteAttempt>>,
    touch: Callback<()>,
    busy: bool,
    built: Option<RerouteInput>,
) -> Element {
    let instance = &found.instance;
    if instance.state != "pending" {
        return rsx! {
            p { class: "it-muted", "Only a pending approval can be rerouted. This approval is {instance.state}." }
        };
    }
    if row.is_none() {
        return rsx! {
            p { class: "it-muted", "Reload the queue to reroute this approval." }
        };
    }
    let current = found
        .steps
        .iter()
        .find(|step| step.ordinal == instance.current_step);
    let current_text = current.map(|step| step.approver_user_id.clone()).unwrap_or_default();
    let replacement_text = replacement.read().clone();
    let reason_text = reason.read().clone();
    let can_submit = built.is_some();
    rsx! {
        p { class: "it-related-title", "Replace the current approver" }
        p { class: "it-muted",
            "Current approver {current_text}. The replacement must be an active staff member other than the current approver; the server checks eligibility, independence and the current route before applying. The reroute changes who decides next and records your reason with it."
        }
        label { class: "it-form-label",
            "Replacement approver user ID"
            input {
                class: "it-search-input",
                value: "{replacement_text}",
                placeholder: "User ID of the new approver",
                aria_label: "Replacement approver user ID",
                disabled: busy,
                oninput: move |event| {
                    touch.call(());
                    let mut r = replacement;
                    r.set(event.value());
                },
            }
        }
        label { class: "it-form-label",
            "Rerouting reason"
            textarea {
                class: "it-search-input",
                rows: "3",
                value: "{reason_text}",
                placeholder: "Why is the current approver being replaced?",
                aria_label: "Rerouting reason",
                disabled: busy,
                oninput: move |event| {
                    touch.call(());
                    let mut r = reason;
                    r.set(event.value());
                },
            }
        }
        p { class: "it-muted", "A reason of 3 to 1,000 characters is required." }
        div { class: "it-action-row",
            button {
                class: "it-btn",
                disabled: busy || !can_submit,
                onclick: move |_| {
                    let Some(input) = built.clone() else {
                        return;
                    };
                    let key = reroute_key(&input);
                    let mut a = attempt;
                    a.set(Some(RerouteAttempt { input, key }));
                },
                "Reroute approval"
            }
        }
    }
}

fn evidence_view(found: &ApprovalEvidence) -> Element {
    let instance = &found.instance;
    rsx! {
        div {
            p { class: "it-muted",
                "{kind_label(&instance.record_type)} · {instance.record_id} · {instance.phase} · cycle {instance.cycle} · {instance.state} · version {instance.version}"
            }
            if let Some(reason) = &instance.blocked_reason {
                if !reason.is_empty() {
                    p { class: "it-error", role: "status", "Blocked: {reason}" }
                }
            }
            dl { class: "it-fields",
                div { class: "it-field",
                    dt { "Requester" }
                    dd { "{instance.requester_user_id}" }
                }
                div { class: "it-field",
                    dt { "Assignee" }
                    dd { "{instance.assignee_user_id.as_deref().unwrap_or_default()}" }
                }
                div { class: "it-field",
                    dt { "Current step" }
                    dd { "{instance.current_step}" }
                }
                div { class: "it-field",
                    dt { "Requested" }
                    dd { "{format_millis(instance.created_at)}" }
                }
                div { class: "it-field",
                    dt { "Updated" }
                    dd { "{format_millis(instance.updated_at)}" }
                }
                div { class: "it-field",
                    dt { "Evidence evaluated" }
                    dd { "{format_millis(found.evaluated_at)}" }
                }
            }
            if !found.steps.is_empty() {
                p { class: "it-related-title", "Approval route" }
                div { class: "it-rows",
                    for step in found.steps.clone() {
                        div { class: "it-row", key: "{step.id}",
                            span {
                                span { class: "it-row-title", "{step.approver_user_id} · {step.authority} · {step.state}" }
                                if let Some(stage) = &step.stage {
                                    span { class: "it-row-sub", "{stage}" }
                                }
                            }
                            span { class: "it-row-amount", "Step {step.ordinal}" }
                        }
                    }
                }
            }
            if found.history.is_empty() {
                p { class: "it-muted", "No decisions recorded yet." }
            }
            div { class: "it-related",
                for decision in found.history.clone() {
                    div { class: "it-card", key: "{decision.id}",
                        p {
                            strong { "{decision_title(&decision)}" }
                        }
                        p { "{decision_reason(&decision)}" }
                        p { class: "it-muted", "Reviewed version {decision.reviewed_version} · {format_millis(decision.created_at)}" }
                        if matches!(decision.action.as_str(), "reroute" | "override") {
                            p { class: "it-muted",
                                "{decision_route(&decision)}"
                            }
                        }
                    }
                }
            }
            p { class: "it-muted",
                "{found.receipts.len()} receipt(s), {found.audit.len()} audit event(s), {found.outbox.len()} outbox event(s)."
            }
            if !found.receipts.is_empty() {
                p { class: "it-related-title", "Command receipts" }
                div { class: "it-rows",
                    for receipt in found.receipts.clone() {
                        div { class: "it-row", key: "{receipt.command_id}",
                            span {
                                span { class: "it-row-title", "{receipt.operation} · {receipt.actor_id}" }
                                span { class: "it-row-sub", "{receipt.record_id}" }
                            }
                            span { class: "it-row-amount", "{format_millis(receipt.created_at)}" }
                        }
                    }
                }
            }
            if !found.audit.is_empty() {
                p { class: "it-related-title", "Audit events" }
                div { class: "it-rows",
                    for event in found.audit.clone() {
                        div { class: "it-row", key: "{event.id}",
                            span {
                                span { class: "it-row-title", "{event.action} · {event.actor_id}" }
                                span { class: "it-row-sub", "{event.record_type} · {event.record_id} · version {event.record_version}" }
                            }
                            span { class: "it-row-amount", "{format_millis(event.created_at)}" }
                        }
                    }
                }
            }
            if !found.outbox.is_empty() {
                p { class: "it-related-title", "Outbox events" }
                div { class: "it-rows",
                    for event in found.outbox.clone() {
                        div { class: "it-row", key: "{event.id}",
                            span {
                                span { class: "it-row-title", "{event.event_type}" }
                                span { class: "it-row-sub", "{event.aggregate_type} · {event.aggregate_id} · version {event.aggregate_version}" }
                            }
                            span { class: "it-row-amount", "{format_millis(event.created_at)}" }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_client::TransportResponse;
    use std::future::Future;
    use std::task::{Context as TaskContext, Poll, Waker};

    fn run<T>(future: impl Future<Output = T>) -> T {
        let mut future = Box::pin(future);
        let waker = Waker::noop();
        let mut cx = TaskContext::from_waker(&waker);
        loop {
            match future.as_mut().poll(&mut cx) {
                Poll::Ready(value) => return value,
                Poll::Pending => std::thread::yield_now(),
            }
        }
    }

    #[derive(Clone)]
    struct Rec {
        log: Arc<std::sync::Mutex<Vec<(String, String, String, String)>>>,
        status: u16,
        body: String,
        fail: bool,
    }

    impl Rec {
        fn new(status: u16, body: &str) -> Self {
            Self {
                log: Arc::new(std::sync::Mutex::new(Vec::new())),
                status,
                body: body.to_owned(),
                fail: false,
            }
        }

        fn down() -> Self {
            Self {
                log: Arc::new(std::sync::Mutex::new(Vec::new())),
                status: 0,
                body: String::new(),
                fail: true,
            }
        }

        fn calls(&self) -> Vec<(String, String, String, String)> {
            self.log.lock().expect("log lock").clone()
        }
    }

    impl Transport for Rec {
        fn get(&self, url: &str, _headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                "GET".to_owned(),
                url.to_owned(),
                String::new(),
                String::new(),
            ));
            if self.fail {
                return Err("transport down".to_owned());
            }
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            let key = headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("idempotency-key"))
                .map(|(_, value)| format!("{value}|{}", headers.len()))
                .unwrap_or_default();
            self.log.lock().expect("log lock").push((
                "POST".to_owned(),
                url.to_owned(),
                body.to_owned(),
                key,
            ));
            if self.fail {
                return Err("transport down".to_owned());
            }
            Ok(TransportResponse {
                status: self.status,
                body: self.body.clone(),
            })
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used".to_owned())
        }
    }

    fn sample_row(kind: &str) -> QueueRow {
        QueueRow {
            id: "inst-1".to_owned(),
            company_id: "co1".to_owned(),
            branch_id: None,
            department_id: None,
            record_type: kind.to_owned(),
            record_id: "rec-1".to_owned(),
            state: "pending".to_owned(),
            blocked_reason: None,
            version: 3,
            created_at: 1000,
        }
    }

    fn sample_evidence(kind: &str, state: &str, version: i64) -> ApprovalEvidence {
        ApprovalEvidence {
            evaluated_at: 2000,
            instance: EvidenceInstance {
                id: "inst-1".to_owned(),
                company_id: "co1".to_owned(),
                branch_id: None,
                department_id: None,
                record_type: kind.to_owned(),
                record_id: "rec-1".to_owned(),
                phase: "request".to_owned(),
                cycle: 0,
                requester_user_id: "requester-1".to_owned(),
                assignee_user_id: None,
                state: state.to_owned(),
                current_step: 0,
                blocked_reason: None,
                version,
                created_at: 1000,
                updated_at: 1500,
            },
            steps: vec![
                EvidenceStep {
                    id: "step-0".to_owned(),
                    ordinal: 0,
                    approver_user_id: "current-1".to_owned(),
                    authority: "department".to_owned(),
                    state: "pending".to_owned(),
                    stage: None,
                },
                EvidenceStep {
                    id: "step-1".to_owned(),
                    ordinal: 1,
                    approver_user_id: "hr-1".to_owned(),
                    authority: "hr_admin".to_owned(),
                    state: "pending".to_owned(),
                    stage: None,
                },
            ],
            history: Vec::new(),
            receipts: Vec::new(),
            audit: Vec::new(),
            outbox: Vec::new(),
        }
    }

    fn sample_input() -> RerouteInput {
        RerouteInput {
            instance_id: "inst-1".to_owned(),
            record_id: "rec-1".to_owned(),
            expected_version: 3,
            instance_version: 3,
            approver_user_id: "new-1".to_owned(),
            reason: "Approver unavailable".to_owned(),
        }
    }

    fn http(rec: Rec) -> HttpApprovalPort<Rec> {
        HttpApprovalPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("authorization".to_owned(), "Bearer test".to_owned())],
            rec,
        )
    }

    fn receipt_body(id: &str, instance: &str, version: i64) -> String {
        serde_json::json!({"data": {"id": id, "instanceId": instance, "version": version}})
            .to_string()
    }

    #[test]
    fn builder_accepts_pending_with_current_step() {
        let row = sample_row("expense");
        let found = sample_evidence("expense", "pending", 3);
        let built = new_reroute_input(&row, &found, "new-1", "  Approver unavailable  ");
        assert_eq!(built, Some(sample_input()));
    }

    #[test]
    fn builder_rejects_non_pending_and_mismatched_row() {
        let row = sample_row("expense");
        let blocked = sample_evidence("expense", "blocked", 3);
        assert_eq!(new_reroute_input(&row, &blocked, "new-1", "Approver unavailable"), None);
        let found = sample_evidence("expense", "pending", 3);
        let other = sample_row("leave");
        assert_eq!(new_reroute_input(&other, &found, "new-1", "Approver unavailable"), None);
        let mut moved = sample_evidence("expense", "pending", 4);
        moved.instance.record_id = "rec-2".to_owned();
        assert_eq!(new_reroute_input(&row, &moved, "new-1", "Approver unavailable"), None);
    }

    #[test]
    fn builder_rejects_stale_version_and_missing_step() {
        let row = sample_row("expense");
        let stale = sample_evidence("expense", "pending", 4);
        assert_eq!(new_reroute_input(&row, &stale, "new-1", "Approver unavailable"), None);
        let mut missing = sample_evidence("expense", "pending", 3);
        missing.instance.current_step = 9;
        assert_eq!(new_reroute_input(&row, &missing, "new-1", "Approver unavailable"), None);
    }

    #[test]
    fn builder_rejects_current_and_independent_approvers() {
        let row = sample_row("leave");
        let found = sample_evidence("leave", "pending", 3);
        assert_eq!(new_reroute_input(&row, &found, "current-1", "Approver unavailable"), None);
        assert_eq!(new_reroute_input(&row, &found, "hr-1", "Approver unavailable"), None);
        let expense_row = sample_row("expense");
        let expense = sample_evidence("expense", "pending", 3);
        assert!(new_reroute_input(&expense_row, &expense, "hr-1", "Approver unavailable").is_some());
    }

    #[test]
    fn builder_rejects_requester_and_assignee_self_approval() {
        let row = sample_row("expense");
        let found = sample_evidence("expense", "pending", 3);
        assert_eq!(
            new_reroute_input(&row, &found, "requester-1", "Approver unavailable"),
            None
        );
        let mut completion = sample_evidence("expense", "pending", 3);
        completion.instance.phase = "completion".to_owned();
        assert!(
            new_reroute_input(&row, &completion, "requester-1", "Approver unavailable").is_some()
        );
        let mut assigned = sample_evidence("expense", "pending", 3);
        assigned.instance.assignee_user_id = Some("assignee-1".to_owned());
        assigned.instance.phase = "completion".to_owned();
        assert_eq!(
            new_reroute_input(&row, &assigned, "assignee-1", "Approver unavailable"),
            None
        );
    }

    #[test]
    fn builder_rejects_bad_approver_and_reason() {
        let row = sample_row("expense");
        let found = sample_evidence("expense", "pending", 3);
        for approver in ["", "has space", "new-1\n"] {
            assert_eq!(new_reroute_input(&row, &found, approver, "Approver unavailable"), None);
        }
        for reason in ["ab", "  ab  ", "has\ncontrol"] {
            assert_eq!(new_reroute_input(&row, &found, "new-1", reason), None);
        }
        let long = "x".repeat(1001);
        assert_eq!(new_reroute_input(&row, &found, "new-1", &long), None);
        let widest = "x".repeat(1000);
        assert!(new_reroute_input(&row, &found, "new-1", &widest).is_some());
    }

    #[test]
    fn reroute_key_is_deterministic_and_sensitive() {
        let input = sample_input();
        let key = reroute_key(&input);
        assert!(valid_command_key(&key));
        assert_eq!(reroute_key(&input), key);
        let mut changed = sample_input();
        changed.reason = "Approved manager left".to_owned();
        assert_ne!(reroute_key(&changed), key);
        let mut other = sample_input();
        other.approver_user_id = "new-2".to_owned();
        assert_ne!(reroute_key(&other), key);
    }

    #[test]
    fn parse_receipt_accepts_unified_shape() {
        let body = receipt_body("rec-1", "inst-1", 4);
        let receipt = parse_reroute_receipt(&body, "inst-1", "rec-1", 3).expect("receipt");
        assert_eq!(
            receipt,
            RerouteReceipt {
                id: "rec-1".to_owned(),
                instance_id: "inst-1".to_owned(),
                version: 4,
            }
        );
    }

    #[test]
    fn parse_receipt_mismatch_is_uncertain() {
        for body in [
            receipt_body("rec-2", "inst-1", 4),
            receipt_body("rec-1", "inst-2", 4),
            receipt_body("rec-1", "inst-1", 5),
            "{}".to_owned(),
            "not json".to_owned(),
            serde_json::json!({"data": {"id": "rec-1", "instanceId": "inst-1"}}).to_string(),
        ] {
            let outcome = parse_reroute_receipt(&body, "inst-1", "rec-1", 3);
            assert!(
                matches!(outcome, Err(ItError::Uncertain(_))),
                "{body} -> {outcome:?}"
            );
        }
    }

    #[test]
    fn http_reroute_sends_exact_shape_and_key() {
        let rec = Rec::new(200, &receipt_body("rec-1", "inst-1", 4));
        let seen = rec.clone();
        let port = http(rec).with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context"),
        );
        let input = sample_input();
        let key = reroute_key(&input);
        let receipt = run(port.reroute_approval(&input, &key)).expect("reroute");
        assert_eq!(receipt.version, 4);
        let calls = seen.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/approvals/inst-1/reroute"
        );
        let body: Value = serde_json::from_str(&calls[0].2).expect("body");
        assert_eq!(body["approverUserId"], "new-1");
        assert_eq!(body["expectedVersion"], 3);
        assert_eq!(body["instanceVersion"], 3);
        assert_eq!(body["reason"], "Approver unavailable");
        assert_eq!(body.as_object().expect("object").len(), 4);
        assert!(calls[0].3.starts_with(&format!("{key}|")));
    }

    #[test]
    fn http_reroute_validation_never_sends() {
        let rec = Rec::new(200, &receipt_body("rec-1", "inst-1", 4));
        let seen = rec.clone();
        let port = http(rec);
        let mut bad = sample_input();
        bad.reason = "ab".to_owned();
        let outcome = run(port.reroute_approval(&bad, &reroute_key(&bad)));
        assert!(matches!(outcome, Err(ItError::Invalid(_))), "{outcome:?}");
        let bad_key = run(port.reroute_approval(&sample_input(), "short"));
        assert!(matches!(bad_key, Err(ItError::Invalid(_))), "{bad_key:?}");
        assert!(seen.calls().is_empty());
    }

    #[test]
    fn http_reroute_empty_slug_never_sends() {
        let rec = Rec::new(200, &receipt_body("rec-1", "inst-1", 4));
        let seen = rec.clone();
        let port = HttpApprovalPort::new(
            "http://127.0.0.1:4100",
            "",
            Vec::new(),
            rec,
        );
        let input = sample_input();
        let outcome = run(port.reroute_approval(&input, &reroute_key(&input)));
        assert!(matches!(outcome, Err(ItError::Invalid(_))), "{outcome:?}");
        assert!(seen.calls().is_empty());
    }

    #[test]
    fn http_approval_bare_gateway_404_is_unavailable_and_typed_is_not_found() {
        let unavailable = || {
            ItError::Unavailable(
                "approval route is not available through the gateway; reload when the gateway route is active"
                    .to_owned(),
            )
        };
        let bare = run(http(Rec::new(404, "Not Found\n")).list_queue());
        assert_eq!(bare, Err(unavailable()));
        let typed = run(
            http(Rec::new(
                404,
                r#"{"error":{"code":"NOT_FOUND","message":"missing"}}"#,
            ))
            .list_queue(),
        );
        assert_eq!(typed, Err(ItError::NotFound));
        let bare_evidence =
            run(http(Rec::new(404, "Not Found\n")).get_evidence("expense", "exp-1"));
        assert_eq!(bare_evidence, Err(unavailable()));
    }

    #[test]
    fn http_reroute_status_mapping() {
        let input = sample_input();
        let key = reroute_key(&input);
        let err = |message: &str| {
            serde_json::json!({"error": {"code": "X", "message": message}}).to_string()
        };
        let cases = [
            (401, ItError::Unauthorized),
            (403, ItError::Denied("denied".to_owned())),
            (404, ItError::NotFound),
            (409, ItError::Conflict("changed".to_owned())),
            (422, ItError::Invalid("ineligible".to_owned())),
            (503, reroute_uncertain()),
            (500, reroute_uncertain()),
        ];
        for (status, want) in cases {
            let message = match &want {
                ItError::Conflict(text) | ItError::Invalid(text) | ItError::Unavailable(text)
                | ItError::Denied(text) | ItError::Uncertain(text) => {
                    text.clone()
                }
                _ => "denied".to_owned(),
            };
            let port = http(Rec::new(status, &err(&message)));
            let outcome = run(port.reroute_approval(&input, &key));
            assert_eq!(outcome.unwrap_err(), want, "status {status}");
        }
    }

    #[test]
    fn status_422_access_codes_deny_but_other_422_stays_invalid() {
        let body = |code: &str, message: &str| {
            serde_json::json!({"error": {"code": code, "message": message}}).to_string()
        };
        for code in [
            "APPROVAL_EVIDENCE_PERMISSION_REQUIRED",
            "APPROVAL_EVIDENCE_SCOPE_FORBIDDEN",
            "APPROVAL_EVIDENCE_SCOPE_REQUIRED",
            "COMPANY_READINESS_ACCESS_REQUIRED",
            "COMPANY_AUTHORITY_REQUIRED",
        ] {
            assert_eq!(
                map_status(422, &body(code, "no access")),
                ItError::Denied("no access".to_owned()),
                "{code}"
            );
            assert_eq!(
                map_status(400, &body(code, "no access")),
                ItError::Denied("no access".to_owned()),
                "{code}"
            );
        }
        for code in [
            "APPROVAL_EVIDENCE_REQUEST_INVALID",
            "APPROVAL_EVIDENCE_UNAVAILABLE",
            "APPROVAL_EVIDENCE_SCOPE_REQUIRED_X",
            "ORGANIZATION_BUSINESS_READINESS_READ_INVALID",
            "VALIDATION_FAILED",
            "X",
        ] {
            assert_eq!(
                map_status(422, &body(code, "bad request")),
                ItError::Invalid("bad request".to_owned()),
                "{code}"
            );
        }
        assert_eq!(
            map_status(422, r#"{"error":{"message":"uncoded"}}"#),
            ItError::Invalid("uncoded".to_owned())
        );
        assert_eq!(map_status(422, ""), ItError::Invalid("http 422".to_owned()));
    }

    #[test]
    fn http_reroute_transport_failure_is_uncertain() {
        let port = http(Rec::down());
        let input = sample_input();
        let outcome = run(port.reroute_approval(&input, &reroute_key(&input)));
        assert!(
            matches!(outcome, Err(ItError::Uncertain(_))),
            "{outcome:?}"
        );
    }

    #[test]
    fn http_reroute_receipt_mismatch_is_uncertain() {
        let input = sample_input();
        for body in [
            receipt_body("rec-1", "inst-1", 9),
            receipt_body("rec-2", "inst-1", 4),
            receipt_body("rec-1", "inst-2", 4),
            receipt_body("rec-2", "inst-2", 4),
        ] {
            let port = http(Rec::new(200, &body));
            let outcome = run(port.reroute_approval(&input, &reroute_key(&input)));
            assert!(
                matches!(outcome, Err(ItError::Uncertain(_))),
                "{body} -> {outcome:?}"
            );
        }
    }

    #[test]
    fn http_reroute_503_is_uncertain_without_retry() {
        let body = serde_json::json!({"error": {"code": "X", "message": "down"}}).to_string();
        let rec = Rec::new(503, &body);
        let seen = rec.clone();
        let port = http(rec);
        let input = sample_input();
        let outcome = run(port.reroute_approval(&input, &reroute_key(&input)));
        let error = outcome.expect_err("503 reroute");
        assert_eq!(error, reroute_uncertain());
        assert!(crate::screens::write_locked(&error));
        assert_eq!(seen.calls().len(), 1);
    }

    #[test]
    fn http_reroute_direct_literal_bypassing_builder_is_refused() {
        let rec = Rec::new(200, &receipt_body("rec-1", "inst-1", 4));
        let seen = rec.clone();
        let port = http(rec);
        let mutations: Vec<Box<dyn Fn(&mut RerouteInput)>> = vec![
            Box::new(|input| input.instance_id = String::new()),
            Box::new(|input| input.instance_id = "bad id".to_owned()),
            Box::new(|input| input.record_id = "bad id".to_owned()),
            Box::new(|input| input.expected_version = 0),
            Box::new(|input| input.instance_version = 0),
            Box::new(|input| input.expected_version = MAX_SAFE + 1),
            Box::new(|input| input.instance_version = MAX_SAFE + 1),
            Box::new(|input| input.approver_user_id = "has space".to_owned()),
            Box::new(|input| input.reason = "ab".to_owned()),
            Box::new(|input| input.reason = "has\ncontrol".to_owned()),
            Box::new(|input| input.reason = "x".repeat(1001)),
        ];
        for mutate in mutations {
            let mut bad = sample_input();
            mutate(&mut bad);
            let outcome = run(port.reroute_approval(&bad, &reroute_key(&bad)));
            assert!(matches!(outcome, Err(ItError::Invalid(_))), "{outcome:?}");
        }
        assert!(seen.calls().is_empty());
    }

    #[test]
    fn stamp_guard_rejects_swapped_port_outcome() {
        let body = r#"{"data":{"evaluatedAt":2000,"approvals":[]}}"#;
        let old_port = http(Rec::new(200, body)).with_context(
            Context::new("co-1", "asg-1", 7, 3, Some("main".to_owned()), None).expect("old"),
        );
        let new_port = http(Rec::new(200, body)).with_context(
            Context::new("co-2", "asg-2", 9, 4, Some("main".to_owned()), None).expect("new"),
        );
        assert_ne!(old_port.scope_stamp(), new_port.scope_stamp());
        let started_old = old_port.scope_stamp();
        let switched = stamp_guard(&started_old, &new_port.scope_stamp(), run(old_port.list_queue()));
        assert!(
            matches!(switched, Err(ItError::Unavailable(ref text)) if text.contains("context changed")),
            "{switched:?}"
        );
        let started_new = new_port.scope_stamp();
        let fresh = stamp_guard(
            &started_new,
            &new_port.scope_stamp(),
            run(new_port.list_queue()),
        )
        .expect("fresh list");
        assert!(fresh.approvals.is_empty());
        let refused = stamp_guard(
            &started_new,
            &new_port.scope_stamp(),
            Err::<ApprovalQueue, _>(ItError::Invalid("refused".into())),
        );
        assert!(matches!(refused, Err(ItError::Invalid(_))));
        let discarded = stamp_guard(
            &started_old,
            &new_port.scope_stamp(),
            Ok(RerouteReceipt {
                id: "rec-1".to_owned(),
                instance_id: "inst-1".to_owned(),
                version: 4,
            }),
        );
        assert!(matches!(discarded, Err(ItError::Unavailable(_))));
    }

    struct Bare;

    impl ApprovalPort for Bare {
        fn list_queue<'a>(&'a self) -> ApprovalFut<'a, ApprovalQueue> {
            Box::pin(async { Err(ItError::Unavailable("unused".into())) })
        }

        fn get_evidence<'a>(
            &'a self,
            _kind: &'a str,
            _record_id: &'a str,
        ) -> ApprovalFut<'a, ApprovalEvidence> {
            Box::pin(async { Err(ItError::Unavailable("unused".into())) })
        }
    }

    #[test]
    fn default_reroute_path_is_invalid_without_sending() {
        let input = sample_input();
        let outcome = run(Bare.reroute_approval(&input, &reroute_key(&input)));
        assert!(matches!(outcome, Err(ItError::Invalid(_))), "{outcome:?}");
    }

    struct Fake {
        seen: Arc<std::sync::Mutex<Vec<(RerouteInput, String)>>>,
    }

    impl ApprovalPort for Fake {
        fn list_queue<'a>(&'a self) -> ApprovalFut<'a, ApprovalQueue> {
            Box::pin(async { Err(ItError::Unavailable("unused".into())) })
        }

        fn get_evidence<'a>(
            &'a self,
            _kind: &'a str,
            _record_id: &'a str,
        ) -> ApprovalFut<'a, ApprovalEvidence> {
            Box::pin(async { Err(ItError::Unavailable("unused".into())) })
        }

        fn reroute_approval<'a>(
            &'a self,
            input: &'a RerouteInput,
            key: &'a str,
        ) -> ApprovalFut<'a, RerouteReceipt> {
            self.seen
                .lock()
                .expect("seen lock")
                .push((input.clone(), key.to_owned()));
            Box::pin(async {
                Ok(RerouteReceipt {
                    id: "rec-1".to_owned(),
                    instance_id: "inst-1".to_owned(),
                    version: 4,
                })
            })
        }
    }

    #[test]
    fn raw_transport_never_reaches_error_line() {
        let raw = "browser request failed: JsValue(NetworkError: Failed to execute 'send' on 'XMLHttpRequest')";
        let read = crate::screens::error_line(&ItError::Unavailable(raw.to_owned()));
        assert_eq!(read, "You appear to be offline. Reconnect, then try again.");
        assert!(!read.contains("JsValue"));
        let write = error_line(&ItError::Uncertain(raw.to_owned()));
        assert!(write.contains("may not have completed"), "{write}");
        assert!(!write.contains("browser request failed"), "{write}");
        assert_eq!(
            crate::screens::error_line(&ItError::Unavailable("http 503".to_owned())),
            "http 503"
        );
        assert_eq!(
            crate::screens::error_line(&ItError::Denied("no access".to_owned())),
            "no access"
        );
    }

    #[test]
    fn fake_round_trip_records_builder_output() {
        let row = sample_row("task");
        let found = sample_evidence("task", "pending", 3);
        let built = new_reroute_input(&row, &found, "new-1", "Approver unavailable").expect("built");
        let fake = Fake {
            seen: Arc::new(std::sync::Mutex::new(Vec::new())),
        };
        let seen = fake.seen.clone();
        let key = reroute_key(&built);
        let receipt = run(fake.reroute_approval(&built, &key)).expect("receipt");
        assert_eq!(receipt.version, 4);
        let recorded = seen.lock().expect("seen lock").clone();
        assert_eq!(recorded, vec![(built, key)]);
    }
}
