//! Pure DTOs, strict schema gates, retained error texts and the
//! `contextKey` image for the payroll posting prerequisites writes
//! (`payrollPostingPrerequisiteConfirmation`,
//! `createPayrollPostingChart`, `createPayrollPostingAccount`,
//! `createPayrollPostingPeriod`, `confirmPayrollPostingRate`), the
//! final-pay cancellation (`cancelFinalPayPreparation`) and the
//! posted-payslip issue (`issuePostedPayslips`). Mirrors the retained
//! finance/people TypeScript schemas and messages; no I/O here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const OP_CHART: &str = "finance.chart.create";
pub const OP_ACCOUNT: &str = "finance.account.create";
pub const OP_PERIOD: &str = "finance.period.create";
pub const OP_RATE: &str = "money.rate.confirm";
pub const OP_FINAL_PAY_CANCEL: &str = "people.payroll.final-pay.cancel";
pub const OP_ISSUE_PAYSLIPS: &str = "people.payroll.payslips.issue";
pub const MAX_BODY: usize = 1_048_576;

/// Gateway-trusted actor for the permission and scope gates.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PostingActor {
    pub company_id: String,
    pub holding_id: Option<String>,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl PostingActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn unavailable() -> BusinessError {
    err(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_POSTING_PREREQUISITES_UNAVAILABLE",
        "The native Payroll posting prerequisites service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    invalid(
        "PEOPLE_PAYROLL_POSTING_PREREQUISITES_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

pub fn permission_required() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

pub fn require_permission(actor: &PostingActor, permission: &str) -> Result<(), BusinessError> {
    if !actor.has(permission) {
        return Err(permission_required());
    }
    Ok(())
}

/// Retained finance `authority()` scope gate (posting prerequisites).
pub fn finance_scope(actor: &PostingActor) -> Result<(), BusinessError> {
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(err(
            FailureKind::Forbidden,
            "COMPANY_PAYROLL_SCOPE_REQUIRED",
            "Use a current Company Finance assignment for Payroll prerequisites.",
        ));
    }
    Ok(())
}

/// Retained final-pay scope gate.
pub fn payroll_scope(actor: &PostingActor) -> Result<(), BusinessError> {
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(err(
            FailureKind::Forbidden,
            "COMPANY_PAYROLL_SCOPE_REQUIRED",
            "Use a current Company Payroll preparation assignment.",
        ));
    }
    Ok(())
}

/// Retained payslip-issue scope gate.
pub fn payslip_scope(actor: &PostingActor) -> Result<(), BusinessError> {
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(err(
            FailureKind::Forbidden,
            "COMPANY_PAYROLL_SCOPE_REQUIRED",
            "Issue retained employee slips with the Company Payroll owner.",
        ));
    }
    Ok(())
}

pub fn posting_changed() -> BusinessError {
    err(
        FailureKind::Conflict,
        "PAYROLL_POSTING_SOURCE_CHANGED",
        "The original Payroll group, mapping, Finance reference or money source changed.",
    )
}

pub fn context_changed() -> BusinessError {
    err(
        FailureKind::Conflict,
        "PAYROLL_POSTING_CONTEXT_CHANGED",
        "Refresh the current original Payroll group and Finance prerequisites.",
    )
}

pub fn idempotency_conflict() -> BusinessError {
    err(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

pub fn commit_key_required() -> BusinessError {
    invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

pub fn valid_commit_key(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
}

pub fn sha256_hex(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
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

/// Strict ISO calendar date (`z.string().date()` / `z.iso.date()` shape).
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

fn validation(message: &'static str) -> BusinessError {
    invalid("VALIDATION_FAILED", message)
}

const MAX_SAFE: i64 = 9_007_199_254_740_991;

fn positive_safe(value: &Value) -> Option<i64> {
    let number = if value.is_i64() || value.is_u64() {
        value.as_i64()?
    } else {
        return None;
    };
    ((1..=MAX_SAFE).contains(&number)).then_some(number)
}

fn strict_object<'a>(
    body: &'a Value,
    allowed: &[&str],
    message: &'static str,
) -> Result<&'a serde_json::Map<String, Value>, BusinessError> {
    let object = body.as_object().ok_or_else(|| validation(message))?;
    for key in object.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Unrecognized key(s) in object",
            ));
        }
    }
    Ok(object)
}

fn trimmed(value: &Value, min: usize, max: usize) -> Option<String> {
    let text = value.as_str()?.trim();
    ((min..=max).contains(&text.chars().count())).then(|| text.to_owned())
}

fn raw_string(value: &Value, min: usize, max: usize) -> Option<String> {
    let text = value.as_str()?;
    ((min..=max).contains(&text.chars().count())).then(|| text.to_owned())
}

/// Envelope id (`z.string().trim().min(1).max(180)`).
fn envelope_id(value: &Value, message: &'static str) -> Result<String, BusinessError> {
    trimmed(value, 1, 180).ok_or_else(|| validation(message))
}

/// Three-letter currency text, uppercased (retained `.length(3)` transform).
fn currency3(value: &Value) -> Option<String> {
    let text = value.as_str()?;
    (text.chars().count() == 3).then(|| text.to_uppercase())
}

fn valid_context_key(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// ISO 4217 catalogue codes (`platform/catalogue/src/iso-4217-current.json`).
const ISO_CODES: &[&str] = &[
    "AED", "AFN", "ALL", "AMD", "AOA", "ARS", "AUD", "AWG", "AZN", "BAM", "BBD", "BDT", "BHD",
    "BIF", "BMD", "BND", "BOB", "BOV", "BRL", "BSD", "BTN", "BWP", "BYN", "BZD", "CAD", "CDF",
    "CHE", "CHF", "CHW", "CLF", "CLP", "CNY", "COP", "COU", "CRC", "CUP", "CVE", "CZK", "DJF",
    "DKK", "DOP", "DZD", "EGP", "ERN", "ETB", "EUR", "FJD", "FKP", "GBP", "GEL", "GHS", "GIP",
    "GMD", "GNF", "GTQ", "GYD", "HKD", "HNL", "HTG", "HUF", "IDR", "ILS", "INR", "IQD", "IRR",
    "ISK", "JMD", "JOD", "JPY", "KES", "KGS", "KHR", "KMF", "KPW", "KRW", "KWD", "KYD", "KZT",
    "LAK", "LBP", "LKR", "LRD", "LSL", "LYD", "MAD", "MDL", "MGA", "MKD", "MMK", "MNT", "MOP",
    "MRU", "MUR", "MVR", "MWK", "MXN", "MXV", "MYR", "MZN", "NAD", "NGN", "NIO", "NOK", "NPR",
    "NZD", "OMR", "PAB", "PEN", "PGK", "PHP", "PKR", "PLN", "PYG", "QAR", "RON", "RSD", "RUB",
    "RWF", "SAR", "SBD", "SCR", "SDG", "SEK", "SGD", "SHP", "SLE", "SOS", "SRD", "SSP", "STN",
    "SVC", "SYP", "SZL", "THB", "TJS", "TMT", "TND", "TOP", "TRY", "TTD", "TWD", "TZS", "UAH",
    "UGX", "USD", "USN", "UYI", "UYU", "UYW", "UZS", "VED", "VES", "VND", "VUV", "WST", "XAD",
    "XAF", "XAG", "XAU", "XBA", "XBB", "XBC", "XBD", "XCD", "XCG", "XDR", "XOF", "XPD", "XPF",
    "XPT", "XSU", "XTS", "XUA", "XXX", "YER", "ZAR", "ZMW", "ZWG",
];

/// Fixed non-2 catalogue scales (all other fixed codes use scale 2).
const ISO_FIXED_NON2: &[(&str, i64)] = &[
    ("BHD", 3),
    ("BIF", 0),
    ("CLF", 4),
    ("CLP", 0),
    ("DJF", 0),
    ("GNF", 0),
    ("IQD", 3),
    ("ISK", 0),
    ("JOD", 3),
    ("JPY", 0),
    ("KMF", 0),
    ("KRW", 0),
    ("KWD", 3),
    ("LYD", 3),
    ("OMR", 3),
    ("PYG", 0),
    ("RWF", 0),
    ("TND", 3),
    ("UGX", 0),
    ("UYI", 0),
    ("UYW", 4),
    ("VND", 0),
    ("VUV", 0),
    ("XAF", 0),
    ("XOF", 0),
    ("XPF", 0),
];

/// Catalogue codes with no fixed scale (Company scale required).
const ISO_NULL_SCALE: &[&str] = &[
    "XAG", "XAU", "XBA", "XBB", "XBC", "XBD", "XDR", "XPD", "XPT", "XSU", "XTS", "XUA", "XXX",
];

pub fn known_currency(code: &str) -> bool {
    ISO_CODES.contains(&code)
}

/// Retained manual-rate currency (`^[A-Z]{3}$`, ISO-known, not USD).
pub fn rate_currency(value: &str) -> bool {
    value.len() == 3
        && value.bytes().all(|b| b.is_ascii_uppercase())
        && known_currency(value)
        && value != "USD"
}

/// Retained `requireFinanceMoneyScale` verdict over the Company
/// configured scale read (`company_currency_scales`).
pub fn require_money_scale(configured: Option<i64>, currency: &str) -> Result<(), BusinessError> {
    if !known_currency(currency) {
        return Err(invalid(
            "CURRENCY_SCALE_REQUIRED",
            "Unknown ISO 4217 currency.",
        ));
    }
    let scale = if let Some((_, fixed)) = ISO_FIXED_NON2.iter().find(|(code, _)| *code == currency)
    {
        Some(*fixed)
    } else if ISO_NULL_SCALE.contains(&currency) {
        configured
    } else {
        Some(2)
    };
    let Some(scale) = scale.filter(|value| (0..=12).contains(value)) else {
        return Err(invalid(
            "CURRENCY_SCALE_REQUIRED",
            "Configure the currency's minor units.",
        ));
    };
    if scale != 2 {
        return Err(invalid(
            "FINANCE_CURRENCY_SCALE_UNSUPPORTED",
            "This Finance ledger currently accepts currencies with two minor-unit decimals. Historical amounts retain their recorded scale; use a supported currency for a new document.",
        ));
    }
    Ok(())
}

/// `decimalUnits(currencyPerUsd, 18) > 0` for a regex-valid rate text.
pub fn rate_positive(value: &str) -> bool {
    value.bytes().any(|b| (b'1'..=b'9').contains(&b))
}

fn valid_rate_text(value: &str) -> bool {
    let (whole, fraction) = match value.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (value, None),
    };
    (1..=20).contains(&whole.len())
        && whole.bytes().all(|b| b.is_ascii_digit())
        && match fraction {
            None => true,
            Some(fraction) => {
                (1..=18).contains(&fraction.len()) && fraction.bytes().all(|b| b.is_ascii_digit())
            }
        }
}

/// Parsed chart envelope (`payrollPostingChartSchema`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChartInput {
    pub pay_group_id: String,
    pub context_key: String,
    pub name: String,
    pub base_currency: String,
    pub accounting_basis: String,
}

/// Parsed account envelope (`payrollPostingAccountSchema`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccountInput {
    pub pay_group_id: String,
    pub context_key: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    /// Parent tri-state: outer `None` = absent, `Some(None)` = null.
    pub parent_id: Option<Option<String>>,
    /// `None` = absent currency (retained chart-base fallback).
    pub currency: Option<String>,
    pub is_control: bool,
    pub control_kind: String,
}

/// Parsed period envelope (`payrollPostingPeriodSchema`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeriodInput {
    pub pay_group_id: String,
    pub context_key: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
}

/// Parsed manual-rate envelope (`payrollPostingRateSchema`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RateInput {
    pub pay_group_id: String,
    pub context_key: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub note: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PostingRequest {
    Chart(ChartInput),
    Account(AccountInput),
    Period(PeriodInput),
    Rate(RateInput),
}

impl PostingRequest {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Chart(_) => "chart",
            Self::Account(_) => "account",
            Self::Period(_) => "period",
            Self::Rate(_) => "rate",
        }
    }

    pub fn pay_group_id(&self) -> &str {
        match self {
            Self::Chart(input) => &input.pay_group_id,
            Self::Account(input) => &input.pay_group_id,
            Self::Period(input) => &input.pay_group_id,
            Self::Rate(input) => &input.pay_group_id,
        }
    }

    pub fn context_key(&self) -> &str {
        match self {
            Self::Chart(input) => &input.context_key,
            Self::Account(input) => &input.context_key,
            Self::Period(input) => &input.context_key,
            Self::Rate(input) => &input.context_key,
        }
    }
}

/// Parsed confirmation (`payrollPostingPrerequisiteConfirmationSchema`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConfirmationInput {
    pub kind: String,
    pub request: PostingRequest,
}

/// Parsed `finalPayCancellationSchema`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinalPayInput {
    pub expected_version: i64,
    pub expected_run_version: i64,
    pub expected_task_version: i64,
    pub expected_case_version: i64,
    pub reason: String,
}

/// Parsed `issuePayslipSchema`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IssueInput {
    pub expected_version: i64,
    pub reason: String,
}

const ENVELOPE_KEYS: [&str; 4] = ["payGroupId", "expectedVersion", "contextKey", "input"];

fn envelope(
    body: &Value,
    message: &'static str,
) -> Result<(String, String, serde_json::Map<String, Value>), BusinessError> {
    let object = strict_object(body, &ENVELOPE_KEYS, message)?;
    let pay_group_id = object
        .get("payGroupId")
        .ok_or_else(|| validation(message))
        .and_then(|value| envelope_id(value, message))?;
    let expected = object.get("expectedVersion").and_then(Value::as_i64);
    if expected != Some(0) || object["expectedVersion"].is_f64() {
        return Err(validation(message));
    }
    let context_key = object
        .get("contextKey")
        .and_then(Value::as_str)
        .filter(|value| valid_context_key(value))
        .ok_or_else(|| validation(message))?
        .to_owned();
    let input = object
        .get("input")
        .and_then(Value::as_object)
        .ok_or_else(|| validation(message))?
        .clone();
    Ok((pay_group_id, context_key, input))
}

fn check_keys(
    map: &serde_json::Map<String, Value>,
    allowed: &[&str],
    message: &'static str,
) -> Result<(), BusinessError> {
    for key in map.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Unrecognized key(s) in object",
            ));
        }
    }
    let _ = message;
    Ok(())
}

/// `payrollPostingChartSchema` parse (strict; defaults applied).
pub fn parse_chart(body: &Value) -> Result<ChartInput, BusinessError> {
    let message = "Use the exact Payroll posting chart fields with valid values.";
    let (pay_group_id, context_key, input) = envelope(body, message)?;
    check_keys(
        &input,
        &["name", "baseCurrency", "accountingBasis"],
        message,
    )?;
    let inner = &input;
    let name = inner
        .get("name")
        .and_then(|v| trimmed(v, 1, 160))
        .ok_or_else(|| validation(message))?;
    let base_currency = inner
        .get("baseCurrency")
        .and_then(currency3)
        .ok_or_else(|| validation(message))?;
    let accounting_basis = match inner.get("accountingBasis") {
        None => "IFRS".to_owned(),
        Some(value) => trimmed(value, 0, 40).ok_or_else(|| validation(message))?,
    };
    Ok(ChartInput {
        pay_group_id,
        context_key,
        name,
        base_currency,
        accounting_basis,
    })
}

/// `payrollPostingAccountSchema` parse (strict; defaults applied).
pub fn parse_account(body: &Value) -> Result<AccountInput, BusinessError> {
    let message = "Use the exact Payroll posting account fields with valid values.";
    let (pay_group_id, context_key, input) = envelope(body, message)?;
    check_keys(
        &input,
        &[
            "chartId",
            "code",
            "name",
            "category",
            "parentId",
            "currency",
            "isControl",
            "controlKind",
        ],
        message,
    )?;
    let inner = &input;
    let chart_id = inner
        .get("chartId")
        .and_then(|v| raw_string(v, 1, usize::MAX))
        .ok_or_else(|| validation(message))?;
    let code = inner
        .get("code")
        .and_then(|v| trimmed(v, 1, 40))
        .ok_or_else(|| validation(message))?;
    let name = inner
        .get("name")
        .and_then(|v| trimmed(v, 1, 160))
        .ok_or_else(|| validation(message))?;
    let category = inner
        .get("category")
        .and_then(Value::as_str)
        .filter(|v| matches!(*v, "asset" | "liability" | "expense"))
        .ok_or_else(|| validation(message))?
        .to_owned();
    let parent_id = match inner.get("parentId") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(value) => Some(Some(
            raw_string(value, 0, 128).ok_or_else(|| validation(message))?,
        )),
    };
    let currency = match inner.get("currency") {
        None => None,
        Some(value) => Some(currency3(value).ok_or_else(|| validation(message))?),
    };
    let is_control = match inner.get("isControl") {
        None => false,
        Some(value) => value.as_bool().ok_or_else(|| validation(message))?,
    };
    let control_kind = match inner.get("controlKind") {
        None => "none".to_owned(),
        Some(value) => value
            .as_str()
            .filter(|v| matches!(*v, "none" | "bank"))
            .ok_or_else(|| validation(message))?
            .to_owned(),
    };
    if control_kind == "bank" && category != "asset" {
        return Err(invalid(
            "VALIDATION_FAILED",
            "A Payroll bank account must be an asset.",
        ));
    }
    if control_kind == "none" && is_control {
        return Err(invalid(
            "VALIDATION_FAILED",
            "Use an ordinary non-control Payroll expense, liability or advance account.",
        ));
    }
    Ok(AccountInput {
        pay_group_id,
        context_key,
        chart_id,
        code,
        name,
        category,
        parent_id,
        currency,
        is_control,
        control_kind,
    })
}

/// `payrollPostingPeriodSchema` parse (strict).
pub fn parse_period(body: &Value) -> Result<PeriodInput, BusinessError> {
    let message = "Use the exact Payroll posting period fields with valid values.";
    let (pay_group_id, context_key, input) = envelope(body, message)?;
    check_keys(&input, &["name", "startDate", "endDate"], message)?;
    let inner = &input;
    let name = inner
        .get("name")
        .and_then(|v| trimmed(v, 1, 100))
        .ok_or_else(|| validation(message))?;
    let start_date = inner
        .get("startDate")
        .and_then(Value::as_str)
        .filter(|v| valid_iso_date(v))
        .ok_or_else(|| validation(message))?
        .to_owned();
    let end_date = inner
        .get("endDate")
        .and_then(Value::as_str)
        .filter(|v| valid_iso_date(v))
        .ok_or_else(|| validation(message))?
        .to_owned();
    Ok(PeriodInput {
        pay_group_id,
        context_key,
        name,
        start_date,
        end_date,
    })
}

/// `payrollPostingRateSchema` parse (strict; defaults applied).
pub fn parse_rate(body: &Value) -> Result<RateInput, BusinessError> {
    let message = "Use the exact Payroll posting rate fields with valid values.";
    let (pay_group_id, context_key, input) = envelope(body, message)?;
    check_keys(
        &input,
        &["currency", "effectiveDate", "currencyPerUsd", "note"],
        message,
    )?;
    let inner = &input;
    let currency = inner
        .get("currency")
        .and_then(Value::as_str)
        .filter(|v| rate_currency(v))
        .ok_or_else(|| validation(message))?
        .to_owned();
    let effective_date = inner
        .get("effectiveDate")
        .and_then(Value::as_str)
        .filter(|v| valid_iso_date(v))
        .ok_or_else(|| validation(message))?
        .to_owned();
    let currency_per_usd = inner
        .get("currencyPerUsd")
        .and_then(Value::as_str)
        .filter(|v| valid_rate_text(v))
        .ok_or_else(|| validation(message))?
        .to_owned();
    let note = match inner.get("note") {
        None => String::new(),
        Some(value) => trimmed(value, 0, 500).ok_or_else(|| validation(message))?,
    };
    Ok(RateInput {
        pay_group_id,
        context_key,
        currency,
        effective_date,
        currency_per_usd,
        note,
    })
}

/// `payrollPostingPrerequisiteConfirmationSchema` parse (strict union).
pub fn parse_confirmation(body: &Value) -> Result<ConfirmationInput, BusinessError> {
    let message = "Use the exact Payroll posting confirmation fields with valid values.";
    let object = strict_object(body, &["kind", "request"], message)?;
    let kind = object
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| validation(message))?;
    let request = object.get("request").ok_or_else(|| validation(message))?;
    let parsed = match kind {
        "chart" => PostingRequest::Chart(parse_chart(request)?),
        "account" => PostingRequest::Account(parse_account(request)?),
        "period" => PostingRequest::Period(parse_period(request)?),
        "rate" => PostingRequest::Rate(parse_rate(request)?),
        _ => return Err(validation(message)),
    };
    Ok(ConfirmationInput {
        kind: kind.to_owned(),
        request: parsed,
    })
}

/// `finalPayCancellationSchema` parse (strict).
pub fn parse_final_pay(body: &Value) -> Result<FinalPayInput, BusinessError> {
    let message = "Use the final-pay cancellation versions and reason only.";
    let object = strict_object(
        body,
        &[
            "expectedVersion",
            "expectedRunVersion",
            "expectedTaskVersion",
            "expectedCaseVersion",
            "reason",
        ],
        message,
    )?;
    let version = |key: &str, field: &'static str| -> Result<i64, BusinessError> {
        object
            .get(key)
            .and_then(positive_safe)
            .ok_or_else(|| invalid("VALIDATION_FAILED", field))
    };
    let reason = object
        .get("reason")
        .and_then(|v| trimmed(v, 8, 1000))
        .ok_or_else(|| validation(message))?;
    Ok(FinalPayInput {
        expected_version: version(
            "expectedVersion",
            "expectedVersion must be a positive integer.",
        )?,
        expected_run_version: version(
            "expectedRunVersion",
            "expectedRunVersion must be a positive integer.",
        )?,
        expected_task_version: version(
            "expectedTaskVersion",
            "expectedTaskVersion must be a positive integer.",
        )?,
        expected_case_version: version(
            "expectedCaseVersion",
            "expectedCaseVersion must be a positive integer.",
        )?,
        reason,
    })
}

/// `issuePayslipSchema` parse (strict).
pub fn parse_issue(body: &Value) -> Result<IssueInput, BusinessError> {
    let message = "Use the exact payslip issue fields with valid values.";
    let object = strict_object(body, &["expectedVersion", "reason"], message)?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(positive_safe)
        .ok_or_else(|| validation(message))?;
    let reason = object
        .get("reason")
        .and_then(|v| trimmed(v, 10, 2000))
        .ok_or_else(|| validation(message))?;
    Ok(IssueInput {
        expected_version,
        reason,
    })
}

/// Retained chart result (`PayrollPostingChartResult`).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChartResult {
    pub id: String,
    pub company_id: String,
    pub name: String,
    #[serde(rename = "baseCurrency")]
    pub base_currency: String,
    #[serde(rename = "accountingBasis")]
    pub accounting_basis: String,
    pub version: i64,
}

fn parent_absent(value: &Option<Option<String>>) -> bool {
    value.is_none()
}

fn ser_parent<S>(value: &Option<Option<String>>, serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    match value {
        Some(Some(text)) => serializer.serialize_some(text),
        Some(None) => serializer.serialize_none(),
        None => serializer.serialize_none(),
    }
}

/// Retained account result (`PayrollPostingAccountResult`).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AccountResult {
    pub id: String,
    pub company_id: String,
    #[serde(rename = "chartId")]
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    #[serde(
        default,
        skip_serializing_if = "parent_absent",
        serialize_with = "ser_parent"
    )]
    pub parent_id: Option<Option<String>>,
    pub currency: String,
    #[serde(rename = "isControl")]
    pub is_control: bool,
    #[serde(rename = "controlKind")]
    pub control_kind: String,
    pub version: i64,
}

/// Retained period result (`PayrollPostingPeriodResult`).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PeriodResult {
    pub id: String,
    pub company_id: String,
    pub name: String,
    #[serde(rename = "startDate")]
    pub start_date: String,
    #[serde(rename = "endDate")]
    pub end_date: String,
    pub state: String,
    pub version: i64,
}

/// Retained manual-rate result (`PayrollPostingRateResult`).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RateResult {
    pub id: String,
    pub currency: String,
    #[serde(rename = "effectiveDate")]
    pub effective_date: String,
    #[serde(rename = "currencyPerUsd")]
    pub currency_per_usd: String,
    #[serde(rename = "confirmedAt")]
    pub confirmed_at: i64,
}

/// Retained confirmation result.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ConfirmationResult {
    pub kind: String,
    #[serde(rename = "commandId")]
    pub command_id: String,
    #[serde(rename = "payGroupId")]
    pub pay_group_id: String,
    pub id: String,
    pub status: String,
    pub version: Option<i64>,
}

/// Retained final-pay cancellation result.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct FinalPayResult {
    pub id: String,
    #[serde(rename = "runId")]
    pub run_id: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(rename = "caseId")]
    pub case_id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "runVersion")]
    pub run_version: i64,
    #[serde(rename = "taskVersion")]
    pub task_version: i64,
    #[serde(rename = "caseVersion")]
    pub case_version: i64,
    #[serde(rename = "cancellationId")]
    pub cancellation_id: String,
}

/// Retained posting-prerequisites view group (`PayrollPostingPayGroup`).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct PrerequisiteGroup {
    pub id: String,
    pub name: String,
    pub currency: String,
    pub status: String,
}

/// Retained view chart row.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct PrerequisiteChart {
    pub id: String,
    pub name: String,
    #[serde(rename = "baseCurrency")]
    pub base_currency: String,
}

/// Retained view account row.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct PrerequisiteAccount {
    pub id: String,
    #[serde(rename = "chartId")]
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: String,
    #[serde(rename = "controlKind")]
    pub control_kind: String,
}

/// Retained view period row.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct PrerequisitePeriod {
    pub id: String,
    pub name: String,
    #[serde(rename = "startDate")]
    pub start_date: String,
    #[serde(rename = "endDate")]
    pub end_date: String,
    pub state: String,
    pub version: i64,
}

/// Retained view rate row.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct PrerequisiteRate {
    pub id: String,
    pub currency: String,
    #[serde(rename = "effectiveDate")]
    pub effective_date: String,
    #[serde(rename = "currencyPerUsd")]
    pub currency_per_usd: String,
    #[serde(rename = "confirmedAt")]
    pub confirmed_at: i64,
}

/// Retained `PayrollPostingPrerequisitesView` for
/// `GET .../people/payroll/posting-prerequisites`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct PrerequisitesView {
    #[serde(rename = "companyId")]
    pub company_id: String,
    pub available: bool,
    #[serde(rename = "contextKey")]
    pub context_key: Option<String>,
    pub selection: Option<PrerequisiteGroup>,
    pub groups: Vec<PrerequisiteGroup>,
    #[serde(rename = "canCreateChart")]
    pub can_create_chart: bool,
    #[serde(rename = "canCreateAccount")]
    pub can_create_account: bool,
    #[serde(rename = "canCreatePeriod")]
    pub can_create_period: bool,
    #[serde(rename = "canConfirmRate")]
    pub can_confirm_rate: bool,
    pub charts: Vec<PrerequisiteChart>,
    pub accounts: Vec<PrerequisiteAccount>,
    pub periods: Vec<PrerequisitePeriod>,
    pub rates: Vec<PrerequisiteRate>,
    #[serde(rename = "unavailableReason")]
    pub unavailable_reason: Option<String>,
}

/// Retained empty posting-prerequisites view.
pub fn prerequisite_empty(company_id: &str, reason: &'static str) -> PrerequisitesView {
    PrerequisitesView {
        company_id: company_id.to_owned(),
        available: false,
        context_key: None,
        selection: None,
        groups: Vec::new(),
        can_create_chart: false,
        can_create_account: false,
        can_create_period: false,
        can_confirm_rate: false,
        charts: Vec::new(),
        accounts: Vec::new(),
        periods: Vec::new(),
        rates: Vec::new(),
        unavailable_reason: Some(reason.to_owned()),
    }
}

/// Retained selection schema (`payrollPostingPrerequisitesSelectionSchema`):
/// strict object with one optional trimmed pay-group id.
pub fn parse_prerequisite_selection(value: &Value) -> Result<Option<String>, BusinessError> {
    let Some(object) = value.as_object() else {
        return Err(invalid("VALIDATION_FAILED", "Invalid selection."));
    };
    if object.keys().any(|key| key != "payGroupId") {
        return Err(invalid("VALIDATION_FAILED", "Unknown selection field."));
    }
    match object.get("payGroupId") {
        None => Ok(None),
        Some(raw) => trimmed(raw, 1, 180)
            .map(Some)
            .ok_or_else(|| invalid("VALIDATION_FAILED", "Invalid pay group.")),
    }
}

/// Retained date text slice (`String(...).slice(0, 10)`).
pub fn date10(value: &str) -> String {
    value.chars().take(10).collect()
}

/// Retained rate text trim (drop fractional trailing zeros, then a
/// trailing dot, only when the text contains a dot).
pub fn trim_rate_text(value: &str) -> String {
    if !value.contains('.') {
        return value.to_owned();
    }
    value.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Retained final-pay cancellation view (`FinalPayCancellationView`).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct FinalPayView {
    #[serde(rename = "companyId")]
    pub company_id: String,
    #[serde(rename = "preparationId")]
    pub preparation_id: String,
    #[serde(rename = "runId")]
    pub run_id: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(rename = "caseId")]
    pub case_id: String,
    pub version: i64,
    #[serde(rename = "runVersion")]
    pub run_version: i64,
    #[serde(rename = "taskVersion")]
    pub task_version: i64,
    #[serde(rename = "caseVersion")]
    pub case_version: i64,
    pub status: String,
    #[serde(rename = "runStatus")]
    pub run_status: String,
    #[serde(rename = "schemaAvailable")]
    pub schema_available: bool,
    #[serde(rename = "canCancel")]
    pub can_cancel: bool,
    #[serde(rename = "unavailableReason")]
    pub unavailable_reason: Option<String>,
}

/// Retained payslip-issue commit result.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct IssueResult {
    #[serde(rename = "runId")]
    pub run_id: String,
    #[serde(rename = "payslipIds")]
    pub payslip_ids: Vec<String>,
}

/// `finance_rd_commerce_posting_charts` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChartRow {
    pub id: String,
    pub name: String,
    pub base_currency: String,
    pub status: String,
    pub version: i64,
    pub source: String,
}

/// `finance_rd_commerce_posting_accounts` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccountRow {
    pub id: String,
    pub chart_id: String,
    pub code: String,
    pub name: String,
    pub category: String,
    pub currency: Option<String>,
    pub control_kind: String,
    pub status: String,
    pub version: i64,
    pub source: String,
}

/// `finance_rd_posting_prereq_periods` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeriodRow {
    pub id: String,
    pub name: String,
    pub start_date: String,
    pub end_date: String,
    pub state: String,
    pub version: i64,
    pub source: String,
}

/// `finance_rd_posting_prereq_fx_rates` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RateRow {
    pub id: String,
    pub currency: String,
    pub effective_date: String,
    pub currency_per_usd: String,
    pub confirmed_at: i64,
    pub source: String,
}

/// `finance_rd_posting_prereq_money_image` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneyRow {
    pub kind: String,
    pub source: String,
}

/// `people_payroll_rd_payroll_posting_group` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayGroupRow {
    pub id: String,
    pub name: String,
    pub currency: String,
    pub status: String,
    pub source: String,
}

/// Full prerequisite reference image (`references()` rows).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct References {
    pub charts: Vec<ChartRow>,
    pub accounts: Vec<AccountRow>,
    pub periods: Vec<PeriodRow>,
    pub rates: Vec<RateRow>,
    pub money: Vec<MoneyRow>,
    pub groups: Vec<PayGroupRow>,
    pub mapping_sources: Vec<String>,
}

fn json_str(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn json_opt_str(value: &Option<String>) -> String {
    match value {
        Some(text) => json_str(text),
        None => "null".to_owned(),
    }
}

fn field(name: &str, value: String) -> String {
    format!("\"{name}\":{value}")
}

fn chart_json(row: &ChartRow) -> String {
    format!(
        "{{{},{},{},{},{},{}}}",
        field("id", json_str(&row.id)),
        field("name", json_str(&row.name)),
        field("base_currency", json_str(&row.base_currency)),
        field("status", json_str(&row.status)),
        field("version", row.version.to_string()),
        field("source", json_str(&row.source)),
    )
}

fn account_json(row: &AccountRow) -> String {
    format!(
        "{{{},{},{},{},{},{},{},{},{},{}}}",
        field("id", json_str(&row.id)),
        field("chart_id", json_str(&row.chart_id)),
        field("code", json_str(&row.code)),
        field("name", json_str(&row.name)),
        field("category", json_str(&row.category)),
        field("currency", json_opt_str(&row.currency)),
        field("control_kind", json_str(&row.control_kind)),
        field("status", json_str(&row.status)),
        field("version", row.version.to_string()),
        field("source", json_str(&row.source)),
    )
}

fn period_json(row: &PeriodRow) -> String {
    format!(
        "{{{},{},{},{},{},{},{}}}",
        field("id", json_str(&row.id)),
        field("name", json_str(&row.name)),
        field("start_date", json_str(&row.start_date)),
        field("end_date", json_str(&row.end_date)),
        field("state", json_str(&row.state)),
        field("version", row.version.to_string()),
        field("source", json_str(&row.source)),
    )
}

fn rate_json(row: &RateRow) -> String {
    format!(
        "{{{},{},{},{},{},{}}}",
        field("id", json_str(&row.id)),
        field("currency", json_str(&row.currency)),
        field("effective_date", json_str(&row.effective_date)),
        field("currency_per_usd", json_str(&row.currency_per_usd)),
        field("confirmed_at", row.confirmed_at.to_string()),
        field("source", json_str(&row.source)),
    )
}

fn money_json(row: &MoneyRow) -> String {
    format!(
        "{{{},{}}}",
        field("kind", json_str(&row.kind)),
        field("source", json_str(&row.source)),
    )
}

fn array_json(rows: Vec<String>) -> String {
    format!("[{}]", rows.join(","))
}

impl References {
    /// Retained payroll-source image (`payrollPostingPrerequisiteSources`).
    pub fn payroll_image(&self) -> String {
        format!(
            "[{},{}]",
            array_json(
                self.groups
                    .iter()
                    .map(|row| json_str(&row.source))
                    .collect()
            ),
            array_json(
                self.mapping_sources
                    .iter()
                    .map(|source| json_str(source))
                    .collect(),
            ),
        )
    }

    /// Retained `image(rows)` over the finance references.
    pub fn image(&self) -> String {
        array_json(vec![
            array_json(self.charts.iter().map(chart_json).collect()),
            array_json(self.accounts.iter().map(account_json).collect()),
            array_json(self.periods.iter().map(period_json).collect()),
            array_json(self.rates.iter().map(rate_json).collect()),
            array_json(self.money.iter().map(money_json).collect()),
            json_str(&self.payroll_image()),
        ])
    }
}

/// Retained `stamp(actor)`: header actor facts, authority/iam null on
/// this transport (see the lane report waiver).
pub fn stamp_json(actor: &PostingActor) -> String {
    format!(
        "[{},{},{},{},{},{},{},null,null]",
        json_str(actor.holding_id.as_deref().unwrap_or_default()),
        json_str(&actor.company_id),
        json_opt_str(&actor.branch_id),
        json_opt_str(&actor.department_id),
        json_str(&actor.user_id),
        json_str(&actor.assignment_id),
        json_str(&actor.role),
    )
}

/// Retained `contextKey(current, rows, payGroupId)`.
pub fn context_key(actor: &PostingActor, refs: &References, pay_group_id: &str) -> String {
    let preimage = format!(
        "[{},{},{}]",
        stamp_json(actor),
        json_str(pay_group_id),
        json_str(&refs.image()),
    );
    sha256_hex(&preimage)
}

/// Workflow ledger fingerprint (retained `replayCommand` digest over
/// the gateway-header actor shape).
pub fn fingerprint(
    actor: &PostingActor,
    operation: &str,
    record_id: &str,
    input_json: &str,
) -> String {
    sha256_hex(&format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":{},\"authority\":null,\"company\":{},\"branch\":{},\"department\":{},\"operation\":{},\"recordId\":{},\"input\":{}}}",
        json_str(&actor.user_id),
        json_str(&actor.assignment_id),
        json_str(&actor.role),
        json_str(&actor.company_id),
        json_opt_str(&actor.branch_id),
        json_opt_str(&actor.department_id),
        json_str(operation),
        json_str(record_id),
        input_json,
    ))
}

fn envelope_json(pay_group_id: &str, context_key: &str, input_json: String) -> String {
    format!(
        "{{\"payGroupId\":{},\"expectedVersion\":0,\"contextKey\":{},\"input\":{}}}",
        json_str(pay_group_id),
        json_str(context_key),
        input_json,
    )
}

/// Parsed chart envelope as retained JSON (fingerprint input).
pub fn chart_request_json(input: &ChartInput) -> String {
    envelope_json(
        &input.pay_group_id,
        &input.context_key,
        format!(
            "{{\"name\":{},\"baseCurrency\":{},\"accountingBasis\":{}}}",
            json_str(&input.name),
            json_str(&input.base_currency),
            json_str(&input.accounting_basis),
        ),
    )
}

/// Parsed account envelope as retained JSON (fingerprint input).
pub fn account_request_json(input: &AccountInput) -> String {
    let mut inner = format!(
        "{{\"chartId\":{},\"code\":{},\"name\":{},\"category\":{}",
        json_str(&input.chart_id),
        json_str(&input.code),
        json_str(&input.name),
        json_str(&input.category),
    );
    match &input.parent_id {
        None => {}
        Some(None) => inner.push_str(",\"parentId\":null"),
        Some(Some(parent)) => {
            inner.push_str(&format!(",\"parentId\":{}", json_str(parent)));
        }
    }
    if let Some(currency) = &input.currency {
        inner.push_str(&format!(",\"currency\":{}", json_str(currency)));
    }
    inner.push_str(&format!(
        ",\"isControl\":{},\"controlKind\":{}}}",
        input.is_control,
        json_str(&input.control_kind),
    ));
    envelope_json(&input.pay_group_id, &input.context_key, inner)
}

/// Parsed period envelope as retained JSON (fingerprint input).
pub fn period_request_json(input: &PeriodInput) -> String {
    envelope_json(
        &input.pay_group_id,
        &input.context_key,
        format!(
            "{{\"name\":{},\"startDate\":{},\"endDate\":{}}}",
            json_str(&input.name),
            json_str(&input.start_date),
            json_str(&input.end_date),
        ),
    )
}

/// Parsed rate envelope as retained JSON (fingerprint input).
pub fn rate_request_json(input: &RateInput) -> String {
    envelope_json(
        &input.pay_group_id,
        &input.context_key,
        format!(
            "{{\"currency\":{},\"effectiveDate\":{},\"currencyPerUsd\":{},\"note\":{}}}",
            json_str(&input.currency),
            json_str(&input.effective_date),
            json_str(&input.currency_per_usd),
            json_str(&input.note),
        ),
    )
}

/// Full parsed request as retained JSON (fingerprint input).
pub fn request_json(request: &PostingRequest) -> String {
    match request {
        PostingRequest::Chart(input) => chart_request_json(input),
        PostingRequest::Account(input) => account_request_json(input),
        PostingRequest::Period(input) => period_request_json(input),
        PostingRequest::Rate(input) => rate_request_json(input),
    }
}

/// Parsed confirmation as retained JSON (fingerprint input).
pub fn confirmation_json(input: &ConfirmationInput) -> String {
    format!(
        "{{\"kind\":{},\"request\":{}}}",
        json_str(&input.kind),
        request_json(&input.request),
    )
}

/// Parsed final-pay cancel input as retained JSON (fingerprint input).
pub fn final_pay_json(input: &FinalPayInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"expectedRunVersion\":{},\"expectedTaskVersion\":{},\"expectedCaseVersion\":{},\"reason\":{}}}",
        input.expected_version,
        input.expected_run_version,
        input.expected_task_version,
        input.expected_case_version,
        json_str(&input.reason),
    )
}

/// Parsed payslip-issue input as retained JSON (fingerprint input).
pub fn issue_json(input: &IssueInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        input.expected_version,
        json_str(&input.reason),
    )
}

/// Final-pay cancellation source image (retained
/// `FinalPayCancellationSource` plus computed money fence).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FinalPaySource {
    pub id: String,
    pub company_id: String,
    pub run_id: String,
    pub task_id: String,
    pub case_id: String,
    pub engagement_id: String,
    pub version: i64,
    pub run_version: i64,
    pub task_version: i64,
    pub case_version: i64,
    pub status: String,
    pub run_status: String,
    pub mode: String,
    pub prepared_by: String,
    pub assignee_id: Option<String>,
    pub task_status: String,
    pub case_status: String,
    pub clearance_type: Option<String>,
    pub reviewed: bool,
    pub original_preparation: bool,
    pub original_parent_cancellation: bool,
    pub no_money_effects: bool,
    pub preparation_image: String,
    pub run_image: String,
    pub task_image: String,
    pub case_image: String,
    pub engagement_image: String,
    pub children_image: String,
    pub events_image: String,
    pub finance_image: String,
    pub image: String,
}

const UNPOSTED_RUN: [&str; 4] = ["draft", "calculating", "failed", "preview"];

/// Retained `finalPayCancellationBlocker` order.
pub fn final_pay_blocker(source: &FinalPaySource) -> Option<&'static str> {
    if source.status == "cancelled" {
        return Some("already-cancelled");
    }
    if source.case_status != "cancelled" || source.task_status != "cancelled" {
        return Some("parent-active");
    }
    if !UNPOSTED_RUN.contains(&source.run_status.as_str())
        || source.reviewed
        || !source.no_money_effects
    {
        return Some("run-reviewed");
    }
    if source.status != "prepared"
        || source.mode != "final_pay"
        || source.clearance_type.as_deref() != Some("payroll")
        || !source.original_preparation
        || !source.original_parent_cancellation
    {
        return Some("source-unavailable");
    }
    None
}

pub fn final_pay_changed() -> BusinessError {
    err(
        FailureKind::Conflict,
        "FINAL_PAY_CANCELLATION_SOURCE_CHANGED",
        "The original final-pay preparation, cancelled case/task or money evidence changed. Reload its current source.",
    )
}

/// Issuable run projection (`payslip_issuable_run` consumed columns).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IssuableRun {
    pub revision: i64,
    pub version: i64,
    pub mode: String,
    pub period_start: String,
    pub period_end: String,
    pub pay_date: String,
    pub currency: String,
    pub input_digest: Option<String>,
}

/// Issuable item projection (`payslip_issuable_items`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct IssuableItem {
    pub id: String,
    pub engagement_id: String,
    pub person_id: String,
    pub recipient_user_id: Option<String>,
    pub input_snapshot_json: String,
    pub result_json: String,
    pub gross_minor: i64,
    pub deductions_minor: i64,
    pub employer_cost_minor: i64,
    pub net_minor: i64,
}

/// Retained `minorToDecimal(value)` at scale 2.
pub fn minor_to_decimal(value: i64) -> String {
    let negative = value < 0;
    let absolute = (value as i128).unsigned_abs();
    format!(
        "{}{}.{:02}",
        if negative { "-" } else { "" },
        absolute / 100,
        absolute % 100,
    )
}

/// Retained `escaped(value)` HTML escaping.
pub fn escaped(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn json_field<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key)
}

fn json_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => {
            serde_json::to_string(value).unwrap_or_default()
        }
    }
}

fn json_number(value: &Value) -> i64 {
    value.as_i64().unwrap_or(0)
}

/// Retained payslip source digest preimage digest.
pub fn payslip_source_digest(
    run_input_digest: &str,
    item_id: &str,
    input_snapshot_json: &str,
    result_json: &str,
) -> String {
    sha256_hex(&format!(
        "{{\"runInputDigest\":{},\"itemId\":{},\"input\":{},\"result\":{}}}",
        json_str(run_input_digest),
        json_str(item_id),
        json_str(input_snapshot_json),
        json_str(result_json),
    ))
}

/// Retained `render(snapshot)` payslip HTML (snapshot fields in the
/// retained order; `input`/`result` are the parsed retained rows).
#[allow(clippy::too_many_arguments)]
pub fn render_payslip(
    company_name: &str,
    employee_name: &str,
    job_title: &str,
    person_id: &str,
    run_id: &str,
    revision: i64,
    mode: &str,
    period_start: &str,
    period_end: &str,
    pay_date: &str,
    currency: &str,
    journal_id: &str,
    gross_minor: i64,
    deductions_minor: i64,
    net_minor: i64,
    result: &Value,
    statutory: bool,
    source_digest: &str,
) -> (String, String) {
    let explanation = json_field(result, "explanation")
        .cloned()
        .unwrap_or(Value::Null);
    let components: Vec<Value> = explanation
        .get("components")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let money = |value: i64| format!("{} {}", escaped(currency), minor_to_decimal(value));
    let component_rows: Vec<String> = components
        .iter()
        .filter(|item| json_field(item, "includedInTotals") != Some(&Value::Bool(false)))
        .map(|item| {
            format!(
                "<tr><td>{}</td><td>{}</td><td class=\"amount\">{}</td></tr>",
                escaped(&json_text(
                    json_field(item, "label").unwrap_or(&Value::Null)
                )),
                escaped(&json_text(json_field(item, "kind").unwrap_or(&Value::Null))),
                money(json_number(
                    json_field(item, "amountMinor").unwrap_or(&Value::Null)
                )),
            )
        })
        .collect();
    let statutory_value = json_field(result, "statutory");
    let statutory_note = if statutory {
        let adapter = statutory_value
            .and_then(|v| json_field(v, "adapterId"))
            .map(json_text)
            .unwrap_or_default();
        let digest = statutory_value
            .and_then(|v| json_field(v, "sourceDigest"))
            .map(json_text)
            .unwrap_or_default();
        format!(
            "<p>Dated Thai payroll calculation · {} · source {}. Independently reviewed employee evidence; engineering verification, external certification separately reported.</p>",
            escaped(&adapter),
            escaped(&digest),
        )
    } else {
        format!(
            "<p>Company payroll calculation · {}. This record does not assert Thai statutory adapter validation.</p>",
            escaped(mode),
        )
    };
    let ytd = statutory_value
        .and_then(|v| json_field(v, "input"))
        .map(|input| {
            format!(
                "<p>Taxable income before this pay: {} · tax withheld before this pay: {}</p>",
                money(json_number(
                    json_field(input, "taxablePaidBeforeMinor").unwrap_or(&Value::Null),
                )),
                money(json_number(
                    json_field(input, "taxWithheldBeforeMinor").unwrap_or(&Value::Null),
                )),
            )
        })
        .unwrap_or_default();
    let base_wages = gross_minor
        - components
            .iter()
            .filter(|item| json_field(item, "kind") == Some(&Value::String("earning".to_owned())))
            .map(|item| json_number(json_field(item, "amountMinor").unwrap_or(&Value::Null)))
            .sum::<i64>();
    let regular = json_field(&explanation, "regularHours")
        .map(json_text)
        .unwrap_or_default();
    let overtime_hours = json_field(&explanation, "overtimeHours")
        .map(json_text)
        .unwrap_or_default();
    let overtime_pay =
        json_number(json_field(&explanation, "overtimeMinor").unwrap_or(&Value::Null));
    let html = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><title>Payslip {} {}</title><style>@page{{size:A4;margin:18mm}}body{{font:14px Arial,sans-serif;color:#14202d;max-width:760px;margin:24px auto}}h1{{font-size:26px}}h2{{font-size:18px}}table{{border-collapse:collapse;width:100%;margin:20px 0}}th,td{{padding:8px;border-bottom:1px solid #ccd2da;text-align:left}}.amount{{text-align:right}}small{{overflow-wrap:anywhere;color:#465566}}footer{{margin-top:24px}}</style></head><body><h1>Employee payslip / สลิปเงินเดือน</h1><h2>{}</h2><p>{} · {}</p><p>Work period {} to {} · pay date {} · revision {}</p><table><thead><tr><th>Calculation</th><th>Type</th><th class=\"amount\">Amount</th></tr></thead><tbody><tr><td>Base wages and overtime</td><td>Earning</td><td class=\"amount\">{}</td></tr>{}<tr><th>Gross pay</th><td></td><th class=\"amount\">{}</th></tr><tr><th>Employee deductions</th><td></td><th class=\"amount\">{}</th></tr><tr><th>Net payable</th><td></td><th class=\"amount\">{}</th></tr></tbody></table><p>Regular hours {} · overtime hours {} · overtime pay {}</p>{}{}<p>Issued from independently posted payroll. Bank delivery is shown separately in the current payment record.</p><footer><small>Run {} · employee {} · journal {}<br>Immutable source SHA256 {}</small></footer></body></html>",
        escaped(employee_name),
        escaped(pay_date),
        escaped(company_name),
        escaped(employee_name),
        escaped(job_title),
        escaped(period_start),
        escaped(period_end),
        escaped(pay_date),
        revision,
        money(base_wages),
        component_rows.join(""),
        money(gross_minor),
        money(deductions_minor),
        money(net_minor),
        escaped(&regular),
        escaped(&overtime_hours),
        money(overtime_pay),
        statutory_note,
        ytd,
        escaped(run_id),
        escaped(person_id),
        escaped(journal_id),
        escaped(source_digest),
    );
    let checksum = sha256_hex(&html);
    (html, checksum)
}

/// Retained payslip snapshot JSON (retained key order).
#[allow(clippy::too_many_arguments)]
pub fn payslip_snapshot_json(
    company_id: &str,
    company_name: &str,
    person_id: &str,
    engagement_id: &str,
    employee_name: &str,
    job_title: &str,
    run_id: &str,
    revision: i64,
    run_version: i64,
    mode: &str,
    period_start: &str,
    period_end: &str,
    pay_date: &str,
    currency: &str,
    input_digest: &str,
    journal_id: &str,
    issued_at: i64,
    gross_minor: i64,
    deductions_minor: i64,
    employer_cost_minor: i64,
    net_minor: i64,
    input: &Value,
    result: &Value,
    statutory: bool,
    source_digest: &str,
) -> String {
    format!(
        "{{\"schema\":\"payroll.payslip.v1\",\"company\":{{\"id\":{},\"name\":{}}},\"employee\":{{\"personId\":{},\"engagementId\":{},\"name\":{},\"jobTitle\":{}}},\"run\":{{\"id\":{},\"revision\":{},\"version\":{},\"mode\":{},\"periodStart\":{},\"periodEnd\":{},\"payDate\":{},\"currency\":{},\"inputDigest\":{},\"journalId\":{},\"issuedAt\":{}}},\"grossMinor\":{},\"deductionsMinor\":{},\"employerCostMinor\":{},\"netMinor\":{},\"input\":{},\"result\":{},\"statutory\":{},\"sourceDigest\":{}}}",
        json_str(company_id),
        json_str(company_name),
        json_str(person_id),
        json_str(engagement_id),
        json_str(employee_name),
        json_str(job_title),
        json_str(run_id),
        revision,
        run_version,
        json_str(mode),
        json_str(period_start),
        json_str(period_end),
        json_str(pay_date),
        json_str(currency),
        json_str(input_digest),
        json_str(journal_id),
        issued_at,
        gross_minor,
        deductions_minor,
        employer_cost_minor,
        net_minor,
        serde_json::to_string(input).unwrap_or_else(|_| "null".to_owned()),
        serde_json::to_string(result).unwrap_or_else(|_| "null".to_owned()),
        statutory,
        json_str(source_digest),
    )
}

pub fn pay_group_not_found() -> BusinessError {
    err(
        FailureKind::NotFound,
        "PAY_GROUP_NOT_FOUND",
        "Select an active original Company pay group.",
    )
}

pub fn chart_currency(message: &'static str) -> BusinessError {
    BusinessError::invalid("PAYROLL_CHART_CURRENCY", message)
}

pub fn account_invalid() -> BusinessError {
    BusinessError::invalid(
        "PAYROLL_ACCOUNT_INVALID",
        "Use the original Company chart, currency and same-chart parent.",
    )
}

pub fn chart_not_found() -> BusinessError {
    err(FailureKind::NotFound, "CHART_NOT_FOUND", "Chart not found.")
}

pub fn invalid_period() -> BusinessError {
    BusinessError::invalid(
        "INVALID_PERIOD",
        "Period end must be on or after its start.",
    )
}

pub fn invalid_fx_rate() -> BusinessError {
    BusinessError::invalid("INVALID_FX_RATE", "The manual rate must be positive.")
}

pub fn confirmation_not_found() -> BusinessError {
    err(
        FailureKind::NotFound,
        "PAYROLL_POSTING_CONFIRMATION_NOT_FOUND",
        "The original Payroll prerequisite receipt is unavailable.",
    )
}

pub fn final_pay_not_found() -> BusinessError {
    err(
        FailureKind::NotFound,
        "FINAL_PAY_PREPARATION_NOT_FOUND",
        "The assigned final-pay preparation was not found.",
    )
}

pub fn final_pay_versions_changed() -> BusinessError {
    err(
        FailureKind::Conflict,
        "FINAL_PAY_CANCELLATION_SOURCE_CHANGED",
        "Review the current preparation, run, clearance task and lifecycle case versions.",
    )
}

pub fn final_pay_unavailable(blocker: &str) -> BusinessError {
    err(
        FailureKind::Conflict,
        "FINAL_PAY_CANCELLATION_UNAVAILABLE",
        if blocker == "parent-active" {
            "Only a final-pay preparation whose original lifecycle case and clearance task were normally cancelled can be closed."
        } else {
            "Reviewed, posted or otherwise unsettled final pay cannot use this cancellation."
        },
    )
}

pub fn final_pay_schema_required() -> BusinessError {
    err(
        FailureKind::Unavailable,
        "FINAL_PAY_CANCELLATION_SCHEMA_REQUIRED",
        "The reviewed final-pay cancellation schema is required.",
    )
}

pub fn cancellation_forbidden() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "PAYROLL_CANCELLATION_FORBIDDEN",
        "The current Company role does not permit Payroll preparation.",
    )
}

pub fn payslip_not_found_role() -> BusinessError {
    err(
        FailureKind::NotFound,
        "PAYSLIP_NOT_FOUND",
        "The retained employee payslip is unavailable in this work role.",
    )
}

pub fn payslip_not_found_grant() -> BusinessError {
    err(
        FailureKind::NotFound,
        "PAYSLIP_NOT_FOUND",
        "The retained employee payslip is unavailable under your current grant.",
    )
}

pub fn payslip_changed_posting() -> BusinessError {
    err(
        FailureKind::Conflict,
        "PAYSLIP_SOURCE_CHANGED",
        "Reload the independently posted payroll revision.",
    )
}

pub fn payslip_changed_identity() -> BusinessError {
    err(
        FailureKind::Conflict,
        "PAYSLIP_SOURCE_CHANGED",
        "The employee identity and exact totals must match the retained payroll input.",
    )
}

pub fn payslip_not_postable() -> BusinessError {
    err(
        FailureKind::Conflict,
        "PAYSLIP_SOURCE_NOT_POSTABLE",
        "A retained payroll calculation and independent approval are required before issuing employee slips.",
    )
}

pub fn payslip_empty() -> BusinessError {
    err(
        FailureKind::Conflict,
        "PAYSLIP_SOURCE_EMPTY",
        "The posted run needs calculated employee items.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn actor() -> PostingActor {
        PostingActor {
            company_id: "co".to_owned(),
            holding_id: Some("holding-1".to_owned()),
            user_id: "user-1".to_owned(),
            assignment_id: "grant-1".to_owned(),
            role: "finance_writer".to_owned(),
            permissions: Vec::new(),
            branch_id: None,
            department_id: None,
        }
    }

    #[test]
    fn context_key_matches_retained_image_pin() {
        let refs = References::default();
        assert_eq!(
            context_key(&actor(), &refs, "grp-1"),
            "cf8963bbbabb9915d6707470443c2cd7ed2a3d2d7eeba11125a8687478b1292c"
        );
    }

    #[test]
    fn fingerprint_matches_workflow_digest_pin() {
        let mut header_actor = actor();
        header_actor.company_id = "acme-co".to_owned();
        header_actor.assignment_id = "assign-1".to_owned();
        header_actor.role = "payroll".to_owned();
        let input = ChartInput {
            pay_group_id: "grp-1".to_owned(),
            context_key: "a".repeat(64),
            name: "Main chart".to_owned(),
            base_currency: "THB".to_owned(),
            accounting_basis: "IFRS".to_owned(),
        };
        assert_eq!(
            fingerprint(
                &header_actor,
                OP_CHART,
                "chart-123",
                &chart_request_json(&input),
            ),
            "b26604cbe4885e733dfccfc8e39a70b6177fffe096ccdf261fe0d9bece0d60e5"
        );
    }

    #[test]
    fn money_scale_gate_matches_retained_policy() {
        assert!(require_money_scale(None, "THB").is_ok());
        assert!(require_money_scale(None, "USD").is_ok());
        assert_eq!(
            require_money_scale(None, "JPY").unwrap_err().code,
            "FINANCE_CURRENCY_SCALE_UNSUPPORTED"
        );
        assert_eq!(
            require_money_scale(None, "XXX").unwrap_err().code,
            "CURRENCY_SCALE_REQUIRED"
        );
        assert!(require_money_scale(Some(2), "XXX").is_ok());
        assert_eq!(
            require_money_scale(None, "ZZZ").unwrap_err().code,
            "CURRENCY_SCALE_REQUIRED"
        );
    }

    #[test]
    fn chart_parse_is_strict_with_defaults() {
        let ok = parse_chart(&json!({
            "payGroupId": " grp-1 ",
            "expectedVersion": 0,
            "contextKey": "a".repeat(64),
            "input": {"name": " Main chart ", "baseCurrency": "thb"}
        }))
        .unwrap();
        assert_eq!(ok.pay_group_id, "grp-1");
        assert_eq!(ok.base_currency, "THB");
        assert_eq!(ok.accounting_basis, "IFRS");

        let extra = parse_chart(&json!({
            "payGroupId": "grp-1", "expectedVersion": 0,
            "contextKey": "a".repeat(64),
            "input": {"name": "Main", "baseCurrency": "THB", "surprise": 1}
        }))
        .unwrap_err();
        assert_eq!(extra.code, "VALIDATION_FAILED");

        let versioned = parse_chart(&json!({
            "payGroupId": "grp-1", "expectedVersion": 1,
            "contextKey": "a".repeat(64),
            "input": {"name": "Main", "baseCurrency": "THB"}
        }))
        .unwrap_err();
        assert_eq!(versioned.code, "VALIDATION_FAILED");
    }

    #[test]
    fn account_parse_keeps_retained_superrefine_texts() {
        let bank = parse_account(&json!({
            "payGroupId": "grp-1", "expectedVersion": 0,
            "contextKey": "a".repeat(64),
            "input": {"chartId": "chart-1", "code": "1000", "name": "Bank",
                      "category": "expense", "controlKind": "bank"}
        }))
        .unwrap_err();
        assert_eq!(bank.message, "A Payroll bank account must be an asset.");

        let control = parse_account(&json!({
            "payGroupId": "grp-1", "expectedVersion": 0,
            "contextKey": "a".repeat(64),
            "input": {"chartId": "chart-1", "code": "1000", "name": "Cash",
                      "category": "asset", "isControl": true}
        }))
        .unwrap_err();
        assert_eq!(
            control.message,
            "Use an ordinary non-control Payroll expense, liability or advance account."
        );
    }

    #[test]
    fn rate_and_final_pay_parses_match_schemas() {
        assert!(
            parse_rate(&json!({
                "payGroupId": "grp-1", "expectedVersion": 0,
                "contextKey": "a".repeat(64),
                "input": {"currency": "USD", "effectiveDate": "2026-01-01", "currencyPerUsd": "1"}
            }))
            .is_err()
        );
        let rate = parse_rate(&json!({
            "payGroupId": "grp-1", "expectedVersion": 0,
            "contextKey": "a".repeat(64),
            "input": {"currency": "THB", "effectiveDate": "2026-01-01", "currencyPerUsd": "35.5"}
        }))
        .unwrap();
        assert_eq!(rate.note, "");

        let cancel = parse_final_pay(&json!({
            "expectedVersion": 1, "expectedRunVersion": 2,
            "expectedTaskVersion": 3, "expectedCaseVersion": 4,
            "reason": "  cancelled by owner request  "
        }))
        .unwrap();
        assert_eq!(cancel.reason, "cancelled by owner request");
        assert!(
            parse_final_pay(&json!({
                "expectedVersion": 1, "expectedRunVersion": 2,
                "expectedTaskVersion": 3, "expectedCaseVersion": 4,
                "reason": "short"
            }))
            .is_err()
        );
    }

    #[test]
    fn blocker_order_matches_retained_application() {
        let mut source = FinalPaySource {
            id: "prep-1".to_owned(),
            company_id: "co".to_owned(),
            run_id: "run-1".to_owned(),
            task_id: "task-1".to_owned(),
            case_id: "case-1".to_owned(),
            engagement_id: "eng-1".to_owned(),
            version: 1,
            run_version: 1,
            task_version: 1,
            case_version: 1,
            status: "prepared".to_owned(),
            run_status: "draft".to_owned(),
            mode: "final_pay".to_owned(),
            prepared_by: "user-1".to_owned(),
            assignee_id: None,
            task_status: "cancelled".to_owned(),
            case_status: "cancelled".to_owned(),
            clearance_type: Some("payroll".to_owned()),
            reviewed: false,
            original_preparation: true,
            original_parent_cancellation: true,
            no_money_effects: true,
            preparation_image: "{}".to_owned(),
            run_image: "{}".to_owned(),
            task_image: "{}".to_owned(),
            case_image: "{}".to_owned(),
            engagement_image: "{}".to_owned(),
            children_image: "{}".to_owned(),
            events_image: "{}".to_owned(),
            finance_image: "{}".to_owned(),
            image: "[]".to_owned(),
        };
        assert_eq!(final_pay_blocker(&source), None);
        source.status = "cancelled".to_owned();
        assert_eq!(final_pay_blocker(&source), Some("already-cancelled"));
        source.status = "prepared".to_owned();
        source.task_status = "open".to_owned();
        assert_eq!(final_pay_blocker(&source), Some("parent-active"));
    }
}
