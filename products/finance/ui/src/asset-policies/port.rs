use erpx_client::wire::{command_key as wire_command_key, escape, valid_command_key};
use erpx_client::Transport;
use serde_json::Value;

use super::{
    Access, FinanceError, HttpFinancePort, PeriodRef, access_of_body, context_user_id, data_of,
    opt_text, req_minor, req_text, rows_of, valid_date,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetBookTerms {
    pub chart_id: String,
    pub method: String,
    pub annual_rate_bps: Option<i64>,
    pub total_units: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyContent {
    pub asset_id: String,
    pub books: Vec<AssetBookTerms>,
    pub dimensions: Vec<(String, String)>,
}

impl AssetPolicyContent {
    pub fn uses_units(&self) -> bool {
        self.books
            .iter()
            .any(|book| book.method == "units_of_production")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyBasisBook {
    pub chart_id: String,
    pub accumulated: String,
    pub units: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyBasis {
    pub ordinal: i64,
    pub through_date: String,
    pub books: Vec<AssetPolicyBasisBook>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicy {
    pub id: String,
    pub asset_id: String,
    pub parent_id: Option<String>,
    pub version: i64,
    pub status: String,
    pub content: AssetPolicyContent,
    pub source_hash: String,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub reason: String,
    pub basis: Option<AssetPolicyBasis>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetRef {
    pub id: String,
    pub asset_number: String,
    pub name: String,
    pub chart_id: String,
    pub currency: String,
    pub status: String,
    pub version: i64,
    pub in_service_date: String,
    pub accumulated_depreciation_minor: i64,
    pub completed_depreciation_months: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetBook {
    pub id: String,
    pub name: String,
    pub primary_chart_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyRunBook {
    pub chart_id: String,
    pub amount: String,
    pub accumulated: String,
    pub units: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyRunResult {
    pub ordinal: i64,
    pub units: i64,
    pub books: Vec<AssetPolicyRunBook>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyRun {
    pub id: String,
    pub asset_id: String,
    pub policy_id: String,
    pub ordinal: i64,
    pub entry_date: String,
    pub version: i64,
    pub status: String,
    pub result: AssetPolicyRunResult,
    pub journal_ids: Vec<String>,
    pub reversal_ids: Vec<String>,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyWorkspace {
    pub policies: Vec<AssetPolicy>,
    pub runs: Vec<AssetPolicyRun>,
    pub assets: Vec<AssetRef>,
    pub books: Vec<AssetBook>,
    pub periods: Vec<PeriodRef>,
    pub access: Access,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyRunDetail {
    pub run: AssetPolicyRun,
    pub policy: AssetPolicy,
    pub access: Access,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssetPolicyRunDetailOutcome {
    Found(AssetPolicyRunDetail),
    Missing,
    Denied,
    Duplicate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyDetail {
    pub policy: AssetPolicy,
    pub runs: Vec<AssetPolicyRun>,
    pub access: Access,
    pub current_user_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AssetPolicyDetailOutcome {
    Found(AssetPolicyDetail),
    Missing,
    Denied,
    Duplicate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyBookInput {
    pub chart_id: String,
    pub method: String,
    pub annual_rate_bps: Option<i64>,
    pub total_units: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyPrepareInput {
    pub asset_id: String,
    pub expected_version: i64,
    pub parent_id: Option<String>,
    pub parent_version: Option<i64>,
    pub effective_date: Option<String>,
    pub adopt_legacy: Option<bool>,
    pub books: Vec<AssetPolicyBookInput>,
    pub dimensions: Vec<(String, String)>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyRunInput {
    pub expected_version: i64,
    pub period_id: String,
    pub entry_date: String,
    pub depreciation_month: Option<String>,
    pub units: i64,
    pub usage_evidence: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetPolicyReversalInput {
    pub expected_version: i64,
    pub reason: String,
    pub period_id: String,
    pub entry_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedAssetPolicy {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedAssetPolicy {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedAssetPolicyRun {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub result: AssetPolicyRunResult,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedAssetPolicyRun {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReversedAssetPolicyRun {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub reversal_journal_ids: Vec<String>,
}

pub fn asset_policy_action(action: &str) -> Option<&'static str> {
    match action.trim() {
        "approve" => Some("approve"),
        "reject" => Some("reject"),
        _ => None,
    }
}

pub fn asset_run_action(action: &str) -> Option<&'static str> {
    match action.trim() {
        "post" => Some("post"),
        "reject" => Some("reject"),
        _ => None,
    }
}

fn asset_terms_of(value: &Value) -> Option<AssetBookTerms> {
    let chart_id = req_text(value, "chartId").filter(|item| !item.is_empty())?;
    let policy = value.get("policy")?;
    let method = req_text(policy, "method")?;
    let annual_rate_bps = match policy.get("annualRateBps") {
        None | Some(Value::Null) => None,
        Some(Value::Number(number)) => Some(number.as_i64()?),
        Some(_) => return None,
    };
    let total_units = match policy.get("totalUnits") {
        None | Some(Value::Null) => None,
        Some(Value::Number(number)) => Some(number.as_i64()?),
        Some(_) => return None,
    };
    let terms_ok = match method.as_str() {
        "straight_line" => annual_rate_bps.is_none() && total_units.is_none(),
        "declining_balance" => {
            matches!(annual_rate_bps, Some(1..=10_000)) && total_units.is_none()
        }
        "units_of_production" => {
            matches!(total_units, Some(1..=1_000_000_000)) && annual_rate_bps.is_none()
        }
        _ => false,
    };
    if !terms_ok {
        return None;
    }
    Some(AssetBookTerms {
        chart_id,
        method,
        annual_rate_bps,
        total_units,
    })
}

fn asset_content_of(text: &str) -> Option<AssetPolicyContent> {
    let data: Value = serde_json::from_str(text).ok()?;
    let asset_id = req_text(&data, "assetId").filter(|item| !item.is_empty())?;
    let book_rows = data.get("books")?.as_array()?;
    if !(1..=20).contains(&book_rows.len()) {
        return None;
    }
    let mut books = Vec::with_capacity(book_rows.len());
    for row in book_rows {
        books.push(asset_terms_of(row)?);
    }
    let mut seen: Vec<&str> = Vec::with_capacity(books.len());
    for book in &books {
        if seen.contains(&book.chart_id.as_str()) {
            return None;
        }
        seen.push(book.chart_id.as_str());
    }
    let object = data.get("dimensions")?.as_object()?;
    let mut dimensions: Vec<(String, String)> = Vec::with_capacity(object.len());
    for (key, value) in object {
        dimensions.push((key.clone(), value.as_str()?.to_owned()));
    }
    dimensions.sort();
    Some(AssetPolicyContent {
        asset_id,
        books,
        dimensions,
    })
}

fn asset_basis_of(text: &str) -> Option<AssetPolicyBasis> {
    let data: Value = serde_json::from_str(text).ok()?;
    let ordinal = req_minor(&data, "ordinal").filter(|value| *value >= 0)?;
    let through_date = req_text(&data, "throughDate").filter(|value| valid_date(value))?;
    let rows = data.get("books")?.as_array()?;
    let mut books = Vec::with_capacity(rows.len());
    for row in rows {
        books.push(AssetPolicyBasisBook {
            chart_id: req_text(row, "chartId").filter(|item| !item.is_empty())?,
            accumulated: req_text(row, "accumulated").filter(|item| !item.is_empty())?,
            units: req_minor(row, "units").filter(|value| *value >= 0)?,
        });
    }
    Some(AssetPolicyBasis {
        ordinal,
        through_date,
        books,
    })
}

fn asset_policy_of(row: &Value) -> Option<AssetPolicy> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "draft" | "active" | "superseded" | "rejected") {
        return None;
    }
    let asset_id = req_text(row, "asset_id").filter(|item| !item.is_empty())?;
    let content = asset_content_of(&req_text(row, "content_json")?)?;
    if content.asset_id != asset_id {
        return None;
    }
    let basis = match row.get("basis_json") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if text.trim().is_empty() => None,
        Some(Value::String(text)) => Some(asset_basis_of(text)?),
        Some(_) => return None,
    };
    Some(AssetPolicy {
        id: req_text(row, "id").filter(|item| !item.is_empty())?,
        asset_id,
        parent_id: opt_text(row, "parent_id")?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        status,
        content,
        source_hash: req_text(row, "source_hash").filter(|item| !item.is_empty())?,
        prepared_by: req_text(row, "prepared_by").filter(|item| !item.is_empty())?,
        reviewed_by: opt_text(row, "reviewed_by")?,
        reason: req_text(row, "reason")?,
        basis,
    })
}

fn asset_ref_of(row: &Value) -> Option<AssetRef> {
    let status = req_text(row, "status")?;
    if status != "in_service" {
        return None;
    }
    Some(AssetRef {
        id: req_text(row, "id").filter(|item| !item.is_empty())?,
        asset_number: req_text(row, "asset_number")?,
        name: req_text(row, "name")?,
        chart_id: req_text(row, "chart_id").filter(|item| !item.is_empty())?,
        currency: req_text(row, "currency").filter(|item| !item.is_empty())?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        in_service_date: req_text(row, "in_service_date").filter(|value| valid_date(value))?,
        accumulated_depreciation_minor: req_minor(row, "accumulated_depreciation_minor")
            .filter(|value| *value >= 0)?,
        completed_depreciation_months: req_minor(row, "completed_depreciation_months")
            .filter(|value| *value >= 0)?,
    })
}

fn asset_book_of(row: &Value) -> Option<AssetBook> {
    Some(AssetBook {
        id: req_text(row, "id").filter(|item| !item.is_empty())?,
        name: req_text(row, "name")?,
        primary_chart_id: opt_text(row, "primary_chart_id")?,
    })
}

fn asset_period_of(row: &Value) -> Option<PeriodRef> {
    Some(PeriodRef {
        id: req_text(row, "id").filter(|item| !item.is_empty())?,
        name: req_text(row, "name")?,
        start_date: req_text(row, "start_date")?,
        end_date: req_text(row, "end_date")?,
        state: "open".to_owned(),
    })
}

fn asset_run_book_of(row: &Value) -> Option<AssetPolicyRunBook> {
    Some(AssetPolicyRunBook {
        chart_id: req_text(row, "chartId").filter(|item| !item.is_empty())?,
        amount: req_text(row, "amount").filter(|item| !item.is_empty())?,
        accumulated: req_text(row, "accumulated").filter(|item| !item.is_empty())?,
        units: req_minor(row, "units").filter(|value| *value >= 0)?,
    })
}

fn asset_run_result_of(value: &Value) -> Option<AssetPolicyRunResult> {
    let rows = value.get("books")?.as_array()?;
    let mut books = Vec::with_capacity(rows.len());
    for row in rows {
        books.push(asset_run_book_of(row)?);
    }
    Some(AssetPolicyRunResult {
        ordinal: req_minor(value, "ordinal").filter(|item| *item >= 1)?,
        units: req_minor(value, "units").filter(|item| *item >= 0)?,
        books,
    })
}

fn asset_ref_list(text: &str) -> Option<Vec<String>> {
    let data: Value = serde_json::from_str(text).ok()?;
    let rows = data.as_array()?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let id = match row {
            Value::String(value) if !value.is_empty() => value.clone(),
            Value::Object(_) => req_text(row, "id").filter(|item| !item.is_empty())?,
            _ => return None,
        };
        out.push(id);
    }
    Some(out)
}

fn asset_run_of(row: &Value) -> Option<AssetPolicyRun> {
    let status = req_text(row, "status")?;
    if !matches!(status.as_str(), "draft" | "posted" | "rejected" | "reversed") {
        return None;
    }
    let result_text = req_text(row, "result_json")?;
    let result_value: Value = serde_json::from_str(&result_text).ok()?;
    Some(AssetPolicyRun {
        id: req_text(row, "id").filter(|item| !item.is_empty())?,
        asset_id: req_text(row, "asset_id").filter(|item| !item.is_empty())?,
        policy_id: req_text(row, "policy_id").filter(|item| !item.is_empty())?,
        ordinal: req_minor(row, "ordinal").filter(|value| *value >= 1)?,
        entry_date: req_text(row, "entry_date").filter(|value| valid_date(value))?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        status,
        result: asset_run_result_of(&result_value)?,
        journal_ids: asset_ref_list(&req_text(row, "journal_ids_json")?)?,
        reversal_ids: asset_ref_list(&req_text(row, "reversal_ids_json")?)?,
        prepared_by: req_text(row, "prepared_by").filter(|item| !item.is_empty())?,
        reviewed_by: opt_text(row, "reviewed_by")?,
        reason: req_text(row, "reason")?,
    })
}

fn asset_policy_workspace_of(
    data: &Value,
    access: Access,
    current_user_id: Option<String>,
) -> Result<AssetPolicyWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed asset policy workspace".into());
    let policies = rows_of(data, "policies", "asset policy")?
        .iter()
        .map(|row| asset_policy_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<AssetPolicy>, FinanceError>>()?;
    let runs = rows_of(data, "runs", "asset policy run")?
        .iter()
        .map(|row| asset_run_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<AssetPolicyRun>, FinanceError>>()?;
    let assets = rows_of(data, "assets", "asset")?
        .iter()
        .map(|row| asset_ref_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<AssetRef>, FinanceError>>()?;
    let books = rows_of(data, "books", "asset book")?
        .iter()
        .map(|row| asset_book_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<AssetBook>, FinanceError>>()?;
    let periods = rows_of(data, "periods", "period")?
        .iter()
        .map(|row| asset_period_of(row).ok_or_else(malformed))
        .collect::<Result<Vec<PeriodRef>, FinanceError>>()?;
    Ok(AssetPolicyWorkspace {
        policies,
        runs,
        assets,
        books,
        periods,
        access,
        current_user_id,
    })
}

const ASSET_POLICY_WORKSPACE_CAP: usize = 500;

fn asset_policy_detail_of(
    workspace: &AssetPolicyWorkspace,
    id: &str,
) -> Result<AssetPolicyDetailOutcome, FinanceError> {
    let mut found = workspace.policies.iter().filter(|policy| policy.id == id);
    let policy = match (found.next(), found.next()) {
        (None, _) => {
            return if workspace.policies.len() >= ASSET_POLICY_WORKSPACE_CAP {
                Err(FinanceError::Unavailable(
                    "asset policy detail is not available in the truncated asset policy workspace"
                        .into(),
                ))
            } else {
                Ok(AssetPolicyDetailOutcome::Missing)
            };
        }
        (Some(_), Some(_)) => return Ok(AssetPolicyDetailOutcome::Duplicate),
        (Some(policy), None) => policy,
    };
    if workspace.runs.len() >= ASSET_POLICY_WORKSPACE_CAP {
        return Err(FinanceError::Unavailable(
            "asset policy detail is not available in the truncated asset policy workspace".into(),
        ));
    }
    Ok(AssetPolicyDetailOutcome::Found(AssetPolicyDetail {
        policy: policy.clone(),
        runs: workspace
            .runs
            .iter()
            .filter(|run| run.policy_id == id)
            .cloned()
            .collect(),
        access: workspace.access.clone(),
        current_user_id: workspace.current_user_id.clone(),
    }))
}

fn asset_run_detail_of(
    workspace: &AssetPolicyWorkspace,
    id: &str,
) -> Result<AssetPolicyRunDetailOutcome, FinanceError> {
    let mut found = workspace.runs.iter().filter(|run| run.id == id);
    let run = match (found.next(), found.next()) {
        (None, _) => {
            return if workspace.runs.len() >= ASSET_POLICY_WORKSPACE_CAP {
                Err(FinanceError::Unavailable(
                    "asset policy run detail is not available in the truncated asset policy workspace"
                        .into(),
                ))
            } else {
                Ok(AssetPolicyRunDetailOutcome::Missing)
            };
        }
        (Some(_), Some(_)) => return Ok(AssetPolicyRunDetailOutcome::Duplicate),
        (Some(run), None) => run,
    };
    let mut policies = workspace
        .policies
        .iter()
        .filter(|policy| policy.id == run.policy_id);
    let policy = match (policies.next(), policies.next()) {
        (None, _) => {
            return if workspace.policies.len() >= ASSET_POLICY_WORKSPACE_CAP {
                Err(FinanceError::Unavailable(
                    "asset policy detail is not available in the truncated asset policy workspace"
                        .into(),
                ))
            } else {
                Ok(AssetPolicyRunDetailOutcome::Missing)
            };
        }
        (Some(_), Some(_)) => return Ok(AssetPolicyRunDetailOutcome::Duplicate),
        (Some(policy), None) => policy.clone(),
    };
    Ok(AssetPolicyRunDetailOutcome::Found(AssetPolicyRunDetail {
        run: run.clone(),
        policy,
        access: workspace.access.clone(),
        current_user_id: workspace.current_user_id.clone(),
    }))
}

fn asset_result_head(data: &Value) -> Option<(String, String, i64)> {
    Some((
        req_text(data, "id").filter(|item| !item.is_empty())?,
        req_text(data, "status")?,
        req_minor(data, "version")?,
    ))
}

fn prepared_asset_policy_of(data: &Value) -> Result<PreparedAssetPolicy, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared asset policy".into());
    let (id, status, version) = asset_result_head(data).ok_or_else(malformed)?;
    if status != "draft" || version != 1 {
        return Err(malformed());
    }
    Ok(PreparedAssetPolicy {
        id,
        status,
        version,
    })
}

fn decided_asset_policy_of(
    data: &Value,
    id: &str,
    action: &str,
    expected_version: i64,
) -> Result<DecidedAssetPolicy, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed asset policy decision".into());
    let (found_id, status, version) = asset_result_head(data).ok_or_else(malformed)?;
    let wanted_status = match asset_policy_action(action) {
        Some("approve") => "active",
        Some("reject") => "rejected",
        _ => return Err(malformed()),
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if found_id != id || status != wanted_status || version != wanted {
        return Err(malformed());
    }
    Ok(DecidedAssetPolicy {
        id: found_id,
        status,
        version,
    })
}

fn asset_string_list(data: &Value, key: &str) -> Option<Vec<String>> {
    let rows = data.get(key)?.as_array()?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(row.as_str().filter(|item| !item.is_empty())?.to_owned());
    }
    Some(out)
}

fn prepared_asset_run_of(data: &Value) -> Result<PreparedAssetPolicyRun, FinanceError> {
    let malformed = || {
        FinanceError::Unavailable("malformed prepared asset depreciation run".into())
    };
    let (id, status, version) = asset_result_head(data).ok_or_else(malformed)?;
    if status != "draft" || version != 1 {
        return Err(malformed());
    }
    let result_value = data.get("result").ok_or_else(malformed)?;
    let result = asset_run_result_of(result_value).ok_or_else(malformed)?;
    Ok(PreparedAssetPolicyRun {
        id,
        status,
        version,
        result,
    })
}

fn decided_asset_run_of(
    data: &Value,
    id: &str,
    action: &str,
    expected_version: i64,
) -> Result<DecidedAssetPolicyRun, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed asset depreciation decision".into());
    let (found_id, status, version) = asset_result_head(data).ok_or_else(malformed)?;
    let wanted_status = match asset_run_action(action) {
        Some("post") => "posted",
        Some("reject") => "rejected",
        _ => return Err(malformed()),
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let journal_ids = asset_string_list(data, "journalIds").ok_or_else(malformed)?;
    if found_id != id || status != wanted_status || version != wanted {
        return Err(malformed());
    }
    Ok(DecidedAssetPolicyRun {
        id: found_id,
        status,
        version,
        journal_ids,
    })
}

fn reversed_asset_run_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<ReversedAssetPolicyRun, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed asset depreciation reversal".into());
    let (found_id, status, version) = asset_result_head(data).ok_or_else(malformed)?;
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let reversal_journal_ids =
        asset_string_list(data, "reversalJournalIds").ok_or_else(malformed)?;
    if found_id != id || status != "reversed" || version != wanted {
        return Err(malformed());
    }
    Ok(ReversedAssetPolicyRun {
        id: found_id,
        status,
        version,
        reversal_journal_ids,
    })
}

fn asset_reason_ok(reason: &str) -> bool {
    (3..=2000).contains(&reason.trim().encode_utf16().count())
}

fn asset_version_ok(version: i64) -> bool {
    (1..=9_007_199_254_740_990).contains(&version)
}

fn asset_book_input_ok(book: &AssetPolicyBookInput) -> bool {
    if book.chart_id.encode_utf16().count() < 1 {
        return false;
    }
    match book.method.as_str() {
        "straight_line" => book.annual_rate_bps.is_none() && book.total_units.is_none(),
        "declining_balance" => {
            matches!(book.annual_rate_bps, Some(1..=10_000)) && book.total_units.is_none()
        }
        "units_of_production" => {
            matches!(book.total_units, Some(1..=1_000_000_000)) && book.annual_rate_bps.is_none()
        }
        _ => false,
    }
}

pub fn validate_asset_prepare(input: &AssetPolicyPrepareInput) -> Result<(), String> {
    let bad = || "Review the depreciation policy details.".to_owned();
    if input.asset_id.encode_utf16().count() < 1
        || !asset_version_ok(input.expected_version)
        || input
            .parent_version
            .is_some_and(|version| !asset_version_ok(version))
        || input
            .parent_id
            .as_ref()
            .is_some_and(|id| id.encode_utf16().count() < 1)
        || input
            .effective_date
            .as_ref()
            .is_some_and(|date| !valid_date(date))
        || !(1..=20).contains(&input.books.len())
        || !asset_reason_ok(&input.reason)
    {
        return Err(bad());
    }
    let mut charts: Vec<&str> = Vec::with_capacity(input.books.len());
    for book in &input.books {
        if !asset_book_input_ok(book) || charts.contains(&book.chart_id.as_str()) {
            return Err(bad());
        }
        charts.push(book.chart_id.as_str());
    }
    let mut keys: Vec<&str> = Vec::with_capacity(input.dimensions.len());
    for (key, value) in &input.dimensions {
        if key.trim().is_empty()
            || key.encode_utf16().count() > 160
            || value.encode_utf16().count() > 2000
            || keys.contains(&key.as_str())
        {
            return Err(bad());
        }
        keys.push(key.as_str());
    }
    Ok(())
}

fn asset_book_body(book: &AssetPolicyBookInput) -> Value {
    let policy = match book.method.as_str() {
        "declining_balance" => serde_json::json!({
            "method": "declining_balance",
            "annualRateBps": book.annual_rate_bps.unwrap_or_default(),
        }),
        "units_of_production" => serde_json::json!({
            "method": "units_of_production",
            "totalUnits": book.total_units.unwrap_or_default(),
        }),
        _ => serde_json::json!({ "method": "straight_line" }),
    };
    serde_json::json!({
        "chartId": book.chart_id,
        "policy": policy,
    })
}

pub fn asset_prepare_body(input: &AssetPolicyPrepareInput) -> Result<String, String> {
    validate_asset_prepare(input)?;
    let mut body = serde_json::json!({
        "assetId": input.asset_id,
        "expectedVersion": input.expected_version,
        "books": input.books.iter().map(asset_book_body).collect::<Vec<_>>(),
        "dimensions": input
            .dimensions
            .iter()
            .map(|(key, value)| (key.clone(), Value::String(value.clone())))
            .collect::<serde_json::Map<String, Value>>(),
        "reason": input.reason.trim(),
    });
    let Some(object) = body.as_object_mut() else {
        return Err("Review the depreciation details.".to_owned());
    };
    if let Some(parent_id) = &input.parent_id {
        object.insert("parentId".to_owned(), Value::String(parent_id.clone()));
    }
    if let Some(parent_version) = input.parent_version {
        object.insert(
            "parentVersion".to_owned(),
            serde_json::json!(parent_version),
        );
    }
    if let Some(effective_date) = &input.effective_date {
        object.insert(
            "effectiveDate".to_owned(),
            Value::String(effective_date.clone()),
        );
    }
    if let Some(adopt_legacy) = input.adopt_legacy {
        object.insert("adoptLegacy".to_owned(), serde_json::json!(adopt_legacy));
    }
    Ok(body.to_string())
}

pub fn validate_asset_decision(expected_version: i64, reason: &str) -> Result<(), String> {
    if !asset_version_ok(expected_version) {
        return Err("Refresh the depreciation record, then decide it again.".into());
    }
    if !asset_reason_ok(reason) {
        return Err("Give a decision reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn asset_decision_body(expected_version: i64, reason: &str) -> Result<String, String> {
    validate_asset_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub(super) fn valid_month(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() == 7
        && bytes[4] == b'-'
        && text[..4].bytes().all(|byte| byte.is_ascii_digit())
        && matches!(text.get(5..7), Some("01" | "02" | "03" | "04" | "05" | "06" | "07" | "08" | "09" | "10" | "11" | "12"))
}

pub fn validate_asset_run_prepare(input: &AssetPolicyRunInput) -> Result<(), String> {
    let bad = || "Review the depreciation run details.".to_owned();
    if !asset_version_ok(input.expected_version)
        || input.period_id.encode_utf16().count() < 1
        || !valid_date(&input.entry_date)
        || !(0..=1_000_000_000).contains(&input.units)
        || !asset_reason_ok(&input.reason)
    {
        return Err(bad());
    }
    if input
        .depreciation_month
        .as_ref()
        .is_some_and(|month| !valid_month(month))
    {
        return Err(bad());
    }
    if input
        .usage_evidence
        .as_ref()
        .is_some_and(|evidence| !asset_reason_ok(evidence))
    {
        return Err(bad());
    }
    Ok(())
}

pub fn asset_run_prepare_body(input: &AssetPolicyRunInput) -> Result<String, String> {
    validate_asset_run_prepare(input)?;
    let mut body = serde_json::json!({
        "expectedVersion": input.expected_version,
        "periodId": input.period_id,
        "entryDate": input.entry_date,
        "units": input.units,
        "reason": input.reason.trim(),
    });
    let Some(object) = body.as_object_mut() else {
        return Err("Review the depreciation details.".to_owned());
    };
    if let Some(month) = &input.depreciation_month {
        object.insert("depreciationMonth".to_owned(), Value::String(month.clone()));
    }
    if let Some(evidence) = &input.usage_evidence {
        object.insert(
            "usageEvidence".to_owned(),
            Value::String(evidence.trim().to_owned()),
        );
    }
    Ok(body.to_string())
}

pub fn validate_asset_reverse(input: &AssetPolicyReversalInput) -> Result<(), String> {
    if !asset_version_ok(input.expected_version)
        || input.period_id.encode_utf16().count() < 1
        || !valid_date(&input.entry_date)
        || !asset_reason_ok(&input.reason)
    {
        return Err("Review the reversal details.".into());
    }
    Ok(())
}

pub fn asset_reverse_body(input: &AssetPolicyReversalInput) -> Result<String, String> {
    validate_asset_reverse(input)?;
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "reason": input.reason.trim(),
        "periodId": input.period_id,
        "entryDate": input.entry_date,
    })
    .to_string())
}

fn asset_nonce_ok(nonce: &str) -> bool {
    nonce.len() == 32 && nonce.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub fn asset_prepare_key(nonce: &str) -> Option<String> {
    if !asset_nonce_ok(nonce) {
        return None;
    }
    Some(wire_command_key("finance-asset-policy-prepare", &[nonce]))
}

pub fn asset_decision_key(action: &str, nonce: &str) -> Option<String> {
    if !asset_nonce_ok(nonce) {
        return None;
    }
    let scope = match asset_policy_action(action)? {
        "approve" => "finance-asset-policy-approve",
        _ => "finance-asset-policy-reject",
    };
    Some(wire_command_key(scope, &[nonce]))
}

pub fn asset_run_prepare_key(nonce: &str) -> Option<String> {
    if !asset_nonce_ok(nonce) {
        return None;
    }
    Some(wire_command_key("finance-asset-policy-run-prepare", &[nonce]))
}

pub fn asset_run_decide_key(action: &str, nonce: &str) -> Option<String> {
    if !asset_nonce_ok(nonce) {
        return None;
    }
    let scope = match asset_run_action(action)? {
        "post" => "finance-asset-policy-run-post",
        _ => "finance-asset-policy-run-reject",
    };
    Some(wire_command_key(scope, &[nonce]))
}

pub fn asset_reverse_key(nonce: &str) -> Option<String> {
    if !asset_nonce_ok(nonce) {
        return None;
    }
    Some(wire_command_key("finance-asset-policy-run-reverse", &[nonce]))
}


impl<T: Transport> HttpFinancePort<T> {
    pub(super) fn asset_workspace_load(&self) -> Result<AssetPolicyWorkspace, FinanceError> {
        let reply = self.get("/asset-policies")?;
        let data = data_of(&reply.body)?;
        asset_policy_workspace_of(
            &data,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )
    }

    pub(super) fn asset_detail_source(&self) -> Result<Option<AssetPolicyWorkspace>, FinanceError> {
        match self.asset_workspace_load() {
            Ok(workspace) => Ok(Some(workspace)),
            Err(FinanceError::Forbidden(_) | FinanceError::Unauthorized) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(super) fn asset_policy_detail(
        &self,
        id: &str,
    ) -> Result<AssetPolicyDetailOutcome, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid(
                "asset policy id is required".into(),
            ));
        }
        match self.asset_detail_source()? {
            Some(workspace) => asset_policy_detail_of(&workspace, id),
            None => Ok(AssetPolicyDetailOutcome::Denied),
        }
    }

    pub(super) fn asset_run_detail(&self, id: &str) -> Result<AssetPolicyRunDetailOutcome, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid(
                "asset policy run id is required".into(),
            ));
        }
        match self.asset_detail_source()? {
            Some(workspace) => asset_run_detail_of(&workspace, id),
            None => Ok(AssetPolicyRunDetailOutcome::Denied),
        }
    }

    pub(super) fn asset_prepare_call(
        &self,
        input: &AssetPolicyPrepareInput,
        key: &str,
    ) -> Result<PreparedAssetPolicy, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = asset_prepare_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/asset-policies", &body, &extra)?;
        prepared_asset_policy_of(&data_of(&reply.body)?)
    }

    pub(super) fn asset_policy_decide_call(
        &self,
        id: &str,
        action: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedAssetPolicy, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("asset policy id is required".into()));
        }
        let action = asset_policy_action(action)
            .ok_or_else(|| FinanceError::Invalid("unknown asset policy action".into()))?;
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body =
            asset_decision_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let suffix = format!("/asset-policies/{}/{action}", escape(id));
        let reply = self.post(&suffix, &body, &extra)?;
        decided_asset_policy_of(&data_of(&reply.body)?, id, action, expected_version)
    }

    pub(super) fn asset_run_prepare_call(
        &self,
        policy_id: &str,
        input: &AssetPolicyRunInput,
        key: &str,
    ) -> Result<PreparedAssetPolicyRun, FinanceError> {
        let policy_id = policy_id.trim();
        if policy_id.is_empty() {
            return Err(FinanceError::Invalid("asset policy id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = asset_run_prepare_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let suffix = format!("/asset-policies/{}/runs", escape(policy_id));
        let reply = self.post(&suffix, &body, &extra)?;
        prepared_asset_run_of(&data_of(&reply.body)?)
    }

    pub(super) fn asset_run_decide_call(
        &self,
        id: &str,
        action: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedAssetPolicyRun, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("asset policy run id is required".into()));
        }
        let action = asset_run_action(action)
            .ok_or_else(|| FinanceError::Invalid("unknown asset run action".into()))?;
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body =
            asset_decision_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let suffix = format!("/asset-policy-runs/{}/{action}", escape(id));
        let reply = self.post(&suffix, &body, &extra)?;
        decided_asset_run_of(&data_of(&reply.body)?, id, action, expected_version)
    }

    pub(super) fn asset_reverse_call(
        &self,
        id: &str,
        input: &AssetPolicyReversalInput,
        key: &str,
    ) -> Result<ReversedAssetPolicyRun, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("asset policy run id is required".into()));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = asset_reverse_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let suffix = format!("/asset-policy-runs/{}/reverse", escape(id));
        let reply = self.post(&suffix, &body, &extra)?;
        reversed_asset_run_of(&data_of(&reply.body)?, id, input.expected_version)
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::port::{FinancePort, Fut, Invoice, InvoicePage, Journal, JournalPage};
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

    struct SummaryOnly;

    impl FinancePort for SummaryOnly {
        fn list_invoices<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, InvoicePage> {
            Box::pin(async move {
                Ok(InvoicePage {
                    items: Vec::new(),
                    next_cursor: None,
                    access: Access::none(),
                })
            })
        }

        fn get_invoice<'a>(&'a self, id: &'a str) -> Fut<'a, Option<Invoice>> {
            Box::pin(async move {
                Ok(Some(Invoice {
                    id: id.to_owned(),
                    number: "INV-1".into(),
                    counterparty: "Acme".into(),
                    total_minor: 500,
                    currency: "THB".into(),
                    state: "draft".into(),
                    due_date: None,
                    outstanding_minor: None,
                }))
            })
        }

        fn list_journals<'a>(&'a self, _cursor: Option<&'a str>) -> Fut<'a, JournalPage> {
            Box::pin(async move {
                Ok(JournalPage {
                    items: Vec::new(),
                    next_cursor: None,
                    access: Access::none(),
                })
            })
        }

        fn get_journal<'a>(&'a self, _id: &'a str) -> Fut<'a, Option<Journal>> {
            Box::pin(async move { Ok(None) })
        }
    }

    fn asset_prepare_input() -> AssetPolicyPrepareInput {
        AssetPolicyPrepareInput {
            asset_id: "asset-1".to_owned(),
            expected_version: 3,
            parent_id: None,
            parent_version: None,
            effective_date: None,
            adopt_legacy: None,
            books: vec![
                AssetPolicyBookInput {
                    chart_id: "chart-1".to_owned(),
                    method: "straight_line".to_owned(),
                    annual_rate_bps: None,
                    total_units: None,
                },
                AssetPolicyBookInput {
                    chart_id: "chart-2".to_owned(),
                    method: "declining_balance".to_owned(),
                    annual_rate_bps: Some(2000),
                    total_units: None,
                },
            ],
            dimensions: vec![("region".to_owned(), "central".to_owned())],
            reason: "Reviewed useful life and residual now".to_owned(),
        }
    }

    fn asset_workspace_body() -> String {
        let content = serde_json::json!({
            "assetId": "asset-1",
            "expectedVersion": 3,
            "books": [
                {"chartId": "chart-1", "policy": {"method": "straight_line"}},
                {"chartId": "chart-2", "policy": {"method": "units_of_production", "totalUnits": 10000}}
            ],
            "dimensions": {"region": "central"},
            "reason": "Reviewed useful life and residual now"
        });
        let basis = serde_json::json!({
            "ordinal": 4,
            "throughDate": "2026-04-30",
            "books": [{"chartId": "chart-1", "accumulated": "40.00", "units": 0}]
        });
        let result = serde_json::json!({
            "ordinal": 5,
            "units": 0,
            "books": [{"chartId": "chart-1", "amount": "10.00", "accumulated": "50.00", "units": 0}]
        });
        serde_json::json!({
            "data": {
                "policies": [{
                    "id": "pol-1", "company_id": "co-1", "asset_id": "asset-1",
                    "parent_id": null, "version": 1, "status": "active",
                    "content_json": content.to_string(), "source_hash": "hash-1",
                    "prepared_by": "preparer-1", "reviewed_by": "reviewer-1",
                    "reason": "Reviewed useful life and residual now",
                    "basis_json": basis.to_string(), "created_at": 1, "updated_at": 2
                }],
                "runs": [{
                    "id": "run-1", "company_id": "co-1", "asset_id": "asset-1",
                    "policy_id": "pol-1", "ordinal": 5, "entry_date": "2026-05-31",
                    "version": 2, "status": "posted", "input_json": "{}",
                    "result_json": result.to_string(), "source_hash": "hash-2",
                    "journal_ids_json": "[{\"id\":\"journal-1\",\"sourceType\":\"asset_policy\"}]",
                    "reversal_ids_json": "[]",
                    "prepared_by": "preparer-1", "reviewed_by": "reviewer-1",
                    "reason": "Monthly depreciation", "created_at": 3, "updated_at": 4
                }],
                "assets": [{
                    "id": "asset-1", "company_id": "co-1", "asset_number": "A-1",
                    "name": "Machine", "account_id": "acct-1", "chart_id": "chart-1",
                    "currency": "THB", "status": "in_service", "version": 3,
                    "in_service_date": "2026-01-15", "accumulated_depreciation_minor": 4000,
                    "completed_depreciation_months": 4
                }],
                "books": [
                    {"id": "chart-1", "name": "Primary", "primary_chart_id": null},
                    {"id": "chart-2", "name": "Secondary", "primary_chart_id": "chart-1"}
                ],
                "periods": [{
                    "id": "period-1", "name": "May 2026",
                    "start_date": "2026-05-01", "end_date": "2026-05-31"
                }]
            },
            "context": {
                "userId": "reviewer-1", "role": "accountant",
                "permissions": ["finance.read", "finance.write", "finance.approve"]
            }
        })
        .to_string()
    }

    #[test]
    fn asset_workspace_http_parse_and_shape() {
        let (port, seen) = get_port(vec![reply(&asset_workspace_body())]);
        let workspace = run(port.get_asset_policy_workspace()).expect("workspace");
        assert_eq!(workspace.policies.len(), 1);
        let policy = &workspace.policies[0];
        assert_eq!(policy.status, "active");
        assert_eq!(policy.content.asset_id, "asset-1");
        assert_eq!(policy.content.books.len(), 2);
        assert_eq!(policy.content.books[1].method, "units_of_production");
        assert_eq!(policy.content.books[1].total_units, Some(10000));
        assert!(policy.content.uses_units());
        assert_eq!(policy.content.dimensions.len(), 1);
        let basis = policy.basis.as_ref().expect("basis");
        assert_eq!(basis.ordinal, 4);
        assert_eq!(basis.books[0].accumulated, "40.00");
        assert_eq!(workspace.runs.len(), 1);
        assert_eq!(workspace.runs[0].result.books[0].amount, "10.00");
        assert_eq!(workspace.runs[0].journal_ids, vec!["journal-1".to_owned()]);
        assert!(workspace.runs[0].reversal_ids.is_empty());
        assert_eq!(workspace.assets.len(), 1);
        assert_eq!(workspace.assets[0].chart_id, "chart-1");
        assert_eq!(workspace.assets[0].completed_depreciation_months, 4);
        assert_eq!(workspace.books[1].primary_chart_id.as_deref(), Some("chart-1"));
        assert_eq!(workspace.periods[0].state, "open");
        assert!(workspace.access.write && workspace.access.approve);
        assert_eq!(workspace.current_user_id.as_deref(), Some("reviewer-1"));
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/asset-policies"));
    }

    #[test]
    fn asset_workspace_malformed_and_denied() {
        let mut bad: Value = serde_json::from_str(&asset_workspace_body()).expect("body");
        let content = bad["data"]["policies"][0]["content_json"]
            .as_str()
            .expect("content");
        let mut parsed: Value = serde_json::from_str(content).expect("content json");
        parsed["books"][0]["policy"] = serde_json::json!({"method": "bogus"});
        bad["data"]["policies"][0]["content_json"] = Value::String(parsed.to_string());
        let (port, _) = get_port(vec![reply(&bad.to_string())]);
        assert!(matches!(
            run(port.get_asset_policy_workspace()).expect_err("bad method"),
            FinanceError::Unavailable(_)
        ));
        let mut bad_asset: Value = serde_json::from_str(&asset_workspace_body()).expect("body");
        bad_asset["data"]["assets"][0]["status"] = Value::String("draft".into());
        let (port, _) = get_port(vec![reply(&bad_asset.to_string())]);
        assert!(matches!(
            run(port.get_asset_policy_workspace()).expect_err("bad asset"),
            FinanceError::Unavailable(_)
        ));
        let (port, _) = get_port(vec![err_reply(
            403,
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        )]);
        assert!(matches!(
            run(port.get_asset_policy_workspace()).expect_err("denied"),
            FinanceError::Forbidden(_)
        ));
    }

    #[test]
    fn asset_run_detail_found_missing_denied_and_duplicate() {
        let (port, seen) = get_port(vec![reply(&asset_workspace_body())]);
        let outcome = run(port.get_asset_policy_run_detail("  run-1  ")).expect("found");
        let AssetPolicyRunDetailOutcome::Found(detail) = outcome else {
            panic!("expected found asset run detail");
        };
        assert_eq!(detail.run.id, "run-1");
        assert_eq!(detail.run.policy_id, "pol-1");
        assert_eq!(detail.run.journal_ids, vec!["journal-1".to_owned()]);
        assert_eq!(detail.policy.id, "pol-1");
        assert_eq!(detail.policy.asset_id, "asset-1");
        assert!(detail.access.read && detail.access.write && detail.access.approve);
        assert_eq!(detail.current_user_id.as_deref(), Some("reviewer-1"));
        assert!(
            seen.lock()
                .expect("lock")[0]
                .ends_with("/finance/asset-policies")
        );
        let (port, _) = get_port(vec![reply(&asset_workspace_body())]);
        assert_eq!(
            run(port.get_asset_policy_run_detail("run-404")).expect("missing"),
            AssetPolicyRunDetailOutcome::Missing
        );
        let mut body: Value =
            serde_json::from_str(&asset_workspace_body()).expect("workspace json");
        body["data"]["runs"][0]["policy_id"] = Value::String("pol-404".into());
        let (port, _) = get_port(vec![reply(&body.to_string())]);
        assert_eq!(
            run(port.get_asset_policy_run_detail("run-1")).expect("missing policy"),
            AssetPolicyRunDetailOutcome::Missing
        );
        let (port, _) = get_port(vec![err_reply(
            403,
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        )]);
        assert_eq!(
            run(port.get_asset_policy_run_detail("run-1")).expect("denied"),
            AssetPolicyRunDetailOutcome::Denied
        );
        let mut body: Value =
            serde_json::from_str(&asset_workspace_body()).expect("workspace json");
        let duplicate_run = body["data"]["runs"][0].clone();
        body["data"]["runs"]
            .as_array_mut()
            .expect("runs")
            .push(duplicate_run);
        let (port, _) = get_port(vec![reply(&body.to_string())]);
        assert_eq!(
            run(port.get_asset_policy_run_detail("run-1")).expect("duplicate run"),
            AssetPolicyRunDetailOutcome::Duplicate
        );
        let mut body: Value =
            serde_json::from_str(&asset_workspace_body()).expect("workspace json");
        let duplicate_policy = body["data"]["policies"][0].clone();
        body["data"]["policies"]
            .as_array_mut()
            .expect("policies")
            .push(duplicate_policy);
        let (port, _) = get_port(vec![reply(&body.to_string())]);
        assert_eq!(
            run(port.get_asset_policy_run_detail("run-1")).expect("duplicate policy"),
            AssetPolicyRunDetailOutcome::Duplicate
        );
        let (port, _) = get_port(vec![reply(&asset_workspace_body())]);
        assert!(matches!(
            run(port.get_asset_policy_run_detail("")).expect_err("empty id"),
            FinanceError::Invalid(_)
        ));
        let mut body: Value =
            serde_json::from_str(&asset_workspace_body()).expect("workspace json");
        let run_row = body["data"]["runs"][0].clone();
        let runs = body["data"]["runs"].as_array_mut().expect("runs");
        runs.clear();
        for index in 0..ASSET_POLICY_WORKSPACE_CAP {
            let mut row = run_row.clone();
            row["id"] = Value::String(format!("run-{index}"));
            runs.push(row);
        }
        let (port, _) = get_port(vec![reply(&body.to_string())]);
        assert!(matches!(
            run(port.get_asset_policy_run_detail("run-404404")).expect_err("capped runs"),
            FinanceError::Unavailable(_)
        ));
        let (port, _) = get_port(vec![reply(&body.to_string())]);
        let outcome =
            run(port.get_asset_policy_run_detail("run-7")).expect("found in capped runs");
        assert!(matches!(
            outcome,
            AssetPolicyRunDetailOutcome::Found(_)
        ));
        let mut body: Value =
            serde_json::from_str(&asset_workspace_body()).expect("workspace json");
        body["data"]["runs"][0]["policy_id"] = Value::String("pol-404404".into());
        let policy_row = body["data"]["policies"][0].clone();
        let policies = body["data"]["policies"].as_array_mut().expect("policies");
        policies.clear();
        for index in 0..ASSET_POLICY_WORKSPACE_CAP {
            let mut row = policy_row.clone();
            row["id"] = Value::String(format!("pol-{index}"));
            policies.push(row);
        }
        let (port, _) = get_port(vec![reply(&body.to_string())]);
        assert!(matches!(
            run(port.get_asset_policy_run_detail("run-1")).expect_err("capped policies"),
            FinanceError::Unavailable(_)
        ));
    }

    #[test]
    fn asset_policy_detail_found_missing_denied_and_duplicate() {
        let (port, seen) = get_port(vec![reply(&asset_workspace_body())]);
        let outcome = run(port.get_asset_policy_detail("  pol-1  ")).expect("found");
        let AssetPolicyDetailOutcome::Found(detail) = outcome else {
            panic!("expected found asset policy detail");
        };
        assert_eq!(detail.policy.id, "pol-1");
        assert_eq!(detail.policy.asset_id, "asset-1");
        assert_eq!(detail.policy.status, "active");
        assert_eq!(detail.runs.len(), 1);
        assert_eq!(detail.runs[0].id, "run-1");
        assert_eq!(detail.runs[0].policy_id, "pol-1");
        assert!(detail.access.read && detail.access.write && detail.access.approve);
        assert_eq!(detail.current_user_id.as_deref(), Some("reviewer-1"));
        assert!(
            seen.lock()
                .expect("lock")[0]
                .ends_with("/finance/asset-policies")
        );
        let (port, _) = get_port(vec![reply(&asset_workspace_body())]);
        assert_eq!(
            run(port.get_asset_policy_detail("pol-404")).expect("missing"),
            AssetPolicyDetailOutcome::Missing
        );
        let (port, _) = get_port(vec![err_reply(
            403,
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        )]);
        assert_eq!(
            run(port.get_asset_policy_detail("pol-1")).expect("denied"),
            AssetPolicyDetailOutcome::Denied
        );
        let (port, _) = get_port(vec![err_reply(
            401,
            "FINANCE_UNAUTHENTICATED",
            "Finance sign-in is required.",
        )]);
        assert_eq!(
            run(port.get_asset_policy_detail("pol-1")).expect("signed out"),
            AssetPolicyDetailOutcome::Denied
        );
        let mut body: Value =
            serde_json::from_str(&asset_workspace_body()).expect("workspace json");
        let duplicate = body["data"]["policies"][0].clone();
        body["data"]["policies"]
            .as_array_mut()
            .expect("policies")
            .push(duplicate);
        let (port, _) = get_port(vec![reply(&body.to_string())]);
        assert_eq!(
            run(port.get_asset_policy_detail("pol-1")).expect("duplicate"),
            AssetPolicyDetailOutcome::Duplicate
        );
        let (port, _) = get_port(vec![reply(&asset_workspace_body())]);
        assert!(matches!(
            run(port.get_asset_policy_detail("")).expect_err("empty id"),
            FinanceError::Invalid(_)
        ));
        let mut body: Value =
            serde_json::from_str(&asset_workspace_body()).expect("workspace json");
        let policy_row = body["data"]["policies"][0].clone();
        let policies = body["data"]["policies"].as_array_mut().expect("policies");
        policies.clear();
        for index in 0..ASSET_POLICY_WORKSPACE_CAP {
            let mut row = policy_row.clone();
            row["id"] = Value::String(format!("pol-{index}"));
            policies.push(row);
        }
        let (port, _) = get_port(vec![reply(&body.to_string())]);
        assert!(matches!(
            run(port.get_asset_policy_detail("pol-404404")).expect_err("capped policies"),
            FinanceError::Unavailable(_)
        ));
        let (port, _) = get_port(vec![reply(&body.to_string())]);
        let outcome =
            run(port.get_asset_policy_detail("pol-7")).expect("found in capped policies");
        assert!(matches!(outcome, AssetPolicyDetailOutcome::Found(_)));
        let mut body: Value =
            serde_json::from_str(&asset_workspace_body()).expect("workspace json");
        let run_row = body["data"]["runs"][0].clone();
        let runs = body["data"]["runs"].as_array_mut().expect("runs");
        runs.clear();
        for index in 0..ASSET_POLICY_WORKSPACE_CAP {
            let mut row = run_row.clone();
            row["id"] = Value::String(format!("run-{index}"));
            runs.push(row);
        }
        let (port, _) = get_port(vec![reply(&body.to_string())]);
        assert!(matches!(
            run(port.get_asset_policy_detail("pol-1")).expect_err("capped runs"),
            FinanceError::Unavailable(_)
        ));
    }

    #[test]
    fn asset_prepare_http_posts_exact_shape() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"pol-2","status":"draft","version":1},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = asset_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        let prepared = run(port.prepare_asset_policy(&asset_prepare_input(), &key))
            .expect("prepared");
        assert_eq!(prepared.id, "pol-2");
        assert_eq!(prepared.status, "draft");
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/asset-policies"));
        assert_eq!(calls[0].2, key);
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(
            sent,
            serde_json::json!({
                "assetId": "asset-1",
                "expectedVersion": 3,
                "books": [
                    {"chartId": "chart-1", "policy": {"method": "straight_line"}},
                    {"chartId": "chart-2", "policy": {"method": "declining_balance", "annualRateBps": 2000}}
                ],
                "dimensions": {"region": "central"},
                "reason": "Reviewed useful life and residual now"
            })
        );
    }

    #[test]
    fn asset_decide_http_posts_and_rejects_before_transport() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"pol-1","status":"active","version":2},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = asset_decision_key("approve", "0123456789abcdef0123456789abcdef")
            .expect("key");
        for outcome in [
            run(port.decide_asset_policy("pol-1", "approve", 1, "  ", &key)),
            run(port.decide_asset_policy("pol-1", "approve", 1, "ab", &key)),
            run(port.decide_asset_policy("pol-1", "approve", 0, "Reviewed the policy now", &key)),
            run(port.decide_asset_policy(" ", "approve", 1, "Reviewed the policy now", &key)),
            run(port.decide_asset_policy("pol-1", "post", 1, "Reviewed the policy now", &key)),
            run(port.decide_asset_policy("pol-1", "approve", 1, "Reviewed the policy now", "bad-key")),
        ] {
            assert!(matches!(outcome, Err(FinanceError::Invalid(_))));
        }
        assert_eq!(seen.lock().expect("lock").len(), 0);
        let decided = run(port.decide_asset_policy(
            "pol-1",
            "approve",
            1,
            "  Reviewed the policy now  ",
            &key,
        ))
        .expect("decided");
        assert_eq!(decided.status, "active");
        assert_eq!(decided.version, 2);
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/asset-policies/pol-1/approve"));
        assert_eq!(
            calls[0].1,
            r#"{"expectedVersion":1,"reason":"Reviewed the policy now"}"#
        );
        assert_eq!(calls[0].2, key);
        let seen2 = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let wrong = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"pol-1","status":"rejected","version":2},"context":{}}"#
                    .to_owned(),
                seen: seen2,
            },
        );
        assert!(matches!(
            run(wrong.decide_asset_policy(
                "pol-1",
                "approve",
                1,
                "Reviewed the policy now",
                &key
            ))
            .expect_err("wrong status"),
            FinanceError::Unavailable(_)
        ));
    }

    #[test]
    fn asset_run_http_posts_each_shape() {
        let nonce = "0123456789abcdef0123456789abcdef";
        let run_input = AssetPolicyRunInput {
            expected_version: 1,
            period_id: "period-1".to_owned(),
            entry_date: "2026-05-31".to_owned(),
            depreciation_month: Some("2026-05".to_owned()),
            units: 250,
            usage_evidence: Some("Reviewed meter reading now".to_owned()),
            reason: "Monthly depreciation".to_owned(),
        };
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"run-9","status":"draft","version":1,"result":{"ordinal":6,"units":250,"books":[{"chartId":"chart-1","amount":"10.00","accumulated":"60.00","units":250}]}},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = asset_run_prepare_key(nonce).expect("key");
        let prepared = run(port.prepare_asset_run("pol-1", &run_input, &key)).expect("run");
        assert_eq!(prepared.result.ordinal, 6);
        assert_eq!(prepared.result.books[0].amount, "10.00");
        let calls = seen.lock().expect("lock");
        assert!(calls[0].0.ends_with("/finance/asset-policies/pol-1/runs"));
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(sent["depreciationMonth"], Value::String("2026-05".into()));
        assert_eq!(sent["units"], serde_json::json!(250));
        assert_eq!(sent["usageEvidence"], Value::String("Reviewed meter reading now".into()));
        drop(calls);
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"run-9","status":"posted","version":2,"journalIds":["journal-9"]},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = asset_run_decide_key("post", nonce).expect("key");
        let decided = run(port.decide_asset_run(
            "run-9",
            "post",
            1,
            "Reviewed the depreciation now",
            &key,
        ))
        .expect("posted");
        assert_eq!(decided.journal_ids, vec!["journal-9".to_owned()]);
        let calls = seen.lock().expect("lock");
        assert!(calls[0].0.ends_with("/finance/asset-policy-runs/run-9/post"));
        drop(calls);
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 200,
                body: r#"{"data":{"id":"run-9","status":"reversed","version":3,"reversalJournalIds":["journal-10"]},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = asset_reverse_key(nonce).expect("key");
        let input = AssetPolicyReversalInput {
            expected_version: 2,
            reason: "Correcting the monthly depreciation".to_owned(),
            period_id: "period-2".to_owned(),
            entry_date: "2026-06-15".to_owned(),
        };
        let reversed = run(port.reverse_asset_run("run-9", &input, &key)).expect("reversed");
        assert_eq!(reversed.reversal_journal_ids, vec!["journal-10".to_owned()]);
        let calls = seen.lock().expect("lock");
        assert!(calls[0].0.ends_with("/finance/asset-policy-runs/run-9/reverse"));
        let sent: Value = serde_json::from_str(&calls[0].1).expect("sent json");
        assert_eq!(
            sent,
            serde_json::json!({
                "expectedVersion": 2,
                "reason": "Correcting the monthly depreciation",
                "periodId": "period-2",
                "entryDate": "2026-06-15"
            })
        );
    }

    #[test]
    fn asset_validation_keys_and_defaults() {
        let nonce = "0123456789abcdef0123456789abcdef";
        assert!(validate_asset_prepare(&asset_prepare_input()).is_ok());
        let mut bad = asset_prepare_input();
        bad.books[1].annual_rate_bps = Some(0);
        assert!(validate_asset_prepare(&bad).is_err());
        bad = asset_prepare_input();
        bad.books[1].annual_rate_bps = Some(10_001);
        assert!(validate_asset_prepare(&bad).is_err());
        bad = asset_prepare_input();
        bad.books[1] = AssetPolicyBookInput {
            total_units: Some(0),
            ..bad.books[1].clone()
        };
        bad.books[1].method = "units_of_production".to_owned();
        bad.books[1].annual_rate_bps = None;
        assert!(validate_asset_prepare(&bad).is_err());
        bad = asset_prepare_input();
        bad.books[1].chart_id = "chart-1".to_owned();
        assert!(validate_asset_prepare(&bad).is_err());
        bad = asset_prepare_input();
        bad.expected_version = 0;
        assert!(validate_asset_prepare(&bad).is_err());
        bad = asset_prepare_input();
        bad.reason = "ab".to_owned();
        assert!(validate_asset_prepare(&bad).is_err());
        bad = asset_prepare_input();
        bad.effective_date = Some("2026-02-30".to_owned());
        assert!(validate_asset_prepare(&bad).is_err());
        let run_input = AssetPolicyRunInput {
            expected_version: 1,
            period_id: "period-1".to_owned(),
            entry_date: "2026-05-31".to_owned(),
            depreciation_month: Some("2026-13".to_owned()),
            units: 0,
            usage_evidence: None,
            reason: "Monthly depreciation".to_owned(),
        };
        assert!(validate_asset_run_prepare(&run_input).is_err());
        let mut run_input = run_input;
        run_input.depreciation_month = Some("2026-05".to_owned());
        run_input.usage_evidence = Some("ab".to_owned());
        assert!(validate_asset_run_prepare(&run_input).is_err());
        run_input.usage_evidence = None;
        assert!(validate_asset_run_prepare(&run_input).is_ok());
        assert!(valid_command_key(&asset_prepare_key(nonce).expect("key")));
        assert_ne!(
            asset_prepare_key(nonce).expect("key"),
            asset_decision_key("approve", nonce).expect("key")
        );
        assert_ne!(
            asset_run_decide_key("post", nonce).expect("key"),
            asset_run_decide_key("reject", nonce).expect("key")
        );
        assert_eq!(asset_decision_key("post", nonce), None);
        assert_eq!(asset_run_decide_key("approve", nonce), None);
        assert_eq!(asset_prepare_key("short"), None);
        assert!(matches!(
            run(SummaryOnly.get_asset_policy_workspace()).expect_err("default workspace"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.get_asset_policy_detail("pol-1")).expect_err("default policy detail"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.get_asset_policy_run_detail("run-1")).expect_err("default run detail"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.prepare_asset_policy(
                &asset_prepare_input(),
                &asset_prepare_key(nonce).expect("key")
            ))
            .expect_err("default prepare"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.decide_asset_policy(
                "pol-1",
                "approve",
                1,
                "Reviewed the policy now",
                &asset_decision_key("approve", nonce).expect("key")
            ))
            .expect_err("default decide"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.prepare_asset_run(
                "pol-1",
                &run_input,
                &asset_run_prepare_key(nonce).expect("key")
            ))
            .expect_err("default run"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.decide_asset_run(
                "run-1",
                "post",
                1,
                "Reviewed the depreciation now",
                &asset_run_decide_key("post", nonce).expect("key")
            ))
            .expect_err("default run decide"),
            FinanceError::Unavailable(_)
        ));
        assert!(matches!(
            run(SummaryOnly.reverse_asset_run(
                "run-1",
                &AssetPolicyReversalInput {
                    expected_version: 2,
                    reason: "Correcting the monthly depreciation".to_owned(),
                    period_id: "period-2".to_owned(),
                    entry_date: "2026-06-15".to_owned(),
                },
                &asset_reverse_key(nonce).expect("key")
            ))
            .expect_err("default reverse"),
            FinanceError::Unavailable(_)
        ));
    }
}
