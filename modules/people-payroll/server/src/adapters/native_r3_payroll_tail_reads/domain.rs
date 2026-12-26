//! Pure types, access decisions and error mapping for the native R3 payroll
//! tail reads. No `sqlx`, no `axum`, no I/O: PostgreSQL execution lives in
//! `postgres`, transport in `http`.
//!
//! The access decisions and obligation assembly mirror the retained
//! TypeScript applications: `payroll-statutory.ts` `thaiPayrollConfiguration`
//! and `companyScope`, `people-payroll.ts` `payrollPostingOptions`,
//! `payrollCostAssignments`, `getPayrollSchedule` (in `payroll-readiness.ts`),
//! `getPayrollReviewFile`, `getPaymentFile`, `peopleSummary` (scope triple,
//! runs visibility, `canManagePeople`), and `payroll-remittance.ts`
//! `getPayrollLiabilities`/`obligation`. The live grant re-checks
//! (`authorize`) are identity-access reads that stay with composition; this
//! slice trusts the gateway-injected context headers exactly like the
//! sibling R3 slices.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};

/// Gateway-injected work context for one tail read (mirrors the R3 slices).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TailActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl TailActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|held| held == permission)
    }

    pub fn company_scoped(&self) -> bool {
        self.branch_id.is_none() && self.department_id.is_none()
    }

    /// Retained `samePerson(actor, userId)`: direct user-id equality only
    /// (the gateway actor carries no `iam.personUserIds` list; same
    /// deviation as the payroll-run writes slice).
    pub fn same_person(&self, user_id: Option<&str>) -> bool {
        user_id == Some(self.user_id.as_str())
    }

    pub fn authority_json(&self) -> String {
        serde_json::json!({
            "role": self.role,
            "assignmentId": self.assignment_id,
            "companyId": self.company_id,
            "branchId": self.branch_id,
            "departmentId": self.department_id,
        })
        .to_string()
    }
}

/// Retained `authorize(actor, permission)` denial.
pub fn require_permission(actor: &TailActor, permission: &str) -> Result<(), BusinessError> {
    if actor.has(permission) {
        Ok(())
    } else {
        Err(permission_required())
    }
}

/// `scopeRead` bind triple (`adapters/people-payroll.ts:444-447`): company,
/// the narrowest scope kind, and that scope's id (department wins over
/// branch, branch over company).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SummaryScope {
    pub company_id: String,
    pub kind: &'static str,
    pub id: String,
}

pub fn summary_scope(actor: &TailActor) -> SummaryScope {
    let (kind, id) = if let Some(department) = &actor.department_id {
        ("department", department.clone())
    } else if let Some(branch) = &actor.branch_id {
        ("branch", branch.clone())
    } else {
        ("company", actor.company_id.clone())
    };
    SummaryScope {
        company_id: actor.company_id.clone(),
        kind,
        id,
    }
}

/// `canManagePeople` (`domain/people-directory.ts:33-35`).
pub fn can_manage_people(actor: &TailActor) -> bool {
    actor.has("people.manage")
}

/// Open payroll runs are counted only for a company-scoped actor holding
/// `payroll.read` (`application/people-payroll.ts:706`). The retained
/// wrapper additionally strips `payroll.read` when `people.payroll`
/// history is not purchased; like the sibling tail reads this slice omits
/// the purchase port and trusts the gateway permissions.
pub fn summary_runs_visible(actor: &TailActor) -> bool {
    actor.company_scoped() && actor.has("payroll.read")
}

/// `peopleSummary` result; field order is the retained object order
/// (`application/people-payroll.ts:709`).
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct SummaryDto {
    pub people: i64,
    pub active: i64,
    pub contractors: i64,
    #[serde(rename = "payrollRuns")]
    pub payroll_runs: i64,
    #[serde(rename = "pendingLeave")]
    pub pending_leave: i64,
}

/// Retained company-scope gate; the message differs per retained endpoint.
pub fn require_company_scope(
    actor: &TailActor,
    message: &'static str,
) -> Result<(), BusinessError> {
    if actor.company_scoped() {
        Ok(())
    } else {
        Err(company_scope_required(message))
    }
}

/// `getPayrollSchedule` result; field order is the retained object order.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct ScheduleDto {
    pub id: String,
    pub frequency: String,
    pub timezone: String,
    pub currency: String,
    pub enabled: bool,
    #[serde(rename = "payDelayDays")]
    pub pay_delay_days: i64,
    #[serde(rename = "anchorDate")]
    pub anchor_date: Option<String>,
    pub version: i64,
}

/// Posted payroll run joined to its accrual journal (`PostedRun`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PostedRun {
    pub id: String,
    pub version: i64,
    pub currency: String,
    pub period_end: String,
    pub chart_id: String,
    pub journal_id: String,
}

/// One statutory obligation (`Obligation`); field order is retained.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct Obligation {
    pub kind: String,
    #[serde(rename = "accountId")]
    pub account_id: Option<String>,
    #[serde(rename = "accruedMinor")]
    pub accrued_minor: i64,
    #[serde(rename = "remittedMinor")]
    pub remitted_minor: i64,
    #[serde(rename = "outstandingMinor")]
    pub outstanding_minor: i64,
}

/// Retained remittance kinds and journal descriptions (domain order).
pub const LIABILITY_KINDS: [(&str, &str); 2] = [
    ("withholding_tax", "Payroll tax"),
    ("social_security", "Payroll social security"),
];

const MAX_SAFE_MINOR: i64 = 9_007_199_254_740_991;

/// Mirrors `obligation` in `payroll-remittance.ts`: at most one nonnegative
/// credit row per journal description, safe-integer totals, nonnegative
/// outstanding balance.
pub fn obligation(
    kind: &str,
    credits: &[(String, i64)],
    remitted_minor: i64,
) -> Result<Obligation, BusinessError> {
    if credits.len() > 1 || credits.iter().any(|(_, amount)| *amount < 0) {
        return Err(liability_ambiguous());
    }
    let accrued_minor = credits.first().map(|(_, amount)| *amount).unwrap_or(0);
    let outstanding_minor = accrued_minor - remitted_minor;
    let safe = [accrued_minor, remitted_minor, outstanding_minor]
        .iter()
        .all(|value| value.unsigned_abs() <= MAX_SAFE_MINOR as u64);
    if !safe || outstanding_minor < 0 {
        return Err(liability_invalid());
    }
    Ok(Obligation {
        kind: kind.to_owned(),
        account_id: credits.first().map(|(account, _)| account.clone()),
        accrued_minor,
        remitted_minor,
        outstanding_minor,
    })
}

/// Retained Thai payroll pack (`thai-payroll-pack.ts` in people-payroll-ui),
/// byte-pinned in retained field order.
pub const THAI_PACK_JSON: &str = r#"{"adapter":"thai-payroll-v1","calculationScope":"monthly-section40(1)-section33","certified":false,"rules":{"countryCode":"TH","currency":"THB","version":"TH-2026-10-02-r1","effectiveFrom":"2026-01-01","effectiveTo":"2026-12-31","standardExpenseRateBps":5000,"standardExpenseCapMinor":10000000,"taxBands":[{"upToMinor":15000000,"rateBps":0},{"upToMinor":30000000,"rateBps":500},{"upToMinor":50000000,"rateBps":1000},{"upToMinor":75000000,"rateBps":1500},{"upToMinor":100000000,"rateBps":2000},{"upToMinor":200000000,"rateBps":2500},{"upToMinor":500000000,"rateBps":3000},{"upToMinor":null,"rateBps":3500}],"socialSecurity":{"employeeRateBps":500,"employerRateBps":500,"minimumWageBaseMinor":165000,"maximumWageBaseMinor":1750000,"roundingUnitMinor":100}},"sources":[{"kind":"withholding_method","url":"https://www.rd.go.th/3558.html","sha256":"541cd5d79114c346ddfd5ffebd8baf3d1745e7da061e366de30297177948bb8a"},{"kind":"employment_expense","url":"https://www.rd.go.th/5937.html","sha256":"7c4b70b52f97b39e371284cdfdcab9f75b56a44b27cadd549bdf9934221e882a"},{"kind":"tax_bands","url":"https://www.rd.go.th/5938.html","sha256":"5ec38d0dbbb7ee5d226ad1a7422aa14ff603dcf29dfc566e47e48bd04bc0a3b4"},{"kind":"sso_wage_base","url":"https://ratchakitcha.soc.go.th/documents/98728.pdf","sha256":"529c7de6cbf8697e4777e1489639b60833131abece6f9bb7e7778c6ad3f6b07b"}]}"#;

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_TAIL_READS_REQUEST_INVALID",
        "Use one bounded Company identity.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_TAIL_READS_UNAVAILABLE",
        "The native People Payroll tail-read service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_TAIL_READS_CONFIG_INVALID",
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

pub fn engagement_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ENGAGEMENT_NOT_FOUND",
        "Engagement not found.",
    )
}

pub fn pay_group_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PAY_GROUP_NOT_FOUND",
        "Pay group not found.",
    )
}

pub fn review_export_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PAYROLL_REVIEW_EXPORT_NOT_FOUND",
        "Payroll review export not found.",
    )
}

pub fn review_export_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PAYROLL_REVIEW_EXPORT_UNAVAILABLE",
        "Payroll review export is temporarily unavailable.",
    )
}

pub fn payment_file_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "PAYMENT_FILE_NOT_FOUND",
        "Payment export is not available.",
    )
}

pub fn payment_file_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PAYMENT_FILE_UNAVAILABLE",
        "Payment export is temporarily unavailable.",
    )
}

pub fn revision_required() -> BusinessError {
    BusinessError::invalid("REVISION_REQUIRED", "Choose a payroll revision.")
}

pub fn posting_missing() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PAYROLL_POSTING_MISSING",
        "A posted payroll accrual is required before remitting statutory liabilities.",
    )
}

pub fn liability_ambiguous() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PAYROLL_LIABILITY_AMBIGUOUS",
        "The statutory liability must have one account and a nonnegative posted balance.",
    )
}

pub fn liability_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PAYROLL_LIABILITY_INVALID",
        "Statutory liability totals need Finance review.",
    )
}

/// Bounded identity validation (same rule as the sibling R3 slices). Values
/// travel only as bind parameters; this rejects anything SQL-shaped.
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

/// Retained `BusinessRuleError(422, "VALIDATION_FAILED", firstIssue)`
/// transport for schema failures (`parsed()` in the retained handler).
pub fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

/// Retained commit key guard (`nativePpLedgerCommit`): 422 COMMAND_KEY_REQUIRED.
pub fn command_key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    )
}

pub fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

pub fn write_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_THAI_PROFILE_WRITE_UNAVAILABLE",
        "The native People Payroll Thai profile write service is unavailable.",
    )
}

pub fn valid_command_key(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b':' || b == b'_' || b == b'.' || b == b'-')
}

fn js_integer(value: &serde_json::Value) -> Option<i64> {
    match value {
        serde_json::Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                return Some(integer);
            }
            if let Some(unsigned) = number.as_u64() {
                return i64::try_from(unsigned).ok();
            }
            let float = number.as_f64()?;
            if float.is_finite()
                && float.fract() == 0.0
                && float >= i64::MIN as f64
                && float <= i64::MAX as f64
            {
                return Some(float as i64);
            }
            None
        }
        _ => None,
    }
}

/// Zod `.date()` shape: `YYYY-MM-DD` naming a real calendar day.
fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let part = |from: usize, to: usize| value.get(from..to)?.parse::<i64>().ok();
    let (Some(year), Some(month), Some(day)) =
        (part(0, 4), part(5, 7), part(8, 10))
    else {
        return false;
    };
    if !(1..=12).contains(&month) {
        return false;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    (1..=days).contains(&day)
}

fn trimmed(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &'static str,
    min: usize,
    max: usize,
) -> Result<String, BusinessError> {
    let raw = object
        .get(key)
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| validation("Field is required and must be a string."))?;
    let text = raw.trim().to_owned();
    let count = text.chars().count();
    if count < min {
        return Err(validation("Field is too short."));
    }
    if count > max {
        return Err(validation("Field is too long."));
    }
    Ok(text)
}

fn amount(
    object: &serde_json::Map<String, serde_json::Value>,
    key: &'static str,
) -> Result<i64, BusinessError> {
    let raw = object
        .get(key)
        .ok_or_else(|| validation("Field is required."))?;
    js_integer(raw)
        .filter(|value| (0..=9_007_199_254_740_991).contains(value))
        .ok_or_else(|| validation("Field must be a nonnegative integer amount."))
}

fn strict_keys(
    object: &serde_json::Map<String, serde_json::Value>,
    allowed: &[&str],
) -> Result<(), BusinessError> {
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(validation("Request contains an unrecognized field."));
    }
    Ok(())
}

/// `thaiPayrollProfileSchema` (`domain/payroll-statutory.ts:5-12`, strict):
/// engagement id min 1 (untrimmed), amounts int nonnegative up to
/// MAX_SAFE_INTEGER, tax year 2000..=2200, dates, scheduled pays 1..=12,
/// optional trimmed exemption evidence 3..=2000, trimmed evidence ref
/// 8..=2000. Unknown keys are rejected (zod `.strict()`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CreateThaiProfileInput {
    pub engagement_id: String,
    pub expected_engagement_version: i64,
    pub tax_year: i64,
    pub effective_from: String,
    pub effective_to: String,
    pub verified_annual_deductions_minor: i64,
    pub scheduled_pays_in_year: i64,
    pub social_security_eligible: bool,
    pub social_security_exemption_evidence: Option<String>,
    pub opening_through_date: String,
    pub opening_taxable_minor: i64,
    pub opening_irregular_minor: i64,
    pub opening_withheld_minor: i64,
    pub prior_income_complete: bool,
    pub evidence_ref: String,
}

impl CreateThaiProfileInput {
    /// Parsed-input image hashed by the retained command fingerprint.
    pub fn input_value(&self) -> serde_json::Value {
        let mut object = serde_json::json!({
            "engagementId": self.engagement_id,
            "expectedEngagementVersion": self.expected_engagement_version,
            "taxYear": self.tax_year,
            "effectiveFrom": self.effective_from,
            "effectiveTo": self.effective_to,
            "verifiedAnnualDeductionsMinor": self.verified_annual_deductions_minor,
            "scheduledPaysInYear": self.scheduled_pays_in_year,
            "socialSecurityEligible": self.social_security_eligible,
            "openingThroughDate": self.opening_through_date,
            "openingTaxableMinor": self.opening_taxable_minor,
            "openingIrregularMinor": self.opening_irregular_minor,
            "openingWithheldMinor": self.opening_withheld_minor,
            "priorIncomeComplete": self.prior_income_complete,
            "evidenceRef": self.evidence_ref,
        });
        if let Some(evidence) = &self.social_security_exemption_evidence {
            object["socialSecurityExemptionEvidence"] =
                serde_json::Value::String(evidence.clone());
        }
        object
    }
}

const CREATE_KEYS: &[&str] = &[
    "engagementId",
    "expectedEngagementVersion",
    "taxYear",
    "effectiveFrom",
    "effectiveTo",
    "verifiedAnnualDeductionsMinor",
    "scheduledPaysInYear",
    "socialSecurityEligible",
    "socialSecurityExemptionEvidence",
    "openingThroughDate",
    "openingTaxableMinor",
    "openingIrregularMinor",
    "openingWithheldMinor",
    "priorIncomeComplete",
    "evidenceRef",
];

pub fn parse_create_thai_profile(
    input: &serde_json::Value,
) -> Result<CreateThaiProfileInput, BusinessError> {
    let object = input
        .as_object()
        .ok_or_else(|| validation("Request body must be an object."))?;
    strict_keys(object, CREATE_KEYS)?;
    let engagement_id = object
        .get("engagementId")
        .and_then(serde_json::Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| validation("engagementId is required."))?
        .to_owned();
    let expected_engagement_version = object
        .get("expectedEngagementVersion")
        .and_then(js_integer)
        .filter(|value| *value > 0)
        .ok_or_else(|| validation("expectedEngagementVersion must be a positive integer."))?;
    let tax_year = object
        .get("taxYear")
        .and_then(js_integer)
        .filter(|value| (2000..=2200).contains(value))
        .ok_or_else(|| validation("taxYear must be an integer from 2000 to 2200."))?;
    let date = |key: &'static str| {
        object
            .get(key)
            .and_then(serde_json::Value::as_str)
            .filter(|value| valid_date(value))
            .map(str::to_owned)
            .ok_or_else(|| validation("Field must be a valid date."))
    };
    let scheduled_pays_in_year = object
        .get("scheduledPaysInYear")
        .and_then(js_integer)
        .filter(|value| (1..=12).contains(value))
        .ok_or_else(|| validation("scheduledPaysInYear must be an integer from 1 to 12."))?;
    let flag = |key: &'static str| {
        object
            .get(key)
            .and_then(serde_json::Value::as_bool)
            .ok_or_else(|| validation("Field is required and must be a boolean."))
    };
    let social_security_exemption_evidence = match object.get("socialSecurityExemptionEvidence") {
        None => None,
        Some(_) => Some(trimmed(object, "socialSecurityExemptionEvidence", 3, 2000)?),
    };
    Ok(CreateThaiProfileInput {
        engagement_id,
        expected_engagement_version,
        tax_year,
        effective_from: date("effectiveFrom")?,
        effective_to: date("effectiveTo")?,
        verified_annual_deductions_minor: amount(object, "verifiedAnnualDeductionsMinor")?,
        scheduled_pays_in_year,
        social_security_eligible: flag("socialSecurityEligible")?,
        social_security_exemption_evidence,
        opening_through_date: date("openingThroughDate")?,
        opening_taxable_minor: amount(object, "openingTaxableMinor")?,
        opening_irregular_minor: amount(object, "openingIrregularMinor")?,
        opening_withheld_minor: amount(object, "openingWithheldMinor")?,
        prior_income_complete: flag("priorIncomeComplete")?,
        evidence_ref: trimmed(object, "evidenceRef", 8, 2000)?,
    })
}

/// `thaiPayrollProfileDecisionSchema` (`domain/payroll-statutory.ts:13`,
/// strict): expectedVersion int positive, action approve|supersede,
/// reason trimmed 8..=2000.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecideThaiProfileInput {
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
}

impl DecideThaiProfileInput {
    pub fn input_value(&self) -> serde_json::Value {
        serde_json::json!({
            "expectedVersion": self.expected_version,
            "action": self.action,
            "reason": self.reason,
        })
    }
}

pub fn parse_decide_thai_profile(
    input: &serde_json::Value,
) -> Result<DecideThaiProfileInput, BusinessError> {
    let object = input
        .as_object()
        .ok_or_else(|| validation("Request body must be an object."))?;
    strict_keys(object, &["expectedVersion", "action", "reason"])?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(js_integer)
        .filter(|value| *value > 0)
        .ok_or_else(|| validation("expectedVersion must be a positive integer."))?;
    let action = object
        .get("action")
        .and_then(serde_json::Value::as_str)
        .filter(|value| matches!(*value, "approve" | "supersede"))
        .ok_or_else(|| validation("action must be one of approve, supersede."))?
        .to_owned();
    Ok(DecideThaiProfileInput {
        expected_version,
        action,
        reason: trimmed(object, "reason", 8, 2000)?,
    })
}

/// Retained create/decide result (`{id,status,version}`), field order
/// pinned to the TS object literals.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct ThaiProfileResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// `people_payroll_rd_thai_payroll_profile` read row: the typed fields the
/// decide gate consumes plus the full row image the retained decision
/// digest canonicalizes (`{row, reason}`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ThaiProfileReadRow {
    pub engagement_id: String,
    pub tax_year: i64,
    pub effective_from: String,
    pub effective_to: String,
    pub status: String,
    pub created_by: Option<String>,
    pub version: i64,
    pub row: serde_json::Value,
}

/// Current command receipt row (`command_receipts` by command id).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReceiptRow {
    pub record_id: String,
    pub request_hash: String,
    pub result_json: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(permissions: &[&str], branch: Option<&str>) -> TailActor {
        TailActor {
            company_id: "acme-co".into(),
            user_id: "user-1".into(),
            assignment_id: "assign-1".into(),
            role: "payroll".into(),
            permissions: permissions.iter().map(|p| p.to_string()).collect(),
            branch_id: branch.map(str::to_owned),
            department_id: None,
        }
    }

    #[test]
    fn company_identity_is_bounded() {
        assert!(valid_id("acme-co"));
        assert!(!valid_id(""));
        assert!(!valid_id("a b"));
        assert!(!valid_id("x'; DROP TABLE hr_pay_groups --"));
        assert!(valid_slug("north-star_1"));
        assert!(!valid_slug("Acme"));
    }

    #[test]
    fn permission_and_scope_gates_carry_retained_codes() {
        let scoped = actor(&["payroll.read"], Some("br-1"));
        assert!(require_permission(&scoped, "payroll.read").is_ok());
        assert_eq!(
            require_permission(&scoped, "finance.pay").unwrap_err().code,
            "PERMISSION_REQUIRED"
        );
        let denied = require_company_scope(
            &scoped,
            "Company-wide payroll requires a holding-level assignment.",
        )
        .unwrap_err();
        assert_eq!(denied.code, "COMPANY_PAYROLL_SCOPE_REQUIRED");
        assert_eq!(
            denied.message,
            "Company-wide payroll requires a holding-level assignment."
        );
        assert!(require_company_scope(&actor(&[], None), "x").is_ok());
    }

    #[test]
    fn obligation_mirrors_retained_assembly() {
        let one = obligation("withholding_tax", &[("acct-1".into(), 1000)], 250).unwrap();
        assert_eq!(one.account_id.as_deref(), Some("acct-1"));
        assert_eq!(one.outstanding_minor, 750);
        let none = obligation("social_security", &[], 0).unwrap();
        assert_eq!(none.account_id, None);
        assert_eq!(none.accrued_minor, 0);
        // Two credit rows or a negative row are ambiguous, never summed.
        assert_eq!(
            obligation("withholding_tax", &[("a".into(), 1), ("b".into(), 2)], 0)
                .unwrap_err()
                .code,
            "PAYROLL_LIABILITY_AMBIGUOUS"
        );
        assert_eq!(
            obligation("withholding_tax", &[("a".into(), -1)], 0)
                .unwrap_err()
                .code,
            "PAYROLL_LIABILITY_AMBIGUOUS"
        );
        // Over-remitted balance is invalid.
        assert_eq!(
            obligation("withholding_tax", &[("a".into(), 10)], 11)
                .unwrap_err()
                .code,
            "PAYROLL_LIABILITY_INVALID"
        );
        let body = serde_json::to_string(&one).unwrap();
        assert_eq!(
            body,
            r#"{"kind":"withholding_tax","accountId":"acct-1","accruedMinor":1000,"remittedMinor":250,"outstandingMinor":750}"#
        );
    }

    #[test]
    fn thai_pack_is_the_retained_object() {
        let pack: serde_json::Value = serde_json::from_str(THAI_PACK_JSON).unwrap();
        assert_eq!(pack["adapter"], "thai-payroll-v1");
        assert_eq!(pack["rules"]["version"], "TH-2026-10-02-r1");
        assert_eq!(
            pack["rules"]["taxBands"][7]["upToMinor"],
            serde_json::Value::Null
        );
        assert_eq!(pack["sources"][0]["kind"], "withholding_method");
    }

    #[test]
    fn summary_scope_mirrors_retained_scope_read() {
        let company = actor(&[], None);
        let scope = summary_scope(&company);
        assert_eq!(scope.company_id, "acme-co");
        assert_eq!(scope.kind, "company");
        assert_eq!(scope.id, "acme-co");

        let branch = actor(&[], Some("br-1"));
        let scope = summary_scope(&branch);
        assert_eq!(scope.kind, "branch");
        assert_eq!(scope.id, "br-1");

        let mut both = actor(&[], Some("br-1"));
        both.department_id = Some("dept-1".into());
        let scope = summary_scope(&both);
        assert_eq!(scope.kind, "department");
        assert_eq!(scope.id, "dept-1");
    }

    #[test]
    fn summary_gates_mirror_retained_application() {
        let company = actor(&["payroll.read", "people.manage"], None);
        assert!(can_manage_people(&company));
        assert!(summary_runs_visible(&company));

        let plain = actor(&["people.view"], None);
        assert!(!can_manage_people(&plain));
        assert!(!summary_runs_visible(&plain));

        // Branch- or department-scoped actors never see the runs count,
        // even with payroll.read.
        let branch = actor(&["payroll.read", "people.manage"], Some("br-1"));
        assert!(can_manage_people(&branch));
        assert!(!summary_runs_visible(&branch));
        let mut department = actor(&["payroll.read"], None);
        department.department_id = Some("dept-1".into());
        assert!(!summary_runs_visible(&department));
    }

    #[test]
    fn summary_field_order_is_retained() {
        let dto = SummaryDto {
            people: 10,
            active: 7,
            contractors: 3,
            payroll_runs: 5,
            pending_leave: 9,
        };
        assert_eq!(
            serde_json::to_string(&dto).unwrap(),
            r#"{"people":10,"active":7,"contractors":3,"payrollRuns":5,"pendingLeave":9}"#
        );
    }

    #[test]
    fn schedule_field_order_is_retained() {
        let schedule = ScheduleDto {
            id: "group-1".into(),
            frequency: "monthly".into(),
            timezone: "Asia/Bangkok".into(),
            currency: "THB".into(),
            enabled: true,
            pay_delay_days: 5,
            anchor_date: None,
            version: 3,
        };
        assert_eq!(
            serde_json::to_string(&schedule).unwrap(),
            r#"{"id":"group-1","frequency":"monthly","timezone":"Asia/Bangkok","currency":"THB","enabled":true,"payDelayDays":5,"anchorDate":null,"version":3}"#
        );
    }

    fn create_body() -> serde_json::Value {
        serde_json::json!({
            "engagementId": "eng-1",
            "expectedEngagementVersion": 2,
            "taxYear": 2026,
            "effectiveFrom": "2026-01-01",
            "effectiveTo": "2026-12-31",
            "verifiedAnnualDeductionsMinor": 6000000,
            "scheduledPaysInYear": 12,
            "socialSecurityEligible": true,
            "openingThroughDate": "2025-12-31",
            "openingTaxableMinor": 100,
            "openingIrregularMinor": 50,
            "openingWithheldMinor": 10,
            "priorIncomeComplete": true,
            "evidenceRef": "  form-2026-evidence  "
        })
    }

    #[test]
    fn thai_create_schema_trims_and_rejects_unknown_keys() {
        let parsed = parse_create_thai_profile(&create_body()).unwrap();
        assert_eq!(parsed.evidence_ref, "form-2026-evidence");
        assert_eq!(parsed.social_security_exemption_evidence, None);
        let mut unknown = create_body();
        unknown["extra"] = serde_json::json!(true);
        assert!(parse_create_thai_profile(&unknown).is_err());
        let mut bad_date = create_body();
        bad_date["effectiveFrom"] = serde_json::json!("2026-02-30");
        assert!(parse_create_thai_profile(&bad_date).is_err());
        let mut bad_amount = create_body();
        bad_amount["openingTaxableMinor"] = serde_json::json!(-1);
        assert!(parse_create_thai_profile(&bad_amount).is_err());
        let mut bad_year = create_body();
        bad_year["taxYear"] = serde_json::json!(1999);
        assert!(parse_create_thai_profile(&bad_year).is_err());
        let mut null_evidence = create_body();
        null_evidence["socialSecurityExemptionEvidence"] = serde_json::Value::Null;
        assert!(parse_create_thai_profile(&null_evidence).is_err());
        let mut short_evidence = create_body();
        short_evidence["evidenceRef"] = serde_json::json!("short");
        let err = parse_create_thai_profile(&short_evidence).unwrap_err();
        assert_eq!(err.code, "VALIDATION_FAILED");
        assert_eq!(err.kind, FailureKind::InvalidInput);
    }

    #[test]
    fn thai_decision_schema_bounds() {
        let parsed = parse_decide_thai_profile(&serde_json::json!({
            "expectedVersion": 1, "action": "approve", "reason": "  reviewed evidence  "
        }))
        .unwrap();
        assert_eq!(parsed.reason, "reviewed evidence");
        assert!(parse_decide_thai_profile(&serde_json::json!({
            "expectedVersion": 1, "action": "reject", "reason": "reviewed evidence"
        }))
        .is_err());
        assert!(parse_decide_thai_profile(&serde_json::json!({
            "expectedVersion": 0, "action": "approve", "reason": "reviewed evidence"
        }))
        .is_err());
        assert!(parse_decide_thai_profile(&serde_json::json!({
            "expectedVersion": 1, "action": "approve", "reason": "short"
        }))
        .is_err());
        assert!(parse_decide_thai_profile(&serde_json::json!({
            "expectedVersion": 1, "action": "approve", "reason": "reviewed evidence", "x": 1
        }))
        .is_err());
    }

    #[test]
    fn thai_result_field_order_is_retained() {
        let result = ThaiProfileResult {
            id: "thai-payroll-profile-k1".into(),
            status: "draft".into(),
            version: 1,
        };
        assert_eq!(
            serde_json::to_string(&result).unwrap(),
            r#"{"id":"thai-payroll-profile-k1","status":"draft","version":1}"#
        );
        assert!(valid_command_key("command-key-1"));
        assert!(!valid_command_key("short"));
    }
}
