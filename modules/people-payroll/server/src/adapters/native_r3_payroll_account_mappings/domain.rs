//! Pure DTOs, schema gates and decision order for the payroll
//! account-mapping / cost-assignment writes
//! `savePayrollAccountMapping`, `verifyPayrollCostAssignment` and
//! `approvePayrollAccountMapping` (retained application
//! `application/people-payroll.ts`, schemas
//! `domain/people-payroll.ts`). No I/O here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const OP_SAVE: &str = "people.payroll.mapping.save";
pub const OP_APPROVE: &str = "people.payroll.mapping.approve";
pub const OP_VERIFY: &str = "people.cost-assignment.verify";
pub const MAX_BODY: usize = 64 * 1024;

/// Account-id fields of `payrollAccountMappingSchema` in zod
/// output order (required three first).
pub const ACCOUNT_FIELDS: [&str; 13] = [
    "chartId",
    "expenseAccountId",
    "netPayableAccountId",
    "taxPayableAccountId",
    "employerContributionAccountId",
    "employerExpenseAccountId",
    "socialSecurityPayableAccountId",
    "advanceReceivableAccountId",
    "benefitPayableAccountId",
    "otherDeductionPayableAccountId",
    "serviceChargeExpenseAccountId",
    "overtimeExpenseAccountId",
    "bonusExpenseAccountId",
];

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MappingActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub role: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl MappingActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }

    /// Retained `samePerson(actor, userId)` over the header actor.
    pub fn same_person(&self, user_id: &str) -> bool {
        self.user_id == user_id
    }
}

/// Parsed `payrollAccountMappingSchema` (non-strict; unknown keys
/// stripped, optional account fields absent when undefined).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SaveInput {
    pub chart_id: String,
    /// `(field, account_id)` in schema order, required included.
    pub accounts: Vec<(String, String)>,
}

/// Parsed `payrollCostVerificationSchema` (strict).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VerifyInput {
    pub expected_version: i64,
    pub evidence_ref: String,
}

/// Retained results under `{data}`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SaveResult {
    pub id: String,
    #[serde(rename = "payGroupId")]
    pub pay_group_id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct VerifyResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ApproveResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// `people_payroll_rd_payroll_active_pay_group` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GroupRow {
    pub id: String,
    pub currency: String,
}

/// `finance_rd_payroll_chart_base_currency` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ChartRow {
    pub base_currency: String,
}

/// `finance_rd_payroll_mapping_accounts` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccountRow {
    pub id: String,
    pub currency: String,
    pub category: String,
}

/// `people_payroll_rd_payroll_account_mapping_row` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MappingRow {
    pub pay_group_id: String,
    pub created_by: String,
    pub status: String,
    pub version: i64,
}

/// `people_payroll_rd_payroll_cost_assignment_detail` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AssignmentRow {
    pub engagement_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub evidence_status: String,
    pub source: String,
    pub version: i64,
    pub current_branch_id: Option<String>,
    pub current_department_id: Option<String>,
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_ACCOUNT_MAPPINGS_UNAVAILABLE",
        "The native People Payroll account-mapping service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_ACCOUNT_MAPPINGS_CONFIG_INVALID",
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
pub fn require_permission(actor: &MappingActor, permission: &str) -> Result<(), BusinessError> {
    if !actor.has(permission) {
        return Err(permission_required());
    }
    Ok(())
}

/// Retained Company-scope gate (branch/department must be absent).
pub fn require_company_scope(
    actor: &MappingActor,
    message: &'static str,
) -> Result<(), BusinessError> {
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(err(
            FailureKind::Forbidden,
            "COMPANY_PAYROLL_SCOPE_REQUIRED",
            message,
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

/// Retained commit key gate: `/^[a-zA-Z0-9:_.-]{8,180}$/`.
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

/// Retained commit fingerprint (gateway-header actor shape).
pub fn request_hash(
    actor: &MappingActor,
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

fn positive(value: &Value) -> Option<i64> {
    let number = if value.is_i64() || value.is_u64() {
        value.as_i64()?
    } else {
        return None;
    };
    (number > 0).then_some(number)
}

/// `payrollAccountMappingSchema` parse (non-strict).
pub fn parse_save(body: &Value) -> Result<SaveInput, BusinessError> {
    let message = "Use the exact payroll account-mapping fields with valid values.";
    let object = body.as_object().ok_or_else(|| validation(message))?;
    let mut accounts: Vec<(String, String)> = Vec::new();
    for field in ACCOUNT_FIELDS {
        match object.get(field) {
            Some(Value::String(text)) if !text.is_empty() => {
                accounts.push((field.to_owned(), text.clone()));
            }
            Some(_) => return Err(validation(message)),
            None => {
                if matches!(
                    field,
                    "chartId" | "expenseAccountId" | "netPayableAccountId"
                ) {
                    return Err(validation(message));
                }
            }
        }
    }
    let chart_id = accounts[0].1.clone();
    Ok(SaveInput { chart_id, accounts })
}

/// JSON fingerprint / stored `accounts_json` of parsed save input
/// (zod output order; undefined optionals dropped as in
/// `JSON.stringify`).
pub fn save_input_json(input: &SaveInput) -> String {
    let parts: Vec<String> = input
        .accounts
        .iter()
        .map(|(name, value)| format!("{}:{}", quoted(name), quoted(value)))
        .collect();
    format!("{{{}}}", parts.join(","))
}

/// Unique mapped account ids in retained entry order (`chartId`
/// excluded: it does not end with `AccountId`).
pub fn mapped_ids(input: &SaveInput) -> Vec<String> {
    let mut ids: Vec<String> = Vec::new();
    for (field, value) in &input.accounts {
        if field.ends_with("AccountId") && !ids.contains(value) {
            ids.push(value.clone());
        }
    }
    ids
}

/// Retained per-field account category requirement.
pub fn required_category(field: &str) -> &'static str {
    if field == "advanceReceivableAccountId" {
        "asset"
    } else if field == "expenseAccountId" || field.ends_with("ExpenseAccountId") {
        "expense"
    } else {
        "liability"
    }
}

/// Retained dynamic category-failure message.
pub fn category_message(field: &str, required: &str) -> BusinessError {
    let text = format!("{field} must point to an active {required} account.");
    err(
        FailureKind::InvalidInput,
        "PAYROLL_ACCOUNT_INVALID",
        Box::leak(text.into_boxed_str()),
    )
}

/// `payrollCostVerificationSchema` parse (strict; reason trimmed
/// via `evidenceRef` trim).
pub fn parse_verify(body: &Value) -> Result<VerifyInput, BusinessError> {
    let message = "Use the exact cost-verification fields with valid values.";
    let object = body.as_object().ok_or_else(|| validation(message))?;
    for key in object.keys() {
        if !matches!(key.as_str(), "expectedVersion" | "evidenceRef") {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Unrecognized key(s) in object",
            ));
        }
    }
    let expected_version = object
        .get("expectedVersion")
        .and_then(positive)
        .ok_or_else(|| validation(message))?;
    let evidence_ref = object
        .get("evidenceRef")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|raw| (8..=500).contains(&raw.chars().count()))
        .ok_or_else(|| validation(message))?;
    Ok(VerifyInput {
        expected_version,
        evidence_ref: evidence_ref.to_owned(),
    })
}

/// JSON fingerprint of parsed cost-verification input.
pub fn verify_input_json(input: &VerifyInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"evidenceRef\":{}}}",
        input.expected_version,
        quoted(&input.evidence_ref)
    )
}

/// Approve body `{expectedVersion}` (handler inline schema).
pub fn parse_expected_version(body: &Value) -> Result<i64, BusinessError> {
    body.as_object()
        .and_then(|object| object.get("expectedVersion"))
        .and_then(positive)
        .ok_or_else(|| validation("Expected number to be a positive integer"))
}

pub fn expected_version_json(expected_version: i64) -> String {
    format!("{{\"expectedVersion\":{expected_version}}}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn save_parse_strips_unknown_and_keeps_order() {
        let parsed = parse_save(&json!({
            "chartId":"chart-1","expenseAccountId":"acc-e","netPayableAccountId":"acc-n",
            "taxPayableAccountId":"acc-t","bogus":1
        }))
        .unwrap();
        assert_eq!(
            save_input_json(&parsed),
            "{\"chartId\":\"chart-1\",\"expenseAccountId\":\"acc-e\",\"netPayableAccountId\":\"acc-n\",\"taxPayableAccountId\":\"acc-t\"}"
        );
        assert_eq!(mapped_ids(&parsed).len(), 3);
        assert!(parse_save(&json!({"chartId":"c","expenseAccountId":"e"})).is_err());
    }

    #[test]
    fn verify_strict_and_trim() {
        let parsed =
            parse_verify(&json!({"expectedVersion":2,"evidenceRef":"  evidence-1  "})).unwrap();
        assert_eq!(parsed.evidence_ref, "evidence-1");
        assert!(
            parse_verify(&json!({"expectedVersion":2,"evidenceRef":"evidence-1","x":1})).is_err()
        );
        assert!(parse_verify(&json!({"expectedVersion":2,"evidenceRef":"short"})).is_err());
    }

    #[test]
    fn categories_match_retained_rule() {
        assert_eq!(required_category("advanceReceivableAccountId"), "asset");
        assert_eq!(required_category("expenseAccountId"), "expense");
        assert_eq!(required_category("bonusExpenseAccountId"), "expense");
        assert_eq!(required_category("netPayableAccountId"), "liability");
        assert_eq!(required_category("chartId"), "liability");
    }
}
