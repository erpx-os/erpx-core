//! Pure DTOs, schema gates and decision order for the payroll
//! advance writes `requestPayrollAdvance` and
//! `decidePayrollAdvance` (retained application
//! `application/people-payroll.ts`, schemas
//! `domain/people-payroll.ts`). No I/O here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const OP_REQUEST: &str = "people.payroll.advance.request";
pub const MAX_BODY: usize = 64 * 1024;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AdvanceActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl AdvanceActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// Retained `samePerson(actor, userId)` over the header actor.
    pub fn same_person(&self, user_id: &str) -> bool {
        self.user_id == user_id
    }
}

/// Parsed `payrollAdvanceRequestSchema` (non-strict; currency
/// uppercased, reason trimmed by zod transforms).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RequestInput {
    pub engagement_id: String,
    pub amount: String,
    pub installment_count: i64,
    pub first_deduction_period: String,
    pub currency: String,
    pub reason: String,
}

/// Parsed `payrollAdvanceDecisionSchema` (non-strict).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecisionInput {
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RequestResult {
    pub id: String,
    #[serde(rename = "engagementId")]
    pub engagement_id: String,
    #[serde(rename = "personId")]
    pub person_id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "amountMinor")]
    pub amount_minor: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DecisionResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// `people_payroll_rd_payroll_advance_request_engagement`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EngagementRow {
    pub id: String,
    pub currency: String,
    pub status: String,
    pub pay_group_id: Option<String>,
    pub person_id: String,
    pub user_id: Option<String>,
}

/// `people_payroll_rd_payroll_advance_row`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AdvanceRow {
    pub status: String,
    pub version: i64,
    pub requested_by: String,
    pub amount_minor: i64,
    pub installment_count: i64,
    pub first_deduction_period: String,
}

/// One staged repayment installment (retained stmt 26 binds).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Repayment {
    pub sequence: i64,
    pub period_start: String,
    pub period_end: String,
    pub amount_minor: i64,
}

/// One composition-staged statement (notification binding).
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
        "PEOPLE_PAYROLL_ADVANCES_UNAVAILABLE",
        "The native People Payroll advance service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_ADVANCES_CONFIG_INVALID",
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

pub fn require_permission(actor: &AdvanceActor, permission: &str) -> Result<(), BusinessError> {
    if !actor.has(permission) {
        return Err(permission_required());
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

/// Strict ISO calendar date (`z.string().date()` shape).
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

pub fn sha256_hex(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

pub fn request_hash(
    actor: &AdvanceActor,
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

/// Zod integer acceptance (`z.number().int()`): JSON integers and
/// integral floats within the safe range.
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

/// Retained parse for `payrollAdvanceRequestSchema`.
pub fn parse_request(body: &Value) -> Result<RequestInput, BusinessError> {
    let message = "Use the exact payroll advance fields with valid values.";
    let object = body.as_object().ok_or_else(|| validation(message))?;
    let engagement_id = object
        .get("engagementId")
        .and_then(Value::as_str)
        .filter(|raw| !raw.is_empty())
        .ok_or_else(|| validation(message))?;
    let amount = object
        .get("amount")
        .and_then(Value::as_str)
        .filter(|raw| {
            let valid_digits =
                |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
            match raw.split_once('.') {
                Some((whole, frac)) => {
                    valid_digits(whole)
                        && (1..=2).contains(&frac.len())
                        && frac.bytes().all(|b| b.is_ascii_digit())
                }
                None => valid_digits(raw),
            }
        })
        .ok_or_else(|| validation(message))?;
    let installment_count = object
        .get("installmentCount")
        .and_then(int_value)
        .filter(|count| (1..=24).contains(count))
        .ok_or_else(|| validation(message))?;
    let first_deduction_period = object
        .get("firstDeductionPeriod")
        .and_then(Value::as_str)
        .filter(|raw| valid_iso_date(raw))
        .ok_or_else(|| validation(message))?;
    let currency_raw = object
        .get("currency")
        .and_then(Value::as_str)
        .filter(|raw| raw.len() == 3)
        .ok_or_else(|| validation(message))?;
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|raw| (3..=2000).contains(&raw.chars().count()))
        .ok_or_else(|| validation(message))?;
    Ok(RequestInput {
        engagement_id: engagement_id.to_owned(),
        amount: amount.to_owned(),
        installment_count,
        first_deduction_period: first_deduction_period.to_owned(),
        currency: currency_raw.to_uppercase(),
        reason: reason.to_owned(),
    })
}

pub fn request_input_json(input: &RequestInput) -> String {
    format!(
        "{{\"engagementId\":{},\"amount\":{},\"installmentCount\":{},\"firstDeductionPeriod\":{},\"currency\":{},\"reason\":{}}}",
        quoted(&input.engagement_id),
        quoted(&input.amount),
        input.installment_count,
        quoted(&input.first_deduction_period),
        quoted(&input.currency),
        quoted(&input.reason),
    )
}

/// Retained parse for `payrollAdvanceDecisionSchema`.
pub fn parse_decision(body: &Value) -> Result<DecisionInput, BusinessError> {
    let message = "Use the exact payroll advance decision fields with valid values.";
    let object = body.as_object().ok_or_else(|| validation(message))?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(positive)
        .ok_or_else(|| validation(message))?;
    let action = object
        .get("action")
        .and_then(Value::as_str)
        .filter(|raw| matches!(*raw, "approve" | "reject" | "cancel"))
        .ok_or_else(|| validation(message))?;
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|raw| (3..=2000).contains(&raw.chars().count()))
        .ok_or_else(|| validation(message))?;
    Ok(DecisionInput {
        expected_version,
        action: action.to_owned(),
        reason: reason.to_owned(),
    })
}

pub fn decision_input_json(input: &DecisionInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"action\":{},\"reason\":{}}}",
        input.expected_version,
        quoted(&input.action),
        quoted(&input.reason),
    )
}

pub fn decide_operation(action: &str) -> String {
    format!("people.payroll.advance.{action}")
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

fn parse_ymd(value: &str) -> (i64, i64, i64) {
    (
        value[0..4].parse().unwrap_or(0),
        value[5..7].parse().unwrap_or(0),
        value[8..10].parse().unwrap_or(0),
    )
}

fn format_ymd(year: i64, month: i64, day: i64) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

/// JS `Date.setUTCMonth` overflow semantics (day spills into the
/// following month when it exceeds the target month length).
fn add_months_js(first: &str, months: i64) -> String {
    let (year, month, day) = parse_ymd(first);
    let total = year * 12 + (month - 1) + months;
    let target_year = total.div_euclid(12);
    let target_month = total.rem_euclid(12) + 1;
    let days = days_from_civil(target_year, target_month, 1) + (day - 1);
    let (y, m, d) = civil_from_days(days);
    format_ymd(y, m, d)
}

/// Retained `advancePeriodStart(first, months)`.
pub fn advance_period_start(first: &str, months: i64) -> String {
    add_months_js(first, months)
}

/// Retained `advancePeriodEnd(first, months)`: add `months + 1`,
/// then `setUTCDate(0)` (last day of the preceding month).
pub fn advance_period_end(first: &str, months: i64) -> String {
    let shifted = add_months_js(first, months + 1);
    let (year, month, _) = parse_ymd(&shifted);
    let days = days_from_civil(year, month, 1) - 1;
    let (y, m, d) = civil_from_days(days);
    format_ymd(y, m, d)
}

/// Retained approval repayment split (remainder-first pennies).
pub fn repayment_plan(row: &AdvanceRow) -> Vec<Repayment> {
    let total = row.amount_minor;
    let count = row.installment_count;
    if count <= 0 {
        return Vec::new();
    }
    let base = total.div_euclid(count);
    let remainder = total.rem_euclid(count);
    let mut plan = Vec::with_capacity(count as usize);
    for index in 0..count {
        plan.push(Repayment {
            sequence: index + 1,
            period_start: advance_period_start(&row.first_deduction_period, index),
            period_end: advance_period_end(&row.first_deduction_period, index),
            amount_minor: base + if index < remainder { 1 } else { 0 },
        });
    }
    plan
}

/// Retained request-event evidence JSON (key order preserved).
pub fn request_event_json(input: &RequestInput, amount_minor: i64) -> String {
    format!(
        "{{\"amountMinor\":{},\"installmentCount\":{},\"firstDeductionPeriod\":{},\"currency\":{},\"reason\":{}}}",
        amount_minor,
        input.installment_count,
        quoted(&input.first_deduction_period),
        quoted(&input.currency),
        quoted(&input.reason),
    )
}

/// Retained decision-event evidence JSON.
pub fn decision_event_json(reason: &str, status: &str) -> String {
    format!(
        "{{\"reason\":{},\"status\":{}}}",
        quoted(reason),
        quoted(status)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn request_parse_transforms_currency_and_reason() {
        let parsed = parse_request(&json!({
            "engagementId":"eng-1","amount":"1200.00","installmentCount":3,
            "firstDeductionPeriod":"2026-10-01","currency":"thb","reason":"  advance please  "
        }))
        .unwrap();
        assert_eq!(parsed.currency, "THB");
        assert_eq!(parsed.reason, "advance please");
        assert_eq!(decimal_to_minor(&parsed.amount), Some(120000));
        assert!(
            parse_request(&json!({
                "engagementId":"e","amount":"1.234","installmentCount":1,
                "firstDeductionPeriod":"2026-10-01","currency":"THB","reason":"advance"
            }))
            .is_err()
        );
    }

    #[test]
    fn decimal_minor_edges() {
        assert_eq!(decimal_to_minor("0"), Some(0));
        assert_eq!(decimal_to_minor("10.5"), Some(1050));
        assert_eq!(decimal_to_minor("10.500"), Some(1050));
        assert_eq!(decimal_to_minor("10.501"), None);
        assert_eq!(decimal_to_minor("-3.25"), Some(-325));
        assert_eq!(decimal_to_minor("abc"), None);
    }

    #[test]
    fn period_math_matches_js_dates() {
        assert_eq!(advance_period_start("2026-10-01", 0), "2026-10-01");
        assert_eq!(advance_period_start("2026-10-01", 2), "2026-12-01");
        assert_eq!(advance_period_end("2026-10-01", 0), "2026-10-31");
        assert_eq!(advance_period_end("2026-10-01", 2), "2026-12-31");
        // JS overflow: Jan 31 + 1 month rolls to Mar 3 (2026).
        assert_eq!(advance_period_start("2026-01-31", 1), "2026-03-03");
        assert_eq!(advance_period_end("2026-01-31", 1), "2026-02-28");
    }

    #[test]
    fn repayment_split_remainder_first() {
        let row = AdvanceRow {
            status: "pending".into(),
            version: 1,
            requested_by: "user-1".into(),
            amount_minor: 100,
            installment_count: 3,
            first_deduction_period: "2026-10-01".into(),
        };
        let plan = repayment_plan(&row);
        assert_eq!(plan.len(), 3);
        assert_eq!(plan[0].amount_minor, 34);
        assert_eq!(plan[2].amount_minor, 33);
        assert_eq!(plan[1].period_start, "2026-11-01");
        assert_eq!(plan[1].period_end, "2026-11-30");
    }
}
