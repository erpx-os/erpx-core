use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use dioxus::prelude::*;
use erpx_client::wire::{error_message, escape};
use erpx_client::{Context, Transport};
use serde_json::Value;

use crate::port::{ItError, format_millis};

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

pub type ApprovalFut<'a, T> = Pin<Box<dyn Future<Output = Result<T, ItError>> + Send + 'a>>;

pub trait ApprovalPort: Send + Sync {
    fn list_queue<'a>(&'a self) -> ApprovalFut<'a, ApprovalQueue>;
    fn get_evidence<'a>(
        &'a self,
        kind: &'a str,
        record_id: &'a str,
    ) -> ApprovalFut<'a, ApprovalEvidence>;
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
            Err(map_status(reply.status, &reply.body))
        })
    }
}

pub(crate) fn map_status(status: u16, body: &str) -> ItError {
    let message = error_message(body).unwrap_or_else(|| format!("http {status}"));
    match status {
        401 | 403 => ItError::Unauthorized,
        404 => ItError::NotFound,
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

pub fn error_line(error: &ItError) -> String {
    error_line_with(error, SIGN_IN_TEXT, "That approval record was not found.")
}

pub(crate) fn error_line_with(error: &ItError, sign_in: &str, not_found: &str) -> String {
    match error {
        ItError::Unauthorized => sign_in.to_owned(),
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
                if retryable(error) {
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
    ApprovalOversight(port, holding_slug, None)
}

#[allow(non_snake_case)]
pub fn ApprovalRecord(
    port: Arc<dyn ApprovalPort>,
    holding_slug: String,
    kind: String,
    record_id: String,
) -> Element {
    ApprovalOversight(port, holding_slug, Some((kind, record_id)))
}

#[allow(non_snake_case)]
fn ApprovalOversight(
    port: Arc<dyn ApprovalPort>,
    holding_slug: String,
    initial: Option<(String, String)>,
) -> Element {
    let first = port.clone();
    let list = use_resource(move || {
        let p = first.clone();
        async move {
            let stamp = p.scope_stamp();
            let outcome = p.list_queue().await;
            if stamp != p.scope_stamp() {
                Err(stale())
            } else {
                outcome
            }
        }
    });
    let mut picked = use_signal(|| initial);
    let second = port.clone();
    let evidence = use_resource(move || {
        let p = second.clone();
        async move {
            let stamp = p.scope_stamp();
            match picked.read().clone() {
                Some((kind, record_id)) => {
                    let outcome = p.get_evidence(&kind, &record_id).await;
                    if stamp != p.scope_stamp() {
                        Err(stale())
                    } else {
                        outcome.map(Some)
                    }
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
                    }
                }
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
