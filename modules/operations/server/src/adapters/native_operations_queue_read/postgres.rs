//! Native Operations queue reads: owner-local SQL execution with sqlx.
//!
//! These are the native successors of the TypeScript `operations-exceptions`
//! `RD_OPERATIONS_QUEUE_POLICIES` and `RD_OPERATIONS_EXCEPTION_EVENTS` reads.
//! Unlike the former, which returned SQL text for TypeScript to prepare and
//! execute on its own unit, this implementation executes the statements
//! directly on the owner's Holding PostgreSQL pool and returns typed rows.
//!
//! No SQL is planned for, or returned to, TypeScript. The routes are mounted
//! as part of the owner-local Operations router that composition already
//! manages.

use super::application::{OperationsQueueRead, OperationsQueueReadFuture};
use super::domain::{ExceptionEventRow, QueuePolicyRow};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;

type Error = PgTransactionError<BusinessError>;

/// The retired TypeScript statement, byte-for-byte successor with a `$1`
/// bind marker. It reads the published queue policies of one Company and
/// excludes the Field-only policies.
pub const QUEUE_POLICIES_SQL: &str = "SELECT * FROM operations_queue_policies WHERE company_id=$1 AND NOT (jsonb_typeof(source_kinds_json::jsonb)='array' AND source_kinds_json::jsonb<>'[]'::jsonb AND source_kinds_json::jsonb <@ '[\"field_service_order\"]'::jsonb) ORDER BY area,revision DESC";

/// The retired TypeScript statement, byte-for-byte successor with a `$1`
/// bind marker. It reads the evidence history of one exception.
pub const EXCEPTION_EVENTS_SQL: &str =
    "SELECT * FROM operations_exception_events WHERE exception_id=$1 ORDER BY version";

fn unavailable_business() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "OPERATIONS_QUEUE_READ_UNAVAILABLE",
        "The native Operations queue read service is unavailable.",
    )
}

fn unavailable() -> Error {
    unavailable_business().into()
}

fn policy(row: &sqlx::postgres::PgRow) -> Result<QueuePolicyRow, Error> {
    Ok(QueuePolicyRow {
        id: row.try_get("id").map_err(|_| unavailable())?,
        company_id: row.try_get("company_id").map_err(|_| unavailable())?,
        area: row.try_get("area").map_err(|_| unavailable())?,
        name: row.try_get("name").map_err(|_| unavailable())?,
        revision: row.try_get("revision").map_err(|_| unavailable())?,
        source_kinds_json: row.try_get("source_kinds_json").map_err(|_| unavailable())?,
        target_minutes: row.try_get("target_minutes").map_err(|_| unavailable())?,
        status: row.try_get("status").map_err(|_| unavailable())?,
        created_by: row.try_get("created_by").map_err(|_| unavailable())?,
        reviewed_by: row.try_get("reviewed_by").map_err(|_| unavailable())?,
        version: row.try_get("version").map_err(|_| unavailable())?,
        created_at: row.try_get("created_at").map_err(|_| unavailable())?,
        updated_at: row.try_get("updated_at").map_err(|_| unavailable())?,
    })
}

fn event(row: &sqlx::postgres::PgRow) -> Result<ExceptionEventRow, Error> {
    Ok(ExceptionEventRow {
        id: row.try_get("id").map_err(|_| unavailable())?,
        exception_id: row.try_get("exception_id").map_err(|_| unavailable())?,
        version: row.try_get("version").map_err(|_| unavailable())?,
        action: row.try_get("action").map_err(|_| unavailable())?,
        actor_id: row.try_get("actor_id").map_err(|_| unavailable())?,
        reason: row.try_get("reason").map_err(|_| unavailable())?,
        status: row.try_get("status").map_err(|_| unavailable())?,
        details_json: row.try_get("details_json").map_err(|_| unavailable())?,
        created_at: row.try_get("created_at").map_err(|_| unavailable())?,
    })
}

/// sqlx-backed owner reader. It is the only layer that prepares and executes
/// the statements; there is no TypeScript fallback and no plan-only reply.
#[derive(Clone)]
pub struct PgOperationsQueueRead {
    pool: DatabasePool,
}

impl PgOperationsQueueRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl OperationsQueueRead for PgOperationsQueueRead {
    fn policies<'a>(
        &'a self,
        company_id: &'a str,
    ) -> OperationsQueueReadFuture<'a, Vec<QueuePolicyRow>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company_id = company_id.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company_id = company_id.clone();
                Box::pin(async move {
                    let rows = sqlx::query(QUEUE_POLICIES_SQL)
                        .bind(company_id.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    rows.iter().map(policy).collect::<Result<Vec<_>, _>>()
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable_business(),
            })
        })
    }

    fn events<'a>(
        &'a self,
        exception_id: &'a str,
    ) -> OperationsQueueReadFuture<'a, Vec<ExceptionEventRow>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let exception_id = exception_id.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let exception_id = exception_id.clone();
                Box::pin(async move {
                    let rows = sqlx::query(EXCEPTION_EVENTS_SQL)
                        .bind(exception_id.as_str())
                        .fetch_all(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    rows.iter().map(event).collect::<Result<Vec<_>, _>>()
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable_business(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{EXCEPTION_EVENTS_SQL, QUEUE_POLICIES_SQL};

    #[test]
    fn the_queue_policy_statement_keeps_the_retired_scope_and_order() {
        assert!(QUEUE_POLICIES_SQL.contains("FROM operations_queue_policies"));
        assert!(QUEUE_POLICIES_SQL.contains("WHERE company_id=$1"));
        assert!(QUEUE_POLICIES_SQL.contains("'[\"field_service_order\"]'::jsonb"));
        assert!(QUEUE_POLICIES_SQL.ends_with("ORDER BY area,revision DESC"));
        assert_eq!(QUEUE_POLICIES_SQL.matches('$').count(), 1);
    }

    #[test]
    fn the_exception_event_statement_keeps_the_retired_scope_and_order() {
        assert!(EXCEPTION_EVENTS_SQL.contains("FROM operations_exception_events"));
        assert!(EXCEPTION_EVENTS_SQL.contains("WHERE exception_id=$1"));
        assert!(EXCEPTION_EVENTS_SQL.ends_with("ORDER BY version"));
        assert_eq!(EXCEPTION_EVENTS_SQL.matches('$').count(), 1);
    }
}
