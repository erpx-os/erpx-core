use std::sync::Arc;

use dioxus::prelude::*;
use serde_json::Value;

use crate::intent_keys::{entropy_error, mint_key, org_changed, scoped_stamp};
use crate::port::{CustomerError, CustomerPort, stale_org_error};
use crate::view_state::{View, error_line, fail_block, retryable, view};

pub const ID_ACTIONS: [&str; 3] = ["apply", "reject", "resubmit"];
const ID_STATUSES: [&str; 3] = ["pending", "rejected", "applied"];
const ID_CONSENTS: [&str; 3] = ["unknown", "granted", "revoked"];
const MAX_SAFE: i64 = 9_007_199_254_740_991;
const MAX_ROWS: usize = 200;
const MAX_CUSTOMERS: usize = 500;
const MAX_HISTORY: usize = 500;
const MAX_TEXT: usize = 2_000;
const MAX_NAME: usize = 200;
const MAX_TAX: usize = 100;
const MAX_PHONE: usize = 50;
const MAX_EMAIL: usize = 320;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdAddress {
    pub line1: String,
    pub line2: Option<String>,
    pub city: String,
    pub region: Option<String>,
    pub postal_code: String,
    pub country_code: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdSnapshot {
    pub name: String,
    pub tax_registration: Option<String>,
    pub phone: Option<String>,
    pub address: Option<IdAddress>,
    pub notification_email: Option<String>,
    pub notification_consent: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdCustomer {
    pub id: String,
    pub name: String,
    pub code: String,
    pub tax_registration: Option<String>,
    pub phone: Option<String>,
    pub address: Option<IdAddress>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdRow {
    pub id: String,
    pub company_id: String,
    pub customer_id: String,
    pub customer_name: String,
    pub customer_code: String,
    pub current_customer_version: i64,
    pub expected_customer_version: i64,
    pub previous: IdSnapshot,
    pub proposed: IdSnapshot,
    pub status: String,
    pub evidence: String,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub actor_eligible: bool,
    pub can_review: bool,
    pub can_resubmit: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdEvent {
    pub id: String,
    pub change_id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub customer_version: i64,
    pub previous: IdSnapshot,
    pub proposed: IdSnapshot,
    pub created_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdWorkspace {
    pub rows: Vec<IdRow>,
    pub customers: Vec<IdCustomer>,
    pub can_create: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdDetail {
    pub row: IdRow,
    pub history: Vec<IdEvent>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdReceipt {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdRequestInput {
    pub customer_id: String,
    pub expected_customer_version: i64,
    pub proposed: IdSnapshot,
    pub evidence: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdChangeInput {
    pub id: String,
    pub expected_version: i64,
    pub action: String,
    pub expected_customer_version: Option<i64>,
    pub proposed: Option<IdSnapshot>,
    pub reason: String,
}

pub fn id_allowed_actions(row: &IdRow) -> Vec<&'static str> {
    let mut out = Vec::new();
    if row.actor_eligible && row.can_review && row.status == "pending" {
        out.push("apply");
        out.push("reject");
    }
    if row.actor_eligible && row.can_resubmit && row.status == "rejected" {
        out.push("resubmit");
    }
    out
}

pub fn id_shows_changed_fields(row: &IdRow) -> bool {
    row.can_review || row.can_resubmit || row.actor_eligible
}

pub fn id_action_status(action: &str) -> Option<&'static str> {
    match action {
        "apply" => Some("applied"),
        "reject" => Some("rejected"),
        "resubmit" => Some("pending"),
        _ => None,
    }
}

pub fn id_action_label(action: &str) -> &'static str {
    match action {
        "apply" => "Apply identity change",
        "reject" => "Reject identity change",
        "resubmit" => "Resubmit identity change",
        _ => "Decision",
    }
}

pub(crate) fn bad_id() -> CustomerError {
    CustomerError::Unavailable("invalid customer identity review".into())
}

pub(crate) fn bad_receipt_id() -> CustomerError {
    CustomerError::Unavailable("invalid customer identity result".into())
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

pub fn id_evidence_error(evidence: &str) -> Option<String> {
    (reason_text(evidence).is_none())
        .then(|| "Record evidence between 3 and 2000 characters.".to_owned())
}

pub fn id_reason_error(reason: &str) -> Option<String> {
    (reason_text(reason).is_none())
        .then(|| "Record a reason between 3 and 2000 characters.".to_owned())
}

fn invalid(message: &str) -> CustomerError {
    CustomerError::Invalid(message.to_owned())
}

fn opt_trimmed(value: &Option<String>, max: usize, message: &str) -> Result<Option<String>, CustomerError> {
    match value {
        None => Ok(None),
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.chars().count() > max || trimmed.chars().any(char::is_control) {
                return Err(invalid(message));
            }
            Ok(if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_owned())
            })
        }
    }
}

fn email_ok(value: &str) -> bool {
    let Some((local, domain)) = value.split_once('@') else {
        return false;
    };
    !local.is_empty()
        && !domain.is_empty()
        && !domain.contains('@')
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && value.chars().count() <= MAX_EMAIL
        && !value.chars().any(char::is_whitespace)
        && !value.chars().any(char::is_control)
}

fn validate_address(address: &IdAddress) -> Result<IdAddress, CustomerError> {
    let line1 = address.line1.trim();
    if !bounded_text(line1, 1, 200) {
        return Err(invalid("Record an address line between 1 and 200 characters."));
    }
    let line2 = opt_trimmed(&address.line2, 200, "Record an address line of at most 200 characters.")?;
    let city = address.city.trim();
    if !bounded_text(city, 1, 100) {
        return Err(invalid("Record a city between 1 and 100 characters."));
    }
    let region = opt_trimmed(&address.region, 100, "Record a region of at most 100 characters.")?;
    let postal = address.postal_code.trim();
    if !bounded_text(postal, 1, 30) {
        return Err(invalid("Record a postal code between 1 and 30 characters."));
    }
    let country = address.country_code.trim().to_ascii_uppercase();
    if country.chars().count() != 2 || !country.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err(invalid("Record a two-letter country code."));
    }
    Ok(IdAddress {
        line1: line1.to_owned(),
        line2,
        city: city.to_owned(),
        region,
        postal_code: postal.to_owned(),
        country_code: country,
    })
}

pub fn validate_snapshot(snapshot: &IdSnapshot) -> Result<IdSnapshot, CustomerError> {
    let name = snapshot.name.trim();
    if !bounded_text(name, 1, MAX_NAME) {
        return Err(invalid("Record a customer name between 1 and 200 characters."));
    }
    let tax = opt_trimmed(
        &snapshot.tax_registration,
        MAX_TAX,
        "Record a tax registration of at most 100 characters.",
    )?;
    let phone = opt_trimmed(&snapshot.phone, MAX_PHONE, "Record a phone number of at most 50 characters.")?;
    let address = match &snapshot.address {
        None => None,
        Some(address) => Some(validate_address(address)?),
    };
    let email = match &snapshot.notification_email {
        None => None,
        Some(raw) => {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else if email_ok(trimmed) {
                Some(trimmed.to_owned())
            } else {
                return Err(invalid("Record a valid notification email, or leave it blank."));
            }
        }
    };
    let consent = snapshot.notification_consent.trim();
    if !ID_CONSENTS.contains(&consent) {
        return Err(invalid("Choose a notification consent."));
    }
    Ok(IdSnapshot {
        name: name.to_owned(),
        tax_registration: tax,
        phone,
        address,
        notification_email: email,
        notification_consent: consent.to_owned(),
    })
}

pub fn id_snapshot_error(snapshot: &IdSnapshot) -> Option<String> {
    match validate_snapshot(snapshot) {
        Ok(_) => None,
        Err(CustomerError::Invalid(message)) => Some(message),
        Err(_) => Some("Review the proposed identity.".to_owned()),
    }
}

fn snapshot_json(snapshot: &IdSnapshot) -> Value {
    let address = snapshot.address.as_ref().map(|address| {
        serde_json::json!({
            "line1": address.line1,
            "line2": address.line2,
            "city": address.city,
            "region": address.region,
            "postalCode": address.postal_code,
            "countryCode": address.country_code,
        })
    });
    serde_json::json!({
        "name": snapshot.name,
        "taxRegistration": snapshot.tax_registration,
        "phone": snapshot.phone,
        "address": address,
        "notificationEmail": snapshot.notification_email,
        "notificationConsent": snapshot.notification_consent,
    })
}

pub fn id_request_body(input: &IdRequestInput) -> Result<String, CustomerError> {
    if !valid_id(&input.customer_id) {
        return Err(invalid("Choose a customer for the identity change."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_customer_version) {
        return Err(invalid("Refresh the customer record before requesting a change."));
    }
    let proposed = validate_snapshot(&input.proposed)?;
    let evidence = reason_text(&input.evidence)
        .ok_or_else(|| invalid("Record evidence between 3 and 2000 characters."))?;
    Ok(serde_json::json!({
        "customerId": input.customer_id,
        "expectedCustomerVersion": input.expected_customer_version,
        "proposed": snapshot_json(&proposed),
        "evidence": evidence,
    })
    .to_string())
}

pub fn id_change_input_for(
    row: &IdRow,
    action: &str,
    reason: &str,
    proposed: Option<&IdSnapshot>,
) -> Result<IdChangeInput, CustomerError> {
    if !id_allowed_actions(row).contains(&action) {
        return Err(invalid("Refresh the identity review before recording a decision."));
    }
    if row.version < 1 || row.version > MAX_SAFE {
        return Err(invalid("Refresh the identity review before recording a decision."));
    }
    let reason = reason_text(reason)
        .ok_or_else(|| invalid("Record a reason between 3 and 2000 characters."))?;
    if action == "resubmit" {
        if !(1..=MAX_SAFE).contains(&row.current_customer_version) {
            return Err(invalid("Refresh the identity review before recording a decision."));
        }
        let proposed = proposed.ok_or_else(|| invalid("Review the proposed identity."))?;
        let proposed = validate_snapshot(proposed)?;
        return Ok(IdChangeInput {
            id: row.id.clone(),
            expected_version: row.version,
            action: action.to_owned(),
            expected_customer_version: Some(row.current_customer_version),
            proposed: Some(proposed),
            reason,
        });
    }
    Ok(IdChangeInput {
        id: row.id.clone(),
        expected_version: row.version,
        action: action.to_owned(),
        expected_customer_version: None,
        proposed: None,
        reason,
    })
}

pub fn id_change_body(input: &IdChangeInput) -> Result<String, CustomerError> {
    if !valid_id(&input.id) {
        return Err(invalid("Choose an available identity review."));
    }
    if !(1..=MAX_SAFE).contains(&input.expected_version) {
        return Err(invalid("Refresh the identity review before recording a decision."));
    }
    if !ID_ACTIONS.contains(&input.action.as_str()) {
        return Err(invalid("Choose an available identity decision."));
    }
    let reason = reason_text(&input.reason)
        .ok_or_else(|| invalid("Record a reason between 3 and 2000 characters."))?;
    let mut body = serde_json::json!({
        "id": input.id,
        "action": input.action,
        "expectedVersion": input.expected_version,
        "reason": reason,
    });
    if input.action == "resubmit" {
        let expected = input.expected_customer_version.filter(|value| (1..=MAX_SAFE).contains(value))
            .ok_or_else(|| invalid("Refresh the identity review before recording a decision."))?;
        let proposed = input.proposed.as_ref().ok_or_else(|| invalid("Review the proposed identity."))?;
        let proposed = validate_snapshot(proposed)?;
        body["expectedCustomerVersion"] = serde_json::json!(expected);
        body["proposed"] = snapshot_json(&proposed);
    }
    Ok(body.to_string())
}

pub fn id_request_key() -> Option<String> {
    mint_key("idreq")
}

pub fn id_change_key() -> Option<String> {
    mint_key("idchg")
}

pub fn id_changed_fields(previous: &IdSnapshot, proposed: &IdSnapshot) -> Vec<&'static str> {
    let mut out = Vec::new();
    if previous.name != proposed.name {
        out.push("Name");
    }
    if previous.tax_registration != proposed.tax_registration {
        out.push("Tax registration");
    }
    if previous.phone != proposed.phone {
        out.push("Phone");
    }
    if previous.address != proposed.address {
        out.push("Address");
    }
    if previous.notification_email != proposed.notification_email {
        out.push("Notification email");
    }
    if previous.notification_consent != proposed.notification_consent {
        out.push("Notification consent");
    }
    out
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
        Some(Value::Null) | None => Some(None),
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

fn opt_ok(value: &Option<String>, max: usize) -> bool {
    value.as_deref().is_none_or(|text| bounded_text(text, 0, max))
}

fn address_of(value: &Value) -> Option<IdAddress> {
    let address = IdAddress {
        line1: text_req(value, "line1")?,
        line2: opt_text(value, "line2")?,
        city: text_req(value, "city")?,
        region: opt_text(value, "region")?,
        postal_code: text_req(value, "postalCode")?,
        country_code: text_req(value, "countryCode")?,
    };
    let country_ok = address.country_code.chars().count() == 2
        && address.country_code.bytes().all(|byte| byte.is_ascii_alphabetic());
    (bounded_text(&address.line1, 1, 200)
        && opt_ok(&address.line2, 200)
        && bounded_text(&address.city, 1, 100)
        && opt_ok(&address.region, 100)
        && bounded_text(&address.postal_code, 1, 30)
        && country_ok)
        .then_some(address)
}

fn snapshot_of(value: &Value) -> Option<IdSnapshot> {
    if !value.is_object() {
        return None;
    }
    let consent = match value.get("notificationConsent") {
        Some(Value::String(text)) if ID_CONSENTS.contains(&text.as_str()) => text.clone(),
        _ => return None,
    };
    let address = match value.get("address") {
        Some(Value::Null) | None => None,
        Some(Value::Object(object)) if object.is_empty() => None,
        Some(raw) => Some(address_of(raw)?),
    };
    let snapshot = IdSnapshot {
        name: text_req(value, "name")?,
        tax_registration: opt_text(value, "taxRegistration")?,
        phone: opt_text(value, "phone")?,
        address,
        notification_email: opt_text(value, "notificationEmail")?,
        notification_consent: consent,
    };
    let email_ok = snapshot
        .notification_email
        .as_deref()
        .is_none_or(email_ok);
    (bounded_text(&snapshot.name, 1, MAX_NAME)
        && opt_ok(&snapshot.tax_registration, MAX_TAX)
        && opt_ok(&snapshot.phone, MAX_PHONE)
        && email_ok)
        .then_some(snapshot)
}

fn row_of(row: &Value) -> Option<IdRow> {
    let parsed = IdRow {
        id: text_req(row, "id")?,
        company_id: text_req(row, "company_id")?,
        customer_id: text_req(row, "customer_id")?,
        customer_name: text_req(row, "customer_name")?,
        customer_code: text_req(row, "customer_code")?,
        current_customer_version: int_req(row, "current_customer_version")?,
        expected_customer_version: int_req(row, "expected_customer_version")?,
        previous: snapshot_of(row.get("previous_json")?)?,
        proposed: snapshot_of(row.get("proposed_json")?)?,
        status: text_req(row, "status")?,
        evidence: text_req(row, "evidence")?,
        created_by: text_req(row, "created_by")?,
        reviewed_by: opt_id(row, "reviewed_by")?,
        version: int_req(row, "version")?,
        created_at: int_req(row, "created_at")?,
        updated_at: int_req(row, "updated_at")?,
        actor_eligible: bool_req(row, "actor_eligible")?,
        can_review: bool_req(row, "canReview")?,
        can_resubmit: bool_req(row, "canResubmit")?,
    };
    if !valid_id(&parsed.id)
        || !valid_id(&parsed.company_id)
        || !valid_id(&parsed.customer_id)
        || !name_ok(&parsed.customer_name)
        || !code_ok(&parsed.customer_code)
        || !(1..=MAX_SAFE).contains(&parsed.current_customer_version)
        || !(1..=MAX_SAFE).contains(&parsed.expected_customer_version)
        || !ID_STATUSES.contains(&parsed.status.as_str())
        || !bounded_text(&parsed.evidence, 3, MAX_TEXT)
        || !valid_id(&parsed.created_by)
        || !(1..=MAX_SAFE).contains(&parsed.version)
        || !(0..=MAX_SAFE).contains(&parsed.created_at)
        || !(0..=MAX_SAFE).contains(&parsed.updated_at)
        || (parsed.can_review && parsed.status != "pending")
        || (parsed.can_resubmit && parsed.status != "rejected")
        || (parsed.can_review && !parsed.actor_eligible)
        || (parsed.can_resubmit && !parsed.actor_eligible)
    {
        return None;
    }
    Some(parsed)
}

fn customer_of(row: &Value) -> Option<IdCustomer> {
    let address = match row.get("address_json") {
        Some(Value::Null) | None => None,
        Some(Value::Object(object)) if object.is_empty() => None,
        Some(raw) => Some(address_of(raw)?),
    };
    let customer = IdCustomer {
        id: text_req(row, "id")?,
        name: text_req(row, "name")?,
        code: text_req(row, "code")?,
        tax_registration: opt_text(row, "tax_registration")?,
        phone: opt_text(row, "phone")?,
        address,
        version: int_req(row, "version")?,
    };
    (valid_id(&customer.id)
        && name_ok(&customer.name)
        && code_ok(&customer.code)
        && opt_ok(&customer.tax_registration, MAX_TAX)
        && opt_ok(&customer.phone, MAX_PHONE)
        && customer.version >= 1
        && customer.version <= MAX_SAFE)
        .then_some(customer)
}

fn event_of(row: &Value) -> Option<IdEvent> {
    let event = IdEvent {
        id: text_req(row, "id")?,
        change_id: text_req(row, "change_id")?,
        version: int_req(row, "version")?,
        action: text_req(row, "action")?,
        actor_id: text_req(row, "actor_id")?,
        reason: text_req(row, "reason")?,
        customer_version: int_req(row, "customer_version")?,
        previous: snapshot_of(row.get("previous_json")?)?,
        proposed: snapshot_of(row.get("proposed_json")?)?,
        created_at: int_req(row, "created_at")?,
    };
    (valid_id(&event.id)
        && valid_id(&event.change_id)
        && (1..=1_000_000).contains(&event.version)
        && bounded_text(&event.action, 1, 40)
        && event.action.trim() == event.action
        && valid_id(&event.actor_id)
        && bounded_text(&event.reason, 3, MAX_TEXT)
        && event.customer_version >= 1
        && event.customer_version <= MAX_SAFE
        && (0..=MAX_SAFE).contains(&event.created_at))
        .then_some(event)
}

pub(crate) fn id_workspace_of(data: &Value) -> Result<IdWorkspace, CustomerError> {
    let row_rows = data
        .get("rows")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= MAX_ROWS)
        .ok_or_else(bad_id)?;
    let mut rows = Vec::new();
    for row in row_rows {
        let parsed = row_of(row).ok_or_else(bad_id)?;
        if rows.iter().any(|seen: &IdRow| seen.id == parsed.id) {
            return Err(bad_id());
        }
        rows.push(parsed);
    }
    let customer_rows = data
        .get("customers")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= MAX_CUSTOMERS)
        .ok_or_else(bad_id)?;
    let mut customers = Vec::new();
    for row in customer_rows {
        let parsed = customer_of(row).ok_or_else(bad_id)?;
        if customers.iter().any(|seen: &IdCustomer| seen.id == parsed.id) {
            return Err(bad_id());
        }
        customers.push(parsed);
    }
    let can_create = bool_req(data, "canCreate").ok_or_else(bad_id)?;
    Ok(IdWorkspace {
        rows,
        customers,
        can_create,
    })
}

pub(crate) fn id_detail_of(data: &Value, change_id: &str) -> Result<IdDetail, CustomerError> {
    let row = data
        .get("row")
        .and_then(row_of)
        .filter(|parsed| parsed.id == change_id)
        .ok_or_else(bad_id)?;
    let history_rows = data
        .get("history")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() <= MAX_HISTORY)
        .ok_or_else(bad_id)?;
    let mut history = Vec::new();
    let mut previous = 0i64;
    for entry in history_rows {
        let parsed = event_of(entry).ok_or_else(bad_id)?;
        if parsed.change_id != change_id
            || parsed.version <= previous
            || history.iter().any(|seen: &IdEvent| seen.id == parsed.id)
        {
            return Err(bad_id());
        }
        previous = parsed.version;
        history.push(parsed);
    }
    Ok(IdDetail { row, history })
}

pub(crate) fn id_receipt_of(data: &Value) -> Result<IdReceipt, CustomerError> {
    let object = data.as_object().ok_or_else(bad_receipt_id)?;
    if object
        .keys()
        .any(|key| !["id", "status", "version"].contains(&key.as_str()))
    {
        return Err(bad_receipt_id());
    }
    let receipt = IdReceipt {
        id: text_req(data, "id").ok_or_else(bad_receipt_id)?,
        status: text_req(data, "status").ok_or_else(bad_receipt_id)?,
        version: int_req(data, "version").ok_or_else(bad_receipt_id)?,
    };
    if !valid_id(&receipt.id)
        || !ID_STATUSES.contains(&receipt.status.as_str())
        || !(1..=MAX_SAFE).contains(&receipt.version)
    {
        return Err(bad_receipt_id());
    }
    Ok(receipt)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdRequestIntent {
    pub input: IdRequestInput,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdRequestView {
    Hidden,
    Ready,
    Sending,
    Recorded(IdReceipt),
    Failed(CustomerError),
}

pub fn id_request_view_for(
    can_create: bool,
    intent: Option<&IdRequestIntent>,
    result: Option<&Result<Option<IdReceipt>, CustomerError>>,
) -> IdRequestView {
    if let Some(intent) = intent {
        return match result {
            None => IdRequestView::Sending,
            Some(Ok(Some(outcome))) => {
                if outcome.status == "pending"
                    && outcome.version == 1
                    && outcome.id == format!("customer-identity-{}", intent.key)
                {
                    IdRequestView::Recorded(outcome.clone())
                } else {
                    IdRequestView::Failed(bad_receipt_id())
                }
            }
            Some(Ok(None)) => IdRequestView::Sending,
            Some(Err(error)) => IdRequestView::Failed(error.clone()),
        };
    }
    if can_create {
        IdRequestView::Ready
    } else {
        IdRequestView::Hidden
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdChangeIntent {
    pub input: IdChangeInput,
    pub key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdChangeView {
    Hidden,
    Ready,
    Sending,
    Recorded(IdReceipt),
    Failed(CustomerError),
}

pub fn id_change_view_for(
    row: &IdRow,
    intent: Option<&IdChangeIntent>,
    result: Option<&Result<Option<IdReceipt>, CustomerError>>,
) -> IdChangeView {
    if let Some(intent) = intent {
        if intent.input.id == row.id
            && intent.input.expected_version == row.version
            && id_allowed_actions(row).contains(&intent.input.action.as_str())
        {
            return match result {
                None => IdChangeView::Sending,
                Some(Ok(Some(outcome))) => {
                    let status_ok = id_action_status(&intent.input.action)
                        == Some(outcome.status.as_str());
                    if outcome.id == row.id
                        && status_ok
                        && outcome.version == row.version + 1
                    {
                        IdChangeView::Recorded(outcome.clone())
                    } else {
                        IdChangeView::Failed(bad_receipt_id())
                    }
                }
                Some(Ok(None)) => IdChangeView::Sending,
                Some(Err(error)) => IdChangeView::Failed(error.clone()),
            };
        }
        return IdChangeView::Hidden;
    }
    if id_allowed_actions(row).is_empty() {
        IdChangeView::Hidden
    } else {
        IdChangeView::Ready
    }
}

fn snapshot_from_fields(
    name: &str,
    tax: &str,
    phone: &str,
    email: &str,
    consent: &str,
    line1: &str,
    line2: &str,
    city: &str,
    region: &str,
    postal: &str,
    country: &str,
) -> IdSnapshot {
    let opt = |value: &str| {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_owned())
        }
    };
    let address = if [line1, line2, city, region, postal, country]
        .iter()
        .all(|value| value.trim().is_empty())
    {
        None
    } else {
        Some(IdAddress {
            line1: line1.trim().to_owned(),
            line2: opt(line2),
            city: city.trim().to_owned(),
            region: opt(region),
            postal_code: postal.trim().to_owned(),
            country_code: country.trim().to_owned(),
        })
    };
    IdSnapshot {
        name: name.trim().to_owned(),
        tax_registration: opt(tax),
        phone: opt(phone),
        address,
        notification_email: opt(email),
        notification_consent: if consent.trim().is_empty() {
            "unknown".to_owned()
        } else {
            consent.trim().to_owned()
        },
    }
}

fn address_field_values(address: &Option<IdAddress>) -> [String; 6] {
    match address {
        Some(address) => [
            address.line1.clone(),
            address.line2.clone().unwrap_or_default(),
            address.city.clone(),
            address.region.clone().unwrap_or_default(),
            address.postal_code.clone(),
            address.country_code.clone(),
        ],
        None => Default::default(),
    }
}

fn fallback(value: &str, candidate: &str) -> String {
    if value.is_empty() {
        candidate.to_owned()
    } else {
        value.to_owned()
    }
}

fn shown(value: &Option<String>) -> String {
    value.clone().filter(|text| !text.is_empty()).unwrap_or_else(|| "Not recorded".to_owned())
}

fn address_line(address: &Option<IdAddress>) -> String {
    match address {
        None => "Not recorded".to_owned(),
        Some(address) => {
            let mut parts = vec![address.line1.clone(), address.city.clone(), address.postal_code.clone(), address.country_code.clone()];
            if let Some(line2) = &address.line2 {
                parts.push(line2.clone());
            }
            if let Some(region) = &address.region {
                parts.push(region.clone());
            }
            parts.join(", ")
        }
    }
}

fn snapshot_fields(
    values: &[String; 11],
    handlers: &[Callback<String>; 11],
    disabled: bool,
) -> Element {
    let text_field = |index: usize, label: &'static str, placeholder: &'static str| {
        let handler = handlers[index].clone();
        rsx! {
            label { class: "cus-support-label", "{label}" }
            input {
                class: "cus-input",
                type: "text",
                value: "{values[index]}",
                placeholder: "{placeholder}",
                disabled,
                oninput: move |event| handler.call(event.value()),
            }
        }
    };
    let consent = handlers[4].clone();
    rsx! {
        {text_field(0, "Customer name", "Proposed customer name")}
        {text_field(1, "Tax registration", "Tax registration (optional)")}
        {text_field(2, "Phone", "Phone (optional)")}
        {text_field(3, "Notification email", "Notification email (optional)")}
        label { class: "cus-support-label", "Notification consent" }
        select {
            class: "cus-input",
            disabled,
            onchange: move |event| consent.call(event.value()),
            for choice in ID_CONSENTS {
                option {
                    key: "{choice}",
                    value: "{choice}",
                    selected: values[4] == choice,
                    "{choice}"
                }
            }
        }
        label { class: "cus-support-label", "Address (optional)" }
        {text_field(5, "Address line 1", "Address line 1")}
        {text_field(6, "Address line 2", "Address line 2 (optional)")}
        {text_field(7, "City", "City")}
        {text_field(8, "Region", "Region (optional)")}
        {text_field(9, "Postal code", "Postal code")}
        {text_field(10, "Country code", "Two-letter country code")}
    }
}

fn customer_options(
    customers: &[IdCustomer],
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

fn fill_from_customer(
    customer: &IdCustomer,
    setters: &[Callback<String>; 11],
) {
    let address = address_field_values(&customer.address);
    let values = [
        customer.name.clone(),
        customer.tax_registration.clone().unwrap_or_default(),
        customer.phone.clone().unwrap_or_default(),
        String::new(),
        "unknown".to_owned(),
        address[0].clone(),
        address[1].clone(),
        address[2].clone(),
        address[3].clone(),
        address[4].clone(),
        address[5].clone(),
    ];
    for (handler, value) in setters.iter().zip(values.iter()) {
        handler.call(value.clone());
    }
}

fn local_request_state(
    can_create: bool,
    intent: Option<&IdRequestIntent>,
    local: Option<&CustomerError>,
    result: Option<&Result<Option<IdReceipt>, CustomerError>>,
) -> IdRequestView {
    if intent.is_none() {
        if let Some(error) = local {
            return IdRequestView::Failed(error.clone());
        }
    }
    id_request_view_for(can_create, intent, result)
}

fn local_change_state(
    row: &IdRow,
    intent: Option<&IdChangeIntent>,
    local: Option<&CustomerError>,
    result: Option<&Result<Option<IdReceipt>, CustomerError>>,
) -> IdChangeView {
    if intent.is_none() {
        if let Some(error) = local {
            if !id_allowed_actions(row).is_empty() {
                return IdChangeView::Failed(error.clone());
            }
        }
    }
    id_change_view_for(row, intent, result)
}

fn fresh_scoped<'a, T>(
    seen_port: &Arc<dyn CustomerPort>,
    seen_stamp: &str,
    current: &Arc<dyn CustomerPort>,
    value: &'a T,
) -> Option<&'a T> {
    if Arc::ptr_eq(seen_port, current) && seen_stamp == scoped_stamp(current) {
        Some(value)
    } else {
        None
    }
}

#[allow(non_snake_case)]
pub fn IdentityReview(
    port: Arc<dyn CustomerPort>,
    change_id: String,
    on_refresh: Callback<()>,
) -> Element {
    let scope = use_signal(|| (port.clone(), scoped_stamp(&port), change_id.clone()));
    let load = use_resource(move || async move {
        let (p, stamp, want) = scope.read().clone();
        let org = p.active_organization();
        let outcome = p.get_identity(&want).await;
        let outcome = if stamp != scoped_stamp(&p) || org_changed(&org, &p.active_organization()) {
            Err(stale_org_error())
        } else {
            outcome
        };
        (p, stamp, want, outcome)
    });
    let mut change_intent = use_signal(|| None::<IdChangeIntent>);
    let mut change_local = use_signal(|| None::<CustomerError>);
    let mut ch_action = use_signal(String::new);
    let mut ch_reason = use_signal(String::new);
    let ch_fields = [
        use_signal(String::new),
        use_signal(String::new),
        use_signal(String::new),
        use_signal(String::new),
        use_signal(String::new),
        use_signal(String::new),
        use_signal(String::new),
        use_signal(String::new),
        use_signal(String::new),
        use_signal(String::new),
        use_signal(String::new),
    ];
    let change_submit = use_resource(move || async move {
        let (p, stamp, want) = scope.read().clone();
        let outcome = match change_intent.read().clone() {
            Some(intent) => {
                let org = p.active_organization();
                let outcome = p.change_identity(&intent.input, &intent.key).await.map(Some);
                if stamp != scoped_stamp(&p) || org_changed(&org, &p.active_organization()) {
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
        let current_stamp = scoped_stamp(&port);
        let seen_scope = scope.read().clone();
        if !Arc::ptr_eq(&seen_scope.0, &port)
            || seen_scope.1 != current_stamp
            || seen_scope.2 != change_id
        {
            let mut next_scope = scope;
            *next_scope.write() = (port.clone(), current_stamp, change_id.clone());
            let mut next_intent = change_intent;
            next_intent.set(None);
            let mut next_local = change_local;
            next_local.set(None);
            let mut next_action = ch_action;
            next_action.set(String::new());
            let mut next_reason = ch_reason;
            next_reason.set(String::new());
            for mut field in ch_fields {
                field.set(String::new());
            }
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
        .and_then(|(seen_port, seen_stamp, seen_want, outcome)| {
            if seen_want != &change_id {
                None
            } else {
                fresh_scoped(seen_port, seen_stamp, &port, outcome)
            }
        });
    let fresh_change = (*got_change)
        .as_ref()
        .and_then(|(seen_port, seen_stamp, seen_want, outcome)| {
            if seen_want != &change_id {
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
    match view(fresh_load) {
        View::Wait => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", "Loading identity review…" }
            }
        },
        View::Fail(error) => rsx! {
            div { class: "cus-ack",
                { fail_block(error, retry_load) }
            }
        },
        View::Ready(None) => rsx! {
            div { class: "cus-ack",
                p { class: "cus-muted", "That identity review was not found." }
            }
        },
        View::Ready(Some(detail)) => {
            let detail = detail.clone();
            let row = detail.row.clone();
            let allowed = id_allowed_actions(&row);
            let picked_action = ch_action.read().clone();
            let action_now = if allowed.contains(&picked_action.as_str()) {
                picked_action.clone()
            } else {
                allowed.first().copied().unwrap_or_default().to_owned()
            };
            let reason_now = ch_reason.read().clone();
            let proposed_values = address_field_values(&row.proposed.address);
            let fallbacks = [
                row.proposed.name.clone(),
                row.proposed.tax_registration.clone().unwrap_or_default(),
                row.proposed.phone.clone().unwrap_or_default(),
                row.proposed.notification_email.clone().unwrap_or_default(),
                row.proposed.notification_consent.clone(),
                proposed_values[0].clone(),
                proposed_values[1].clone(),
                proposed_values[2].clone(),
                proposed_values[3].clone(),
                proposed_values[4].clone(),
                proposed_values[5].clone(),
            ];
            let mut effective = [String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new()];
            for (index, slot) in effective.iter_mut().enumerate() {
                *slot = fallback(&ch_fields[index].read(), &fallbacks[index]);
            }
            let proposed_now = snapshot_from_fields(
                &effective[0], &effective[1], &effective[2], &effective[3], &effective[4],
                &effective[5], &effective[6], &effective[7], &effective[8], &effective[9], &effective[10],
            );
            let state = local_change_state(
                &row,
                change_intent.read().as_ref(),
                change_local.read().as_ref(),
                fresh_change,
            );
            let submit_ok = id_change_input_for(
                &row,
                &action_now,
                &reason_now,
                Some(&proposed_now),
            )
            .is_ok();
            let changed = id_changed_fields(&row.previous, &row.proposed);
            let history_now = detail.history.clone();
            let row_now = row.clone();
            let mut handlers: [Callback<String>; 11] = [
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
            ];
            for (index, slot) in handlers.iter_mut().enumerate() {
                let fields = ch_fields;
                *slot = Callback::new(move |text: String| {
                    let mut signal = fields[index];
                    signal.set(text);
                    change_local.set(None);
                });
            }
            let on_action = Callback::new(move |text: String| {
                ch_action.set(text);
                change_local.set(None);
            });
            let on_text = Callback::new(move |text: String| {
                ch_reason.set(text);
                change_local.set(None);
            });
            let on_submit = Callback::new(move |_: ()| {
                let action = ch_action.read().clone();
                let allowed_now = id_allowed_actions(&row_now);
                let action = if allowed_now.contains(&action.as_str()) {
                    action
                } else {
                    allowed_now.first().copied().unwrap_or_default().to_owned()
                };
                let proposed_values = address_field_values(&row_now.proposed.address);
                let fallbacks = [
                    row_now.proposed.name.clone(),
                    row_now.proposed.tax_registration.clone().unwrap_or_default(),
                    row_now.proposed.phone.clone().unwrap_or_default(),
                    row_now.proposed.notification_email.clone().unwrap_or_default(),
                    row_now.proposed.notification_consent.clone(),
                    proposed_values[0].clone(),
                    proposed_values[1].clone(),
                    proposed_values[2].clone(),
                    proposed_values[3].clone(),
                    proposed_values[4].clone(),
                    proposed_values[5].clone(),
                ];
                let mut effective = [String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new()];
                for (index, slot) in effective.iter_mut().enumerate() {
                    *slot = fallback(&ch_fields[index].read(), &fallbacks[index]);
                }
                let proposed = snapshot_from_fields(
                    &effective[0], &effective[1], &effective[2], &effective[3], &effective[4],
                    &effective[5], &effective[6], &effective[7], &effective[8], &effective[9], &effective[10],
                );
                match id_change_input_for(&row_now, &action, &ch_reason.read(), Some(&proposed)) {
                    Err(error) => change_local.set(Some(error)),
                    Ok(input) => {
                        let key = match change_intent.read().as_ref() {
                            Some(old) if old.input == input => Some(old.key.clone()),
                            _ => id_change_key(),
                        };
                        match key {
                            Some(key) => {
                                change_local.set(None);
                                change_intent.set(Some(IdChangeIntent { input, key }));
                                let mut c = change_submit;
                                c.restart();
                            }
                            None => change_local.set(Some(entropy_error())),
                        }
                    }
                }
            });
            let hidden_text = match row.status.as_str() {
                "applied" => "This identity change is applied and complete.",
                "rejected" => "Only the requester or an approver can resubmit this identity change. Your permission is checked again when the resubmission is saved.",
                _ => "Only an eligible independent sales manager can decide this review. Your permission is checked again when the decision is saved.",
            };
            rsx! {
                div { class: "cus-ack",
                    p { class: "cus-note-meta", "{row.customer_name} · {row.customer_code}" }
                    p { class: "cus-muted", "Status {row.status} · version {row.version} · requested by {row.created_by}" }
                    p { class: "cus-note-body", "{row.evidence}" }
                    if id_shows_changed_fields(&row) {
                        if changed.is_empty() {
                            p { class: "cus-muted", "No identity fields differ in this proposal." }
                        }
                        for label in changed.iter() {
                            p { key: "{label}", class: "cus-note-meta",
                                "{label}: {shown_for(&row.previous, &row.proposed, label)}"
                            }
                        }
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
                                }
                            }
                        }
                    }
                    match &state {
                        IdChangeView::Hidden => rsx! {
                            div { class: "cus-ack",
                                p { class: "cus-muted", "{hidden_text}" }
                            }
                        },
                        IdChangeView::Ready => rsx! {
                            div { class: "cus-ack",
                                label { class: "cus-support-label", "Decision" }
                                select {
                                    class: "cus-input",
                                    onchange: move |event| on_action.call(event.value()),
                                    for choice in allowed.iter() {
                                        option {
                                            key: "{choice}",
                                            value: "{choice}",
                                            selected: action_now == *choice,
                                            "{id_action_label(choice)}"
                                        }
                                    }
                                }
                                if action_now == "resubmit" {
                                    p { class: "cus-muted", "Customer master version {row.current_customer_version} is rechecked when the resubmission is saved." }
                                    {snapshot_fields(&effective, &handlers, false)}
                                }
                                label { class: "cus-support-label", "Reason" }
                                textarea {
                                    class: "cus-input",
                                    rows: "3",
                                    value: "{reason_now}",
                                    placeholder: "Why is this decision being recorded",
                                    oninput: move |event| on_text.call(event.value()),
                                }
                                if id_reason_error(&reason_now).is_some() && !reason_now.is_empty() {
                                    p { class: "cus-error", role: "alert", "{id_reason_error(&reason_now).unwrap_or_default()}" }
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
                        IdChangeView::Sending => rsx! {
                            div { class: "cus-ack",
                                p { class: "cus-muted", role: "status", "Saving decision…" }
                                textarea {
                                    class: "cus-input",
                                    rows: "3",
                                    value: "{reason_now}",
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
                        IdChangeView::Recorded(outcome) => rsx! {
                            div { class: "cus-ack", role: "status",
                                p { class: "cus-empty-title", "Decision recorded" }
                                p { class: "cus-muted", "Review recorded {outcome.id} ({outcome.status}). Reload the reviews to see the updated record." }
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
                        IdChangeView::Failed(error) => rsx! {
                            div { class: "cus-ack",
                                textarea {
                                    class: "cus-input",
                                    rows: "3",
                                    value: "{reason_now}",
                                    disabled: true,
                                }
                                div { class: "cus-load-error",
                                    p { class: "cus-error", role: "alert", "{error_line(error)}" }
                                    div { class: "cus-ack-actions",
                                        if retryable(error) {
                                            button {
                                                class: "cus-btn cus-btn-ghost",
                                                type: "button",
                                                onclick: move |_| retry_change.call(()),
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
            }
        }
    }
}

fn identity_body(
    port: Arc<dyn CustomerPort>,
    holding_slug: Option<String>,
    only_customer: Option<String>,
) -> Element {
    let scope = use_signal(|| (port.clone(), scoped_stamp(&port)));
    let load = use_resource(move || async move {
        let (p, stamp) = scope.read().clone();
        let org = p.active_organization();
        let outcome = p.list_identity().await;
        let outcome = if org_changed(&org, &p.active_organization()) {
            Err(stale_org_error())
        } else {
            outcome
        };
        (stamp, outcome)
    });
    let mut picked = use_signal(|| None::<String>);
    let mut request_intent = use_signal(|| None::<IdRequestIntent>);
    let mut request_local = use_signal(|| None::<CustomerError>);
    let mut req_customer = use_signal(String::new);
    let mut req_evidence = use_signal(String::new);
    let req_fields = [
        use_signal(String::new),
        use_signal(String::new),
        use_signal(String::new),
        use_signal(String::new),
        use_signal(String::new),
        use_signal(String::new),
        use_signal(String::new),
        use_signal(String::new),
        use_signal(String::new),
        use_signal(String::new),
        use_signal(String::new),
    ];
    let request_submit = use_resource(move || async move {
        let (p, stamp) = scope.read().clone();
        let outcome = match request_intent.read().clone() {
            Some(intent) => {
                let org = p.active_organization();
                let outcome = p.request_identity(&intent.input, &intent.key).await.map(Some);
                if stamp != scoped_stamp(&p) || org_changed(&org, &p.active_organization()) {
                    Err(stale_org_error())
                } else {
                    outcome
                }
            }
            None => Ok(None),
        };
        (stamp, outcome)
    });
    let got = load.read();
    let got_request = request_submit.read();
    {
        let current_stamp = scoped_stamp(&port);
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
            let mut next_load = load;
            next_load.restart();
            let mut next_request_submit = request_submit;
            next_request_submit.restart();
        }
    }
    let fresh_request = match (*got_request).as_ref() {
        Some((seen_stamp, outcome)) if *seen_stamp == scoped_stamp(&port) => Some(outcome),
        _ => None,
    };
    let fresh_load = match (*got).as_ref() {
        Some((seen_stamp, outcome)) if *seen_stamp == scoped_stamp(&port) => Some(outcome),
        _ => None,
    };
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
    match view(fresh_load) {
        View::Wait => rsx! {
            div { class: "cus-notes",
                p { class: "cus-muted", "Loading identity reviews…" }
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
            let rows_now: Vec<IdRow> = loaded
                .rows
                .iter()
                .filter(|row| fixed.as_deref().is_none_or(|id| row.customer_id == id))
                .cloned()
                .collect();
            let candidate_id = fixed
                .clone()
                .unwrap_or_else(|| req_customer.read().clone());
            let candidate = loaded
                .customers
                .iter()
                .find(|customer| customer.id == candidate_id)
                .cloned();
            let can_create = loaded.can_create
                && (fixed.is_none() || candidate.is_some());
            let state = local_request_state(
                can_create,
                request_intent.read().as_ref(),
                request_local.read().as_ref(),
                fresh_request,
            );
            let mut handlers: [Callback<String>; 11] = [
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
                Callback::new(|_: String| {}),
            ];
            for (index, slot) in handlers.iter_mut().enumerate() {
                let fields = req_fields;
                *slot = Callback::new(move |text: String| {
                    let mut signal = fields[index];
                    signal.set(text);
                    request_local.set(None);
                });
            }
            let mut effective = [String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new()];
            for (index, slot) in effective.iter_mut().enumerate() {
                let raw = req_fields[index].read().clone();
                *slot = if fixed.is_some() {
                    match &candidate {
                        Some(customer) => {
                            let address = address_field_values(&customer.address);
                            let candidate_values = [
                                customer.name.clone(),
                                customer.tax_registration.clone().unwrap_or_default(),
                                customer.phone.clone().unwrap_or_default(),
                                String::new(),
                                "unknown".to_owned(),
                                address[0].clone(),
                                address[1].clone(),
                                address[2].clone(),
                                address[3].clone(),
                                address[4].clone(),
                                address[5].clone(),
                            ];
                            fallback(&raw, &candidate_values[index])
                        }
                        None => raw,
                    }
                } else {
                    raw
                };
            }
            let snapshot_now = snapshot_from_fields(
                &effective[0], &effective[1], &effective[2], &effective[3], &effective[4],
                &effective[5], &effective[6], &effective[7], &effective[8], &effective[9], &effective[10],
            );
            let snapshot_error = id_snapshot_error(&snapshot_now);
            let touched = req_fields.iter().any(|signal| !signal.read().is_empty());
            let evidence_now = req_evidence.read().clone();
            let evidence_error = id_evidence_error(&evidence_now);
            let blocked = candidate.is_none() || snapshot_error.is_some() || evidence_error.is_some();
            let customers_now = loaded.customers.clone();
            let picked_now = picked.read().clone();
            let picked_customer = req_customer.read().clone();
            let pick_handlers = handlers.clone();
            let customers_for_pick = customers_now.clone();
            let on_customer = Callback::new(move |text: String| {
                req_customer.set(text.clone());
                request_local.set(None);
                if let Some(customer) = customers_for_pick.iter().find(|seen| seen.id == text) {
                    fill_from_customer(customer, &pick_handlers);
                }
            });
            let on_text = Callback::new(move |text: String| {
                req_evidence.set(text);
                request_local.set(None);
            });
            let candidate_now = candidate.clone();
            let effective_now = effective.clone();
            let on_submit = Callback::new(move |_: ()| {
                let Some(customer) = candidate_now.clone() else {
                    request_local.set(Some(invalid("Choose a customer for the identity change.")));
                    return;
                };
                let proposed = snapshot_from_fields(
                    &effective_now[0], &effective_now[1], &effective_now[2], &effective_now[3], &effective_now[4],
                    &effective_now[5], &effective_now[6], &effective_now[7], &effective_now[8], &effective_now[9], &effective_now[10],
                );
                let input = IdRequestInput {
                    customer_id: customer.id.clone(),
                    expected_customer_version: customer.version,
                    proposed,
                    evidence: req_evidence.read().clone(),
                };
                if let Err(error) = id_request_body(&input) {
                    request_local.set(Some(error));
                    return;
                }
                let key = match request_intent.read().as_ref() {
                    Some(old) if old.input == input => Some(old.key.clone()),
                    _ => id_request_key(),
                };
                match key {
                    Some(key) => {
                        request_local.set(None);
                        request_intent.set(Some(IdRequestIntent { input, key }));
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
            let empty_text = if fixed.is_some() {
                "No identity changes for this customer yet."
            } else {
                "No identity changes yet"
            };
            rsx! {
                div { class: "cus-notes",
                    if let Some(slug) = &holding_slug {
                        div { class: "cus-head",
                            p { class: "cus-eyebrow", "Identity change reviews" }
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
                                    span { class: "cus-row-title", "{row.customer_name}" }
                                    span { class: "cus-row-sub", "{row.status} · {row.customer_code}" }
                                }
                                span { class: "cus-row-amount", "v{row.version}" }
                            }
                        }
                    }
                    if let Some(change_id) = &picked_now {
                        if rows_now.iter().any(|row| &row.id == change_id) {
                            div { key: "id-{change_id}",
                                { IdentityReview(detail_port.clone(), change_id.clone(), refresh) }
                            }
                        }
                    }
                    match &state {
                        IdRequestView::Hidden => rsx! {
                            span {}
                        },
                        IdRequestView::Ready => rsx! {
                            div { class: "cus-ack",
                                p { class: "cus-muted", "Propose a new customer identity for independent review. Your permission is checked again when the change is requested." }
                                if fixed.is_none() {
                                    label { class: "cus-support-label", "Customer" }
                                    {customer_options(&customers_now, &picked_customer, on_customer, false)}
                                }
                                {snapshot_fields(&effective, &handlers, false)}
                                label { class: "cus-support-label", "Evidence" }
                                textarea {
                                    class: "cus-input",
                                    rows: "3",
                                    value: "{evidence_now}",
                                    placeholder: "Why is this identity change being proposed",
                                    oninput: move |event| on_text.call(event.value()),
                                }
                                if touched {
                                    if let Some(message) = &snapshot_error {
                                        p { class: "cus-error", role: "alert", "{message}" }
                                    }
                                }
                                if evidence_error.is_some() && !evidence_now.is_empty() {
                                    p { class: "cus-error", role: "alert", "{evidence_error.clone().unwrap_or_default()}" }
                                }
                                div { class: "cus-ack-actions",
                                    button {
                                        class: "cus-btn",
                                        type: "button",
                                        disabled: blocked,
                                        onclick: move |_| on_submit.call(()),
                                        "Request identity change"
                                    }
                                }
                            }
                        },
                        IdRequestView::Sending => rsx! {
                            div { class: "cus-ack",
                                p { class: "cus-muted", role: "status", "Requesting identity change…" }
                                {snapshot_fields(&effective, &handlers, true)}
                                textarea {
                                    class: "cus-input",
                                    rows: "3",
                                    value: "{evidence_now}",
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
                        IdRequestView::Recorded(outcome) => rsx! {
                            div { class: "cus-ack", role: "status",
                                p { class: "cus-empty-title", "Identity change requested" }
                                p { class: "cus-muted", "Review recorded {outcome.id} ({outcome.status}). Reload the reviews to see the new request." }
                                div { class: "cus-ack-actions",
                                    button {
                                        class: "cus-btn cus-btn-ghost",
                                        type: "button",
                                        onclick: move |_| refresh.call(()),
                                        "Reload reviews"
                                    }
                                }
                            }
                        },
                        IdRequestView::Failed(error) => rsx! {
                            div { class: "cus-ack",
                                textarea {
                                    class: "cus-input",
                                    rows: "3",
                                    value: "{evidence_now}",
                                    disabled: true,
                                }
                                div { class: "cus-load-error",
                                    p { class: "cus-error", role: "alert", "{error_line(error)}" }
                                    div { class: "cus-ack-actions",
                                        if retryable(error) {
                                            button {
                                                class: "cus-btn cus-btn-ghost",
                                                type: "button",
                                                onclick: move |_| retry_request.call(()),
                                                "Try again"
                                            }
                                        }
                                        if matches!(error, CustomerError::Conflict(_) | CustomerError::Invalid(_)) {
                                            button {
                                                class: "cus-btn cus-btn-ghost",
                                                type: "button",
                                                onclick: move |_| refresh.call(()),
                                                "Reload reviews"
                                            }
                                        }
                                    }
                                }
                            }
                        },
                    }
                }
            }
        }
    }
}

#[allow(non_snake_case)]
pub fn CustomerIdentity(port: Arc<dyn CustomerPort>, holding_slug: String) -> Element {
    identity_body(port, Some(holding_slug), None)
}

#[allow(non_snake_case)]
pub fn CustomerIdentityFor(port: Arc<dyn CustomerPort>, customer_id: String) -> Element {
    identity_body(port, None, Some(customer_id))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> IdSnapshot {
        IdSnapshot {
            name: "Acme New".to_owned(),
            tax_registration: Some("010555".to_owned()),
            phone: None,
            address: Some(IdAddress {
                line1: "1 River Rd".to_owned(),
                line2: None,
                city: "Bangkok".to_owned(),
                region: None,
                postal_code: "10110".to_owned(),
                country_code: "TH".to_owned(),
            }),
            notification_email: Some("ops@acme.example".to_owned()),
            notification_consent: "granted".to_owned(),
        }
    }

    fn snap_json(name: &str) -> Value {
        serde_json::json!({
            "name": name,
            "taxRegistration": "010555",
            "phone": null,
            "address": {
                "line1": "1 River Rd",
                "line2": null,
                "city": "Bangkok",
                "region": null,
                "postalCode": "10110",
                "countryCode": "TH",
            },
            "notificationEmail": "ops@acme.example",
            "notificationConsent": "granted",
        })
    }

    fn row_json(status: &str, can_review: bool, can_resubmit: bool, version: i64) -> Value {
        serde_json::json!({
            "id": "chg-1",
            "company_id": "co-1",
            "customer_id": "c1",
            "customer_name": "Acme",
            "customer_code": "ACM-1",
            "current_customer_version": 5,
            "expected_customer_version": 5,
            "previous_json": snap_json("Acme"),
            "proposed_json": snap_json("Acme New"),
            "status": status,
            "evidence": "Registered name changed at the registry",
            "created_by": "u-requester",
            "reviewed_by": null,
            "version": version,
            "created_at": 1700000000000_i64,
            "updated_at": 1700000001000_i64,
            "actor_eligible": true,
            "canReview": can_review,
            "canResubmit": can_resubmit,
        })
    }

    fn row(status: &str, can_review: bool, can_resubmit: bool, version: i64) -> IdRow {
        IdRow {
            id: "chg-1".to_owned(),
            company_id: "co-1".to_owned(),
            customer_id: "c1".to_owned(),
            customer_name: "Acme".to_owned(),
            customer_code: "ACM-1".to_owned(),
            current_customer_version: 5,
            expected_customer_version: 5,
            previous: snapshot(),
            proposed: snapshot(),
            status: status.to_owned(),
            evidence: "Registered name changed at the registry".to_owned(),
            created_by: "u-requester".to_owned(),
            reviewed_by: None,
            version,
            created_at: 1700000000000,
            updated_at: 1700000001000,
            actor_eligible: true,
            can_review,
            can_resubmit,
        }
    }

    fn request_input() -> IdRequestInput {
        IdRequestInput {
            customer_id: "c1".to_owned(),
            expected_customer_version: 5,
            proposed: snapshot(),
            evidence: "  Registered name changed at the registry  ".to_owned(),
        }
    }

    #[test]
    fn validate_snapshot_normalizes() {
        let mut raw = snapshot();
        raw.name = "  Acme New  ".to_owned();
        raw.phone = Some("  ".to_owned());
        raw.notification_email = Some("  ops@acme.example ".to_owned());
        raw.address.as_mut().expect("address").country_code = "th".to_owned();
        let valid = validate_snapshot(&raw).expect("valid snapshot");
        assert_eq!(valid.name, "Acme New");
        assert_eq!(valid.phone, None);
        assert_eq!(valid.notification_email.as_deref(), Some("ops@acme.example"));
        assert_eq!(valid.address.expect("address").country_code, "TH");
    }

    #[test]
    fn validate_snapshot_rejects_server_bounds() {
        let mut bad = snapshot();
        bad.name = " ".to_owned();
        assert!(matches!(validate_snapshot(&bad), Err(CustomerError::Invalid(_))));
        bad = snapshot();
        bad.name = "x".repeat(201);
        assert!(validate_snapshot(&bad).is_err());
        bad = snapshot();
        bad.name = "Acme\u{0007}".to_owned();
        assert!(validate_snapshot(&bad).is_err());
        bad = snapshot();
        bad.tax_registration = Some("t".repeat(101));
        assert!(validate_snapshot(&bad).is_err());
        bad = snapshot();
        bad.phone = Some("p".repeat(51));
        assert!(validate_snapshot(&bad).is_err());
        for email in ["a@b", "a@@b.co", "@b.co", "a@.b.co", "a@b.co.", "a b@c.co", "a@b"] {
            bad = snapshot();
            bad.notification_email = Some(email.to_owned());
            assert!(validate_snapshot(&bad).is_err(), "email {email}");
        }
        bad = snapshot();
        bad.notification_consent = "yes".to_owned();
        assert!(validate_snapshot(&bad).is_err());
        bad = snapshot();
        bad.address.as_mut().expect("address").country_code = "THA".to_owned();
        assert!(validate_snapshot(&bad).is_err());
        bad = snapshot();
        bad.address.as_mut().expect("address").country_code = "T1".to_owned();
        assert!(validate_snapshot(&bad).is_err());
        bad = snapshot();
        bad.address.as_mut().expect("address").line1 = " ".to_owned();
        assert!(validate_snapshot(&bad).is_err());
        bad = snapshot();
        bad.address.as_mut().expect("address").postal_code = "1".repeat(31);
        assert!(validate_snapshot(&bad).is_err());
    }

    #[test]
    fn request_body_exact() {
        let body: Value = serde_json::from_str(&id_request_body(&request_input()).expect("body"))
            .expect("json body");
        assert_eq!(
            body,
            serde_json::json!({
                "customerId": "c1",
                "expectedCustomerVersion": 5,
                "proposed": snap_json("Acme New"),
                "evidence": "Registered name changed at the registry",
            })
        );
        let mut short = request_input();
        short.evidence = "no".to_owned();
        assert!(matches!(id_request_body(&short), Err(CustomerError::Invalid(_))));
        let mut no_customer = request_input();
        no_customer.customer_id = String::new();
        assert!(id_request_body(&no_customer).is_err());
        let mut stale = request_input();
        stale.expected_customer_version = 0;
        assert!(id_request_body(&stale).is_err());
    }

    #[test]
    fn change_bodies_exact_per_action() {
        let apply = IdChangeInput {
            id: "chg-1".to_owned(),
            expected_version: 3,
            action: "apply".to_owned(),
            expected_customer_version: Some(9),
            proposed: Some(snapshot()),
            reason: "Registry evidence verified".to_owned(),
        };
        let body: Value = serde_json::from_str(&id_change_body(&apply).expect("apply body"))
            .expect("json body");
        assert_eq!(
            body,
            serde_json::json!({
                "id": "chg-1",
                "action": "apply",
                "expectedVersion": 3,
                "reason": "Registry evidence verified",
            })
        );
        let resubmit = IdChangeInput {
            id: "chg-1".to_owned(),
            expected_version: 4,
            action: "resubmit".to_owned(),
            expected_customer_version: Some(5),
            proposed: Some(snapshot()),
            reason: "Corrected the postal code".to_owned(),
        };
        let body: Value =
            serde_json::from_str(&id_change_body(&resubmit).expect("resubmit body"))
                .expect("json body");
        assert_eq!(
            body,
            serde_json::json!({
                "id": "chg-1",
                "action": "resubmit",
                "expectedVersion": 4,
                "reason": "Corrected the postal code",
                "expectedCustomerVersion": 5,
                "proposed": snap_json("Acme New"),
            })
        );
        let mut missing = resubmit.clone();
        missing.proposed = None;
        assert!(id_change_body(&missing).is_err());
        let mut stale = resubmit.clone();
        stale.expected_customer_version = None;
        assert!(id_change_body(&stale).is_err());
        let mut bad_action = apply.clone();
        bad_action.action = "approve".to_owned();
        assert!(id_change_body(&bad_action).is_err());
        let mut short_reason = apply.clone();
        short_reason.reason = "ok".to_owned();
        assert!(id_change_body(&short_reason).is_err());
    }

    #[test]
    fn allowed_actions_follow_server_flags() {
        assert_eq!(id_allowed_actions(&row("pending", true, false, 1)), ["apply", "reject"]);
        assert!(id_allowed_actions(&row("pending", false, false, 1)).is_empty());
        assert!(id_allowed_actions(&row("pending", false, true, 1)).is_empty());
        assert_eq!(id_allowed_actions(&row("rejected", false, true, 2)), ["resubmit"]);
        assert!(id_allowed_actions(&row("rejected", true, false, 2)).is_empty());
        assert!(id_allowed_actions(&row("applied", true, true, 2)).is_empty());
    }

    #[test]
    fn change_input_for_gates_and_versions() {
        let pending = row("pending", true, false, 3);
        let applied = id_change_input_for(&pending, "apply", "Registry evidence verified", None)
            .expect("apply input");
        assert_eq!(applied.expected_customer_version, None);
        assert_eq!(applied.proposed, None);
        assert!(id_change_input_for(&pending, "resubmit", "Retry with new identity", Some(&snapshot())).is_err());
        assert!(id_change_input_for(&pending, "reject", "no", None).is_err());
        let rejected = row("rejected", false, true, 4);
        let resubmitted = id_change_input_for(
            &rejected,
            "resubmit",
            "Corrected the postal code",
            Some(&snapshot()),
        )
        .expect("resubmit input");
        assert_eq!(resubmitted.expected_customer_version, Some(5));
        assert_eq!(resubmitted.expected_version, 4);
        assert!(id_change_input_for(&rejected, "resubmit", "Corrected the postal code", None).is_err());
        assert!(id_change_input_for(&rejected, "apply", "Registry evidence verified", None).is_err());
    }

    fn workspace_data(row: Value) -> Value {
        serde_json::json!({
            "rows": [row],
            "customers": [
                {
                    "id": "c1",
                    "name": "Acme",
                    "code": "ACM-1",
                    "tax_registration": "010555",
                    "phone": null,
                    "address_json": {
                        "line1": "1 River Rd",
                        "line2": null,
                        "city": "Bangkok",
                        "region": null,
                        "postalCode": "10110",
                        "countryCode": "TH",
                    },
                    "version": 5,
                },
                {
                    "id": "c2",
                    "name": "Northstar",
                    "code": "NOR-2",
                    "tax_registration": null,
                    "phone": null,
                    "address_json": null,
                    "version": 1,
                },
            ],
            "canCreate": true,
        })
    }

    #[test]
    fn workspace_parse_populated() {
        let workspace = id_workspace_of(&workspace_data(row_json("pending", true, false, 1)))
            .expect("workspace");
        assert!(workspace.can_create);
        assert_eq!(workspace.rows.len(), 1);
        let parsed = &workspace.rows[0];
        assert_eq!(parsed.id, "chg-1");
        assert_eq!(parsed.customer_name, "Acme");
        assert_eq!(parsed.current_customer_version, 5);
        assert_eq!(parsed.previous.name, "Acme");
        assert_eq!(parsed.proposed.name, "Acme New");
        assert_eq!(parsed.proposed.address.as_ref().expect("address").city, "Bangkok");
        assert!(parsed.can_review);
        assert!(!parsed.can_resubmit);
        assert_eq!(id_changed_fields(&parsed.previous, &parsed.proposed), ["Name"]);
        assert_eq!(workspace.customers.len(), 2);
        assert_eq!(workspace.customers[0].address.as_ref().expect("address").country_code, "TH");
        assert_eq!(workspace.customers[1].address, None);
    }

    #[test]
    fn workspace_parse_empty_address_customers() {
        let data = serde_json::json!({
            "rows": [],
            "customers": [
                {
                    "id": "c1",
                    "name": "Acme",
                    "code": "ACM-1",
                    "tax_registration": null,
                    "phone": null,
                    "address_json": {},
                    "version": 5,
                },
                {
                    "id": "c2",
                    "name": "Northstar",
                    "code": "NOR-2",
                    "tax_registration": "010555",
                    "phone": null,
                    "address_json": {},
                    "version": 1,
                },
            ],
            "canCreate": true,
        });
        let workspace = id_workspace_of(&data).expect("workspace");
        assert!(workspace.rows.is_empty());
        assert!(workspace.can_create);
        assert_eq!(workspace.customers.len(), 2);
        assert_eq!(workspace.customers[0].address, None);
        assert_eq!(workspace.customers[1].address, None);
    }

    #[test]
    fn workspace_parse_empty_address_snapshots() {
        let mut empty = row_json("pending", true, false, 1);
        empty["previous_json"]["address"] = serde_json::json!({});
        empty["proposed_json"]["address"] = serde_json::json!({});
        let workspace = id_workspace_of(&workspace_data(empty)).expect("workspace");
        let parsed = &workspace.rows[0];
        assert_eq!(parsed.previous.address, None);
        assert_eq!(parsed.proposed.address, None);
        assert_eq!(parsed.previous.name, "Acme");
        assert_eq!(parsed.proposed.name, "Acme New");
        let mut absent = row_json("pending", true, false, 1);
        absent["previous_json"].as_object_mut().expect("object").remove("address");
        absent["proposed_json"]["address"] = Value::Null;
        let workspace = id_workspace_of(&workspace_data(absent)).expect("workspace");
        assert_eq!(workspace.rows[0].previous.address, None);
        assert_eq!(workspace.rows[0].proposed.address, None);
    }

    #[test]
    fn workspace_parse_failclosed() {
        let mut dup = workspace_data(row_json("pending", true, false, 1));
        dup["rows"] = serde_json::json!([row_json("pending", true, false, 1), row_json("pending", true, false, 1)]);
        assert_eq!(id_workspace_of(&dup), Err(bad_id()));
        assert_eq!(
            id_workspace_of(&workspace_data(row_json("rejected", true, false, 1))),
            Err(bad_id())
        );
        assert_eq!(
            id_workspace_of(&workspace_data(row_json("unknown", false, false, 1))),
            Err(bad_id())
        );
        let mut no_flag = workspace_data(row_json("pending", true, false, 1));
        no_flag.as_object_mut().expect("object").remove("canCreate");
        assert_eq!(id_workspace_of(&no_flag), Err(bad_id()));
        let mut bad_snap = row_json("pending", true, false, 1);
        bad_snap["proposed_json"]["name"] = Value::String(String::new());
        assert_eq!(id_workspace_of(&workspace_data(bad_snap)), Err(bad_id()));
        let mut bad_customer = workspace_data(row_json("pending", true, false, 1));
        bad_customer["customers"][0]["version"] = serde_json::json!(0);
        assert_eq!(id_workspace_of(&bad_customer), Err(bad_id()));
        let mut partial_address = workspace_data(row_json("pending", true, false, 1));
        partial_address["customers"][0]["address_json"] = serde_json::json!({"line1": "1 River Rd"});
        assert_eq!(id_workspace_of(&partial_address), Err(bad_id()));
        let mut partial_snapshot = row_json("pending", true, false, 1);
        partial_snapshot["proposed_json"]["address"] = serde_json::json!({"line1": "1 River Rd"});
        assert_eq!(id_workspace_of(&workspace_data(partial_snapshot)), Err(bad_id()));
        let mut bad_snapshot_address = row_json("pending", true, false, 1);
        bad_snapshot_address["previous_json"]["address"] = serde_json::json!("1 River Rd");
        assert_eq!(id_workspace_of(&workspace_data(bad_snapshot_address)), Err(bad_id()));
    }

    fn event_json(version: i64, action: &str) -> Value {
        serde_json::json!({
            "id": format!("ev-{version}"),
            "change_id": "chg-1",
            "version": version,
            "action": action,
            "actor_id": "u-requester",
            "reason": "Registered name changed at the registry",
            "customer_version": 5,
            "previous_json": snap_json("Acme"),
            "proposed_json": snap_json("Acme New"),
            "created_at": 1700000000000_i64 + version,
        })
    }

    #[test]
    fn detail_parse_and_failclosed() {
        let data = serde_json::json!({
            "row": row_json("pending", true, false, 1),
            "history": [event_json(1, "request"), event_json(2, "resubmit")],
        });
        let detail = id_detail_of(&data, "chg-1").expect("detail");
        assert_eq!(detail.row.id, "chg-1");
        assert_eq!(detail.history.len(), 2);
        assert_eq!(detail.history[1].action, "resubmit");
        assert_eq!(detail.history[1].proposed.name, "Acme New");
        assert!(matches!(id_detail_of(&data, "chg-9"), Err(CustomerError::Unavailable(_))));
        let out_of_order = serde_json::json!({
            "row": row_json("pending", true, false, 1),
            "history": [event_json(2, "resubmit"), event_json(1, "request")],
        });
        assert_eq!(id_detail_of(&out_of_order, "chg-1"), Err(bad_id()));
        let mut wrong_owner = event_json(1, "request");
        wrong_owner["change_id"] = Value::String("chg-2".to_owned());
        let data = serde_json::json!({
            "row": row_json("pending", true, false, 1),
            "history": [wrong_owner],
        });
        assert_eq!(id_detail_of(&data, "chg-1"), Err(bad_id()));
    }

    #[test]
    fn receipt_parse_strict() {
        let good = serde_json::json!({"id": "chg-1", "status": "applied", "version": 4});
        assert_eq!(
            id_receipt_of(&good),
            Ok(IdReceipt { id: "chg-1".to_owned(), status: "applied".to_owned(), version: 4 })
        );
        let mut extra = good.clone();
        extra["extra"] = serde_json::json!(1);
        assert_eq!(id_receipt_of(&extra), Err(bad_receipt_id()));
        let bad_status = serde_json::json!({"id": "chg-1", "status": "approved", "version": 4});
        assert_eq!(id_receipt_of(&bad_status), Err(bad_receipt_id()));
        let bad_version = serde_json::json!({"id": "chg-1", "status": "applied", "version": 0});
        assert_eq!(id_receipt_of(&bad_version), Err(bad_receipt_id()));
    }

    #[test]
    fn view_transitions_match_receipts() {
        let intent = IdRequestIntent { input: request_input(), key: "key-1".to_owned() };
        assert_eq!(id_request_view_for(true, None, None), IdRequestView::Ready);
        assert_eq!(id_request_view_for(false, None, None), IdRequestView::Hidden);
        assert_eq!(id_request_view_for(true, Some(&intent), None), IdRequestView::Sending);
        let good = IdReceipt {
            id: "customer-identity-key-1".to_owned(),
            status: "pending".to_owned(),
            version: 1,
        };
        assert_eq!(
            id_request_view_for(true, Some(&intent), Some(&Ok(Some(good.clone())))),
            IdRequestView::Recorded(good)
        );
        let wrong_id = IdReceipt { id: "chg-9".to_owned(), status: "pending".to_owned(), version: 1 };
        assert_eq!(
            id_request_view_for(true, Some(&intent), Some(&Ok(Some(wrong_id)))),
            IdRequestView::Failed(bad_receipt_id())
        );
        let pending = row("pending", true, false, 3);
        let change = IdChangeIntent {
            input: IdChangeInput {
                id: "chg-1".to_owned(),
                expected_version: 3,
                action: "apply".to_owned(),
                expected_customer_version: None,
                proposed: None,
                reason: "Registry evidence verified".to_owned(),
            },
            key: "chg-key".to_owned(),
        };
        assert_eq!(id_change_view_for(&pending, None, None), IdChangeView::Ready);
        let applied = IdReceipt { id: "chg-1".to_owned(), status: "applied".to_owned(), version: 4 };
        assert_eq!(
            id_change_view_for(&pending, Some(&change), Some(&Ok(Some(applied.clone())))),
            IdChangeView::Recorded(applied)
        );
        let rejected = IdReceipt { id: "chg-1".to_owned(), status: "rejected".to_owned(), version: 4 };
        assert_eq!(
            id_change_view_for(&pending, Some(&change), Some(&Ok(Some(rejected)))),
            IdChangeView::Failed(bad_receipt_id())
        );
        let mut stale = change.clone();
        stale.input.expected_version = 2;
        assert_eq!(id_change_view_for(&pending, Some(&stale), None), IdChangeView::Hidden);
    }
}

fn shown_for(previous: &IdSnapshot, proposed: &IdSnapshot, label: &str) -> String {
    let pair = match label {
        "Name" => (previous.name.clone(), proposed.name.clone()),
        "Tax registration" => (shown(&previous.tax_registration), shown(&proposed.tax_registration)),
        "Phone" => (shown(&previous.phone), shown(&proposed.phone)),
        "Address" => (address_line(&previous.address), address_line(&proposed.address)),
        "Notification email" => (
            shown(&previous.notification_email),
            shown(&proposed.notification_email),
        ),
        _ => (
            previous.notification_consent.clone(),
            proposed.notification_consent.clone(),
        ),
    };
    format!("{} → {}", pair.0, pair.1)
}

#[cfg(test)]
mod http_tests {
    use std::collections::VecDeque;
    use std::future::Future;
    use std::sync::{Arc, Mutex};
    use std::task::{Context as TaskContext, Poll, Waker};

    use erpx_client::{Context, Transport, TransportResponse};

    use super::*;
    use crate::port::HttpCustomerPort;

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
        log: Arc<Mutex<Vec<(String, String, Vec<(String, String)>, String)>>>,
        queue: Arc<Mutex<VecDeque<(u16, String)>>>,
    }

    impl Rec {
        fn queued(replies: &[(u16, &str)]) -> Self {
            Self {
                log: Arc::new(Mutex::new(Vec::new())),
                queue: Arc::new(Mutex::new(
                    replies
                        .iter()
                        .map(|(status, body)| (*status, body.to_string()))
                        .collect(),
                )),
            }
        }

        fn calls(&self) -> Vec<(String, String, Vec<(String, String)>, String)> {
            self.log.lock().expect("log lock").clone()
        }

        fn next(
            &self,
            method: &str,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.log.lock().expect("log lock").push((
                method.to_owned(),
                url.to_owned(),
                headers.to_vec(),
                body.to_owned(),
            ));
            self.queue
                .lock()
                .expect("queue lock")
                .pop_front()
                .map(|(status, body)| TransportResponse { status, body })
                .ok_or_else(|| "no reply queued".to_owned())
        }
    }

    impl Transport for Rec {
        fn get(&self, url: &str, headers: &[(String, String)]) -> Result<TransportResponse, String> {
            self.next("GET", url, headers, "")
        }

        fn post(
            &self,
            url: &str,
            headers: &[(String, String)],
            body: &str,
        ) -> Result<TransportResponse, String> {
            self.next("POST", url, headers, body)
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("unused".to_owned())
        }
    }

    fn http(transport: Rec) -> HttpCustomerPort<Rec> {
        HttpCustomerPort::new(
            "http://127.0.0.1:4100",
            "acme",
            vec![("host".to_owned(), "acme.jesadakorn.com".to_owned())],
            transport,
        )
        .with_context(
            Context::new("co1", "asg1", 7, 3, Some("bkk".to_owned()), None).expect("context"),
        )
    }

    fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    #[test]
    fn fresh_scoped_rejects_other_port_and_stamp() {
        let old: Arc<dyn CustomerPort> = Arc::new(http(Rec::queued(&[])));
        let new_port: Arc<dyn CustomerPort> = Arc::new(http(Rec::queued(&[])));
        let stamp = scoped_stamp(&old);
        let value = 1;
        assert_eq!(fresh_scoped(&old, &stamp, &old, &value), Some(&1));
        assert_eq!(fresh_scoped(&old, &stamp, &new_port, &value), None);
        assert_eq!(fresh_scoped(&old, "stale", &old, &value), None);
    }

    fn snap(name: &str) -> Value {
        serde_json::json!({
            "name": name,
            "taxRegistration": "010555",
            "phone": null,
            "address": null,
            "notificationEmail": null,
            "notificationConsent": "unknown",
        })
    }

    fn row_json() -> Value {
        serde_json::json!({
            "id": "chg-1",
            "company_id": "co-1",
            "customer_id": "c1",
            "customer_name": "Acme",
            "customer_code": "ACM-1",
            "current_customer_version": 5,
            "expected_customer_version": 5,
            "previous_json": snap("Acme"),
            "proposed_json": snap("Acme New"),
            "status": "pending",
            "evidence": "Registered name changed at the registry",
            "created_by": "u-requester",
            "reviewed_by": null,
            "version": 1,
            "created_at": 1700000000000_i64,
            "updated_at": 1700000001000_i64,
            "actor_eligible": true,
            "canReview": true,
            "canResubmit": false,
        })
    }

    fn snapshot() -> IdSnapshot {
        IdSnapshot {
            name: "Acme New".to_owned(),
            tax_registration: Some("010555".to_owned()),
            phone: None,
            address: None,
            notification_email: None,
            notification_consent: "unknown".to_owned(),
        }
    }

    const KEY: &str = "identity-test-key-0001";

    #[test]
    fn http_list_workspace_shape() {
        let body = serde_json::json!({
            "data": {
                "rows": [row_json()],
                "customers": [{"id": "c1", "name": "Acme", "code": "ACM-1", "tax_registration": "010555", "phone": null, "address_json": null, "version": 5}],
                "canCreate": true,
            },
            "context": {},
        })
        .to_string();
        let rec = Rec::queued(&[(200, &body)]);
        let port = http(rec.clone());
        let workspace = run(port.list_identity()).expect("identity workspace");
        assert_eq!(workspace.rows.len(), 1);
        assert_eq!(workspace.rows[0].proposed.name, "Acme New");
        assert_eq!(workspace.customers[0].version, 5);
        let calls = rec.calls();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].0, "GET");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/customer-identity"
        );
        assert_eq!(header(&calls[0].2, "x-erpx-context-company"), Some("co1"));
    }

    #[test]
    fn http_detail_history_and_missing() {
        let body = serde_json::json!({
            "data": {
                "row": row_json(),
                "history": [{
                    "id": "ev-1",
                    "change_id": "chg-1",
                    "version": 1,
                    "action": "request",
                    "actor_id": "u-requester",
                    "reason": "Registered name changed at the registry",
                    "customer_version": 5,
                    "previous_json": snap("Acme"),
                    "proposed_json": snap("Acme New"),
                    "created_at": 1700000000000_i64,
                }],
            },
            "context": {},
        })
        .to_string();
        let rec = Rec::queued(&[
            (200, &body),
            (404, r#"{"error":{"code":"CUSTOMER_IDENTITY_CHANGE_NOT_FOUND","message":"gone"}}"#),
        ]);
        let port = http(rec.clone());
        let detail = run(port.get_identity("chg-1"))
            .expect("identity detail")
            .expect("some detail");
        assert_eq!(detail.history.len(), 1);
        assert_eq!(detail.history[0].action, "request");
        assert_eq!(run(port.get_identity("chg-1")), Ok(None));
        let calls = rec.calls();
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/customer-identity?id=chg-1"
        );
    }

    #[test]
    fn http_request_exact_replay_and_receipt() {
        let receipt =
            r#"{"data":{"id":"customer-identity-identity-test-key-0001","status":"pending","version":1}}"#;
        let rec = Rec::queued(&[(200, receipt), (200, receipt)]);
        let port = http(rec.clone());
        let input = IdRequestInput {
            customer_id: "c1".to_owned(),
            expected_customer_version: 5,
            proposed: snapshot(),
            evidence: "Registered name changed at the registry".to_owned(),
        };
        let first = run(port.request_identity(&input, KEY)).expect("identity request");
        assert_eq!(first.id, "customer-identity-identity-test-key-0001");
        assert_eq!(first.version, 1);
        let replay = run(port.request_identity(&input, KEY)).expect("identity replay");
        assert_eq!(replay, first);
        let calls = rec.calls();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "POST");
        assert_eq!(
            calls[0].1,
            "http://127.0.0.1:4100/api/v1/holdings/acme/customer-identity"
        );
        assert_eq!(header(&calls[0].2, "idempotency-key"), Some(KEY));
        let body: Value = serde_json::from_str(&calls[0].3).expect("request body json");
        assert_eq!(body["customerId"], "c1");
        assert_eq!(body["expectedCustomerVersion"], 5);
        assert_eq!(body["proposed"]["name"], "Acme New");
        assert_eq!(body["proposed"]["address"], Value::Null);
        assert_eq!(calls[0].3, calls[1].3);
    }

    #[test]
    fn http_change_apply_and_receipt_mismatch() {
        let applied = r#"{"data":{"id":"chg-1","status":"applied","version":4}}"#;
        let wrong_status = r#"{"data":{"id":"chg-1","status":"rejected","version":4}}"#;
        let rec = Rec::queued(&[(200, applied), (200, wrong_status)]);
        let port = http(rec.clone());
        let input = IdChangeInput {
            id: "chg-1".to_owned(),
            expected_version: 3,
            action: "apply".to_owned(),
            expected_customer_version: None,
            proposed: None,
            reason: "Registry evidence verified".to_owned(),
        };
        let receipt = run(port.change_identity(&input, KEY)).expect("identity change");
        assert_eq!(receipt.status, "applied");
        assert_eq!(receipt.version, 4);
        assert_eq!(
            run(port.change_identity(&input, KEY)),
            Err(bad_receipt_id())
        );
        let calls = rec.calls();
        let body: Value = serde_json::from_str(&calls[0].3).expect("change body json");
        assert_eq!(
            body,
            serde_json::json!({
                "id": "chg-1",
                "action": "apply",
                "expectedVersion": 3,
                "reason": "Registry evidence verified",
            })
        );
    }

    #[test]
    fn http_validation_never_reaches_transport() {
        let rec = Rec::queued(&[]);
        let port = http(rec.clone());
        let mut input = IdRequestInput {
            customer_id: "c1".to_owned(),
            expected_customer_version: 5,
            proposed: snapshot(),
            evidence: "Registered name changed at the registry".to_owned(),
        };
        input.proposed.name = String::new();
        assert!(matches!(
            run(port.request_identity(&input, KEY)),
            Err(CustomerError::Invalid(_))
        ));
        let change = IdChangeInput {
            id: "chg-1".to_owned(),
            expected_version: 3,
            action: "resubmit".to_owned(),
            expected_customer_version: None,
            proposed: None,
            reason: "Corrected the postal code".to_owned(),
        };
        assert!(matches!(
            run(port.change_identity(&change, KEY)),
            Err(CustomerError::Invalid(_))
        ));
        assert!(rec.calls().is_empty());
    }

    #[test]
    fn http_forbidden_maps_to_unauthorized() {
        let rec = Rec::queued(&[(
            403,
            r#"{"error":{"code":"CUSTOMER_ACCESS_PERMISSION_REQUIRED","message":"denied"}}"#,
        )]);
        let port = http(rec);
        assert_eq!(
            run(port.list_identity()),
            Err(CustomerError::Unauthorized)
        );
    }
}





