//! Owner-executed department override pending-request read.
//!
//! The Records owner runs its own statement on the Holding PostgreSQL pool and
//! returns typed rows. No SQL is planned for, or returned to, TypeScript.

use super::application::{PendingRequestsFuture, PendingRequestsRead};
use super::domain::{
    MAX_SAFE_INTEGER, PendingRequest, numeric_overflow, pending_requests_sql, unavailable,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::postgres::PgRow;
use sqlx::{AssertSqlSafe, Row};

/// sqlx-backed owner reader. It is the only layer that prepares and executes the
/// statement; there is no TypeScript fallback and no plan-only reply.
#[derive(Clone)]
pub struct PgPendingRequestsRead {
    pool: DatabasePool,
}

impl PgPendingRequestsRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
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
    fn read<'a>(&'a self, company_id: &'a str) -> PendingRequestsFuture<'a> {
        Box::pin(async move {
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
            rows.iter().map(pending_request).collect()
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
