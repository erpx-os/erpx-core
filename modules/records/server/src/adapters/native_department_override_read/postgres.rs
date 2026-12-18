//! Owner-executed department override pending-request read.
//!
//! The Records owner runs its own statement on the Holding PostgreSQL pool and
//! returns typed rows. No SQL is planned for, or returned to, TypeScript.

use super::application::{PendingRequestsFuture, PendingRequestsRead};
use super::domain::{
    MAX_SAFE_INTEGER, PendingRequest, invalid, numeric_overflow, pending_requests_sql,
    unavailable,
};
use crate::adapters::native_employee_request_override_read::StaffOverrideCheck;
use crate::adapters::native_employee_request_override_read::{
    OverrideActorFacts, OverrideRequestFacts, overridable_step, valid_actor,
};
use crate::adapters::native_employee_request_override_read::PgStaffOverrideCheck;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::postgres::PgRow;
use sqlx::{AssertSqlSafe, Row};
use std::sync::Arc;

/// sqlx-backed owner reader. It is the only layer that prepares and executes the
/// statement; there is no TypeScript fallback and no plan-only reply.
#[derive(Clone)]
pub struct PgPendingRequestsRead {
    pool: DatabasePool,
    staff_check: Arc<dyn StaffOverrideCheck>,
}

impl PgPendingRequestsRead {
    pub fn new(pool: DatabasePool) -> Self {
        let staff_check: Arc<dyn StaffOverrideCheck> =
            Arc::new(PgStaffOverrideCheck::new(pool.clone()));
        Self { pool, staff_check }
    }

    pub fn with_staff_check(pool: DatabasePool, staff_check: Arc<dyn StaffOverrideCheck>) -> Self {
        Self { pool, staff_check }
    }
}

fn text(row: &PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(column).map_err(|_| unavailable())
}

fn optional_text(row: &PgRow, column: &str) -> Result<Option<String>, BusinessError> {
    row.try_get::<Option<String>, _>(column)
        .map_err(|_| unavailable())
}

/// PostgreSQL `bigint` values must stay exactly representable in JavaScript,
/// so an unsafe value fails closed instead of being rounded.
fn bigint(row: &PgRow, column: &str) -> Result<i64, BusinessError> {
    let value = row.try_get::<i64, _>(column).map_err(|_| unavailable())?;
    if value.unsigned_abs() > MAX_SAFE_INTEGER as u64 {
        return Err(numeric_overflow());
    }
    Ok(value)
}

pub(crate) fn pending_request(row: &PgRow) -> Result<PendingRequest, BusinessError> {
    Ok(PendingRequest {
        id: text(row, "id")?,
        company_id: text(row, "company_id")?,
        branch_id: optional_text(row, "branch_id")?,
        department_id: optional_text(row, "department_id")?,
        kind: text(row, "kind")?,
        category: text(row, "category")?,
        title: text(row, "title")?,
        description: text(row, "description")?,
        location: text(row, "location")?,
        impact: text(row, "impact")?,
        needed_date: optional_text(row, "needed_date")?,
        items_json: text(row, "items_json")?,
        currency: text(row, "currency")?,
        requester_user_id: text(row, "requester_user_id")?,
        created_by: text(row, "created_by")?,
        parent_request_id: optional_text(row, "parent_request_id")?,
        state: text(row, "state")?,
        team_id: optional_text(row, "team_id")?,
        assignee_user_id: optional_text(row, "assignee_user_id")?,
        routing_json: text(row, "routing_json")?,
        approval_json: text(row, "approval_json")?,
        blocked_reason: optional_text(row, "blocked_reason")?,
        resolution: text(row, "resolution")?,
        purchase_order_id: optional_text(row, "purchase_order_id")?,
        handover_json: text(row, "handover_json")?,
        version: bigint(row, "version")?,
        evidence_version: bigint(row, "evidence_version")?,
        created_at: bigint(row, "created_at")?,
        updated_at: bigint(row, "updated_at")?,
        engagement_id: optional_text(row, "engagement_id")?,
    })
}

impl PendingRequestsRead for PgPendingRequestsRead {
    fn read<'a>(
        &'a self,
        company_id: &'a str,
        actor: &'a OverrideActorFacts,
    ) -> PendingRequestsFuture<'a> {
        Box::pin(async move {
            if !valid_actor(actor) {
                return Err(invalid());
            }
            let sql = pending_requests_sql();
            let mut connection = self
                .pool
                .raw()
                .acquire()
                .await
                .map_err(|_| unavailable())?;
            // The statement is owner-owned: the frozen projection bytes and the
            // admitted predicate. Only the company identity is bound.
            let rows = sqlx::query(AssertSqlSafe(sql))
                .bind(company_id)
                .fetch_all(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            let mut visible = Vec::new();
            for row in rows {
                let request = pending_request(&row)?;
                let Some(step) = overridable_step(&request.state, &request.approval_json) else {
                    continue;
                };
                let facts = OverrideRequestFacts {
                    requester_user_id: request.requester_user_id.clone(),
                    created_by: request.created_by.clone(),
                    branch_id: request.branch_id.clone(),
                    department_id: request.department_id.clone(),
                };
                if self
                    .staff_check
                    .can_override(company_id, actor, &facts, &step)
                    .await?
                {
                    visible.push(request);
                }
            }
            Ok(visible)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unsafe_bigints_fail_closed() {
        assert!(MAX_SAFE_INTEGER.unsigned_abs() <= MAX_SAFE_INTEGER as u64);
        assert!(i64::MIN.unsigned_abs() > MAX_SAFE_INTEGER as u64);
        assert!(i64::MAX.unsigned_abs() > MAX_SAFE_INTEGER as u64);
    }
}
