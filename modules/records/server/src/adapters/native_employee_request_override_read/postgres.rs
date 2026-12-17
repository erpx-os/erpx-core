//! Owner-executed employee-request override read.
//!
//! The Records owner runs its own `(id, company_id)` statement on the Holding
//! PostgreSQL pool, using the same frozen projection and row mapping as the
//! department-override pending read. No SQL is planned for, or returned to,
//! TypeScript.

use super::application::{
    EmployeeRequestOverrideRead, OverrideReadResult, StaffOverrideCheck, StaffOverrideFuture,
};
use super::domain::{
    OverrideActorFacts, OverrideRequestFacts, invalid, not_found, overridable_step,
    override_row_sql, unavailable, valid_actor, valid_id,
};
use crate::adapters::native_department_override_read::postgres::pending_request;
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgTransactionError};
use erpx_workflow_server::public::staff_override::{
    StaffStepOverrideActor, StaffStepOverrideContext, can_override_staff_step,
};
use serde_json::Value;
use sqlx::AssertSqlSafe;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

fn system_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

fn staff_facts(
    company_id: &str,
    actor: &OverrideActorFacts,
    request: &OverrideRequestFacts,
    step: &Value,
) -> (StaffStepOverrideContext, StaffStepOverrideActor) {
    (
        StaffStepOverrideContext {
            company_id: company_id.to_owned(),
            branch_id: request.branch_id.clone(),
            department_id: request.department_id.clone(),
            requester_user_id: request.requester_user_id.clone(),
            preparer_user_id: Some(request.created_by.clone()),
            assigned_user_id: step
                .get("userId")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
        },
        StaffStepOverrideActor {
            company_id: company_id.to_owned(),
            user_id: actor.user_id.clone(),
            role: String::new(),
            assignment_id: actor.assignment_id.clone(),
        },
    )
}

pub struct PgStaffOverrideCheck {
    pool: DatabasePool,
    now: Arc<dyn Fn() -> i64 + Send + Sync>,
}

impl PgStaffOverrideCheck {
    pub fn new(pool: DatabasePool) -> Self {
        Self::with_clock(pool, Arc::new(system_now_ms))
    }

    pub fn with_clock(pool: DatabasePool, now: Arc<dyn Fn() -> i64 + Send + Sync>) -> Self {
        Self { pool, now }
    }
}

impl StaffOverrideCheck for PgStaffOverrideCheck {
    fn can_override<'a>(
        &'a self,
        company_id: &'a str,
        actor: &'a OverrideActorFacts,
        request: &'a OverrideRequestFacts,
        step: &'a Value,
    ) -> StaffOverrideFuture<'a> {
        Box::pin(async move {
            if !valid_id(company_id) || !valid_actor(actor) {
                return Err(invalid());
            }
            let (context, actor_facts) = staff_facts(company_id, actor, request, step);
            if context.assigned_user_id.is_empty()
                || context.assigned_user_id == actor_facts.user_id
            {
                return Ok(false);
            }
            let mut connection = self
                .pool
                .raw()
                .acquire()
                .await
                .map_err(|_| unavailable())?;
            can_override_staff_step(&mut *connection, &context, &actor_facts, (self.now)())
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => unavailable(),
                })
        })
    }
}

/// sqlx-backed owner reader. It is the only layer that prepares and executes
/// the statement; there is no TypeScript fallback and no plan-only reply.
#[derive(Clone)]
pub struct PgEmployeeRequestOverrideRead {
    pool: DatabasePool,
    staff_check: Option<Arc<dyn StaffOverrideCheck>>,
}

impl PgEmployeeRequestOverrideRead {
    pub fn new(pool: DatabasePool) -> Self {
        let staff_check: Arc<dyn StaffOverrideCheck> = Arc::new(PgStaffOverrideCheck::new(pool.clone()));
        Self { pool, staff_check: Some(staff_check) }
    }

    pub fn with_staff_check(pool: DatabasePool, staff_check: Arc<dyn StaffOverrideCheck>) -> Self {
        Self {
            pool,
            staff_check: Some(staff_check),
        }
    }
}

impl EmployeeRequestOverrideRead for PgEmployeeRequestOverrideRead {
    fn read<'a>(
        &'a self,
        request_id: &'a str,
        company_id: &'a str,
        actor: Option<&'a OverrideActorFacts>,
    ) -> super::application::OverrideReadFuture<'a> {
        Box::pin(async move {
            if !valid_id(request_id)
                || !valid_id(company_id)
                || actor.is_some_and(|actor| !valid_actor(actor))
            {
                return Err(invalid());
            }
            let sql = override_row_sql();
            let mut connection = self
                .pool
                .raw()
                .acquire()
                .await
                .map_err(|_| unavailable())?;
            // The statement is owner-owned: the frozen projection scoped by
            // id and company. Only those two identities are bound.
            let row = sqlx::query(AssertSqlSafe(sql))
                .bind(request_id)
                .bind(company_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable())?
                .ok_or_else(not_found)?;
            let request = pending_request(&row)?;
            let Some(step) = overridable_step(&request.state, &request.approval_json) else {
                return Ok(OverrideReadResult {
                    request,
                    can_override: false,
                });
            };
            let Some(actor) = actor else {
                return Ok(OverrideReadResult {
                    request,
                    can_override: true,
                });
            };
            let Some(staff_check) = &self.staff_check else {
                return Err(unavailable());
            };
            let facts = OverrideRequestFacts {
                requester_user_id: request.requester_user_id.clone(),
                created_by: request.created_by.clone(),
                branch_id: request.branch_id.clone(),
                department_id: request.department_id.clone(),
            };
            let can_override = staff_check
                .can_override(company_id, actor, &facts, &step)
                .await?;
            Ok(OverrideReadResult {
                request,
                can_override,
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::application::StaffOverrideCheck;
    use super::super::domain::MAX_SAFE_INTEGER;
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };
    use erpx_platform_shared_server::public::FailureKind;
    use serde_json::json;
    use std::time::Duration;

    fn actor() -> OverrideActorFacts {
        OverrideActorFacts {
            user_id: "reviewer-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            branch_id: Some("branch-actor".to_owned()),
            department_id: Some("dept-actor".to_owned()),
        }
    }

    fn request() -> OverrideRequestFacts {
        OverrideRequestFacts {
            requester_user_id: "requester-1".to_owned(),
            created_by: "creator-1".to_owned(),
            branch_id: Some("branch-1".to_owned()),
            department_id: Some("dept-1".to_owned()),
        }
    }

    fn pool() -> DatabasePool {
        let config = DatabaseConfig::from_url("postgres://unused.invalid/erpx").unwrap();
        connect_pool_lazy(
            &config,
            PoolLimits {
                max_connections: 1,
                acquire_timeout: Duration::from_secs(1),
            },
        )
        .unwrap()
    }

    #[test]
    fn unsafe_bigints_fail_closed() {
        assert!(MAX_SAFE_INTEGER.unsigned_abs() <= MAX_SAFE_INTEGER as u64);
        assert!(i64::MIN.unsigned_abs() > MAX_SAFE_INTEGER as u64);
        assert!(i64::MAX.unsigned_abs() > MAX_SAFE_INTEGER as u64);
    }

    #[test]
    fn staff_facts_bind_the_company_tenant_assignee_and_request_scope() {
        let (context, actor_facts) = staff_facts(
            "company-1",
            &actor(),
            &request(),
            &json!({"stage": "department_approval", "userId": "assigned-1"}),
        );
        assert_eq!(context.company_id, "company-1");
        assert_eq!(actor_facts.company_id, "company-1");
        assert_eq!(context.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(context.department_id.as_deref(), Some("dept-1"));
        assert_eq!(context.requester_user_id, "requester-1");
        assert_eq!(context.preparer_user_id.as_deref(), Some("creator-1"));
        assert_eq!(context.assigned_user_id, "assigned-1");
        assert_eq!(actor_facts.user_id, "reviewer-1");
        assert_eq!(actor_facts.assignment_id, "assignment-1");
    }

    #[test]
    fn staff_facts_without_a_step_user_name_no_assignee() {
        let (context, _) = staff_facts("company-1", &actor(), &request(), &json!({}));
        assert_eq!(context.assigned_user_id, "");
        let (context, _) =
            staff_facts("company-1", &actor(), &request(), &json!({"userId": 7}));
        assert_eq!(context.assigned_user_id, "");
    }

    #[tokio::test]
    async fn check_rejects_invalid_company_and_actor_before_the_pool() {
        let check = PgStaffOverrideCheck::new(pool());
        let step = json!({"userId": "assigned-1"});
        let error = check
            .can_override("", &actor(), &request(), &step)
            .await
            .unwrap_err();
        assert_eq!(error.code, "REQUEST_OVERRIDE_READ_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        let mut bad_actor = actor();
        bad_actor.user_id = String::new();
        let error = check
            .can_override("company-1", &bad_actor, &request(), &step)
            .await
            .unwrap_err();
        assert_eq!(error.code, "REQUEST_OVERRIDE_READ_INVALID");
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    #[tokio::test]
    async fn check_denies_missing_and_self_assignees_without_the_pool() {
        let check = PgStaffOverrideCheck::new(pool());
        assert_eq!(
            check
                .can_override("company-1", &actor(), &request(), &json!({}))
                .await
                .unwrap(),
            false
        );
        assert_eq!(
            check
                .can_override(
                    "company-1",
                    &actor(),
                    &request(),
                    &json!({"userId": "reviewer-1"}),
                )
                .await
                .unwrap(),
            false
        );
    }
}
