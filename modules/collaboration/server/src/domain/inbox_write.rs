//! Pure domain contract for the native Inbox write commands.
//!
//! Mirrors the retained TypeScript contracts exactly: the `noticeInput`
//! zod schema (collaboration domain/inbox.ts), the route state-body guard
//! (422 `INVALID_INBOX_STATE`), the broadcast scope guard and the
//! read/archived timestamp projection (native `broadcast_scope_allowed`
//! and `project_timestamps` in this module). No axum, sqlx, pool or I/O
//! lives here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Retained `staffNotificationSourceTypes` (domain/staff-notifications.ts):
/// the legacy types whose visibility the staff-notification resolver owns.
pub const STAFF_NOTIFICATION_SOURCE_TYPES: &[&str] = &[
    "invoice", "journal", "organization_change", "company_business_acceptance",
    "customer_identity", "customer_duplicate", "customer_access", "support_sla_alert",
    "support_incident", "support_policy", "support_ticket", "support_session",
    "iam_access_review", "payroll_correction", "payroll_advance", "staff_task_alert",
    "maintenance_work", "maintenance_plan", "project_handoff", "field_service_order",
    "commerce_order", "collaboration_action", "operational_exception",
    "learning_assignment", "benefit_election", "talent_application",
    "marketing_candidate", "manufacturing_order", "crm_lead", "crm_activity",
    "landed_cost", "stock_count", "customer_followup", "supplier_bill",
    "procurement_rfq", "supplier_promise", "inventory_transit", "quality_hold",
    "quality_alert", "supplier_batch", "refund", "legal", "retirement_clearance",
    "roster_week", "roster_request", "roster_coverage", "overtime", "leave",
    "leave_cancellation", "expense", "request", "task", "post", "handbook",
    "handbook_article",
];

pub fn validation_failed(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

pub fn invalid_state() -> BusinessError {
    BusinessError::invalid(
        "INVALID_INBOX_STATE",
        "Choose a read or archive state.",
    )
}

pub fn item_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "INBOX_ITEM_NOT_FOUND",
        "This update is unavailable.",
    )
}

pub fn field_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_FIELD_INBOX_REQUIRED",
        "This Field Inbox operation requires its native owner.",
    )
}

/// Retained `noticeInput`, after zod `.trim()` transforms: title 1..=160,
/// body 1..=5000 (both trimmed first), recipients at most 100 strings of
/// 1..=160, optional audience `{kind, id}`, and exactly one of audience
/// or a non-empty recipient list. Unknown keys are dropped by zod's
/// default object parsing; the native parser keeps only the schema keys.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NoticeInput {
    pub title: String,
    pub body: String,
    pub recipients: Vec<String>,
    pub audience: Option<Audience>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Audience {
    pub kind: AudienceKind,
    pub id: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AudienceKind {
    Company,
    Branch,
    Department,
}

impl AudienceKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            AudienceKind::Company => "company",
            AudienceKind::Branch => "branch",
            AudienceKind::Department => "department",
        }
    }
}

fn trimmed(value: &Value) -> Option<String> {
    value.as_str().map(|text| text.trim().to_owned())
}

fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

fn bounded_id(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    (!text.is_empty() && utf16_len(text) <= 160).then(|| text.to_owned())
}

/// Parse the retained `noticeInput` schema. Every zod failure collapses
/// to the retained envelope's first issue only at the message level; the
/// native boundary returns `VALIDATION_FAILED` (422) with the schema's
/// own message for the refine and bound messages below.
pub fn parse_notice_input(raw: &Value) -> Result<NoticeInput, BusinessError> {
    let object = raw
        .as_object()
        .ok_or_else(|| validation_failed("Provide a valid collaboration value."))?;
    let title = object
        .get("title")
        .and_then(trimmed)
        .filter(|text| !text.is_empty() && utf16_len(text) <= 160)
        .ok_or_else(|| validation_failed("Provide a notice title."))?;
    let body = object
        .get("body")
        .and_then(trimmed)
        .filter(|text| !text.is_empty() && utf16_len(text) <= 5000)
        .ok_or_else(|| validation_failed("Provide a notice body."))?;

    let mut recipients: Vec<String> = Vec::new();
    if let Some(value) = object.get("recipients") {
        let list = value
            .as_array()
            .ok_or_else(|| validation_failed("Provide notice recipients."))?;
        if list.len() > 100 {
            return Err(validation_failed("Provide notice recipients."));
        }
        for entry in list {
            recipients.push(
                bounded_id(entry)
                    .ok_or_else(|| validation_failed("Provide notice recipients."))?,
            );
        }
    }

    let mut audience: Option<Audience> = None;
    if let Some(value) = object.get("audience") {
        if !value.is_null() {
            let fields = value
                .as_object()
                .ok_or_else(|| validation_failed("Provide a broadcast audience."))?;
            let kind = match fields.get("kind").and_then(Value::as_str) {
                Some("company") => AudienceKind::Company,
                Some("branch") => AudienceKind::Branch,
                Some("department") => AudienceKind::Department,
                _ => return Err(validation_failed("Provide a broadcast audience.")),
            };
            let id = fields
                .get("id")
                .and_then(bounded_id)
                .ok_or_else(|| validation_failed("Provide a broadcast audience."))?;
            audience = Some(Audience { kind, id });
        }
    }

    // Retained refine: exactly one of audience / named recipients.
    let exactly_one = (audience.is_some() && recipients.is_empty())
        || (audience.is_none() && !recipients.is_empty());
    if !exactly_one {
        return Err(validation_failed(
            "Choose named recipients or one broadcast audience.",
        ));
    }
    Ok(NoticeInput {
        title,
        body,
        recipients,
        audience,
    })
}

/// Retained route state-body guard: an object carrying `read` and/or
/// `archived`, each boolean when present. Extra keys are ignored by the
/// retained route (it forwards the parsed object to the application,
/// which reads only these two fields).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct InboxStateInput {
    pub read: Option<bool>,
    pub archived: Option<bool>,
}

pub fn parse_state_input(raw: &Value) -> Result<InboxStateInput, BusinessError> {
    let object = raw.as_object().ok_or_else(invalid_state)?;
    let read_in = object.contains_key("read");
    let archived_in = object.contains_key("archived");
    if !read_in && !archived_in {
        return Err(invalid_state());
    }
    let read = match object.get("read") {
        Some(value) => Some(value.as_bool().ok_or_else(invalid_state)?),
        None => None,
    };
    let archived = match object.get("archived") {
        Some(value) => Some(value.as_bool().ok_or_else(invalid_state)?),
        None => None,
    };
    Ok(InboxStateInput { read, archived })
}

/// The signed actor scope the retained write commands read.
#[derive(Clone, Debug)]
pub struct InboxActor {
    pub company_id: String,
    pub user_id: String,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    /// `hasPermission(actor, "inbox.notice.broadcast")` on the signed
    /// context; the role-allow SQL is the repository port below.
    pub can_broadcast: bool,
    /// Selected assignment id for the ledger audit row.
    pub assignment_id: String,
}

/// One organization node as the retained `audienceNode` read returns it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AudienceNode {
    pub kind: String,
    pub branch_id: Option<String>,
}

/// Retained broadcast scope guard (native `broadcast_scope_allowed`):
/// `!node || kind mismatch || company-audience outside actor company ||
/// department-scoped actor aiming elsewhere || branch-scoped actor aiming
/// at company || branch-scoped actor aiming at another branch ||
/// branch-scoped actor aiming at a department in another branch`.
pub fn broadcast_scope_allowed(
    actor: &InboxActor,
    audience: Audience,
    node: Option<&AudienceNode>,
) -> bool {
    let Some(node) = node else {
        return false;
    };
    if node.kind != audience.kind.as_str() {
        return false;
    }
    if audience.kind == AudienceKind::Company && audience.id != actor.company_id {
        return false;
    }
    if actor.department_id.is_some() && audience.id != actor.department_id.as_deref().unwrap_or_default() {
        return false;
    }
    if actor.branch_id.is_some() && audience.kind == AudienceKind::Company {
        return false;
    }
    if actor.branch_id.is_some()
        && audience.kind == AudienceKind::Branch
        && Some(audience.id.as_str()) != actor.branch_id.as_deref()
    {
        return false;
    }
    if actor.branch_id.is_some()
        && audience.kind == AudienceKind::Department
        && node.branch_id.as_deref() != actor.branch_id.as_deref()
    {
        return false;
    }
    true
}

/// Retained recipient normalization: drop the sender, first occurrence
/// wins (`[...new Set(ids.filter(v => v !== actor.userId))]`).
pub fn normalize_recipients(actor_user: &str, ids: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in ids {
        if id != actor_user && !out.iter().any(|seen| seen == id) {
            out.push(id.clone());
        }
    }
    out
}

/// Retained read/archived timestamp projection: undefined keeps the
/// current value, true stamps `now` only when unset, false clears.
pub fn project_timestamps(
    state: InboxStateInput,
    current_read_at: Option<i64>,
    current_archived_at: Option<i64>,
    now: i64,
) -> (Option<i64>, Option<i64>) {
    let read_at = match state.read {
        None => current_read_at,
        Some(true) => Some(current_read_at.unwrap_or(now)),
        Some(false) => None,
    };
    let archived_at = match state.archived {
        None => current_archived_at,
        Some(true) => Some(current_archived_at.unwrap_or(now)),
        Some(false) => None,
    };
    (read_at, archived_at)
}

/// Retained preview text for the notice event row.
pub fn notice_preview(title: &str, body: &str) -> String {
    format!("{title} \u{2014} {body}")
}

/// Retained `audience_json` for named sends.
pub fn named_audience_json(recipients: &[String]) -> String {
    serde_json::json!({"kind": "named", "ids": recipients}).to_string()
}

/// Retained `audience_json` for broadcast sends: the zod audience object.
pub fn audience_json(audience: Audience) -> String {
    serde_json::json!({"kind": audience.kind.as_str(), "id": audience.id}).to_string()
}

/// The `{data}` receipt of a successful notice send.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct NoticeReceipt {
    pub id: String,
    #[serde(rename = "recipientCount")]
    pub recipient_count: i64,
}

/// The `{data}` payload of a successful delivery-state change.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxStateReceipt {
    pub id: String,
    pub read_at: Option<i64>,
    pub archived_at: Option<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn notice_input_mirrors_the_zod_schema() {
        let named = parse_notice_input(&json!({
            "title": "  Hi  ", "body": " Body ", "recipients": ["u-2"]
        }))
        .unwrap();
        assert_eq!(named.title, "Hi");
        assert_eq!(named.body, "Body");
        assert_eq!(named.recipients, ["u-2"]);
        assert_eq!(named.audience, None);

        let broadcast = parse_notice_input(&json!({
            "title": "Hi", "body": "B", "audience": {"kind": "branch", "id": "b-1"}
        }))
        .unwrap();
        assert_eq!(
            broadcast.audience,
            Some(Audience {
                kind: AudienceKind::Branch,
                id: "b-1".into()
            })
        );

        // Neither, both, and out-of-bound shapes all fail the refine/bounds.
        assert!(parse_notice_input(&json!({"title": "t", "body": "b"})).is_err());
        assert!(parse_notice_input(&json!({
            "title": "t", "body": "b", "recipients": ["u"],
            "audience": {"kind": "company", "id": "c"}
        }))
        .is_err());
        assert!(parse_notice_input(&json!({
            "title": "   ", "body": "b", "recipients": ["u"]
        }))
        .is_err());
        assert!(parse_notice_input(&json!({
            "title": "t", "body": "b", "recipients": [""]
        }))
        .is_err());
        assert!(parse_notice_input(&json!({
            "title": "t", "body": "b", "audience": {"kind": "holding", "id": "c"}
        }))
        .is_err());
        let many: Vec<Value> = (0..101).map(|_| json!("u")).collect();
        assert!(parse_notice_input(&json!({
            "title": "t", "body": "b", "recipients": many
        }))
        .is_err());
    }

    #[test]
    fn state_input_mirrors_the_route_guard() {
        assert_eq!(
            parse_state_input(&json!({"read": true})).unwrap(),
            InboxStateInput {
                read: Some(true),
                archived: None
            }
        );
        assert!(parse_state_input(&json!({})).is_err());
        assert!(parse_state_input(&json!({"read": "yes"})).is_err());
        assert!(parse_state_input(&json!("read")).is_err());
        let error = parse_state_input(&json!({})).unwrap_err();
        assert_eq!(error.code, "INVALID_INBOX_STATE");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn broadcast_scope_guard_matches_the_retained_conjunction() {
        let actor = InboxActor {
            company_id: "c-1".into(),
            user_id: "u-1".into(),
            role: "manager".into(),
            branch_id: Some("b-1".into()),
            department_id: None,
            can_broadcast: true,
            assignment_id: "a-1".into(),
        };
        let node = AudienceNode {
            kind: "branch".into(),
            branch_id: None,
        };
        assert!(broadcast_scope_allowed(
            &actor,
            Audience {
                kind: AudienceKind::Branch,
                id: "b-1".into()
            },
            Some(&node)
        ));
        assert!(!broadcast_scope_allowed(
            &actor,
            Audience {
                kind: AudienceKind::Branch,
                id: "b-2".into()
            },
            Some(&node)
        ));
        assert!(!broadcast_scope_allowed(
            &actor,
            Audience {
                kind: AudienceKind::Company,
                id: "c-1".into()
            },
            Some(&AudienceNode {
                kind: "company".into(),
                branch_id: None
            })
        ));
        // Department-scoped actor may only target its own department id.
        let dept_actor = InboxActor {
            department_id: Some("d-1".into()),
            ..actor.clone()
        };
        assert!(!broadcast_scope_allowed(
            &dept_actor,
            Audience {
                kind: AudienceKind::Department,
                id: "d-2".into()
            },
            Some(&AudienceNode {
                kind: "department".into(),
                branch_id: Some("b-1".into())
            })
        ));
        assert!(broadcast_scope_allowed(
            &actor,
            Audience {
                kind: AudienceKind::Department,
                id: "d-1".into()
            },
            Some(&AudienceNode {
                kind: "department".into(),
                branch_id: Some("b-1".into())
            })
        ));
        assert!(!broadcast_scope_allowed(
            &actor,
            Audience {
                kind: AudienceKind::Branch,
                id: "b-1".into()
            },
            None
        ));
    }

    #[test]
    fn timestamp_projection_keeps_clears_and_stamps() {
        assert_eq!(
            project_timestamps(
                InboxStateInput {
                    read: Some(true),
                    archived: None
                },
                Some(5),
                Some(9),
                100
            ),
            (Some(5), Some(9))
        );
        assert_eq!(
            project_timestamps(
                InboxStateInput {
                    read: Some(true),
                    archived: Some(false)
                },
                None,
                Some(9),
                100
            ),
            (Some(100), None)
        );
        let mut ids = normalize_recipients("u-1", &["u-1".into(), "u-2".into(), "u-2".into()]);
        assert_eq!(ids, ["u-2"]);
        ids.clear();
        assert!(ids.is_empty());
    }
}
