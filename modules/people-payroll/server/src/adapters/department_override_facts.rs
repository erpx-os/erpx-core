//! Department-override record-version read: owner-local sqlx execution
//! of the three frozen version statements (the native successors of the
//! retained `departmentOverrideRecordVersion` reads in
//! `native_read_sql`). The authority catch-all detail gate needs only
//! existence (`None` is the retained `404 REQUEST_NOT_FOUND` arm); the
//! version value itself is returned for the executor's detail payload.

use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// `people_payroll_rd_department_override_expense_version`, transcribed
/// to `$1`/`$2` binds `[id, company_id]`.
pub const SQL_EXPENSE_VERSION: &str =
    "SELECT version FROM finance_expenses WHERE id=$1 AND company_id=$2";
/// `people_payroll_rd_department_override_leave_version`, same binds.
pub const SQL_LEAVE_VERSION: &str =
    "SELECT version FROM leave_requests WHERE id=$1 AND company_id=$2";
/// `people_payroll_rd_department_override_overtime_version`, same binds.
pub const SQL_OVERTIME_VERSION: &str =
    "SELECT version FROM overtime_requests WHERE id=$1 AND company_id=$2";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_DEPARTMENT_OVERRIDE_UNAVAILABLE",
        "The native People Payroll department-override read is unavailable.",
    )
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "VALIDATION_FAILED",
        "Use one department-override record kind.",
    )
}

/// The frozen version statement for one override kind; unknown kinds
/// are rejected instead of falling through to another owner's table.
pub fn version_sql(kind: &str) -> Option<&'static str> {
    match kind {
        "expense" => Some(SQL_EXPENSE_VERSION),
        "leave" => Some(SQL_LEAVE_VERSION),
        "overtime" => Some(SQL_OVERTIME_VERSION),
        _ => None,
    }
}

/// One `(id, company_id)` record version on the Holding pool, or `None`
/// when no such row exists in this company.
pub async fn department_override_record_version(
    pool: &DatabasePool,
    company_id: &str,
    kind: &str,
    id: &str,
) -> Result<Option<i64>, BusinessError> {
    let sql = version_sql(kind).ok_or_else(invalid)?;
    let unit = PgUnitOfWork::new(pool.clone());
    let id = id.to_owned();
    let company_id = company_id.to_owned();
    unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
        let id = id.clone();
        let company_id = company_id.clone();
        Box::pin(async move {
            let version = sqlx::query_scalar::<_, i64>(sql)
                .bind(id.as_str())
                .bind(company_id.as_str())
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(version)
        })
    })
    .await
    .map_err(|error| match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_statements_are_company_keyed_selects() {
        for (kind, table) in [
            ("expense", "finance_expenses"),
            ("leave", "leave_requests"),
            ("overtime", "overtime_requests"),
        ] {
            let sql = version_sql(kind).unwrap();
            assert!(sql.starts_with("SELECT version FROM "), "{kind}: {sql}");
            assert!(sql.contains(table), "{kind}: {sql}");
            assert!(sql.contains("id=$1 AND company_id=$2"), "{kind}: {sql}");
            assert!(!sql.contains('?'), "{kind}: {sql}");
        }
        assert_eq!(version_sql("request"), None);
        assert_eq!(version_sql(""), None);
    }
}
