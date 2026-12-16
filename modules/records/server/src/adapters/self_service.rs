//! PostgreSQL adapter for the native Records self-service summary sources.
//!
//! This is the only place in the migrated path that holds SQL text for the
//! self-service family. It reads the next published roster shift for one
//! engagement on the caller's Holding connection; company, engagement and
//! clock stay bind parameters. The package-enforcement predicate is owned
//! by people-payroll and supplied by composition as a fixed fragment
//! (`TRUE` in open mode), mirroring the retained owner statement
//! `people_payroll_rd_records_self_service_summary_*`.

use crate::application::self_service::{SelfServiceFuture, ShiftPort};
use crate::domain::self_service::{NextShift, unavailable};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{AssertSqlSafe, PgConnection, Row};

/// Open-mode predicate fragment (no package gate), as retained.
pub const NEXT_SHIFT_OPEN_PREDICATE: &str = "TRUE";

/// Next-shift owner read with the composition-supplied package predicate
/// in the single fragment slot. Binds: `$1` company, `$2` engagement,
/// `$3` now (epoch millis the retained reader passed as a number).
pub const NEXT_SHIFT_SQL: &str = "SELECT s.id,s.name,s.local_date,s.start_time,s.end_time,s.starts_at,s.ends_at,w.timezone \
 FROM people_roster_assignments a \
 JOIN people_roster_shifts s ON s.id=a.shift_id \
 JOIN people_roster_weeks w ON w.id=s.week_id \
 WHERE w.company_id=$1 AND ({package_predicate}) \
 AND a.engagement_id=$2 AND w.state='published' AND a.state='assigned' \
 AND s.state='active' AND s.ends_at>$3 ORDER BY s.starts_at LIMIT 1";

/// Render the next-shift statement with its fixed owner predicate.
pub fn next_shift_statement(package_predicate: &str) -> Result<String, BusinessError> {
    if package_predicate.trim().is_empty() {
        return Err(unavailable());
    }
    Ok(NEXT_SHIFT_SQL.replace("{package_predicate}", package_predicate))
}

/// Read the next published shift for one engagement, if any.
pub async fn read_next_shift(
    connection: &mut PgConnection,
    company_id: &str,
    engagement_id: &str,
    now_ms: i64,
    package_predicate: &str,
) -> Result<Option<NextShift>, BusinessError> {
    let rows = sqlx::query(AssertSqlSafe(next_shift_statement(package_predicate)?))
        .bind(company_id)
        .bind(engagement_id)
        .bind(now_ms)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    rows.into_iter()
        .next()
        .map(|row| {
            Ok(NextShift {
                id: row.try_get("id").map_err(|_| unavailable())?,
                name: row.try_get("name").map_err(|_| unavailable())?,
                local_date: row.try_get("local_date").map_err(|_| unavailable())?,
                start_time: row.try_get("start_time").map_err(|_| unavailable())?,
                end_time: row.try_get("end_time").map_err(|_| unavailable())?,
                starts_at: row.try_get("starts_at").map_err(|_| unavailable())?,
                ends_at: row.try_get("ends_at").map_err(|_| unavailable())?,
                timezone: row.try_get("timezone").map_err(|_| unavailable())?,
            })
        })
        .transpose()
}

/// Pool-backed [`ShiftPort`] over [`read_next_shift`]. Composition owns
/// the people-payroll package predicate fragment (open `TRUE` or the
/// enforced commercial predicate); this adapter only slots it in.
pub struct PgNextShiftRead {
    pool: DatabasePool,
    package_predicate: String,
}

impl PgNextShiftRead {
    pub fn new(pool: DatabasePool, package_predicate: &str) -> Self {
        Self {
            pool,
            package_predicate: package_predicate.to_owned(),
        }
    }
}

impl ShiftPort for PgNextShiftRead {
    fn next_shift<'a>(
        &'a self,
        company_id: &'a str,
        engagement_id: &'a str,
        now_ms: i64,
    ) -> SelfServiceFuture<'a, Option<NextShift>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company_id = company_id.to_owned();
        let engagement_id = engagement_id.to_owned();
        let predicate = self.package_predicate.clone();
        Box::pin(async move {
            next_shift_statement(&predicate)?;
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company_id = company_id.clone();
                let engagement_id = engagement_id.clone();
                let predicate = predicate.clone();
                Box::pin(async move {
                    read_next_shift(
                        &mut *connection,
                        &company_id,
                        &engagement_id,
                        now_ms,
                        &predicate,
                    )
                    .await
                    .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statement_is_parameterised_with_one_predicate_slot() {
        for predicate in [NEXT_SHIFT_OPEN_PREDICATE, "EXISTS(SELECT 1)"] {
            let sql = next_shift_statement(predicate).unwrap();
            assert!(sql.starts_with("SELECT s.id,s.name,s.local_date"));
            assert!(sql.contains("w.company_id=$1"));
            assert!(sql.contains(&format!("({predicate})")));
            assert!(sql.contains("a.engagement_id=$2"));
            assert!(sql.contains("s.ends_at>$3"));
            assert!(sql.ends_with("ORDER BY s.starts_at LIMIT 1"));
            assert!(!sql.contains("{package_predicate}"));
            assert!(!sql.contains('?'));
        }
        assert_eq!(
            next_shift_statement("  ").unwrap_err().code,
            "NATIVE_RECORDS_SELF_SERVICE_UNAVAILABLE"
        );
    }
}
