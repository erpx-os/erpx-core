//! Pure DTOs, schema gates and error constructors for the organization
//! writes D19-D22: `saveLevelLeaveDefault`, `submitCompanyBusinessAcceptance`,
//! `decideCompanyBusinessAcceptance`, `revokeCompanyBusinessAcceptance`
//! (retained organization-server domain/application `staff-defaults` and
//! `company-business-acceptance`). No I/O here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const OP_LEAVE_SAVE: &str = "level.leave-default.save";
pub const OP_ACCEPT_SUBMIT: &str = "organization.company-acceptance.submit";
pub const OP_ACCEPT_REVIEW: &str = "organization.company-acceptance.review";
pub const OP_ACCEPT_REVOKE: &str = "organization.company-acceptance.revoke";
pub const MAX_BODY: usize = 64 * 1024;

/// Gateway-trusted actor for the organization-write gates.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct OrgActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    /// `WorkContext.scope.kind` as forwarded (`x-erpx-context-scope`);
    /// absent header derives holding/branch/department from workspace ids.
    pub scope_kind: String,
}

impl OrgActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
    /// Retained `requireCompanyScope`: holding scope, no branch/department.
    pub fn company_scoped(&self) -> bool {
        self.branch_id.is_none() && self.department_id.is_none() && self.scope_kind == "holding"
    }
}

/// Retained `samePerson(actor, otherUserId)` under the gateway-header
/// actor (user-id equality; IAM person-link set is not carried).
pub fn same_person(actor: &OrgActor, other: &str) -> bool {
    actor.user_id == other
}

/// Parsed `levelLeaveInput` (zod non-strict).
#[derive(Clone, Debug, PartialEq)]
pub struct LeaveInput {
    pub annual_days: f64,
    pub sick_days: f64,
    pub expected_version: i64,
}

/// Parsed `companyAcceptanceSubmitSchema` (reason trimmed by zod).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SubmitInput {
    pub reason: String,
}

/// Parsed `companyAcceptanceDecisionSchema`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DecisionInput {
    pub expected_version: i64,
    pub decision: String,
    pub reason: String,
}

/// Parsed `companyAcceptanceRevokeSchema`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RevokeInput {
    pub expected_version: i64,
    pub reason: String,
}

/// `company_business_acceptance` row projection (`SELECT *`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AcceptanceRow {
    pub status: String,
    pub version: i64,
    pub requested_by: String,
    pub reviewed_by: Option<String>,
    pub reason: String,
    pub review_reason: Option<String>,
    pub updated_at: i64,
}

/// `readChecks` facts for the acceptance submit gate.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct AcceptanceChecks {
    pub company_status: Option<String>,
    pub company_name: Option<String>,
    pub branches: i64,
    pub levels: i64,
    pub ceo: i64,
    pub incomplete: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Check {
    pub id: &'static str,
    pub label: &'static str,
    pub ready: bool,
    pub owner: &'static str,
    pub detail: String,
}

/// Retained `readChecks` order/labels/details.
pub fn read_checks(facts: &AcceptanceChecks) -> Vec<Check> {
    vec![
        Check {
            id: "company-active",
            label: "Company identity is active",
            ready: facts.company_status.as_deref() == Some("active"),
            owner: "Company administrator",
            detail: facts
                .company_name
                .clone()
                .unwrap_or_else(|| "Company record is unavailable.".to_owned()),
        },
        Check {
            id: "branch-ready",
            label: "At least one active branch",
            ready: facts.branches > 0,
            owner: "Company administrator",
            detail: if facts.branches > 0 {
                format!("{} active branch(es)", facts.branches)
            } else {
                "Create and approve the first branch.".to_owned()
            },
        },
        Check {
            id: "levels-ready",
            label: "Six numbered staff levels",
            ready: facts.levels == 6,
            owner: "Company HR administrator",
            detail: if facts.levels == 6 {
                "Levels 1–6 are installed.".to_owned()
            } else {
                "Install all six numbered levels.".to_owned()
            },
        },
        Check {
            id: "ceo-ready",
            label: "Active CEO position",
            ready: facts.ceo == 1,
            owner: "People administrator",
            detail: if facts.ceo == 1 {
                "One active CEO position is configured.".to_owned()
            } else {
                "Create exactly one active CEO position.".to_owned()
            },
        },
        Check {
            id: "staff-ready",
            label: "Active staff have an organization placement",
            ready: facts.incomplete == 0,
            owner: "People manager",
            detail: if facts.incomplete == 0 {
                "All active staff have a level and position.".to_owned()
            } else {
                format!(
                    "{} active staff record(s) need a level or position.",
                    facts.incomplete
                )
            },
        },
    ]
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_ORG_WRITES_UNAVAILABLE",
        "The native People Payroll organization service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_ORG_WRITES_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

pub fn err(kind: FailureKind, code: &'static str, message: String) -> BusinessError {
    // `BusinessError` carries `&'static str` (sibling-slice pattern:
    // dynamic messages are leaked once at construction).
    BusinessError::new(kind, code, Box::leak(message.into_boxed_str()))
}

pub fn validation(message: &'static str) -> BusinessError {
    invalid("VALIDATION_FAILED", message)
}

/// Retained `requirePermission(actor,'leave.policy.manage')`.
pub fn require_leave_policy(actor: &OrgActor) -> Result<(), BusinessError> {
    if !actor.has("leave.policy.manage") {
        return Err(err(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.".to_owned(),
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

/// Retained commit key gate (`nativePpLedgerCommit`):
/// `/^[a-zA-Z0-9:_.-]{8,180}$/`.
pub fn valid_commit_key(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

/// JS `JSON.stringify` number rendering for fingerprints.
pub fn js_number(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        serde_json::Number::from_f64(value)
            .map(|number| number.to_string())
            .unwrap_or_else(|| "null".to_owned())
    }
}

pub fn sha256_hex(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Retained commit fingerprint (`nativeOrganizationCommandCommit` hash
/// input under the gateway-header actor shape, as in sibling slices).
pub fn request_hash(
    actor: &OrgActor,
    operation: &str,
    record_id: &str,
    input_json: &str,
) -> String {
    sha256_hex(&format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":\"\",\"authority\":null,\"company\":{},\"branch\":null,\"department\":null,\"operation\":{},\"recordId\":{},\"input\":{}}}",
        quoted(&actor.user_id),
        quoted(&actor.assignment_id),
        quoted(&actor.company_id),
        quoted(operation),
        quoted(record_id),
        input_json,
    ))
}

/// JSON fingerprint of parsed `levelLeaveInput` (zod order).
pub fn leave_input_json(input: &LeaveInput) -> String {
    format!(
        "{{\"annualDays\":{},\"sickDays\":{},\"expectedVersion\":{}}}",
        js_number(input.annual_days),
        js_number(input.sick_days),
        input.expected_version,
    )
}

/// JSON fingerprint of parsed `companyAcceptanceSubmitSchema`.
pub fn submit_input_json(input: &SubmitInput) -> String {
    format!("{{\"reason\":{}}}", quoted(&input.reason))
}

/// JSON fingerprint of parsed `companyAcceptanceDecisionSchema`.
pub fn decision_input_json(input: &DecisionInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"decision\":{},\"reason\":{}}}",
        input.expected_version,
        quoted(&input.decision),
        quoted(&input.reason),
    )
}

/// JSON fingerprint of parsed `companyAcceptanceRevokeSchema`.
pub fn revoke_input_json(input: &RevokeInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        input.expected_version,
        quoted(&input.reason),
    )
}

fn number(body: &Value, field: &str) -> Option<f64> {
    body.get(field)?.as_f64().filter(|value| value.is_finite())
}

fn integer(body: &Value, field: &str) -> Option<i64> {
    let value = body.get(field)?;
    if value.is_i64() || value.is_u64() {
        value.as_i64()
    } else {
        None
    }
}

fn reason(body: &Value) -> Result<String, BusinessError> {
    let raw = body
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(|| validation("String is required."))?;
    let trimmed = raw.trim();
    if trimmed.chars().count() < 3 {
        return Err(validation("String must contain at least 3 character(s)."));
    }
    if trimmed.chars().count() > 2000 {
        return Err(validation("String must contain at most 2000 character(s)."));
    }
    Ok(trimmed.to_owned())
}

/// Parse `levelLeaveInput`: days in `[0,365]`, version int `>=0`.
pub fn parse_leave(body: &Value) -> Result<LeaveInput, BusinessError> {
    let object = body
        .as_object()
        .ok_or_else(|| validation("Expected object, received value."))?;
    let _ = object;
    let days = |field: &str| -> Result<f64, BusinessError> {
        let value = number(body, field).ok_or_else(|| validation("Number is required."))?;
        if !(0.0..=365.0).contains(&value) {
            return Err(validation("Number must be greater than or equal to 0."));
        }
        Ok(value)
    };
    let expected_version = integer(body, "expectedVersion")
        .filter(|value| *value >= 0)
        .ok_or_else(|| validation("Number must be greater than or equal to 0."))?;
    Ok(LeaveInput {
        annual_days: days("annualDays")?,
        sick_days: days("sickDays")?,
        expected_version,
    })
}

/// Parse `companyAcceptanceSubmitSchema`.
pub fn parse_submit(body: &Value) -> Result<SubmitInput, BusinessError> {
    if !body.is_object() {
        return Err(validation("Expected object, received value."));
    }
    Ok(SubmitInput {
        reason: reason(body)?,
    })
}

/// Parse `companyAcceptanceDecisionSchema`.
pub fn parse_decision(body: &Value) -> Result<DecisionInput, BusinessError> {
    if !body.is_object() {
        return Err(validation("Expected object, received value."));
    }
    let expected_version = integer(body, "expectedVersion")
        .filter(|value| *value > 0)
        .ok_or_else(|| validation("Number must be greater than 0."))?;
    let decision = body
        .get("decision")
        .and_then(Value::as_str)
        .filter(|value| *value == "accept" || *value == "reject")
        .ok_or_else(|| validation("Invalid enum value."))?
        .to_owned();
    Ok(DecisionInput {
        expected_version,
        decision,
        reason: reason(body)?,
    })
}

/// Parse `companyAcceptanceRevokeSchema`.
pub fn parse_revoke(body: &Value) -> Result<RevokeInput, BusinessError> {
    if !body.is_object() {
        return Err(validation("Expected object, received value."));
    }
    let expected_version = integer(body, "expectedVersion")
        .filter(|value| *value > 0)
        .ok_or_else(|| validation("Number must be greater than 0."))?;
    Ok(RevokeInput {
        expected_version,
        reason: reason(body)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_retained_schemas() {
        let leave =
            parse_leave(&json!({"annualDays": 6, "sickDays": 30.5, "expectedVersion": 1})).unwrap();
        assert_eq!(leave.annual_days, 6.0);
        assert_eq!(
            leave_input_json(&leave),
            "{\"annualDays\":6,\"sickDays\":30.5,\"expectedVersion\":1}"
        );
        assert!(
            parse_leave(&json!({"annualDays": 400, "sickDays": 1, "expectedVersion": 0})).is_err()
        );
        let submit = parse_submit(&json!({"reason": "  ready now  "})).unwrap();
        assert_eq!(submit.reason, "ready now");
        assert!(parse_submit(&json!({"reason": "no"})).is_err());
        assert!(
            parse_decision(&json!({"expectedVersion": 1, "decision": "hold", "reason": "ready"}))
                .is_err()
        );
    }

    #[test]
    fn checks_match_retained_labels() {
        let facts = AcceptanceChecks {
            company_status: Some("active".into()),
            company_name: Some("Acme".into()),
            branches: 2,
            levels: 6,
            ceo: 1,
            incomplete: 0,
        };
        let checks = read_checks(&facts);
        assert!(checks.iter().all(|check| check.ready));
        assert_eq!(checks[2].detail, "Levels 1–6 are installed.");
    }
}
