//! Pure DTOs, gates and validation for the seven retained payroll-run
//! writes this slice owns: adjustment create/edit, correction
//! request/decide, submit-review, export-review and accounting-preview.
//! Logic mirrors the retained TypeScript applications
//! (`application/payroll-adjustments.ts`, the correction/review/accounting
//! functions in `application/people-payroll.ts`,
//! `application/payroll-readiness.ts` `submitPayrollReview`) and the zod
//! schemas in `domain/payroll-adjustments.ts`,
//! `domain/people-payroll.ts` and `domain/payroll-readiness.ts`. No I/O.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde::Deserialize;

/// Gateway-injected work context (mirrors the sibling R3 slices).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RunWritesActor {
    pub company_id: String,
    pub holding_id: Option<String>,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl RunWritesActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|held| held == permission)
    }

    pub fn company_scoped(&self) -> bool {
        self.branch_id.is_none() && self.department_id.is_none()
    }

    /// Retained `samePerson(actor, userId)` (`platform/contracts` iam):
    /// the gateway actor carries no `iam.personUserIds` list, so this is
    /// the direct user-id equality arm only (see the lane report).
    pub fn same_person(&self, user_id: Option<&str>) -> bool {
        user_id == Some(self.user_id.as_str())
    }

    pub fn to_deferred(&self) -> crate::adapters::native_r3_payroll_deferred::DeferredActor {
        crate::adapters::native_r3_payroll_deferred::DeferredActor {
            company_id: self.company_id.clone(),
            user_id: self.user_id.clone(),
            assignment_id: self.assignment_id.clone(),
            role: self.role.clone(),
            permissions: self.permissions.clone(),
            branch_id: self.branch_id.clone(),
            department_id: self.department_id.clone(),
        }
    }

    /// Receipt authority envelope (payroll-run ledger shape).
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

/// One exact registered browser origin/Holding pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RunWritesTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

pub fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

pub fn business(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

pub fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    business(FailureKind::Conflict, code, message)
}

pub fn not_found(code: &'static str, message: &'static str) -> BusinessError {
    business(FailureKind::NotFound, code, message)
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_RUN_WRITES_UNAVAILABLE",
        "The native People Payroll run-write service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_RUN_WRITES_CONFIG_INVALID",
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

pub fn require_permission(actor: &RunWritesActor, permission: &str) -> Result<(), BusinessError> {
    if actor.has(permission) {
        Ok(())
    } else {
        Err(permission_required())
    }
}

/// Retained company-scope gates; the message differs per endpoint.
pub fn require_company_scope(
    actor: &RunWritesActor,
    message: &'static str,
) -> Result<(), BusinessError> {
    if actor.company_scoped() {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_PAYROLL_SCOPE_REQUIRED",
            message,
        ))
    }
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

/// Retained commit key guard (`/^[a-zA-Z0-9:_.-]{8,180}$/`).
pub fn valid_command_key(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b':' || b == b'_' || b == b'.' || b == b'-')
}

pub fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin for this action.",
    )
}

/// `minorToDecimal(value, 2)` (`platform/contracts` money).
pub fn minor_to_decimal(minor: i64) -> String {
    let negative = minor < 0;
    let absolute = minor.unsigned_abs();
    format!(
        "{}{}.{:02}",
        if negative { "-" } else { "" },
        absolute / 100,
        absolute % 100
    )
}

/// `payrollCsvCell` (`domain/people-payroll.ts`): formula-prefix guard,
/// then quoted with doubled quotes.
pub fn csv_cell(value: &str) -> String {
    let raw = value;
    let prefix_len = raw.len()
        - raw
            .trim_start_matches(|c: char| c.is_whitespace() || (c as u32) < 0x20)
            .len();
    let rest = &raw[prefix_len..];
    let safe = if rest.starts_with(['=', '+', '-', '@']) {
        format!("'{raw}")
    } else {
        raw.to_owned()
    };
    format!("\"{}\"", safe.replace('"', "\"\""))
}

/// Zod `z.string().date()` shape plus real-calendar check.
pub fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |start: usize, len: usize| -> Option<i64> {
        value[start..start + len].parse().ok()
    };
    let (Some(year), Some(month), Some(day)) =
        (digits(0, 4), digits(5, 2), digits(8, 2))
    else {
        return false;
    };
    if !(1..=12).contains(&month) {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = [
        31,
        if leap { 29 } else { 28 },
        31, 30, 31, 30, 31, 31, 30, 31, 30, 31,
    ][(month - 1) as usize];
    (1..=days).contains(&day)
}

fn trimmed_len(value: &str, min: usize, max: usize) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.len() >= min && trimmed.len() <= max {
        Some(trimmed.to_owned())
    } else {
        None
    }
}

const MAX_SAFE: i64 = 9_007_199_254_740_991;

fn safe_nonnegative(value: i64) -> Result<i64, BusinessError> {
    if (0..=MAX_SAFE).contains(&value) {
        Ok(value)
    } else {
        Err(invalid("Amounts must be nonnegative safe integers."))
    }
}

fn positive_version(value: i64) -> Result<i64, BusinessError> {
    if value >= 1 && value <= MAX_SAFE {
        Ok(value)
    } else {
        Err(invalid("Expected version must be a positive integer."))
    }
}

/// `payrollAdjustmentValuesSchema` (strict, refined).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdjustmentValues {
    pub taxable_arrears_minor: i64,
    #[serde(default)]
    pub non_taxable_arrears_minor: i64,
    #[serde(default)]
    pub social_security_wage_minor: i64,
    #[serde(default)]
    pub time_entry_ids: Vec<String>,
    pub reason: String,
    pub evidence_ref: String,
}

impl AdjustmentValues {
    pub fn validate(&self) -> Result<Self, BusinessError> {
        let taxable = safe_nonnegative(self.taxable_arrears_minor)?;
        let non_taxable = safe_nonnegative(self.non_taxable_arrears_minor)?;
        let ssw = safe_nonnegative(self.social_security_wage_minor)?;
        if ssw > taxable {
            return Err(invalid(
                "Contribution wages cannot exceed taxable arrears.",
            ));
        }
        if self.time_entry_ids.len() > 100
            || self.time_entry_ids.iter().any(|id| id.is_empty())
        {
            return Err(invalid("Select at most 100 late time sources."));
        }
        Ok(Self {
            taxable_arrears_minor: taxable,
            non_taxable_arrears_minor: non_taxable,
            social_security_wage_minor: ssw,
            time_entry_ids: self.time_entry_ids.clone(),
            reason: trimmed_len(&self.reason, 10, 2000)
                .ok_or_else(|| invalid("Reason must be between 10 and 2000 characters."))?,
            evidence_ref: trimmed_len(&self.evidence_ref, 8, 2000).ok_or_else(|| {
                invalid("Evidence reference must be between 8 and 2000 characters.")
            })?,
        })
    }
}

/// `payrollAdjustmentCreateSchema` (strict).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdjustmentCreateInput {
    pub expected_version: i64,
    pub original_item_id: String,
    pub country_pack_id: String,
    pub pay_date: String,
    pub source_ref: String,
    pub values: AdjustmentValues,
}

impl AdjustmentCreateInput {
    pub fn validate(&self) -> Result<Self, BusinessError> {
        if self.original_item_id.is_empty() || self.country_pack_id.is_empty() {
            return Err(invalid("Select the original payroll item and country pack."));
        }
        if !valid_date(&self.pay_date) {
            return Err(invalid("Pay date must be a valid date."));
        }
        Ok(Self {
            expected_version: positive_version(self.expected_version)?,
            original_item_id: self.original_item_id.clone(),
            country_pack_id: self.country_pack_id.clone(),
            pay_date: self.pay_date.clone(),
            source_ref: trimmed_len(&self.source_ref, 8, 200).ok_or_else(|| {
                invalid("Source reference must be between 8 and 200 characters.")
            })?,
            values: self.values.validate()?,
        })
    }
}

/// `payrollAdjustmentEditSchema` (strict).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AdjustmentEditInput {
    pub expected_version: i64,
    pub values: AdjustmentValues,
}

impl AdjustmentEditInput {
    pub fn validate(&self) -> Result<Self, BusinessError> {
        Ok(Self {
            expected_version: positive_version(self.expected_version)?,
            values: self.values.validate()?,
        })
    }
}

/// `payrollCorrectionRequestSchema` (strict).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CorrectionRequestInput {
    pub expected_version: i64,
    pub reason: String,
    #[serde(default)]
    pub attachment_set_ids: Vec<String>,
}

impl CorrectionRequestInput {
    pub fn validate(&self) -> Result<Self, BusinessError> {
        if self.attachment_set_ids.len() > 20
            || self.attachment_set_ids.iter().any(|id| id.is_empty())
        {
            return Err(invalid("Select at most 20 attachment sets."));
        }
        Ok(Self {
            expected_version: positive_version(self.expected_version)?,
            reason: trimmed_len(&self.reason, 3, 2000)
                .ok_or_else(|| invalid("Reason must be between 3 and 2000 characters."))?,
            attachment_set_ids: self.attachment_set_ids.clone(),
        })
    }
}

/// `payrollCorrectionDecisionSchema` (strict).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CorrectionDecisionInput {
    pub expected_version: i64,
    pub action: String,
    pub reason: String,
}

impl CorrectionDecisionInput {
    pub fn validate(&self) -> Result<Self, BusinessError> {
        if !matches!(self.action.as_str(), "approve" | "reject" | "cancel") {
            return Err(invalid("Action must be approve, reject or cancel."));
        }
        Ok(Self {
            expected_version: positive_version(self.expected_version)?,
            action: self.action.clone(),
            reason: trimmed_len(&self.reason, 3, 2000)
                .ok_or_else(|| invalid("Reason must be between 3 and 2000 characters."))?,
        })
    }
}

/// `payrollSubmitReviewSchema` (strict).
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SubmitReviewInput {
    pub expected_version: i64,
    pub input_digest: String,
}

impl SubmitReviewInput {
    pub fn validate(&self) -> Result<Self, BusinessError> {
        let digest_ok = self.input_digest.len() == 64
            && self
                .input_digest
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !digest_ok {
            return Err(invalid("Input digest must be a SHA-256 hex digest."));
        }
        Ok(Self {
            expected_version: positive_version(self.expected_version)?,
            input_digest: self.input_digest.clone(),
        })
    }
}

/// `payrollPostSchema` (strict) for accounting-preview.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PostInput {
    #[serde(default)]
    pub chart_id: Option<String>,
    #[serde(default)]
    pub period_id: Option<String>,
    #[serde(default)]
    pub entry_date: Option<String>,
    #[serde(default)]
    pub account_mapping_id: Option<String>,
    #[serde(default)]
    pub expense_account_id: Option<String>,
    #[serde(default)]
    pub net_payable_account_id: Option<String>,
    #[serde(default)]
    pub tax_payable_account_id: Option<String>,
    #[serde(default)]
    pub employer_contribution_account_id: Option<String>,
    #[serde(default)]
    pub employer_expense_account_id: Option<String>,
    #[serde(default)]
    pub social_security_payable_account_id: Option<String>,
    #[serde(default)]
    pub advance_receivable_account_id: Option<String>,
    #[serde(default)]
    pub benefit_payable_account_id: Option<String>,
    #[serde(default)]
    pub other_deduction_payable_account_id: Option<String>,
    #[serde(default)]
    pub service_charge_expense_account_id: Option<String>,
    #[serde(default)]
    pub overtime_expense_account_id: Option<String>,
    #[serde(default)]
    pub bonus_expense_account_id: Option<String>,
    pub expected_version: i64,
}

impl PostInput {
    pub fn validate(&self) -> Result<Self, BusinessError> {
        let accounts = [
            &self.chart_id,
            &self.period_id,
            &self.account_mapping_id,
            &self.expense_account_id,
            &self.net_payable_account_id,
            &self.tax_payable_account_id,
            &self.employer_contribution_account_id,
            &self.employer_expense_account_id,
            &self.social_security_payable_account_id,
            &self.advance_receivable_account_id,
            &self.benefit_payable_account_id,
            &self.other_deduction_payable_account_id,
            &self.service_charge_expense_account_id,
            &self.overtime_expense_account_id,
            &self.bonus_expense_account_id,
        ];
        if accounts.iter().any(|value| value.as_deref() == Some("")) {
            return Err(invalid("Account identifiers must not be empty."));
        }
        if let Some(date) = &self.entry_date {
            if !valid_date(date) {
                return Err(invalid("Entry date must be a valid date."));
            }
        }
        let mut out = self.clone();
        out.expected_version = positive_version(self.expected_version)?;
        Ok(out)
    }

    /// `[field, value]` pairs for `*AccountId` inputs, in schema order
    /// (the retained override scan iterates `Object.entries`).
    pub fn account_fields(&self) -> Vec<(&'static str, Option<&str>)> {
        vec![
            ("expenseAccountId", self.expense_account_id.as_deref()),
            ("netPayableAccountId", self.net_payable_account_id.as_deref()),
            (
                "taxPayableAccountId",
                self.tax_payable_account_id.as_deref(),
            ),
            (
                "employerContributionAccountId",
                self.employer_contribution_account_id.as_deref(),
            ),
            (
                "employerExpenseAccountId",
                self.employer_expense_account_id.as_deref(),
            ),
            (
                "socialSecurityPayableAccountId",
                self.social_security_payable_account_id.as_deref(),
            ),
            (
                "advanceReceivableAccountId",
                self.advance_receivable_account_id.as_deref(),
            ),
            (
                "benefitPayableAccountId",
                self.benefit_payable_account_id.as_deref(),
            ),
            (
                "otherDeductionPayableAccountId",
                self.other_deduction_payable_account_id.as_deref(),
            ),
            (
                "serviceChargeExpenseAccountId",
                self.service_charge_expense_account_id.as_deref(),
            ),
            (
                "overtimeExpenseAccountId",
                self.overtime_expense_account_id.as_deref(),
            ),
            (
                "bonusExpenseAccountId",
                self.bonus_expense_account_id.as_deref(),
            ),
        ]
    }
}

// ---------- store row DTOs ----------

/// One `people_payroll_rd_adj_time_sources` row.
#[derive(Clone, Debug, PartialEq)]
pub struct TimeSourceRow {
    pub id: String,
    pub version: i64,
    pub work_date: String,
    pub regular_hours: f64,
    pub overtime_hours: f64,
    pub cost_assignment_id: Option<String>,
    pub cost_branch_id: Option<String>,
    pub cost_department_id: Option<String>,
}

/// Native-lane-8 `statutory_country_pack` row.
#[derive(Clone, Debug, PartialEq)]
pub struct PackRow {
    pub id: String,
    pub status: String,
    pub rules_json: String,
    pub country_code: String,
    pub version: String,
    pub adapter_id: String,
    pub source_digest: String,
    pub record_version: i64,
}

/// Native-lane-8 `statutory_pay_group` row.
#[derive(Clone, Debug, PartialEq)]
pub struct PayGroupFact {
    pub country_code: String,
    pub currency: String,
    pub frequency: String,
}

/// `people_payroll_rd_payroll_correction_run` row.
#[derive(Clone, Debug, PartialEq)]
pub struct CorrectionRunRow {
    pub status: String,
    pub version: i64,
    pub revision: i64,
    pub input_digest: Option<String>,
    pub totals_json: String,
}

/// `people_payroll_rd_payroll_correction_detail` row.
#[derive(Clone, Debug, PartialEq)]
pub struct CorrectionDetailRow {
    pub status: String,
    pub version: i64,
    pub requested_by: Option<String>,
    pub run_id: Option<String>,
    pub run_version: Option<i64>,
    pub run_revision: Option<i64>,
    pub input_digest: Option<String>,
    pub run_status: Option<String>,
    pub current_run_version: Option<i64>,
    pub current_run_revision: Option<i64>,
    pub current_input_digest: Option<String>,
}

/// `people_payroll_rd_payroll_submit_review_run` row.
#[derive(Clone, Debug, PartialEq)]
pub struct SubmitRunRow {
    pub status: String,
    pub version: i64,
    pub input_digest: Option<String>,
}

/// `people_payroll_rd_payroll_export_run` row.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportRunRow {
    pub status: String,
    pub revision: i64,
    pub input_digest: Option<String>,
    pub currency: String,
    pub period_start: String,
    pub period_end: String,
}

/// One `people_payroll_rd_payroll_review_items` row.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportItemRow {
    pub legal_name: String,
    pub worker_type: String,
    pub gross_minor: i64,
    pub deductions_minor: i64,
    pub employer_cost_minor: i64,
    pub net_minor: i64,
    pub currency: String,
    pub input_snapshot_json: String,
}

/// `people_payroll_rd_adj_edit_row` projection used by the edit gate.
#[derive(Clone, Debug, PartialEq)]
pub struct EditRow {
    pub version: i64,
    pub status: String,
    pub submitted_by: Option<String>,
    pub preparer: String,
    pub source_snapshot_json: String,
    pub source_revision: i64,
    pub pay_date: String,
}

/// `people_payroll_rd_payroll_source_guards_run` row.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceGuardRun {
    pub company_id: String,
    pub pay_group_id: String,
    pub country_pack_id: Option<String>,
    pub pay_date: String,
    pub mode: String,
    pub period_start: String,
    pub period_end: String,
    pub currency: String,
    pub scope_engagement_id: Option<String>,
    pub adjustment_of_run_id: Option<String>,
}

/// `people_payroll_rd_payroll_post_run` row.
#[derive(Clone, Debug, PartialEq)]
pub struct PostRunRow {
    pub pay_group_id: String,
    pub period_end: String,
}

/// `people_payroll_rd_payroll_accrual_run` row.
#[derive(Clone, Debug, PartialEq)]
pub struct AccrualRunRow {
    pub status: String,
    pub version: i64,
    pub item_count: i64,
    pub invalid_items: i64,
    pub period_start: String,
    pub period_end: String,
    pub currency: String,
    pub totals_json: String,
}

/// `people_payroll_rd_payroll_account_mapping_approved[_id]` row.
#[derive(Clone, Debug, PartialEq)]
pub struct MappingRow {
    pub id: String,
    pub chart_id: String,
    pub accounts_json: String,
    pub version: i64,
}

/// Open-period row (`finance_rd_payroll_post_*`).
#[derive(Clone, Debug, PartialEq)]
pub struct PeriodRow {
    pub id: String,
    pub start_date: String,
}

/// One `people_payroll_rd_payroll_accrual_items` row: worker type plus
/// the whole row document for the accounting projection operand.
#[derive(Clone, Debug, PartialEq)]
pub struct AccrualItemRow {
    pub worker_type: String,
    pub document: serde_json::Value,
}

/// `finance_rd_payroll_accrual_accounts` row.
#[derive(Clone, Debug, PartialEq)]
pub struct ValidAccountRow {
    pub id: String,
    pub category: String,
    pub currency: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjustment_values_refine_and_trim() {
        let bad: AdjustmentValues = serde_json::from_value(serde_json::json!({
            "taxableArrearsMinor": 5, "socialSecurityWageMinor": 9,
            "reason": "  a long enough reason ", "evidenceRef": "evidence-1"
        }))
        .unwrap();
        assert_eq!(
            bad.validate().unwrap_err().code,
            "VALIDATION_FAILED"
        );
        let ok: AdjustmentValues = serde_json::from_value(serde_json::json!({
            "taxableArrearsMinor": 5,
            "reason": "  a long enough reason ", "evidenceRef": "evidence-1"
        }))
        .unwrap();
        let out = ok.validate().unwrap();
        assert_eq!(out.reason, "a long enough reason");
        assert_eq!(out.non_taxable_arrears_minor, 0);
    }

    #[test]
    fn submit_digest_and_dates_are_strict() {
        assert!(valid_date("2024-02-29"));
        assert!(!valid_date("2026-02-29"));
        assert!(!valid_date("2026-13-01"));
        let input: SubmitReviewInput = serde_json::from_value(serde_json::json!({
            "expectedVersion": 1, "inputDigest": "AB".repeat(32)
        }))
        .unwrap();
        assert!(input.validate().is_err());
    }

    #[test]
    fn money_and_csv_cells_match_retained_helpers() {
        assert_eq!(minor_to_decimal(12345), "123.45");
        assert_eq!(minor_to_decimal(-5), "-0.05");
        assert_eq!(minor_to_decimal(0), "0.00");
        assert_eq!(csv_cell("plain"), "\"plain\"");
        assert_eq!(csv_cell("=2+5"), "\"'=2+5\"");
        assert_eq!(csv_cell("  -x"), "\"'  -x\"");
        assert_eq!(csv_cell("a\"b"), "\"a\"\"b\"");
    }

    #[test]
    fn command_key_uses_retained_shape() {
        assert!(valid_command_key("adjust-001"));
        assert!(!valid_command_key("short"));
        assert!(!valid_command_key("has space in key"));
    }
}
