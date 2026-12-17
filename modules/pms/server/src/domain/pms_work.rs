//! PMS operational work rows and their retained presentation.
//!
//! Native successor of the retained TypeScript `pmsWork` owner read
//! (`adapters/pms.ts` + `application/pms.ts` + `application/home.ts`
//! `pmsOperationalWork` + `domain/home.ts` `taskView`): the rows are the
//! `PMS_RD_HOME_TASKS` operational task rows (stay/task/room/transfer/
//! refund/correction/shift/night, each already scoped by Company, branch
//! when scoped, the closed permission flags and the readable-source
//! assignment EXISTS in SQL), and each row derives exactly the
//! presentation the retained `taskView` emitted — title, detail, href,
//! status, queue/`canAct`, next action, blocker, responsible queue and
//! relationships. There is no due date in the retained mapping, so none
//! is invented here.
//!
//! The retained owner gates are deny-to-empty, never errors:
//! an actor needs `pms.read`, or `finance.read` together with
//! `pms.reports`; department-scoped and beta contexts contribute
//! nothing. The Work snapshot's production module gate (`pms`) and its
//! `!beta` job skip stay binding concerns (beta is also denied here).
//!
//! The `pms.front-desk` purchase overlay of the retained adapter is a
//! pure function of the presented item: without history the source
//! contributes nothing ([`purchase_visible`]); with
//! `settle_existing = false` every item loses its action and waits.
//! `new_work` was never consulted by that overlay. The retained adapter
//! also appended POS room-charge reversal rows (`stage = "pms"`) after
//! these rows under the same overlay; that queue is POS-owned and stays
//! a Work Projection binding concern, not part of this port.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};

pub const PERMISSION_PMS_READ: &str = "pms.read";
pub const PERMISSION_FINANCE_READ: &str = "finance.read";
pub const PERMISSION_PMS_REPORTS: &str = "pms.reports";

/// Task labels the retained operational SQL can emit, with the retained
/// `taskView` action text for each label.
pub const LABEL_ACTIONS: &[(&str, &str)] = &[
    ("arrivals", "Check in"),
    ("departures", "Check out"),
    ("housekeeping", "Prepare room"),
    ("inspection", "Inspect room"),
    ("transfers", "Verify bank transfer"),
    ("corrections", "Review charge correction"),
    ("refunds", "Review refund"),
    ("variance", "Review cash variance"),
    ("shift", "Close cashier shift"),
    ("night", "Resolve day-close blockers"),
];

/// Record kinds the retained operational task SQL can emit.
pub const WORK_KINDS: &[&str] = &[
    "stay",
    "task",
    "room",
    "transfer",
    "refund",
    "correction",
    "shift",
    "night",
];

pub fn source_invalid_work() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_WORK_SOURCE_INVALID",
        "The PMS work source is not available.",
    )
}

/// Selected-context facts for one PMS work read. Carried by the caller
/// (Account session + Work Context); this port never mints authority.
/// `assignment_id` is the readable-source assignment bind the retained
/// SQL checks in its EXISTS clause; `beta` marks a beta resource slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PmsWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub beta: bool,
    pub assignment_id: Option<String>,
    pub permissions: Vec<String>,
}

impl PmsWorkActor {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// Retained `pmsWork` gate (`application/pms.ts`, mirrored in
    /// `adapters/pms.ts`): `pms.read`, or `finance.read` with
    /// `pms.reports`; never department-scoped or beta contexts.
    pub fn work_allowed(&self) -> bool {
        !self.beta
            && self.department_id.is_none()
            && (self.has_permission(PERMISSION_PMS_READ)
                || (self.has_permission(PERMISSION_FINANCE_READ)
                    && self.has_permission(PERMISSION_PMS_REPORTS)))
    }
}

/// One retained operational task row, exactly as the closed
/// `PMS_RD_HOME_TASKS` plan returns it: the PMS source columns plus
/// `label`, `urgent`, `actionable`, `room_number` and `page_key`.
/// `data` is the source `jsonb` (the union builds transfer/correction
/// objects), so it may arrive as a JSON string to decode.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PmsWorkRow {
    pub id: String,
    pub property_id: String,
    pub kind: String,
    pub data: serde_json::Value,
    pub version: i64,
    pub updated_at: i64,
    pub company_id: String,
    pub branch_id: String,
    pub property_name: String,
    pub business_date: String,
    pub label: String,
    pub urgent: bool,
    pub actionable: bool,
    pub room_number: Option<String>,
    pub page_key: String,
}

fn bounded_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200
}

fn js_string(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        serde_json::Value::Bool(flag) => flag.to_string(),
        serde_json::Value::Number(number) => number.to_string(),
        serde_json::Value::Null => "null".to_owned(),
        serde_json::Value::Array(values) => {
            values.iter().map(js_string).collect::<Vec<_>>().join(",")
        }
        serde_json::Value::Object(_) => "[object Object]".to_owned(),
    }
}

/// `URLSearchParams` form-urlencoding, as the retained href building
/// applied it to property/record/guest identifiers and queue values.
fn form_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'*' | b'-' | b'.' | b'_' => {
                out.push(byte as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

struct QueryParams {
    pairs: Vec<(String, String)>,
}

impl QueryParams {
    fn new() -> Self {
        Self { pairs: Vec::new() }
    }
    fn append(&mut self, key: &str, value: &str) {
        self.pairs.push((key.to_owned(), value.to_owned()));
    }
    /// `URLSearchParams.set`: replace the first occurrence in place,
    /// otherwise append.
    fn set(&mut self, key: &str, value: &str) {
        if let Some(pair) = self.pairs.iter_mut().find(|pair| pair.0 == key) {
            pair.1 = value.to_owned();
        } else {
            self.append(key, value);
        }
    }
    fn delete(&mut self, key: &str) {
        self.pairs.retain(|pair| pair.0 != key);
    }
    fn render(&self) -> String {
        self.pairs
            .iter()
            .map(|(key, value)| format!("{}={}", form_encode(key), form_encode(value)))
            .collect::<Vec<_>>()
            .join("&")
    }
}

/// Retained `sourceRecordLabel` for the kinds this port emits, with the
/// same first-letter-uppercase fallback for any other kind.
pub fn source_record_label(kind: &str) -> String {
    let label = match kind {
        "reservation" => "Reservation",
        "stay" => "Stay",
        "guest_account" => "Guest Account",
        "refund" => "Refund",
        "correction" => "Correction",
        "shift" => "Shift",
        "night" => "Night audit",
        "room" => "Room",
        "task" => "Housekeeping task",
        "block" => "Room block",
        "transfer" => "Transfer",
        "pms_record" => "Hotel work",
        _ => {
            let spaced = kind.replace('_', " ");
            let mut chars = spaced.chars();
            return match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => spaced,
            };
        }
    };
    label.to_owned()
}

/// Retained `pmsSourceLink` section for a source kind.
pub fn source_section(kind: &str) -> &'static str {
    match kind {
        "stay" => "front-desk",
        "reservation" => "reservations",
        "room" | "task" | "block" => "housekeeping",
        "shift" => "cashier",
        "night" => "night-audit",
        _ => "guest-accounts",
    }
}

pub fn label_action(label: &str) -> Option<&'static str> {
    LABEL_ACTIONS
        .iter()
        .find(|(key, _)| *key == label)
        .map(|(_, action)| *action)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PmsWorkQueue {
    Todo,
    Waiting,
}

impl PmsWorkQueue {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Waiting => "waiting",
        }
    }
}

/// A `pms_record` source reference, as the retained `taskView` emitted
/// in the item's `source` field. Carries identity and read version,
/// never command authority.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PmsWorkSourceRef {
    pub kind: String,
    pub id: String,
    pub version: i64,
    pub href: String,
    pub label: String,
}

/// The exact presentation facts of one retained PMS work item
/// (`PmsHomeTask`): the Work Projection binding maps these fields onto
/// its `pms` work-item fact without re-deriving any of them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PmsWorkItem {
    pub id: String,
    /// The PMS record kind (`stay`, `task`, `room`, `transfer`, ...).
    pub kind: String,
    /// Always `pms_record`, as in the retained view.
    pub source_kind: String,
    pub source_version: i64,
    pub property_id: String,
    pub property_name: String,
    pub business_date: String,
    pub section: String,
    pub label: String,
    pub urgent: bool,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: PmsWorkQueue,
    pub can_act: bool,
    /// `approval` or `work`, as retained.
    pub action_kind: String,
    pub responsible_queue: Option<String>,
    pub next_action: String,
    pub blocker: Option<String>,
    pub relationships: Vec<String>,
    pub source: PmsWorkSourceRef,
}

impl PmsWorkItem {
    /// Purchase-redacted action fact, mirroring the retained `pmsWork`
    /// drain overlay: with a `pms.front-desk` purchase that cannot
    /// settle existing work, every item loses its action.
    pub fn purchase_can_act(&self, purchase: Option<&PmsFrontDeskPurchase>) -> bool {
        self.can_act && purchase.is_none_or(|purchase| purchase.settle_existing)
    }

    /// Purchase-redacted queue, mirroring the retained overlay:
    /// draining purchases wait, everything else keeps its queue.
    pub fn purchase_queue(&self, purchase: Option<&PmsFrontDeskPurchase>) -> PmsWorkQueue {
        match purchase {
            Some(purchase) if !purchase.settle_existing => PmsWorkQueue::Waiting,
            _ => self.queue,
        }
    }
}

/// The `pms.front-desk` purchase facts the retained `pmsWork` adapter
/// consulted. `None` at the call site means disabled enforcement,
/// which leaves the rows untouched. `new_work` is carried for the
/// binding's completeness; the retained overlay never consulted it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PmsFrontDeskPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

/// Retained history gate: a purchase without history contributes no
/// items at all (the binding skips this source entirely).
pub fn purchase_visible(purchase: Option<&PmsFrontDeskPurchase>) -> bool {
    purchase.is_none_or(|purchase| purchase.history)
}

impl PmsWorkRow {
    /// Retained `decodePmsSource`: a string payload is parsed, an
    /// object payload is used as-is.
    fn decoded_data(&self) -> serde_json::Value {
        match &self.data {
            serde_json::Value::String(text) => {
                serde_json::from_str(text).unwrap_or(serde_json::Value::Null)
            }
            other => other.clone(),
        }
    }

    pub fn validate_source(&self) -> Result<(), BusinessError> {
        let valid = bounded_id(&self.id)
            && bounded_id(&self.property_id)
            && WORK_KINDS.contains(&self.kind.as_str())
            && label_action(&self.label).is_some()
            && self.version >= 1
            && self.updated_at >= 0
            && self.business_date.chars().count() == 10
            && self.decoded_data().is_object();
        if valid {
            Ok(())
        } else {
            Err(source_invalid_work())
        }
    }

    /// Retained `taskView` over this row for `actor`. Callers validate
    /// the source first; an unvalidated row still maps deterministically
    /// (unknown labels fall back to the label text itself, which the
    /// retained JS would have read as `undefined` — validation rejects
    /// such rows before they reach a caller).
    pub fn view(&self, actor: &PmsWorkActor) -> PmsWorkItem {
        let data = self.decoded_data();
        let field = |key: &str| data.get(key);
        let text = |key: &str| field(key).and_then(serde_json::Value::as_str);

        // pmsSourceLink parameters, in retained order.
        let section = source_section(&self.kind);
        let mut query = QueryParams::new();
        query.append("property", &self.property_id);
        query.append("record", &self.id);
        if let Some(guest_account) = text("guestAccountId") {
            query.append("guestAccount", guest_account);
        }
        if self.kind == "guest_account" {
            query.append("guestAccount", &self.id);
        }
        if self.kind == "task" {
            query.append("task", &self.id);
        }
        if matches!(self.kind.as_str(), "transfer" | "refund") {
            query.append("queue", "approval");
        }
        if self.kind == "correction" {
            query.append("queue", "corrections");
        }

        let payout = self.kind == "refund" && text("state") == Some("approved");
        let action = if payout {
            "Pay approved refund"
        } else {
            label_action(&self.label).unwrap_or(&self.label)
        };
        let approval = matches!(self.kind.as_str(), "transfer" | "correction" | "refund")
            && self.actionable
            && !payout;
        if !approval {
            query.delete("queue");
        }
        if self.kind == "stay" {
            query.set("queue", &self.label);
        }
        let href = if self.kind == "transfer" {
            format!(
                "/finance/hotels?property={}&transfer={}",
                form_encode(&self.property_id),
                form_encode(&self.id)
            )
        } else {
            format!("/pms/{section}?{}", query.render())
        };
        let room = self.room_number.clone().or_else(|| {
            if self.kind == "room" {
                field("number").map(js_string)
            } else {
                None
            }
        });
        let assigned = field("assigneeId")
            .is_some_and(|value| value == &serde_json::Value::String(actor.user_id.clone()));
        let status = match field("state") {
            Some(state) if !state.is_null() => js_string(state),
            _ => match field("cleanliness") {
                Some(cleanliness) => js_string(cleanliness),
                None => "pending".to_owned(),
            },
        };
        PmsWorkItem {
            id: self.id.clone(),
            kind: self.kind.clone(),
            source_kind: "pms_record".to_owned(),
            source_version: self.version,
            property_id: self.property_id.clone(),
            property_name: self.property_name.clone(),
            business_date: self.business_date.clone(),
            section: section.to_owned(),
            label: self.label.clone(),
            urgent: self.urgent,
            title: format!(
                "{}{} · {action}",
                self.property_name,
                room.map(|room| format!(" · {room}")).unwrap_or_default()
            ),
            detail: format!("Business date {}", self.business_date),
            href: href.clone(),
            status,
            updated_at: self.updated_at,
            queue: if self.actionable {
                PmsWorkQueue::Todo
            } else {
                PmsWorkQueue::Waiting
            },
            can_act: self.actionable,
            action_kind: if approval {
                "approval".to_owned()
            } else {
                "work".to_owned()
            },
            responsible_queue: if self.kind == "transfer" {
                Some("Finance approver".to_owned())
            } else if payout {
                Some("Cashier".to_owned())
            } else {
                None
            },
            next_action: if self.actionable {
                if self.kind == "transfer" {
                    "Match imported bank evidence to this hotel transfer".to_owned()
                } else {
                    action.to_owned()
                }
            } else {
                "Waiting for independent review".to_owned()
            },
            blocker: if self.urgent {
                Some(action.to_owned())
            } else {
                None
            },
            relationships: vec![if approval {
                "approval".to_owned()
            } else if assigned || payout {
                "assigned".to_owned()
            } else {
                "team".to_owned()
            }],
            source: PmsWorkSourceRef {
                kind: self.kind.clone(),
                id: self.id.clone(),
                version: self.version,
                href,
                label: source_record_label(&self.kind),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn actor(permissions: &[&str]) -> PmsWorkActor {
        PmsWorkActor {
            user_id: "user-1".into(),
            company_id: "company".into(),
            branch_id: Some("branch-1".into()),
            department_id: None,
            beta: false,
            assignment_id: Some("grant-1".into()),
            permissions: permissions.iter().map(|v| (*v).to_owned()).collect(),
        }
    }

    fn row(kind: &str, data: serde_json::Value, label: &str) -> PmsWorkRow {
        PmsWorkRow {
            id: "rec-1".into(),
            property_id: "prop-1".into(),
            kind: kind.into(),
            data,
            version: 3,
            updated_at: 100,
            company_id: "company".into(),
            branch_id: "branch-1".into(),
            property_name: "Riverside".into(),
            business_date: "2026-11-04".into(),
            label: label.into(),
            urgent: false,
            actionable: true,
            room_number: None,
            page_key: "1".into(),
        }
    }

    #[test]
    fn gate_matches_retained_pms_work_permission_rule() {
        assert!(actor(&["pms.read"]).work_allowed());
        assert!(actor(&["finance.read", "pms.reports"]).work_allowed());
        // finance.read alone never suffices; neither does pms.reports alone.
        assert!(!actor(&["finance.read"]).work_allowed());
        assert!(!actor(&["pms.reports"]).work_allowed());
        assert!(!actor(&[]).work_allowed());
        let mut department = actor(&["pms.read"]);
        department.department_id = Some("dept-1".into());
        assert!(!department.work_allowed());
        let mut beta = actor(&["pms.read"]);
        beta.beta = true;
        assert!(!beta.work_allowed());
    }

    #[test]
    fn transfer_approval_presentation_matches_task_view() {
        let who = actor(&["pms.read"]);
        let mut transfer = row(
            "transfer",
            json!({"state": "pending", "recordedBy": "other"}),
            "transfers",
        );
        let item = transfer.view(&who);
        assert_eq!(item.title, "Riverside · Verify bank transfer");
        assert_eq!(item.detail, "Business date 2026-11-04");
        assert_eq!(item.href, "/finance/hotels?property=prop-1&transfer=rec-1");
        assert_eq!(item.source.href, item.href);
        assert_eq!(item.status, "pending");
        assert_eq!(item.queue, PmsWorkQueue::Todo);
        assert!(item.can_act);
        assert_eq!(item.action_kind, "approval");
        assert_eq!(item.responsible_queue.as_deref(), Some("Finance approver"));
        assert_eq!(
            item.next_action,
            "Match imported bank evidence to this hotel transfer"
        );
        assert_eq!(item.blocker, None);
        assert_eq!(item.relationships, ["approval"]);
        assert_eq!(item.section, "guest-accounts");
        assert_eq!(item.source.label, "Transfer");
        assert_eq!(item.source_kind, "pms_record");
        assert_eq!(item.source_version, 3);

        // The recording cashier waits instead of approving.
        transfer.actionable = false;
        let waiting = transfer.view(&who);
        assert_eq!(waiting.queue, PmsWorkQueue::Waiting);
        assert_eq!(waiting.next_action, "Waiting for independent review");
        assert_eq!(waiting.action_kind, "work");
        assert_eq!(waiting.relationships, ["team"]);
    }

    #[test]
    fn refund_payout_and_requested_review_present_differently() {
        let who = actor(&["pms.read"]);
        let payout_row = row(
            "refund",
            json!({"state": "approved", "requestedBy": "other", "guestAccountId": "ga-1"}),
            "refunds",
        );
        let payout = payout_row.view(&who);
        assert_eq!(payout.title, "Riverside · Pay approved refund");
        assert_eq!(
            payout.href,
            "/pms/guest-accounts?property=prop-1&record=rec-1&guestAccount=ga-1"
        );
        assert_eq!(payout.action_kind, "work");
        assert_eq!(payout.responsible_queue.as_deref(), Some("Cashier"));
        assert_eq!(payout.next_action, "Pay approved refund");
        assert_eq!(payout.relationships, ["assigned"]);

        let requested = row(
            "refund",
            json!({"state": "requested", "guestAccountId": "ga-1"}),
            "refunds",
        )
        .view(&who);
        assert_eq!(requested.title, "Riverside · Review refund");
        assert_eq!(
            requested.href,
            "/pms/guest-accounts?property=prop-1&record=rec-1&guestAccount=ga-1&queue=approval"
        );
        assert_eq!(requested.action_kind, "approval");
        assert_eq!(requested.responsible_queue, None);
    }

    #[test]
    fn stay_task_and_room_hrefs_follow_source_link_rules() {
        let who = actor(&["pms.read"]);
        let stay = row(
            "stay",
            json!({"state": "reserved", "arrival": "2026-11-04", "roomId": "room-1", "guestAccountId": "ga-1"}),
            "arrivals",
        );
        let mut stay_row = stay.clone();
        stay_row.room_number = Some("101".into());
        let item = stay_row.view(&who);
        assert_eq!(item.title, "Riverside · 101 · Check in");
        assert_eq!(
            item.href,
            "/pms/front-desk?property=prop-1&record=rec-1&guestAccount=ga-1&queue=arrivals"
        );
        assert_eq!(item.section, "front-desk");
        assert_eq!(item.relationships, ["team"]);

        let task = row(
            "task",
            json!({"state": "dirty", "roomId": "room-1", "assigneeId": "user-1"}),
            "housekeeping",
        );
        let item = task.view(&who);
        assert_eq!(item.title, "Riverside · Prepare room");
        assert_eq!(
            item.href,
            "/pms/housekeeping?property=prop-1&record=rec-1&task=rec-1"
        );
        assert_eq!(item.relationships, ["assigned"]);

        // A room row takes its number from its own data when no joined
        // room_number is present, and its status from cleanliness.
        let room = row(
            "room",
            json!({"active": true, "cleanliness": "dirty", "number": "102"}),
            "housekeeping",
        );
        let item = room.view(&who);
        assert_eq!(item.title, "Riverside · 102 · Prepare room");
        assert_eq!(item.status, "dirty");
        assert_eq!(item.href, "/pms/housekeeping?property=prop-1&record=rec-1");
    }

    #[test]
    fn urgent_rows_carry_the_label_action_as_blocker() {
        let who = actor(&["pms.read"]);
        let mut night = row("night", json!({"state": "blocked"}), "night");
        night.urgent = true;
        let item = night.view(&who);
        assert_eq!(item.title, "Riverside · Resolve day-close blockers");
        assert_eq!(item.blocker.as_deref(), Some("Resolve day-close blockers"));
        assert_eq!(item.next_action, "Resolve day-close blockers");
        assert_eq!(item.section, "night-audit");
        assert_eq!(item.href, "/pms/night-audit?property=prop-1&record=rec-1");

        let mut shift = row(
            "shift",
            json!({"state": "closed", "variance": 500}),
            "variance",
        );
        shift.urgent = true;
        let item = shift.view(&who);
        assert_eq!(item.title, "Riverside · Review cash variance");
        assert_eq!(item.section, "cashier");

        // Status falls back to "pending" with neither state nor cleanliness.
        let bare = row("task", json!({"state": "dirty"}), "housekeeping").view(&who);
        assert_eq!(bare.status, "dirty");
        let mut pending_row = row(
            "correction",
            json!({"guestAccountId": "ga-1"}),
            "corrections",
        );
        pending_row.actionable = false;
        let pending = pending_row.view(&who);
        assert_eq!(pending.status, "pending");
        assert_eq!(
            pending.href,
            "/pms/guest-accounts?property=prop-1&record=rec-1&guestAccount=ga-1"
        );
        assert_eq!(pending.action_kind, "work");
    }

    #[test]
    fn correction_queue_is_kept_only_for_actionable_approvals() {
        let who = actor(&["pms.read"]);
        let correction = row("correction", json!({"state": "requested"}), "corrections").view(&who);
        assert_eq!(correction.action_kind, "approval");
        assert_eq!(
            correction.href,
            "/pms/guest-accounts?property=prop-1&record=rec-1&queue=corrections"
        );
        let mut waiting = row("correction", json!({"state": "requested"}), "corrections");
        waiting.actionable = false;
        let waiting = waiting.view(&who);
        assert_eq!(
            waiting.href,
            "/pms/guest-accounts?property=prop-1&record=rec-1"
        );
    }

    #[test]
    fn purchase_overlay_matches_retained_drain() {
        let who = actor(&["pms.read"]);
        let item = row("task", json!({"state": "dirty"}), "housekeeping").view(&who);
        let draining = PmsFrontDeskPurchase {
            new_work: false,
            settle_existing: false,
            history: true,
        };
        assert!(!item.purchase_can_act(Some(&draining)));
        assert_eq!(item.purchase_queue(Some(&draining)), PmsWorkQueue::Waiting);
        assert!(item.purchase_can_act(None));
        assert_eq!(item.purchase_queue(None), item.queue);
        // `new_work = false` alone never drains: only settle_existing gates.
        let no_new = PmsFrontDeskPurchase {
            settle_existing: true,
            ..draining
        };
        assert!(item.purchase_can_act(Some(&no_new)));
        assert_eq!(item.purchase_queue(Some(&no_new)), PmsWorkQueue::Todo);
        assert!(purchase_visible(None));
        assert!(purchase_visible(Some(&draining)));
        assert!(!purchase_visible(Some(&PmsFrontDeskPurchase {
            history: false,
            ..draining
        })));
    }

    #[test]
    fn source_validation_rejects_unknown_kinds_labels_and_stamps() {
        let good = row("task", json!({"state": "dirty"}), "housekeeping");
        assert!(good.validate_source().is_ok());
        for bad in [
            row("guest", json!({}), "housekeeping"),
            row("task", json!({}), "unknown-label"),
            row("task", json!("not-an-object"), "housekeeping"),
        ] {
            assert_eq!(bad.validate_source(), Err(source_invalid_work()), "{bad:?}");
        }
        let mut bad = row("task", json!({"state": "dirty"}), "housekeeping");
        bad.version = 0;
        assert_eq!(bad.validate_source(), Err(source_invalid_work()));
        bad.version = 1;
        bad.updated_at = -1;
        assert_eq!(bad.validate_source(), Err(source_invalid_work()));
        // A JSON-string payload decodes like the retained decoder.
        let encoded = row(
            "task",
            "{\"state\":\"dirty\"}".to_owned().into(),
            "housekeeping",
        );
        assert!(encoded.validate_source().is_ok());
        assert_eq!(encoded.view(&actor(&["pms.read"])).status, "dirty");
    }

    #[test]
    fn source_labels_and_sections_follow_the_retained_maps() {
        assert_eq!(source_record_label("task"), "Housekeeping task");
        assert_eq!(source_record_label("guest_account"), "Guest Account");
        assert_eq!(source_record_label("night"), "Night audit");
        assert_eq!(source_record_label("custom_kind"), "Custom kind");
        assert_eq!(source_section("stay"), "front-desk");
        assert_eq!(source_section("reservation"), "reservations");
        assert_eq!(source_section("room"), "housekeeping");
        assert_eq!(source_section("refund"), "guest-accounts");
        assert_eq!(form_encode("a b/c"), "a+b%2Fc");
    }
}
