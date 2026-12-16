//! Native final-pay cancellation validation and read model.
//!
//! Mirrors the retained TypeScript domain: strict positive version fields,
//! trimmed reason length, the cancelled-view blocker order and the result
//! shape the browser caller validates before acknowledging the command.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use serde_json::Value;

/// Retained ledger operation (`operation='people.payroll.final-pay.cancel'`).
pub const CANCELLATION_OPERATION: &str = "people.payroll.final-pay.cancel";

/// Validated cancel input. Field order matches the retained wire shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FinalPayCancellationInput {
    pub expected_version: i64,
    pub expected_run_version: i64,
    pub expected_task_version: i64,
    pub expected_case_version: i64,
    pub reason: String,
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn positive(body: &Value, key: &str, message: &'static str) -> Result<i64, BusinessError> {
    body.get(key)
        .and_then(Value::as_i64)
        .filter(|value| *value > 0)
        .ok_or_else(|| invalid(message))
}

/// Strict parse of the retained `finalPayCancellationSchema`: exactly the
/// four positive integer versions plus a trimmed reason of 8..=1000 chars.
/// TS `.strict()` rejects extra keys with 422 VALIDATION_FAILED.
pub fn parse_input(body: &Value) -> Result<FinalPayCancellationInput, BusinessError> {
    let object = body
        .as_object()
        .ok_or_else(|| invalid("Use the final-pay cancellation input object."))?;
    const KEYS: [&str; 5] = [
        "expectedVersion",
        "expectedRunVersion",
        "expectedTaskVersion",
        "expectedCaseVersion",
        "reason",
    ];
    if object.len() != KEYS.len() || KEYS.iter().any(|key| !object.contains_key(*key)) {
        return Err(invalid(
            "Use the final-pay cancellation versions and reason only.",
        ));
    }
    let reason = positive_reason(body)?;
    Ok(FinalPayCancellationInput {
        expected_version: positive(body, "expectedVersion", "expectedVersion must be a positive integer.")?,
        expected_run_version: positive(body, "expectedRunVersion", "expectedRunVersion must be a positive integer.")?,
        expected_task_version: positive(body, "expectedTaskVersion", "expectedTaskVersion must be a positive integer.")?,
        expected_case_version: positive(body, "expectedCaseVersion", "expectedCaseVersion must be a positive integer.")?,
        reason,
    })
}

fn positive_reason(body: &Value) -> Result<String, BusinessError> {
    let raw = body
        .get("reason")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("reason must be text."))?;
    let reason = raw.trim();
    let length = reason.chars().count();
    if !(8..=1000).contains(&length) {
        return Err(invalid("reason must be 8 to 1000 characters."));
    }
    Ok(reason.to_owned())
}

/// Retained cancellation result wire shape.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FinalPayCancellationResult {
    pub id: String,
    #[serde(rename = "runId")]
    pub run_id: String,
    #[serde(rename = "taskId")]
    pub task_id: String,
    #[serde(rename = "caseId")]
    pub case_id: String,
    pub status: &'static str,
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

/// Retained cancellation view wire shape (`FinalPayCancellationView`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct FinalPayCancellationView {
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
    pub unavailable_reason: Option<&'static str>,
}

/// Blocker order of the retained application: already-cancelled, then
/// parent-active, then run-reviewed, then source-unavailable, else null.
#[allow(clippy::too_many_arguments)]
pub fn cancellation_blocker(
    status: &str,
    case_status: &str,
    task_status: &str,
    run_status: &str,
    reviewed: bool,
    no_money_effects: bool,
    mode: &str,
    clearance_type: Option<&str>,
    original_preparation: bool,
    original_parent_cancellation: bool,
) -> Option<&'static str> {
    if status == "cancelled" {
        return Some("already-cancelled");
    }
    if case_status != "cancelled" || task_status != "cancelled" {
        return Some("parent-active");
    }
    let unposted = matches!(run_status, "draft" | "calculating" | "failed" | "preview");
    if !unposted || reviewed || !no_money_effects {
        return Some("run-reviewed");
    }
    if status != "prepared"
        || mode != "final_pay"
        || clearance_type != Some("payroll")
        || !original_preparation
        || !original_parent_cancellation
    {
        return Some("source-unavailable");
    }
    None
}

pub fn scope_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "COMPANY_PAYROLL_SCOPE_REQUIRED",
        "Use a current Company Payroll preparation assignment.",
    )
}

pub fn grant_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PAYROLL_CANCELLATION_FORBIDDEN",
        "The current Company role does not permit Payroll preparation.",
    )
}

pub fn preparation_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "FINAL_PAY_PREPARATION_NOT_FOUND",
        "The assigned final-pay preparation was not found.",
    )
}

pub fn schema_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINAL_PAY_CANCELLATION_SCHEMA_REQUIRED",
        "The reviewed final-pay cancellation schema is required.",
    )
}

pub fn source_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "FINAL_PAY_CANCELLATION_SOURCE_CHANGED",
        "The original final-pay preparation, cancelled case/task or money evidence changed. Reload its current source.",
    )
}

pub fn versions_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "FINAL_PAY_CANCELLATION_SOURCE_CHANGED",
        "Review the current preparation, run, clearance task and lifecycle case versions.",
    )
}

pub fn cancellation_unavailable(blocker: &str) -> BusinessError {
    let message = if blocker == "parent-active" {
        "Only a final-pay preparation whose original lifecycle case and clearance task were normally cancelled can be closed."
    } else {
        "Reviewed, posted or otherwise unsettled final pay cannot use this cancellation."
    };
    BusinessError::new(FailureKind::Conflict, "FINAL_PAY_CANCELLATION_UNAVAILABLE", message)
}
