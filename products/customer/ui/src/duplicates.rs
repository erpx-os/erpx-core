use std::sync::Arc;

use dioxus::prelude::*;
use serde_json::Value;

use crate::intent_keys::{entropy_error, mint_key, org_changed, scoped_stamp};
use crate::port::{CustomerError, CustomerPort, stale_org_error};
use crate::view_state::{DocPort, View, error_line, fail_block, retryable, view};

pub const DUP_ACTIONS: [&str; 4] = ["distinct", "duplicate", "merge", "reopen"];
const DUP_STATUSES: [&str; 4] = ["pending", "distinct", "duplicate", "merged"];
const MAX_SAFE: i64 = 9_007_199_254_740_991;
const MAX_ROWS: usize = 200;
const MAX_CUSTOMERS: usize = 500;
const MAX_HISTORY: usize = 500;
const MAX_TEXT: usize = 2_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupCustomer {
    pub id: String,
    pub name: String,
    pub code: String,
    pub tax_registration: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupRow {
    pub id: String,
    pub company_id: String,
    pub left_customer_id: String,
    pub right_customer_id: String,
    pub left_name: String,
    pub right_name: String,
    pub left_code: String,
    pub right_code: String,
    pub left_tax_registration: Option<String>,
    pub right_tax_registration: Option<String>,
    pub left_status: String,
    pub right_status: String,
    pub left_merged_into_id: Option<String>,
    pub right_merged_into_id: Option<String>,
    pub status: String,
    pub canonical_customer_id: Option<String>,
    pub evidence: String,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub actor_eligible: bool,
    pub can_review: bool,
    pub can_reopen: bool,
    pub can_merge: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupEvent {
    pub id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub canonical_customer_id: Option<String>,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupWorkspace {
    pub rows: Vec<DupRow>,
    pub customers: Vec<DupCustomer>,
    pub can_create: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupDetail {
    pub row: DupRow,
    pub history: Vec<DupEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub canonical_customer_id: Option<String>,
    pub merged_customer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupRequestInput {
    pub left_customer_id: String,
    pub right_customer_id: String,
    pub evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupChangeInput {
    pub id: String,
    pub expected_version: i64,
    pub action: String,
    pub canonical_customer_id: Option<String>,
    pub reason: String,
}

impl DupRow {
    pub fn pair_active(&self) -> bool {
        self.left_status == "active"
            && self.right_status == "active"
            && self.left_merged_into_id.is_none()
            && self.right_merged_into_id.is_none()
    }

    pub fn merge_target(&self) -> Option<(String, String)> {
        let canonical = self.canonical_customer_id.as_ref()?;
        if canonical == &self.left_customer_id {
            Some((canonical.clone(), self.right_customer_id.clone()))
        } else if canonical == &self.right_customer_id {
            Some((canonical.clone(), self.left_customer_id.clone()))
        } else {
            None
        }
    }
}

pub fn dup_allowed_actions(row: &DupRow) -> Vec<&'static str> {
    let mut out = Vec::new();
    if row.actor_eligible && row.can_review && row.status == "pending" {
        out.push("distinct");
        out.push("duplicate");
    }
    if row.actor_eligible && row.can_merge && row.status == "duplicate" && row.merge_target().is_some() {
        out.push("merge");
    }
    if row.actor_eligible && row.can_reopen {
        out.push("reopen");
    }
    out
}

pub fn dup_shows_tax_registration(row: &DupRow) -> bool {
    row.can_review || row.can_reopen || row.can_merge || row.actor_eligible
}

fn dup_merged_pair(row: &DupRow) -> Option<(String, String)> {
    if row.status != "merged" {
        return None;
    }
    row.merge_target().map(|(keep, merged)| (merged, keep))
}

pub fn dup_action_status(action: &str) -> Option<&'static str> {
    match action {
        "distinct" => Some("distinct"),
        "duplicate" => Some("duplicate"),
        "reopen" => Some("pending"),
        "merge" => Some("merged"),
        _ => None,
    }
}

pub(crate) fn bad_dup() -> CustomerError {
    CustomerError::Unavailable("invalid customer duplicate review".into())
}

pub(crate) fn bad_receipt() -> CustomerError {
    CustomerError::Unavailable("invalid customer duplicate result".into())
}

fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 200
        && !value.chars().any(char::is_control)
}

fn bounded_text(value: &str, min: usize, max: usize) -> bool {
    let count = value.chars().count();
    (min..=max).contains(&count) && !value.chars().any(char::is_control)
}

fn reason_text(value: &str) -> Option<String> {
    let reason = value.trim();
    bounded_text(reason, 3, MAX_TEXT).then(|| reason.to_owned())
}

pub fn dup_evidence_error(evidence: &str) -> Option<String> {
    (reason_text(evidence).is_none())
        .then(|| "Record evidence between 3 and 2000 characters.".to_owned())
}

pub fn dup_reason_error(reason: &str) -> Option<String> {
    (reason_text(reason).is_none())
        .then(|| "Record a reason between 3 and 2000 characters.".to_owned())
}

pub fn dup_pair_error(left: &str, right: &str) -> Option<String> {
    if !valid_id(left) || !valid_id(right) {
        Some("Choose two customers to compare.".to_owned())
    } else if left == right {
        Some("Choose two different customers to compare.".to_owned())
    } else {
        None
    }
}

pub fn dup_request_body(input: &DupRequestInput) -> Result<String, CustomerError> {
    let invalid = |message: &str| CustomerError::Invalid(message.to_owned());
    if let Some(message) = dup_pair_error(&input.left_customer_id, &input.right_customer_id) {
        return Err(invalid(&message));
    }
    let evidence = reason_text(&input.evidence).ok_or_else(|| {
        invalid("Record evidence between 3 and 2000 characters.")
    })?;
    Ok(serde_json::json!({
        "leftCustomerId": input.left_customer_id,
        "rightCustomerId": input.right_customer_id,
        "evidence": evidence,
    })
    .to_string())
}

pub fn dup_change_input_for(
    row: &DupRow,
    action: &str,
    canonical_customer_id: Option<&str>,
    reason: &str,
) -> Result<DupChangeInput, CustomerError> {
    let invalid = |message: &str| CustomerError::Invalid(message.to_owned());
    if !dup_allowed_actions(row).contains(&action) {
        return Err(invalid(
            "Refresh the duplicate review before recording a decision.",
        ));
    }
    if row.version < 1 {
        return Err(invalid(
            "Refresh the duplicate review before recording a decision.",
        ));
    }
    let canonical = if action == "duplicate" {
        let canonical = canonical_customer_id.unwrap_or_default();
        if canonical != row.left_customer_id && canonical != row.right_customer_id {
            return Err(invalid("Choose the customer record to keep."));
        }
        Some(canonical.to_owned())
    } else {
        None
    };
    let reason = reason_text(reason)
        .ok_or_else(|| invalid("Record a reason between 3 and 2000 characters."))?;
    Ok(DupChangeInput {
        id: row.id.clone(),
        expected_version: row.version,
        action: action.to_owned(),
        canonical_customer_id: canonical,
        reason,
    })
}

pub fn dup_change_body(input: &DupChangeInput) -> Result<String, CustomerError> {
    let invalid = |message: &str| CustomerError::Invalid(message.to_owned());
    if !valid_id(&input.id) {
        return Err(invalid("Choose an available duplicate review."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid(
            "Refresh the duplicate review before recording a decision.",
        ));
    }
    if !DUP_ACTIONS.contains(&input.action.as_str()) {
        return Err(invalid("Choose an available duplicate decision."));
    }
    let reason = reason_text(&input.reason)
        .ok_or_else(|| invalid("Record a reason between 3 and 2000 characters."))?;
    let mut body = serde_json::json!({
        "id": input.id,
        "action": input.action,
        "expectedVersion": input.expected_version,
        "reason": reason,
    });
    if input.action == "duplicate" {
        let canonical = input
            .canonical_customer_id
            .as_deref()
            .filter(|value| valid_id(value))
            .ok_or_else(|| invalid("Choose the customer record to keep."))?;
        body["canonicalCustomerId"] = Value::String(canonical.to_owned());
    }
    Ok(body.to_string())
}

pub fn dup_request_key() -> Option<String> {
    mint_key("dupreq")
}

pub fn dup_change_key() -> Option<String> {
    mint_key("dupchg")
}

fn text_req(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn int_req(row: &Value, key: &str) -> Option<i64> {
    row.get(key).and_then(Value::as_i64)
}

fn bool_req(row: &Value, key: &str) -> Option<bool> {
    row.get(key).and_then(Value::as_bool)
}

fn opt_text(row: &Value, key: &str) -> Option<Option<String>> {
    match row.get(key) {
        Some(Value::Null) => Some(None),
        Some(Value::String(value)) => Some(Some(value.clone())),
        _ => None,
    }
}

fn opt_id(row: &Value, key: &str) -> Option<Option<String>> {
    opt_text(row, key).and_then(|value| match &value {
        None => Some(None),
        Some(id) if valid_id(id) => Some(Some(id.clone())),
        Some(_) => None,
    })
}

fn name_ok(value: &str) -> bool {
    bounded_text(value, 1, 300)
}

fn code_ok(value: &str) -> bool {
    bounded_text(value, 0, 200)
}

fn tax_ok(value: &Option<String>) -> bool {
    value.as_deref().is_none_or(|text| code_ok(text))
}

fn row_of(row: &Value) -> Option<DupRow> {
    let parsed = DupRow {
        id: text_req(row, "id")?,
        company_id: text_req(row, "company_id")?,
        left_customer_id: text_req(row, "left_customer_id")?,
        right_customer_id: text_req(row, "right_customer_id")?,
        left_name: text_req(row, "left_name")?,
        right_name: text_req(row, "right_name")?,
        left_code: text_req(row, "left_code")?,
        right_code: text_req(row, "right_code")?,
        left_tax_registration: opt_text(row, "left_tax_registration")?,
        right_tax_registration: opt_text(row, "right_tax_registration")?,
        left_status: text_req(row, "left_status")?,
        right_status: text_req(row, "right_status")?,
        left_merged_into_id: opt_id(row, "left_merged_into_id")?,
        right_merged_into_id: opt_id(row, "right_merged_into_id")?,
        status: text_req(row, "status")?,
        canonical_customer_id: opt_id(row, "canonical_customer_id")?,
        evidence: text_req(row, "evidence")?,
        created_by: text_req(row, "created_by")?,
        reviewed_by: opt_id(row, "reviewed_by")?,
        version: int_req(row, "version")?,
        created_at: int_req(row, "created_at")?,
        updated_at: int_req(row, "updated_at")?,
        actor_eligible: bool_req(row, "actor_eligible")?,
        can_review: bool_req(row, "canReview")?,
        can_reopen: bool_req(row, "canReopen")?,
        can_merge: bool_req(row, "canMerge")?,
    };
    if !valid_id(&parsed.id)
        || !valid_id(&parsed.company_id)
        || !valid_id(&parsed.left_customer_id)
        || !valid_id(&parsed.right_customer_id)
        || parsed.left_customer_id == parsed.right_customer_id
        || !name_ok(&parsed.left_name)
        || !name_ok(&parsed.right_name)
        || !code_ok(&parsed.left_code)
        || !code_ok(&parsed.right_code)
        || !tax_ok(&parsed.left_tax_registration)
        || !tax_ok(&parsed.right_tax_registration)
        || !matches!(parsed.left_status.as_str(), "active" | "blocked")
        || !matches!(parsed.right_status.as_str(), "active" | "blocked")
        || !DUP_STATUSES.contains(&parsed.status.as_str())
        || !bounded_text(&parsed.evidence, 3, MAX_TEXT)
        || !valid_id(&parsed.created_by)
        || parsed.version < 1
        || parsed.version > MAX_SAFE
        || !(0..=MAX_SAFE).contains(&parsed.created_at)
        || !(0..=MAX_SAFE).contains(&parsed.updated_at)
        || (parsed.can_review && parsed.status != "pending")
        || (parsed.can_merge && parsed.status != "duplicate")
        || (parsed.can_reopen && (parsed.status == "pending" || parsed.status == "merged"))
        || parsed.left_merged_into_id.as_deref() == Some(parsed.left_customer_id.as_str())
        || parsed.right_merged_into_id.as_deref() == Some(parsed.right_customer_id.as_str())
        || (parsed.can_review && !parsed.actor_eligible)
        || (parsed.can_merge && !parsed.actor_eligible)
        || (parsed.can_reopen && !parsed.actor_eligible)
    {
        return None;
    }
    match parsed.status.as_str() {
        "pending" | "distinct" => {
            if parsed.canonical_customer_id.is_some() {
                return None;
            }
        }
        _ => {
            let canonical = parsed.canonical_customer_id.as_deref()?;
            if canonical != parsed.left_customer_id && canonical != parsed.right_customer_id {
                return None;
            }
        }
    }
    Some(parsed)
}

fn customer_of(row: &Value) -> Option<DupCustomer> {
    let customer = DupCustomer {
        id: text_req(row, "id")?,
        name: text_req(row, "name")?,
        code: text_req(row, "code")?,
        tax_registration: opt_text(row, "tax_registration")?,
        version: int_req(row, "version")?,
    };
    (valid_id(&customer.id)
        && name_ok(&customer.name)
        && code_ok(&customer.code)
        && tax_ok(&customer.tax_registration)
        && customer.version >= 1)
        .then_some(customer)
}

fn event_of(row: &Value) -> Option<DupEvent> {
    let event = DupEvent {
        id: text_req(row, "id")?,
        version: int_req(row, "version")?,
        action: text_req(row, "action")?,
        actor_id: text_req(row, "actor_id")?,
        reason: text_req(row, "reason")?,
        canonical_customer_id: opt_id(row, "canonical_customer_id")?,
        created_at: int_req(row, "created_at")?,
    };
    (valid_id(&event.id)
        && (1..=1_000_000).contains(&event.version)
        && bounded_text(&event.action, 1, 200)
        && valid_id(&event.actor_id)
        && bounded_text(&event.reason, 3, MAX_TEXT)
        && (0..=MAX_SAFE).contains(&event.created_at))
        .then_some(event)
}

pub(crate) fn dup_workspace_of(data: &Value) -> Result<DupWorkspace, CustomerError> {
    let row_rows = data
        .get("rows")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= MAX_ROWS)
        .ok_or_else(bad_dup)?;
    let mut rows = Vec::new();
    for row in row_rows {
        let parsed = row_of(row).ok_or_else(bad_dup)?;
        if rows.iter().any(|seen: &DupRow| seen.id == parsed.id) {
            return Err(bad_dup());
        }
        rows.push(parsed);
    }
    let customer_rows = data
        .get("customers")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= MAX_CUSTOMERS)
        .ok_or_else(bad_dup)?;
    let mut customers = Vec::new();
    for row in customer_rows {
        let parsed = customer_of(row).ok_or_else(bad_dup)?;
        if customers
            .iter()
            .any(|seen: &DupCustomer| seen.id == parsed.id)
        {
            return Err(bad_dup());
        }
        customers.push(parsed);
    }
    let can_create = bool_req(data, "canCreate").ok_or_else(bad_dup)?;
    Ok(DupWorkspace {
        rows,
        customers,
        can_create,
    })
}

pub(crate) fn dup_detail_of(data: &Value, review_id: &str) -> Result<DupDetail, CustomerError> {
    let row = data
        .get("row")
        .and_then(row_of)
        .filter(|parsed| parsed.id == review_id)
        .ok_or_else(bad_dup)?;
    let history_rows = data
        .get("history")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= MAX_HISTORY)
        .ok_or_else(bad_dup)?;
    let mut history = Vec::new();
    let mut previous = 0i64;
    for entry in history_rows {
        let parsed = event_of(entry).ok_or_else(bad_dup)?;
        if parsed.version <= previous
            || history.iter().any(|seen: &DupEvent| seen.id == parsed.id)
        {
            return Err(bad_dup());
        }
        previous = parsed.version;
        history.push(parsed);
    }
    Ok(DupDetail { row, history })
}

pub(crate) fn dup_receipt_of(data: &Value) -> Result<DupReceipt, CustomerError> {
    let object = data.as_object().ok_or_else(bad_receipt)?;
    if object
        .keys()
        .any(|key| !["id", "status", "version", "canonicalCustomerId", "mergedCustomerId"].contains(&key.as_str()))
    {
        return Err(bad_receipt());
    }
    let receipt_opt = |key: &str| -> Result<Option<String>, CustomerError> {
        match data.get(key) {
            None => Ok(None),
            Some(Value::String(value)) if valid_id(value) => Ok(Some(value.clone())),
            _ => Err(bad_receipt()),
        }
    };
    let receipt = DupReceipt {
        id: text_req(data, "id").ok_or_else(bad_receipt)?,
        status: text_req(data, "status").ok_or_else(bad_receipt)?,
        version: int_req(data, "version").ok_or_else(bad_receipt)?,
        canonical_customer_id: receipt_opt("canonicalCustomerId")?,
        merged_customer_id: receipt_opt("mergedCustomerId")?,
    };
    let shape_ok = match receipt.status.as_str() {
        "merged" => {
            receipt.canonical_customer_id.is_some() && receipt.merged_customer_id.is_some()
        }
        "duplicate" => receipt.merged_customer_id.is_none(),
        "pending" | "distinct" => {
            receipt.canonical_customer_id.is_none() && receipt.merged_customer_id.is_none()
        }
        _ => false,
    };
    if !valid_id(&receipt.id)
        || !DUP_STATUSES.contains(&receipt.status.as_str())
        || receipt.version < 1
        || receipt.version > MAX_SAFE
        || !shape_ok
        || receipt
            .canonical_customer_id
            .as_deref()
            .zip(receipt.merged_customer_id.as_deref())
            .is_some_and(|(canonical, merged)| canonical == merged)
    {
        return Err(bad_receipt());
    }
    Ok(receipt)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupRequestIntent {
    pub input: DupRequestInput,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DupRequestView {
    Hidden,
    Ready,
    Sending,
    Recorded(DupReceipt),
    Failed(CustomerError),
}

pub fn dup_request_view_for(
    can_create: bool,
    intent: Option<&DupRequestIntent>,
    result: Option<&Result<Option<DupReceipt>, CustomerError>>,
) -> DupRequestView {
    if let Some(intent) = intent {
        return match result {
            None => DupRequestView::Sending,
            Some(Ok(Some(outcome))) => {
                if outcome.status == "pending"
                    && outcome.id == format!("customer-duplicate-{}", intent.key)
                {
                    DupRequestView::Recorded(outcome.clone())
                } else {
                    DupRequestView::Failed(bad_receipt())
                }
            }
            Some(Ok(None)) => DupRequestView::Sending,
            Some(Err(error)) => DupRequestView::Failed(error.clone()),
        };
    }
    if can_create {
        DupRequestView::Ready
    } else {
        DupRequestView::Hidden
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DupChangeIntent {
    pub input: DupChangeInput,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DupChangeView {
    Hidden,
    Ready,
    Sending,
    Recorded(DupReceipt),
    Failed(CustomerError),
}

pub fn dup_change_view_for(
    row: &DupRow,
    intent: Option<&DupChangeIntent>,
    result: Option<&Result<Option<DupReceipt>, CustomerError>>,
) -> DupChangeView {
    if let Some(intent) = intent {
        let matches_row = intent.input.id == row.id
            && intent.input.expected_version == row.version
            && dup_allowed_actions(row).contains(&intent.input.action.as_str());
        if !matches_row {
            return match result {
                Some(Err(error)) => DupChangeView::Failed(error.clone()),
                _ => DupChangeView::Hidden,
            };
        }
        return match result {
            None => DupChangeView::Sending,
            Some(Ok(Some(outcome))) => {
                let status_ok =
                    dup_action_status(&intent.input.action) == Some(outcome.status.as_str());
                let pair_ok = match intent.input.action.as_str() {
                    "merge" => row.merge_target().as_ref().is_some_and(|(canonical, merged)| {
                        outcome.canonical_customer_id.as_deref() == Some(canonical.as_str())
                            && outcome.merged_customer_id.as_deref() == Some(merged.as_str())
                    }),
                    "duplicate" => {
                        outcome.merged_customer_id.is_none()
                            && outcome
                                .canonical_customer_id
                                .as_deref()
                                .is_none_or(|canonical| {
                                    Some(canonical)
                                        == intent.input.canonical_customer_id.as_deref()
                                })
                    }
                    _ => {
                        outcome.canonical_customer_id.is_none()
                            && outcome.merged_customer_id.is_none()
                    }
                };
                if outcome.id == row.id && status_ok && pair_ok {
                    DupChangeView::Recorded(outcome.clone())
                } else {
                    DupChangeView::Failed(bad_receipt())
                }
            }
            Some(Ok(None)) => DupChangeView::Sending,
            Some(Err(error)) => DupChangeView::Failed(error.clone()),
        };
    }
    if dup_allowed_actions(row).is_empty() {
        DupChangeView::Hidden
    } else {
        DupChangeView::Ready
    }
}

pub fn dup_action_label(action: &str) -> &'static str {
    match action {
        "distinct" => "Distinct customers",
        "duplicate" => "Duplicates — keep one record",
        "merge" => "Merge duplicate records",
        "reopen" => "Reopen review",
        _ => "Decision",
    }
}

fn customer_options(
    customers: &[DupCustomer],
    current: &str,
    on_pick: Callback<String>,
    disabled: bool,
) -> Element {
    rsx! {
        select {
            class: "cus-input",
            disabled,
            onchange: move |event| on_pick.call(event.value()),
            option { value: "", selected: current.is_empty(), "Choose a customer" }
            for customer in customers {
                option {
                    key: "{customer.id}",
                    value: "{customer.id}",
                    selected: current == customer.id,
                    "{customer.name} · {customer.code}"
                }
            }
        }
    }
}

fn request_section(
    state: &DupRequestView,
    customers: &[DupCustomer],
    left: &str,
    right: &str,
    lock_left: bool,
    evidence: &str,
    on_left: Callback<String>,
    on_right: Callback<String>,
    on_text: Callback<String>,
    on_submit: Callback<()>,
    on_retry: Callback<()>,
    on_refresh: Callback<()>,
) -> Element {
    let pair_error = dup_pair_error(left, right);
    let blocked = pair_error.is_some() || dup_evidence_error(evidence).is_some();
    match state {
        DupRequestView::Hidden => rsx! {
            span {}
        },
        DupRequestView::Ready => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", "Ask an independent sales manager to review two customer records. Your permission is checked again when the review is requested." }
                label { class: "cus-support-label", "First customer" }
                {customer_options(customers, left, on_left, lock_left)}
                label { class: "cus-support-label", "Second customer" }
                {customer_options(customers, right, on_right, false)}
                label { class: "cus-support-label", "Evidence" }
                textarea {
                    class: "cus-input",
                    rows: "3",
                    value: "{evidence}",
                    placeholder: "Why might these records be the same customer",
                    oninput: move |event| on_text.call(event.value()),
                }
                if let Some(message) = &pair_error {
                    if !left.is_empty() || !right.is_empty() {
                        p { class: "cus-error", role: "alert", "{message}" }
                    }
                }
                if dup_evidence_error(evidence).is_some() && !evidence.is_empty() {
                    p { class: "cus-error", role: "alert", "{dup_evidence_error(evidence).unwrap_or_default()}" }
                }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn",
                        type: "button",
                        disabled: blocked,
                        onclick: move |_| on_submit.call(()),
                        "Request duplicate review"
                    }
                }
            }
        },
        DupRequestView::Sending => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", role: "status", "Requesting duplicate review…" }
                {customer_options(customers, left, on_left.clone(), true)}
                {customer_options(customers, right, on_right.clone(), true)}
                textarea {
                    class: "cus-input",
                    rows: "3",
                    value: "{evidence}",
                    disabled: true,
                }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn",
                        type: "button",
                        disabled: true,
                        "Requesting…"
                    }
                }
            }
        },
        DupRequestView::Recorded(outcome) => rsx! {
            div { class: "cus-ack", role: "status",
                p { class: "cus-empty-title", "Duplicate review requested" }
                p { class: "cus-muted", "Review recorded {outcome.id} ({outcome.status}). Reload the reviews to see the new request." }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn cus-btn-ghost",
                        type: "button",
                        onclick: move |_| on_refresh.call(()),
                        "Reload reviews"
                    }
                }
            }
        },
        DupRequestView::Failed(error) => rsx! {
            div { class: "cus-ack",
                textarea {
                    class: "cus-input",
                    rows: "3",
                    value: "{evidence}",
                    disabled: true,
                }
                div { class: "cus-load-error",
                    p { class: "cus-error", role: "alert", "{error_line(error)}" }
                    div { class: "cus-ack-actions",
                        if retryable(error) {
                            button {
                                class: "cus-btn cus-btn-ghost",
                                type: "button",
                                onclick: move |_| on_retry.call(()),
                                "Try again"
                            }
                        }
                        if matches!(error, CustomerError::Conflict(_) | CustomerError::Invalid(_)) {
                            button {
                                class: "cus-btn cus-btn-ghost",
                                type: "button",
                                onclick: move |_| on_refresh.call(()),
                                "Reload reviews"
                            }
                        }
                    }
                }
            }
        },
    }
}

fn side_name(row: &DupRow, customer_id: &str) -> String {
    if customer_id == row.left_customer_id {
        format!("{} · {}", row.left_name, row.left_code)
    } else if customer_id == row.right_customer_id {
        format!("{} · {}", row.right_name, row.right_code)
    } else {
        customer_id.to_owned()
    }
}

fn change_section(
    row: &DupRow,
    state: &DupChangeView,
    action: &str,
    canonical: &str,
    reason: &str,
    submit_ok: bool,
    on_action: Callback<String>,
    on_canonical: Callback<String>,
    on_text: Callback<String>,
    on_submit: Callback<()>,
    on_retry: Callback<()>,
    on_refresh: Callback<()>,
) -> Element {
    let allowed = dup_allowed_actions(row);
    let hidden_text = match row.status.as_str() {
        "merged" => "This review is merged and complete.",
        "duplicate" => "Decision recorded. An eligible independent sales manager can merge the records or reopen the review.",
        "distinct" => "Decision recorded. An eligible independent sales manager can reopen the review.",
        _ => "Only an eligible independent sales manager can decide this review. Your permission is checked again when the decision is saved.",
    };
    match state {
        DupChangeView::Hidden => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", "{hidden_text}" }
            }
        },
        DupChangeView::Ready => rsx! {
            div { class: "cus-ack",
                label { class: "cus-support-label", "Decision" }
                select {
                    class: "cus-input",
                    onchange: move |event| on_action.call(event.value()),
                    for choice in allowed.iter() {
                        option {
                            key: "{choice}",
                            value: "{choice}",
                            selected: action == *choice,
                            "{dup_action_label(choice)}"
                        }
                    }
                }
                if action == "duplicate" {
                    label { class: "cus-support-label", "Customer record to keep" }
                    select {
                        class: "cus-input",
                        onchange: move |event| on_canonical.call(event.value()),
                        option {
                            value: "",
                            selected: canonical.is_empty(),
                            "Choose a customer record to keep"
                        }
                        option {
                            value: "{row.left_customer_id}",
                            selected: canonical == row.left_customer_id,
                            "{row.left_name} · {row.left_code}"
                        }
                        option {
                            value: "{row.right_customer_id}",
                            selected: canonical == row.right_customer_id,
                            "{row.right_name} · {row.right_code}"
                        }
                    }
                }
                if action == "merge" {
                    if let Some((keep, remove)) = row.merge_target() {
                        p { class: "cus-muted", "Keep {side_name(row, &keep)} and merge {side_name(row, &remove)} into it." }
                    }
                }
                label { class: "cus-support-label", "Reason" }
                textarea {
                    class: "cus-input",
                    rows: "3",
                    value: "{reason}",
                    placeholder: "Why is this decision being recorded",
                    oninput: move |event| on_text.call(event.value()),
                }
                if dup_reason_error(reason).is_some() && !reason.is_empty() {
                    p { class: "cus-error", role: "alert", "{dup_reason_error(reason).unwrap_or_default()}" }
                }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn",
                        type: "button",
                        disabled: !submit_ok,
                        onclick: move |_| on_submit.call(()),
                        "Save decision"
                    }
                }
            }
        },
        DupChangeView::Sending => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", role: "status", "Saving decision…" }
                textarea {
                    class: "cus-input",
                    rows: "3",
                    value: "{reason}",
                    disabled: true,
                }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn",
                        type: "button",
                        disabled: true,
                        "Saving…"
                    }
                }
            }
        },
        DupChangeView::Recorded(outcome) => rsx! {
            div { class: "cus-ack", role: "status",
                p { class: "cus-empty-title", "Decision recorded" }
                p { class: "cus-muted", "Review recorded {outcome.id} ({outcome.status}, version {outcome.version}). The updated record is loading." }
                if let Some(keep) = &outcome.canonical_customer_id {
                    p { class: "cus-muted", "Record to keep {side_name(row, keep)}" }
                }
                if let (Some(merged), Some(keep)) = (&outcome.merged_customer_id, &outcome.canonical_customer_id) {
                    p { class: "cus-muted", "{side_name(row, merged)} merged into {side_name(row, keep)}" }
                }
                div { class: "cus-ack-actions",
                    button {
                        class: "cus-btn cus-btn-ghost",
                        type: "button",
                        onclick: move |_| on_refresh.call(()),
                        "Reload reviews"
                    }
                }
            }
        },
        DupChangeView::Failed(error) => rsx! {
            div { class: "cus-ack",
                textarea {
                    class: "cus-input",
                    rows: "3",
                    value: "{reason}",
                    disabled: true,
                }
                div { class: "cus-load-error",
                    p { class: "cus-error", role: "alert", "{error_line(error)}" }
                    div { class: "cus-ack-actions",
                        if retryable(error) {
                            button {
                                class: "cus-btn cus-btn-ghost",
                                type: "button",
                                onclick: move |_| on_retry.call(()),
                                "Try again"
                            }
                        }
                        button {
                            class: "cus-btn cus-btn-ghost",
                            type: "button",
                            onclick: move |_| on_refresh.call(()),
                            "Reload reviews"
                        }
                    }
                }
            }
        },
    }
}

fn local_change_state(
    row: &DupRow,
    intent: Option<&DupChangeIntent>,
    local: Option<&CustomerError>,
    result: Option<&Result<Option<DupReceipt>, CustomerError>>,
) -> DupChangeView {
    if intent.is_none() {
        if let Some(error) = local {
            if !dup_allowed_actions(row).is_empty() {
                return DupChangeView::Failed(error.clone());
            }
        }
    }
    dup_change_view_for(row, intent, result)
}

#[component]
fn DupReviewView(
    port: DocPort,
    review_id: String,
    on_refresh: Callback<()>,
    on_list_refresh: Callback<()>,
) -> Element {
    DupReviewInner(port.0, review_id, on_refresh, Some(on_list_refresh))
}

#[allow(non_snake_case)]
pub fn DupReview(
    port: Arc<dyn CustomerPort>,
    review_id: String,
    on_refresh: Callback<()>,
) -> Element {
    DupReviewInner(port, review_id, on_refresh, None)
}

#[allow(non_snake_case)]
fn DupReviewInner(
    port: Arc<dyn CustomerPort>,
    review_id: String,
    on_refresh: Callback<()>,
    on_list_refresh: Option<Callback<()>>,
) -> Element {
    let scope = use_signal(|| (port.clone(), port.scope_stamp(), review_id.clone()));
    let load = use_resource(move || async move {
        let (p, stamp, want) = scope.read().clone();
        let org = p.active_organization();
        let outcome = p.get_duplicate(&want).await;
        let outcome = if stamp != p.scope_stamp() || org_changed(&org, &p.active_organization()) {
            Err(stale_org_error())
        } else {
            outcome
        };
        (p, stamp, want, outcome)
    });
    let mut change_intent = use_signal(|| None::<DupChangeIntent>);
    let mut change_local = use_signal(|| None::<CustomerError>);
    let mut readback_done = use_signal(|| None::<String>);
    let mut ch_action = use_signal(String::new);
    let mut ch_canonical = use_signal(String::new);
    let mut ch_reason = use_signal(String::new);
    let change_submit = use_resource(move || async move {
        let (p, stamp, want) = scope.read().clone();
        let outcome = match change_intent.read().clone() {
            Some(intent) => {
                let org = p.active_organization();
                let outcome = p.change_duplicate(&intent.input, &intent.key).await.map(Some);
                if stamp != p.scope_stamp() || org_changed(&org, &p.active_organization()) {
                    Err(stale_org_error())
                } else {
                    outcome
                }
            }
            None => Ok(None),
        };
        (p, stamp, want, outcome)
    });
    {
        let current_stamp = port.scope_stamp();
        let seen_scope = scope.read().clone();
        if !Arc::ptr_eq(&seen_scope.0, &port)
            || seen_scope.1 != current_stamp
            || seen_scope.2 != review_id
        {
            let mut next_scope = scope;
            *next_scope.write() = (port.clone(), current_stamp, review_id.clone());
            let mut next_intent = change_intent;
            next_intent.set(None);
            let mut next_local = change_local;
            next_local.set(None);
            let mut next_action = ch_action;
            next_action.set(String::new());
            let mut next_canonical = ch_canonical;
            next_canonical.set(String::new());
            let mut next_reason = ch_reason;
            next_reason.set(String::new());
            let mut next_readback = readback_done;
            next_readback.set(None);
            let mut next_load = load;
            next_load.restart();
            let mut next_change = change_submit;
            next_change.restart();
        }
    }
    let got = load.read();
    let got_change = change_submit.read();
    let fresh_load = (*got)
        .as_ref()
        .and_then(|(seen_port, seen_stamp, seen_review, outcome)| {
            if seen_review != &review_id {
                None
            } else {
                fresh_scoped(seen_port, seen_stamp, &port, outcome)
            }
        });
    let fresh_change = (*got_change)
        .as_ref()
        .and_then(|(seen_port, seen_stamp, seen_review, outcome)| {
            if seen_review != &review_id {
                None
            } else {
                fresh_scoped(seen_port, seen_stamp, &port, outcome)
            }
        });
    let retry_load = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    let retry_change = Callback::new(move |_: ()| {
        let mut c = change_submit;
        c.restart();
    });
    let readback_port = port.clone();
    let readback_review = review_id.clone();
    use_effect(move || {
        let (stamp, detail) = {
            let got_load = load.read();
            match (*got_load).as_ref() {
                Some((seen_port, seen_stamp, seen_review, Ok(Some(detail))))
                    if Arc::ptr_eq(seen_port, &readback_port)
                        && *seen_stamp == readback_port.scope_stamp()
                        && *seen_review == readback_review =>
                {
                    (seen_stamp.clone(), detail.clone())
                }
                _ => return,
            }
        };
        let got_change = change_submit.read();
        let fresh = (*got_change).as_ref().and_then(
            |(seen_port, seen_stamp, seen_review, outcome)| {
                if *seen_review != readback_review {
                    None
                } else {
                    fresh_scoped(seen_port, seen_stamp, &readback_port, outcome)
                }
            },
        );
        let state = local_change_state(
            &detail.row,
            change_intent.read().as_ref(),
            change_local.read().as_ref(),
            fresh,
        );
        let DupChangeView::Recorded(outcome) = state else {
            return;
        };
        let marker = format!("{stamp}|change:{}@{}", outcome.id, outcome.version);
        if readback_done.read().as_deref() == Some(marker.as_str()) {
            return;
        }
        drop(got_change);
        readback_done.set(Some(marker));
        change_intent.set(None);
        change_local.set(None);
        ch_action.set(String::new());
        ch_canonical.set(String::new());
        ch_reason.set(String::new());
        let mut c = change_submit;
        c.restart();
        let mut r = load;
        r.restart();
        if let Some(refresh_list) = on_list_refresh {
            refresh_list.call(());
        }
    });
    match view(fresh_load) {
        View::Wait => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", "Loading duplicate review…" }
            }
        },
        View::Fail(error) => rsx! {
            div { class: "cus-ack",
                { fail_block(error, retry_load) }
            }
        },
        View::Ready(None) => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", "That duplicate review was not found." }
            }
        },
        View::Ready(Some(detail)) => {
            let detail = detail.clone();
            let row = detail.row.clone();
            let allowed = dup_allowed_actions(&row);
            let picked_action = ch_action.read().clone();
            let action_now = if allowed.contains(&picked_action.as_str()) {
                picked_action.clone()
            } else {
                allowed.first().copied().unwrap_or_default().to_owned()
            };
            let picked_canonical = ch_canonical.read().clone();
            let canonical_now = if picked_canonical == row.left_customer_id
                || picked_canonical == row.right_customer_id
            {
                picked_canonical.clone()
            } else {
                String::new()
            };
            let reason_now = ch_reason.read().clone();
            let state = local_change_state(
                &row,
                change_intent.read().as_ref(),
                change_local.read().as_ref(),
                fresh_change,
            );
            let submit_ok = dup_change_input_for(
                &row,
                &action_now,
                Some(&canonical_now),
                &reason_now,
            )
            .is_ok();
            let row_now = row.clone();
            let history_now = detail.history.clone();
            let on_action = Callback::new(move |text: String| {
                ch_action.set(text);
                change_local.set(None);
            });
            let on_canonical = Callback::new(move |text: String| {
                ch_canonical.set(text);
                change_local.set(None);
            });
            let on_text = Callback::new(move |text: String| {
                ch_reason.set(text);
                change_local.set(None);
            });
            let submit_scope = scope;
            let submit_port = port.clone();
            let submit_review = review_id.clone();
            let on_submit = Callback::new(move |_: ()| {
                let (seen_port, seen_stamp, seen_review) = submit_scope.read().clone();
                if !Arc::ptr_eq(&seen_port, &submit_port)
                    || seen_stamp != submit_port.scope_stamp()
                    || seen_review != submit_review
                {
                    change_local.set(Some(stale_org_error()));
                    return;
                }
                let action = ch_action.read().clone();
                let allowed_now = dup_allowed_actions(&row_now);
                let action = if allowed_now.contains(&action.as_str()) {
                    action
                } else {
                    allowed_now.first().copied().unwrap_or_default().to_owned()
                };
                let canonical = ch_canonical.read().clone();
                let canonical = if canonical == row_now.left_customer_id
                    || canonical == row_now.right_customer_id
                {
                    canonical
                } else {
                    String::new()
                };
                match dup_change_input_for(
                    &row_now,
                    &action,
                    Some(&canonical),
                    &ch_reason.read(),
                ) {
                    Err(error) => change_local.set(Some(error)),
                    Ok(input) => {
                        let key = match change_intent.read().as_ref() {
                            Some(old) if old.input == input => Some(old.key.clone()),
                            _ => dup_change_key(),
                        };
                        match key {
                            Some(key) => {
                                change_local.set(None);
                                change_intent.set(Some(DupChangeIntent { input, key }));
                                let mut c = change_submit;
                                c.restart();
                            }
                            None => change_local.set(Some(entropy_error())),
                        }
                    }
                }
            });
            rsx! {
                div { class: "cus-ack",
                    p { class: "cus-note-meta", "{row.left_name} · {row.left_code} · {row.left_status}" }
                    if dup_shows_tax_registration(&row) {
                        if let Some(tax) = &row.left_tax_registration {
                            p { class: "cus-note-meta", "Tax registration {tax}" }
                        }
                    }
                    p { class: "cus-note-meta", "{row.right_name} · {row.right_code} · {row.right_status}" }
                    if dup_shows_tax_registration(&row) {
                        if let Some(tax) = &row.right_tax_registration {
                            p { class: "cus-note-meta", "Tax registration {tax}" }
                        }
                    }
                    p { class: "cus-note-body", "{row.evidence}" }
                    p { class: "cus-muted", "Status {row.status} · version {row.version} · requested by {row.created_by}" }
                    if let Some(keep) = &row.canonical_customer_id {
                        p { class: "cus-muted", "Record to keep {side_name(&row, keep)}" }
                    }
                    if let Some((merged, keep)) = dup_merged_pair(&row) {
                        p { class: "cus-muted", "{side_name(&row, &merged)} merged into {side_name(&row, &keep)}" }
                    }
                    if let Some(reviewer) = &row.reviewed_by {
                        p { class: "cus-muted", "Decided by {reviewer}" }
                    }
                    if !history_now.is_empty() {
                        div {
                            for entry in history_now.iter() {
                                div { key: "{entry.id}", class: "cus-note-history",
                                    p { class: "cus-note-meta",
                                        "Version {entry.version} · {entry.action} · {entry.actor_id} · {entry.reason}"
                                    }
                                    if let Some(keep) = &entry.canonical_customer_id {
                                        p { class: "cus-note-meta", "Record to keep {side_name(&row, keep)}" }
                                    }
                                }
                            }
                        }
                    }
                    { change_section(&row, &state, &action_now, &canonical_now, &reason_now, submit_ok, on_action, on_canonical, on_text, on_submit, retry_change, on_refresh) }
                }
            }
        }
    }
}

fn fresh_scoped<'a, T>(
    seen_port: &Arc<dyn CustomerPort>,
    seen_stamp: &str,
    current: &Arc<dyn CustomerPort>,
    value: &'a T,
) -> Option<&'a T> {
    if Arc::ptr_eq(seen_port, current) && seen_stamp == current.scope_stamp() {
        Some(value)
    } else {
        None
    }
}

fn dup_detail_key(port: &Arc<dyn CustomerPort>, review_id: &str) -> String {
    format!("dup-{review_id}-{}", scoped_stamp(port))
}

fn local_request_state(
    can_create: bool,
    intent: Option<&DupRequestIntent>,
    local: Option<&CustomerError>,
    result: Option<&Result<Option<DupReceipt>, CustomerError>>,
) -> DupRequestView {
    if intent.is_none() {
        if let Some(error) = local {
            return DupRequestView::Failed(error.clone());
        }
    }
    dup_request_view_for(can_create, intent, result)
}

#[allow(non_snake_case)]
pub fn CustomerDuplicates(port: Arc<dyn CustomerPort>, holding_slug: String) -> Element {
    dup_body(port, Some(holding_slug), None)
}

#[allow(non_snake_case)]
pub fn CustomerDuplicatesFor(port: Arc<dyn CustomerPort>, customer_id: String) -> Element {
    dup_body(port, None, Some(customer_id))
}

fn dup_body(
    port: Arc<dyn CustomerPort>,
    holding_slug: Option<String>,
    only_customer: Option<String>,
) -> Element {
    let scope = use_signal(|| (port.clone(), port.scope_stamp()));
    let load = use_resource(move || async move {
        let (p, stamp) = scope.read().clone();
        let org = p.active_organization();
        let outcome = p.list_duplicates().await;
        let outcome = if stamp != p.scope_stamp() || org_changed(&org, &p.active_organization()) {
            Err(stale_org_error())
        } else {
            outcome
        };
        (p, stamp, outcome)
    });
    let mut picked = use_signal(|| None::<String>);
    let mut request_intent = use_signal(|| None::<DupRequestIntent>);
    let mut request_local = use_signal(|| None::<CustomerError>);
    let left_seed = only_customer.clone();
    let mut left_pick = use_signal(move || left_seed.clone().unwrap_or_default());
    let mut right_pick = use_signal(String::new);
    let mut evidence = use_signal(String::new);
    let request_submit = use_resource(move || async move {
        let (p, stamp) = scope.read().clone();
        let outcome = match request_intent.read().clone() {
            Some(intent) => {
                let org = p.active_organization();
                let outcome = p.request_duplicate(&intent.input, &intent.key).await.map(Some);
                if stamp != p.scope_stamp() || org_changed(&org, &p.active_organization()) {
                    Err(stale_org_error())
                } else {
                    outcome
                }
            }
            None => Ok(None),
        };
        (p, stamp, outcome)
    });
    let got = load.read();
    let got_request = request_submit.read();
    {
        let current_stamp = port.scope_stamp();
        let seen_scope = scope.read().clone();
        if !Arc::ptr_eq(&seen_scope.0, &port) || seen_scope.1 != current_stamp {
            let mut next_scope = scope;
            *next_scope.write() = (port.clone(), current_stamp);
            let mut next_picked = picked;
            next_picked.set(None);
            let mut next_request_intent = request_intent;
            next_request_intent.set(None);
            let mut next_request_local = request_local;
            next_request_local.set(None);
            let mut next_left = left_pick;
            next_left.set(only_customer.clone().unwrap_or_default());
            let mut next_right = right_pick;
            next_right.set(String::new());
            let mut next_evidence = evidence;
            next_evidence.set(String::new());
            let mut next_load = load;
            next_load.restart();
            let mut next_request_submit = request_submit;
            next_request_submit.restart();
        }
    }
    let fresh_load = (*got)
        .as_ref()
        .and_then(|(seen_port, seen_stamp, outcome)| {
            fresh_scoped(seen_port, seen_stamp, &port, outcome)
        });
    let fresh_request = (*got_request)
        .as_ref()
        .and_then(|(seen_port, seen_stamp, outcome)| {
            fresh_scoped(seen_port, seen_stamp, &port, outcome)
        });
    let retry_load = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    let refresh = Callback::new(move |_: ()| {
        picked.set(None);
        request_intent.set(None);
        request_local.set(None);
        let mut s = request_submit;
        s.restart();
        let mut r = load;
        r.restart();
    });
    let retry_request = Callback::new(move |_: ()| {
        let mut s = request_submit;
        s.restart();
    });
    let refresh_list = Callback::new(move |_: ()| {
        let mut r = load;
        r.restart();
    });
    match view(fresh_load) {
        View::Wait => rsx! {
            div { class: "cus-notes",
                p { class: "cus-muted", "Loading duplicate reviews…" }
            }
        },
        View::Fail(error) => rsx! {
            div { class: "cus-notes",
                { fail_block(error, retry_load) }
            }
        },
        View::Ready(loaded) => {
            let loaded = loaded.clone();
            let fixed = only_customer.clone();
            let state = local_request_state(
                dup_can_create(loaded.can_create, &loaded.customers, fixed.as_deref()),
                request_intent.read().as_ref(),
                request_local.read().as_ref(),
                fresh_request,
            );
            let customers_now = loaded.customers.clone();
            let rows_now = dup_rows_for(&loaded.rows, fixed.as_deref());
            let picked_now = picked.read().clone();
            let left_now = left_pick.read().clone();
            let right_now = right_pick.read().clone();
            let evidence_now = evidence.read().clone();
            let on_left = Callback::new(move |text: String| {
                left_pick.set(text);
                request_local.set(None);
            });
            let on_right = Callback::new(move |text: String| {
                right_pick.set(text);
                request_local.set(None);
            });
            let on_text = Callback::new(move |text: String| {
                evidence.set(text);
                request_local.set(None);
            });
            let lock_left = fixed.is_some();
            let fixed_left = fixed.clone().unwrap_or_default();
            let submit_port = port.clone();
            let submit_scope = scope;
            let on_submit = Callback::new(move |_: ()| {
                let (seen_port, seen_stamp) = submit_scope.read().clone();
                if !Arc::ptr_eq(&seen_port, &submit_port)
                    || seen_stamp != submit_port.scope_stamp()
                {
                    request_local.set(Some(stale_org_error()));
                    return;
                }
                let input = DupRequestInput {
                    left_customer_id: if fixed_left.is_empty() {
                        left_pick.read().clone()
                    } else {
                        fixed_left.clone()
                    },
                    right_customer_id: right_pick.read().clone(),
                    evidence: evidence.read().clone(),
                };
                let key = match request_intent.read().as_ref() {
                    Some(old) if old.input == input => Some(old.key.clone()),
                    _ => dup_request_key(),
                };
                match key {
                    Some(key) => {
                        request_local.set(None);
                        request_intent.set(Some(DupRequestIntent { input, key }));
                        let mut s = request_submit;
                        s.restart();
                    }
                    None => request_local.set(Some(entropy_error())),
                }
            });
            let on_pick = Callback::new(move |id: String| {
                picked.set(Some(id));
            });
            let detail_port = port.clone();
            let detail_key = dup_detail_key(&detail_port, picked_now.as_deref().unwrap_or_default());
            let empty_text = if fixed.is_some() {
                "No duplicate reviews for this customer yet."
            } else {
                "No duplicate reviews yet"
            };
            rsx! {
                div { class: "cus-notes",
                    if let Some(slug) = &holding_slug {
                        div { class: "cus-head",
                            p { class: "cus-eyebrow", "Customer duplicates" }
                            p { class: "cus-muted", "{slug}" }
                        }
                    }
                    if rows_now.is_empty() {
                        div { class: "cus-empty",
                            p { class: "cus-empty-title", "{empty_text}" }
                            p { class: "cus-muted", "Reviews requested for this company will appear here." }
                        }
                    }
                    div { class: "cus-rows",
                        for row in rows_now.clone() {
                            button {
                                key: "{row.id}",
                                class: if picked_now.as_deref() == Some(row.id.as_str()) { "cus-row cus-row-active" } else { "cus-row" },
                                aria_pressed: if picked_now.as_deref() == Some(row.id.as_str()) { "true" } else { "false" },
                                onclick: move |_| on_pick.call(row.id.clone()),
                                span {
                                    span { class: "cus-row-title", "{row.left_name} / {row.right_name}" }
                                    span { class: "cus-row-sub", "{row.status} · {row.left_code} / {row.right_code}" }
                                }
                                span { class: "cus-row-amount", "v{row.version}" }
                            }
                        }
                    }
                    if let Some(review_id) = &picked_now {
                        if rows_now.iter().any(|row| &row.id == review_id) {
                            DupReviewView {
                                key: "{detail_key}",
                                port: DocPort(detail_port.clone()),
                                review_id: review_id.clone(),
                                on_refresh: refresh,
                                on_list_refresh: refresh_list,
                            }
                        }
                    }
                    { request_section(&state, &customers_now, &left_now, &right_now, lock_left, &evidence_now, on_left, on_right, on_text, on_submit, retry_request, refresh) }
                }
            }
        }
    }
}

fn dup_rows_for(rows: &[DupRow], only_customer: Option<&str>) -> Vec<DupRow> {
    rows.iter()
        .filter(|row| {
            only_customer
                .is_none_or(|id| row.left_customer_id == id || row.right_customer_id == id)
        })
        .cloned()
        .collect()
}

fn dup_can_create(
    can_create: bool,
    customers: &[DupCustomer],
    only_customer: Option<&str>,
) -> bool {
    can_create
        && only_customer.is_none_or(|id| customers.iter().any(|customer| customer.id == id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn customer(id: &str) -> DupCustomer {
        DupCustomer {
            id: id.to_owned(),
            name: format!("Name {id}"),
            code: format!("CODE-{id}"),
            tax_registration: None,
            version: 1,
        }
    }

    fn row(left: &str, right: &str) -> DupRow {
        DupRow {
            id: format!("rev-{left}-{right}"),
            company_id: "co-1".to_owned(),
            left_customer_id: left.to_owned(),
            right_customer_id: right.to_owned(),
            left_name: format!("Name {left}"),
            right_name: format!("Name {right}"),
            left_code: format!("CODE-{left}"),
            right_code: format!("CODE-{right}"),
            left_tax_registration: None,
            right_tax_registration: None,
            left_status: "active".to_owned(),
            right_status: "active".to_owned(),
            left_merged_into_id: None,
            right_merged_into_id: None,
            status: "pending".to_owned(),
            canonical_customer_id: None,
            evidence: "Possible duplicate registration".to_owned(),
            created_by: "u1".to_owned(),
            reviewed_by: None,
            version: 1,
            created_at: 1_700_000_000_000,
            updated_at: 1_700_000_000_000,
            actor_eligible: true,
            can_review: true,
            can_reopen: false,
            can_merge: false,
        }
    }

    struct StampPort;

    impl CustomerPort for StampPort {
        fn list_customers<'a>(
            &'a self,
            _cursor: Option<&'a str>,
        ) -> crate::port::Fut<'a, crate::port::CustomerPage> {
            Box::pin(async { Err(CustomerError::Unavailable("unavailable".into())) })
        }

        fn get_customer<'a>(
            &'a self,
            _id: &'a str,
        ) -> crate::port::Fut<'a, Option<crate::port::TimelinePage>> {
            Box::pin(async { Err(CustomerError::Unavailable("unavailable".into())) })
        }

        fn get_customer_page<'a>(
            &'a self,
            _id: &'a str,
            _cursor: Option<&'a str>,
        ) -> crate::port::Fut<'a, Option<crate::port::TimelineDetail>> {
            Box::pin(async { Err(CustomerError::Unavailable("unavailable".into())) })
        }

        fn list_docs<'a>(&'a self) -> crate::port::Fut<'a, crate::port::DocPage> {
            Box::pin(async { Err(CustomerError::Unavailable("unavailable".into())) })
        }

        fn get_doc<'a>(&'a self, _id: &'a str) -> crate::port::Fut<'a, Option<crate::port::Doc>> {
            Box::pin(async { Err(CustomerError::Unavailable("unavailable".into())) })
        }

        fn scope_stamp(&self) -> String {
            "constant".to_owned()
        }
    }

    #[test]
    fn fresh_scoped_rejects_other_port_with_same_stamp() {
        let old: Arc<dyn CustomerPort> = Arc::new(StampPort);
        let new: Arc<dyn CustomerPort> = Arc::new(StampPort);
        let value = 1;
        assert_eq!(fresh_scoped(&old, "constant", &old, &value), Some(&1));
        assert_eq!(fresh_scoped(&old, "constant", &new, &value), None);
        assert_eq!(fresh_scoped(&old, "stale", &old, &value), None);
    }

    #[test]
    fn detail_key_changes_with_port_even_when_stamp_collides() {
        let old: Arc<dyn CustomerPort> = Arc::new(StampPort);
        let new: Arc<dyn CustomerPort> = Arc::new(StampPort);
        assert_eq!(dup_detail_key(&old, "rev-1"), dup_detail_key(&old, "rev-1"));
        assert_ne!(dup_detail_key(&old, "rev-1"), dup_detail_key(&new, "rev-1"));
        assert_ne!(dup_detail_key(&old, "rev-1"), dup_detail_key(&old, "rev-2"));
    }

    #[test]
    fn review_renders_as_keyed_component_and_resets_on_review_change() {
        let source = include_str!("duplicates.rs");
        assert!(source.contains("DupReviewView {"));
        assert!(source.contains(concat!("key: \"" , "{detail_key}\"")));
        assert!(!source.contains(concat!("DupReview {", " key:")));
        assert!(!source.contains(concat!("{ DupReview(", "detail_port")));
        assert!(source.contains(concat!("port: DocPort(", "detail_port.clone())")));
        assert!(source.contains(concat!("seen_scope.2 != ", "review_id")));
        assert!(source.contains(concat!("seen_review != ", "&review_id")));
    }

    #[test]
    fn rows_for_none_keeps_all() {
        let rows = vec![row("c1", "c2"), row("c2", "c3")];
        assert_eq!(dup_rows_for(&rows, None).len(), 2);
    }

    #[test]
    fn rows_for_matches_left_and_right_sides() {
        let rows = vec![row("c1", "c2"), row("c3", "c2"), row("c3", "c4")];
        let found = dup_rows_for(&rows, Some("c2"));
        assert_eq!(found.len(), 2);
        assert!(found.iter().all(|seen| seen.left_customer_id == "c2" || seen.right_customer_id == "c2"));
    }

    #[test]
    fn can_create_workspace_follows_server_flag() {
        let customers = vec![customer("c1")];
        assert!(dup_can_create(true, &customers, None));
        assert!(!dup_can_create(false, &customers, None));
    }

    #[test]
    fn can_create_fixed_requires_listed_customer() {
        let customers = vec![customer("c1")];
        assert!(dup_can_create(true, &customers, Some("c1")));
        assert!(!dup_can_create(true, &customers, Some("c9")));
        assert!(!dup_can_create(false, &customers, Some("c1")));
    }

    #[test]
    fn merged_pair_uses_persisted_canonical_on_merged_status() {
        let mut found = row("c1", "c2");
        found.status = "merged".to_owned();
        found.canonical_customer_id = Some("c2".to_owned());
        assert_eq!(
            dup_merged_pair(&found),
            Some(("c1".to_owned(), "c2".to_owned()))
        );
    }

    #[test]
    fn merged_pair_ignores_merged_into_after_chained_merge() {
        let mut found = row("c1", "c2");
        found.status = "merged".to_owned();
        found.canonical_customer_id = Some("c1".to_owned());
        found.right_merged_into_id = Some("c1".to_owned());
        found.left_merged_into_id = Some("c3".to_owned());
        assert_eq!(
            dup_merged_pair(&found),
            Some(("c2".to_owned(), "c1".to_owned()))
        );
        found.right_merged_into_id = Some("c3".to_owned());
        assert_eq!(
            dup_merged_pair(&found),
            Some(("c2".to_owned(), "c1".to_owned()))
        );
    }

    #[test]
    fn merged_pair_ignores_merged_into_before_merged_status() {
        let mut found = row("c1", "c2");
        found.left_merged_into_id = Some("c2".to_owned());
        assert_eq!(dup_merged_pair(&found), None);
        found.right_merged_into_id = Some("c1".to_owned());
        assert_eq!(dup_merged_pair(&found), None);
    }

    #[test]
    fn duplicate_requires_explicit_canonical_choice() {
        let found = row("c1", "c2");
        assert!(dup_change_input_for(&found, "duplicate", None, "Same customer record").is_err());
        assert!(
            dup_change_input_for(&found, "duplicate", Some(""), "Same customer record").is_err()
        );
        assert!(
            dup_change_input_for(&found, "duplicate", Some("c9"), "Same customer record").is_err()
        );
        let left = dup_change_input_for(&found, "duplicate", Some("c1"), "Same customer record")
            .unwrap();
        assert_eq!(left.canonical_customer_id.as_deref(), Some("c1"));
        let right = dup_change_input_for(&found, "duplicate", Some("c2"), "Same customer record")
            .unwrap();
        assert_eq!(right.canonical_customer_id.as_deref(), Some("c2"));
    }

    #[test]
    fn reopen_does_not_require_canonical_choice() {
        let mut found = row("c1", "c2");
        found.status = "duplicate".to_owned();
        found.canonical_customer_id = Some("c1".to_owned());
        found.can_review = false;
        found.can_reopen = true;
        let input = dup_change_input_for(&found, "reopen", None, "Reopen for new evidence")
            .unwrap();
        assert_eq!(input.canonical_customer_id, None);
    }

    #[test]
    fn canonical_picker_has_no_silent_default() {
        let source = include_str!("duplicates.rs");
        assert!(source.contains("Choose a customer record to keep"));
        assert!(!source.contains(concat!("row.left_customer_id.", "clone()")));
        assert!(!source.contains(concat!("row_now.left_customer_id.", "clone()")));
    }

    #[test]
    fn row_of_rejects_self_merged_into_but_allows_chained_merge() {
        let base = serde_json::json!({
            "id": "rev-1",
            "company_id": "co-1",
            "left_customer_id": "c1",
            "right_customer_id": "c2",
            "left_name": "Name c1",
            "right_name": "Name c2",
            "left_code": "CODE-c1",
            "right_code": "CODE-c2",
            "left_tax_registration": null,
            "right_tax_registration": null,
            "left_status": "active",
            "right_status": "active",
            "left_merged_into_id": "c3",
            "right_merged_into_id": "c1",
            "status": "merged",
            "canonical_customer_id": "c1",
            "evidence": "Possible duplicate registration",
            "created_by": "u1",
            "reviewed_by": null,
            "version": 2,
            "created_at": 1700000000000i64,
            "updated_at": 1700000000000i64,
            "actor_eligible": true,
            "canReview": false,
            "canReopen": false,
            "canMerge": false,
        });
        assert!(row_of(&base).is_some());
        let mut self_merged = base.clone();
        self_merged["left_merged_into_id"] = Value::String("c1".to_owned());
        assert!(row_of(&self_merged).is_none());
    }

    #[test]
    fn merged_pair_absent_before_merge() {
        let mut found = row("c1", "c2");
        assert_eq!(dup_merged_pair(&found), None);
        found.status = "duplicate".to_owned();
        found.canonical_customer_id = Some("c1".to_owned());
        assert_eq!(dup_merged_pair(&found), None);
    }

    #[test]
    fn duplicate_receipt_canonical_must_match_selected_record() {
        let found = row("c1", "c2");
        let input =
            dup_change_input_for(&found, "duplicate", Some("c1"), "Same customer record")
                .unwrap();
        let intent = DupChangeIntent {
            input,
            key: "k".to_owned(),
        };
        let wrong = DupReceipt {
            id: found.id.clone(),
            status: "duplicate".to_owned(),
            version: 2,
            canonical_customer_id: Some("c2".to_owned()),
            merged_customer_id: None,
        };
        assert_eq!(
            dup_change_view_for(&found, Some(&intent), Some(&Ok(Some(wrong)))),
            DupChangeView::Failed(bad_receipt())
        );
        let absent = DupReceipt {
            canonical_customer_id: None,
            ..DupReceipt {
                id: found.id.clone(),
                status: "duplicate".to_owned(),
                version: 2,
                canonical_customer_id: None,
                merged_customer_id: None,
            }
        };
        assert_eq!(
            dup_change_view_for(&found, Some(&intent), Some(&Ok(Some(absent.clone())))),
            DupChangeView::Recorded(absent)
        );
    }

    #[test]
    fn distinct_receipt_with_merged_customer_is_rejected() {
        let found = row("c1", "c2");
        let input = dup_change_input_for(&found, "distinct", None, "Different companies")
            .unwrap();
        let intent = DupChangeIntent {
            input,
            key: "k".to_owned(),
        };
        let receipt = DupReceipt {
            id: found.id.clone(),
            status: "distinct".to_owned(),
            version: 2,
            canonical_customer_id: None,
            merged_customer_id: Some("c2".to_owned()),
        };
        assert_eq!(
            dup_change_view_for(&found, Some(&intent), Some(&Ok(Some(receipt)))),
            DupChangeView::Failed(bad_receipt())
        );
    }

    #[test]
    fn stale_intent_error_stays_visible_after_row_moves_on() {
        let found = row("c1", "c2");
        let input = dup_change_input_for(&found, "distinct", None, "Different companies")
            .unwrap();
        let intent = DupChangeIntent {
            input,
            key: "k".to_owned(),
        };
        let mut moved = found.clone();
        moved.version = 2;
        let error = CustomerError::Conflict("changed".to_owned());
        assert_eq!(
            dup_change_view_for(
                &moved,
                Some(&intent),
                Some(&Err(error.clone()))
            ),
            DupChangeView::Failed(error)
        );
        assert_eq!(
            dup_change_view_for(&moved, Some(&intent), None),
            DupChangeView::Hidden
        );
    }

    #[test]
    fn receipt_shape_requires_merged_pair_only_for_merged_status() {
        let merged_incomplete = serde_json::json!({
            "id": "rev-1", "status": "merged", "version": 4,
            "canonicalCustomerId": "c1"
        });
        assert!(dup_receipt_of(&merged_incomplete).is_err());
        let merged_pair = serde_json::json!({
            "id": "rev-1", "status": "merged", "version": 4,
            "canonicalCustomerId": "c1", "mergedCustomerId": "c2"
        });
        assert!(dup_receipt_of(&merged_pair).is_ok());
        let duplicate_pair = serde_json::json!({
            "id": "rev-1", "status": "duplicate", "version": 4,
            "canonicalCustomerId": "c1", "mergedCustomerId": "c2"
        });
        assert!(dup_receipt_of(&duplicate_pair).is_err());
    }

    #[test]
    fn side_name_falls_back_to_unknown_customer_id() {
        let found = row("c1", "c2");
        assert_eq!(side_name(&found, "c1"), "Name c1 · CODE-c1");
        assert_eq!(side_name(&found, "c2"), "Name c2 · CODE-c2");
        assert_eq!(side_name(&found, "c9"), "c9");
    }
}
