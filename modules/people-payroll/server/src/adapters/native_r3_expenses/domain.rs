//! Pure path, target and invariant types for the native R3 expenses ingress.
//! No SQL, no HTTP server: the router owns transport, the Postgres adapter owns
//! statements, and the cross-owner ports stay with composition.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// Longest catch-all path the retired Next handler dispatched (payments /
/// attachments / revoke). Anything longer fails closed.
pub const MAX_PATH_SEGMENTS: usize = 6;
pub const MAX_SEGMENT: usize = 128;

/// One exact registered browser origin / Holding pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

/// The bounded actor values the native ingress forwards to owner ports.
/// `account_read` (`expense.read`), `can_manage_people` and `can_pay`
/// (`expense.pay`) are the retired IAM permission bits, supplied by
/// composition as context headers exactly like `reviewer_read`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub reviewer_read: bool,
    pub account_read: bool,
    pub can_manage_people: bool,
    pub can_pay: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Decision {
    Approve,
    Reject,
    Cancel,
}

/// Every subpath the retired `[[...path]]` route dispatched. This is the
/// bounded enumeration; unknown shapes are rejected instead of falling through.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ExpensePath {
    Root,
    Detail(String),
    AiStatus(String),
    Submit(String),
    Accounting(String),
    Payments(String),
    PaymentSave(String, String),
    PaymentCancel(String, String),
    PaymentConfirm(String, String),
    PaymentSlipRevoke(String, String, String),
    Decision(String, Decision),
    Reverse(String),
    Post(String),
    AttachmentRevoke(String, String),
    RequestAi(String),
}

impl ExpensePath {
    /// `segments` are the decoded `[[...path]]` segments after `/expenses`.
    pub fn parse(segments: &[String]) -> Result<Self, BusinessError> {
        if segments.len() > MAX_PATH_SEGMENTS || segments.iter().any(|s| !valid_segment(s)) {
            return Err(not_found());
        }
        let parts: Vec<&str> = segments.iter().map(String::as_str).collect();
        let a = |i: usize| segments[i].clone();
        Ok(match parts.as_slice() {
            [] => Self::Root,
            [_] => Self::Detail(a(0)),
            [_, "ai"] => Self::AiStatus(a(0)),
            [_, "submit"] => Self::Submit(a(0)),
            [_, "accounting"] => Self::Accounting(a(0)),
            [_, "payments"] => Self::Payments(a(0)),
            [_, "reverse"] => Self::Reverse(a(0)),
            [_, "post"] => Self::Post(a(0)),
            [_, "approve"] => Self::Decision(a(0), Decision::Approve),
            [_, "reject"] => Self::Decision(a(0), Decision::Reject),
            [_, "cancel"] => Self::Decision(a(0), Decision::Cancel),
            [_, "payments", _] => Self::PaymentSave(a(0), a(2)),
            [_, "payments", _, "cancel"] => Self::PaymentCancel(a(0), a(2)),
            [_, "payments", _, "confirm"] => Self::PaymentConfirm(a(0), a(2)),
            [_, "attachments", _, "revoke"] => Self::AttachmentRevoke(a(0), a(2)),
            [_, "payments", _, "attachments", _, "revoke"] => {
                Self::PaymentSlipRevoke(a(0), a(2), a(4))
            }
            _ => return Err(not_found()),
        })
    }

    /// POST to `/{id}/ai` is a command; GET to the same path is a status read.
    pub fn from_post(segments: &[String]) -> Result<Self, BusinessError> {
        let path = Self::parse(segments)?;
        match path {
            Self::AiStatus(id) => Ok(Self::RequestAi(id)),
            other => Ok(other),
        }
    }

    pub fn is_create(&self) -> bool {
        matches!(self, Self::Root)
    }
}

pub fn valid_segment(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_SEGMENT
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

pub fn valid_id(value: &str) -> bool {
    valid_segment(value)
}

pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_EXPENSES_REQUEST_INVALID",
        "Use one bounded expenses request.",
    )
}

pub fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Expense route not found.",
    )
}

pub fn command_key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}

pub fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_EXPENSES_READ_UNAVAILABLE",
        "The native People Payroll expenses service is unavailable.",
    )
}

/// Exact retired `createExpenseReads.get` failure for an invisible claim.
pub fn expense_not_found_workspace() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "EXPENSE_NOT_FOUND",
        "Expense claim not found in your workspace.",
    )
}

/// Exact retired `createExpenseAiClaim` failure.
pub fn expense_not_found_claim() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "EXPENSE_NOT_FOUND",
        "Expense claim not found.",
    )
}

/// Exact retired AI source payment race failure.
pub fn payment_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PAYMENT_CHANGED",
        "The payment preparation changed.",
    )
}

/// Exact retired preview lock failure.
pub fn expense_locked() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "EXPENSE_LOCKED",
        "Only an unsubmitted claim can be previewed.",
    )
}

/// Exact retired preview claimant-scope failure.
pub fn person_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PERSON_NOT_FOUND",
        "Claimant not found in this workspace.",
    )
}

/// Exact retired preview claimant-change failure.
pub fn claimant_immutable() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "CLAIMANT_IMMUTABLE",
        "Create a separate claim for another person.",
    )
}

pub fn vstr<'a>(row: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    row.get(key).and_then(serde_json::Value::as_str)
}

pub fn vnum(row: &serde_json::Value, key: &str) -> Option<i64> {
    row.get(key).and_then(serde_json::Value::as_i64)
}

pub fn vbool(row: &serde_json::Value, key: &str) -> bool {
    row.get(key)
        .and_then(serde_json::Value::as_bool)
        .unwrap_or(false)
}

fn vflag(row: &serde_json::Value, key: &str) -> bool {
    row.get(key).and_then(serde_json::Value::as_i64) == Some(1)
}

/// Retained `mayEditExpense` (direct identity; IAM aliases stay at composition).
pub fn may_edit_value(user_id: &str, row: &serde_json::Value) -> bool {
    row.get("cancelled_at").is_none_or(|value| value.is_null())
        && matches!(vstr(row, "status"), Some("draft" | "rejected"))
        && (vstr(row, "created_by") == Some(user_id)
            || vstr(row, "claimant_user_id") == Some(user_id))
}

/// Retained `mayReviewExpense` over the decorated row.
pub fn may_review_value(user_id: &str, row: &serde_json::Value) -> bool {
    vflag(row, "can_decide")
        && (vnum(row, "workflow_version") == Some(2)
            || vstr(row, "current_approver_id") == Some(user_id))
        && vstr(row, "status") == Some("in_review")
        && ![
            vstr(row, "created_by"),
            vstr(row, "prepared_by"),
            vstr(row, "claimant_user_id"),
        ]
        .iter()
        .any(|value| *value == Some(user_id))
}

/// Exact retained `expensePermittedActions` order, duplicates included.
pub fn ts_permitted_actions(user_id: &str, expense: &serde_json::Value) -> Vec<String> {
    let mut actions = Vec::new();
    if may_edit_value(user_id, expense) {
        actions.push("save".to_owned());
        actions.push("submit".to_owned());
    }
    if may_review_value(user_id, expense) {
        actions.push("approve".to_owned());
        actions.push("reject".to_owned());
    }
    if vflag(expense, "can_post") {
        actions.push("post".to_owned());
        actions.push("reject".to_owned());
    }
    if (vstr(expense, "claimant_user_id") == Some(user_id)
        || vstr(expense, "created_by") == Some(user_id))
        && matches!(
            vstr(expense, "status"),
            Some("draft" | "rejected" | "in_review")
        )
    {
        actions.push("cancel".to_owned());
    }
    actions
}

/// Retained purchase presentation: `None` is the disabled enforcement mode,
/// which left rows untouched. Otherwise both flags are stamped and a denied
/// settle-existing access zeroes the decision fields.
pub fn apply_purchase_presentation(
    rows: Vec<serde_json::Value>,
    access: Option<(bool, bool)>,
) -> Vec<serde_json::Value> {
    let Some((new_work, settle_existing)) = access else {
        return rows;
    };
    rows.into_iter()
        .map(|mut row| {
            let object = row.as_object_mut().expect("expense rows are objects");
            object.insert(
                "expense_purchase_new_work".to_owned(),
                serde_json::json!(i64::from(new_work)),
            );
            object.insert(
                "expense_purchase_settle_existing".to_owned(),
                serde_json::json!(i64::from(settle_existing)),
            );
            if !settle_existing {
                for key in ["can_decide", "can_post", "can_pay"] {
                    object.insert(key.to_owned(), serde_json::json!(0));
                }
            }
            row
        })
        .collect()
}

/// Retained detail wrapper filter over `permittedActions`.
pub fn filter_permitted_actions(actions: Vec<String>, access: Option<(bool, bool)>) -> Vec<String> {
    let Some((new_work, settle_existing)) = access else {
        return actions;
    };
    actions
        .into_iter()
        .filter(|action| {
            if matches!(action.as_str(), "save" | "submit") {
                new_work
            } else {
                settle_existing
            }
        })
        .collect()
}

/// Retained `createExpenseWorkflowFields` merge for workflow-version-2 rows.
pub fn apply_workflow_fields(
    mut row: serde_json::Value,
    user_id: &str,
    view: &serde_json::Value,
    payers: &[String],
    flow: &serde_json::Value,
) -> serde_json::Value {
    if !row.get("cancelled_at").is_none_or(|value| value.is_null()) {
        let object = row.as_object_mut().expect("expense rows are objects");
        object.insert("status".to_owned(), serde_json::json!("cancelled"));
        object.insert("workflow_stage".to_owned(), serde_json::json!("cancelled"));
        object.insert("can_decide".to_owned(), serde_json::json!(0));
        return row;
    }
    let snapshot = view
        .get("steps")
        .and_then(serde_json::Value::as_array)
        .and_then(|steps| steps.first())
        .and_then(|step| vstr(step, "route_snapshot_json"))
        .and_then(|text| serde_json::from_str::<serde_json::Value>(text).ok())
        .unwrap_or(serde_json::Value::Null);
    let can_decide = vbool(view, "canDecide");
    let flow_can_act = vbool(flow, "canAct");
    let blocked = flow
        .get("blocker")
        .filter(|value| !value.is_null())
        .cloned()
        .or_else(|| {
            view.get("blockedReason")
                .filter(|value| !value.is_null())
                .cloned()
        })
        .unwrap_or_else(|| {
            if vstr(&row, "workflow_stage") == Some("payment") && payers.is_empty() {
                serde_json::json!("An independent Treasury operator is required to record payment.")
            } else {
                serde_json::Value::Null
            }
        });
    let is_gl_posting = vstr(&row, "workflow_stage") == Some("gl_posting");
    let object = row.as_object_mut().expect("expense rows are objects");
    object.insert(
        "spending_template_version".to_owned(),
        snapshot
            .get("templateVersion")
            .cloned()
            .unwrap_or(serde_json::Value::Null),
    );
    object.insert(
        "can_post".to_owned(),
        serde_json::json!(i64::from(is_gl_posting && flow_can_act)),
    );
    object.insert(
        "can_decide".to_owned(),
        serde_json::json!(i64::from(can_decide && flow_can_act)),
    );
    object.insert(
        "current_approver_id".to_owned(),
        if can_decide {
            serde_json::json!(user_id)
        } else {
            view.get("currentApprover")
                .and_then(|approver| approver.get("approver_user_id"))
                .cloned()
                .unwrap_or(serde_json::Value::Null)
        },
    );
    object.insert(
        "current_approver_name".to_owned(),
        flow.get("current")
            .and_then(|current| current.get("primary"))
            .and_then(|primary| primary.get("name"))
            .cloned()
            .unwrap_or(serde_json::Value::Null),
    );
    object.insert(
        "approval_stage".to_owned(),
        view.get("instance")
            .and_then(|instance| instance.get("state"))
            .cloned()
            .unwrap_or(serde_json::Value::Null),
    );
    object.insert("approval_blocked_reason".to_owned(), blocked);
    let eligible = match view.get("eligibleApproverIds") {
        Some(value) if value.is_array() => {
            serde_json::to_string(value).unwrap_or_else(|_| "[]".to_owned())
        }
        _ => "[]".to_owned(),
    };
    object.insert("eligible_approvers_json".to_owned(), eligible.into());
    object.insert(
        "can_pay".to_owned(),
        serde_json::json!(i64::from(
            payers.iter().any(|payer| payer == user_id) && flow_can_act
        )),
    );
    row
}

/// Retained legacy approval-fields merge.
pub fn apply_legacy_fields(
    mut row: serde_json::Value,
    view: &serde_json::Value,
    blocked_reason: Option<String>,
) -> serde_json::Value {
    let cancelled = !row.get("cancelled_at").is_none_or(|value| value.is_null());
    let approver = view
        .get("currentApprover")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let object = row.as_object_mut().expect("expense rows are objects");
    if cancelled {
        object.insert("status".to_owned(), serde_json::json!("cancelled"));
    }
    object.insert(
        "current_approver_id".to_owned(),
        approver
            .get("approver_user_id")
            .cloned()
            .unwrap_or(serde_json::Value::Null),
    );
    object.insert(
        "current_approver_name".to_owned(),
        approver
            .get("approver_name")
            .cloned()
            .unwrap_or(serde_json::Value::Null),
    );
    object.insert(
        "approval_stage".to_owned(),
        view.get("instance")
            .and_then(|instance| instance.get("state"))
            .cloned()
            .unwrap_or(serde_json::Value::Null),
    );
    object.insert(
        "approval_blocked_reason".to_owned(),
        blocked_reason
            .map(|text| serde_json::json!(text))
            .unwrap_or(serde_json::Value::Null),
    );
    object.insert(
        "can_decide".to_owned(),
        serde_json::json!(i64::from(vbool(view, "canDecide"))),
    );
    row
}

/// Retained editable-draft setup merge.
pub fn apply_setup_fields(mut row: serde_json::Value, missing: &[String]) -> serde_json::Value {
    let object = row.as_object_mut().expect("expense rows are objects");
    object.insert(
        "setup_requirements_json".to_owned(),
        serde_json::to_string(missing)
            .unwrap_or_else(|_| "[]".to_owned())
            .into(),
    );
    object.insert(
        "approval_blocked_reason".to_owned(),
        missing
            .first()
            .map(|text| serde_json::json!(text))
            .unwrap_or(serde_json::Value::Null),
    );
    object.insert("can_decide".to_owned(), serde_json::json!(0));
    row
}

/// Employment facts behind the retained setup-requirements projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum EmploymentFacts {
    Unavailable(String),
    Available {
        start_date: Option<String>,
        end_date: Option<String>,
        active_level: bool,
    },
}

/// Exact retained `createExpenseRequirements` missing list.
pub fn missing_requirements(row: &serde_json::Value, employment: &EmploymentFacts) -> Vec<String> {
    let mut missing: Vec<String> = Vec::new();
    match employment {
        EmploymentFacts::Unavailable(message) => missing.push(message.clone()),
        EmploymentFacts::Available {
            start_date,
            end_date,
            active_level,
        } => {
            if !active_level {
                missing.push(
                    "Ask an administrator to set your active staff level in People.".to_owned(),
                );
            }
            if let Some(expense_date) = vstr(row, "expense_date") {
                let before_start = start_date
                    .as_deref()
                    .is_some_and(|start| expense_date < start);
                let after_end = end_date.as_deref().is_some_and(|end| expense_date > end);
                if before_start || after_end {
                    missing.push(
                        "The expense date must fall within your engagement dates.".to_owned(),
                    );
                }
            }
        }
    }
    if vstr(row, "expense_date").is_none() {
        missing.push("Add the expense date.".to_owned());
    }
    if vstr(row, "merchant").unwrap_or("").chars().count() < 2 {
        missing.push("Add the merchant.".to_owned());
    }
    if vstr(row, "receipt_reference").unwrap_or("").chars().count() < 2 {
        missing.push("Add the receipt number.".to_owned());
    }
    if vstr(row, "business_purpose").unwrap_or("").chars().count() < 5 {
        missing.push("Explain the business purpose.".to_owned());
    }
    if vnum(row, "amount_minor").is_none_or(|amount| amount == 0) || vstr(row, "currency").is_none()
    {
        missing.push("Add a positive amount and currency.".to_owned());
    }
    if vstr(row, "category_account_id").is_none() {
        missing.push("Choose an expense category.".to_owned());
    }
    missing
}

/// The receipt sentence is appended by the caller, which owns the receipt read.
pub fn receipt_missing_message(row: &serde_json::Value) -> String {
    if vstr(row, "request_kind") == Some("payment") {
        "Attach the payment request’s supporting document before submitting.".to_owned()
    } else {
        "Attach the receipt before submitting.".to_owned()
    }
}

/// Retained `expenseAiDocuments` filter.
pub fn ai_documents<'a>(
    evidence: &'a [serde_json::Value],
    payment_id: Option<&str>,
) -> Vec<&'a serde_json::Value> {
    match payment_id {
        Some(_) => evidence
            .iter()
            .filter(|doc| vstr(doc, "purpose") == Some("expense_payment"))
            .collect(),
        None => evidence.iter().collect(),
    }
}

/// Retained `incompleteExpenseAiDocuments` predicate.
pub fn is_incomplete_document(document: &serde_json::Value) -> bool {
    let pages = document
        .get("pages")
        .and_then(serde_json::Value::as_array)
        .map_or(0, Vec::len);
    let kind = vstr(document, "type").unwrap_or("");
    (kind == "application/pdf"
        && (vnum(document, "pageCount").is_none_or(|count| count == 0)
            || pages as i64 != vnum(document, "pageCount").unwrap_or(0)))
        || (kind.starts_with("image/") && pages == 0)
}

/// Retained `currentExpenseAiProposal` selection.
pub fn current_ai_proposal<'a>(
    rows: &'a [serde_json::Value],
    stage: &str,
    version: i64,
    digest: &str,
    snapshot: Option<&str>,
    finance_policy_version: Option<i64>,
) -> Option<&'a serde_json::Value> {
    let snapshot = snapshot?;
    rows.iter().find(|proposal| {
        (proposal
            .get("finance_policy_version")
            .is_none_or(|value| value.is_null())
            || vnum(proposal, "finance_policy_version") == finance_policy_version)
            && vstr(proposal, "stage") == Some(stage)
            && vnum(proposal, "source_version") == Some(version)
            && vstr(proposal, "evidence_digest") == Some(digest)
            && vstr(proposal, "provider_json") == Some(snapshot)
    })
}

/// The two preview inputs the retired route consumed after its full
/// `expenseDraftSchema` parse.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreviewInput {
    pub person_id: Option<String>,
    pub request_kind: String,
}

fn preview_text(
    raw: &serde_json::Value,
    key: &str,
    max: usize,
) -> Result<Option<String>, BusinessError> {
    match raw.get(key) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(value)) => {
            let trimmed = value.trim();
            if trimmed.chars().count() > max {
                return Err(invalid());
            }
            Ok(Some(trimmed.to_owned()))
        }
        Some(_) => Err(invalid()),
    }
}

fn valid_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if ![0, 1, 2, 3, 5, 6, 8, 9]
        .iter()
        .all(|&i| bytes[i].is_ascii_digit())
    {
        return false;
    }
    let number = |slice: &str| slice.parse::<i64>().unwrap_or(0);
    let (year, month, day) = (
        number(&value[0..4]),
        number(&value[5..7]),
        number(&value[8..10]),
    );
    if !(1..=12).contains(&month) {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = [
        31,
        i64::from(leap) + 28,
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ][(month - 1) as usize];
    (1..=days).contains(&day)
}

fn preview_money(raw: &serde_json::Value, key: &str) -> Result<(), BusinessError> {
    match raw.get(key) {
        None | Some(serde_json::Value::Null) => Ok(()),
        Some(serde_json::Value::String(value)) if value.is_empty() => Ok(()),
        Some(serde_json::Value::String(value)) => {
            let (whole, fraction) = match value.split_once('.') {
                Some((whole, fraction)) => (whole, Some(fraction)),
                None => (value.as_str(), None),
            };
            let valid = !whole.is_empty()
                && whole.bytes().all(|b| b.is_ascii_digit())
                && fraction.is_none_or(|f| {
                    (1..=2).contains(&f.len()) && f.bytes().all(|b| b.is_ascii_digit())
                });
            if valid { Ok(()) } else { Err(invalid()) }
        }
        Some(_) => Err(invalid()),
    }
}

/// Exact `expenseDraftSchema` validation for the preview route; unknown keys
/// are stripped like Zod objects. Only `personId` and `requestKind` survive.
pub fn validate_preview_input(raw: &serde_json::Value) -> Result<PreviewInput, BusinessError> {
    let object = raw.as_object().ok_or_else(invalid)?;
    let _ = object;
    preview_text(raw, "payeePartyId", 160)?;
    let request_kind = match raw.get("requestKind") {
        None | Some(serde_json::Value::Null) => "expense".to_owned(),
        Some(serde_json::Value::String(kind)) if kind == "expense" || kind == "payment" => {
            kind.clone()
        }
        _ => return Err(invalid()),
    };
    let person_id = preview_text(raw, "personId", 160)?.filter(|value| !value.is_empty());
    match raw.get("expenseDate") {
        None | Some(serde_json::Value::Null) => {}
        Some(serde_json::Value::String(value)) if value.is_empty() || valid_iso_date(value) => {}
        _ => return Err(invalid()),
    }
    preview_text(raw, "merchant", 200)?;
    preview_text(raw, "receiptReference", 100)?;
    preview_text(raw, "businessPurpose", 2000)?;
    match raw.get("currency") {
        None | Some(serde_json::Value::Null) => {}
        Some(serde_json::Value::String(value))
            if value.is_empty()
                || (value.len() == 3 && value.bytes().all(|b| b.is_ascii_uppercase())) => {}
        _ => return Err(invalid()),
    }
    preview_money(raw, "amount")?;
    preview_money(raw, "tax")?;
    preview_text(raw, "categoryAccountId", 160)?;
    Ok(PreviewInput {
        person_id,
        request_kind,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(values: &[&str]) -> Vec<String> {
        values.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn catch_all_shapes_are_bounded() {
        assert_eq!(ExpensePath::parse(&seg(&[])).unwrap(), ExpensePath::Root);
        assert_eq!(
            ExpensePath::parse(&seg(&["e-1"])).unwrap(),
            ExpensePath::Detail("e-1".into())
        );
        assert_eq!(
            ExpensePath::parse(&seg(&["e-1", "ai"])).unwrap(),
            ExpensePath::AiStatus("e-1".into())
        );
        assert_eq!(
            ExpensePath::parse(&seg(&["e-1", "payments", "p-1", "confirm"])).unwrap(),
            ExpensePath::PaymentConfirm("e-1".into(), "p-1".into())
        );
        assert_eq!(
            ExpensePath::parse(&seg(&[
                "e-1",
                "payments",
                "p-1",
                "attachments",
                "a-1",
                "revoke"
            ]))
            .unwrap(),
            ExpensePath::PaymentSlipRevoke("e-1".into(), "p-1".into(), "a-1".into())
        );
        assert_eq!(
            ExpensePath::from_post(&seg(&["e-1", "ai"])).unwrap(),
            ExpensePath::RequestAi("e-1".into())
        );
    }

    #[test]
    fn preview_input_mirrors_draft_schema() {
        use serde_json::json;
        assert_eq!(
            validate_preview_input(&json!({})).unwrap(),
            PreviewInput {
                person_id: None,
                request_kind: "expense".to_owned()
            }
        );
        assert_eq!(
            validate_preview_input(&json!({"personId": " p-1 ", "requestKind": "payment"}))
                .unwrap(),
            PreviewInput {
                person_id: Some("p-1".to_owned()),
                request_kind: "payment".to_owned()
            }
        );
        assert!(validate_preview_input(&json!({"personId": "x".repeat(161)})).is_err());
        assert!(validate_preview_input(&json!({"requestKind": "other"})).is_err());
        assert!(validate_preview_input(&json!({"requestKind": ""})).is_err());
        assert!(validate_preview_input(&json!({"currency": "usd"})).is_err());
        assert!(validate_preview_input(&json!({"currency": "USD"})).is_ok());
        assert!(validate_preview_input(&json!({"amount": "12.345"})).is_err());
        assert!(validate_preview_input(&json!({"amount": "12.34"})).is_ok());
        assert!(validate_preview_input(&json!({"amount": ""})).is_ok());
        assert!(validate_preview_input(&json!({"expenseDate": "2026-02-30"})).is_err());
        assert!(validate_preview_input(&json!({"expenseDate": "2026-02-28"})).is_ok());
        assert!(validate_preview_input(&json!({"merchant": 3})).is_err());
        assert!(validate_preview_input(&json!("text")).is_err());
        assert_eq!(
            validate_preview_input(&json!({"personId": "   ", "unknown": 1}))
                .unwrap()
                .person_id,
            None
        );
    }

    #[test]
    fn permitted_actions_and_purchase_presentation_mirror_ts() {
        use serde_json::json;
        let draft = json!({"status": "draft", "created_by": "u-1", "claimant_user_id": "u-2", "workflow_version": 2});
        assert_eq!(
            ts_permitted_actions("u-1", &draft),
            vec!["save", "submit", "cancel"]
        );
        let review = json!({"status": "in_review", "created_by": "u-9", "claimant_user_id": "u-8", "workflow_version": 2, "can_decide": 1, "can_post": 1});
        assert_eq!(
            ts_permitted_actions("u-1", &review),
            vec!["approve", "reject", "post", "reject"]
        );
        let presented = apply_purchase_presentation(vec![review], Some((true, false)));
        assert_eq!(presented[0]["expense_purchase_new_work"], json!(1));
        assert_eq!(presented[0]["expense_purchase_settle_existing"], json!(0));
        assert_eq!(presented[0]["can_decide"], json!(0));
        assert_eq!(presented[0]["can_post"], json!(0));
        assert_eq!(
            filter_permitted_actions(vec!["save".into(), "post".into()], Some((true, false))),
            vec!["save"]
        );
        assert_eq!(
            filter_permitted_actions(vec!["save".into(), "post".into()], Some((false, true))),
            vec!["post"]
        );
        assert_eq!(
            filter_permitted_actions(vec!["save".into()], None),
            vec!["save"]
        );
    }

    #[test]
    fn setup_and_workflow_fields_mirror_ts() {
        use serde_json::json;
        let row = json!({"status": "draft", "request_kind": "expense", "expense_date": null, "merchant": null, "amount_minor": 0});
        let missing = missing_requirements(
            &row,
            &EmploymentFacts::Unavailable("Staff unavailable.".into()),
        );
        assert_eq!(missing[0], "Staff unavailable.");
        assert!(missing.iter().any(|m| m == "Add the expense date."));
        let setup = apply_setup_fields(row, &missing);
        assert_eq!(setup["can_decide"], json!(0));
        assert_eq!(
            setup["approval_blocked_reason"],
            json!("Staff unavailable.")
        );
        let payment_row =
            json!({"status": "posted", "workflow_stage": "payment", "cancelled_at": null});
        let view = json!({"canDecide": true, "blockedReason": null, "instance": {"state": "payment"}, "currentApprover": null, "eligibleApproverIds": ["u-2"], "steps": [{"route_snapshot_json": "{\"templateVersion\":3}"}]});
        let flow = json!({"canAct": true, "blocker": null, "current": {"primary": {"name": "Tina Treasury"}}});
        let decorated = apply_workflow_fields(payment_row, "u-1", &view, &[], &flow);
        assert_eq!(decorated["can_decide"], json!(1));
        assert_eq!(decorated["current_approver_id"], json!("u-1"));
        assert_eq!(decorated["current_approver_name"], json!("Tina Treasury"));
        assert_eq!(decorated["spending_template_version"], json!(3));
        assert_eq!(decorated["eligible_approvers_json"], json!("[\"u-2\"]"));
        assert_eq!(
            decorated["approval_blocked_reason"],
            json!("An independent Treasury operator is required to record payment.")
        );
        assert_eq!(decorated["can_pay"], json!(0));
        let cancelled = apply_workflow_fields(
            json!({"status": "posted", "cancelled_at": 5}),
            "u-1",
            &view,
            &[],
            &flow,
        );
        assert_eq!(cancelled["status"], json!("cancelled"));
        assert_eq!(cancelled["workflow_stage"], json!("cancelled"));
    }

    #[test]
    fn ai_rules_mirror_ts() {
        use serde_json::json;
        let evidence = vec![
            json!({"id": "d1", "purpose": "expense_claim", "type": "application/pdf", "pageCount": 2, "pages": [1]}),
            json!({"id": "d2", "purpose": "expense_payment", "type": "image/png", "pageCount": null, "pages": []}),
        ];
        assert_eq!(ai_documents(&evidence, None).len(), 2);
        let payment_docs = ai_documents(&evidence, Some("p-1"));
        assert_eq!(payment_docs.len(), 1);
        assert!(is_incomplete_document(payment_docs[0]));
        assert!(is_incomplete_document(&evidence[0]));
        let proposals = vec![
            json!({"id": "a1", "stage": "draft", "source_version": 2, "evidence_digest": "dg", "provider_json": "snap", "finance_policy_version": 7}),
            json!({"id": "a2", "stage": "draft", "source_version": 2, "evidence_digest": "dg", "provider_json": "snap", "finance_policy_version": null}),
        ];
        assert_eq!(
            current_ai_proposal(&proposals, "draft", 2, "dg", Some("snap"), Some(9)).unwrap()["id"],
            json!("a2")
        );
        assert!(current_ai_proposal(&proposals, "draft", 2, "dg", None, Some(7)).is_none());
        assert!(current_ai_proposal(&proposals, "draft", 3, "dg", Some("snap"), Some(7)).is_none());
    }

    #[test]
    fn unknown_paths_and_segments_fail_closed() {
        assert!(ExpensePath::parse(&seg(&["e-1", "unknown"])).is_err());
        assert!(ExpensePath::parse(&seg(&["e-1", "payments", "p-1", "x"])).is_err());
        assert!(ExpensePath::parse(&seg(&vec!["a"; MAX_PATH_SEGMENTS + 1])).is_err());
        assert!(ExpensePath::parse(&seg(&["x'; DROP TABLE finance_expenses --"])).is_err());
        assert!(valid_slug("acme-co"));
        assert!(!valid_slug("Acme"));
    }
}
