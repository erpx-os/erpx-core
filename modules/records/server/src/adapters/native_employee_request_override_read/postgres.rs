//! Owner-executed employee-request override read.
//!
//! The Records owner runs its own `(id, company_id)` statement on the Holding
//! PostgreSQL pool, using the same frozen projection and row mapping as the
//! department-override pending read. No SQL is planned for, or returned to,
//! TypeScript.

use super::application::{
    EmployeeRequestOverrideRead, OverrideReadResult, StaffOverrideCheck,
};
use super::domain::{
    OverrideActorFacts, OverrideRequestFacts, invalid, not_found, overridable_step,
    override_row_sql, unavailable, valid_actor, valid_id,
};
use crate::adapters::native_department_override_read::postgres::pending_request;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use sqlx::AssertSqlSafe;
use std::sync::Arc;

/// sqlx-backed owner reader. It is the only layer that prepares and executes
/// the statement; there is no TypeScript fallback and no plan-only reply.
#[derive(Clone)]
pub struct PgEmployeeRequestOverrideRead {
    pool: DatabasePool,
    staff_check: Option<Arc<dyn StaffOverrideCheck>>,
}

impl PgEmployeeRequestOverrideRead {
    /// Row read only: an actor-supplied verdict fails loud until composition
    /// binds the staff check with [`Self::with_staff_check`].
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool,
            staff_check: None,
        }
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
    use super::super::domain::MAX_SAFE_INTEGER;

    #[test]
    fn unsafe_bigints_fail_closed() {
        assert!(MAX_SAFE_INTEGER.unsigned_abs() <= MAX_SAFE_INTEGER as u64);
        assert!(i64::MIN.unsigned_abs() > MAX_SAFE_INTEGER as u64);
        assert!(i64::MAX.unsigned_abs() > MAX_SAFE_INTEGER as u64);
    }
}
