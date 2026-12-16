//! Pure DTOs, schema gates and decision order for the payment
//! batch writes `createPaymentBatch`, `preparePaymentRetry`,
//! `approvePaymentBatch`, `exportPaymentBatch`,
//! `confirmPaymentBatch` and `importSyntheticPaymentResults`
//! (retained application `application/people-payroll.ts`, schemas
//! `domain/people-payroll.ts`, synthetic CSV
//! `ui/payroll-bank-result.ts`). No I/O here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

pub const OP_CREATE: &str = "people.payment-batch.create";
pub const OP_RETRY: &str = "people.payment-batch.retry";
pub const OP_APPROVE: &str = "people.payment-batch.approve";
pub const OP_EXPORT: &str = "people.payment-batch.export";
pub const OP_CONFIRM: &str = "people.payment-batch.confirm";
pub const MAX_BODY: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct BatchActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl BatchActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    pub fn same_person(&self, user_id: &str) -> bool {
        self.user_id == user_id
    }

    pub fn has_company_scope(&self) -> bool {
        self.branch_id.is_none() && self.department_id.is_none()
    }
}

/// Parsed `paymentBatchSchema` (non-strict; format default).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CreateInput {
    pub source_type: String,
    pub source_id: String,
    pub format_code: String,
    pub bank_account_id: Option<String>,
}

/// One parsed `paymentConfirmationSchema` row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfirmRow {
    pub reference: String,
    pub status: String,
    pub confirmation_ref: Option<String>,
    pub bank_transaction_id: Option<String>,
    pub bank_version: Option<i64>,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CreateResult {
    pub id: String,
    pub status: String,
    #[serde(rename = "totalMinor")]
    pub total_minor: i64,
    #[serde(rename = "itemCount")]
    pub item_count: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RetryResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "retryItems")]
    pub retry_items: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ApproveResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ExportResult {
    pub id: String,
    pub status: String,
    #[serde(rename = "fileKey")]
    pub file_key: String,
    pub checksum: String,
    #[serde(rename = "itemCount")]
    pub item_count: i64,
    #[serde(rename = "totalMinor")]
    pub total_minor: i64,
    pub synthetic: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ConfirmResult {
    pub id: String,
    pub status: String,
    pub confirmed: i64,
    pub failed: i64,
}

/// `hr_payroll_runs` payment source projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SourceRow {
    pub status: String,
    pub currency: String,
}

/// `people_payroll_rd_payment_batch_posted` / export-posted rows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PostedRow {
    pub id: String,
    pub engagement_id: Option<String>,
    pub net_minor: i64,
    pub currency: String,
    pub input_snapshot_json: Option<String>,
}

/// `finance_rd_payroll_payment_batch_invoice` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InvoiceRow {
    pub id: String,
    pub status: String,
    pub currency: String,
    pub total_minor: i64,
    pub legal_name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RetryBatchRow {
    pub source_type: String,
    pub source_id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ApproveBatchRow {
    pub status: String,
    pub version: i64,
    pub source_type: String,
    pub created_by: String,
    pub retry_requested_by: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportBatchRow {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub source_type: String,
    pub source_id: String,
    pub format_code: String,
    pub retry_requested_by: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportItemRow {
    pub id: String,
    pub reference: String,
    pub person_id: Option<String>,
    pub payee_name: String,
    pub amount_minor: i64,
    pub currency: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfirmBatchRow {
    pub id: String,
    pub status: String,
    pub version: i64,
    pub source_type: String,
    pub source_id: String,
    pub currency: String,
    pub bank_account_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfirmItemRow {
    pub id: String,
    pub reference: String,
    pub status: String,
    pub amount_minor: i64,
    pub engagement_id: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PostingRow {
    pub journal_id: String,
    pub chart_id: String,
    pub pay_date: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BankTxRow {
    pub id: String,
    pub version: i64,
    pub amount_minor: i64,
    pub currency: String,
    pub match_status: String,
    pub transaction_date: String,
    pub external_id: String,
    pub bank_account: String,
}

/// `people_payroll_rd_payment_batch_confirm_item` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayrollItemRow {
    pub id: String,
    pub gross_minor: i64,
    pub deductions_minor: i64,
    pub employer_cost_minor: i64,
    pub net_minor: i64,
    pub input_snapshot_json: String,
    pub result_json: String,
}

/// Finance journal lines (`prepareJournal` input line).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct JournalLine {
    pub account_id: String,
    pub debit: String,
    pub credit: String,
    pub description: String,
    pub dimensions: BTreeMap<String, String>,
}

/// Finance journal plan (`prepareJournal` output).
#[derive(Clone, Debug, PartialEq)]
pub struct JournalPlan {
    pub journal_id: String,
    pub steps: Vec<Stmt>,
}

/// One staged create-batch payment item.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CreateItemPlan {
    pub id: String,
    pub posted_id: String,
    pub engagement_id: Option<String>,
    pub person_id: Option<String>,
    pub reference: String,
    pub payee_name: String,
    pub amount_minor: i64,
    pub currency: String,
    pub snapshot_json: Option<String>,
}

/// Prepared create facts for the Pg commit unit.
#[derive(Clone, Debug, PartialEq)]
pub struct CreatePlan {
    pub batch_id: String,
    pub currency: String,
    pub total_minor: i64,
    pub items: Vec<CreateItemPlan>,
    pub finance_stmts: Vec<Stmt>,
}

/// Prepared export item (posted identity rechecked in the unit).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExportItemPlan {
    pub item: ExportItemRow,
    pub posted_id: String,
    pub posted_net_minor: i64,
    pub posted_currency: String,
    pub snapshot_json: String,
}

/// Prepared confirmed-row facts for the Pg commit unit.
#[derive(Clone, Debug, PartialEq)]
pub struct ConfirmPlan {
    pub item_id: String,
    pub transaction_id: String,
    pub bank_version: i64,
    pub bank_account_id: String,
    pub currency: String,
    pub amount_minor: i64,
    pub confirmation_ref: String,
    pub journal: JournalPlan,
    pub bank_stmts: Vec<Stmt>,
}

/// One composition-staged statement (finance/journal/file plans).
#[derive(Clone, Debug, PartialEq)]
pub struct Stmt {
    pub sql: String,
    pub binds: Vec<Bind>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Bind {
    Text(String),
    OptText(Option<String>),
    I64(i64),
    F64(f64),
    Bool(bool),
    Null,
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_PAYMENT_BATCHES_UNAVAILABLE",
        "The native People Payroll payment-batch service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_PAYMENT_BATCHES_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn err(status: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(status, code, message)
}

pub fn dyn_message(text: String) -> &'static str {
    Box::leak(text.into_boxed_str())
}

pub fn permission_required() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

pub fn require_permission(actor: &BatchActor, permission: &str) -> Result<(), BusinessError> {
    if !actor.has(permission) {
        return Err(permission_required());
    }
    Ok(())
}

pub fn scope_required(message: &'static str) -> BusinessError {
    err(
        FailureKind::Forbidden,
        "COMPANY_PAYROLL_SCOPE_REQUIRED",
        message,
    )
}

pub fn valid_id(value: &str) -> bool {
    RecordId::new(value).is_ok()
        && !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

pub fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub fn valid_commit_key(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
}

fn validation(message: &'static str) -> BusinessError {
    invalid("VALIDATION_FAILED", message)
}

pub fn sha256_hex(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

pub fn request_hash(
    actor: &BatchActor,
    operation: &str,
    record_id: &str,
    input_json: &str,
) -> String {
    sha256_hex(&format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":{},\"authority\":null,\"company\":{},\"branch\":null,\"department\":null,\"operation\":{},\"recordId\":{},\"input\":{}}}",
        quoted(&actor.user_id),
        quoted(&actor.assignment_id),
        quoted(&actor.role),
        quoted(&actor.company_id),
        quoted(operation),
        quoted(record_id),
        input_json,
    ))
}

/// Retained create-command digest (`command()` helper recipe:
/// sha256 of `{input,userId,assignmentId,role,authority}`).
pub fn command_digest(actor: &BatchActor, input_json: &str) -> String {
    sha256_hex(&format!(
        "{{\"input\":{},\"userId\":{},\"assignmentId\":{},\"role\":{},\"authority\":null}}",
        input_json,
        quoted(&actor.user_id),
        quoted(&actor.assignment_id),
        quoted(&actor.role),
    ))
}

pub fn int_value(value: &Value) -> Option<i64> {
    if value.is_i64() || value.is_u64() {
        value.as_i64()
    } else if let Some(number) = value.as_f64() {
        if number.is_finite() && number.fract() == 0.0 && number.abs() < 9_007_199_254_740_992.0 {
            Some(number as i64)
        } else {
            None
        }
    } else {
        None
    }
}

fn positive(value: &Value) -> Option<i64> {
    int_value(value).filter(|number| *number > 0)
}

/// Retained `minorToDecimal(value)` at scale 2.
pub fn minor_to_decimal(value: i64) -> String {
    let negative = value < 0;
    let absolute = value.unsigned_abs();
    format!(
        "{}{}.{:02}",
        if negative { "-" } else { "" },
        absolute / 100,
        absolute % 100
    )
}

/// Retained `decimalToMinor(line.debit)` at scale 2 for the
/// confirm allocation check (inputs are `minor_to_decimal`
/// outputs, so this is exact).
pub fn decimal_to_minor(value: &str) -> Option<i64> {
    let trimmed = value.trim();
    let (negative, rest) = match trimmed.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, trimmed),
    };
    let (whole, fraction) = match rest.split_once('.') {
        Some((whole, fraction)) => (whole, fraction),
        None => (rest, ""),
    };
    if whole.is_empty()
        || !whole.bytes().all(|b| b.is_ascii_digit())
        || !fraction.bytes().all(|b| b.is_ascii_digit())
        || fraction.len() > 2
    {
        return None;
    }
    let mut padded = fraction.to_owned();
    while padded.len() < 2 {
        padded.push('0');
    }
    let whole_minor: i128 = whole.parse().ok()?;
    let frac_minor: i128 = padded[..2].parse().ok()?;
    let minor = whole_minor.checked_mul(100)?.checked_add(frac_minor)?;
    i64::try_from(if negative { -minor } else { minor }).ok()
}

/// Retained `payrollCsvCell` (formula prefix + quoting).
pub fn payroll_csv_cell(value: &str) -> String {
    let first =
        value.trim_start_matches(|c: char| c.is_whitespace() || ('\u{0}'..='\u{1f}').contains(&c));
    let safe = if first.starts_with(['=', '+', '-', '@']) {
        format!("'{value}")
    } else {
        value.to_owned()
    };
    format!("\"{}\"", safe.replace('"', "\"\""))
}

/// Retained `paymentBatchSchema` parse (non-strict; formatCode
/// trimmed with default `generic-csv`).
pub fn parse_create(body: &Value) -> Result<CreateInput, BusinessError> {
    let message = "Use the exact payment-batch fields with valid values.";
    let object = body.as_object().ok_or_else(|| validation(message))?;
    let source_type = object
        .get("sourceType")
        .and_then(Value::as_str)
        .filter(|raw| matches!(*raw, "payroll" | "expense" | "contractor"))
        .ok_or_else(|| validation(message))?;
    let source_id = object
        .get("sourceId")
        .and_then(Value::as_str)
        .filter(|raw| !raw.is_empty())
        .ok_or_else(|| validation(message))?;
    let format_code = match object.get("formatCode") {
        None => "generic-csv".to_owned(),
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() || trimmed.chars().count() > 80 {
                return Err(validation(message));
            }
            trimmed.to_owned()
        }
        Some(_) => return Err(validation(message)),
    };
    let bank_account_id = match object.get("bankAccountId") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => return Err(validation(message)),
    };
    Ok(CreateInput {
        source_type: source_type.to_owned(),
        source_id: source_id.to_owned(),
        format_code,
        bank_account_id,
    })
}

pub fn create_input_json(input: &CreateInput) -> String {
    let bank = match &input.bank_account_id {
        Some(value) => format!(",\"bankAccountId\":{}", quoted(value)),
        None => String::new(),
    };
    format!(
        "{{\"sourceType\":{},\"sourceId\":{},\"formatCode\":{}{}}}",
        quoted(&input.source_type),
        quoted(&input.source_id),
        quoted(&input.format_code),
        bank,
    )
}

/// `{expectedVersion}` body (retry is strict at the handler,
/// approve is non-strict; both parse identically here).
pub fn parse_expected_version(body: &Value, strict: bool) -> Result<i64, BusinessError> {
    let object = body
        .as_object()
        .ok_or_else(|| validation("Expected number to be a positive integer"))?;
    if strict {
        for key in object.keys() {
            if key != "expectedVersion" {
                return Err(invalid(
                    "VALIDATION_FAILED",
                    "Unrecognized key(s) in object",
                ));
            }
        }
    }
    object
        .get("expectedVersion")
        .and_then(positive)
        .ok_or_else(|| validation("Expected number to be a positive integer"))
}

pub fn expected_version_json(expected_version: i64) -> String {
    format!("{{\"expectedVersion\":{expected_version}}}")
}

/// Retained `paymentConfirmationSchema` parse (non-strict rows).
pub fn parse_confirm(body: &Value) -> Result<Vec<ConfirmRow>, BusinessError> {
    let message = "Use the exact payment-confirmation fields with valid values.";
    let object = body.as_object().ok_or_else(|| validation(message))?;
    let rows = object
        .get("rows")
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
        .ok_or_else(|| validation(message))?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let row = row.as_object().ok_or_else(|| validation(message))?;
        let reference = row
            .get("reference")
            .and_then(Value::as_str)
            .filter(|raw| !raw.is_empty())
            .ok_or_else(|| validation(message))?;
        let status = row
            .get("status")
            .and_then(Value::as_str)
            .filter(|raw| matches!(*raw, "confirmed" | "failed"))
            .ok_or_else(|| validation(message))?;
        let confirmation_ref = match row.get("confirmationRef") {
            None | Some(Value::Null) => None,
            Some(Value::String(text)) if text.chars().count() <= 160 => Some(text.clone()),
            _ => return Err(validation(message)),
        };
        let bank_transaction_id = match row.get("bankTransactionId") {
            None | Some(Value::Null) => None,
            Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
            _ => return Err(validation(message)),
        };
        let bank_version = match row.get("bankVersion") {
            None | Some(Value::Null) => None,
            Some(value) => Some(positive(value).ok_or_else(|| validation(message))?),
        };
        out.push(ConfirmRow {
            reference: reference.to_owned(),
            status: status.to_owned(),
            confirmation_ref,
            bank_transaction_id,
            bank_version,
        });
    }
    Ok(out)
}

fn confirm_row_json(row: &ConfirmRow) -> String {
    let mut parts = format!(
        "\"reference\":{},\"status\":{}",
        quoted(&row.reference),
        quoted(&row.status)
    );
    if let Some(value) = &row.confirmation_ref {
        parts.push_str(&format!(",\"confirmationRef\":{}", quoted(value)));
    }
    if let Some(value) = &row.bank_transaction_id {
        parts.push_str(&format!(",\"bankTransactionId\":{}", quoted(value)));
    }
    if let Some(value) = row.bank_version {
        parts.push_str(&format!(",\"bankVersion\":{value}"));
    }
    format!("{{{parts}}}")
}

pub fn confirm_input_json(rows: &[ConfirmRow]) -> String {
    let parts: Vec<String> = rows.iter().map(confirm_row_json).collect();
    format!("{{\"rows\":[{}]}}", parts.join(","))
}

/// Handler `import-result` body schema (strict `{csv}`).
pub fn parse_import_csv(body: &Value) -> Result<String, BusinessError> {
    let object = body
        .as_object()
        .ok_or_else(|| validation("String must contain at least 1 character(s)"))?;
    for key in object.keys() {
        if key != "csv" {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Unrecognized key(s) in object",
            ));
        }
    }
    object
        .get("csv")
        .and_then(Value::as_str)
        .filter(|raw| !raw.is_empty() && raw.chars().count() <= 2_000_000)
        .map(ToOwned::to_owned)
        .ok_or_else(|| validation("String must contain at least 1 character(s)"))
}

const CSV_HEADER: [&str; 5] = [
    "reference",
    "status",
    "confirmation_ref",
    "bank_transaction_id",
    "bank_version",
];
const CSV_MAX_BYTES: usize = 2_000_000;
const CSV_MAX_ROWS: usize = 5_000;

fn csv_error(message: String) -> BusinessError {
    // Retained plain-Error surfaces as 500 INTERNAL_ERROR in the
    // TS handler; the Rust slice fails closed as validation with
    // the retained message (see lane report).
    err(
        FailureKind::InvalidInput,
        "VALIDATION_FAILED",
        dyn_message(message),
    )
}

fn csv_cells(source: &str) -> Result<Vec<Vec<String>>, BusinessError> {
    let chars: Vec<char> = source.chars().collect();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut closed_quote = false;
    let mut at_cell_start = true;
    let mut i = 0usize;
    while i < chars.len() {
        let ch = chars[i];
        if quoted {
            if ch == '"' && chars.get(i + 1) == Some(&'"') {
                cell.push('"');
                i += 1;
            } else if ch == '"' {
                quoted = false;
                closed_quote = true;
            } else {
                cell.push(ch);
            }
            i += 1;
            continue;
        }
        if ch == '"' {
            if !at_cell_start || closed_quote {
                return Err(csv_error("Malformed CSV quote.".to_owned()));
            }
            quoted = true;
            at_cell_start = false;
            i += 1;
            continue;
        }
        if matches!(ch, ',' | '\n' | '\r') {
            row.push(std::mem::take(&mut cell));
            closed_quote = false;
            at_cell_start = true;
            if ch != ',' {
                if ch == '\r' && chars.get(i + 1) == Some(&'\n') {
                    i += 1;
                }
                rows.push(std::mem::take(&mut row));
                if rows.len() > CSV_MAX_ROWS + 1 {
                    return Err(csv_error("Bank result exceeds the row limit.".to_owned()));
                }
            }
            i += 1;
            continue;
        }
        if closed_quote {
            return Err(csv_error("Malformed CSV quote.".to_owned()));
        }
        cell.push(ch);
        at_cell_start = false;
        i += 1;
    }
    if quoted {
        return Err(csv_error("Unterminated CSV quote.".to_owned()));
    }
    if !cell.is_empty() || !row.is_empty() || !source.ends_with('\n') {
        row.push(cell);
        rows.push(row);
    }
    Ok(rows)
}

fn csv_cell_bad(value: &str, max: usize) -> bool {
    value.is_empty() || value.chars().count() > max || value.contains(['\r', '\n', '\0'])
}

/// Retained `parseSyntheticPayrollBankResultCsv` port (exact
/// messages; plain-Error surfaces mapped to VALIDATION_FAILED).
pub fn parse_synthetic_csv(source: &str) -> Result<Vec<ConfirmRow>, BusinessError> {
    if source.len() > CSV_MAX_BYTES {
        return Err(csv_error("Bank result exceeds the file limit.".to_owned()));
    }
    let stripped = source.strip_prefix('\u{feff}').unwrap_or(source);
    let raw = csv_cells(stripped)?;
    if raw.is_empty()
        || raw[0].len() != CSV_HEADER.len()
        || raw[0]
            .iter()
            .zip(CSV_HEADER.iter())
            .any(|(cell, head)| cell != head)
    {
        return Err(csv_error(
            "Unexpected synthetic bank-result columns.".to_owned(),
        ));
    }
    if raw.len() < 2 || raw.len() > CSV_MAX_ROWS + 1 {
        return Err(csv_error(
            "Bank result must contain 1–5000 rows.".to_owned(),
        ));
    }
    let mut seen_references: Vec<&str> = Vec::new();
    let mut seen_transactions: Vec<&str> = Vec::new();
    let mut out = Vec::with_capacity(raw.len() - 1);
    for (index, cells) in raw[1..].iter().enumerate() {
        let line = index + 2;
        if cells.len() != CSV_HEADER.len() {
            return Err(csv_error(format!(
                "Bank result row {line} has the wrong number of columns."
            )));
        }
        let reference = cells[0].as_str();
        let status = cells[1].as_str();
        let confirmation_ref = cells[2].as_str();
        let bank_transaction_id = cells[3].as_str();
        let bank_version = cells[4].as_str();
        if reference.is_empty()
            || reference.trim() != reference
            || reference.chars().count() > 240
            || reference.contains(['\r', '\n', '\0'])
        {
            return Err(csv_error(format!(
                "Invalid payment reference on row {line}."
            )));
        }
        if seen_references.contains(&reference) {
            return Err(csv_error(format!(
                "Duplicate payment reference on row {line}."
            )));
        }
        seen_references.push(reference);
        if status != "confirmed" && status != "failed" {
            return Err(csv_error(format!("Invalid result status on row {line}.")));
        }
        if status == "failed" {
            if !confirmation_ref.is_empty()
                || !bank_transaction_id.is_empty()
                || !bank_version.is_empty()
            {
                return Err(csv_error(format!(
                    "Failed row {line} cannot carry settlement evidence."
                )));
            }
            out.push(ConfirmRow {
                reference: reference.to_owned(),
                status: "failed".to_owned(),
                confirmation_ref: None,
                bank_transaction_id: None,
                bank_version: None,
            });
            continue;
        }
        let version_ok = !bank_version.is_empty()
            && bank_version.bytes().all(|b| b.is_ascii_digit())
            && !bank_version.starts_with('0');
        if csv_cell_bad(confirmation_ref, 160)
            || csv_cell_bad(bank_transaction_id, 240)
            || !version_ok
        {
            return Err(csv_error(format!(
                "Confirmed row {line} requires an exact bank transaction, version and reference."
            )));
        }
        let version: i64 = bank_version
            .parse()
            .map_err(|_| csv_error(format!("Invalid bank transaction version on row {line}.")))?;
        if seen_transactions.contains(&bank_transaction_id) {
            return Err(csv_error(format!(
                "Duplicate bank transaction on row {line}."
            )));
        }
        seen_transactions.push(bank_transaction_id);
        out.push(ConfirmRow {
            reference: reference.to_owned(),
            status: "confirmed".to_owned(),
            confirmation_ref: Some(confirmation_ref.to_owned()),
            bank_transaction_id: Some(bank_transaction_id.to_owned()),
            bank_version: Some(version),
        });
    }
    Ok(out)
}

/// Retained export CSV (`reference,payee,amount,currency,status`
/// header + `outstanding` rows, every cell escaped).
pub fn export_csv(items: &[ExportItemRow]) -> String {
    let mut lines = vec!["reference,payee,amount,currency,status".to_owned()];
    for item in items {
        lines.push(
            [
                item.reference.clone(),
                item.payee_name.clone(),
                minor_to_decimal(item.amount_minor),
                item.currency.clone(),
                "outstanding".to_owned(),
            ]
            .iter()
            .map(|cell| payroll_csv_cell(cell))
            .collect::<Vec<String>>()
            .join(","),
        );
    }
    lines.join("\n")
}

// Retained `payrollNetCostShares` allocation (domain
// `payroll-accounting.ts`), ported for the confirm gate.

fn alloc_err(code: &'static str, message: &'static str) -> BusinessError {
    err(FailureKind::Conflict, code, message)
}

fn allocate_minor(amount: i64, weights: &[i128]) -> Result<Vec<i64>, BusinessError> {
    if amount < 0 {
        return Err(alloc_err(
            "PAYROLL_COST_ALLOCATION_INVALID",
            "Cost allocation amount is invalid.",
        ));
    }
    if amount == 0 {
        return Ok(vec![0; weights.len()]);
    }
    let total: i128 = weights.iter().sum();
    if total <= 0 {
        return Err(alloc_err(
            "PAYROLL_COST_ALLOCATION_INCOMPLETE",
            "Approved dated work or placement evidence is missing for a payroll amount.",
        ));
    }
    let amount128 = amount as i128;
    let mut parts: Vec<(usize, i64, i128)> = weights
        .iter()
        .enumerate()
        .map(|(index, weight)| {
            let product = amount128 * weight;
            (index, (product / total) as i64, product % total)
        })
        .collect();
    let mut remaining = amount - parts.iter().map(|part| part.1).sum::<i64>();
    let mut order: Vec<usize> = (0..parts.len()).collect();
    order.sort_by(|&a, &b| parts[b].2.cmp(&parts[a].2).then(a.cmp(&b)));
    for index in order {
        if remaining <= 0 {
            break;
        }
        parts[index].1 += 1;
        remaining -= 1;
    }
    Ok(parts.iter().map(|part| part.1).collect())
}

#[derive(Clone, Debug, Default, PartialEq)]
struct CostUnit {
    branch_id: Option<String>,
    department_id: Option<String>,
    days: i128,
    regular: i128,
    overtime: i128,
}

fn json_text(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(ToOwned::to_owned)
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = (month + 9).rem_euclid(12);
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let shifted = days + 719468;
    let era = shifted.div_euclid(146097);
    let doe = shifted - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month, day)
}

fn iso_to_days(value: &str) -> Option<i64> {
    if value.len() != 10 {
        return None;
    }
    let year: i64 = value[0..4].parse().ok()?;
    let month: i64 = value[5..7].parse().ok()?;
    let day: i64 = value[8..10].parse().ok()?;
    Some(days_from_civil(year, month, day))
}

fn days_to_iso(days: i64) -> String {
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

fn component_category(code: &str, kind: &str) -> Result<&'static str, BusinessError> {
    let normalized: String = code
        .to_uppercase()
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' })
        .collect();
    if kind == "earning" {
        if normalized.contains("SERVICE_CHARGE") {
            return Ok("service_charge");
        }
        if normalized.contains("BONUS") || normalized.contains("INCENTIVE") {
            return Ok("bonus");
        }
        let overtime =
            normalized.contains("OVERTIME") || normalized.split('_').any(|part| part == "OT");
        if overtime {
            return Ok("overtime");
        }
        return Ok("wages");
    }
    if normalized.starts_with("PAYROLL_ADVANCE_") {
        return Ok("advance");
    }
    if normalized.starts_with("BENEFIT_") {
        return Ok("benefit");
    }
    if normalized.contains("SOCIAL") || normalized.contains("SSO") {
        return Ok("social_security");
    }
    if normalized.contains("TAX")
        || normalized.contains("WITHHOLD")
        || normalized.contains("PIT")
        || normalized.contains("PND1")
    {
        return Ok("tax");
    }
    if code.to_lowercase().starts_with("thai:") {
        let text = format!("No accounting classification exists for statutory component {code}.");
        return Err(err(
            FailureKind::InvalidInput,
            "PAYROLL_COMPONENT_UNMAPPED",
            dyn_message(text),
        ));
    }
    Ok(if kind == "employer" {
        "employer_other"
    } else {
        "deduction_other"
    })
}

struct SnapshotAssignment {
    id: String,
    from: String,
    to: Option<String>,
    branch_id: Option<String>,
    department_id: Option<String>,
    verified: bool,
}

fn cost_units(snapshot: &Value) -> Result<Vec<CostUnit>, BusinessError> {
    let incomplete = || {
        alloc_err(
            "PAYROLL_COST_ALLOCATION_INCOMPLETE",
            "Dated cost assignments are missing from the approved payroll snapshot.",
        )
    };
    let period = snapshot
        .get("period")
        .filter(|v| !v.is_null())
        .ok_or_else(incomplete)?;
    let engagement = snapshot
        .get("engagement")
        .filter(|v| !v.is_null())
        .ok_or_else(incomplete)?;
    let assignments_raw = snapshot
        .get("costAssignments")
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
        .ok_or_else(incomplete)?;
    let start_date = engagement
        .get("start_date")
        .and_then(Value::as_str)
        .ok_or_else(incomplete)?;
    let period_start = period
        .get("start")
        .and_then(Value::as_str)
        .ok_or_else(incomplete)?;
    let period_end = period
        .get("end")
        .and_then(Value::as_str)
        .ok_or_else(incomplete)?;
    let start = start_date.max(period_start);
    let engagement_end = engagement.get("end_date").and_then(Value::as_str);
    let end = match engagement_end {
        Some(value) if value < period_end => value,
        _ => period_end,
    };
    let assignments: Vec<SnapshotAssignment> = assignments_raw
        .iter()
        .map(|row| SnapshotAssignment {
            id: json_text(row.get("id")).unwrap_or_default(),
            from: json_text(row.get("effective_from")).unwrap_or_default(),
            to: json_text(row.get("effective_to")),
            branch_id: json_text(row.get("branch_id")),
            department_id: json_text(row.get("department_id")),
            verified: row.get("evidence_status").and_then(Value::as_str) == Some("verified"),
        })
        .collect();
    let at = |date: &str| -> Result<&SnapshotAssignment, BusinessError> {
        let matches: Vec<&SnapshotAssignment> = assignments
            .iter()
            .filter(|row| {
                row.from.as_str() <= date && row.to.as_deref().is_none_or(|to| to >= date)
            })
            .collect();
        if matches.len() != 1 || !matches[0].verified {
            return Err(alloc_err(
                "PAYROLL_COST_ALLOCATION_INCOMPLETE",
                "Dated branch and department evidence is incomplete or ambiguous.",
            ));
        }
        Ok(matches[0])
    };
    let mut units: Vec<CostUnit> = Vec::new();
    let unit_for = |units: &mut Vec<CostUnit>, a: &SnapshotAssignment| -> usize {
        if let Some(pos) = units
            .iter()
            .position(|u| u.branch_id == a.branch_id && u.department_id == a.department_id)
        {
            return pos;
        }
        units.push(CostUnit {
            branch_id: a.branch_id.clone(),
            department_id: a.department_id.clone(),
            days: 0,
            regular: 0,
            overtime: 0,
        });
        units.len() - 1
    };
    let (Some(first_day), Some(last_day)) = (iso_to_days(start), iso_to_days(end)) else {
        return Err(incomplete());
    };
    let mut day = first_day;
    while day <= last_day {
        let date = days_to_iso(day);
        let assignment = at(&date)?;
        let pos = unit_for(&mut units, assignment);
        units[pos].days += 1;
        day += 1;
    }
    let hours = snapshot.get("hours");
    if let Some(entries) = hours
        .and_then(|h| h.get("entries"))
        .and_then(Value::as_array)
    {
        for entry in entries {
            let work_date = entry.get("work_date").and_then(Value::as_str).unwrap_or("");
            let assignment = at(work_date)?;
            if json_text(entry.get("cost_assignment_id")).as_deref() != Some(assignment.id.as_str())
                || json_text(entry.get("cost_branch_id")) != assignment.branch_id
                || json_text(entry.get("cost_department_id")) != assignment.department_id
            {
                return Err(alloc_err(
                    "PAYROLL_TIME_COST_EVIDENCE_MISSING",
                    "Approved time does not match its dated cost assignment.",
                ));
            }
            let pos = unit_for(&mut units, assignment);
            let num = |key: &str| entry.get(key).and_then(Value::as_f64).unwrap_or(0.0);
            units[pos].regular += (num("regular_hours") * 1_000_000.0).round() as i128;
            units[pos].overtime += (num("overtime_hours") * 1_000_000.0).round() as i128;
        }
    }
    if let Some(handoffs) = hours
        .and_then(|h| h.get("handoffs"))
        .and_then(Value::as_array)
    {
        for handoff in handoffs {
            let work_date = handoff
                .get("work_date")
                .and_then(Value::as_str)
                .unwrap_or("");
            let assignment = at(work_date)?;
            let pos = unit_for(&mut units, assignment);
            let minutes = handoff
                .get("minutes")
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            units[pos].overtime += (minutes * 1_000_000.0 / 60.0).round() as i128;
        }
    }
    units.sort_by(|a, b| {
        let key = |u: &CostUnit| serde_json::json!([u.branch_id, u.department_id]).to_string();
        key(a).cmp(&key(b))
    });
    Ok(units)
}

/// One net-payable cost share (`payrollNetCostShares` output).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NetShare {
    pub amount_minor: i64,
    pub dimensions: BTreeMap<String, String>,
}

fn num_i64(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|n| n as i64))
            .unwrap_or(0),
        _ => 0,
    }
}

/// Retained `payrollNetCostShares(item)` port.
pub fn payroll_net_cost_shares(item: &PayrollItemRow) -> Result<Vec<NetShare>, BusinessError> {
    let snapshot: Value =
        serde_json::from_str(&item.input_snapshot_json).map_err(|_| unavailable())?;
    let result: Value = serde_json::from_str(&item.result_json).map_err(|_| unavailable())?;
    let components = result
        .get("explanation")
        .and_then(|e| e.get("components"))
        .and_then(Value::as_array)
        .ok_or_else(|| {
            alloc_err(
                "PAYROLL_COMPONENTS_MISSING",
                "Recalculate payroll to retain item components before settlement.",
            )
        })?;
    let units = cost_units(&snapshot)?;
    let explanation = result.get("explanation");
    let comp = |c: &Value, key: &str| -> i64 { num_i64(c.get(key)) };
    let earn: Vec<&Value> = components
        .iter()
        .filter(|c| c.get("kind").and_then(Value::as_str) == Some("earning"))
        .collect();
    let base_gross = item.gross_minor - earn.iter().map(|c| comp(c, "amountMinor")).sum::<i64>();
    let multiplier = {
        let from_explanation = explanation.and_then(|e| e.get("overtimeMultiplierBps"));
        let from_policy = snapshot
            .get("policy")
            .and_then(|p| p.get("overtimeMultiplierBps"));
        match from_explanation.or(from_policy) {
            Some(Value::Number(number)) => number
                .as_i64()
                .or_else(|| number.as_f64().map(|n| n as i64))
                .unwrap_or(15000),
            _ => 15000,
        }
    };
    let overtime = match explanation.and_then(|e| e.get("overtimeMinor")) {
        Some(value) => num_i64(Some(value)),
        None => {
            let hourly = explanation
                .and_then(|e| e.get("hourlyRateMinor"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let hours = explanation
                .and_then(|e| e.get("overtimeHours"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            (hourly * hours * multiplier as f64 / 10000.0).round() as i64
        }
    };
    let regular = base_gross - overtime;
    let overtime_remainder = base_gross - regular;
    if regular < 0 || overtime_remainder < 0 {
        return Err(alloc_err(
            "PAYROLL_COST_ALLOCATION_INVALID",
            "Wage and overtime amounts do not reconcile.",
        ));
    }
    let is_salary = snapshot
        .get("engagement")
        .and_then(|e| e.get("employment_type"))
        .and_then(Value::as_str)
        == Some("salaried");
    let time_weights: Vec<i128> = units
        .iter()
        .map(|u| u.regular * 10000 + u.overtime * multiplier as i128)
        .collect();
    let general_weights: Vec<i128> = if is_salary {
        units.iter().map(|u| u.days).collect()
    } else {
        time_weights.clone()
    };
    let regular_weights: Vec<i128> = if is_salary {
        units.iter().map(|u| u.days).collect()
    } else {
        units.iter().map(|u| u.regular).collect()
    };
    let overtime_weights: Vec<i128> = units.iter().map(|u| u.overtime).collect();
    let wages = allocate_minor(regular, &regular_weights)?;
    let overtime_amounts = allocate_minor(overtime_remainder, &overtime_weights)?;
    let mut earnings: Vec<Vec<i64>> = Vec::new();
    for component in &earn {
        let code = component.get("code").and_then(Value::as_str).unwrap_or("");
        let weights = if component_category(code, "earning")? == "overtime" {
            &overtime_weights
        } else {
            &general_weights
        };
        earnings.push(allocate_minor(comp(component, "amountMinor"), weights)?);
    }
    let gross: Vec<i64> = units
        .iter()
        .enumerate()
        .map(|(index, _)| {
            wages[index]
                + overtime_amounts[index]
                + earnings.iter().map(|parts| parts[index]).sum::<i64>()
        })
        .collect();
    let gross_weights: Vec<i128> = gross.iter().map(|v| *v as i128).collect();
    let mut deductions: Vec<Vec<i64>> = Vec::new();
    for component in components
        .iter()
        .filter(|c| c.get("kind").and_then(Value::as_str) == Some("deduction"))
    {
        deductions.push(allocate_minor(
            comp(component, "amountMinor"),
            &gross_weights,
        )?);
    }
    // Employer allocations are computed (and may fail) exactly as
    // retained, though they do not feed the net shares.
    for component in components
        .iter()
        .filter(|c| c.get("kind").and_then(Value::as_str) == Some("employer"))
    {
        let _ = allocate_minor(comp(component, "amountMinor"), &gross_weights)?;
    }
    let net: Vec<i64> = units
        .iter()
        .enumerate()
        .map(|(index, _)| gross[index] - deductions.iter().map(|parts| parts[index]).sum::<i64>())
        .collect();
    if net.iter().any(|amount| *amount < 0) || net.iter().sum::<i64>() != item.net_minor {
        return Err(alloc_err(
            "PAYROLL_COST_ALLOCATION_INVALID",
            "Cost-unit payable amounts do not reconcile.",
        ));
    }
    let mut shares = Vec::new();
    for (index, unit) in units.iter().enumerate() {
        if net[index] == 0 {
            continue;
        }
        let mut dimensions = BTreeMap::new();
        if let Some(branch) = &unit.branch_id {
            dimensions.insert("branchId".to_owned(), branch.clone());
        }
        if let Some(department) = &unit.department_id {
            dimensions.insert("departmentId".to_owned(), department.clone());
        }
        shares.push(NetShare {
            amount_minor: net[index],
            dimensions,
        });
    }
    Ok(shares)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn create_parse_defaults_format() {
        let parsed = parse_create(&json!({"sourceType":"payroll","sourceId":"run-1"})).unwrap();
        assert_eq!(parsed.format_code, "generic-csv");
        assert_eq!(
            create_input_json(&parsed),
            "{\"sourceType\":\"payroll\",\"sourceId\":\"run-1\",\"formatCode\":\"generic-csv\"}"
        );
    }

    #[test]
    fn csv_cell_and_export_escape() {
        assert_eq!(payroll_csv_cell("=cmd"), "\"'=cmd\"");
        assert_eq!(payroll_csv_cell("a\"b"), "\"a\"\"b\"");
        assert_eq!(minor_to_decimal(1050), "10.50");
        assert_eq!(minor_to_decimal(-5), "-0.05");
    }

    #[test]
    fn synthetic_csv_roundtrip_and_errors() {
        let rows = parse_synthetic_csv(
            "reference,status,confirmation_ref,bank_transaction_id,bank_version\nPAY-1,confirmed,REF-1,tx-1,2\nPAY-2,failed,,,\n",
        )
        .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].bank_version, Some(2));
        assert_eq!(rows[1].status, "failed");
        assert!(parse_synthetic_csv("reference,status,confirmation_ref,bank_transaction_id,bank_version\nPAY-1,failed,REF,,\n").is_err());
        assert!(parse_synthetic_csv("bad,header\nPAY-1,failed,,,\n").is_err());
        assert!(parse_synthetic_csv("reference,status,confirmation_ref,bank_transaction_id,bank_version\nPAY-1,confirmed,REF,tx,0\n").is_err());
    }

    #[test]
    fn net_shares_single_unit() {
        let item = PayrollItemRow {
            id: "item-1".into(),
            gross_minor: 10000,
            deductions_minor: 1000,
            employer_cost_minor: 0,
            net_minor: 9000,
            input_snapshot_json: json!({
                "engagement":{"employment_type":"salaried","start_date":"2026-09-01","end_date":"2026-09-30"},
                "period":{"start":"2026-09-01","end":"2026-09-30"},
                "costAssignments":[{"id":"ca-1","effective_from":"2026-09-01","effective_to":null,"branch_id":"br-1","department_id":null,"evidence_status":"verified"}]
            })
            .to_string(),
            result_json: json!({
                "explanation":{"components":[
                    {"code":"WAGE","kind":"earning","amountMinor":10000},
                    {"code":"TAX","kind":"deduction","amountMinor":1000}
                ]}
            })
            .to_string(),
        };
        let shares = payroll_net_cost_shares(&item).unwrap();
        assert_eq!(shares.len(), 1);
        assert_eq!(shares[0].amount_minor, 9000);
        assert_eq!(
            shares[0].dimensions.get("branchId").map(String::as_str),
            Some("br-1")
        );
    }
}
