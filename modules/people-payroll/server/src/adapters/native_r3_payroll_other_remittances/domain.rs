//! Pure DTOs, schema gates and retained-evidence decision order
//! for the other-liability remittance writes
//! (`remitPayrollOtherLiability`, `importPayrollOtherLiability-
//! BankEvidence`, `ignorePayrollOtherLiabilityBankEvidence` —
//! retained `adapters/payroll-other-remittance.ts` +
//! `adapters/payroll-other-remittance-unit.ts`, finance
//! `payroll-other-bank-evidence.ts` / `-facts.ts`) and the
//! statutory remit (`remitPayrollLiability`, retained
//! `application/payroll-remittance.ts`). No I/O here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const OP_REMIT_OTHER: &str = "payroll.liability.remit";
pub const OP_BANK_IMPORT: &str = "finance.bank.import";
pub const OP_BANK_IGNORE: &str = "payroll.liability.bank-evidence.ignore";
pub const OP_REMIT_STATUTORY: &str = "payroll.liability.remit";
pub const MAX_BODY: usize = 256 * 1024;
pub const BANK_MARKER: &str = "__payrollOtherLiabilityBankEvidence";
pub const IGNORE_PROOF: &str = "__payrollOtherLiabilityBankIgnore";

/// Retained `payrollOtherDescriptions` (kind -> journal line
/// description), in object order.
pub const OTHER_DESCRIPTIONS: [(&str, &str); 3] = [
    ("benefit", "Payroll benefit contributions payable"),
    ("deduction_other", "Other payroll deductions payable"),
    ("employer_other", "Employer other payroll costs payable"),
];

/// Retained statutory `descriptions` map.
pub const STATUTORY_DESCRIPTIONS: [(&str, &str); 2] = [
    ("withholding_tax", "Payroll tax"),
    ("social_security", "Payroll social security"),
];

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RemitActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl RemitActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    pub fn has_company_scope(&self) -> bool {
        self.branch_id.is_none() && self.department_id.is_none()
    }
}

/// Parsed `payrollOtherRemittanceSchema` (strict).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RemitOtherInput {
    pub kind: String,
    pub liability_account_id: String,
    pub expected_run_version: i64,
    pub context_key: String,
    pub reason: String,
    pub amount_minor: i64,
    pub bank_account_id: String,
    pub bank_transaction_id: String,
    pub bank_version: i64,
    pub bank_reference: String,
}

/// One bank-evidence import row (strict row schema).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BankRow {
    pub external_id: String,
    pub transaction_date: String,
    pub description: Option<String>,
    pub amount: String,
    pub currency: String,
}

/// Parsed `payrollOtherBankEvidenceSchema` (strict).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BankImportInput {
    pub kind: String,
    pub liability_account_id: String,
    pub expected_run_version: i64,
    pub context_key: String,
    pub reason: String,
    pub bank_account: String,
    pub statement_number: String,
    pub statement_date: String,
    pub opening: String,
    pub closing: String,
    pub closing_fx_rate: Option<String>,
    pub source_hash: String,
    pub row: BankRow,
}

/// Parsed `payrollOtherBankEvidenceIgnoreSchema` (strict).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BankIgnoreInput {
    pub kind: String,
    pub liability_account_id: String,
    pub expected_run_version: i64,
    pub context_key: String,
    pub reason: String,
    pub bank_transaction_id: String,
    pub bank_version: i64,
}

/// Parsed `payrollRemittanceSchema` (strict).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RemitStatutoryInput {
    pub kind: String,
    pub amount_minor: i64,
    pub expected_run_version: i64,
    pub bank_account_id: String,
    pub bank_transaction_id: String,
    pub bank_version: i64,
    pub bank_reference: String,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RemitOtherResult {
    pub id: String,
    #[serde(rename = "runId")]
    pub run_id: String,
    pub kind: String,
    #[serde(rename = "liabilityAccountId")]
    pub liability_account_id: String,
    #[serde(rename = "amountMinor")]
    pub amount_minor: i64,
    #[serde(rename = "journalId")]
    pub journal_id: String,
    #[serde(rename = "remainingMinor")]
    pub remaining_minor: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BankImportPublic {
    pub id: String,
    pub status: String,
    pub imported: i64,
    #[serde(rename = "payrollRunId")]
    pub payroll_run_id: String,
    pub kind: String,
    #[serde(rename = "liabilityAccountId")]
    pub liability_account_id: String,
    #[serde(rename = "bankTransactionId")]
    pub bank_transaction_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BankIgnoreResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "payrollRunId")]
    pub payroll_run_id: String,
    pub kind: String,
    #[serde(rename = "liabilityAccountId")]
    pub liability_account_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RemitStatutoryResult {
    pub id: String,
    #[serde(rename = "runId")]
    pub run_id: String,
    pub kind: String,
    #[serde(rename = "amountMinor")]
    pub amount_minor: i64,
    #[serde(rename = "journalId")]
    pub journal_id: String,
    #[serde(rename = "remainingMinor")]
    pub remaining_minor: i64,
}

/// Retained other-liability source image
/// (`payrollOtherSource`): posted run + posting + post receipt.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceImage {
    pub run: Value,
    pub journal_id: String,
    pub posting_command_id: String,
    pub image: String,
    pub identity: String,
}

impl SourceImage {
    pub fn run_id(&self) -> String {
        text_field(&self.run, "id")
    }

    pub fn run_version(&self) -> i64 {
        num_field(&self.run, "version")
    }

    pub fn run_currency(&self) -> String {
        text_field(&self.run, "currency")
    }

    pub fn run_company_id(&self) -> String {
        text_field(&self.run, "company_id")
    }

    pub fn run_period_end(&self) -> String {
        text_field(&self.run, "period_end")
    }
}

/// One raw retained-evidence row (`finance_rd_payroll_other_
/// bank_evidence` texts).
#[derive(Clone, Debug, PartialEq)]
pub struct EvidenceRow {
    pub command_id: String,
    pub actor_id: String,
    pub request_hash: String,
    pub result_json: String,
    pub authority_json: String,
    pub statement: String,
    pub movement: String,
    pub ignored_receipts: Option<String>,
}

/// Finance reference images of the retained state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct References {
    pub charts: Vec<Value>,
    pub accounts: Vec<Value>,
    pub periods: Vec<Value>,
    pub money: Vec<Value>,
    pub scales: Vec<Value>,
    pub rates: Vec<Value>,
    pub rules: Vec<Value>,
    pub mappings: Vec<Value>,
}

impl References {
    pub fn image(&self) -> String {
        serde_json::to_string(&serde_json::json!({
            "charts": self.charts,
            "accounts": self.accounts,
            "periods": self.periods,
            "money": self.money,
            "scales": self.scales,
            "rates": self.rates,
            "rules": self.rules,
            "mappings": self.mappings,
        }))
        .unwrap_or_default()
    }
}

/// Retained `PayrollOtherFinanceState` image set.
#[derive(Clone, Debug, PartialEq)]
pub struct FinanceState {
    pub header: Value,
    pub lines: Vec<Value>,
    pub references: References,
    pub remittances: Vec<Value>,
    pub evidence: Vec<EvidenceRow>,
}

impl FinanceState {
    pub fn reference_image(&self) -> String {
        self.references.image()
    }

    /// Evidence rows as the retained context JSON sees them.
    pub fn evidence_value(&self) -> Value {
        Value::Array(
            self.evidence
                .iter()
                .map(|row| {
                    serde_json::json!({
                        "command_id": row.command_id,
                        "actor_id": row.actor_id,
                        "request_hash": row.request_hash,
                        "result_json": row.result_json,
                        "authority_json": row.authority_json,
                        "statement": row.statement,
                        "movement": row.movement,
                        "ignored_receipts": row.ignored_receipts,
                    })
                })
                .collect(),
        )
    }

    /// Canonical state string for before/after equality guards.
    pub fn canonical(&self) -> String {
        serde_json::to_string(&serde_json::json!({
            "header": self.header,
            "lines": self.lines,
            "references": serde_json::from_str::<Value>(&self.reference_image()).unwrap_or(Value::Null),
            "remittances": self.remittances,
            "evidence": self.evidence_value(),
        }))
        .unwrap_or_default()
    }

    pub fn remittances_json(&self) -> String {
        serde_json::to_string(&self.remittances).unwrap_or_default()
    }

    pub fn evidence_json(&self) -> String {
        serde_json::to_string(&self.evidence_value()).unwrap_or_default()
    }
}

/// One retained per-account liability balance.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Balance {
    pub kind: String,
    pub account_id: String,
    pub accrued_minor: i64,
    pub remitted_minor: i64,
    pub outstanding_minor: i64,
}

/// One parsed retained bank-evidence entry.
#[derive(Clone, Debug, PartialEq)]
pub struct RetainedEvidence {
    pub key: String,
    pub result: Value,
    pub marker: Value,
    pub statement: Value,
    pub movement: Value,
    pub ignored: Option<Value>,
}

/// Finance journal lines (`prepareJournal` input line).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct JournalLine {
    pub account_id: String,
    pub debit: String,
    pub credit: String,
    pub description: String,
}

/// Finance journal plan (`prepareJournal` output).
#[derive(Clone, Debug, PartialEq)]
pub struct JournalPlan {
    pub journal_id: String,
    pub steps: Vec<Stmt>,
    pub fx_rate_micros: i64,
    pub prepared_lines: Vec<PreparedLine>,
    pub chart_id: String,
    pub period_id: String,
    pub entry_date: String,
    pub currency: String,
    pub memo: String,
    pub source_type: String,
    pub source_id: String,
}

/// Prepared journal line images (retain comparison).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreparedLine {
    pub account_id: String,
    pub debit_minor: i64,
    pub credit_minor: i64,
    pub base_debit_minor: i64,
    pub base_credit_minor: i64,
    pub description: String,
    pub dimensions_json: String,
}

/// Money snapshot plan (`snapshotMoney` output).
#[derive(Clone, Debug, PartialEq)]
pub struct MoneyPlan {
    pub stmt: Stmt,
    pub usd_units: String,
    pub rate_id: String,
    pub used_latest_fallback: bool,
}

/// Bank import facts (`commitImport` output facts).
#[derive(Clone, Debug, PartialEq)]
pub struct BankImportPlan {
    pub steps: Vec<Stmt>,
    pub statement_id: String,
    pub opening_minor: i64,
    pub closing_minor: i64,
    pub closing_fx_rate_micros: Option<i64>,
    pub base_closing_minor: Option<i64>,
    pub digest: String,
    pub amounts: Vec<i64>,
}

/// Posted statutory run (`finance_rd_payroll_remittance_
/// posted_run`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PostedRunRow {
    pub id: String,
    pub version: i64,
    pub currency: String,
    pub period_end: String,
    pub chart_id: String,
    pub journal_id: String,
}

/// One staged statement (composition ports).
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
        "PEOPLE_PAYROLL_OTHER_REMITTANCES_UNAVAILABLE",
        "The native People Payroll remittance service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_OTHER_REMITTANCES_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn err(status: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(status, code, message)
}

pub fn permission_required() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

pub fn require_permission(actor: &RemitActor, permission: &str) -> Result<(), BusinessError> {
    if !actor.has(permission) {
        return Err(permission_required());
    }
    Ok(())
}

/// Retained unit scope gate.
pub fn require_unit_scope(actor: &RemitActor) -> Result<(), BusinessError> {
    if !actor.has_company_scope() {
        return Err(err(
            FailureKind::Forbidden,
            "COMPANY_PAYROLL_SCOPE_REQUIRED",
            "Use a Company Treasury assignment for this original Payroll liability.",
        ));
    }
    Ok(())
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

/// JSON.stringify-compatible rendering for the retained images
/// (serde_json emits the same escapes for the string/number
/// shapes these images carry).
pub fn js_stringify(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

pub fn request_hash(
    actor: &RemitActor,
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

/// Retained `image(actor)` string (authority/iam null in the
/// header actor model, as in the deferred read slice).
pub fn actor_image(actor: &RemitActor) -> String {
    js_stringify(&serde_json::json!([
        actor.user_id,
        actor.assignment_id,
        actor.company_id,
        actor.role,
        actor.branch_id,
        actor.department_id,
        Value::Null,
        Value::Null,
    ]))
}

/// Retained `payrollOtherContext` recipe.
pub fn context_key(actor: &RemitActor, source: &SourceImage, state: &FinanceState) -> String {
    let payload = serde_json::json!([
        actor_image(actor),
        source.image,
        state.reference_image(),
        [state.remittances, state.evidence_value()],
    ]);
    sha256_hex(&js_stringify(&payload))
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

fn safe_positive(value: &Value) -> Option<i64> {
    positive(value).filter(|number| number.abs() < 9_007_199_254_740_992)
}

pub fn valid_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| bytes[range].iter().all(|b| b.is_ascii_digit());
    if !digits(0..4) || !digits(5..7) || !digits(8..10) {
        return false;
    }
    let year: i64 = value[0..4].parse().unwrap_or(0);
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    };
    day <= max_day
}

pub fn text_field(row: &Value, key: &str) -> String {
    row.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

/// JS `Number(value)` for the retained integer fields (numbers
/// pass through; numeric strings parse; anything else 0).
pub fn num_field(row: &Value, key: &str) -> i64 {
    js_num(row.get(key))
}

pub fn js_num(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|n| n as i64))
            .unwrap_or(0),
        Some(Value::String(text)) => text.trim().parse::<f64>().map(|n| n as i64).unwrap_or(0),
        Some(Value::Bool(flag)) => i64::from(*flag),
        _ => 0,
    }
}

/// JS `Number(value)` rendered into a JSON value (integers stay
/// integers, matching `JSON.stringify` of the retained images).
pub fn js_num_value(value: Option<&Value>) -> Value {
    match value {
        Some(Value::Number(number)) => {
            if let Some(int) = number.as_i64() {
                serde_json::json!(int)
            } else if let Some(uint) = number.as_u64() {
                serde_json::json!(uint)
            } else if let Some(float) = number.as_f64() {
                if float.fract() == 0.0 && float.abs() < 9_007_199_254_740_992.0 {
                    serde_json::json!(float as i64)
                } else {
                    serde_json::json!(float)
                }
            } else {
                Value::Null
            }
        }
        Some(Value::String(text)) => match text.trim().parse::<f64>() {
            Ok(float) if float.fract() == 0.0 && float.abs() < 9_007_199_254_740_992.0 => {
                serde_json::json!(float as i64)
            }
            Ok(float) => serde_json::json!(float),
            Err(_) => Value::Null,
        },
        Some(other) => other.clone(),
        None => Value::Null,
    }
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

/// Retained `decimalToMinor(value)` at scale 2 (`undefined` on
/// throw): /^-?\d+(\.\d+)?$/, at most 2 fraction digits unless
/// the excess is all zeros, safe-integer bound.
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
    {
        return None;
    }
    if fraction.len() > 2 && fraction[2..].bytes().any(|b| b != b'0') {
        return None;
    }
    let mut padded = fraction.to_owned();
    while padded.len() < 2 {
        padded.push('0');
    }
    let whole_minor: i128 = whole.parse().ok()?;
    let frac_minor: i128 = padded[..2].parse().ok()?;
    let minor = whole_minor.checked_mul(100)?.checked_add(frac_minor)?;
    let signed = if negative { -minor } else { minor };
    i64::try_from(signed).ok()
}

fn strict_keys(
    object: &serde_json::Map<String, Value>,
    allowed: &[&str],
) -> Result<(), BusinessError> {
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Unrecognized key(s) in object",
            ));
        }
    }
    Ok(())
}

fn bounded_str<'a>(
    object: &'a serde_json::Map<String, Value>,
    key: &str,
    max: usize,
) -> Option<&'a str> {
    object
        .get(key)
        .and_then(Value::as_str)
        .filter(|raw| !raw.is_empty() && raw.chars().count() <= max)
}

fn hex64(raw: &str) -> bool {
    raw.len() == 64
        && raw
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn other_kind(raw: &str) -> bool {
    matches!(raw, "benefit" | "deduction_other" | "employer_other")
}

/// Shared strict `selection` fields parse.
fn parse_selection(
    object: &serde_json::Map<String, Value>,
    msg: &'static str,
) -> Result<(String, String, i64, String, String), BusinessError> {
    let kind = object
        .get("kind")
        .and_then(Value::as_str)
        .filter(|raw| other_kind(raw))
        .ok_or_else(|| validation(msg))?;
    let liability =
        bounded_str(object, "liabilityAccountId", 180).ok_or_else(|| validation(msg))?;
    let version = object
        .get("expectedRunVersion")
        .and_then(positive)
        .ok_or_else(|| validation(msg))?;
    let context = object
        .get("contextKey")
        .and_then(Value::as_str)
        .filter(|raw| hex64(raw))
        .ok_or_else(|| validation(msg))?;
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|raw| (3..=3000).contains(&raw.chars().count()))
        .ok_or_else(|| validation(msg))?;
    Ok((
        kind.to_owned(),
        liability.to_owned(),
        version,
        context.to_owned(),
        reason.to_owned(),
    ))
}

/// `payrollOtherRemittanceSchema` parse (strict).
pub fn parse_remit_other(body: &Value) -> Result<RemitOtherInput, BusinessError> {
    let msg = "Use the exact other-liability remittance fields with valid values.";
    let object = body.as_object().ok_or_else(|| validation(msg))?;
    strict_keys(
        object,
        &[
            "kind",
            "liabilityAccountId",
            "expectedRunVersion",
            "contextKey",
            "reason",
            "amountMinor",
            "bankAccountId",
            "bankTransactionId",
            "bankVersion",
            "bankReference",
        ],
    )?;
    let (kind, liability_account_id, expected_run_version, context_key, reason) =
        parse_selection(object, msg)?;
    let amount_minor = object
        .get("amountMinor")
        .and_then(safe_positive)
        .ok_or_else(|| validation(msg))?;
    let bank_account_id =
        bounded_str(object, "bankAccountId", 180).ok_or_else(|| validation(msg))?;
    let bank_transaction_id =
        bounded_str(object, "bankTransactionId", 256).ok_or_else(|| validation(msg))?;
    let bank_version = object
        .get("bankVersion")
        .and_then(positive)
        .ok_or_else(|| validation(msg))?;
    let bank_reference =
        bounded_str(object, "bankReference", 160).ok_or_else(|| validation(msg))?;
    Ok(RemitOtherInput {
        kind,
        liability_account_id: liability_account_id.to_owned(),
        expected_run_version,
        context_key,
        reason,
        amount_minor,
        bank_account_id: bank_account_id.to_owned(),
        bank_transaction_id: bank_transaction_id.to_owned(),
        bank_version,
        bank_reference: bank_reference.to_owned(),
    })
}

pub fn remit_other_input_json(input: &RemitOtherInput) -> String {
    format!(
        "{{\"kind\":{},\"liabilityAccountId\":{},\"expectedRunVersion\":{},\"contextKey\":{},\"reason\":{},\"amountMinor\":{},\"bankAccountId\":{},\"bankTransactionId\":{},\"bankVersion\":{},\"bankReference\":{}}}",
        quoted(&input.kind),
        quoted(&input.liability_account_id),
        input.expected_run_version,
        quoted(&input.context_key),
        quoted(&input.reason),
        input.amount_minor,
        quoted(&input.bank_account_id),
        quoted(&input.bank_transaction_id),
        input.bank_version,
        quoted(&input.bank_reference),
    )
}

/// `payrollOtherBankEvidenceSchema` parse (strict rows).
pub fn parse_bank_import(body: &Value) -> Result<BankImportInput, BusinessError> {
    let msg = "Use the exact bank-evidence fields with valid values.";
    let object = body.as_object().ok_or_else(|| validation(msg))?;
    strict_keys(
        object,
        &[
            "kind",
            "liabilityAccountId",
            "expectedRunVersion",
            "contextKey",
            "reason",
            "bankAccount",
            "statementNumber",
            "statementDate",
            "opening",
            "closing",
            "closingFxRate",
            "sourceHash",
            "rows",
        ],
    )?;
    let (kind, liability_account_id, expected_run_version, context_key, reason) =
        parse_selection(object, msg)?;
    let bank_account = bounded_str(object, "bankAccount", 180).ok_or_else(|| validation(msg))?;
    let statement_number = object
        .get("statementNumber")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|raw| !raw.is_empty())
        .ok_or_else(|| validation(msg))?;
    let statement_date = object
        .get("statementDate")
        .and_then(Value::as_str)
        .filter(|raw| valid_iso_date(raw))
        .ok_or_else(|| validation(msg))?;
    let opening = bounded_str(object, "opening", usize::MAX).ok_or_else(|| validation(msg))?;
    let closing = bounded_str(object, "closing", usize::MAX).ok_or_else(|| validation(msg))?;
    let closing_fx_rate = match object.get("closingFxRate") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => return Err(validation(msg)),
    };
    let source_hash = object
        .get("sourceHash")
        .and_then(Value::as_str)
        .filter(|raw| raw.chars().count() >= 8)
        .ok_or_else(|| validation(msg))?;
    let rows = object
        .get("rows")
        .and_then(Value::as_array)
        .filter(|rows| rows.len() == 1)
        .ok_or_else(|| validation(msg))?;
    let row = rows[0].as_object().ok_or_else(|| validation(msg))?;
    strict_keys(
        row,
        &[
            "externalId",
            "transactionDate",
            "description",
            "amount",
            "currency",
        ],
    )?;
    let external_id = row
        .get("externalId")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|raw| !raw.is_empty() && raw.chars().count() <= 160)
        .ok_or_else(|| validation(msg))?;
    let transaction_date = row
        .get("transactionDate")
        .and_then(Value::as_str)
        .filter(|raw| valid_iso_date(raw))
        .ok_or_else(|| validation(msg))?;
    let description = match row.get("description") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if !text.is_empty() => Some(text.clone()),
        _ => return Err(validation(msg)),
    };
    let amount = bounded_str(row, "amount", usize::MAX).ok_or_else(|| validation(msg))?;
    let currency = row
        .get("currency")
        .and_then(Value::as_str)
        .filter(|raw| raw.len() == 3)
        .ok_or_else(|| validation(msg))?;
    Ok(BankImportInput {
        kind,
        liability_account_id: liability_account_id.to_owned(),
        expected_run_version,
        context_key,
        reason,
        bank_account: bank_account.to_owned(),
        statement_number: statement_number.to_owned(),
        statement_date: statement_date.to_owned(),
        opening: opening.to_owned(),
        closing: closing.to_owned(),
        closing_fx_rate,
        source_hash: source_hash.to_owned(),
        row: BankRow {
            external_id: external_id.to_owned(),
            transaction_date: transaction_date.to_owned(),
            description,
            amount: amount.to_owned(),
            currency: currency.to_owned(),
        },
    })
}

/// Retained `payrollOtherBankCommandInput` JSON (bank input in
/// constructed order + `payrollLiability` witness).
pub fn bank_command_input_json(
    input: &BankImportInput,
    run_id: &str,
    source_identity: &str,
) -> String {
    let fx = match &input.closing_fx_rate {
        Some(value) => format!(",\"closingFxRate\":{}", quoted(value)),
        None => String::new(),
    };
    let desc = match &input.row.description {
        Some(value) => format!(",\"description\":{}", quoted(value)),
        None => String::new(),
    };
    format!(
        "{{\"bankAccount\":{},\"statementNumber\":{},\"statementDate\":{},\"opening\":{},\"closing\":{}{},\"sourceHash\":{},\"rows\":[{{\"externalId\":{},\"transactionDate\":{}{},\"amount\":{},\"currency\":{}}}],\"payrollLiability\":{{\"runId\":{},\"kind\":{},\"liabilityAccountId\":{},\"expectedRunVersion\":{},\"contextKey\":{},\"reason\":{},\"source\":{}}}}}",
        quoted(&input.bank_account),
        quoted(&input.statement_number),
        quoted(&input.statement_date),
        quoted(&input.opening),
        quoted(&input.closing),
        fx,
        quoted(&input.source_hash),
        quoted(&input.row.external_id),
        quoted(&input.row.transaction_date),
        desc,
        quoted(&input.row.amount),
        quoted(&input.row.currency),
        quoted(run_id),
        quoted(&input.kind),
        quoted(&input.liability_account_id),
        input.expected_run_version,
        quoted(&input.context_key),
        quoted(&input.reason),
        quoted(source_identity),
    )
}

/// `payrollOtherBankEvidenceIgnoreSchema` parse (strict).
pub fn parse_bank_ignore(body: &Value) -> Result<BankIgnoreInput, BusinessError> {
    let msg = "Use the exact bank-evidence ignore fields with valid values.";
    let object = body.as_object().ok_or_else(|| validation(msg))?;
    strict_keys(
        object,
        &[
            "kind",
            "liabilityAccountId",
            "expectedRunVersion",
            "contextKey",
            "reason",
            "bankTransactionId",
            "bankVersion",
        ],
    )?;
    let (kind, liability_account_id, expected_run_version, context_key, reason) =
        parse_selection(object, msg)?;
    let bank_transaction_id =
        bounded_str(object, "bankTransactionId", 256).ok_or_else(|| validation(msg))?;
    let bank_version = object
        .get("bankVersion")
        .and_then(positive)
        .ok_or_else(|| validation(msg))?;
    Ok(BankIgnoreInput {
        kind,
        liability_account_id: liability_account_id.to_owned(),
        expected_run_version,
        context_key,
        reason,
        bank_transaction_id: bank_transaction_id.to_owned(),
        bank_version,
    })
}

pub fn bank_ignore_input_json(input: &BankIgnoreInput) -> String {
    format!(
        "{{\"kind\":{},\"liabilityAccountId\":{},\"expectedRunVersion\":{},\"contextKey\":{},\"reason\":{},\"bankTransactionId\":{},\"bankVersion\":{}}}",
        quoted(&input.kind),
        quoted(&input.liability_account_id),
        input.expected_run_version,
        quoted(&input.context_key),
        quoted(&input.reason),
        quoted(&input.bank_transaction_id),
        input.bank_version,
    )
}

/// `payrollRemittanceSchema` parse (strict).
pub fn parse_remit_statutory(body: &Value) -> Result<RemitStatutoryInput, BusinessError> {
    let msg = "Use the exact payroll remittance fields with valid values.";
    let object = body.as_object().ok_or_else(|| validation(msg))?;
    strict_keys(
        object,
        &[
            "kind",
            "amountMinor",
            "expectedRunVersion",
            "bankAccountId",
            "bankTransactionId",
            "bankVersion",
            "bankReference",
        ],
    )?;
    let kind = object
        .get("kind")
        .and_then(Value::as_str)
        .filter(|raw| matches!(*raw, "withholding_tax" | "social_security"))
        .ok_or_else(|| validation(msg))?;
    let amount_minor = object
        .get("amountMinor")
        .and_then(safe_positive)
        .ok_or_else(|| validation(msg))?;
    let expected_run_version = object
        .get("expectedRunVersion")
        .and_then(positive)
        .ok_or_else(|| validation(msg))?;
    let bank_account_id =
        bounded_str(object, "bankAccountId", usize::MAX).ok_or_else(|| validation(msg))?;
    let bank_transaction_id =
        bounded_str(object, "bankTransactionId", usize::MAX).ok_or_else(|| validation(msg))?;
    let bank_version = object
        .get("bankVersion")
        .and_then(positive)
        .ok_or_else(|| validation(msg))?;
    let bank_reference =
        bounded_str(object, "bankReference", 160).ok_or_else(|| validation(msg))?;
    Ok(RemitStatutoryInput {
        kind: kind.to_owned(),
        amount_minor,
        expected_run_version,
        bank_account_id: bank_account_id.to_owned(),
        bank_transaction_id: bank_transaction_id.to_owned(),
        bank_version,
        bank_reference: bank_reference.to_owned(),
    })
}

pub fn remit_statutory_input_json(input: &RemitStatutoryInput) -> String {
    format!(
        "{{\"kind\":{},\"amountMinor\":{},\"expectedRunVersion\":{},\"bankAccountId\":{},\"bankTransactionId\":{},\"bankVersion\":{},\"bankReference\":{}}}",
        quoted(&input.kind),
        input.amount_minor,
        input.expected_run_version,
        quoted(&input.bank_account_id),
        quoted(&input.bank_transaction_id),
        input.bank_version,
        quoted(&input.bank_reference),
    )
}

pub fn statutory_description(kind: &str) -> &'static str {
    STATUTORY_DESCRIPTIONS
        .iter()
        .find(|(name, _)| *name == kind)
        .map(|(_, description)| *description)
        .unwrap_or("")
}

/// Retained remit-path `changed()` (bank observation wording).
pub fn changed_remit() -> BusinessError {
    err(
        FailureKind::Conflict,
        "PAYROLL_REMITTANCE_SOURCE_CHANGED",
        "The original Payroll liability, bank observation or posted settlement changed.",
    )
}

/// Retained bank-path `changed()`.
pub fn changed_bank() -> BusinessError {
    err(
        FailureKind::Conflict,
        "PAYROLL_REMITTANCE_SOURCE_CHANGED",
        "The original Payroll liability or exact bank observation changed.",
    )
}

fn liability_invalid() -> BusinessError {
    err(
        FailureKind::Conflict,
        "PAYROLL_LIABILITY_INVALID",
        "The original per-account Payroll liability needs Finance review.",
    )
}

/// Retained `payrollOtherLiabilityBalances` port.
pub fn liability_balances(state: &FinanceState) -> Result<Vec<Balance>, BusinessError> {
    let mut out = Vec::new();
    for (kind, description) in OTHER_DESCRIPTIONS {
        let mut grouped: Vec<(String, i64)> = Vec::new();
        for line in &state.lines {
            if text_field(line, "description") != description {
                continue;
            }
            let account_id = line
                .get("account_id")
                .map(|v| match v {
                    Value::String(text) => text.clone(),
                    other => other.to_string(),
                })
                .unwrap_or_default();
            let delta = num_field(line, "credit_minor") - num_field(line, "debit_minor");
            if let Some((_, total)) = grouped.iter_mut().find(|(id, _)| *id == account_id) {
                *total += delta;
            } else {
                grouped.push((account_id, delta));
            }
        }
        for (account_id, accrued) in grouped {
            let remitted: i64 = state
                .remittances
                .iter()
                .filter(|row| {
                    text_field(row, "kind") == kind
                        && text_field(row, "liability_account_id") == account_id
                })
                .map(|row| num_field(row, "amount_minor"))
                .sum();
            let outstanding = accrued - remitted;
            if accrued < 0 || remitted < 0 || outstanding < 0 {
                return Err(liability_invalid());
            }
            if accrued > 0 {
                out.push(Balance {
                    kind: kind.to_owned(),
                    account_id,
                    accrued_minor: accrued,
                    remitted_minor: remitted,
                    outstanding_minor: outstanding,
                });
            }
        }
    }
    Ok(out)
}

fn statement_image(statement: &Value) -> Value {
    serde_json::json!([
        statement.get("id").cloned().unwrap_or(Value::Null),
        statement.get("company_id").cloned().unwrap_or(Value::Null),
        statement
            .get("bank_account")
            .cloned()
            .unwrap_or(Value::Null),
        statement
            .get("statement_number")
            .cloned()
            .unwrap_or(Value::Null),
        statement
            .get("statement_date")
            .cloned()
            .unwrap_or(Value::Null),
        js_num_value(statement.get("opening_minor")),
        js_num_value(statement.get("closing_minor")),
        js_num_value(statement.get("closing_fx_rate_micros")),
        js_num_value(statement.get("base_closing_minor")),
        statement.get("source_hash").cloned().unwrap_or(Value::Null),
        statement.get("imported_by").cloned().unwrap_or(Value::Null),
        js_num_value(statement.get("created_at")),
    ])
}

fn movement_image(movement: &Value) -> Value {
    serde_json::json!([
        movement.get("id").cloned().unwrap_or(Value::Null),
        movement.get("company_id").cloned().unwrap_or(Value::Null),
        movement.get("statement_id").cloned().unwrap_or(Value::Null),
        movement
            .get("transaction_date")
            .cloned()
            .unwrap_or(Value::Null),
        movement.get("external_id").cloned().unwrap_or(Value::Null),
        movement.get("description").cloned().unwrap_or(Value::Null),
        js_num_value(movement.get("amount_minor")),
        movement.get("currency").cloned().unwrap_or(Value::Null),
    ])
}

fn bank_fingerprint(statement: &Value, movement: &Value) -> String {
    sha256_hex(&js_stringify(&serde_json::json!([
        statement_image(statement),
        movement_image(movement)
    ])))
}

/// Retained `payrollOtherRetainedBankEvidence` port. `bank_path`
/// selects the bank-evidence `changed()` wording.
pub fn retained_evidence(
    state: &FinanceState,
    source: &SourceImage,
    bank_path: bool,
) -> Result<Vec<RetainedEvidence>, BusinessError> {
    let changed = || {
        if bank_path {
            changed_bank()
        } else {
            changed_remit()
        }
    };
    let mut out = Vec::with_capacity(state.evidence.len());
    for found in &state.evidence {
        let parse = |raw: &str| serde_json::from_str::<Value>(raw).map_err(|_| changed());
        let result = parse(&found.result_json)?;
        let statement = parse(&found.statement)?;
        let movement = parse(&found.movement)?;
        let authority = parse(&found.authority_json)?;
        let marker = result.get(BANK_MARKER).filter(|v| v.is_object()).cloned();
        let Some(marker) = marker else {
            return Err(changed());
        };
        let marker_kind = text_field(&marker, "kind");
        let ok = text_field(&marker, "format") == "payroll-other-liability-bank-evidence/v1"
            && text_field(&marker, "companyId") == source.run_company_id()
            && text_field(&marker, "actorId") == found.actor_id
            && text_field(&marker, "runId") == source.run_id()
            && text_field(&marker, "sourceFingerprint") == source.identity
            && OTHER_DESCRIPTIONS
                .iter()
                .any(|(kind, _)| *kind == marker_kind)
            && text_field(&authority, "companyId") == source.run_company_id()
            && authority.get("branchId") == Some(&Value::Null)
            && authority.get("departmentId") == Some(&Value::Null)
            && text_field(&statement, "id") == format!("statement-{}", found.command_id)
            && text_field(&statement, "imported_by") == found.actor_id
            && text_field(&statement, "company_id") == source.run_company_id()
            && text_field(&movement, "id") == format!("bankrow-{}-0", found.command_id)
            && text_field(&movement, "statement_id") == text_field(&statement, "id")
            && text_field(&movement, "company_id") == source.run_company_id()
            && text_field(&result, "id") == text_field(&statement, "id")
            && text_field(&result, "status") == "imported"
            && num_field(&result, "imported") == 1
            && text_field(&result, "bankTransactionId") == text_field(&movement, "id")
            && text_field(&result, "payrollRunId") == source.run_id()
            && text_field(&result, "kind") == marker_kind
            && text_field(&result, "liabilityAccountId")
                == text_field(&marker, "liabilityAccountId")
            && text_field(&marker, "bankFingerprint") == bank_fingerprint(&statement, &movement);
        if !ok {
            return Err(changed());
        }
        let ignored_rows: Vec<Value> = match &found.ignored_receipts {
            None => Vec::new(),
            Some(raw) => serde_json::from_str::<Vec<Value>>(raw).map_err(|_| changed())?,
        };
        if ignored_rows.len() > 1 {
            return Err(changed());
        }
        let mut ignored_result: Option<Value> = None;
        let ignore_receipt = ignored_rows.first();
        if ignore_receipt.is_some() || text_field(&movement, "match_status") == "ignored" {
            let Some(receipt_row) = ignore_receipt else {
                return Err(changed());
            };
            let Some(result_value) = receipt_row.get("result_json").and_then(|v| match v {
                Value::String(text) => serde_json::from_str::<Value>(text).ok(),
                other => Some(other.clone()),
            }) else {
                return Err(changed());
            };
            let Some(proof) = result_value
                .get(IGNORE_PROOF)
                .filter(|v| v.is_object())
                .cloned()
            else {
                return Err(changed());
            };
            let proof_ok = text_field(&proof, "format") == "payroll-other-liability-bank-ignore/v1"
                && text_field(&proof, "commandId") == text_field(receipt_row, "command_id")
                && text_field(&proof, "importCommandId") == found.command_id
                && text_field(&proof, "sourceFingerprint") == source.identity
                && text_field(&proof, "runId") == source.run_id()
                && text_field(&proof, "kind") == marker_kind
                && text_field(&proof, "liabilityAccountId")
                    == text_field(&marker, "liabilityAccountId")
                && {
                    let reason = text_field(&proof, "reason");
                    let trimmed = reason.trim();
                    (3..=3000).contains(&trimmed.chars().count())
                }
                && text_field(receipt_row, "actor_id") == text_field(&proof, "actorId")
                && {
                    let authority_raw = receipt_row
                        .get("authority_json")
                        .and_then(|v| match v {
                            Value::String(text) => serde_json::from_str::<Value>(text).ok(),
                            other => Some(other.clone()),
                        })
                        .unwrap_or(Value::Null);
                    text_field(&authority_raw, "companyId") == source.run_company_id()
                }
                && text_field(&result_value, "id") == text_field(&movement, "id")
                && text_field(&result_value, "status") == "ignored"
                && text_field(&result_value, "payrollRunId") == source.run_id()
                && text_field(&result_value, "kind") == marker_kind
                && text_field(&result_value, "liabilityAccountId")
                    == text_field(&marker, "liabilityAccountId")
                && num_field(&result_value, "version") == num_field(&proof, "bankVersion") + 1
                && num_field(&movement, "version") >= num_field(&result_value, "version")
                && text_field(&movement, "match_status") == "ignored"
                && movement.get("matched_id") == Some(&Value::Null)
                && movement.get("matched_type") == Some(&Value::Null);
            if !proof_ok {
                return Err(changed());
            }
            ignored_result = Some(result_value);
        }
        out.push(RetainedEvidence {
            key: found.command_id.clone(),
            result,
            marker,
            statement,
            movement,
            ignored: ignored_result,
        });
    }
    Ok(out)
}

/// Retained `payrollOtherReferencesUnchanged` (bank-import
/// promotion allowance: a `none`->`bank` control-kind promotion
/// of the imported account, version +1, is_control 1).
pub fn references_unchanged(
    before: &FinanceState,
    after: &FinanceState,
    promoted: Option<&str>,
) -> bool {
    fn stripped(refs: &References, bank: Option<&str>) -> String {
        let mut accounts = refs.accounts.clone();
        if let Some(bank) = bank {
            for row in accounts.iter_mut() {
                if text_field(row, "id") == bank {
                    if let Value::Object(map) = row {
                        for field in ["control_kind", "is_control", "version", "updated_at"] {
                            map.remove(field);
                        }
                    }
                }
            }
        }
        serde_json::to_string(&serde_json::json!({
            "charts": refs.charts,
            "accounts": accounts,
            "periods": refs.periods,
            "money": refs.money,
            "scales": refs.scales,
            "rates": refs.rates,
            "rules": refs.rules,
            "mappings": refs.mappings,
        }))
        .unwrap_or_default()
    }
    let promote = promoted.is_some_and(|bank| {
        let left = before
            .references
            .accounts
            .iter()
            .find(|row| text_field(row, "id") == bank);
        let right = after
            .references
            .accounts
            .iter()
            .find(|row| text_field(row, "id") == bank);
        matches!((left, right), (Some(left), Some(right))
            if text_field(left, "control_kind") == "none"
                && text_field(right, "control_kind") == "bank"
                && num_field(right, "version") == num_field(left, "version") + 1
                && num_field(right, "is_control") == 1)
    });
    let bank = if promote { promoted } else { None };
    stripped(&before.references, bank) == stripped(&after.references, bank)
}

/// Retained stored result builder with the command key (the
/// movement id embeds it).
pub fn bank_stored_result(
    actor: &RemitActor,
    input: &BankImportInput,
    plan: &BankImportPlan,
    run_id: &str,
    source: &SourceImage,
    key: &str,
    now_ms: i64,
) -> Value {
    let amount = plan.amounts.first().copied().unwrap_or(0);
    let statement = serde_json::json!({
        "id": plan.statement_id,
        "company_id": actor.company_id,
        "bank_account": input.bank_account,
        "statement_number": input.statement_number,
        "statement_date": input.statement_date,
        "opening_minor": plan.opening_minor,
        "closing_minor": plan.closing_minor,
        "closing_fx_rate_micros": plan.closing_fx_rate_micros,
        "base_closing_minor": plan.base_closing_minor,
        "source_hash": plan.digest,
        "imported_by": actor.user_id,
        "created_at": now_ms,
    });
    let movement = serde_json::json!({
        "id": format!("bankrow-{key}-0"),
        "company_id": actor.company_id,
        "statement_id": plan.statement_id,
        "transaction_date": input.row.transaction_date,
        "external_id": input.row.external_id,
        "description": input.row.description.clone().unwrap_or_default(),
        "amount_minor": amount,
        "currency": input.row.currency.to_uppercase(),
    });
    let marker = serde_json::json!({
        "format": "payroll-other-liability-bank-evidence/v1",
        "companyId": actor.company_id,
        "actorId": actor.user_id,
        "runId": run_id,
        "kind": input.kind,
        "liabilityAccountId": input.liability_account_id,
        "sourceFingerprint": source.identity,
        "postingCommandId": source.posting_command_id,
        "bankFingerprint": bank_fingerprint(&statement, &movement),
        "statementImage": statement_image(&statement),
        "movementImage": movement_image(&movement),
        "amountMinor": amount,
        "currency": movement.get("currency").cloned().unwrap_or(Value::Null),
        "transactionDate": input.row.transaction_date,
        "externalId": input.row.external_id,
        "bankAccountId": input.bank_account,
        "reason": input.reason,
    });
    serde_json::json!({
        "id": plan.statement_id,
        "imported": 1,
        "status": "imported",
        "payrollRunId": run_id,
        "kind": input.kind,
        "liabilityAccountId": input.liability_account_id,
        "bankTransactionId": format!("bankrow-{key}-0"),
        BANK_MARKER: marker,
    })
}

/// Retained ignore stored result (with proof marker field).
pub fn bank_ignore_stored(
    actor: &RemitActor,
    input: &BankIgnoreInput,
    run_id: &str,
    source: &SourceImage,
    import_key: &str,
    key: &str,
) -> Value {
    serde_json::json!({
        "id": input.bank_transaction_id,
        "status": "ignored",
        "version": input.bank_version + 1,
        "payrollRunId": run_id,
        "kind": input.kind,
        "liabilityAccountId": input.liability_account_id,
        IGNORE_PROOF: {
            "format": "payroll-other-liability-bank-ignore/v1",
            "commandId": key,
            "actorId": actor.user_id,
            "runId": run_id,
            "kind": input.kind,
            "liabilityAccountId": input.liability_account_id,
            "bankVersion": input.bank_version,
            "importCommandId": import_key,
            "sourceFingerprint": source.identity,
            "reason": input.reason,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn remit_parse_strict() {
        let parsed = parse_remit_other(&json!({
            "kind":"benefit","liabilityAccountId":"acc-1","expectedRunVersion":2,
            "contextKey":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "reason":"  settle benefit  ","amountMinor":500,
            "bankAccountId":"bank-1","bankTransactionId":"tx-1","bankVersion":1,"bankReference":"REF-1"
        }))
        .unwrap();
        assert_eq!(parsed.reason, "settle benefit");
        assert!(remit_other_input_json(&parsed).contains("\"amountMinor\":500"));
        assert!(parse_remit_other(&json!({"kind":"benefit","extra":1})).is_err());
    }

    #[test]
    fn balances_group_by_description() {
        let state = FinanceState {
            header: json!({}),
            lines: vec![
                json!({"account_id":"acc-1","credit_minor":1000,"debit_minor":200,"description":"Payroll benefit contributions payable"}),
            ],
            references: References::default(),
            remittances: vec![
                json!({"kind":"benefit","liability_account_id":"acc-1","amount_minor":300}),
            ],
            evidence: Vec::new(),
        };
        let balances = liability_balances(&state).unwrap();
        assert_eq!(balances.len(), 1);
        assert_eq!(balances[0].outstanding_minor, 500);
    }

    #[test]
    fn statutory_parse_kinds() {
        let parsed = parse_remit_statutory(&json!({
            "kind":"withholding_tax","amountMinor":10,"expectedRunVersion":1,
            "bankAccountId":"b","bankTransactionId":"t","bankVersion":1,"bankReference":"R"
        }))
        .unwrap();
        assert_eq!(statutory_description(&parsed.kind), "Payroll tax");
        assert!(parse_remit_statutory(&json!({"kind":"benefit"})).is_err());
    }
}
