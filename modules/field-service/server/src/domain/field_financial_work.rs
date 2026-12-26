//! Pure Field financial Work facts and presentation.
//!
//! Owner-local Rust port of the retained `fieldFinancialWork` contribution
//! (Finance native field-work route over `finance_field_work` composition):
//! the candidate enumeration lives in the PG adapter (registered Field
//! finance-lineage plans); this module owns the actor/purchase gates that
//! deny to empty without touching the database and the byte-exact
//! presentation mapper the retained Finance domain mapper applied to each
//! candidate record + Flow view.
//!
//! Visibility, in retained outcome order:
//! 1. owner deny-to-empty: an actor without `finance.read` or without the
//!    `module.finance.read` module permission, or a resolved purchase fact
//!    with no history axis across `finance.accounting` /
//!    `finance.service-invoice`, reads no rows (the retained route answered
//!    403 and the retained TS adapter mapped 403 to `[]`; the retained
//!    journal flow answered Forbidden for exactly that purchase shape);
//! 2. per-row participation: the creator, a current-step primary, or a
//!    history actor sees the row; a manager sees it only while the flow is
//!    blocked. Everyone else is filtered out by the mapper (`Ok(None)`),
//!    never an error — hidden history remains hidden.
//!
//! Branch/department scope is not decided here: the registered plans carry
//! company scope only, and the retained per-row invoice-history / journal
//! reads enforce the actor's branch/department scope on the same
//! connection (Forbidden out of scope), which the binding skips per row.
//! The retained job is not beta-skipped and its production `finance`
//! module gate stays a Work Projection job-construction concern.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use serde_json::Value;

/// The retained `WorkSource` name this port feeds.
pub const FIELD_FINANCIAL_WORK_SOURCE: &str = "fieldFinancialWork";
/// Retained candidate bound (`LIMIT 10001` probe, over-bound is unavailable).
pub const FIELD_FINANCIAL_WORK_LIMIT: usize = 10_000;

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "FIELD_FINANCIAL_WORK_SOURCE_CHANGED",
        "The original financial workflow changed.",
    )
}

fn invalid_actor() -> BusinessError {
    BusinessError::invalid(
        "FIELD_FINANCIAL_WORK_ACTOR_INVALID",
        "Use one bounded Field financial work context.",
    )
}

/// The two retained candidate kinds: a Field-service billing-release
/// invoice and a Field-service parts journal.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FieldFinancialKind {
    Invoice,
    Journal,
}

impl FieldFinancialKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Invoice => "invoice",
            Self::Journal => "journal",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "invoice" => Some(Self::Invoice),
            "journal" => Some(Self::Journal),
            _ => None,
        }
    }
}

/// The actor facts both retained owner reads consulted, projected by the
/// binding from its authorized work context. `branch_id`/`department_id`
/// are carried for the binding's per-row owner reads; the registered
/// candidate plans and this mapper do not scope by them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldFinancialWorkActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub has_finance_read: bool,
    pub has_module_finance_read: bool,
}

/// The resolved aggregate purchase axes the retained flow reads consulted:
/// `history` is any history axis across `finance.accounting` and
/// `finance.service-invoice` under the retained current-assignment
/// revalidation; `can_post_invoice` is the retained
/// settle-existing axis (`finance.accounting` or `finance.service-invoice`
/// settle-existing) the binding passes into its per-row Flow reads. This
/// port reads only `history` (deny-to-empty); it never re-decides
/// settle-existing. `None` means package enforcement is disabled: the
/// retained aggregate gate admits and row reads proceed unfiltered.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FieldFinancialPurchaseAccess {
    pub history: bool,
    pub can_post_invoice: bool,
}

/// Owner-side deny-to-empty gate, in retained outcome order.
pub fn field_financial_denied(
    actor: &FieldFinancialWorkActor,
    access: Option<&FieldFinancialPurchaseAccess>,
) -> bool {
    !actor.has_finance_read
        || !actor.has_module_finance_read
        || access.is_some_and(|access| !access.history)
}

pub(crate) fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b':'))
}

/// Fail closed on a malformed actor instead of reaching SQL. Branch and
/// department are validated for shape only (see module docs).
pub fn validate_field_financial_actor(
    actor: &FieldFinancialWorkActor,
) -> Result<(), BusinessError> {
    if !valid_id(&actor.company_id)
        || actor
            .branch_id
            .as_deref()
            .is_some_and(|branch| !valid_id(branch))
        || actor
            .department_id
            .as_deref()
            .is_some_and(|department| !valid_id(department))
    {
        return Err(invalid_actor());
    }
    Ok(())
}

/// One typed Field-owned financial candidate: every fact the registered
/// plans return. `billing_release_id` is the invoice plan's
/// `money_source_id` (the Field billing release the invoice was posted
/// from); journal candidates carry none.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FieldFinancialWorkRow {
    pub kind: FieldFinancialKind,
    pub id: String,
    pub billing_release_id: Option<String>,
}

/// The retained queue vocabulary for this source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FieldFinancialQueue {
    Todo,
    Waiting,
    Completed,
}

impl FieldFinancialQueue {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Todo => "todo",
            Self::Waiting => "waiting",
            Self::Completed => "completed",
        }
    }
}

/// The retained category vocabulary for this source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FieldFinancialCategory {
    Operational,
    Setup,
}

impl FieldFinancialCategory {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Operational => "operational",
            Self::Setup => "setup",
        }
    }
}

/// The retained presentation row, field-for-field the shape the retained
/// TS validator accepted: exactly these keys, `actionKind` always
/// `"work"`, relationships only `requested`/`assigned`, and the Flow view
/// passed through unchanged from the binding's owner Flow read.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldFinancialWorkItem {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub action_kind: &'static str,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub updated_at: i64,
    pub queue: &'static str,
    pub flow: Value,
    pub can_act: bool,
    pub category: &'static str,
    pub setup_reason: Option<String>,
    pub relationships: Vec<&'static str>,
    pub next_action: String,
    pub blocker: Option<String>,
    pub responsible_queue: String,
}

/// Retained href segment encoding (composition byte set): unreserved
/// bytes pass through, every other byte is `%XX` uppercase.
pub fn field_financial_href(kind: FieldFinancialKind, id: &str) -> String {
    let encoded: String = id
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'~'
            | b'!'
            | b'\''
            | b'('
            | b')'
            | b'*' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        })
        .collect();
    format!(
        "/finance/{}/{encoded}",
        match kind {
            FieldFinancialKind::Invoice => "invoices",
            FieldFinancialKind::Journal => "journals",
        }
    )
}

/// Byte-exact Rust port of the retained Finance domain presentation
/// mapper. `record` is the binding's per-row owner record (invoice
/// history / journal workspace serialized) and `flow` its owner Flow
/// view; authority and purchase decisions inside the Flow view are
/// retained from those reads, never manufactured here. A record/flow
/// mismatch fails closed as `Conflict`; a non-participant actor is
/// hidden (`Ok(None)`), exactly as retained.
pub fn field_financial_work_item(
    row: &FieldFinancialWorkRow,
    actor: &FieldFinancialWorkActor,
    record: &Value,
    flow: &Value,
) -> Result<Option<FieldFinancialWorkItem>, BusinessError> {
    let (title_key, at_key) = match row.kind {
        FieldFinancialKind::Invoice => ("invoice_number", "updated_at"),
        FieldFinancialKind::Journal => ("journal_number", "created_at"),
    };
    let id = record["id"].as_str().ok_or_else(changed)?;
    let version = record["version"].as_i64().ok_or_else(changed)?;
    let state = record["status"].as_str().ok_or_else(changed)?;
    if flow["kind"] != row.kind.as_str()
        || flow["recordId"] != id
        || flow["recordVersion"] != version
        || flow["state"] != state
    {
        return Err(changed());
    }
    let can_act = flow["canAct"].as_bool().ok_or_else(changed)?;
    let can_manage = flow["canManage"].as_bool().ok_or_else(changed)?;
    let blocker = match &flow["blocker"] {
        Value::Null => None,
        Value::String(s) => Some(s.as_str()),
        _ => return Err(changed()),
    };
    let steps = flow["steps"].as_array().ok_or_else(changed)?;
    let history = flow["history"].as_array().ok_or_else(changed)?;
    let own = record["created_by"].as_str() == Some(actor.user_id.as_str());
    let participant = steps
        .iter()
        .any(|s| s["primary"]["userId"].as_str() == Some(actor.user_id.as_str()))
        || history
            .iter()
            .any(|e| e["actorName"].as_str() == Some(actor.user_id.as_str()));
    if !own && !participant && !(can_manage && blocker.is_some()) {
        return Ok(None);
    }
    let current = &flow["current"];
    let action = if current.is_null() {
        "No pending action"
    } else {
        current["action"].as_str().ok_or_else(changed)?
    };
    let setup = blocker.is_some() && current["primary"].is_null();
    let relationships: Vec<&'static str> = [(own, "requested"), (can_act, "assigned")]
        .into_iter()
        .filter_map(|(keep, value)| keep.then_some(value))
        .collect();
    Ok(Some(FieldFinancialWorkItem {
        id: id.into(),
        kind: row.kind.as_str(),
        action_kind: "work",
        title: record[title_key].as_str().ok_or_else(changed)?.into(),
        detail: action.into(),
        href: field_financial_href(row.kind, id),
        status: state.into(),
        updated_at: record[at_key].as_i64().ok_or_else(changed)?,
        queue: if can_act {
            FieldFinancialQueue::Todo.as_str()
        } else if !current.is_null() {
            FieldFinancialQueue::Waiting.as_str()
        } else {
            FieldFinancialQueue::Completed.as_str()
        },
        flow: flow.clone(),
        can_act,
        category: if setup {
            FieldFinancialCategory::Setup.as_str()
        } else {
            FieldFinancialCategory::Operational.as_str()
        },
        setup_reason: blocker.map(str::to_owned),
        relationships,
        next_action: action.into(),
        blocker: blocker.map(str::to_owned),
        responsible_queue: if current.is_null() {
            String::new()
        } else if let Some(name) = current["primary"]["name"].as_str() {
            format!(
                "{} / {}",
                current["teamName"].as_str().ok_or_else(changed)?,
                name
            )
        } else {
            current["teamName"].as_str().ok_or_else(changed)?.into()
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn actor() -> FieldFinancialWorkActor {
        FieldFinancialWorkActor {
            user_id: "actor-a".into(),
            company_id: "company".into(),
            branch_id: None,
            department_id: None,
            has_finance_read: true,
            has_module_finance_read: true,
        }
    }

    fn access(history: bool) -> FieldFinancialPurchaseAccess {
        FieldFinancialPurchaseAccess {
            history,
            can_post_invoice: false,
        }
    }

    fn row(kind: FieldFinancialKind) -> FieldFinancialWorkRow {
        match kind {
            FieldFinancialKind::Invoice => FieldFinancialWorkRow {
                kind,
                id: "field-invoice-1".into(),
                billing_release_id: Some("field-billing-1".into()),
            },
            FieldFinancialKind::Journal => FieldFinancialWorkRow {
                kind,
                id: "journal-1".into(),
                billing_release_id: None,
            },
        }
    }

    fn flow(kind: &str, id: &str, state: &str, patch: Value) -> Value {
        let mut value = json!({
            "kind": kind,
            "recordId": id,
            "recordVersion": 3,
            "state": state,
            "canAct": true,
            "canManage": false,
            "blocker": Value::Null,
            "steps": [
                {"key":"one","action":"Post invoice","role":"poster","allowedRoles":[],"teamName":"Finance","primary":{"userId":"actor-a","name":"Actor A","teamId":null,"teamName":"Finance"},"candidates":[],"status":"current","blocker":null}
            ],
            "current": {"key":"one","action":"Post invoice","role":"poster","allowedRoles":[],"teamName":"Finance","primary":{"userId":"actor-a","name":"Actor A","teamId":null,"teamName":"Finance"},"candidates":[],"status":"current","blocker":null},
            "next": Value::Null,
            "history": [],
        });
        if let (Value::Object(base), Value::Object(patch)) = (&mut value, patch) {
            for (key, replacement) in patch {
                base.insert(key, replacement);
            }
        }
        value
    }

    fn invoice_record(created_by: &str) -> Value {
        json!({
            "id": "field-invoice-1",
            "version": 3,
            "status": "draft",
            "invoice_number": "INV-1",
            "updated_at": 42,
            "created_by": created_by,
        })
    }

    #[test]
    fn deny_gates_are_deny_to_empty_in_retained_order() {
        assert!(!field_financial_denied(&actor(), None));
        assert!(!field_financial_denied(&actor(), Some(&access(true))));
        assert!(field_financial_denied(&actor(), Some(&access(false))));

        let mut unreadable = actor();
        unreadable.has_finance_read = false;
        assert!(field_financial_denied(&unreadable, None));

        let mut unmoduled = actor();
        unmoduled.has_module_finance_read = false;
        assert!(field_financial_denied(&unmoduled, Some(&access(true))));
    }

    #[test]
    fn creator_can_act_invoice_presentation_is_exact() {
        let item = field_financial_work_item(
            &row(FieldFinancialKind::Invoice),
            &actor(),
            &invoice_record("actor-a"),
            &flow("invoice", "field-invoice-1", "draft", json!({})),
        )
        .unwrap()
        .unwrap();
        assert_eq!(item.id, "field-invoice-1");
        assert_eq!(item.kind, "invoice");
        assert_eq!(item.action_kind, "work");
        assert_eq!(item.title, "INV-1");
        assert_eq!(item.detail, "Post invoice");
        assert_eq!(item.href, "/finance/invoices/field-invoice-1");
        assert_eq!(item.status, "draft");
        assert_eq!(item.updated_at, 42);
        assert_eq!(item.queue, "todo");
        assert!(item.can_act);
        assert_eq!(item.category, "operational");
        assert_eq!(item.setup_reason, None);
        assert_eq!(item.relationships, ["requested", "assigned"]);
        assert_eq!(item.next_action, "Post invoice");
        assert_eq!(item.blocker, None);
        assert_eq!(item.responsible_queue, "Finance / Actor A");
    }

    #[test]
    fn history_participant_sees_waiting_journal_without_own_responsible() {
        let record = json!({
            "id": "journal-1",
            "version": 3,
            "status": "posted",
            "journal_number": "JV-1",
            "created_at": 7,
            "created_by": "creator-b",
        });
        let flow = flow(
            "journal",
            "journal-1",
            "posted",
            json!({
                "canAct": false,
                "current": {"key":"one","action":"Review journal","role":"reviewer","allowedRoles":[],"teamName":"Finance","primary":Value::Null,"candidates":[],"status":"current","blocker":null},
                "history": [{"action":"prepare","actorName":"actor-a","at":1,"reason":"","step":"one"}],
            }),
        );
        let item =
            field_financial_work_item(&row(FieldFinancialKind::Journal), &actor(), &record, &flow)
                .unwrap()
                .unwrap();
        assert_eq!(item.title, "JV-1");
        assert_eq!(item.updated_at, 7);
        assert_eq!(item.href, "/finance/journals/journal-1");
        assert_eq!(item.queue, "waiting");
        assert!(!item.can_act);
        assert_eq!(item.relationships, Vec::<&str>::new());
        assert_eq!(item.responsible_queue, "Finance");
    }

    #[test]
    fn completed_and_setup_presentations_follow_retained_rules() {
        // No current step: completed queue, empty responsible queue.
        let completed = field_financial_work_item(
            &row(FieldFinancialKind::Invoice),
            &actor(),
            &invoice_record("actor-a"),
            &flow(
                "invoice",
                "field-invoice-1",
                "draft",
                json!({"canAct": false, "current": Value::Null}),
            ),
        )
        .unwrap()
        .unwrap();
        assert_eq!(completed.queue, "completed");
        assert_eq!(completed.detail, "No pending action");
        assert_eq!(completed.responsible_queue, "");

        // Blocker with no primary: setup category, blocker as setup reason.
        let setup = field_financial_work_item(
            &row(FieldFinancialKind::Invoice),
            &actor(),
            &invoice_record("creator-b"),
            &flow(
                "invoice",
                "field-invoice-1",
                "draft",
                json!({
                    "canAct": false,
                    "canManage": true,
                    "blocker": "Assign a poster",
                    "steps": [{"key":"one","action":"Post invoice","role":"poster","allowedRoles":[],"teamName":"Finance","primary":Value::Null,"candidates":[],"status":"current","blocker":"Assign a poster"}],
                    "current": {"key":"one","action":"Post invoice","role":"poster","allowedRoles":[],"teamName":"Finance","primary":Value::Null,"candidates":[],"status":"current","blocker":"Assign a poster"},
                }),
            ),
        )
        .unwrap()
        .unwrap();
        assert_eq!(setup.category, "setup");
        assert_eq!(setup.setup_reason.as_deref(), Some("Assign a poster"));
        assert_eq!(setup.blocker.as_deref(), Some("Assign a poster"));
        assert_eq!(setup.queue, "waiting");
    }

    #[test]
    fn non_participant_is_hidden_but_blocked_manager_sees_setup_row() {
        let hidden = field_financial_work_item(
            &row(FieldFinancialKind::Invoice),
            &actor(),
            &invoice_record("creator-b"),
            &flow(
                "invoice",
                "field-invoice-1",
                "draft",
                json!({
                    "steps": [{"key":"one","action":"Post invoice","role":"poster","allowedRoles":[],"teamName":"Finance","primary":{"userId":"other-a","name":"Other A","teamId":null,"teamName":"Finance"},"candidates":[],"status":"current","blocker":null}],
                    "current": {"key":"one","action":"Post invoice","role":"poster","allowedRoles":[],"teamName":"Finance","primary":{"userId":"other-a","name":"Other A","teamId":null,"teamName":"Finance"},"candidates":[],"status":"current","blocker":null},
                }),
            ),
        )
        .unwrap();
        assert!(hidden.is_none());
    }

    #[test]
    fn flow_record_mismatch_fails_closed_as_conflict() {
        let error = field_financial_work_item(
            &row(FieldFinancialKind::Invoice),
            &actor(),
            &invoice_record("actor-a"),
            &flow("invoice", "field-invoice-1", "posted", json!({})),
        )
        .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "FIELD_FINANCIAL_WORK_SOURCE_CHANGED");
    }

    #[test]
    fn href_encoding_matches_retained_byte_set() {
        assert_eq!(
            field_financial_href(FieldFinancialKind::Invoice, "a/b c?d"),
            "/finance/invoices/a%2Fb%20c%3Fd"
        );
        assert_eq!(
            field_financial_href(FieldFinancialKind::Journal, "ok-_.~!'()*"),
            "/finance/journals/ok-_.~!'()*"
        );
    }

    #[test]
    fn malformed_actor_fails_closed() {
        let mut bad = actor();
        bad.company_id = "bad company".into();
        let error = validate_field_financial_actor(&bad).unwrap_err();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert!(validate_field_financial_actor(&actor()).is_ok());
    }
}
