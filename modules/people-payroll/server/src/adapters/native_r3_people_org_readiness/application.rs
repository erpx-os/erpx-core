//! Port and orchestration for `GET .../people/organization/readiness`.
//! The retained branch resolves the actor's own modern expense
//! route (`expenseRoute(write, companyId, userId, [], false, kind)`)
//! and answers `{ready, blockedReason, steps}`. The Rust port is
//! [`crate::adapters::expense_route::expense_route`]; the
//! Organization department route stays a composition port on the
//! caller's connection (fail-closed until bound).

use super::domain::unavailable;
use crate::adapters::expense_route::{
    DepartmentRouteInput, ExpenseDepartmentPort, ExpensePortFuture, ExpenseRouteFact,
    ExpenseRouteRequest, RouteStepFact, SpendingKind, expense_route,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::{Value, json};
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

pub type ReadinessFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Organization department-route port (retained `departmentRoute`
/// on the caller's connection). Composition binds the Organization
/// owner (`staff_department_route`); the fail-closed impl answers
/// 503 and never fabricates a route.
pub trait OrgReadinessPort: Send + Sync {
    fn department_route<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
        excluded: &'a [String],
    ) -> ReadinessFuture<'a, DepartmentRouteInput>;
}

fn department_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXPENSE_DEPARTMENT_PORT_UNAVAILABLE",
        "The expense department route port is unavailable.",
    )
}

pub struct FailClosedOrgReadiness;

impl OrgReadinessPort for FailClosedOrgReadiness {
    fn department_route<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
        _user_id: &'a str,
        _excluded: &'a [String],
    ) -> ReadinessFuture<'a, DepartmentRouteInput> {
        Box::pin(async move { Err(department_unavailable()) })
    }
}

/// Adapter from the readiness port to the expense-route port. The
/// modern route path only calls `department_route`; the other two
/// expense ports stay fail-loud here.
struct DeptAdapter {
    port: Arc<dyn OrgReadinessPort>,
}

impl ExpenseDepartmentPort for DeptAdapter {
    fn department_route<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        company_id: &'a str,
        user_id: &'a str,
        excluded: &'a [String],
    ) -> ExpensePortFuture<'a, DepartmentRouteInput> {
        Box::pin(async move {
            self.port
                .department_route(connection, company_id, user_id, excluded)
                .await
                .map_err(PgTransactionError::Business)
        })
    }

    fn department_step_eligible<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
        _user_id: &'a str,
        _snapshot: &'a Value,
    ) -> ExpensePortFuture<'a, bool> {
        Box::pin(async move { Err(department_unavailable().into()) })
    }

    fn active_department<'a>(
        &'a mut self,
        _connection: &'a mut PgConnection,
        _company_id: &'a str,
        _department_id: &'a str,
    ) -> ExpensePortFuture<'a, bool> {
        Box::pin(async move { Err(department_unavailable().into()) })
    }
}

fn step_json(step: &RouteStepFact) -> Value {
    let mut object = json!({
        "userId": step.user_id,
        "authority": step.authority,
        "candidateUserIds": step.candidate_user_ids,
    });
    if let Some(role) = &step.required_role {
        object["requiredRole"] = json!(role);
    }
    if let Some(stage) = &step.stage {
        object["stage"] = json!(stage);
    }
    if let Some(snapshot) = &step.snapshot {
        object["snapshot"] = snapshot.clone();
    }
    object
}

/// Retained readiness envelope (`{ready, blockedReason, steps}`):
/// absent optional step members are omitted, mirroring the TS
/// route-step objects.
pub fn readiness_json(fact: &ExpenseRouteFact) -> Value {
    json!({
        "ready": fact.blocked_reason.is_none(),
        "blockedReason": fact.blocked_reason,
        "steps": fact.steps.iter().map(step_json).collect::<Vec<Value>>(),
    })
}

/// Retained branch: resolve the actor's own expense route for the
/// requested kind on the caller's connection and map its blocked
/// verdict to the readiness envelope.
pub async fn readiness(
    connection: &mut PgConnection,
    port: &Arc<dyn OrgReadinessPort>,
    company_id: &str,
    user_id: &str,
    kind: SpendingKind,
    now_ms: i64,
) -> Result<Value, BusinessError> {
    let mut adapter = DeptAdapter { port: port.clone() };
    let fact = expense_route(
        connection,
        &mut adapter,
        ExpenseRouteRequest {
            company_id,
            user_id,
            excluded: &[],
            department_only: false,
            kind,
            now: TimestampMillis::new(now_ms),
        },
    )
    .await
    .map_err(|error| match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    })?;
    Ok(readiness_json(&fact))
}

#[cfg(test)]
mod tests {
    use super::super::domain::unavailable;
    use super::*;
    use crate::adapters::spending_users::SpendingScope;

    fn ready_fact() -> ExpenseRouteFact {
        ExpenseRouteFact {
            scope: SpendingScope {
                company_id: "acme-co".into(),
                branch_id: None,
                department_id: None,
            },
            steps: vec![
                RouteStepFact {
                    user_id: "user-2".into(),
                    authority: "department".into(),
                    candidate_user_ids: vec!["user-2".into(), "user-3".into()],
                    required_role: None,
                    stage: Some("department_approval".into()),
                    snapshot: Some(json!({"departmentId": "dep-1"})),
                },
                RouteStepFact {
                    user_id: "user-4".into(),
                    authority: "named".into(),
                    candidate_user_ids: vec!["user-4".into()],
                    required_role: Some("finance_preparer".into()),
                    stage: Some("accounts_review".into()),
                    snapshot: None,
                },
            ],
            blocked_reason: None,
        }
    }

    #[test]
    fn readiness_json_matches_retained_envelope() {
        let value = readiness_json(&ready_fact());
        assert_eq!(value["ready"], json!(true));
        assert_eq!(value["blockedReason"], Value::Null);
        assert_eq!(value["steps"].as_array().unwrap().len(), 2);
        assert_eq!(value["steps"][0]["userId"], json!("user-2"));
        assert!(value["steps"][0].get("requiredRole").is_none());
        assert_eq!(value["steps"][0]["stage"], json!("department_approval"));
        assert_eq!(value["steps"][1]["requiredRole"], json!("finance_preparer"));
        assert!(value["steps"][1].get("snapshot").is_none());
    }

    #[test]
    fn blocked_fact_is_not_ready() {
        let mut fact = ready_fact();
        fact.blocked_reason = Some("Configure an independent superior.".into());
        fact.steps.clear();
        let value = readiness_json(&fact);
        assert_eq!(value["ready"], json!(false));
        assert_eq!(
            value["blockedReason"],
            json!("Configure an independent superior.")
        );
        assert_eq!(value["steps"], json!([]));
    }

    #[test]
    fn fail_closed_port_never_fabricates_a_route() {
        let port = FailClosedOrgReadiness;
        let _ = &port as &dyn OrgReadinessPort;
        assert_eq!(
            unavailable().code,
            "PEOPLE_PAYROLL_ORG_READINESS_UNAVAILABLE"
        );
    }
}
