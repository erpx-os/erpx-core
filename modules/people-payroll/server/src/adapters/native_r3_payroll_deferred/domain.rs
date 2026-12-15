//! Pure types, access decisions, JS-compatible JSON equality/digest and
//! view assembly for the deferred payroll reads: `GET payroll/runs/{id}/readiness`,
//! `GET payroll/runs/{id}/other-liabilities` and `GET people/{id}`.
//! No `sqlx`, no `axum`, no I/O. Logic mirrors the retained TypeScript:
//! `application/payroll-readiness.ts` (`payrollReadiness`, `sourceBlockers`,
//! `costEvidenceBlockers`), `domain/payroll-readiness.ts` (`equal`,
//! `localDate` contract), `application/payroll-statutory.ts`
//! (`thaiEvidenceForEmployee` errors), `application/payroll-adjustments.ts`
//! (`payrollAdjustmentInputs`/`payrollAdjustmentSourceFresh` errors),
//! `application/people-payroll.ts` `getPerson`, the catch-all route trim for
//! `people/{id}`, `adapters/payroll-other-remittance.ts`
//! `getPayrollOtherLiabilities` assembly, finance
//! `payrollOtherLiabilityBalances` / `payrollOtherRetainedBankEvidence`, and
//! `payroll-other-remittance-unit.ts` `payrollOtherContext`.
//!
//! Byte-identity note (packet §1.4.1 / §2.4.2): `snapshot_digest` hashes the
//! JS `JSON.stringify` of the parsed snapshots with JS number formatting
//! (`ryu-js`) over serde's key order. The retained digest was taken over the
//! snapshots in the order the driver handed them to JS, so the lead must
//! prove this digest against one stored `input_digest` fixture before
//! mounting. `equal` sorts object keys with the crate ICU collator
//! (`localeCompare` profile, as in `payroll_accounting_collation`).

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde::Serialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

/// Gateway-injected work context for one deferred read (mirrors the R3 slices).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeferredActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl DeferredActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|held| held == permission)
    }

    pub fn company_scoped(&self) -> bool {
        self.branch_id.is_none() && self.department_id.is_none()
    }
}

/// Retained `authorize(actor, permission)` denial.
pub fn require_permission(actor: &DeferredActor, permission: &str) -> Result<(), BusinessError> {
    if actor.has(permission) {
        Ok(())
    } else {
        Err(permission_required())
    }
}

/// Retained company-scope gate; the message differs per retained endpoint.
pub fn require_company_scope(
    actor: &DeferredActor,
    message: &'static str,
) -> Result<(), BusinessError> {
    if actor.company_scoped() {
        Ok(())
    } else {
        Err(company_scope_required(message))
    }
}

/// `canManagePeople` (`domain/people-directory.ts:33-35`).
pub fn can_manage_people(actor: &DeferredActor) -> bool {
    actor.has("people.manage")
}

/// `canReadCompensation` (`domain/people-directory.ts:36-42`): a read or
/// payroll compensation permission, or the person themself.
pub fn can_read_compensation(actor: &DeferredActor, user_id: Option<&str>) -> bool {
    actor.has("people.compensation.read")
        || actor.has("people.compensation.payroll")
        || user_id == Some(actor.user_id.as_str())
}

// ---------- JS-compatible JSON ----------

fn js_number(value: &serde_json::Number) -> String {
    if let Some(int) = value.as_i64() {
        return int.to_string();
    }
    if let Some(uint) = value.as_u64() {
        return uint.to_string();
    }
    let float = value.as_f64().unwrap_or(0.0);
    let mut buffer = ryu_js::Buffer::new();
    buffer.format_finite(float).to_owned()
}

/// JS `JSON.stringify` string token (non-ASCII kept verbatim, lone
/// surrogates cannot occur in a Rust `String`).
fn js_string(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".into())
}

fn write_sorted(out: &mut String, value: &Value) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(flag) => out.push_str(if *flag { "true" } else { "false" }),
        Value::Number(number) => out.push_str(&js_number(number)),
        Value::String(text) => out.push_str(&js_string(text)),
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_sorted(out, item);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            sort_keys_locale(&mut keys);
            out.push('{');
            for (index, key) in keys.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&js_string(key));
                out.push(':');
                write_sorted(out, &map[*key]);
            }
            out.push('}');
        }
    }
}

fn write_ordered(out: &mut String, value: &Value) {
    match value {
        Value::Object(map) => {
            out.push('{');
            for (index, (key, item)) in map.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                out.push_str(&js_string(key));
                out.push(':');
                write_ordered(out, item);
            }
            out.push('}');
        }
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push(',');
                }
                write_ordered(out, item);
            }
            out.push(']');
        }
        other => write_sorted(out, other),
    }
}

fn sort_keys_locale(keys: &mut Vec<&String>) {
    if let Ok(collator) = crate::domain::payroll_accounting_collation::collator() {
        keys.sort_by(|a, b| collator.compare(a.as_str(), b.as_str()));
    } else {
        keys.sort();
    }
}

/// Ordered JS `JSON.stringify` (serde map order).
pub fn js_stringify(value: &Value) -> String {
    let mut out = String::new();
    write_ordered(&mut out, value);
    out
}

/// Key-sorted JS `JSON.stringify` (the retained `equal`/`canonical`
/// normalizer: keys sorted by `localeCompare`, recursively).
pub fn js_stringify_sorted(value: &Value) -> String {
    let mut out = String::new();
    write_sorted(&mut out, value);
    out
}

/// Retained `equal` (`domain/payroll-readiness.ts:21-24`); a missing value
/// mirrors JS `undefined`, which stringifies unlike any present value.
pub fn equal(left: Option<&Value>, right: Option<&Value>) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(a), Some(b)) => js_stringify_sorted(a) == js_stringify_sorted(b),
        _ => false,
    }
}

/// Retained `canonical` (`domain/payroll-statutory.ts:18-22`).
pub fn canonical(value: &Value) -> String {
    js_stringify_sorted(value)
}

pub fn sha256_hex(text: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(text.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// SHA-256 of `JSON.stringify(snapshots)` (packet §1.2 hash domain fn).
pub fn snapshot_digest(snapshots: &[Value]) -> String {
    sha256_hex(&js_stringify(&Value::Array(snapshots.to_vec())))
}

/// JS `Number(value)` for snapshot policy fields.
pub fn js_number_of(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Number(number)) => number.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                0.0
            } else {
                trimmed.parse::<f64>().unwrap_or(f64::NAN)
            }
        }
        Some(Value::Bool(flag)) => {
            if *flag {
                1.0
            } else {
                0.0
            }
        }
        Some(Value::Null) => 0.0,
        _ => f64::NAN,
    }
}

/// `encodeURIComponent` (unreserved set `A-Za-z0-9-_.!~*'()` kept).
pub fn encode_uri_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

// ---------- civil dates (Date.parse day loop of costEvidenceBlockers) ----------

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let yoe = year - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    (year + i64::from(month <= 2), month, day)
}

/// Parse `YYYY-MM-DD` to a day count (`Date.parse` on a date-only string is
/// UTC midnight in JS, so day arithmetic matches).
pub fn parse_day(text: &str) -> Option<i64> {
    let bytes = text.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let part = |range: std::ops::Range<usize>| -> Option<i64> { text.get(range)?.parse().ok() };
    match (part(0..4), part(5..7), part(8..10)) {
        (Some(y), Some(m), Some(d)) if (1..=12).contains(&m) && (1..=31).contains(&d) => {
            Some(days_from_civil(y, m, d))
        }
        _ => None,
    }
}

pub fn format_day(days: i64) -> String {
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// UTC calendar date of an epoch-ms instant (`new Date(now).toISOString()`
/// date slice, used by the adjustment readiness branch).
pub fn utc_date(now_ms: i64) -> String {
    format_day(now_ms.div_euclid(86_400_000))
}

/// String field of a wide row (`row[field]` in TS), `None` when absent/null.
pub fn field_str<'a>(row: &'a Value, field: &str) -> Option<&'a str> {
    row.get(field).and_then(Value::as_str)
}

pub fn field_i64(row: &Value, field: &str) -> Option<i64> {
    match row.get(field) {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|f| f as i64)),
        _ => None,
    }
}

/// `String(row[field])` for id-ish fields (numbers stringify JS-style).
pub fn field_string(row: &Value, field: &str) -> String {
    match row.get(field) {
        Some(Value::String(text)) => text.clone(),
        Some(other) => js_stringify(other),
        None => "undefined".into(),
    }
}

// ---------- readiness DTOs ----------

/// Retained `PayrollBlocker`; field order is the retained object order.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Blocker {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub href: Option<String>,
}

impl Blocker {
    pub fn new(code: &str, message: &str) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            href: None,
        }
    }

    pub fn linked(code: &str, message: String, href: String) -> Self {
        Self {
            code: code.into(),
            message,
            href: Some(href),
        }
    }

    /// Blocker carried from a retained `BusinessRuleError` (`{code,message}`).
    pub fn from_error(error: &BusinessError) -> Self {
        Self {
            code: error.code.to_owned(),
            message: error.message.to_owned(),
            href: None,
        }
    }
}

/// Payroll run row (`Run` in `domain/payroll-readiness.ts:12`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReadinessRun {
    pub id: String,
    pub company_id: String,
    pub pay_group_id: String,
    pub country_pack_id: Option<String>,
    pub scope_engagement_id: Option<String>,
    pub period_start: String,
    pub period_end: String,
    pub pay_date: String,
    pub currency: String,
    pub mode: String,
    pub status: String,
    pub version: i64,
    pub revision: i64,
    pub input_digest: Option<String>,
    pub submitted_by: Option<String>,
    pub submitted_digest: Option<String>,
    pub adjustment_of_run_id: Option<String>,
}

impl ReadinessRun {
    pub fn from_row(row: &Value) -> Result<Self, BusinessError> {
        let text = |field: &str| {
            field_str(row, field)
                .map(str::to_owned)
                .ok_or_else(unavailable)
        };
        let opt = |field: &str| field_str(row, field).map(str::to_owned);
        Ok(Self {
            id: text("id")?,
            company_id: text("company_id")?,
            pay_group_id: text("pay_group_id")?,
            country_pack_id: opt("country_pack_id"),
            scope_engagement_id: opt("scope_engagement_id"),
            period_start: text("period_start")?,
            period_end: text("period_end")?,
            pay_date: text("pay_date")?,
            currency: text("currency")?,
            mode: text("mode")?,
            status: text("status")?,
            version: field_i64(row, "version").ok_or_else(unavailable)?,
            revision: field_i64(row, "revision").ok_or_else(unavailable)?,
            input_digest: opt("input_digest"),
            submitted_by: opt("submitted_by"),
            submitted_digest: opt("submitted_digest"),
            adjustment_of_run_id: opt("adjustment_of_run_id"),
        })
    }
}

/// `payrollReadiness` result; field order is the retained object order.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ReadinessDto {
    #[serde(rename = "runId")]
    pub run_id: String,
    pub status: String,
    pub version: i64,
    #[serde(rename = "inputDigest")]
    pub input_digest: Option<String>,
    #[serde(rename = "readyToCalculate")]
    pub ready_to_calculate: bool,
    #[serde(rename = "readyToSubmit")]
    pub ready_to_submit: bool,
    #[serde(rename = "readyToApprove")]
    pub ready_to_approve: bool,
    #[serde(rename = "sourceFresh")]
    pub source_fresh: bool,
    pub blockers: Vec<Blocker>,
}

/// Blocker codes that make `readyToCalculate` false in the normal branch
/// (`application/payroll-readiness.ts:198`).
pub const NOT_READY_CODES: [&str; 9] = [
    "PERIOD_OPEN",
    "PAY_DATE_INVALID",
    "PAYROLL_EMPTY",
    "COMPENSATION_MISSING",
    "OVERTIME_RATE_MISSING",
    "TIME_PENDING",
    "CONTRACTOR_PAYABLE_ROUTE",
    "COST_ASSIGNMENT_UNVERIFIED",
    "TIME_COST_EVIDENCE_MISSING",
];

// ---------- Thai statutory evidence ----------

/// Retained Thai payroll pack (`thai-payroll-pack.ts` in people-payroll-ui),
/// byte-pinned in retained field order (same object as the tail reads).
pub const THAI_PACK_JSON: &str = r#"{"adapter":"thai-payroll-v1","calculationScope":"monthly-section40(1)-section33","certified":false,"rules":{"countryCode":"TH","currency":"THB","version":"TH-2026-10-02-r1","effectiveFrom":"2026-01-01","effectiveTo":"2026-12-31","standardExpenseRateBps":5000,"standardExpenseCapMinor":10000000,"taxBands":[{"upToMinor":15000000,"rateBps":0},{"upToMinor":30000000,"rateBps":500},{"upToMinor":50000000,"rateBps":1000},{"upToMinor":75000000,"rateBps":1500},{"upToMinor":100000000,"rateBps":2000},{"upToMinor":200000000,"rateBps":2500},{"upToMinor":500000000,"rateBps":3000},{"upToMinor":null,"rateBps":3500}],"socialSecurity":{"employeeRateBps":500,"employerRateBps":500,"minimumWageBaseMinor":165000,"maximumWageBaseMinor":1750000,"roundingUnitMinor":100}},"sources":[{"kind":"withholding_method","url":"https://www.rd.go.th/3558.html","sha256":"541cd5d79114c346ddfd5ffebd8baf3d1745e7da061e366de30297177948bb8a"},{"kind":"employment_expense","url":"https://www.rd.go.th/5937.html","sha256":"7c4b70b52f97b39e371284cdfdcab9f75b56a44b27cadd549bdf9934221e882a"},{"kind":"tax_bands","url":"https://www.rd.go.th/5938.html","sha256":"5ec38d0dbbb7ee5d226ad1a7422aa14ff603dcf29dfc566e47e48bd04bc0a3b4"},{"kind":"sso_wage_base","url":"https://ratchakitcha.soc.go.th/documents/98728.pdf","sha256":"529c7de6cbf8697e4777e1489639b60833131abece6f9bb7e7778c6ad3f6b07b"}]}"#;

pub const THAI_ADAPTER_ID: &str = "thai-payroll-v1";

/// `ThaiPayrollEvidence` (`domain/payroll-statutory.ts:16`).
#[derive(Clone, Debug, PartialEq)]
pub struct ThaiEvidence {
    pub pack_id: String,
    pub pack_record_version: i64,
    pub source_digest: String,
    pub rules_json: String,
    pub profile: Value,
    pub prior_items: Vec<Value>,
}

impl ThaiEvidence {
    pub fn to_value(&self) -> Value {
        serde_json::json!({
            "pack": {
                "id": self.pack_id,
                "recordVersion": self.pack_record_version,
                "sourceDigest": self.source_digest,
                "rulesJson": self.rules_json,
            },
            "profile": self.profile,
            "priorItems": self.prior_items,
        })
    }
}

/// `recognizedThaiPack` (`application/payroll-statutory.ts:71-75`): returns
/// the source digest over `canonical(thaiPayroll2026Pack)`.
pub fn recognized_thai_pack(
    rules: &Value,
    country_code: &str,
    version: &str,
) -> Result<String, BusinessError> {
    let pack: Value = serde_json::from_str(THAI_PACK_JSON).map_err(|_| unavailable())?;
    let pack_version = pack
        .get("rules")
        .and_then(|rules| rules.get("version"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if country_code != "TH" || version != pack_version || canonical(rules) != canonical(&pack) {
        return Err(business(
            FailureKind::Conflict,
            "PAYROLL_ADAPTER_RULES_UNSUPPORTED",
            "Install the source-dated Thai rule revision supported by the calculation adapter before validating this pack.",
        ));
    }
    Ok(sha256_hex(&canonical(&pack)))
}

// ---------- payroll other liabilities ----------

/// Retained descriptions (`domain/payroll-other-remittance.ts:13`), in
/// retained object order.
pub const OTHER_DESCRIPTIONS: [(&str, &str); 3] = [
    ("benefit", "Payroll benefit"),
    ("deduction_other", "Payroll deduction other"),
    ("employer_other", "Payroll employer other"),
];

pub const OTHER_BANK_MARKER_FORMAT: &str = "payroll-other-liability-bank-evidence/v1";
pub const OTHER_BANK_IGNORE_FORMAT: &str = "payroll-other-liability-bank-ignore/v1";

/// Posted source (`PayrollOtherSource` in payroll-other-remittance-sources).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OtherSource {
    pub run: Value,
    pub journal_id: String,
    pub posting_command_id: String,
    /// `JSON.stringify([row, items])` image (unit recheck + context key).
    pub image: String,
    /// SHA-256 identity over `[companyId, runId, journal_id, posting, receipt]`.
    pub identity: String,
}

impl OtherSource {
    pub fn run_id(&self) -> String {
        field_string(&self.run, "id")
    }
    pub fn company_id(&self) -> String {
        field_string(&self.run, "company_id")
    }
    pub fn run_version(&self) -> i64 {
        field_i64(&self.run, "version").unwrap_or(0)
    }
    pub fn currency(&self) -> String {
        field_string(&self.run, "currency")
    }
}

/// One per-account liability (`PayrollOtherLiability` without account labels).
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct OtherLiability {
    pub kind: String,
    #[serde(rename = "accountId")]
    pub account_id: String,
    #[serde(rename = "accruedMinor")]
    pub accrued_minor: i64,
    #[serde(rename = "remittedMinor")]
    pub remitted_minor: i64,
    #[serde(rename = "outstandingMinor")]
    pub outstanding_minor: i64,
}

const MAX_SAFE: i64 = 9_007_199_254_740_991;

/// Mirrors finance `payrollOtherLiabilityBalances`: group journal lines by
/// the three descriptions, subtract remittances, safe-integer/nonnegative
/// checks else 409 `PAYROLL_LIABILITY_INVALID`. Amounts cross as JS numbers.
pub fn other_balances(
    lines: &[Value],
    remittances: &[Value],
) -> Result<Vec<OtherLiability>, BusinessError> {
    let mut result = Vec::new();
    for (kind, description) in OTHER_DESCRIPTIONS {
        let mut grouped: Vec<(String, i64)> = Vec::new();
        for row in lines {
            if field_str(row, "description") == Some(description) {
                let account = field_string(row, "account_id");
                let delta =
                    js_number_of(row.get("credit_minor")) - js_number_of(row.get("debit_minor"));
                match grouped.iter_mut().find(|(id, _)| *id == account) {
                    Some((_, total)) => *total += delta as i64,
                    None => grouped.push((account, delta as i64)),
                }
            }
        }
        for (account_id, accrued_minor) in grouped {
            let remitted_minor: i64 = remittances
                .iter()
                .filter(|row| {
                    field_str(row, "kind") == Some(kind)
                        && field_string(row, "liability_account_id") == account_id
                })
                .map(|row| js_number_of(row.get("amount_minor")) as i64)
                .sum();
            let outstanding_minor = accrued_minor - remitted_minor;
            let safe = [accrued_minor, remitted_minor, outstanding_minor]
                .iter()
                .all(|v| v.unsigned_abs() <= MAX_SAFE as u64);
            if !safe || accrued_minor < 0 || outstanding_minor < 0 {
                return Err(liability_invalid());
            }
            if accrued_minor > 0 {
                result.push(OtherLiability {
                    kind: kind.into(),
                    account_id,
                    accrued_minor,
                    remitted_minor,
                    outstanding_minor,
                });
            }
        }
    }
    Ok(result)
}

fn num_field(row: &Value, field: &str) -> f64 {
    js_number_of(row.get(field))
}

fn statement_image(statement: &Value) -> Value {
    serde_json::json!([
        statement.get("id"),
        statement.get("company_id"),
        statement.get("bank_account"),
        statement.get("statement_number"),
        statement.get("statement_date"),
        num_field(statement, "opening_minor"),
        num_field(statement, "closing_minor"),
        num_field(statement, "closing_fx_rate_micros"),
        num_field(statement, "base_closing_minor"),
        statement.get("source_hash"),
        statement.get("imported_by"),
        num_field(statement, "created_at"),
    ])
}

fn movement_image(movement: &Value) -> Value {
    serde_json::json!([
        movement.get("id"),
        movement.get("company_id"),
        movement.get("statement_id"),
        movement.get("transaction_date"),
        movement.get("external_id"),
        movement.get("description"),
        num_field(movement, "amount_minor"),
        movement.get("currency"),
    ])
}

/// One verified retained bank evidence row (finance
/// `payrollOtherRetainedBankEvidence` output, shaped for the GET view).
#[derive(Clone, Debug, PartialEq)]
pub struct RetainedEvidence {
    pub kind: String,
    pub liability_account_id: String,
    pub bank_account_id: String,
    pub movement: Value,
    pub ignored: bool,
}

/// Mirrors finance `payrollOtherRetainedBankEvidence` marker/fingerprint/
/// authority verification and ignore-receipt folding; any mismatch is the
/// retained 409 `PAYROLL_REMITTANCE_SOURCE_CHANGED`.
pub fn other_retained_evidence(
    evidence: &[Value],
    source: &OtherSource,
) -> Result<Vec<RetainedEvidence>, BusinessError> {
    let changed = remittance_source_changed();
    let mut out = Vec::new();
    for found in evidence {
        let parse = |field: &str| -> Result<Value, BusinessError> {
            let text = field_str(found, field).ok_or_else(|| changed.clone())?;
            serde_json::from_str::<Value>(text).map_err(|_| changed.clone())
        };
        let result = parse("result_json")?;
        let statement = parse("statement")?;
        let movement = parse("movement")?;
        let authority = parse("authority_json")?;
        let marker = result
            .get("__payrollOtherLiabilityBankEvidence")
            .cloned()
            .ok_or_else(|| changed.clone())?;
        let kind = field_str(&marker, "kind").unwrap_or("").to_owned();
        let movement_id = field_string(&movement, "id");
        let fail = || changed.clone();
        if field_str(&marker, "format") != Some(OTHER_BANK_MARKER_FORMAT)
            || field_str(&marker, "companyId") != field_str(&source.run, "company_id")
            || field_str(&marker, "actorId") != field_str(found, "actor_id")
            || field_str(&marker, "runId") != field_str(&source.run, "id")
            || field_str(&marker, "sourceFingerprint") != Some(source.identity.as_str())
            || !OTHER_DESCRIPTIONS.iter().any(|(k, _)| *k == kind)
            || field_str(&authority, "companyId") != field_str(&source.run, "company_id")
            || authority.get("branchId") != Some(&Value::Null)
            || authority.get("departmentId") != Some(&Value::Null)
            || field_str(&statement, "id")
                != Some(&format!("statement-{}", field_string(found, "command_id")))
            || field_str(&statement, "imported_by") != field_str(found, "actor_id")
            || field_str(&statement, "company_id") != field_str(&source.run, "company_id")
            || movement_id != format!("bankrow-{}-0", field_string(found, "command_id"))
            || field_str(&movement, "statement_id") != field_str(&statement, "id")
            || field_str(&movement, "company_id") != field_str(&source.run, "company_id")
            || field_str(&result, "id") != field_str(&statement, "id")
            || field_str(&result, "status") != Some("imported")
            || field_i64(&result, "imported") != Some(1)
            || result.get("bankTransactionId") != movement.get("id")
            || field_str(&result, "payrollRunId") != field_str(&source.run, "id")
            || field_str(&result, "kind") != Some(kind.as_str())
            || result.get("liabilityAccountId") != marker.get("liabilityAccountId")
        {
            return Err(fail());
        }
        let fingerprint = sha256_hex(&js_stringify(&serde_json::json!([
            statement_image(&statement),
            movement_image(&movement)
        ])));
        if field_str(&marker, "bankFingerprint") != Some(fingerprint.as_str()) {
            return Err(fail());
        }
        let ignored_rows: Vec<Value> = match found.get("ignored_receipts") {
            Some(Value::String(text)) if !text.is_empty() => {
                serde_json::from_str(text).map_err(|_| fail())?
            }
            _ => Vec::new(),
        };
        if ignored_rows.len() > 1 {
            return Err(fail());
        }
        let mut ignored = false;
        if let Some(receipt) = ignored_rows.first() {
            ignored = true;
            let ignore_result: Value =
                serde_json::from_str(&field_string(receipt, "result_json")).map_err(|_| fail())?;
            let proof = ignore_result
                .get("__payrollOtherLiabilityBankIgnore")
                .cloned()
                .ok_or_else(fail)?;
            let reason_len = field_str(&proof, "reason").map(str::trim).map(str::len);
            if field_str(&proof, "format") != Some(OTHER_BANK_IGNORE_FORMAT)
                || field_str(&proof, "commandId") != field_str(receipt, "command_id")
                || field_str(&proof, "importCommandId") != field_str(found, "command_id")
                || field_str(&proof, "sourceFingerprint") != Some(source.identity.as_str())
                || field_str(&proof, "runId") != field_str(&source.run, "id")
                || field_str(&proof, "kind") != Some(kind.as_str())
                || field_str(&proof, "liabilityAccountId")
                    != field_str(&marker, "liabilityAccountId")
                || reason_len.is_none_or(|len| !(3..=3000).contains(&len))
                || field_str(receipt, "actor_id") != field_str(&proof, "actorId")
                || ignore_result.get("id") != movement.get("id")
                || field_str(&ignore_result, "status") != Some("ignored")
                || ignore_result.get("kind") != Some(&Value::String(kind.clone()))
                || ignore_result.get("liabilityAccountId") != marker.get("liabilityAccountId")
                || field_i64(&ignore_result, "version")
                    != Some(field_i64(&proof, "bankVersion").unwrap_or(i64::MIN) + 1)
                || field_i64(&movement, "version") < field_i64(&ignore_result, "version")
                || field_str(&movement, "match_status") != Some("ignored")
                || movement.get("matched_id") != Some(&Value::Null)
                || movement.get("matched_type") != Some(&Value::Null)
            {
                return Err(fail());
            }
            let receipt_authority: Value =
                serde_json::from_str(&field_string(receipt, "authority_json"))
                    .map_err(|_| fail())?;
            if field_str(&receipt_authority, "companyId") != field_str(&source.run, "company_id") {
                return Err(fail());
            }
        } else if field_str(&movement, "match_status") == Some("ignored") {
            return Err(fail());
        }
        out.push(RetainedEvidence {
            kind,
            liability_account_id: field_string(&marker, "liabilityAccountId"),
            bank_account_id: field_string(&statement, "bank_account"),
            movement,
            ignored,
        });
    }
    Ok(out)
}

/// `payrollOtherContext` (`payroll-other-remittance-unit.ts:23-24`): SHA-256
/// over `[actorImage, sourceImage, financeImage, [remittances, evidence]]`.
/// Gateway actors carry no `authority`/`iam` objects, so those image slots
/// are `null` here (the retained `authority ?? null`; an absent iam
/// stringifies to null in a JS array). The lead must confirm the mounted
/// gateway supplies authority images before POSTs rely on this key.
pub fn payroll_other_context(
    actor: &DeferredActor,
    source_image: &str,
    finance_image: &str,
    remittances: &Value,
    evidence: &Value,
) -> String {
    let actor_image = js_stringify(&serde_json::json!([
        actor.user_id,
        actor.assignment_id,
        actor.company_id,
        actor.role,
        actor.branch_id,
        actor.department_id,
        Value::Null,
        Value::Null,
    ]));
    let payload = serde_json::json!([
        actor_image,
        source_image,
        finance_image,
        [remittances, evidence]
    ]);
    sha256_hex(&js_stringify(&payload))
}

// ---------- people/{id} route trim ----------

/// Route-level `fullProfile` (`route.ts` people branch): `people.manage`
/// or the person themself. Trimming lives in the route, not the application.
pub fn full_profile(actor: &DeferredActor, person_user_id: Option<&str>) -> bool {
    can_manage_people(actor) || person_user_id == Some(actor.user_id.as_str())
}

/// Trimmed person keeps only the retained five fields, in retained order.
pub fn trimmed_person(person: &Map<String, Value>) -> Map<String, Value> {
    let mut out = Map::new();
    for field in [
        "id",
        "engagement_id",
        "engagement_version",
        "pay_group_id",
        "currency",
    ] {
        if let Some(value) = person.get(field) {
            out.insert(field.to_owned(), value.clone());
        }
    }
    out
}

// ---------- errors ----------

/// Retained `BusinessRuleError(status, code, message)` at its HTTP status.
pub fn business(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_DEFERRED_REQUEST_INVALID",
        "Use one bounded Company identity.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_DEFERRED_UNAVAILABLE",
        "The native People Payroll deferred-read service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_DEFERRED_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

pub fn permission_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

pub fn company_scope_required(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_PAYROLL_SCOPE_REQUIRED",
        message,
    )
}

pub fn run_not_found() -> BusinessError {
    business(
        FailureKind::NotFound,
        "PAYROLL_RUN_NOT_FOUND",
        "Payroll run not found.",
    )
}

pub fn person_not_found() -> BusinessError {
    business(
        FailureKind::NotFound,
        "PERSON_NOT_FOUND",
        "Person not found in this workspace.",
    )
}

pub fn person_details_forbidden() -> BusinessError {
    business(
        FailureKind::Forbidden,
        "PERSON_DETAILS_FORBIDDEN",
        "Open the Holding directory to view this person's work contact details.",
    )
}

pub fn timezone_invalid() -> BusinessError {
    business(
        FailureKind::InvalidInput,
        "PAYROLL_TIMEZONE_INVALID",
        "Set a valid pay group time zone.",
    )
}

pub fn posting_missing(message: &'static str) -> BusinessError {
    business(FailureKind::Conflict, "PAYROLL_POSTING_MISSING", message)
}

pub fn liability_invalid() -> BusinessError {
    business(
        FailureKind::Conflict,
        "PAYROLL_LIABILITY_INVALID",
        "The original per-account Payroll liability needs Finance review.",
    )
}

pub fn remittance_source_changed() -> BusinessError {
    business(
        FailureKind::Conflict,
        "PAYROLL_REMITTANCE_SOURCE_CHANGED",
        "The original Payroll liability or exact bank observation changed.",
    )
}

pub fn invalid_query() -> BusinessError {
    business(
        FailureKind::InvalidInput,
        "INVALID_QUERY",
        "This exact Payroll source reader accepts no query selectors.",
    )
}

/// Bounded identity validation (same rule as the sibling R3 slices).
pub fn valid_id(value: &str) -> bool {
    RecordId::new(value).is_ok()
        && !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

/// Holding slugs are lowercase path segments only.
pub fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(permissions: &[&str]) -> DeferredActor {
        DeferredActor {
            company_id: "acme-co".into(),
            user_id: "user-1".into(),
            assignment_id: "assign-1".into(),
            role: "payroll".into(),
            permissions: permissions.iter().map(|p| p.to_string()).collect(),
            branch_id: None,
            department_id: None,
        }
    }

    #[test]
    fn equal_ignores_key_order_but_not_values() {
        let a: Value = serde_json::from_str(r#"{"b":1,"a":{"y":2,"x":[1,2]}}"#).unwrap();
        let b: Value = serde_json::from_str(r#"{"a":{"x":[1,2],"y":2},"b":1}"#).unwrap();
        assert!(equal(Some(&a), Some(&b)));
        let c: Value = serde_json::from_str(r#"{"a":{"x":[1,2],"y":3},"b":1}"#).unwrap();
        assert!(!equal(Some(&a), Some(&c)));
        assert!(!equal(Some(&a), None));
        assert!(equal(None, None));
        // JS number formatting: 1.0 and 1e2 stringify as integers.
        assert_eq!(
            js_stringify(&serde_json::json!([1.0, 100.0, 0.5])),
            "[1,100,0.5]"
        );
        assert_eq!(canonical(&a), js_stringify_sorted(&b));
    }

    #[test]
    fn snapshot_digest_is_sha256_of_js_stringify() {
        let snapshots = vec![serde_json::json!({"a": 1})];
        // sha256("[{\"a\":1}]") with JS formatting.
        assert_eq!(snapshot_digest(&snapshots), sha256_hex("[{\"a\":1}]"));
        assert_eq!(snapshot_digest(&[]), sha256_hex("[]"));
    }

    #[test]
    fn dates_round_trip_and_utc_slice() {
        assert_eq!(format_day(parse_day("2026-01-31").unwrap()), "2026-01-31");
        assert_eq!(
            parse_day("2026-03-01").unwrap() - parse_day("2026-02-28").unwrap(),
            1
        );
        assert_eq!(utc_date(0), "1970-01-01");
        // 2026-01-31T00:00:00Z
        assert_eq!(utc_date(1_769_817_600_000), "2026-01-31");
        assert_eq!(encode_uri_component("a b/c?d"), "a%20b%2Fc%3Fd");
        assert_eq!(encode_uri_component("P-1_2.x~y"), "P-1_2.x~y");
    }

    #[test]
    fn compensation_and_trim_gates_mirror_retained() {
        let me = actor(&[]);
        assert!(can_read_compensation(&me, Some("user-1")));
        assert!(!can_read_compensation(&me, Some("user-2")));
        assert!(!can_read_compensation(&me, None));
        let payroll = actor(&["people.compensation.payroll"]);
        assert!(can_read_compensation(&payroll, Some("user-2")));
        assert!(full_profile(&me, Some("user-1")));
        assert!(!full_profile(&me, Some("user-2")));
        assert!(full_profile(&actor(&["people.manage"]), Some("user-2")));

        let mut person = Map::new();
        person.insert("id".into(), Value::String("p-1".into()));
        person.insert("engagement_id".into(), Value::String("e-1".into()));
        person.insert("engagement_version".into(), serde_json::json!(3));
        person.insert("pay_group_id".into(), Value::String("g-1".into()));
        person.insert("currency".into(), Value::String("THB".into()));
        person.insert("phone".into(), Value::String("02".into()));
        let trimmed = trimmed_person(&person);
        assert_eq!(trimmed.len(), 5);
        assert!(!trimmed.contains_key("phone"));
    }

    #[test]
    fn other_balances_group_subtract_and_reject() {
        let lines = vec![
            serde_json::json!({"description":"Payroll benefit","account_id":"a1","credit_minor":1000,"debit_minor":100}),
            serde_json::json!({"description":"Payroll benefit","account_id":"a1","credit_minor":0,"debit_minor":0}),
            serde_json::json!({"description":"Payroll tax","account_id":"t1","credit_minor":9,"debit_minor":0}),
            serde_json::json!({"description":"Payroll deduction other","account_id":"a2","credit_minor":500,"debit_minor":0}),
        ];
        let remittances = vec![
            serde_json::json!({"kind":"benefit","liability_account_id":"a1","amount_minor":250}),
        ];
        let due = other_balances(&lines, &remittances).unwrap();
        assert_eq!(due.len(), 2);
        assert_eq!(due[0].kind, "benefit");
        assert_eq!(due[0].outstanding_minor, 650);
        assert_eq!(due[1].kind, "deduction_other");

        let over = vec![
            serde_json::json!({"kind":"benefit","liability_account_id":"a1","amount_minor":901}),
        ];
        assert_eq!(
            other_balances(&lines, &over).unwrap_err().code,
            "PAYROLL_LIABILITY_INVALID"
        );
        let negative = vec![
            serde_json::json!({"description":"Payroll benefit","account_id":"a1","credit_minor":0,"debit_minor":5}),
        ];
        assert_eq!(
            other_balances(&negative, &[]).unwrap_err().code,
            "PAYROLL_LIABILITY_INVALID"
        );
    }

    #[test]
    fn readiness_dto_field_order_is_retained() {
        let dto = ReadinessDto {
            run_id: "run-1".into(),
            status: "preview".into(),
            version: 2,
            input_digest: Some("d".into()),
            ready_to_calculate: true,
            ready_to_submit: false,
            ready_to_approve: false,
            source_fresh: true,
            blockers: vec![Blocker::new("PERIOD_OPEN", "x")],
        };
        assert_eq!(
            serde_json::to_string(&dto).unwrap(),
            r#"{"runId":"run-1","status":"preview","version":2,"inputDigest":"d","readyToCalculate":true,"readyToSubmit":false,"readyToApprove":false,"sourceFresh":true,"blockers":[{"code":"PERIOD_OPEN","message":"x"}]}"#
        );
    }

    #[test]
    fn thai_pack_recognition_matches_retained_pack() {
        let pack: Value = serde_json::from_str(THAI_PACK_JSON).unwrap();
        let digest = recognized_thai_pack(&pack, "TH", "TH-2026-10-02-r1").unwrap();
        assert_eq!(digest.len(), 64);
        assert_eq!(
            recognized_thai_pack(&pack, "TH", "TH-2025-01-01-r0")
                .unwrap_err()
                .code,
            "PAYROLL_ADAPTER_RULES_UNSUPPORTED"
        );
        assert_eq!(
            recognized_thai_pack(&serde_json::json!({}), "TH", "TH-2026-10-02-r1")
                .unwrap_err()
                .code,
            "PAYROLL_ADAPTER_RULES_UNSUPPORTED"
        );
    }

    #[test]
    fn context_key_is_sha256_hex() {
        let source = OtherSource {
            run: serde_json::json!({"id":"run-1","company_id":"acme-co","version":3,"currency":"THB"}),
            journal_id: "j-1".into(),
            posting_command_id: "c-1".into(),
            image: "img".into(),
            identity: "idn".into(),
        };
        let key = payroll_other_context(
            &actor(&[]),
            &source.image,
            "fin",
            &serde_json::json!([]),
            &serde_json::json!([]),
        );
        assert_eq!(key.len(), 64);
        assert!(key.bytes().all(|b| b.is_ascii_hexdigit()));
    }

    #[test]
    fn retained_bank_evidence_verifies_marker_and_rejects_tamper() {
        let source = OtherSource {
            run: serde_json::json!({"id":"run-1","company_id":"acme-co","version":7,"currency":"THB"}),
            journal_id: "j-1".into(),
            posting_command_id: "cmd-1".into(),
            image: "img".into(),
            identity: "idn".into(),
        };
        let statement = serde_json::json!({
            "id":"statement-cmd-1","company_id":"acme-co","bank_account":"bank-1",
            "statement_number":"S1","statement_date":"2026-02-01","opening_minor":0,
            "closing_minor":-500,"closing_fx_rate_micros":1,"base_closing_minor":-500,
            "source_hash":"hashstring","imported_by":"user-9","created_at":123
        });
        let movement = serde_json::json!({
            "id":"bankrow-cmd-1-0","company_id":"acme-co","statement_id":"statement-cmd-1",
            "transaction_date":"2026-01-15","external_id":"EXT1","description":"",
            "amount_minor":-500,"currency":"THB","match_status":"unmatched","version":1
        });
        // Fingerprint over the retained statement/movement image arrays.
        let fingerprint = sha256_hex(&js_stringify(&serde_json::json!([
            [
                "statement-cmd-1",
                "acme-co",
                "bank-1",
                "S1",
                "2026-02-01",
                0.0,
                -500.0,
                1.0,
                -500.0,
                "hashstring",
                "user-9",
                123.0
            ],
            [
                "bankrow-cmd-1-0",
                "acme-co",
                "statement-cmd-1",
                "2026-01-15",
                "EXT1",
                "",
                -500.0,
                "THB"
            ]
        ])));
        let result = serde_json::json!({
            "id":"statement-cmd-1","status":"imported","imported":1,
            "bankTransactionId":"bankrow-cmd-1-0","payrollRunId":"run-1","kind":"benefit",
            "liabilityAccountId":"acct-liab",
            "__payrollOtherLiabilityBankEvidence": {
                "format":"payroll-other-liability-bank-evidence/v1","companyId":"acme-co",
                "actorId":"user-9","runId":"run-1","kind":"benefit",
                "liabilityAccountId":"acct-liab","sourceFingerprint":"idn",
                "postingCommandId":"cmd-1","bankFingerprint":fingerprint
            }
        });
        let row = |result: &Value| {
            serde_json::json!({
                "command_id":"cmd-1","actor_id":"user-9",
                "result_json": result.to_string(),
                "authority_json": "{\"companyId\":\"acme-co\",\"branchId\":null,\"departmentId\":null}",
                "statement": statement.to_string(),
                "movement": movement.to_string(),
                "ignored_receipts": Value::Null
            })
        };
        let ok = other_retained_evidence(&[row(&result)], &source).unwrap();
        assert_eq!(ok.len(), 1);
        assert_eq!(ok[0].kind, "benefit");
        assert_eq!(ok[0].bank_account_id, "bank-1");
        assert!(!ok[0].ignored);

        let mut tampered = result.clone();
        tampered["__payrollOtherLiabilityBankEvidence"]["bankFingerprint"] =
            Value::String("0".repeat(64));
        assert_eq!(
            other_retained_evidence(&[row(&tampered)], &source)
                .unwrap_err()
                .code,
            "PAYROLL_REMITTANCE_SOURCE_CHANGED"
        );
    }
}
