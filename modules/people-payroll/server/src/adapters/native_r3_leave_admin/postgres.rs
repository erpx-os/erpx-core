//! sqlx execution of the People-owned leave-administration reads behind
//! `GET .../leave/admin`.
//!
//! Each statement is the retained native read plan
//! `people_payroll_rd_leave_report_10..15` with `?` renumbered to `$1`,
//! wrapped in `to_jsonb(...)`. The retained plans 11/12 spelled their
//! identifiers/literals with stray quotes (`'leave_policy_versions'`,
//! `company_id=?'`), which PostgreSQL rejects; those two are spelled as
//! the intended identifiers here and documented as the only correction.

use super::application::{LeaveAdminFuture, LeaveAdminRead};
use super::domain::{invalid, unavailable, valid_id};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sqlx::Row;

/// Retained `rd_leave_report_10` plan: leave types (binds: company).
pub const SQL_LEAVE_ADMIN_TYPES: &str = "SELECT to_jsonb(t) row_json FROM (SELECT id,name,tracked FROM leave_types WHERE company_id=$1 ORDER BY name) t";
/// Retained `rd_leave_report_11` plan (quote-corrected): policy versions.
pub const SQL_LEAVE_ADMIN_POLICIES: &str = "SELECT to_jsonb(p) row_json FROM (SELECT id,name,version,effective_from,effective_to FROM leave_policy_versions WHERE company_id=$1 ORDER BY name,version DESC) p";
/// Retained `rd_leave_report_12` plan (quote-corrected): holiday calendars.
pub const SQL_LEAVE_ADMIN_CALENDARS: &str = "SELECT to_jsonb(c) row_json FROM (SELECT id,name FROM leave_holiday_calendars WHERE company_id=$1 ORDER BY name) c";
/// Retained `rd_leave_report_13` plan: active engagements (binds: company).
pub const SQL_LEAVE_ADMIN_ENGAGEMENTS: &str = "SELECT to_jsonb(e) row_json FROM (SELECT e.id,p.legal_name name,e.worker_type FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE e.company_id=$1 AND e.status='active' ORDER BY p.legal_name) e";
/// Retained `rd_leave_report_14` plan: policy assignments (binds: company).
pub const SQL_LEAVE_ADMIN_ASSIGNMENTS: &str = "SELECT to_jsonb(a) row_json FROM (SELECT a.id,p.legal_name name,v.name policy,a.effective_from,a.effective_to,a.version FROM leave_policy_assignments a JOIN hr_engagements e ON e.id=a.engagement_id JOIN hr_people p ON p.id=e.person_id JOIN leave_policy_versions v ON v.id=a.policy_version_id WHERE a.company_id=$1 ORDER BY p.legal_name,a.effective_from DESC) a";
/// Retained `rd_leave_report_15` plan: overtime eligibilities (binds: company).
pub const SQL_LEAVE_ADMIN_ELIGIBILITIES: &str = "SELECT to_jsonb(o) row_json FROM (SELECT o.engagement_id,o.eligible,o.version,e.self_service_top_level top_level FROM overtime_eligibility o JOIN hr_engagements e ON e.id=o.engagement_id AND e.company_id=o.company_id WHERE o.company_id=$1) o";

fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

async fn read_json(
    connection: &mut sqlx::PgConnection,
    sql: &'static str,
    company: &str,
) -> Result<Vec<Value>, BusinessError> {
    let rows = sqlx::query(sql)
        .bind(company)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    rows_json(rows)
}

fn rows_json(rows: Vec<sqlx::postgres::PgRow>) -> Result<Vec<Value>, BusinessError> {
    rows.iter()
        .map(|row| {
            row.try_get::<Option<Value>, _>("row_json")
                .map_err(|_| unavailable())
                .map(|value| value.unwrap_or(Value::Null))
        })
        .collect()
}

pub struct PgLeaveAdminRead {
    pool: DatabasePool,
}

impl PgLeaveAdminRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl LeaveAdminRead for PgLeaveAdminRead {
    fn administration<'a>(&'a self, company_id: &'a str) -> LeaveAdminFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let bad = !valid_id(company_id);
        let company = company_id.to_owned();
        Box::pin(async move {
            if bad {
                return Err(invalid(
                    "VALIDATION_FAILED",
                    "Use one bounded Company identity.",
                ));
            }
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                Box::pin(async move {
                    // Sequential reads on one connection keep the retained
                    // six-collection assembly order.
                    let types = read_json(&mut *connection, SQL_LEAVE_ADMIN_TYPES, &company)
                        .await
                        .map_err(PgTransactionError::Business)?;
                    let policies = read_json(&mut *connection, SQL_LEAVE_ADMIN_POLICIES, &company)
                        .await
                        .map_err(PgTransactionError::Business)?;
                    let calendars =
                        read_json(&mut *connection, SQL_LEAVE_ADMIN_CALENDARS, &company)
                            .await
                            .map_err(PgTransactionError::Business)?;
                    let engagements =
                        read_json(&mut *connection, SQL_LEAVE_ADMIN_ENGAGEMENTS, &company)
                            .await
                            .map_err(PgTransactionError::Business)?;
                    let assignments =
                        read_json(&mut *connection, SQL_LEAVE_ADMIN_ASSIGNMENTS, &company)
                            .await
                            .map_err(PgTransactionError::Business)?;
                    let eligibilities =
                        read_json(&mut *connection, SQL_LEAVE_ADMIN_ELIGIBILITIES, &company)
                            .await
                            .map_err(PgTransactionError::Business)?;
                    Ok(json!({
                        "types": types,
                        "policies": policies,
                        "calendars": calendars,
                        "engagements": engagements,
                        "assignments": assignments,
                        "eligibilities": eligibilities,
                    }))
                })
            })
            .await
            .map_err(map_err)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_keep_the_retained_scopes() {
        assert!(SQL_LEAVE_ADMIN_TYPES.contains("leave_types"));
        assert!(SQL_LEAVE_ADMIN_POLICIES.contains("leave_policy_versions"));
        assert!(SQL_LEAVE_ADMIN_POLICIES.contains("version,effective_from,effective_to"));
        assert!(SQL_LEAVE_ADMIN_CALENDARS.contains("leave_holiday_calendars"));
        assert!(SQL_LEAVE_ADMIN_ENGAGEMENTS.contains("e.status='active'"));
        assert!(SQL_LEAVE_ADMIN_ASSIGNMENTS.contains("leave_policy_assignments"));
        assert!(SQL_LEAVE_ADMIN_ELIGIBILITIES.contains("overtime_eligibility"));
        for sql in [
            SQL_LEAVE_ADMIN_TYPES,
            SQL_LEAVE_ADMIN_POLICIES,
            SQL_LEAVE_ADMIN_CALENDARS,
            SQL_LEAVE_ADMIN_ENGAGEMENTS,
            SQL_LEAVE_ADMIN_ASSIGNMENTS,
            SQL_LEAVE_ADMIN_ELIGIBILITIES,
        ] {
            assert!(!sql.contains('?'));
            assert!(!sql.contains("'leave_"));
        }
    }
}
