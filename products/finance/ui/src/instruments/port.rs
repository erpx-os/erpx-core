use erpx_client::wire::{escape, valid_command_key};
use erpx_client::{Transport, TransportResponse};
use serde_json::Value;

use super::{
    Access, FinanceError, HttpFinancePort, access_of_body, context_user_id, data_of,
    fixed_nonce_key, opt_str, parse_minor, req_minor, req_text, valid_date,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentAccount {
    pub id: String,
    pub chart_id: String,
    pub chart_name: String,
    pub code: String,
    pub name: String,
    pub currency: Option<String>,
    pub category: String,
    pub control_kind: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentBank {
    pub id: String,
    pub version: i64,
    pub amount_minor: i64,
    pub currency: String,
    pub transaction_date: String,
    pub external_id: String,
    pub bank_account: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentPeriod {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentContent {
    pub kind: String,
    pub number: String,
    pub name: String,
    pub chart_id: String,
    pub currency: String,
    pub start_date: String,
    pub first_due_date: Option<String>,
    pub months: i64,
    pub annual_rate_bps: i64,
    pub payment: String,
    pub principal: Option<String>,
    pub bank_account_id: String,
    pub liability_account_id: String,
    pub interest_account_id: String,
    pub right_of_use_account_id: Option<String>,
    pub accumulated_account_id: Option<String>,
    pub depreciation_account_id: Option<String>,
    pub dimensions: Vec<(String, String)>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentScheduleRow {
    pub ordinal: i64,
    pub due_date: String,
    pub payment: String,
    pub interest: String,
    pub principal: String,
    pub closing: String,
    pub depreciation: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentSchedule {
    pub principal: String,
    pub rows: Vec<InstrumentScheduleRow>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentEdition {
    pub id: String,
    pub root_id: String,
    pub parent_id: Option<String>,
    pub kind: String,
    pub number: String,
    pub name: String,
    pub chart_id: String,
    pub edition: i64,
    pub version: i64,
    pub status: String,
    pub content: InstrumentContent,
    pub schedule: InstrumentSchedule,
    pub activation_journal_id: Option<String>,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentRunResult {
    pub payment: String,
    pub interest: String,
    pub principal: String,
    pub closing: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentRun {
    pub id: String,
    pub instrument_id: String,
    pub kind: String,
    pub ordinal: i64,
    pub version: i64,
    pub status: String,
    pub period_id: String,
    pub entry_date: String,
    pub bank_transaction_id: String,
    pub bank_version: i64,
    pub reason: String,
    pub result: InstrumentRunResult,
    pub journal_id: Option<String>,
    pub reversal_journal_id: Option<String>,
    pub prepared_by: String,
    pub reviewed_by: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentWorkspace {
    pub editions: Vec<InstrumentEdition>,
    pub runs: Vec<InstrumentRun>,
    pub accounts: Vec<InstrumentAccount>,
    pub periods: Vec<InstrumentPeriod>,
    pub bank: Vec<InstrumentBank>,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentRunDetail {
    pub run: InstrumentRun,
    pub edition: Option<InstrumentEdition>,
    pub access: Access,
    pub viewer_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InstrumentRunDetailOutcome {
    Found(InstrumentRunDetail),
    Missing,
    Denied,
    Duplicate,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentPrepareInput {
    pub kind: String,
    pub number: String,
    pub name: String,
    pub chart_id: String,
    pub currency: String,
    pub start_date: String,
    pub first_due_date: Option<String>,
    pub months: i64,
    pub annual_rate_bps: i64,
    pub payment: String,
    pub principal: Option<String>,
    pub bank_account_id: String,
    pub liability_account_id: String,
    pub interest_account_id: String,
    pub right_of_use_account_id: Option<String>,
    pub accumulated_account_id: Option<String>,
    pub depreciation_account_id: Option<String>,
    pub dimensions: Vec<(String, String)>,
    pub reason: String,
    pub period_id: String,
    pub parent_id: Option<String>,
    pub parent_version: Option<i64>,
    pub bank_transaction_id: Option<String>,
    pub bank_version: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentRunPrepareInput {
    pub expected_version: i64,
    pub kind: String,
    pub period_id: String,
    pub entry_date: String,
    pub bank_transaction_id: String,
    pub bank_version: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstrumentReverseInput {
    pub expected_version: i64,
    pub reason: String,
    pub period_id: String,
    pub entry_date: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedInstrument {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub principal: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedInstrument {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedInstrumentRun {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub result: InstrumentRunResult,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReversedInstrument {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub reversal_journal_id: String,
}


fn instrument_account_of(row: &Value) -> Option<InstrumentAccount> {
    Some(InstrumentAccount {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        chart_id: req_text(row, "chart_id").filter(|value| !value.is_empty())?,
        chart_name: req_text(row, "chart_name")?,
        code: req_text(row, "code")?,
        name: req_text(row, "name")?,
        currency: opt_str(row, "currency")
            .filter(|value| value.chars().count() == 3),
        category: req_text(row, "category")?,
        control_kind: req_text(row, "control_kind")?,
    })
}

fn instrument_bank_of(row: &Value) -> Option<InstrumentBank> {
    Some(InstrumentBank {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        amount_minor: req_minor(row, "amount_minor")?,
        currency: req_text(row, "currency")
            .filter(|value| value.chars().count() == 3)?,
        transaction_date: req_text(row, "transaction_date")
            .filter(|value| valid_date(value))?,
        external_id: req_text(row, "external_id")?,
        bank_account: req_text(row, "bank_account")?,
    })
}

fn instrument_period_of(row: &Value) -> Option<InstrumentPeriod> {
    Some(InstrumentPeriod {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        name: req_text(row, "name")?,
        start_date: req_text(row, "start_date").filter(|value| valid_date(value))?,
        end_date: req_text(row, "end_date").filter(|value| valid_date(value))?,
    })
}

pub fn instrument_money_minor(text: &str) -> Option<i64> {
    parse_minor(text.trim())
}

fn instrument_json_text(row: &Value, key: &str) -> Option<Value> {
    let raw = req_text(row, key)?;
    serde_json::from_str(&raw).ok()
}

fn instrument_content_of(row: &Value) -> Option<InstrumentContent> {
    let dimensions_row = row.get("dimensions")?.as_object()?;
    let mut dimensions: Vec<(String, String)> = Vec::new();
    for (code, value) in dimensions_row {
        dimensions.push((code.clone(), value.as_str()?.to_owned()));
    }
    dimensions.sort();
    Some(InstrumentContent {
        kind: req_text(row, "kind")?,
        number: req_text(row, "number")?,
        name: req_text(row, "name")?,
        chart_id: req_text(row, "chartId")?,
        currency: req_text(row, "currency")
            .filter(|value| value.chars().count() == 3)?,
        start_date: req_text(row, "startDate").filter(|value| valid_date(value))?,
        first_due_date: opt_str(row, "firstDueDate")
            .filter(|value| valid_date(value)),
        months: req_minor(row, "months").filter(|value| (1..=240).contains(value))?,
        annual_rate_bps: req_minor(row, "annualRateBps")
            .filter(|value| (0..=100_000).contains(value))?,
        payment: req_text(row, "payment")
            .filter(|value| instrument_money_minor(value).is_some_and(|minor| minor > 0))?,
        principal: opt_str(row, "principal").filter(|value| {
            instrument_money_minor(value).is_some_and(|minor| minor > 0)
        }),
        bank_account_id: req_text(row, "bankAccountId")?,
        liability_account_id: req_text(row, "liabilityAccountId")?,
        interest_account_id: req_text(row, "interestAccountId")?,
        right_of_use_account_id: opt_str(row, "rightOfUseAccountId")
            .filter(|value| !value.is_empty()),
        accumulated_account_id: opt_str(row, "accumulatedAccountId")
            .filter(|value| !value.is_empty()),
        depreciation_account_id: opt_str(row, "depreciationAccountId")
            .filter(|value| !value.is_empty()),
        dimensions,
        reason: req_text(row, "reason")?,
    })
}

fn instrument_schedule_row_of(row: &Value) -> Option<InstrumentScheduleRow> {
    Some(InstrumentScheduleRow {
        ordinal: req_minor(row, "ordinal").filter(|value| *value >= 1)?,
        due_date: req_text(row, "dueDate").filter(|value| valid_date(value))?,
        payment: req_text(row, "payment")
            .filter(|value| instrument_money_minor(value).is_some_and(|minor| minor > 0))?,
        interest: req_text(row, "interest")
            .filter(|value| instrument_money_minor(value).is_some())?,
        principal: req_text(row, "principal")
            .filter(|value| instrument_money_minor(value).is_some())?,
        closing: req_text(row, "closing")
            .filter(|value| instrument_money_minor(value).is_some())?,
        depreciation: req_text(row, "depreciation")
            .filter(|value| instrument_money_minor(value).is_some())?,
    })
}

fn instrument_schedule_of(row: &Value) -> Option<InstrumentSchedule> {
    let principal = req_text(row, "principal")?;
    if instrument_money_minor(&principal).is_none_or(|minor| minor <= 0) {
        return None;
    }
    let rows_raw = row.get("rows")?.as_array()?;
    if rows_raw.is_empty() || rows_raw.len() > 240 {
        return None;
    }
    let mut rows = Vec::new();
    for (index, item) in rows_raw.iter().enumerate() {
        let parsed = instrument_schedule_row_of(item)?;
        if parsed.ordinal != index as i64 + 1 {
            return None;
        }
        rows.push(parsed);
    }
    Some(InstrumentSchedule { principal, rows })
}

fn instrument_edition_of(row: &Value) -> Option<InstrumentEdition> {
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "draft" | "active" | "closed" | "superseded" | "rejected"
    ) {
        return None;
    }
    let kind = req_text(row, "kind")?;
    if !matches!(kind.as_str(), "lease" | "loan") {
        return None;
    }
    let content_value = instrument_json_text(row, "content_json")?;
    let content = instrument_content_of(&content_value)?;
    if content.kind != kind {
        return None;
    }
    let schedule_value = instrument_json_text(row, "schedule_json")?;
    let schedule = instrument_schedule_of(&schedule_value)?;
    let number = req_text(row, "number").filter(|value| !value.is_empty())?;
    if content.number != number {
        return None;
    }
    Some(InstrumentEdition {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        root_id: req_text(row, "root_id").filter(|value| !value.is_empty())?,
        parent_id: opt_str(row, "parent_id").filter(|value| !value.is_empty()),
        kind,
        number,
        name: req_text(row, "name").filter(|value| !value.is_empty())?,
        chart_id: req_text(row, "chart_id").filter(|value| !value.is_empty())?,
        edition: req_minor(row, "edition").filter(|value| *value >= 1)?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        status,
        content,
        schedule,
        activation_journal_id: opt_str(row, "activation_journal_id")
            .filter(|value| !value.is_empty()),
        prepared_by: req_text(row, "prepared_by")?,
        reviewed_by: opt_str(row, "reviewed_by").filter(|value| !value.is_empty()),
        reason: req_text(row, "reason")?,
    })
}

fn instrument_run_result_of(row: &Value) -> Option<InstrumentRunResult> {
    Some(InstrumentRunResult {
        payment: req_text(row, "payment")
            .filter(|value| instrument_money_minor(value).is_some_and(|minor| minor > 0))?,
        interest: req_text(row, "interest")
            .filter(|value| instrument_money_minor(value).is_some())?,
        principal: req_text(row, "principal")
            .filter(|value| instrument_money_minor(value).is_some())?,
        closing: req_text(row, "closing")
            .filter(|value| instrument_money_minor(value).is_some())?,
    })
}

fn instrument_run_of(row: &Value) -> Option<InstrumentRun> {
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "draft" | "posted" | "rejected" | "reversed"
    ) {
        return None;
    }
    let kind = req_text(row, "kind")?;
    if !matches!(kind.as_str(), "payment" | "payoff") {
        return None;
    }
    let input_value = instrument_json_text(row, "input_json")?;
    let result_value = instrument_json_text(row, "result_json")?;
    let result = instrument_run_result_of(&result_value)?;
    if req_text(&input_value, "kind").as_deref() != Some(kind.as_str()) {
        return None;
    }
    let bank_transaction_id = req_text(&input_value, "bankTransactionId")?;
    if req_text(row, "bank_transaction_id").as_deref() != Some(bank_transaction_id.as_str()) {
        return None;
    }
    Some(InstrumentRun {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        instrument_id: req_text(row, "instrument_id")?,
        kind,
        ordinal: req_minor(row, "ordinal").filter(|value| *value >= 1)?,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        status,
        period_id: req_text(&input_value, "periodId")?,
        entry_date: req_text(&input_value, "entryDate")
            .filter(|value| valid_date(value))?,
        bank_transaction_id,
        bank_version: req_minor(&input_value, "bankVersion")
            .filter(|value| *value >= 1)?,
        reason: req_text(&input_value, "reason")?,
        result,
        journal_id: opt_str(row, "journal_id").filter(|value| !value.is_empty()),
        reversal_journal_id: opt_str(row, "reversal_journal_id")
            .filter(|value| !value.is_empty()),
        prepared_by: req_text(row, "prepared_by")?,
        reviewed_by: opt_str(row, "reviewed_by").filter(|value| !value.is_empty()),
    })
}

fn instrument_workspace_of(
    data: &Value,
    access: Access,
    viewer_id: Option<String>,
) -> Result<InstrumentWorkspace, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed instrument workspace".into());
    let editions_raw = data
        .get("editions")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut editions = Vec::new();
    for row in editions_raw {
        editions.push(instrument_edition_of(row).ok_or_else(malformed)?);
    }
    let runs_raw = data
        .get("runs")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut runs = Vec::new();
    for row in runs_raw {
        runs.push(instrument_run_of(row).ok_or_else(malformed)?);
    }
    let accounts_raw = data
        .get("accounts")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut accounts = Vec::new();
    for row in accounts_raw {
        accounts.push(instrument_account_of(row).ok_or_else(malformed)?);
    }
    let periods_raw = data
        .get("periods")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut periods = Vec::new();
    for row in periods_raw {
        periods.push(instrument_period_of(row).ok_or_else(malformed)?);
    }
    let bank_raw = data
        .get("bank")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    let mut bank = Vec::new();
    for row in bank_raw {
        bank.push(instrument_bank_of(row).ok_or_else(malformed)?);
    }
    Ok(InstrumentWorkspace {
        editions,
        runs,
        accounts,
        periods,
        bank,
        access,
        viewer_id,
    })
}

fn prepared_instrument_of(data: &Value) -> Result<PreparedInstrument, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared instrument".into());
    let prepared = PreparedInstrument {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        principal: req_text(data, "principal")
            .filter(|value| instrument_money_minor(value).is_some_and(|minor| minor > 0))
            .ok_or_else(malformed)?,
    };
    if prepared.status != "draft" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn decided_instrument_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    want_status: &str,
    want_journal: bool,
) -> Result<DecidedInstrument, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed instrument decision".into());
    let decided = DecidedInstrument {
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

fn prepared_instrument_run_of(
    data: &Value,
) -> Result<PreparedInstrumentRun, FinanceError> {
    let malformed =
        || FinanceError::Unavailable("malformed prepared instrument payment".into());
    let result_row = data.get("result").ok_or_else(malformed)?;
    let prepared = PreparedInstrumentRun {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        result: instrument_run_result_of(result_row).ok_or_else(malformed)?,
    };
    if prepared.status != "draft" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn reversed_instrument_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<ReversedInstrument, FinanceError> {
    let malformed =
        || FinanceError::Unavailable("malformed reversed instrument payment".into());
    let reversed = ReversedInstrument {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        reversal_journal_id: req_text(data, "reversalJournalId")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    if reversed.id != id || reversed.status != "reversed" || reversed.version != wanted {
        return Err(malformed());
    }
    Ok(reversed)
}

fn instrument_text(input: &str, max: usize) -> bool {
    (1..=max).contains(&input.trim().encode_utf16().count())
}

fn instrument_positive_money(text: &str) -> bool {
    instrument_money_minor(text).is_some_and(|minor| minor > 0)
}

pub fn validate_instrument_prepare(input: &InstrumentPrepareInput) -> Result<(), String> {
    if !matches!(input.kind.trim(), "lease" | "loan") {
        return Err("Choose lease or loan.".into());
    }
    if !instrument_text(&input.number, 100) {
        return Err("Enter an instrument number of at most 100 characters.".into());
    }
    if !instrument_text(&input.name, 200) {
        return Err("Enter an instrument name of at most 200 characters.".into());
    }
    if input.chart_id.trim().is_empty() {
        return Err("Choose the chart.".into());
    }
    let currency = input.currency.trim();
    if currency.chars().count() != 3 || !currency.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err("Use a three-letter currency code.".into());
    }
    if !valid_date(input.start_date.trim()) {
        return Err("Choose a valid start date.".into());
    }
    if let Some(first_due) = &input.first_due_date {
        if !valid_date(first_due.trim())
            || first_due.trim() <= input.start_date.trim()
        {
            return Err("First due date must be a valid date after the start date.".into());
        }
    }
    if !(1..=240).contains(&input.months) {
        return Err("Use a term between 1 and 240 months.".into());
    }
    if !(0..=100_000).contains(&input.annual_rate_bps) {
        return Err("Enter an annual rate between 0 and 1,000.00%.".into());
    }
    if !instrument_positive_money(&input.payment) {
        return Err("Enter a monthly payment greater than zero, with at most two decimal places.".into());
    }
    if input.bank_account_id.trim().is_empty() {
        return Err("Choose the bank account.".into());
    }
    if input.liability_account_id.trim().is_empty() {
        return Err("Choose the liability account.".into());
    }
    if input.interest_account_id.trim().is_empty() {
        return Err("Choose the interest expense account.".into());
    }
    if input.kind.trim() == "loan" {
        match &input.principal {
            Some(text) if instrument_positive_money(text) => {}
            _ => {
                return Err(
                    "Enter the loan principal greater than zero, with at most two decimal places."
                        .into(),
                );
            }
        }
        if input.bank_transaction_id.as_ref().is_none_or(|text| text.trim().is_empty())
            || input.bank_version.is_none_or(|version| version < 1)
        {
            return Err("Match the opening principal to its unmatched bank credit.".into());
        }
    }
    if let Some(text) = &input.principal
        && !instrument_positive_money(text)
    {
        return Err("Enter the principal greater than zero, with at most two decimal places.".into());
    }
    if input.kind.trim() == "lease"
        && [
            &input.right_of_use_account_id,
            &input.accumulated_account_id,
            &input.depreciation_account_id,
        ]
        .iter()
        .any(|value| value.as_ref().is_none_or(|text| text.trim().is_empty()))
    {
        return Err("Choose the right-of-use, accumulated depreciation and depreciation expense accounts for a lease.".into());
    }
    for value in [
        &input.right_of_use_account_id,
        &input.accumulated_account_id,
        &input.depreciation_account_id,
        &input.parent_id,
        &input.bank_transaction_id,
    ] {
        if let Some(text) = value
            && text.trim().is_empty()
        {
            return Err("Choose the required accounts and matches, or leave them unset.".into());
        }
    }
    if input.parent_version.is_some_and(|version| version < 1)
        || input.bank_version.is_some_and(|version| version < 1)
    {
        return Err("Refresh the instrument and bank evidence, then prepare it again.".into());
    }
    let mut seen: Vec<String> = Vec::new();
    for (code, value) in &input.dimensions {
        let code = code.trim();
        if code.is_empty() || value.trim().is_empty() {
            return Err("Each dimension needs a code and a value.".into());
        }
        if seen.iter().any(|known| known == code) {
            return Err("Each dimension code can appear once.".into());
        }
        seen.push(code.to_owned());
    }
    if !(3..=2000).contains(&input.reason.trim().encode_utf16().count()) {
        return Err("Give a preparation reason of at least 3 characters (at most 2,000).".into());
    }
    if input.period_id.trim().is_empty() {
        return Err("Choose the open activation period.".into());
    }
    Ok(())
}

pub fn instrument_prepare_body(input: &InstrumentPrepareInput) -> Result<String, String> {
    validate_instrument_prepare(input)?;
    let mut body = serde_json::json!({
        "kind": input.kind.trim(),
        "number": input.number.trim(),
        "name": input.name.trim(),
        "chartId": input.chart_id.trim(),
        "currency": input.currency.trim().to_uppercase(),
        "startDate": input.start_date.trim(),
        "months": input.months,
        "annualRateBps": input.annual_rate_bps,
        "payment": input.payment.trim(),
        "bankAccountId": input.bank_account_id.trim(),
        "liabilityAccountId": input.liability_account_id.trim(),
        "interestAccountId": input.interest_account_id.trim(),
        "dimensions": input
            .dimensions
            .iter()
            .map(|(code, value)| (code.trim(), value.trim()))
            .collect::<std::collections::BTreeMap<&str, &str>>(),
        "reason": input.reason.trim(),
        "periodId": input.period_id.trim(),
    });
    if let Some(value) = &input.first_due_date {
        body["firstDueDate"] = Value::String(value.trim().to_owned());
    }
    if let Some(value) = &input.principal {
        body["principal"] = Value::String(value.trim().to_owned());
    }
    if let Some(value) = &input.right_of_use_account_id {
        body["rightOfUseAccountId"] = Value::String(value.trim().to_owned());
    }
    if let Some(value) = &input.accumulated_account_id {
        body["accumulatedAccountId"] = Value::String(value.trim().to_owned());
    }
    if let Some(value) = &input.depreciation_account_id {
        body["depreciationAccountId"] = Value::String(value.trim().to_owned());
    }
    if let Some(value) = &input.parent_id {
        body["parentId"] = Value::String(value.trim().to_owned());
    }
    if let Some(value) = input.parent_version {
        body["parentVersion"] = Value::from(value);
    }
    if let Some(value) = &input.bank_transaction_id {
        body["bankTransactionId"] = Value::String(value.trim().to_owned());
    }
    if let Some(value) = input.bank_version {
        body["bankVersion"] = Value::from(value);
    }
    Ok(body.to_string())
}

pub fn validate_instrument_decision(
    expected_version: i64,
    reason: &str,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the instrument, then decide it again.".into());
    }
    if !(3..=2000).contains(&reason.trim().encode_utf16().count()) {
        return Err("Give a review reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn instrument_decision_body(
    expected_version: i64,
    reason: &str,
) -> Result<String, String> {
    validate_instrument_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn validate_instrument_run(input: &InstrumentRunPrepareInput) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the instrument, then prepare the payment again.".into());
    }
    if !matches!(input.kind.trim(), "payment" | "payoff") {
        return Err("Choose a scheduled payment or a full payoff.".into());
    }
    if input.period_id.trim().is_empty() {
        return Err("Choose the open accounting period.".into());
    }
    if !valid_date(input.entry_date.trim()) {
        return Err("Choose a valid entry date.".into());
    }
    if input.bank_transaction_id.trim().is_empty() {
        return Err("Match the payment to an unmatched bank debit.".into());
    }
    if !(1..=9_007_199_254_740_990).contains(&input.bank_version) {
        return Err("Refresh the bank evidence, then prepare the payment again.".into());
    }
    if !(3..=2000).contains(&input.reason.trim().encode_utf16().count()) {
        return Err("Give a payment reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn instrument_run_body(input: &InstrumentRunPrepareInput) -> Result<String, String> {
    validate_instrument_run(input)?;
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "kind": input.kind.trim(),
        "periodId": input.period_id.trim(),
        "entryDate": input.entry_date.trim(),
        "bankTransactionId": input.bank_transaction_id.trim(),
        "bankVersion": input.bank_version,
        "reason": input.reason.trim(),
    })
    .to_string())
}

pub fn validate_instrument_reverse(input: &InstrumentReverseInput) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&input.expected_version) {
        return Err("Refresh the payment, then reverse it again.".into());
    }
    if input.period_id.trim().is_empty() {
        return Err("Choose the open reversal period.".into());
    }
    if !valid_date(input.entry_date.trim()) {
        return Err("Choose a valid entry date.".into());
    }
    if !(3..=2000).contains(&input.reason.trim().encode_utf16().count()) {
        return Err("Give a reversal reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn instrument_reverse_body(input: &InstrumentReverseInput) -> Result<String, String> {
    validate_instrument_reverse(input)?;
    Ok(serde_json::json!({
        "expectedVersion": input.expected_version,
        "reason": input.reason.trim(),
        "periodId": input.period_id.trim(),
        "entryDate": input.entry_date.trim(),
    })
    .to_string())
}

pub fn instrument_prepare_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-instrument-prepare", nonce)
}

pub fn instrument_decision_key(approve: bool, nonce: &str) -> Option<String> {
    fixed_nonce_key(
        if approve {
            "finance-instrument-approve"
        } else {
            "finance-instrument-reject"
        },
        nonce,
    )
}

pub fn instrument_run_prepare_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-instrument-run-prepare", nonce)
}

pub fn instrument_run_decision_key(post: bool, nonce: &str) -> Option<String> {
    fixed_nonce_key(
        if post {
            "finance-instrument-run-post"
        } else {
            "finance-instrument-run-reject"
        },
        nonce,
    )
}

pub fn instrument_reverse_key(nonce: &str) -> Option<String> {
    fixed_nonce_key("finance-instrument-run-reverse", nonce)
}


const INSTRUMENT_EDITION_WORKSPACE_CAP: usize = 500;
const INSTRUMENT_RUN_WORKSPACE_CAP: usize = 500;

fn instrument_run_detail_of(
    workspace: &InstrumentWorkspace,
    id: &str,
) -> Result<InstrumentRunDetailOutcome, FinanceError> {
    let mut found = workspace.runs.iter().filter(|run| run.id == id);
    let run = match (found.next(), found.next()) {
        (None, _) => {
            return if workspace.runs.len() >= INSTRUMENT_RUN_WORKSPACE_CAP {
                Err(FinanceError::Unavailable(
                    "instrument payment detail is not available in the truncated instrument workspace"
                        .into(),
                ))
            } else {
                Ok(InstrumentRunDetailOutcome::Missing)
            };
        }
        (Some(_), Some(_)) => return Ok(InstrumentRunDetailOutcome::Duplicate),
        (Some(run), None) => run,
    };
    let mut editions = workspace
        .editions
        .iter()
        .filter(|edition| edition.id == run.instrument_id);
    let edition = match (editions.next(), editions.next()) {
        (None, _) => {
            if workspace.editions.len() >= INSTRUMENT_EDITION_WORKSPACE_CAP {
                return Err(FinanceError::Unavailable(
                    "instrument payment detail is not available in the truncated instrument workspace"
                        .into(),
                ));
            }
            None
        }
        (Some(edition), None) => Some(edition.clone()),
        (Some(_), Some(_)) => return Ok(InstrumentRunDetailOutcome::Duplicate),
    };
    Ok(InstrumentRunDetailOutcome::Found(InstrumentRunDetail {
        run: run.clone(),
        edition,
        access: workspace.access.clone(),
        viewer_id: workspace.viewer_id.clone(),
    }))
}


impl<T: Transport> HttpFinancePort<T> {
    pub(super) fn instrument_workspace_data(&self) -> Result<InstrumentWorkspace, FinanceError> {
        let reply = self.get("/instruments")?;
        let data = data_of(&reply.body)?;
        instrument_workspace_of(
            &data,
            access_of_body(&reply.body).unwrap_or_default(),
            context_user_id(&reply.body),
        )
    }

    pub(super) fn instrument_detail_source(&self) -> Result<Option<InstrumentWorkspace>, FinanceError> {
        match self.instrument_workspace_data() {
            Ok(workspace) => Ok(Some(workspace)),
            Err(FinanceError::Forbidden(_) | FinanceError::Unauthorized) => Ok(None),
            Err(error) => Err(error),
        }
    }

    pub(super) fn instrument_run_detail(&self, id: &str) -> Result<InstrumentRunDetailOutcome, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid(
                "instrument payment id is required".into(),
            ));
        }
        match self.instrument_detail_source()? {
            Some(workspace) => instrument_run_detail_of(&workspace, id),
            None => Ok(InstrumentRunDetailOutcome::Denied),
        }
    }

    pub(super) fn instrument_post(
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

    pub(super) fn prepare_instrument_record(
        &self,
        input: &InstrumentPrepareInput,
        key: &str,
    ) -> Result<PreparedInstrument, FinanceError> {
        let body = instrument_prepare_body(input).map_err(FinanceError::Invalid)?;
        let reply = self.instrument_post("/instruments", &body, key)?;
        prepared_instrument_of(&data_of(&reply.body)?)
    }

    pub(super) fn decide_instrument_record(
        &self,
        id: &str,
        approve: bool,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedInstrument, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("instrument id is required".into()));
        }
        let body = instrument_decision_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!(
            "/instruments/{}/{}",
            escape(id),
            if approve { "approve" } else { "reject" }
        );
        let reply = self.instrument_post(&suffix, &body, key)?;
        decided_instrument_of(
            &data_of(&reply.body)?,
            id,
            expected_version,
            if approve { "active" } else { "rejected" },
            approve,
        )
    }

    pub(super) fn prepare_instrument_run_record(
        &self,
        id: &str,
        input: &InstrumentRunPrepareInput,
        key: &str,
    ) -> Result<PreparedInstrumentRun, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("instrument id is required".into()));
        }
        let body = instrument_run_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/instruments/{}/runs", escape(id));
        let reply = self.instrument_post(&suffix, &body, key)?;
        prepared_instrument_run_of(&data_of(&reply.body)?)
    }

    pub(super) fn decide_instrument_run_record(
        &self,
        id: &str,
        post: bool,
        expected_version: i64,
        reason: &str,
        key: &str,
    ) -> Result<DecidedInstrument, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("instrument payment id is required".into()));
        }
        let body = instrument_decision_body(expected_version, reason)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!(
            "/instrument-runs/{}/{}",
            escape(id),
            if post { "post" } else { "reject" }
        );
        let reply = self.instrument_post(&suffix, &body, key)?;
        decided_instrument_of(
            &data_of(&reply.body)?,
            id,
            expected_version,
            if post { "posted" } else { "rejected" },
            post,
        )
    }

    pub(super) fn reverse_instrument_run_record(
        &self,
        id: &str,
        input: &InstrumentReverseInput,
        key: &str,
    ) -> Result<ReversedInstrument, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid("instrument payment id is required".into()));
        }
        let body = instrument_reverse_body(input).map_err(FinanceError::Invalid)?;
        let suffix = format!("/instrument-runs/{}/reverse", escape(id));
        let reply = self.instrument_post(&suffix, &body, key)?;
        reversed_instrument_of(&data_of(&reply.body)?, id, input.expected_version)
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

    fn instrument_content_json(kind: &str, principal: Option<&str>) -> String {
        let mut value = serde_json::json!({
            "kind": kind,
            "number": "LN-1",
            "name": "Van loan",
            "chartId": "chart-1",
            "currency": "THB",
            "startDate": "2026-01-01",
            "months": 12,
            "annualRateBps": 600,
            "payment": "100.00",
            "bankAccountId": "acct-bank",
            "liabilityAccountId": "acct-liab",
            "interestAccountId": "acct-int",
            "dimensions": {"branch": "hq"},
            "reason": "Finance the delivery van"
        });
        if let Some(text) = principal {
            value["principal"] = Value::String(text.to_owned());
        }
        if kind == "lease" {
            value["rightOfUseAccountId"] = Value::String("acct-rou".to_owned());
            value["accumulatedAccountId"] = Value::String("acct-accum".to_owned());
            value["depreciationAccountId"] = Value::String("acct-depr".to_owned());
        }
        value.to_string()
    }

    fn instrument_schedule_json() -> String {
        serde_json::json!({
            "policy": "test",
            "principal": "1100.00",
            "rows": [
                {"ordinal": 1, "dueDate": "2026-02-01", "opening": "1100.00", "payment": "100.00", "interest": "5.50", "principal": "94.50", "closing": "1005.50", "depreciation": "0.00"},
                {"ordinal": 2, "dueDate": "2026-03-01", "opening": "1005.50", "payment": "100.00", "interest": "5.03", "principal": "94.97", "closing": "910.53", "depreciation": "0.00"}
            ]
        })
        .to_string()
    }

    fn instrument_edition_row(id: &str, status: &str, version: i64) -> Value {
        serde_json::json!({
            "id": id,
            "root_id": "root-1",
            "parent_id": null,
            "kind": "loan",
            "number": "LN-1",
            "name": "Van loan",
            "chart_id": "chart-1",
            "edition": 1,
            "version": version,
            "status": status,
            "content_json": instrument_content_json("loan", Some("1100.00")),
            "schedule_json": instrument_schedule_json(),
            "activation_journal_id": null,
            "prepared_by": "user-1",
            "reviewed_by": null,
            "reason": "Finance the delivery van"
        })
    }

    fn instrument_run_row(id: &str, status: &str, version: i64) -> Value {
        serde_json::json!({
            "id": id,
            "instrument_id": "inst-1",
            "bank_transaction_id": "bank-1",
            "kind": "payment",
            "ordinal": 1,
            "version": version,
            "status": status,
            "input_json": serde_json::json!({
                "expectedVersion": 2,
                "kind": "payment",
                "periodId": "period-1",
                "entryDate": "2026-02-01",
                "bankTransactionId": "bank-1",
                "bankVersion": 3,
                "reason": "February repayment"
            }).to_string(),
            "result_json": serde_json::json!({
                "ordinal": 1, "dueDate": "2026-02-01", "opening": "1100.00",
                "payment": "100.00", "interest": "5.50", "principal": "94.50",
                "closing": "1005.50", "depreciation": "0.00"
            }).to_string(),
            "journal_id": null,
            "reversal_journal_id": null,
            "prepared_by": "user-2",
            "reviewed_by": null
        })
    }

    fn instrument_workspace_body() -> String {
        serde_json::json!({
            "data": {
                "editions": [instrument_edition_row("inst-1", "active", 2)],
                "runs": [instrument_run_row("run-1", "draft", 1)],
                "accounts": [
                    {"id":"acct-bank","chart_id":"chart-1","code":"1010","name":"Bank","currency":"THB","category":"asset","control_kind":"bank","chart_name":"Main chart"},
                    {"id":"acct-liab","chart_id":"chart-1","code":"2510","name":"Loan","currency":"THB","category":"liability","control_kind":"none","chart_name":"Main chart"}
                ],
                "periods": [
                    {"id":"period-1","name":"2026-02","start_date":"2026-02-01","end_date":"2026-02-28"}
                ],
                "bank": [
                    {"id":"bank-1","version":3,"amount_minor":-10000,"currency":"THB","transaction_date":"2026-02-01","external_id":"TX-1","bank_account":"acct-bank"}
                ]
            },
            "context": {"permissions": ["finance.read", "finance.write"], "userId": "user-9"}
        })
        .to_string()
    }

    fn instrument_loan_input() -> InstrumentPrepareInput {
        InstrumentPrepareInput {
            kind: "loan".to_owned(),
            number: "LN-1".to_owned(),
            name: "Van loan".to_owned(),
            chart_id: "chart-1".to_owned(),
            currency: "thb".to_owned(),
            start_date: "2026-01-01".to_owned(),
            first_due_date: None,
            months: 12,
            annual_rate_bps: 600,
            payment: "100.00".to_owned(),
            principal: Some("1100.00".to_owned()),
            bank_account_id: "acct-bank".to_owned(),
            liability_account_id: "acct-liab".to_owned(),
            interest_account_id: "acct-int".to_owned(),
            right_of_use_account_id: None,
            accumulated_account_id: None,
            depreciation_account_id: None,
            dimensions: vec![("branch".to_owned(), "hq".to_owned())],
            reason: "Finance the delivery van".to_owned(),
            period_id: "period-1".to_owned(),
            parent_id: None,
            parent_version: None,
            bank_transaction_id: Some("bank-1".to_owned()),
            bank_version: Some(3),
        }
    }

    #[test]
    fn instrument_prepare_validates_server_rules() {
        assert!(validate_instrument_prepare(&instrument_loan_input()).is_ok());
        let mut lease = instrument_loan_input();
        lease.kind = "lease".to_owned();
        lease.principal = None;
        lease.bank_transaction_id = None;
        lease.bank_version = None;
        assert!(validate_instrument_prepare(&lease).is_err());
        lease.right_of_use_account_id = Some("acct-rou".to_owned());
        lease.accumulated_account_id = Some("acct-accum".to_owned());
        lease.depreciation_account_id = Some("acct-depr".to_owned());
        assert!(validate_instrument_prepare(&lease).is_ok());
        let mut no_principal = instrument_loan_input();
        no_principal.principal = None;
        assert!(validate_instrument_prepare(&no_principal).is_err());
        let mut no_bank = instrument_loan_input();
        no_bank.bank_transaction_id = None;
        assert!(validate_instrument_prepare(&no_bank).is_err());
        let mut scale = instrument_loan_input();
        scale.payment = "100.001".to_owned();
        assert!(validate_instrument_prepare(&scale).is_err());
        let mut zero = instrument_loan_input();
        zero.payment = "0".to_owned();
        assert!(validate_instrument_prepare(&zero).is_err());
        let mut due = instrument_loan_input();
        due.first_due_date = Some("2026-01-01".to_owned());
        assert!(validate_instrument_prepare(&due).is_err());
        let mut dup = instrument_loan_input();
        dup.dimensions = vec![
            ("branch".to_owned(), "hq".to_owned()),
            ("branch".to_owned(), "north".to_owned()),
        ];
        assert!(validate_instrument_prepare(&dup).is_err());
        let mut months = instrument_loan_input();
        months.months = 241;
        assert!(validate_instrument_prepare(&months).is_err());
        let mut rate = instrument_loan_input();
        rate.annual_rate_bps = 100_001;
        assert!(validate_instrument_prepare(&rate).is_err());
    }

    #[test]
    fn instrument_bodies_and_keys_are_exact() {
        assert_eq!(
            instrument_prepare_body(&instrument_loan_input()).expect("body"),
            r#"{"annualRateBps":600,"bankAccountId":"acct-bank","bankTransactionId":"bank-1","bankVersion":3,"chartId":"chart-1","currency":"THB","dimensions":{"branch":"hq"},"interestAccountId":"acct-int","kind":"loan","liabilityAccountId":"acct-liab","months":12,"name":"Van loan","number":"LN-1","payment":"100.00","periodId":"period-1","principal":"1100.00","reason":"Finance the delivery van","startDate":"2026-01-01"}"#
        );
        assert_eq!(
            instrument_decision_body(2, "  Terms checked against the agreement  ").expect("body"),
            r#"{"expectedVersion":2,"reason":"Terms checked against the agreement"}"#
        );
        let run = InstrumentRunPrepareInput {
            expected_version: 2,
            kind: "payment".to_owned(),
            period_id: "period-1".to_owned(),
            entry_date: "2026-02-01".to_owned(),
            bank_transaction_id: "bank-1".to_owned(),
            bank_version: 3,
            reason: "February repayment".to_owned(),
        };
        assert_eq!(
            instrument_run_body(&run).expect("body"),
            r#"{"bankTransactionId":"bank-1","bankVersion":3,"entryDate":"2026-02-01","expectedVersion":2,"kind":"payment","periodId":"period-1","reason":"February repayment"}"#
        );
        assert!(instrument_run_body(&InstrumentRunPrepareInput {
            bank_version: 0,
            ..run.clone()
        })
        .is_err());
        let reverse = InstrumentReverseInput {
            expected_version: 2,
            reason: "Wrong bank debit matched".to_owned(),
            period_id: "period-2".to_owned(),
            entry_date: "2026-02-03".to_owned(),
        };
        assert_eq!(
            instrument_reverse_body(&reverse).expect("body"),
            r#"{"entryDate":"2026-02-03","expectedVersion":2,"periodId":"period-2","reason":"Wrong bank debit matched"}"#
        );
        for key in [
            instrument_prepare_key("0123456789abcdef0123456789abcdef"),
            instrument_decision_key(true, "0123456789abcdef0123456789abcdef"),
            instrument_decision_key(false, "0123456789abcdef0123456789abcdef"),
            instrument_run_prepare_key("0123456789abcdef0123456789abcdef"),
            instrument_run_decision_key(true, "0123456789abcdef0123456789abcdef"),
            instrument_run_decision_key(false, "0123456789abcdef0123456789abcdef"),
            instrument_reverse_key("0123456789abcdef0123456789abcdef"),
        ] {
            let key = key.expect("key");
            assert!(valid_command_key(&key), "{key}");
        }
        assert_eq!(instrument_prepare_key("short"), None);
        assert_eq!(instrument_reverse_key("short"), None);
    }

    #[test]
    fn instrument_workspace_parses_editions_runs_options() {
        let (port, seen) = get_port(vec![reply(&instrument_workspace_body())]);
        let ws = run(port.get_instrument_workspace()).expect("workspace");
        assert_eq!(ws.editions.len(), 1);
        let edition = &ws.editions[0];
        assert_eq!(edition.status, "active");
        assert_eq!(edition.schedule.principal, "1100.00");
        assert_eq!(edition.schedule.rows.len(), 2);
        assert_eq!(edition.schedule.rows[1].closing, "910.53");
        assert_eq!(edition.content.dimensions, vec![("branch".to_owned(), "hq".to_owned())]);
        assert_eq!(edition.content.principal.as_deref(), Some("1100.00"));
        assert_eq!(ws.runs.len(), 1);
        assert_eq!(ws.runs[0].result.principal, "94.50");
        assert_eq!(ws.runs[0].bank_version, 3);
        assert_eq!(ws.accounts.len(), 2);
        assert_eq!(ws.accounts[0].control_kind, "bank");
        assert_eq!(ws.periods[0].id, "period-1");
        assert_eq!(ws.bank[0].amount_minor, -10000);
        assert_eq!(ws.viewer_id.as_deref(), Some("user-9"));
        assert!(ws.access.can_write());
        let calls = seen.lock().expect("lock");
        assert!(calls[0].ends_with("/finance/instruments"));
    }

    #[test]
    fn instrument_workspace_rejects_malformed_rows() {
        let mut body: Value = serde_json::from_str(&instrument_workspace_body()).expect("json");
        body["data"]["editions"][0]["schedule_json"] =
            Value::String(r#"{"principal":"0","rows":[]}"#.to_owned());
        let (port, _seen) = get_port(vec![reply(&body.to_string())]);
        assert_eq!(
            run(port.get_instrument_workspace()).expect_err("malformed"),
            FinanceError::Unavailable("malformed instrument workspace".into())
        );
        let mut body: Value = serde_json::from_str(&instrument_workspace_body()).expect("json");
        body["data"]["runs"][0]["status"] = Value::String("pending".to_owned());
        let (port, _seen) = get_port(vec![reply(&body.to_string())]);
        assert_eq!(
            run(port.get_instrument_workspace()).expect_err("malformed run"),
            FinanceError::Unavailable("malformed instrument workspace".into())
        );
        let mut body: Value = serde_json::from_str(&instrument_workspace_body()).expect("json");
        body["data"]["editions"][0]["content_json"] =
            Value::String(instrument_content_json("lease", None));
        let (port, _seen) = get_port(vec![reply(&body.to_string())]);
        assert_eq!(
            run(port.get_instrument_workspace()).expect_err("kind mismatch"),
            FinanceError::Unavailable("malformed instrument workspace".into())
        );
        let mut body: Value = serde_json::from_str(&instrument_workspace_body()).expect("json");
        body["data"]["accounts"][0]
            .as_object_mut()
            .expect("account")
            .remove("chart_name");
        let (port, _seen) = get_port(vec![reply(&body.to_string())]);
        assert_eq!(
            run(port.get_instrument_workspace()).expect_err("missing chart name"),
            FinanceError::Unavailable("malformed instrument workspace".into())
        );
    }

    #[test]
    fn instrument_run_detail_found_missing_denied_and_duplicate() {
        let (port, _) = get_port(vec![reply(&instrument_workspace_body())]);
        let outcome = run(port.get_instrument_run_detail("run-1")).expect("found");
        let InstrumentRunDetailOutcome::Found(detail) = outcome else {
            panic!("expected found instrument run detail");
        };
        assert_eq!(detail.run.id, "run-1");
        assert_eq!(detail.run.instrument_id, "inst-1");
        assert_eq!(
            detail.edition.map(|edition| edition.id),
            Some("inst-1".to_owned())
        );
        assert_eq!(detail.viewer_id.as_deref(), Some("user-9"));
        let (port, _) = get_port(vec![reply(&instrument_workspace_body())]);
        assert_eq!(
            run(port.get_instrument_run_detail("run-404")).expect("missing"),
            InstrumentRunDetailOutcome::Missing
        );
        let (port, _) = get_port(vec![err_reply(401, "UNAUTHORIZED", "Sign in required.")]);
        assert_eq!(
            run(port.get_instrument_run_detail("run-1")).expect("denied"),
            InstrumentRunDetailOutcome::Denied
        );
        let (port, _) = get_port(vec![err_reply(403, "FORBIDDEN", "Finance read permission is required.")]);
        assert_eq!(
            run(port.get_instrument_run_detail("run-1")).expect("forbidden"),
            InstrumentRunDetailOutcome::Denied
        );
        assert!(matches!(
            run(port.get_instrument_run_detail("  ")).expect_err("blank id"),
            FinanceError::Invalid(_)
        ));
        let mut body: Value =
            serde_json::from_str(&instrument_workspace_body()).expect("workspace json");
        let duplicate_run = body["data"]["runs"][0].clone();
        body["data"]["runs"]
            .as_array_mut()
            .expect("runs")
            .push(duplicate_run);
        let (port, _) = get_port(vec![reply(&body.to_string())]);
        assert_eq!(
            run(port.get_instrument_run_detail("run-1")).expect("duplicate run"),
            InstrumentRunDetailOutcome::Duplicate
        );
        let mut body: Value =
            serde_json::from_str(&instrument_workspace_body()).expect("workspace json");
        let duplicate_edition = body["data"]["editions"][0].clone();
        body["data"]["editions"]
            .as_array_mut()
            .expect("editions")
            .push(duplicate_edition);
        let (port, _) = get_port(vec![reply(&body.to_string())]);
        assert_eq!(
            run(port.get_instrument_run_detail("run-1")).expect("duplicate edition"),
            InstrumentRunDetailOutcome::Duplicate
        );
        let mut body: Value =
            serde_json::from_str(&instrument_workspace_body()).expect("workspace json");
        let run_row = body["data"]["runs"][0].clone();
        let runs = body["data"]["runs"].as_array_mut().expect("runs");
        runs.clear();
        for index in 0..INSTRUMENT_RUN_WORKSPACE_CAP {
            let mut row = run_row.clone();
            row["id"] = Value::String(format!("run-{index}"));
            runs.push(row);
        }
        let (port, _) = get_port(vec![reply(&body.to_string())]);
        assert!(matches!(
            run(port.get_instrument_run_detail("run-404404")).expect_err("capped runs"),
            FinanceError::Unavailable(_)
        ));
        let mut body: Value =
            serde_json::from_str(&instrument_workspace_body()).expect("workspace json");
        let edition_row = body["data"]["editions"][0].clone();
        let editions = body["data"]["editions"].as_array_mut().expect("editions");
        editions.clear();
        for index in 0..INSTRUMENT_EDITION_WORKSPACE_CAP {
            let mut row = edition_row.clone();
            row["id"] = Value::String(format!("inst-other-{index}"));
            row["content_json"] = edition_row["content_json"].clone();
            editions.push(row);
        }
        let (port, _) = get_port(vec![reply(&body.to_string())]);
        assert!(matches!(
            run(port.get_instrument_run_detail("run-1")).expect_err("capped editions"),
            FinanceError::Unavailable(_)
        ));
    }

    #[test]
    fn prepare_instrument_posts_exact_shape_with_key() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 201,
                body: r#"{"data":{"id":"inst-1","principal":"1100.00","status":"draft","version":1},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = instrument_prepare_key("0123456789abcdef0123456789abcdef").expect("key");
        let prepared = run(port.prepare_instrument(&instrument_loan_input(), &key)).expect("prepared");
        assert_eq!(prepared.id, "inst-1");
        assert_eq!(prepared.principal, "1100.00");
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/instruments"));
        assert_eq!(calls[0].2, key);
    }

    #[test]
    fn decide_instrument_rejects_bad_reason_without_posting() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let port = HttpFinancePort::new(
            "http://bank.test",
            "acme",
            Vec::new(),
            Fake {
                status: 409,
                body: r#"{"error":{"code":"SELF_REVIEW_FORBIDDEN","message":"Another approver must review."},"context":{}}"#
                    .to_owned(),
                seen: seen.clone(),
            },
        );
        let key = instrument_decision_key(true, "0123456789abcdef0123456789abcdef").expect("key");
        let err = run(port.decide_instrument("inst-1", true, 1, "no", &key)).expect_err("short");
        assert!(matches!(err, FinanceError::Invalid(_)), "{err}");
        assert!(seen.lock().expect("lock").is_empty());
        let decided = run(port.decide_instrument("inst-1", true, 1, "Terms checked", &key));
        assert_eq!(
            decided.expect_err("conflict"),
            FinanceError::Conflict("Another approver must review.".to_owned())
        );
        let calls = seen.lock().expect("lock");
        assert_eq!(calls.len(), 1);
        assert!(calls[0].0.ends_with("/finance/instruments/inst-1/approve"));
        assert_eq!(calls[0].1, r#"{"expectedVersion":1,"reason":"Terms checked"}"#);
        assert_eq!(calls[0].2, key);
    }
}
