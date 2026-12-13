//! PostgreSQL execution of the verified-customer portal support-thread read.
//!
//! This is the only layer that prepares or executes SQL. Every statement is
//! derived from the registered portal read plans through
//! `adapters::portal_read::pg_sql` — there is no second literal to drift —
//! and every row is mapped into the owner domain type before the application
//! layer shapes the wire payload.

use crate::adapters::portal_read::pg_sql;
use crate::application::portal_support_threads::{
    PortalThreadSource, ThreadsFuture, customer_support_threads,
};
use crate::domain::portal_support_threads::{Thread, ThreadsQuery, thread_from_columns};
use crate::public::portal_read::{
    RD_BINDING_IDENTITY_EXISTS, RD_SUPPORT_REQUEST_ID, RD_SUPPORT_THREADS,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

fn plan_sql(kind: &str) -> String {
    pg_sql(kind).expect("registered portal read plan")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PORTAL_SUPPORT_THREADS_UNAVAILABLE",
        "The portal support thread read is unavailable.",
    )
}

/// Caller-owned PostgreSQL source. The composition layer supplies the unit of
/// work and the verified session facts; this adapter never opens a connection
/// or commits a transaction.
pub struct PgPortalSupportThreads<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgPortalSupportThreads<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    fn ready(&self) -> Result<(), BusinessError> {
        if !self.connection.is_in_transaction() {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "PORTAL_SUPPORT_THREADS_TRANSACTION_REQUIRED",
                "The portal support thread read requires the caller's transaction.",
            ));
        }
        Ok(())
    }

    /// Execute the full use case on this connection. Every SQL statement is
    /// executed here, not planned for a TypeScript caller.
    pub async fn read(&mut self, query: ThreadsQuery) -> Result<Vec<Thread>, BusinessError> {
        self.ready()?;
        customer_support_threads(self, query).await
    }
}

impl PortalThreadSource for PgPortalSupportThreads<'_> {
    fn identity_exists<'a>(
        &'a mut self,
        query: &'a ThreadsQuery,
    ) -> ThreadsFuture<'a, bool> {
        Box::pin(async move {
            let sql = plan_sql(RD_BINDING_IDENTITY_EXISTS);
            let row = sqlx::query(AssertSqlSafe(sql))
                .bind(&query.binding_id)
                .bind(&query.user_id)
                .bind(&query.email)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn request_id<'a>(
        &'a mut self,
        query: &'a ThreadsQuery,
    ) -> ThreadsFuture<'a, Option<String>> {
        Box::pin(async move {
            let sql = plan_sql(RD_SUPPORT_REQUEST_ID);
            let id = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql))
                .bind(&query.binding_id)
                .bind(&query.user_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(id)
        })
    }

    fn threads<'a>(&'a mut self, query: &'a ThreadsQuery) -> ThreadsFuture<'a, Vec<Thread>> {
        Box::pin(async move {
            let sql = plan_sql(RD_SUPPORT_THREADS);
            let rows = sqlx::query(AssertSqlSafe(sql))
                .bind(&query.binding_id)
                .bind(&query.user_id)
                .bind(&query.user_id)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            rows.into_iter()
                .map(|row| {
                    Ok::<_, BusinessError>(thread_from_columns(
                        row.try_get("id").map_err(|_| unavailable())?,
                        row.try_get("created_at").map_err(|_| unavailable())?,
                        row.try_get("note").map_err(|_| unavailable())?,
                        row.try_get("response_id").map_err(|_| unavailable())?,
                        row.try_get("response_version").map_err(|_| unavailable())?,
                        row.try_get("message").map_err(|_| unavailable())?,
                        row.try_get("published_at").map_err(|_| unavailable())?,
                        row.try_get("acknowledged_at").map_err(|_| unavailable())?,
                        row.try_get("closed_at").map_err(|_| unavailable())?,
                    ))
                })
                .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_is_the_derived_executable_form_of_the_registered_plans() {
        let identity = plan_sql(RD_BINDING_IDENTITY_EXISTS);
        let request_id = plan_sql(RD_SUPPORT_REQUEST_ID);
        let threads = plan_sql(RD_SUPPORT_THREADS);
        for sql in [&identity, &request_id, &threads] {
            assert!(sql.starts_with("SELECT "), "{sql}");
            assert!(
                !sql.contains('?'),
                "a bound statement uses $n, not ?: {sql}"
            );
            assert!(!sql.contains("${"), "no unresolved source token: {sql}");
        }
        assert_eq!(
            identity,
            "SELECT 1 FROM customer_access_identities WHERE binding_id=$1 AND user_id=$2 AND email=$3"
        );
        assert_eq!(
            request_id,
            "SELECT id FROM customer_portal_actions WHERE binding_id=$1 AND user_id=$2 AND action='request_support'"
        );
        assert_eq!(threads.matches("$1").count(), 1);
        assert_eq!(threads.matches("$2").count(), 1);
        assert_eq!(threads.matches("$3").count(), 1);
        assert!(threads.contains("($2::text IS NULL OR request.user_id=$3)"));
        assert!(threads.contains("customer_portal_support_responses"));
        assert!(threads.contains("customer_portal_support_acknowledgements"));
        assert!(threads.contains("customer_portal_support_closures"));
    }

    #[test]
    fn unavailable_is_a_bounded_owner_error() {
        assert_eq!(unavailable().code, "PORTAL_SUPPORT_THREADS_UNAVAILABLE");
        assert_eq!(unavailable().kind, FailureKind::Unavailable);
    }
}
