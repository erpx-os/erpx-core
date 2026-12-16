//! Un-gated, company-and-id-scoped native employee-request override read.
//!
//! This composition slice serves server-internal callers that hold only a
//! company identity and a request id: no Account session, cookie or authority
//! header is required, and no workspace/visibility check is applied. It is a
//! read-only owner projection plus the *same* department-override owner port
//! the native `act` decision path uses (`can_override_department_step`).
//!
//! All SQL stays in this crate; the TypeScript bridge receives typed JSON only.
use crate::records_command::{
    DepartmentOverrideActor, DepartmentOverrideRequest, can_override_department_step,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::AssertSqlSafe;

/// Largest integer JavaScript represents exactly. A PostgreSQL `bigint` beyond
/// it is rejected instead of being silently rounded in the Transport client.
pub const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

/// Body of `POST /api/v1/holdings/{slug}/requests/{id}/override`.
#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EmployeeRequestOverrideInput {
    pub company_id: String,
    /// Plain identity facts, never a session/cookie/authority token. Optional:
    /// without it `canOverride` is the row-level department-step eligibility.
    #[serde(default)]
    pub actor: Option<OverrideActorInput>,
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OverrideActorInput {
    pub user_id: String,
    pub assignment_id: String,
    #[serde(default)]
    pub branch_id: Option<String>,
    #[serde(default)]
    pub department_id: Option<String>,
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "RECORDS_OVERRIDE_READ_UNAVAILABLE",
        "The native employee-request override read is unavailable.",
    )
}

pub fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "REQUEST_NOT_FOUND",
        "Request not found.",
    )
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "REQUEST_OVERRIDE_READ_INVALID",
        "Use one bounded company identity and request id.",
    )
}

pub fn numeric_overflow() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "DATABASE_NUMBER_OUT_OF_RANGE",
        "The request could not be completed.",
    )
}

/// Company identities and the plain actor identifiers are bounded text without
/// control characters. An unbounded value is rejected before it reaches sqlx.
pub fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.len() <= 200 && !value.chars().any(char::is_control)
}

pub fn valid_input(input: &EmployeeRequestOverrideInput) -> bool {
    if !valid_id(&input.company_id) {
        return false;
    }
    input.actor.as_ref().is_none_or(|actor| {
        valid_id(&actor.user_id)
            && valid_id(&actor.assignment_id)
            && actor.branch_id.as_deref().is_none_or(valid_id)
            && actor.department_id.as_deref().is_none_or(valid_id)
    })
}

/// The frozen owner projection, wrapped for a `(id, company_id)` row read. No
/// TypeScript caller can supply or observe any part of this statement.
pub fn override_row_sql() -> String {
    format!(
        "SELECT to_jsonb(r)::text FROM ({}) r WHERE r.\"id\"=$1 AND r.\"company_id\"=$2",
        erpx_records_server::public::owner_projection_head::employee_requests_projection()
    )
}

fn exact_bigint(row: &Value, column: &str) -> Result<i64, BusinessError> {
    let value = row
        .get(column)
        .and_then(Value::as_i64)
        .ok_or_else(unavailable)?;
    if value.unsigned_abs() > MAX_SAFE_INTEGER as u64 {
        return Err(numeric_overflow());
    }
    Ok(value)
}

fn validate_numbers(row: &Value) -> Result<(), BusinessError> {
    for column in ["version", "evidence_version", "created_at", "updated_at"] {
        exact_bigint(row, column)?;
    }
    Ok(())
}

/// The current approval step when the row is at an overridable department
/// approval. The state/stage predicate is shared with the act path's decision
/// guard; the staff/authority check itself lives in `can_override_department_step`.
fn overridable_step(row: &Value) -> Option<Value> {
    if row.get("state").and_then(Value::as_str) != Some("awaiting_approval") {
        return None;
    }
    let approval: Value = serde_json::from_str(
        row.get("approval_json").and_then(Value::as_str)?,
    )
    .ok()?;
    let index = approval
        .get("currentStep")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let step = approval
        .get("route")?
        .get("steps")?
        .as_array()?
        .get(index)?
        .clone();
    if step.get("stage").and_then(Value::as_str) != Some("department_approval") {
        return None;
    }
    Some(step)
}

/// Execute the un-gated read on the supplied owner pool and return the typed
/// `{request, canOverride}` projection. When an actor is supplied the exact
/// owner staff/authority port decides; without one the boolean states only that
/// the row is waiting at an overridable department step.
pub async fn read_override(
    pool: DatabasePool,
    request_id: &str,
    input: EmployeeRequestOverrideInput,
) -> Result<Value, BusinessError> {
    if !valid_id(request_id) || !valid_input(&input) {
        return Err(invalid());
    }
    let company = input.company_id.clone();
    let sql = override_row_sql();
    let mut connection = pool.raw().acquire().await.map_err(|_| unavailable())?;
    let image: Option<String> = sqlx::query_scalar(AssertSqlSafe(sql))
        .bind(request_id)
        .bind(&company)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let Some(image) = image else {
        return Err(not_found());
    };
    let row: Value = serde_json::from_str(&image).map_err(|_| unavailable())?;
    validate_numbers(&row)?;
    let can_override = match overridable_step(&row) {
        None => false,
        Some(step) => match input.actor {
            None => true,
            Some(actor) => {
                let actor = DepartmentOverrideActor {
                    user_id: actor.user_id,
                    assignment_id: actor.assignment_id,
                    branch_id: actor.branch_id,
                    department_id: actor.department_id,
                };
                let request = DepartmentOverrideRequest {
                    requester_user_id: row
                        .get("requester_user_id")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    created_by: row
                        .get("created_by")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                    branch_id: row
                        .get("branch_id")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    department_id: row
                        .get("department_id")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                };
                can_override_department_step(&mut connection, &company, &actor, &request, &step)
                    .await
                    .map_err(|error| match error {
                        erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error) => error,
                        erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(_) => unavailable(),
                    })?
            }
        },
    };
    Ok(json!({"request": row, "canOverride": can_override}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statement_is_owner_local_and_scoped_by_company_and_id() {
        let sql = override_row_sql();
        assert!(sql.contains("to_jsonb(r)::text"));
        assert!(sql.contains("r.\"id\"=$1"));
        assert!(sql.contains("r.\"company_id\"=$2"));
        assert_eq!(sql.matches('?').count(), 0);
        for write in ["INSERT INTO", "DELETE FROM", "UPDATE ", "FOR UPDATE", "LOCK TABLE"] {
            assert!(!sql.contains(write));
        }
    }

    #[test]
    fn unsafe_bigints_fail_closed() {
        assert!(MAX_SAFE_INTEGER.unsigned_abs() <= MAX_SAFE_INTEGER as u64);
        assert!(i64::MIN.unsigned_abs() > MAX_SAFE_INTEGER as u64);
        assert!(i64::MAX.unsigned_abs() > MAX_SAFE_INTEGER as u64);
    }

    #[test]
    fn acceptance_follows_state_and_department_step() {
        let row = json!({
            "state": "awaiting_approval",
            "approval_json": "{\"currentStep\":0,\"route\":{\"steps\":[{\"stage\":\"department_approval\",\"userId\":\"maker\"}]}}"
        });
        assert!(overridable_step(&row).is_some());
        let wrong_stage = json!({
            "state": "awaiting_approval",
            "approval_json": "{\"currentStep\":0,\"route\":{\"steps\":[{\"stage\":\"accounts_approval\"}]}}"
        });
        assert!(overridable_step(&wrong_stage).is_none());
        let wrong_state = json!({
            "state": "draft",
            "approval_json": "{\"currentStep\":0,\"route\":{\"steps\":[{\"stage\":\"department_approval\"}]}}"
        });
        assert!(overridable_step(&wrong_state).is_none());
    }
}
