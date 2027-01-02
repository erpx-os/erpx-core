use erpx_client::wire::{command_key as wire_command_key, escape, valid_command_key};
use erpx_client::Transport;
use serde_json::Value;

use super::{
    Access, FinanceError, HttpFinancePort, access_of_body, data_of, minor_text, opt_text,
    req_minor, req_text, valid_date,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookAdjustment {
    pub id: String,
    pub chart_id: String,
    pub primary_journal_id: String,
    pub source_version: i64,
    pub status: String,
    pub version: i64,
    pub journal_id: Option<String>,
    pub reversal_journal_id: Option<String>,
    pub reason: String,
    pub source_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookAdjustmentPage {
    pub items: Vec<BookAdjustment>,
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookAdjustmentLineInput {
    pub account_id: String,
    pub description: Option<String>,
    pub debit_minor: i64,
    pub credit_minor: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookAdjustmentPrepareInput {
    pub chart_id: String,
    pub period_id: String,
    pub entry_date: String,
    pub lines: Vec<BookAdjustmentLineInput>,
    pub primary_journal_id: String,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreparedBookAdjustment {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub source_hash: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecidedBookAdjustment {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub journal_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReversedBookAdjustment {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub reversal_journal_id: String,
}

fn book_adjustment_of(row: &Value) -> Option<BookAdjustment> {
    let status = req_text(row, "status")?;
    if !matches!(
        status.as_str(),
        "draft" | "posted" | "rejected" | "reversed"
    ) {
        return None;
    }
    Some(BookAdjustment {
        id: req_text(row, "id").filter(|value| !value.is_empty())?,
        chart_id: req_text(row, "chart_id").filter(|value| !value.is_empty())?,
        primary_journal_id: req_text(row, "primary_journal_id")
            .filter(|value| !value.is_empty())?,
        source_version: req_minor(row, "source_version").filter(|value| *value >= 1)?,
        status,
        version: req_minor(row, "version").filter(|value| *value >= 1)?,
        journal_id: opt_text(row, "journal_id")?,
        reversal_journal_id: opt_text(row, "reversal_journal_id")?,
        reason: req_text(row, "reason").filter(|value| !value.is_empty())?,
        source_hash: req_text(row, "source_hash").filter(|value| !value.is_empty())?,
    })
}

fn prepared_adjustment_of(data: &Value) -> Result<PreparedBookAdjustment, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed prepared book adjustment".into());
    let prepared = PreparedBookAdjustment {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        source_hash: req_text(data, "sourceHash")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
    };
    if prepared.status != "draft" || prepared.version != 1 {
        return Err(malformed());
    }
    Ok(prepared)
}

fn decided_adjustment_of(
    data: &Value,
    id: &str,
    expected_version: i64,
    post: bool,
) -> Result<DecidedBookAdjustment, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed book adjustment decision".into());
    let journal_id = opt_text(data, "journalId").ok_or_else(malformed)?;
    let decided = DecidedBookAdjustment {
        id: req_text(data, "id")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        status: req_text(data, "status")
            .filter(|value| !value.is_empty())
            .ok_or_else(malformed)?,
        version: req_minor(data, "version")
            .filter(|value| *value >= 1)
            .ok_or_else(malformed)?,
        journal_id,
    };
    let wanted = expected_version.checked_add(1).ok_or_else(malformed)?;
    let want_status = if post { "posted" } else { "rejected" };
    let journal_ok = if post {
        decided.journal_id.is_some()
    } else {
        decided.journal_id.is_none()
    };
    if decided.id != id || decided.status != want_status || decided.version != wanted || !journal_ok
    {
        return Err(malformed());
    }
    Ok(decided)
}

fn reversed_adjustment_of(
    data: &Value,
    id: &str,
    expected_version: i64,
) -> Result<ReversedBookAdjustment, FinanceError> {
    let malformed = || FinanceError::Unavailable("malformed book adjustment reversal".into());
    let reversed = ReversedBookAdjustment {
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

fn id_in_range(value: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&value.encode_utf16().count())
}

pub fn validate_book_adjustment_prepare(input: &BookAdjustmentPrepareInput) -> Result<(), String> {
    let bad = || "Review the book adjustment details.".to_owned();
    if !id_in_range(&input.chart_id, 1, 128)
        || !id_in_range(&input.period_id, 1, 128)
        || input.primary_journal_id.trim().is_empty()
        || !valid_date(&input.entry_date)
        || !(2..=500).contains(&input.lines.len())
        || !(3..=2000).contains(&input.reason.trim().encode_utf16().count())
    {
        return Err(bad());
    }
    let mut debit_total: i64 = 0;
    let mut credit_total: i64 = 0;
    let mut has_debit = false;
    let mut has_credit = false;
    for line in &input.lines {
        let description_too_long = line
            .description
            .as_ref()
            .is_some_and(|value| value.encode_utf16().count() > 500);
        if !id_in_range(&line.account_id, 1, 128)
            || description_too_long
            || line.debit_minor < 0
            || line.credit_minor < 0
            || (line.debit_minor > 0) == (line.credit_minor > 0)
        {
            return Err(bad());
        }
        debit_total = debit_total.checked_add(line.debit_minor).ok_or_else(bad)?;
        credit_total = credit_total
            .checked_add(line.credit_minor)
            .ok_or_else(bad)?;
        has_debit = has_debit || line.debit_minor > 0;
        has_credit = has_credit || line.credit_minor > 0;
    }
    if !has_debit || !has_credit || debit_total != credit_total {
        return Err("Debits and credits must balance.".into());
    }
    Ok(())
}

pub fn adjustment_prepare_body(input: &BookAdjustmentPrepareInput) -> Result<String, String> {
    validate_book_adjustment_prepare(input)?;
    let lines = input
        .lines
        .iter()
        .map(|line| {
            let mut row = serde_json::json!({
                "accountId": line.account_id,
                "debit": minor_text(line.debit_minor),
                "credit": minor_text(line.credit_minor),
            });
            if let Some(description) = &line.description {
                let text = description.trim();
                if !text.is_empty() {
                    row["description"] = Value::String(text.to_owned());
                }
            }
            row
        })
        .collect::<Vec<_>>();
    Ok(serde_json::json!({
        "chartId": input.chart_id,
        "periodId": input.period_id,
        "entryDate": input.entry_date,
        "lines": lines,
        "primaryJournalId": input.primary_journal_id,
        "reason": input.reason.trim(),
    })
    .to_string())
}

pub fn adjustment_prepare_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key(
        "finance-book-adjustment-prepare",
        &[nonce],
    ))
}

pub fn validate_adjustment_decision(expected_version: i64, reason: &str) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the book adjustment, then decide it again.".into());
    }
    if !(3..=2000).contains(&reason.trim().encode_utf16().count()) {
        return Err("Give a decision reason of at least 3 characters (at most 2,000).".into());
    }
    Ok(())
}

pub fn adjustment_decision_body(expected_version: i64, reason: &str) -> Result<String, String> {
    validate_adjustment_decision(expected_version, reason)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
    })
    .to_string())
}

pub fn adjustment_decision_key(post: bool, nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key(
        if post {
            "finance-book-adjustment-post"
        } else {
            "finance-book-adjustment-reject"
        },
        &[nonce],
    ))
}

pub fn validate_adjustment_reverse(
    expected_version: i64,
    reason: &str,
    period_id: &str,
    entry_date: &str,
) -> Result<(), String> {
    if !(1..=9_007_199_254_740_990).contains(&expected_version) {
        return Err("Refresh the book adjustment, then reverse it again.".into());
    }
    if !(3..=2000).contains(&reason.trim().encode_utf16().count()) {
        return Err("Give a reversal reason of at least 3 characters (at most 2,000).".into());
    }
    if period_id.trim().is_empty() {
        return Err("Choose the reversal period.".into());
    }
    if !valid_date(entry_date) {
        return Err("Choose a valid reversal entry date.".into());
    }
    Ok(())
}

pub fn adjustment_reverse_body(
    expected_version: i64,
    reason: &str,
    period_id: &str,
    entry_date: &str,
) -> Result<String, String> {
    validate_adjustment_reverse(expected_version, reason, period_id, entry_date)?;
    Ok(serde_json::json!({
        "expectedVersion": expected_version,
        "reason": reason.trim(),
        "periodId": period_id,
        "entryDate": entry_date,
    })
    .to_string())
}

pub fn adjustment_reverse_key(nonce: &str) -> Option<String> {
    if nonce.len() != 32 || !nonce.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    Some(wire_command_key(
        "finance-book-adjustment-reverse",
        &[nonce],
    ))
}

impl<T: Transport> HttpFinancePort<T> {
    pub(super) fn adjustment_page(&self) -> Result<BookAdjustmentPage, FinanceError> {
        let reply = self.get("/book-adjustments")?;
        let data = data_of(&reply.body)?;
        let rows = data
            .as_array()
            .ok_or_else(|| FinanceError::Unavailable("missing book adjustment list".into()))?;
        let items = rows
            .iter()
            .map(|row| {
                book_adjustment_of(row).ok_or_else(|| {
                    FinanceError::Unavailable("malformed book adjustment row".into())
                })
            })
            .collect::<Result<Vec<BookAdjustment>, FinanceError>>()?;
        Ok(BookAdjustmentPage {
            items,
            access: access_of_body(&reply.body).unwrap_or_default(),
        })
    }

    pub(super) fn create_adjustment(
        &self,
        input: &BookAdjustmentPrepareInput,
        key: &str,
    ) -> Result<PreparedBookAdjustment, FinanceError> {
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = adjustment_prepare_body(input).map_err(FinanceError::Invalid)?;
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post("/book-adjustments", &body, &extra)?;
        prepared_adjustment_of(&data_of(&reply.body)?)
    }

    pub(super) fn adjustment_decision(
        &self,
        id: &str,
        expected_version: i64,
        reason: &str,
        key: &str,
        post: bool,
    ) -> Result<DecidedBookAdjustment, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid(
                "book adjustment id is required".into(),
            ));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body =
            adjustment_decision_body(expected_version, reason).map_err(FinanceError::Invalid)?;
        let suffix = format!(
            "/book-adjustments/{}/{}",
            escape(id),
            if post { "post" } else { "reject" }
        );
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        decided_adjustment_of(&data_of(&reply.body)?, id, expected_version, post)
    }

    pub(super) fn reverse_adjustment(
        &self,
        id: &str,
        expected_version: i64,
        reason: &str,
        period_id: &str,
        entry_date: &str,
        key: &str,
    ) -> Result<ReversedBookAdjustment, FinanceError> {
        let id = id.trim();
        if id.is_empty() {
            return Err(FinanceError::Invalid(
                "book adjustment id is required".into(),
            ));
        }
        if !valid_command_key(key) {
            return Err(FinanceError::Invalid("idempotency key is required".into()));
        }
        let body = adjustment_reverse_body(expected_version, reason, period_id, entry_date)
            .map_err(FinanceError::Invalid)?;
        let suffix = format!("/book-adjustments/{}/reverse", escape(id));
        let extra = [
            ("content-type".to_owned(), "application/json".to_owned()),
            ("idempotency-key".to_owned(), key.to_owned()),
        ];
        let reply = self.post(&suffix, &body, &extra)?;
        reversed_adjustment_of(&data_of(&reply.body)?, id, expected_version)
    }
}
