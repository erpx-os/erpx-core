//! Pure DTOs, schema gates and decision order for the payroll
//! recovery writes `requestPayrollRecovery`,
//! `consentPayrollRecovery`, `reviewPayrollRecovery` and
//! `recognizePayrollRecovery` (retained application
//! `application/payroll-recoveries.ts`, schemas and policy
//! `domain/payroll-recoveries.ts`). No I/O here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const OP_REQUEST: &str = "people.payroll-recovery.request";
pub const OP_CONSENT: &str = "people.payroll-recovery.consent";
pub const OP_REVIEW: &str = "people.payroll-recovery.review";
pub const OP_RECOGNIZE: &str = "people.payroll-recovery.recognize";
pub const MAX_BODY: usize = 64 * 1024;

pub const POLICY_VERSION: &str = "TH-recovery-2026-10-03-r1";
pub const POLICY_EFFECTIVE_FROM: &str = "2026-01-01";
pub const POLICY_EFFECTIVE_TO: &str = "2026-12-31";
pub const POLICY_INDIVIDUAL_BPS: i128 = 1000;
#[cfg(test)]
pub const POLICY_AGGREGATE_BPS: i128 = 2000;

/// Exact `JSON.stringify(payrollRecoveryPolicy)` output (retained
/// `domain/payroll-recoveries.ts` object, key order preserved).
pub const POLICY_JSON: &str = "{\"version\":\"TH-recovery-2026-10-03-r1\",\"observedOn\":\"2026-10-03\",\"effectiveFrom\":\"2026-01-01\",\"effectiveTo\":\"2026-12-31\",\"currency\":\"THB\",\"individualDeductionBps\":1000,\"aggregateNonStatutoryDeductionBps\":2000,\"requireSpecificEmployeeAgreement\":true,\"requireIndependentLawfulBasisReview\":true,\"automaticTaxRefund\":false,\"automaticContributionRefund\":false,\"sources\":[{\"url\":\"https://www.mol.go.th/wp-content/uploads/sites/2/1998/01/Labour_Protection_Act_BE2541.pdf\",\"sections\":\"76\u{2013}77\",\"page\":26,\"evidenceKind\":\"official-web-PDF-text-observed; raw PDF bytes unavailable to direct network client\"},{\"url\":\"https://ratchakitcha.soc.go.th/documents/89818.pdf\",\"sha256\":\"fc778c72608f6cf31dbc160d328653f7611e5f814f01c3c8e2c8750b010f662b\",\"evidenceKind\":\"Gazette amendment 9/2568 downloaded and visually reviewed; amendments do not alter sections 76\u{2013}77\"}]}";

/// Gateway-trusted actor for the recovery gates.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RecoveryActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl RecoveryActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// Retained `samePerson(actor, userId)` over the header actor
    /// (no IAM person-link set on this transport; see lane report).
    pub fn same_person(&self, user_id: &str) -> bool {
        self.user_id == user_id
    }
}

/// Parsed `payrollRecoveryRequestSchema` (strict; trims applied).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RequestInput {
    pub expected_version: i64,
    pub original_item_id: String,
    pub source_ref: String,
    pub amount_minor: i64,
    pub installment_count: i64,
    pub first_deduction_period: String,
    pub reason: String,
    pub evidence_ref: String,
}

/// Parsed `payrollRecoveryConsentSchema` (strict; trims applied).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConsentInput {
    pub expected_version: i64,
    pub action: String,
    pub signed_name: String,
    pub agreement_acknowledged: bool,
    pub reason: String,
}

/// Parsed `payrollRecoveryReviewSchema` (strict; trims applied).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReviewInput {
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
    pub legal_basis_ref: Option<String>,
    pub reviewed_permissibility: Option<bool>,
}

/// Parsed `payrollRecoveryRecognizeSchema` (strict; trim applied).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecognizeInput {
    pub expected_version: i64,
    pub entry_date: String,
    pub period_id: String,
    pub reason: String,
}

/// Retained request result: `{id,status,version,runId}` (201).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RequestResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "runId")]
    pub run_id: String,
}

/// Retained consent result:
/// `{id,status,version,agreementChecksum}` (null on decline).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ConsentResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "agreementChecksum")]
    pub agreement_checksum: Option<String>,
}

/// Retained review result: `{id,status,version}`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ReviewResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// Retained recognize result:
/// `{id,status,version,journalId,advanceId}`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RecognizeResult {
    pub id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "journalId")]
    pub journal_id: String,
    #[serde(rename = "advanceId")]
    pub advance_id: String,
}

/// `people_payroll_rd_recovery_row` projection (retained
/// `SELECT *`; only consumed columns projected).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecoveryRow {
    pub status: String,
    pub version: i64,
    pub employee_user_id: String,
    pub person_id: String,
    pub engagement_id: String,
    pub requested_by: String,
    pub reviewed_by: Option<String>,
    pub amount_minor: i64,
    pub installment_count: i64,
    pub first_deduction_period: String,
    pub reason: String,
    pub source_ref: String,
    pub original_run_id: String,
    pub original_item_id: String,
    pub source_snapshot_json: String,
    pub source_digest: String,
    pub policy_json: String,
    pub policy_digest: String,
    pub consent_at: Option<i64>,
    pub consent_sha256: Option<String>,
    pub journal_id: Option<String>,
    pub legal_basis_ref: Option<String>,
}

/// Posted original run/item pair (`originalSource` reads).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OriginRow {
    pub run_version: i64,
    pub run_period_end: String,
    pub run_pay_group_id: String,
    /// Raw `to_jsonb(r)::text` payloads (retained parse source).
    pub run_json: String,
    pub item_json: String,
    pub item_engagement_id: String,
    pub item_net_minor: i64,
    pub slips: Vec<SlipRow>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SlipRow {
    pub id: String,
    pub source_digest: Option<String>,
    pub export_sha256: Option<String>,
}

/// `people_payroll_rd_recovery_request_employee` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EmployeeRow {
    pub person_id: String,
    pub user_id: String,
    pub legal_name: String,
}

/// One settled paid row (`people_payroll_rd_recovery_request_paid`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PaidRow {
    pub batch_id: String,
    pub settlement_id: String,
    pub journal_id: Option<String>,
    pub reference: Option<String>,
    pub amount_minor: i64,
    pub settled_at: Option<String>,
}

/// `people_payroll_rd_recovery_recognize_mapping` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MappingRow {
    pub id: String,
    pub version: i64,
    pub chart_id: String,
    pub accounts_json: String,
}

/// One composition-staged statement (money/journal/feature ports).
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

/// Finance money-snapshot plan (`snapshotMoney` output).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MoneyPlan {
    pub currency_scale: i64,
    pub amount_units: String,
    pub usd_units: String,
    pub rate_id: Option<String>,
    pub used_latest_fallback: bool,
    pub captured_at: i64,
}

/// Finance journal lines (`prepareJournal` input line).
#[derive(Clone, Debug, Eq, PartialEq)]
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
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_RECOVERIES_UNAVAILABLE",
        "The native People Payroll recovery service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_RECOVERIES_CONFIG_INVALID",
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

/// Retained `authorize(actor, permission)` gate.
pub fn require_permission(actor: &RecoveryActor, permission: &str) -> Result<(), BusinessError> {
    if !actor.has(permission) {
        return Err(permission_required());
    }
    Ok(())
}

/// Retained `scope(actor)` gate (request/review/recognize).
pub fn require_company_scope(actor: &RecoveryActor) -> Result<(), BusinessError> {
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(err(
            FailureKind::Forbidden,
            "COMPANY_PAYROLL_SCOPE_REQUIRED",
            "Use a Company Payroll or Finance assignment.",
        ));
    }
    Ok(())
}

pub fn grant_revoked() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "PAYROLL_RECOVERY_GRANT_REVOKED",
        "Your current Company role no longer authorizes this recovery action.",
    )
}

pub fn recovery_not_found(message: &'static str) -> BusinessError {
    err(FailureKind::NotFound, "PAYROLL_RECOVERY_NOT_FOUND", message)
}

pub fn recovery_changed() -> BusinessError {
    err(
        FailureKind::Conflict,
        "PAYROLL_RECOVERY_CHANGED",
        "Reload the recovery and its agreement before deciding.",
    )
}

/// Retained row version gate.
pub fn evaluate_version(row: &RecoveryRow, expected: i64) -> Result<(), BusinessError> {
    if row.version != expected {
        return Err(recovery_changed());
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

/// Retained commit key gate (`nativePpLedgerCommit`):
/// `/^[a-zA-Z0-9:_.-]{8,180}$/`.
pub fn valid_commit_key(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
}

fn validation(message: &'static str) -> BusinessError {
    invalid("VALIDATION_FAILED", message)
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
    day <= days_in_month(year, month)
}

fn days_in_month(year: i64, month: u32) -> u32 {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    }
}

/// Retained `periodOffset(first, index, last)`: JS UTC month shift
/// (first always `-01`); `last` lands on that month's final day.
pub fn period_offset(first: &str, index: i64, last: bool) -> String {
    let year: i64 = first.get(0..4).and_then(|v| v.parse().ok()).unwrap_or(1970);
    let month: i64 = first.get(5..7).and_then(|v| v.parse().ok()).unwrap_or(1);
    let total = year * 12 + (month - 1) + index;
    let new_year = total.div_euclid(12);
    let new_month = (total.rem_euclid(12) + 1) as u32;
    let day = if last {
        days_in_month(new_year, new_month)
    } else {
        1
    };
    format!("{new_year:04}-{new_month:02}-{day:02}")
}

/// UTC calendar date (`YYYY-MM-DD`) for epoch milliseconds
/// (retained `new Date(ms).toISOString().slice(0,10)`).
pub fn date_of_ms(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    // Civil-from-days (Howard Hinnant algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    if month <= 2 {
        year += 1;
    }
    format!("{year:04}-{month:02}-{day:02}")
}

/// Retained `deductionCeiling(amountMinor, bps)` integer floor.
pub fn deduction_ceiling(amount_minor: i128, bps: i128) -> i128 {
    amount_minor * bps / 10_000
}

/// Retained `minorToDecimal(value)` at scale 2.
pub fn minor_to_decimal(value: i64) -> String {
    let negative = value < 0;
    let absolute = (value as i128).unsigned_abs();
    let whole = absolute / 100;
    let fraction = absolute % 100;
    format!("{}{whole}.{fraction:02}", if negative { "-" } else { "" })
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

/// Retained `consentDocument(row, name, userId, reason, at)`.
pub fn consent_document(
    row: &RecoveryRow,
    name: &str,
    user_id: &str,
    reason: &str,
    at: i64,
) -> String {
    format!(
        "<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Specific payroll recovery agreement</title><body><h1>Specific payroll recovery agreement / ข้อตกลงการคืนเงินค่าจ้าง</h1><p>Employee {} agrees to the specific net cash recovery THB {}, in {} monthly installments beginning {}. Each actual payroll deduction remains subject to the retained conservative policy limits.</p><p>Original paid run {} · employee item {} · source {}</p><p>{} · employee statement: {}</p><p>Authenticated employee acknowledgment: {} · signed name {} · UTC milliseconds {}.</p><p>Independent permissibility review and Finance recognition remain required. This internal agreement does not automatically amend statutory tax or contributions or assert external signature certification.</p><small>Immutable original source {} · reviewed policy {}</small></body></html>",
        escaped(name),
        minor_to_decimal(row.amount_minor),
        row.installment_count,
        escaped(&row.first_deduction_period),
        escaped(&row.original_run_id),
        escaped(&row.original_item_id),
        escaped(&row.source_ref),
        escaped(&row.reason),
        escaped(reason),
        escaped(user_id),
        escaped(name),
        at,
        escaped(&row.source_digest),
        escaped(&row.policy_digest),
    )
}

pub fn sha256_hex(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn quoted_opt(value: &Option<String>) -> String {
    match value {
        Some(text) => quoted(text),
        None => "null".to_owned(),
    }
}

/// Retained commit fingerprint (`nativePpLedgerCommit` hash input,
/// gateway-header actor shape as in the lifecycle writes slice;
/// role carried from the context header here).
pub fn request_hash(
    actor: &RecoveryActor,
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

const MAX_SAFE: i64 = 9_007_199_254_740_991;

fn positive_safe(value: &Value) -> Option<i64> {
    let number = if value.is_i64() || value.is_u64() {
        value.as_i64()?
    } else {
        return None;
    };
    ((1..=MAX_SAFE).contains(&number)).then_some(number)
}

fn int_range(value: &Value, min: i64, max: i64) -> Option<i64> {
    let number = if value.is_i64() || value.is_u64() {
        value.as_i64()?
    } else {
        return None;
    };
    ((min..=max).contains(&number)).then_some(number)
}

fn trimmed(value: &Value, min: usize, max: usize) -> Option<String> {
    let text = value.as_str()?.trim();
    ((min..=max).contains(&text.chars().count())).then(|| text.to_owned())
}

fn raw_string(value: &Value, min: usize, max: usize) -> Option<String> {
    let text = value.as_str()?;
    ((min..=max).contains(&text.chars().count())).then(|| text.to_owned())
}

/// `payrollRecoveryRequestSchema` parse (strict, retained parity).
pub fn parse_request(body: &Value) -> Result<RequestInput, BusinessError> {
    let message = "Use the exact payroll recovery fields with valid values.";
    let object = strict_object(
        body,
        &[
            "expectedVersion",
            "originalItemId",
            "sourceRef",
            "amountMinor",
            "installmentCount",
            "firstDeductionPeriod",
            "reason",
            "evidenceRef",
        ],
        message,
    )?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(positive_safe)
        .ok_or_else(|| validation(message))?;
    let original_item_id = object
        .get("originalItemId")
        .and_then(|v| raw_string(v, 1, usize::MAX))
        .ok_or_else(|| validation(message))?;
    let source_ref = object
        .get("sourceRef")
        .and_then(|v| trimmed(v, 8, 200))
        .ok_or_else(|| validation(message))?;
    let amount_minor = object
        .get("amountMinor")
        .and_then(positive_safe)
        .ok_or_else(|| validation(message))?;
    let installment_count = object
        .get("installmentCount")
        .and_then(|v| int_range(v, 1, 24))
        .ok_or_else(|| validation(message))?;
    let first_raw = object
        .get("firstDeductionPeriod")
        .and_then(Value::as_str)
        .filter(|raw| valid_iso_date(raw))
        .ok_or_else(|| validation(message))?;
    if !first_raw.ends_with("-01") {
        return Err(validation(
            "Use the first day of a monthly deduction period.",
        ));
    }
    let reason = object
        .get("reason")
        .and_then(|v| trimmed(v, 10, 2000))
        .ok_or_else(|| validation(message))?;
    let evidence_ref = object
        .get("evidenceRef")
        .and_then(|v| trimmed(v, 8, 2000))
        .ok_or_else(|| validation(message))?;
    Ok(RequestInput {
        expected_version,
        original_item_id,
        source_ref,
        amount_minor,
        installment_count,
        first_deduction_period: first_raw.to_owned(),
        reason,
        evidence_ref,
    })
}

/// `payrollRecoveryConsentSchema` parse (strict, retained parity).
pub fn parse_consent(body: &Value) -> Result<ConsentInput, BusinessError> {
    let message = "Use the exact payroll recovery consent fields with valid values.";
    let object = strict_object(
        body,
        &[
            "expectedVersion",
            "action",
            "signedName",
            "agreementAcknowledged",
            "reason",
        ],
        message,
    )?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(positive_safe)
        .ok_or_else(|| validation(message))?;
    let action = object
        .get("action")
        .and_then(Value::as_str)
        .filter(|raw| *raw == "consent" || *raw == "decline")
        .ok_or_else(|| validation(message))?;
    let signed_name = object
        .get("signedName")
        .and_then(|v| trimmed(v, 2, 200))
        .ok_or_else(|| validation(message))?;
    let agreement_acknowledged = object
        .get("agreementAcknowledged")
        .and_then(Value::as_bool)
        .ok_or_else(|| validation(message))?;
    let reason = object
        .get("reason")
        .and_then(|v| trimmed(v, 10, 2000))
        .ok_or_else(|| validation(message))?;
    Ok(ConsentInput {
        expected_version,
        action: action.to_owned(),
        signed_name,
        agreement_acknowledged,
        reason,
    })
}

/// `payrollRecoveryReviewSchema` parse (strict, retained parity).
pub fn parse_review(body: &Value) -> Result<ReviewInput, BusinessError> {
    let message = "Use the exact payroll recovery review fields with valid values.";
    let object = strict_object(
        body,
        &[
            "expectedVersion",
            "action",
            "reason",
            "legalBasisRef",
            "reviewedPermissibility",
        ],
        message,
    )?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(positive_safe)
        .ok_or_else(|| validation(message))?;
    let action = object
        .get("action")
        .and_then(Value::as_str)
        .filter(|raw| *raw == "approve" || *raw == "reject" || *raw == "cancel")
        .ok_or_else(|| validation(message))?;
    let reason = object
        .get("reason")
        .and_then(|v| trimmed(v, 10, 2000))
        .ok_or_else(|| validation(message))?;
    let legal_basis_ref = match object.get("legalBasisRef") {
        None => None,
        Some(value) => Some(trimmed(value, 8, 2000).ok_or_else(|| validation(message))?),
    };
    let reviewed_permissibility = match object.get("reviewedPermissibility") {
        None => None,
        Some(value) => Some(value.as_bool().ok_or_else(|| validation(message))?),
    };
    Ok(ReviewInput {
        expected_version,
        action: action.to_owned(),
        reason,
        legal_basis_ref,
        reviewed_permissibility,
    })
}

/// `payrollRecoveryRecognizeSchema` parse (strict, retained parity).
pub fn parse_recognize(body: &Value) -> Result<RecognizeInput, BusinessError> {
    let message = "Use the exact payroll recovery recognition fields with valid values.";
    let object = strict_object(
        body,
        &["expectedVersion", "entryDate", "periodId", "reason"],
        message,
    )?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(positive_safe)
        .ok_or_else(|| validation(message))?;
    let entry_date = object
        .get("entryDate")
        .and_then(Value::as_str)
        .filter(|raw| valid_iso_date(raw))
        .ok_or_else(|| validation(message))?;
    let period_id = object
        .get("periodId")
        .and_then(|v| raw_string(v, 1, usize::MAX))
        .ok_or_else(|| validation(message))?;
    let reason = object
        .get("reason")
        .and_then(|v| trimmed(v, 10, 2000))
        .ok_or_else(|| validation(message))?;
    Ok(RecognizeInput {
        expected_version,
        entry_date: entry_date.to_owned(),
        period_id,
        reason,
    })
}

/// JSON fingerprint of parsed `payrollRecoveryRequestSchema`.
#[cfg(test)]
pub fn request_input_json(input: &RequestInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"originalItemId\":{},\"sourceRef\":{},\"amountMinor\":{},\"installmentCount\":{},\"firstDeductionPeriod\":{},\"reason\":{},\"evidenceRef\":{}}}",
        input.expected_version,
        quoted(&input.original_item_id),
        quoted(&input.source_ref),
        input.amount_minor,
        input.installment_count,
        quoted(&input.first_deduction_period),
        quoted(&input.reason),
        quoted(&input.evidence_ref),
    )
}

/// Request event evidence: `{...input, policy}` (retained).
pub fn request_event_json(input: &RequestInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"originalItemId\":{},\"sourceRef\":{},\"amountMinor\":{},\"installmentCount\":{},\"firstDeductionPeriod\":{},\"reason\":{},\"evidenceRef\":{},\"policy\":{}}}",
        input.expected_version,
        quoted(&input.original_item_id),
        quoted(&input.source_ref),
        input.amount_minor,
        input.installment_count,
        quoted(&input.first_deduction_period),
        quoted(&input.reason),
        quoted(&input.evidence_ref),
        POLICY_JSON,
    )
}

/// JSON fingerprint of parsed `payrollRecoveryConsentSchema`.
pub fn consent_input_json(input: &ConsentInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"action\":{},\"signedName\":{},\"agreementAcknowledged\":{},\"reason\":{}}}",
        input.expected_version,
        quoted(&input.action),
        quoted(&input.signed_name),
        input.agreement_acknowledged,
        quoted(&input.reason),
    )
}

/// JSON fingerprint of parsed `payrollRecoveryReviewSchema`
/// (absent optionals omitted, as `JSON.stringify` does).
pub fn review_input_json(input: &ReviewInput) -> String {
    let mut out = format!(
        "{{\"expectedVersion\":{},\"action\":{},\"reason\":{}",
        input.expected_version,
        quoted(&input.action),
        quoted(&input.reason),
    );
    if let Some(reference) = &input.legal_basis_ref {
        out.push_str(&format!(",\"legalBasisRef\":{}", quoted(reference)));
    }
    if let Some(reviewed) = input.reviewed_permissibility {
        out.push_str(&format!(",\"reviewedPermissibility\":{reviewed}"));
    }
    out.push('}');
    out
}

/// JSON fingerprint of parsed `payrollRecoveryRecognizeSchema`.
pub fn recognize_input_json(input: &RecognizeInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"entryDate\":{},\"periodId\":{},\"reason\":{}}}",
        input.expected_version,
        quoted(&input.entry_date),
        quoted(&input.period_id),
        quoted(&input.reason),
    )
}

/// Retained `{...origin, paid}` source snapshot serialization
/// (slips/paid rows keyed in retained select order).
pub fn source_snapshot_json(origin: &OriginRow, paid: &[PaidRow]) -> String {
    let slips: Vec<String> = origin
        .slips
        .iter()
        .map(|slip| {
            format!(
                "{{\"id\":{},\"source_digest\":{},\"export_sha256\":{}}}",
                quoted(&slip.id),
                quoted_opt(&slip.source_digest),
                quoted_opt(&slip.export_sha256),
            )
        })
        .collect();
    let results: Vec<String> = paid
        .iter()
        .map(|row| {
            format!(
                "{{\"batch_id\":{},\"settlement_id\":{},\"journal_id\":{},\"reference\":{},\"amount_minor\":{},\"settled_at\":{}}}",
                quoted(&row.batch_id),
                quoted(&row.settlement_id),
                quoted_opt(&row.journal_id),
                quoted_opt(&row.reference),
                row.amount_minor,
                quoted_opt(&row.settled_at),
            )
        })
        .collect();
    format!(
        "{{\"run\":{},\"item\":{},\"slips\":[{}],\"paid\":{{\"results\":[{}]}}}}",
        origin.run_json,
        origin.item_json,
        slips.join(","),
        results.join(","),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn policy_json_and_period_math() {
        assert!(POLICY_JSON.contains("\"individualDeductionBps\":1000"));
        assert_eq!(POLICY_AGGREGATE_BPS, 2000);
        let _ = request_input_json(&RequestInput {
            expected_version: 1,
            original_item_id: "i".into(),
            source_ref: "s".into(),
            amount_minor: 1,
            installment_count: 1,
            first_deduction_period: "2026-01-01".into(),
            reason: "r".into(),
            evidence_ref: "e".into(),
        });
        assert_eq!(period_offset("2026-01-01", 0, true), "2026-01-31");
        assert_eq!(period_offset("2026-01-01", 1, false), "2026-02-01");
        assert_eq!(period_offset("2026-01-01", 11, true), "2026-12-31");
        assert_eq!(period_offset("2024-02-01", 0, true), "2024-02-29");
        assert_eq!(date_of_ms(0), "1970-01-01");
        assert_eq!(minor_to_decimal(105), "1.05");
        assert_eq!(minor_to_decimal(-5), "-0.05");
        assert_eq!(deduction_ceiling(999, 1000), 99);
    }

    #[test]
    fn strict_parses_reject_unknown_keys() {
        let ok = parse_request(&json!({
            "expectedVersion":7,"originalItemId":"item-1","sourceRef":"  ref-12345678  ",
            "amountMinor":500,"installmentCount":2,"firstDeductionPeriod":"2026-03-01",
            "reason":"  overpayment recovery reason  ","evidenceRef":"evidence-1"
        }))
        .unwrap();
        assert_eq!(ok.source_ref, "ref-12345678");
        assert!(
            parse_request(&json!({
                "expectedVersion":7,"originalItemId":"item-1","sourceRef":"ref-12345678",
                "amountMinor":500,"installmentCount":2,"firstDeductionPeriod":"2026-03-02",
                "reason":"overpayment recovery reason","evidenceRef":"evidence-1"
            }))
            .is_err()
        );
        assert!(parse_consent(&json!({
            "expectedVersion":1,"action":"consent","signedName":"Ann","agreementAcknowledged":true,
            "reason":"I agree to this recovery","surprise":1
        }))
        .is_err());
        assert_eq!(escaped("<a>&'"), "&lt;a&gt;&amp;&#39;");
    }
}
