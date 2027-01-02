use super::{
    MAX_SAFE, SupplyError, bounded_at_least_zero, req_minor, req_text, text_ok, valid_key,
    valid_stock_id,
};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillPolicyEvent {
    pub id: String,
    pub company_id: String,
    pub version: i64,
    pub previous_mode: String,
    pub matching_mode: String,
    pub actor_id: String,
    pub reason: String,
    pub created_at: i64,
    pub actor_name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillPolicyPurchase {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
    pub revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillPolicyView {
    pub matching_mode: String,
    pub version: i64,
    pub updated_by_name: Option<String>,
    pub updated_at: Option<i64>,
    pub can_manage: bool,
    pub events: Vec<BillPolicyEvent>,
    pub company_id: String,
    pub purchase: Option<BillPolicyPurchase>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillPolicyInput {
    pub matching_mode: String,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BillPolicyReceipt {
    pub id: String,
    pub version: i64,
    pub matching_mode: String,
}

fn bill_policy_mode(value: &str) -> bool {
    value == "optional" || value == "required"
}

fn bill_policy_event_of(row: &Value, company_id: &str) -> Option<BillPolicyEvent> {
    let actor_name = match row.get("actor_name") {
        Some(Value::Null) | None => None,
        Some(Value::String(text)) if text.chars().count() <= 400 => Some(text.clone()),
        _ => return None,
    };
    let item = BillPolicyEvent {
        id: req_text(row, "id")?,
        company_id: req_text(row, "company_id")?,
        version: req_minor(row, "version")?,
        previous_mode: req_text(row, "previous_mode")?,
        matching_mode: req_text(row, "matching_mode")?,
        actor_id: req_text(row, "actor_id")?,
        reason: req_text(row, "reason")?,
        created_at: req_minor(row, "created_at")?,
        actor_name,
    };
    if !valid_stock_id(&item.id)
        || item.company_id != company_id
        || !(1..=MAX_SAFE).contains(&item.version)
        || !bill_policy_mode(&item.previous_mode)
        || !bill_policy_mode(&item.matching_mode)
        || !valid_stock_id(&item.actor_id)
        || item.reason.chars().count() > 2000
        || !(-MAX_SAFE..=MAX_SAFE).contains(&item.created_at)
    {
        return None;
    }
    Some(item)
}

fn bill_policy_purchase_of(row: &Value) -> Option<BillPolicyPurchase> {
    let flag = |key: &str| match row.get(key) {
        Some(Value::Bool(value)) => Some(*value),
        _ => None,
    };
    Some(BillPolicyPurchase {
        new_work: flag("newWork")?,
        settle_existing: flag("settleExisting")?,
        history: flag("history")?,
        revision: req_text(row, "revision")?,
    })
}

pub(crate) fn bill_policy_view_of(data: &Value) -> Result<BillPolicyView, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed supplier invoice matching policy".into());
    let can_manage = match data.get("canManage") {
        Some(Value::Bool(value)) => *value,
        _ => return Err(bad()),
    };
    let version = req_minor(data, "version").ok_or_else(bad)?;
    if !bounded_at_least_zero(version) {
        return Err(bad());
    }
    let company_id = req_text(data, "companyId").ok_or_else(bad)?;
    if !valid_stock_id(&company_id) {
        return Err(bad());
    }
    let matching_mode = req_text(data, "matchingMode").ok_or_else(bad)?;
    if !bill_policy_mode(&matching_mode) {
        return Err(bad());
    }
    let updated_by_name = match data.get("updatedByName") {
        Some(Value::Null) | None => None,
        Some(Value::String(text)) if text.chars().count() <= 400 => Some(text.clone()),
        _ => return Err(bad()),
    };
    let updated_at = match data.get("updatedAt") {
        Some(Value::Null) | None => None,
        Some(Value::Number(value)) => match value.as_i64() {
            Some(number) if (-MAX_SAFE..=MAX_SAFE).contains(&number) => Some(number),
            _ => return Err(bad()),
        },
        _ => return Err(bad()),
    };
    let rows = data
        .get("events")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    if rows.len() > 500 || (!can_manage && !rows.is_empty()) {
        return Err(bad());
    }
    let mut events = Vec::with_capacity(rows.len());
    for row in rows {
        events.push(bill_policy_event_of(row, &company_id).ok_or_else(bad)?);
    }
    let purchase = match data.get("purchase") {
        Some(Value::Null) | None => None,
        Some(raw) => Some(bill_policy_purchase_of(raw).ok_or_else(bad)?),
    };
    Ok(BillPolicyView {
        matching_mode,
        version,
        updated_by_name,
        updated_at,
        can_manage,
        events,
        company_id,
        purchase,
    })
}

pub(crate) fn bill_policy_body(input: &BillPolicyInput, key: &str) -> Result<String, SupplyError> {
    let invalid = |message: &str| SupplyError::Invalid(message.to_owned());
    if !valid_key(key) {
        return Err(invalid("Idempotency key is required."));
    }
    if !bill_policy_mode(&input.matching_mode) {
        return Err(invalid("Choose whether matching is required."));
    }
    if !bounded_at_least_zero(input.expected_version) {
        return Err(invalid("Refresh the policy before changing it."));
    }
    let reason =
        text_ok(&input.reason).ok_or_else(|| invalid("Reason needs at least 3 characters."))?;
    Ok(serde_json::json!({
        "matchingMode": input.matching_mode,
        "expectedVersion": input.expected_version,
        "reason": reason,
    })
    .to_string())
}

pub(crate) fn bill_policy_receipt_of(
    data: &Value,
    input: &BillPolicyInput,
) -> Result<BillPolicyReceipt, SupplyError> {
    let bad = || SupplyError::Unavailable("malformed supplier invoice matching policy receipt".into());
    let item = BillPolicyReceipt {
        id: req_text(data, "id").ok_or_else(bad)?,
        version: req_minor(data, "version").ok_or_else(bad)?,
        matching_mode: req_text(data, "matchingMode").ok_or_else(bad)?,
    };
    let want_version = input.expected_version.checked_add(1).ok_or_else(bad)?;
    if !valid_stock_id(&item.id)
        || item.version != want_version
        || item.matching_mode != input.matching_mode
    {
        return Err(bad());
    }
    Ok(item)
}
