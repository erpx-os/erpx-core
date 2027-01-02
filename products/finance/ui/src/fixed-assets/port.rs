use erpx_client::wire::{command_key as wire_command_key, escape, valid_command_key};
use erpx_client::{Transport, TransportResponse};
use serde_json::Value;

use super::{
    Access, FinanceError, HttpFinancePort, MAX_MINOR, access_of_body, context_user_id,
    data_of, opt_str, payment_create_amount_minor, req_minor, req_text, valid_date,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAsset {
    pub id: String,
    pub asset_number: String,
    pub name: String,
    pub account_id: String,
    pub depreciation_account_id: Option<String>,
    pub depreciation_expense_account_id: Option<String>,
    pub currency: String,
    pub cost_minor: i64,
    pub residual_minor: i64,
    pub useful_life_months: i64,
    pub in_service_date: String,
    pub accumulated_depreciation_minor: i64,
    pub activation_journal_id: Option<String>,
    pub status: String,
    pub created_by: Option<String>,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetPage {
    pub items: Vec<FixedAsset>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetEvent {
    pub id: String,
    pub event_type: String,
    pub asset_version: i64,
    pub actor_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetDepreciation {
    pub id: String,
    pub depreciation_month: String,
    pub amount_minor: i64,
    pub journal_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetDisposal {
    pub id: String,
    pub status: String,
    pub proceeds_minor: i64,
    pub proceeds_account_id: Option<String>,
    pub journal_id: Option<String>,
    pub entry_date: String,
    pub created_by: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetDetail {
    pub asset: FixedAsset,
    pub events: Vec<FixedAssetEvent>,
    pub depreciations: Vec<FixedAssetDepreciation>,
    pub disposals: Vec<FixedAssetDisposal>,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetCreateInput {
    pub asset_number: String,
    pub name: String,
    pub account_id: String,
    pub depreciation_account_id: Option<String>,
    pub depreciation_expense_account_id: Option<String>,
    pub currency: String,
    pub cost: String,
    pub residual: String,
    pub useful_life_months: i64,
    pub in_service_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetEditInput {
    pub create: FixedAssetCreateInput,
    pub expected_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetActivateInput {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
    pub offset_account_id: String,
    pub evidence_ref: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetDepreciateInput {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixedAssetDisposalInput {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
    pub proceeds: String,
    pub proceeds_account_id: Option<String>,
    pub gain_account_id: String,
    pub loss_account_id: String,
    pub evidence_ref: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrittenFixedAsset {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub cost: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedFixedAsset {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DepreciatedFixedAsset {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: String,
    pub amount: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedFixedDisposal {
    pub id: String,
    pub asset_id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedFixedDisposal {
    pub id: String,
    pub asset_id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: Option<String>,
    pub asset_version: Option<i64>,
}

fn fixed_asset_of(row: &Value) -> Option<FixedAsset> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "draft" | "in_service" | "impaired" | "retired") {
        return None;
    }
    let cost = req_minor(row, "cost_minor").filter(|value| (0..=MAX_MINOR).contains(value))?;
    let residual =
        req_minor(row, "residual_minor").filter(|value| (0..=MAX_MINOR).contains(value))?;
    let in_service_date = req_text(row, "in_service_date").filter(|value| valid_date(value))?;
    let currency = req_text(row, "currency").filter(|value| value.chars().count() == 3)?;
    let version = req_minor(row, "version").filter(|value| *value >= 1)?;
    let useful =
        req_minor(row, "useful_life_months").filter(|value| (1..=1200).contains(value))?;
    let accumulated = req_minor(row, "accumulated_depreciation_minor")?;
    if accumulated < 0 || accumulated > MAX_MINOR {
        return None;
    }
    Some(FixedAsset {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        asset_number: req_text(row, "asset_number").filter(|value| !value.is_empty())?,
        name: req_text(row, "name").filter(|value| !value.is_empty())?,
        account_id: req_text(row, "account_id").filter(|value| !value.is_empty())?,
        depreciation_account_id: opt_str(row, "depreciation_account_id")
            .filter(|value| !value.is_empty()),
        depreciation_expense_account_id: opt_str(row, "depreciation_expense_account_id")
            .filter(|value| !value.is_empty()),
        currency,
        cost_minor: cost,
        residual_minor: residual,
        useful_life_months: useful,
        in_service_date,
        accumulated_depreciation_minor: accumulated,
        activation_journal_id: opt_str(row, "activation_journal_id")
            .filter(|value| !value.is_empty()),
        status,
        created_by: opt_str(row, "created_by").filter(|value| !value.is_empty()),
        version,
    })
}

fn fixed_asset_events_of(data: &Value) -> Option<Vec<FixedAssetEvent>> {
    let rows = data.get("events")?.as_array()?;
    rows.iter()
        .map(|row| {
            let event_type = req_text(row, "event_type")?;
            if !matches!(
                event_type.as_str(),
                "created"
                    | "edited"
                    | "cancelled"
                    | "activated"
                    | "depreciated"
                    | "disposal_prepared"
                    | "disposal_cancelled"
                    | "disposed"
            ) {
                return None;
            }
            Some(FixedAssetEvent {
                id: req_text(row, "id").filter(|value| !value.is_empty())?,
                event_type,
                asset_version: req_minor(row, "asset_version").filter(|value| *value >= 1)?,
                actor_id: req_text(row, "actor_id").filter(|value| !value.is_empty())?,
            })
        })
        .collect()
}

fn fixed_asset_depreciations_of(data: &Value) -> Option<Vec<FixedAssetDepreciation>> {
    let rows = data.get("depreciations")?.as_array()?;
    rows.iter()
        .map(|row| {
            let month = req_text(row, "depreciation_month")?;
            let valid_month = month.len() == 7
                && month.as_bytes()[4] == b'-'
                && month[..4].bytes().all(|byte| byte.is_ascii_digit())
                && month[5..]
                    .parse::<i64>()
                    .is_ok_and(|value| (1..=12).contains(&value));
            if !valid_month {
                return None;
            }
            Some(FixedAssetDepreciation {
                id: req_text(row, "id").filter(|value| !value.is_empty())?,
                depreciation_month: month,
                amount_minor: req_minor(row, "amount_minor")
                    .filter(|value| *value > 0)?,
                journal_id: req_text(row, "journal_id").filter(|value| !value.is_empty())?,
            })
        })
        .collect()
}

fn fixed_asset_disposals_of(data: &Value) -> Option<Vec<FixedAssetDisposal>> {
    let rows = data.get("disposals")?.as_array()?;
    rows.iter()
        .map(|row| {
            let status = req_text(row, "status")?;
            if !matches!(status.as_str(), "draft" | "posted" | "cancelled") {
                return None;
            }
            let proceeds = req_minor(row, "proceeds_minor")?;
            let proceeds_account_id =
                opt_str(row, "proceeds_account_id").filter(|value| !value.is_empty());
            if proceeds < 0 || (proceeds > 0 && proceeds_account_id.is_none()) {
                return None;
            }
            Some(FixedAssetDisposal {
                id: req_text(row, "id").filter(|value| !value.is_empty())?,
                status,
                proceeds_minor: proceeds,
                proceeds_account_id,
                journal_id: opt_str(row, "journal_id").filter(|value| !value.is_empty()),
                entry_date: req_text(row, "entry_date").filter(|value| valid_date(value))?,
                created_by: req_text(row, "created_by").filter(|value| !value.is_empty())?,
                version: req_minor(row, "version").filter(|value| *value >= 1)?,
            })
        })
        .collect()
}

fn written_fixed_asset_of(
    data: &Value,
    created: bool,
    expected_version: i64,
) -> Result<WrittenFixedAsset, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed fixed asset write".into());
    let written = WrittenFixedAsset {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        cost: req_text(data, "cost")
            .filter(|value| payment_create_amount_minor(value).is_some_and(|minor| minor > 0))
            .ok_or_else(malformed)?,
    };
    let wanted = if created {
        1
    } else {
        expected_version.checked_add(1).ok_or_else(malformed)?
    };
    if written.status != "draft" || written.version != wanted {
        return Err(malformed());
    }
    Ok(written)
}

fn decided_fixed_asset_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    want_status: &str,
    want_journal: bool,
) -> Result<DecidedFixedAsset, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed fixed asset decision".into());
    let decided = DecidedFixedAsset {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        journal_id: opt_str(data, "journalId").filter(|value| !value.is_empty()),
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if decided.id != id
        || decided.status != want_status
        || decided.version != wanted
        || (want_journal && decided.journal_id.is_none())
    {
        return Err(malformed());
    }
    Ok(decided)
}

fn depreciated_fixed_asset_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<DepreciatedFixedAsset, FinanceError> {
    let malformed =
        || FinanceError::Unavailable("malformed fixed asset depreciation".into());
    let posted = DepreciatedFixedAsset {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        journal_id: req_text(data, "journalId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        amount: req_text(data, "amount")
            .filter(|value| payment_create_amount_minor(value).is_some_and(|minor| minor > 0))
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if posted.id != id || posted.status != "posted" || posted.version != wanted {
        return Err(malformed());
    }
    Ok(posted)
}

fn prepared_fixed_disposal_of(
    data: &Value,
    asset_id: &str,
) -> Result<PreparedFixedDisposal, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared fixed disposal".into());
    let prepared = PreparedFixedDisposal {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        asset_id: req_text(data, "assetId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version").filter(|value| *value >= 1).ok_or_else(malformed)?,
    };
    if prepared.asset_id != asset_id || prepared.status != "draft" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn decided_fixed_disposal_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    post: bool,
) -> Result<DecidedFixedDisposal, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed fixed disposal decision".into());
    let decided = DecidedFixedDisposal {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        asset_id: req_text(data, "assetId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        journal_id: opt_str(data, "journalId").filter(|value| !value.is_empty()),
        asset_version: match data.get("assetVersion") {
            None | Some(Value::Null) => None,
            Some(value) => Some(
                value
                    .as_i64()
                    .filter(|number| *number >= 1)
                    .ok_or_else(malformed)?,
            ),
        },
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let want_status = if post { "posted" } else { "cancelled" };
    if decided.id != id || decided.status != want_status || decided.version != wanted {
        return Err(malformed());
    }
    if post && (decided.journal_id.is_none() || decided.asset_version.is_none()) {
        return Err(malformed());
    }
    Ok(decided)
}

fn fixed_text_ok(value: &str, max: usize) -> bool {
    (1..=max).contains(&value.trim().encode_utf16().count())
}

fn fixed_account_ok(value: &Option<String>) -> bool {
    value
        .as_ref()
        .is_none_or(|text| !text.trim().is_empty() && text.trim().encode_utf16().count() <= 128)
}

pub fn validate_fixed_asset_create(input: &FixedAssetCreateInput) -> Result<(), String> {
    if !fixed_text_ok(&input.asset_number, 64) {
        return Err("Enter an asset number of at most 64 characters.".into());
    }
    if !fixed_text_ok(&input.name, 200) {
        return Err("Enter an asset name of at most 200 characters.".into());
    }
    if input.account_id.trim().is_empty() {
        return Err("Choose the acquisition cost account.".into());
    }
    if !fixed_account_ok(&input.depreciation_account_id)
        || !fixed_account_ok(&input.depreciation_expense_account_id)
    {
        return Err("Choose the depreciation accounts, or leave them unset.".into());
    }
    if let Some(text) = &input.depreciation_account_id {
        if text.trim() == input.account_id.trim() {
            return Err("The accumulated depreciation account must differ from the cost account.".into());
        }
    }
    if let Some(text) = &input.depreciation_expense_account_id {
        if text.trim() == input.account_id.trim()
            || input.depreciation_account_id.as_ref().is_some_and(|acc| {
                acc.trim() == text.trim()
            })
        {
            return Err("The depreciation expense account must differ from the other asset accounts.".into());
        }
    }
    let currency = input.currency.trim();
    if currency.chars().count() != 3 || !currency.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err("Use a three-letter currency code.".into());
    }
    let cost = payment_create_amount_minor(&input.cost)
        .filter(|minor| *minor > 0)
        .ok_or_else(|| {
            "Enter a cost greater than zero, with at most two decimal places.".to_owned()
        })?;
    let residual = payment_create_amount_minor(&input.residual).ok_or_else(|| {
        "Enter a residual value of zero or more, with at most two decimal places.".to_owned()
    })?;
    if residual > cost {
        return Err("The residual value cannot exceed the cost.".into());
    }
    if !(1..=1200).contains(&input.useful_life_months) {
        return Err("Use a useful life between 1 and 1,200 months.".into());
    }
    if !valid_date(input.in_service_date.trim()) {
        return Err("Choose a valid in-service date.".into());
    }
    Ok(())
}

fn fixed_asset_create_value(input: &FixedAssetCreateInput) -> Value {
    let mut body = serde_json::json!({
        "assetNumber": input.asset_number.trim(),
        "name": input.name.trim(),
        "accountId": input.account_id.trim(),
        "currency": input.currency.trim().to_uppercase(),
        "cost": input.cost.trim(),
        "residual": input.residual.trim(),
        "usefulLifeMonths": input.useful_life_months,
        "inServiceDate": input.in_service_date.trim(),
    });
    if let Some(value) = &input.depreciation_account_id {
        body["depreciationAccountId"] = Value::String(value.trim().to_owned());
    }
    if let Some(value) = &input.depreciation_expense_account_id {
        body["depreciationExpenseAccountId"] = Value::String(value.trim().to_owned());
    }
    body
}

pub fn fixed_asset_create_body(input: &FixedAssetCreateInput) -> Result<String, String> {
    validate_fixed_asset_create(input)?;
    Ok(fixed_asset_create_value(input).to_string())
}

pub fn validate_fixed_asset_edit(input: &FixedAssetEditInput) -> Result<(), String> {
    validate_fixed_asset_create(&input.create)?;
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the asset, then edit it again.".into());
    }
    if !(3..=2000).contains(&input.reason.trim().encode_utf16().count()) {
        return Err("Give a revision reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn fixed_asset_edit_body(input: &FixedAssetEditInput) -> Result<String, String> {
    validate_fixed_asset_edit(input)?;
    let mut body = fixed_asset_create_value(&input.create);
    body["expectedVersion"] = Value::from(input.expected_version);
    body["reason"] = Value::String(input.reason.trim().to_owned());
    Ok(body.to_string())
}

pub fn validate_fixed_asset_decision(
    expected_version: i64,
    reason: &str,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the asset, then decide it again.".into());
    }
    if !(3..=2000).contains(&reason.trim().encode_utf16().count()) {
        return Err("Give a decision reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn fixed_asset_decision_body(
    expected_version: i64,
    reason: &str,
) -> Result<String, String> {
    validate_fixed_asset_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn validate_fixed_asset_activate(
    input: &FixedAssetActivateInput,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the asset, then recognize it again.".into());
    }
    if input.period_id.trim().is_empty() {
        return Err("Choose the open accounting period.".into());
    }
    if !valid_date(input.entry_date.trim()) {
        return Err("Choose a valid entry date.".into());
    }
    if input.offset_account_id.trim().is_empty() {
        return Err("Choose the acquisition offset account.".into());
    }
    if !(3..=2000).contains(&input.evidence_ref.trim().encode_utf16().count()) {
        return Err("Give acquisition evidence of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn fixed_asset_activate_body(
    input: &FixedAssetActivateInput,
) -> Result<String, String> {
    validate_fixed_asset_activate(input)?;
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "periodId": input.period_id.trim(),
        "entryDate": input.entry_date.trim(),
        "offsetAccountId": input.offset_account_id.trim(),
        "evidenceRef": input.evidence_ref.trim(),
    })
    .to_string())
}

pub fn validate_fixed_asset_depreciate(
    input: &FixedAssetDepreciateInput,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the asset, then post depreciation again.".into());
    }
    if input.period_id.trim().is_empty() {
        return Err("Choose the open accounting period.".into());
    }
    if !valid_date(input.entry_date.trim()) {
        return Err("Choose a valid entry date.".into());
    }
    Ok(())
}

pub fn fixed_asset_depreciate_body(
    input: &FixedAssetDepreciateInput,
) -> Result<String, String> {
    validate_fixed_asset_depreciate(input)?;
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "periodId": input.period_id.trim(),
        "entryDate": input.entry_date.trim(),
    })
    .to_string())
}

pub fn validate_fixed_asset_disposal(
    input: &FixedAssetDisposalInput,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the asset, then prepare the disposal again.".into());
    }
    if input.period_id.trim().is_empty() {
        return Err("Choose the open accounting period.".into());
    }
    if !valid_date(input.entry_date.trim()) {
        return Err("Choose a valid entry date.".into());
    }
    let proceeds = payment_create_amount_minor(&input.proceeds).ok_or_else(|| {
        "Enter disposal proceeds of zero or more, with at most two decimal places.".to_owned()
    })?;
    if proceeds > 0
        && input.proceeds_account_id.as_ref().is_none_or(|text| text.trim().is_empty())
    {
        return Err("Positive proceeds need a destination account.".into());
    }
    if input.gain_account_id.trim().is_empty() {
        return Err("Choose the gain account.".into());
    }
    if input.loss_account_id.trim().is_empty() {
        return Err("Choose the loss account.".into());
    }
    if !(3..=2000).contains(&input.evidence_ref.trim().encode_utf16().count()) {
        return Err("Give disposal evidence of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn fixed_asset_disposal_body(
    input: &FixedAssetDisposalInput,
) -> Result<String, String> {
    validate_fixed_asset_disposal(input)?;
    let mut body = serde_json::json!({
        "expectedVersion": input.expected_version,
        "periodId": input.period_id.trim(),
        "entryDate": input.entry_date.trim(),
        "proceeds": input.proceeds.trim(),
        "gainAccountId": input.gain_account_id.trim(),
        "lossAccountId": input.loss_account_id.trim(),
        "evidenceRef": input.evidence_ref.trim(),
    });
    if let Some(value) = &input.proceeds_account_id {
        if !value.trim().is_empty() {
            body["proceedsAccountId"] = Value::String(value.trim().to_owned());
        }
    }
    Ok(body.to_string())
}

pub(super) fn fixed_nonce_key(prefix: &str, nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key(prefix, &[nonce]))
}

pub fn fixed_asset_create_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-asset-create", nonce)
}

pub fn fixed_asset_edit_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-asset-edit", nonce)
}

pub fn fixed_asset_cancel_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-asset-cancel", nonce)
}

pub fn fixed_asset_activate_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-asset-activate", nonce)
}

pub fn fixed_asset_depreciate_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-asset-depreciate", nonce)
}

pub fn fixed_disposal_prepare_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-asset-disposal-prepare", nonce)
}

pub fn fixed_disposal_decision_key(post: bool, nonce: &str) -> Option<String> {
    fixed_nonce_key(
        if post {
            "finance-asset-disposal-post"
        } else {
            "finance-asset-disposal-cancel"
        },
        nonce,
    )
}

impl<T: Transport> HttpFinancePort<T> {
    pub(super) fn fixed_asset_page(&self) -> Result<FixedAssetPage, FinanceError> {
        let reply = self.get("/assets")?;
        let data = data_of(&reply.body)?;
        let rows = data
            .as_array()
            .ok_or_else(|| FinanceError::Unavailable("missing fixed asset list".into()))?;
        let items = rows
            .iter()
            .map(|row| {
                fixed_asset_of(row)
                    .ok_or_else(|| FinanceError::Unavailable("malformed fixed asset row".into()))
            })
            .collect::<Result<Vec<FixedAsset>, FinanceError>>()?;
        Ok(FixedAssetPage {
            items,
            access: access_of_body(&reply.body).unwrap_or_default(),
        })
    }

    pub(super) fn fixed_asset_detail(
        &self,
        id: &str,
    ) -> Result<Option<FixedAssetDetail>, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("fixed asset id is required".into()));
        }
        let suffix = format!("/assets/{}", escape(id));
        let Some(reply) = self.get_opt(&suffix, &["ASSET_NOT_FOUND"])? else {
            return Ok(None);
        };
        let data = data_of(&reply.body)?;
        let malformed = || FinanceError::Unavailable("malformed fixed asset detail".into());
        let asset_row = data
            .get("asset")
            .ok_or_else(malformed)?;
        let asset = fixed_asset_of(asset_row).ok_or_else(malformed)?;
        if asset.id != id {
            return Err(malformed());
        }
        let events = fixed_asset_events_of(&data).ok_or_else(malformed)?;
        let depreciations = fixed_asset_depreciations_of(&data).ok_or_else(malformed)?;
        let disposals = fixed_asset_disposals_of(&data).ok_or_else(malformed)?;
        Ok(Some(FixedAssetDetail {
            asset,
            events,
            depreciations,
            disposals,
            access: access_of_body(&reply.body).unwrap_or_default(),
            viewer_id: context_user_id(&reply.body),
        }))
    }

    pub(super) fn fixed_asset_post(
        &self,
        suffix: &str,
        body: &str,
        key: &str,
    ) -> Result<TransportResponse, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        self.post(suffix, body, &extra)
    }

    pub(super) fn create_fixed_asset_record(
        &self,
        input: &FixedAssetCreateInput,
        key: &str,
    ) -> Result<WrittenFixedAsset, FinanceError> {
        let body = fixed_asset_create_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.fixed_asset_post("/assets", &body, key)?;
        written_fixed_asset_of(&data_of(&reply.body)?, true, 0)
    }

    pub(super) fn edit_fixed_asset_record(
        &self,
        id: &str,
        input: &FixedAssetEditInput,
        key: &str,
    ) -> Result<WrittenFixedAsset, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("fixed asset id is required".into()));
        }
        let body = fixed_asset_edit_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/assets/{}/edit", escape(id));
        let reply = self.fixed_asset_post(&suffix, &body, key)?;
        written_fixed_asset_of(&data_of(&reply.body)?, false, input.expected_version)
            .and_then(|written| {
                if written.id == id {
                    Ok(written)
                } else {
                    Err(FinanceError::Unavailable(
                        "malformed fixed asset edit".into(),
                    ))
                }
            })
    }

    pub(super) fn cancel_fixed_asset_record(
        &self,
        id: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedFixedAsset, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("fixed asset id is required".into()));
        }
        let body = fixed_asset_decision_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!("/assets/{}/cancel", escape(id));
        let reply = self.fixed_asset_post(&suffix, &body, key)?;
        decided_fixed_asset_of(&data_of(&reply.body)?, id, expected_version, "retired", false)
    }

    pub(super) fn activate_fixed_asset_record(
        &self,
        id: &str,
        input: &FixedAssetActivateInput,
        key: &str,
    ) -> Result<DecidedFixedAsset, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("fixed asset id is required".into()));
        }
        let body = fixed_asset_activate_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/assets/{}/activate", escape(id));
        let reply = self.fixed_asset_post(&suffix, &body, key)?;
        decided_fixed_asset_of(
            &data_of(&reply.body)?,
            id,
            input.expected_version,
            "in_service",
            true,
        )
    }

    pub(super) fn depreciate_fixed_asset_record(
        &self,
        id: &str,
        input: &FixedAssetDepreciateInput,
        key: &str,
    ) -> Result<DepreciatedFixedAsset, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("fixed asset id is required".into()));
        }
        let body = fixed_asset_depreciate_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/assets/{}/depreciate", escape(id));
        let reply = self.fixed_asset_post(&suffix, &body, key)?;
        depreciated_fixed_asset_of(&data_of(&reply.body)?, id, input.expected_version)
    }

    pub(super) fn prepare_fixed_disposal_record(
        &self,
        id: &str,
        input: &FixedAssetDisposalInput,
        key: &str,
    ) -> Result<PreparedFixedDisposal, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("fixed asset id is required".into()));
        }
        let body = fixed_asset_disposal_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/assets/{}/disposals", escape(id));
        let reply = self.fixed_asset_post(&suffix, &body, key)?;
        prepared_fixed_disposal_of(&data_of(&reply.body)?, id)
    }

    pub(super) fn decide_fixed_disposal_record(
        &self,
        id: &str,
        post: bool,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedFixedDisposal, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("fixed disposal id is required".into()));
        }
        let body = fixed_asset_decision_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!(
            "/asset-disposals/{}/{}",
            escape(id),
            if post { "post" } else { "cancel" }
        );
        let reply = self.fixed_asset_post(&suffix, &body, key)?;
        decided_fixed_disposal_of(&data_of(&reply.body)?, id, expected_version, post)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::FinancePort;
    use erpx_client::wire::valid_command_key;
    use erpx_client::{Transport, TransportResponse};

    struct Fake {
        status: u16,
        body: String,
        seen: std::sync::Arc<std::sync::Mutex<Vec<(String, String, String)>>>,
    }

    impl Transport for Fake {
        fn get(
            &self,
            _url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            Err("get is not used here".into())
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
                .map(|(_, value)| value.clone())
                .unwrap_or_default();
            self.seen
                .lock()
                .expect("lock")
                .push((url.to_owned(), body.to_owned(), key));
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
            Err("patch is not used here".into())
        }
    }

    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        use std::task::{Context as TaskContext, Poll, Waker};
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

    struct QueueFake {
        replies: std::sync::Arc<
            std::sync::Mutex<std::collections::VecDeque<Result<TransportResponse, String>>>,
        >,
        seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl Transport for QueueFake {
        fn get(
            &self,
            url: &str,
            _headers: &[(String, String)],
        ) -> Result<TransportResponse, String> {
            self.seen.lock().expect("lock").push(url.to_owned());
            self.replies
                .lock()
                .expect("lock")
                .pop_front()
                .unwrap_or_else(|| Err("no reply queued".into()))
        }

        fn post(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("post is not used here".into())
        }

        fn patch(
            &self,
            _url: &str,
            _headers: &[(String, String)],
            _body: &str,
        ) -> Result<TransportResponse, String> {
            Err("patch is not used here".into())
        }
    }

    fn reply(body: &str) -> Result<TransportResponse, String> {
        Ok(TransportResponse {
            status: 200,
            body: body.to_owned(),
        })
    }

    fn err_reply(status: u16, code: &str, message: &str) -> Result<TransportResponse, String> {
        Ok(TransportResponse {
            status,
            body: serde_json::json!({"error": {"code": code, "message": message}}).to_string(),
        })
    }

    fn get_port(
        replies: Vec<Result<TransportResponse, String>>,
    ) -> (
        HttpFinancePort<QueueFake>,
        std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    ) {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            QueueFake {
                replies: std::sync::Arc::new(std::sync::Mutex::new(replies.into_iter().collect())),
                seen: seen.clone(),
            },
        );
        (port, seen)
    }

    fn fixed_asset_row(id: &str) -> Value {
        serde_json::json!({
            "id": id,
            "asset_number": "FA-1",
            "name": "Delivery van",
            "account_id": "acct-cost",
            "depreciation_account_id": "acct-accum",
            "depreciation_expense_account_id": "acct-expense",
            "currency": "THB",
            "cost_minor": 120000,
            "residual_minor": 10000,
            "useful_life_months": 60,
            "in_service_date": "2026-01-01",
            "accumulated_depreciation_minor": 0,
            "activation_journal_id": null,
            "status": "draft",
            "created_by": "user-1",
            "version": 1
        })
    }

    fn fixed_asset_create_input() -> FixedAssetCreateInput {
        FixedAssetCreateInput {
            asset_number: "FA-1".to_owned(),
            name: "Delivery van".to_owned(),
            account_id: "acct-cost".to_owned(),
            depreciation_account_id: Some("acct-accum".to_owned()),
            depreciation_expense_account_id: Some("acct-expense".to_owned()),
            currency: "thb".to_owned(),
            cost: "1200.00".to_owned(),
            residual: "100.00".to_owned(),
            useful_life_months: 60,
            in_service_date: "2026-01-01".to_owned(),
        }
    }

    #[test]
    fn fixed_asset_create_validates_server_rules() {
        assert!(validate_fixed_asset_create(&fixed_asset_create_input()).is_ok());
        let mut no_number = fixed_asset_create_input();
        no_number.asset_number = "  ".to_owned();
        assert!(validate_fixed_asset_create(&no_number).is_err());
        let mut long_name = fixed_asset_create_input();
        long_name.name = "x".repeat(201);
        assert!(validate_fixed_asset_create(&long_name).is_err());
        let mut same_accum = fixed_asset_create_input();
        same_accum.depreciation_account_id = Some("acct-cost".to_owned());
        assert!(validate_fixed_asset_create(&same_accum).is_err());
        let mut same_expense = fixed_asset_create_input();
        same_expense.depreciation_expense_account_id = Some("acct-accum".to_owned());
        assert!(validate_fixed_asset_create(&same_expense).is_err());
        let mut bad_currency = fixed_asset_create_input();
        bad_currency.currency = "TH".to_owned();
        assert!(validate_fixed_asset_create(&bad_currency).is_err());
        let mut zero_cost = fixed_asset_create_input();
        zero_cost.cost = "0.00".to_owned();
        assert!(validate_fixed_asset_create(&zero_cost).is_err());
        let mut scale = fixed_asset_create_input();
        scale.cost = "1.234".to_owned();
        assert!(validate_fixed_asset_create(&scale).is_err());
        let mut residual_over = fixed_asset_create_input();
        residual_over.residual = "1200.01".to_owned();
        assert!(validate_fixed_asset_create(&residual_over).is_err());
        let mut life = fixed_asset_create_input();
        life.useful_life_months = 1201;
        assert!(validate_fixed_asset_create(&life).is_err());
        let mut bad_date = fixed_asset_create_input();
        bad_date.in_service_date = "2026-02-30".to_owned();
        assert!(validate_fixed_asset_create(&bad_date).is_err());
        let mut no_accounts = fixed_asset_create_input();
        no_accounts.depreciation_account_id = None;
        no_accounts.depreciation_expense_account_id = None;
        assert!(validate_fixed_asset_create(&no_accounts).is_ok());
    }

    #[test]
    fn fixed_asset_bodies_and_keys_are_exact() {
        assert_eq!(
            fixed_asset_create_body(&fixed_asset_create_input()).expect("body"),
            r#"{"accountId":"acct-cost","assetNumber":"FA-1","cost":"1200.00","currency":"THB","depreciationAccountId":"acct-accum","depreciationExpenseAccountId":"acct-expense","inServiceDate":"2026-01-01","name":"Delivery van","residual":"100.00","usefulLifeMonths":60}"#
        );
        let edit = FixedAssetEditInput {
            create: fixed_asset_create_input(),
            expected_version: 2,
            reason: "Correct the van name".to_owned(),
        };
        assert_eq!(
            fixed_asset_edit_body(&edit).expect("body"),
            r#"{"accountId":"acct-cost","assetNumber":"FA-1","cost":"1200.00","currency":"THB","depreciationAccountId":"acct-accum","depreciationExpenseAccountId":"acct-expense","expectedVersion":2,"inServiceDate":"2026-01-01","name":"Delivery van","reason":"Correct the van name","residual":"100.00","usefulLifeMonths":60}"#
        );
        assert_eq!(
            fixed_asset_decision_body(3, "  Abandon this draft  ").expect("body"),
            r#"{"expectedVersion":3,"reason":"Abandon this draft"}"#
        );
        assert!(fixed_asset_decision_body(0, "Abandon this draft").is_err());
        assert!(fixed_asset_decision_body(3, "no").is_err());
        let activate = FixedAssetActivateInput {
            expected_version: 1,
            period_id: "period-1".to_owned(),
            entry_date: "2026-01-01".to_owned(),
            offset_account_id: "acct-offset".to_owned(),
            evidence_ref: "Invoice INV-9 reviewed".to_owned(),
        };
        assert_eq!(
            fixed_asset_activate_body(&activate).expect("body"),
            r#"{"entryDate":"2026-01-01","evidenceRef":"Invoice INV-9 reviewed","expectedVersion":1,"offsetAccountId":"acct-offset","periodId":"period-1"}"#
        );
        let disposal = FixedAssetDisposalInput {
            expected_version: 4,
            period_id: "period-2".to_owned(),
            entry_date: "2026-06-01".to_owned(),
            proceeds: "10.00".to_owned(),
            proceeds_account_id: None,
            gain_account_id: "acct-gain".to_owned(),
            loss_account_id: "acct-loss".to_owned(),
            evidence_ref: "Scrap certificate 7".to_owned(),
        };
        assert!(fixed_asset_disposal_body(&disposal).is_err());
        let mut zero_proceeds = disposal.clone();
        zero_proceeds.proceeds = "0".to_owned();
        assert_eq!(
            fixed_asset_disposal_body(&zero_proceeds).expect("body"),
            r#"{"entryDate":"2026-06-01","evidenceRef":"Scrap certificate 7","expectedVersion":4,"gainAccountId":"acct-gain","lossAccountId":"acct-loss","periodId":"period-2","proceeds":"0"}"#
        );
        for key in [
            fixed_asset_create_key("0123456789abcdef0123456789abcdef"),
            fixed_asset_edit_key("0123456789abcdef0123456789abcdef"),
            fixed_asset_cancel_key("0123456789abcdef0123456789abcdef"),
            fixed_asset_activate_key("0123456789abcdef0123456789abcdef"),
            fixed_asset_depreciate_key("0123456789abcdef0123456789abcdef"),
            fixed_disposal_prepare_key("0123456789abcdef0123456789abcdef"),
            fixed_disposal_decision_key(true, "0123456789abcdef0123456789abcdef"),
            fixed_disposal_decision_key(false, "0123456789abcdef0123456789abcdef"),
        ] {
            let key = key.expect("key");
            assert!(valid_command_key(&key), "{key}");
        }
        assert_eq!(fixed_asset_create_key("short"), None);
        assert_eq!(fixed_disposal_decision_key(true, "short"), None);
    }

    #[test]
    fn fixed_asset_parser_requires_row_shape() {
        let asset = fixed_asset_of(&fixed_asset_row("asset-1")).expect("asset");
        assert_eq!(asset.asset_number, "FA-1");
        assert_eq!(asset.cost_minor, 120000);
        assert_eq!(asset.depreciation_account_id.as_deref(), Some("acct-accum"));
        assert_eq!(asset.activation_journal_id, None);
        assert_eq!(asset.created_by.as_deref(), Some("user-1"));
        let mut bad_status = fixed_asset_row("asset-1");
        bad_status["status"] = Value::String("sold".to_owned());
        assert!(fixed_asset_of(&bad_status).is_none());
        let mut no_version = fixed_asset_row("asset-1");
        no_version.as_object_mut().expect("object").remove("version");
        assert!(fixed_asset_of(&no_version).is_none());
        let mut bad_date = fixed_asset_row("asset-1");
        bad_date["in_service_date"] = Value::String("2026-13-01".to_owned());
        assert!(fixed_asset_of(&bad_date).is_none());
        let written = written_fixed_asset_of(
            &serde_json::json!({"id":"asset-1","status":"draft","version":1,"cost":"1200.00"}),
            true,
            0,
        )
        .expect("written");
        assert_eq!(written.cost, "1200.00");
        assert!(written_fixed_asset_of(
            &serde_json::json!({"id":"asset-1","status":"in_service","version":1,"cost":"1200.00"}),
            true,
            0,
        )
        .is_err());
        assert!(written_fixed_asset_of(
            &serde_json::json!({"id":"asset-1","status":"draft","version":3,"cost":"1200.00"}),
            false,
            1,
        )
        .is_err());
    }

    #[test]
    fn create_fixed_asset_posts_exact_shape_with_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"cost":"1200.00","id":"asset-1","status":"draft","version":1},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = fixed_asset_create_key("0123456789abcdef0123456789abcdef").expect("key");
        let created =
            run(port.create_fixed_asset(&fixed_asset_create_input(), &key)).expect("created");
        assert_eq!(created.id, "asset-1");
        assert_eq!(created.version, 1);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/assets"));
        assert_eq!(
            calls[0].1,
            r#"{"accountId":"acct-cost","assetNumber":"FA-1","cost":"1200.00","currency":"THB","depreciationAccountId":"acct-accum","depreciationExpenseAccountId":"acct-expense","inServiceDate":"2026-01-01","name":"Delivery van","residual":"100.00","usefulLifeMonths":60}"#
        );
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn cancel_fixed_asset_rejects_bad_reason_without_posting() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 409,
                body: r#"{"error":{"code":"ASSET_NOT_DRAFT","message":"Only drafts cancel."},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = fixed_asset_cancel_key("0123456789abcdef0123456789abcdef").expect("key");
        let err = run(port.cancel_fixed_asset("asset-1", 1, "no", &key)).expect_err("short");
        assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
        assert!(seen.lock().expect("lock").is_empty());
        let decided = run(port.cancel_fixed_asset(
            "asset-1",
            1,
            "Abandon this draft",
            &key,
        ));
        assert_eq!(
            decided.expect_err("conflict"),
            FinanceError::Conflict("Only drafts cancel.".to_owned())
        );
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/assets/asset-1/cancel"));
        assert_eq!(calls[0].1, r#"{"expectedVersion":1,"reason":"Abandon this draft"}"#);
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn list_fixed_assets_parses_bare_array_with_access() {
        let body = serde_json::json!({
            "data": [fixed_asset_row("asset-1"), fixed_asset_row("asset-2")],
            "context": {"permissions": ["finance.read", "finance.write"], "role": "accountant"}
        })
        .to_string();
        let (port, seen) = get_port(vec![reply(&body)]);
        let page = run(port.list_fixed_assets()).expect("page");
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[1].id, "asset-2");
        assert!(page.access.can_write());
        assert_eq!(page.access.role.as_deref(), Some("accountant"));
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].ends_with("/finance/assets"));
    }

    #[test]
    fn fixed_asset_detail_parses_history_and_viewer() {
        let body = serde_json::json!({
            "data": {
                "asset": fixed_asset_row("asset-1"),
                "events": [{"id":"ev-1","event_type":"created","asset_version":1,"actor_id":"user-1"}],
                "depreciations": [],
                "disposals": [{"id":"disp-1","status":"draft","proceeds_minor":0,"proceeds_account_id":null,"journal_id":null,"entry_date":"2026-06-01","created_by":"user-2","version":1}]
            },
            "context": {"permissions": ["finance.read"], "userId": "user-9"}
        })
        .to_string();
        let (port, seen) = get_port(vec![reply(&body)]);
        let detail = run(port.get_fixed_asset_detail("asset-1"))
            .expect("read")
            .expect("found");
        assert_eq!(detail.asset.id, "asset-1");
        assert_eq!(detail.events.len(), 1);
        assert_eq!(detail.events[0].event_type, "created");
        assert_eq!(detail.disposals.len(), 1);
        assert_eq!(detail.disposals[0].created_by, "user-2");
        assert_eq!(detail.viewer_id.as_deref(), Some("user-9"));
        assert!(detail.access.read);
        assert!(!detail.access.can_write());
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/assets/asset-1"));
    }

    #[test]
    fn fixed_asset_detail_not_found_code_is_none_and_generic_404_errors() {
        let (port, _seen) = get_port(vec![err_reply(404, "ASSET_NOT_FOUND", "Asset not found.")]);
        assert_eq!(run(port.get_fixed_asset_detail("asset-1")).expect("read"), None);
        let (port, _seen) = get_port(vec![err_reply(404, "NOT_FOUND", "Not found.")]);
        assert_eq!(
            run(port.get_fixed_asset_detail("asset-1")).expect_err("generic"),
            FinanceError::NotFound
        );
        let (port, seen) = get_port(vec![]);
        let err = run(port.get_fixed_asset_detail("  ")).expect_err("empty");
        assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
        assert!(seen.lock().expect("lock").is_empty());
    }
}
