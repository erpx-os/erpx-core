//! sqlx execution of the People-owned next-shift fact behind
//! `GET .../self-service/summary`. This is the only layer that touches the
//! roster tables. The statement is the retired
//! `people_payroll_rd_records_self_service_summary_*` pair: `TRUE` in the
//! non-enforced package mode, and the enforced-mode commercial predicate
//! (people-workforce grant plus retained `people` parent history) when
//! enforcement is `Enforced`, matching the TypeScript mode branch.

use super::application::{NextShiftRead, OwnerFuture};
use super::domain::{NextShift, invalid, unavailable, valid_id};
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::Row;

pub const SQL_NEXT_SHIFT: &str = "SELECT s.id,s.name,s.local_date,s.start_time,s.end_time,s.starts_at,s.ends_at,w.timezone FROM people_roster_assignments a JOIN people_roster_shifts s ON s.id=a.shift_id JOIN people_roster_weeks w ON w.id=s.week_id WHERE w.company_id=$1 AND TRUE AND a.engagement_id=$2 AND w.state='published' AND a.state='assigned' AND s.state='active' AND s.ends_at>$3 ORDER BY s.starts_at LIMIT 1";

pub const SQL_NEXT_SHIFT_ENFORCED: &str = "SELECT s.id,s.name,s.local_date,s.start_time,s.end_time,s.starts_at,s.ends_at,w.timezone FROM people_roster_assignments a JOIN people_roster_shifts s ON s.id=a.shift_id JOIN people_roster_weeks w ON w.id=s.week_id WHERE w.company_id=$1 AND (SELECT ((EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=w.company_id AND starts_at<=workforce_history_clock.now_ms AND state<>'inactive' UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=w.company_id AND retained_at<=workforce_history_clock.now_ms AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') purchase WHERE purchase.package_id='people-workforce' AND purchase.package_version=1) AND EXISTS(SELECT 1 FROM (SELECT package_id,package_version FROM company_package_grants WHERE company_id=w.company_id AND starts_at<=workforce_history_clock.now_ms AND state<>'inactive' UNION SELECT package_id,package_version FROM company_package_history_rights WHERE company_id=w.company_id AND retained_at<=workforce_history_clock.now_ms AND retained_at>=0 AND retained_at<=9007199254740991 AND source_grant_version>0 AND source_event_id<>'') parent WHERE parent.package_id='people' AND parent.package_version IN (1)))) FROM (SELECT floor(extract(epoch FROM clock_timestamp())*1000)::bigint now_ms) workforce_history_clock) AND a.engagement_id=$2 AND w.state='published' AND a.state='assigned' AND s.state='active' AND s.ends_at>$3 ORDER BY s.starts_at LIMIT 1";

/// Retired mode branch: only `Enforced` selects the commercial predicate.
pub fn next_shift_sql(mode: PackageEnforcementMode) -> &'static str {
    if mode == PackageEnforcementMode::Enforced {
        SQL_NEXT_SHIFT_ENFORCED
    } else {
        SQL_NEXT_SHIFT
    }
}

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(column).map_err(|_| unavailable())
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get::<Option<i64>, _>(column)
        .ok()
        .flatten()
        .or_else(|| {
            row.try_get::<Option<i32>, _>(column)
                .ok()
                .flatten()
                .map(i64::from)
        })
        .ok_or_else(unavailable)
}

fn pack(row: &sqlx::postgres::PgRow) -> Result<NextShift, BusinessError> {
    Ok(NextShift {
        id: text(row, "id")?,
        name: text(row, "name")?,
        local_date: text(row, "local_date")?,
        start_time: text(row, "start_time")?,
        end_time: text(row, "end_time")?,
        starts_at: integer(row, "starts_at")?,
        ends_at: integer(row, "ends_at")?,
        timezone: text(row, "timezone")?,
    })
}

pub struct PgNextShiftRead {
    pool: DatabasePool,
    mode: PackageEnforcementMode,
}

impl PgNextShiftRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool,
            mode: PackageEnforcementMode::Disabled,
        }
    }

    pub fn with_mode(pool: DatabasePool, mode: PackageEnforcementMode) -> Self {
        Self { pool, mode }
    }
}

impl NextShiftRead for PgNextShiftRead {
    fn next_shift<'a>(
        &'a self,
        company: &'a str,
        engagement: &'a str,
        now: i64,
    ) -> OwnerFuture<'a, Option<NextShift>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let invalid_request = !valid_id(company) || !valid_id(engagement);
        let company = company.to_owned();
        let engagement = engagement.to_owned();
        let sql = next_shift_sql(self.mode);
        Box::pin(async move {
            if invalid_request {
                return Err(invalid());
            }
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let engagement = engagement.clone();
                Box::pin(async move {
                    let row = sqlx::query(sql)
                        .bind(company.as_str())
                        .bind(engagement.as_str())
                        .bind(now)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| unavailable())?;
                    row.as_ref().map(pack).transpose().map_err(Into::into)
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
    fn statement_keeps_the_retired_roster_shape() {
        assert!(SQL_NEXT_SHIFT.contains("w.company_id=$1"));
        assert!(SQL_NEXT_SHIFT.contains("a.engagement_id=$2"));
        assert!(SQL_NEXT_SHIFT.contains("s.ends_at>$3"));
        assert!(SQL_NEXT_SHIFT.contains("w.state='published'"));
        assert!(SQL_NEXT_SHIFT.contains("a.state='assigned'"));
        assert!(SQL_NEXT_SHIFT.contains("s.state='active'"));
        assert!(SQL_NEXT_SHIFT.contains("ORDER BY s.starts_at LIMIT 1"));
        assert!(!SQL_NEXT_SHIFT.contains('?'));
    }

    #[test]
    fn enforced_statement_keeps_the_retired_commercial_predicate() {
        assert!(SQL_NEXT_SHIFT_ENFORCED.starts_with("SELECT s.id,s.name,s.local_date"));
        assert!(SQL_NEXT_SHIFT_ENFORCED.contains("w.company_id=$1"));
        assert!(SQL_NEXT_SHIFT_ENFORCED.contains("company_package_grants"));
        assert!(SQL_NEXT_SHIFT_ENFORCED.contains("company_package_history_rights"));
        assert!(SQL_NEXT_SHIFT_ENFORCED.contains("purchase.package_id='people-workforce'"));
        assert!(SQL_NEXT_SHIFT_ENFORCED.contains("parent.package_id='people'"));
        assert!(SQL_NEXT_SHIFT_ENFORCED.contains("parent.package_version IN (1)"));
        assert!(SQL_NEXT_SHIFT_ENFORCED.contains("a.engagement_id=$2"));
        assert!(SQL_NEXT_SHIFT_ENFORCED.contains("s.ends_at>$3"));
        assert!(SQL_NEXT_SHIFT_ENFORCED.contains("w.state='published'"));
        assert!(SQL_NEXT_SHIFT_ENFORCED.contains("a.state='assigned'"));
        assert!(SQL_NEXT_SHIFT_ENFORCED.contains("s.state='active'"));
        assert!(SQL_NEXT_SHIFT_ENFORCED.ends_with("ORDER BY s.starts_at LIMIT 1"));
        assert!(!SQL_NEXT_SHIFT_ENFORCED.contains('?'));
        assert!(!SQL_NEXT_SHIFT_ENFORCED.contains("AND TRUE AND"));
    }

    #[test]
    fn mode_selects_only_enforced_predicate() {
        assert_eq!(
            next_shift_sql(PackageEnforcementMode::Disabled),
            SQL_NEXT_SHIFT
        );
        assert_eq!(
            next_shift_sql(PackageEnforcementMode::Shadow),
            SQL_NEXT_SHIFT
        );
        assert_eq!(
            next_shift_sql(PackageEnforcementMode::Enforced),
            SQL_NEXT_SHIFT_ENFORCED
        );
    }
}
