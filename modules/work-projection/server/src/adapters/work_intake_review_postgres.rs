//! PostgreSQL ports for the Work intake/review people and
//! expense-options reads.
//!
//! The statements are the retained owner SQL the TS adapters delegate
//! to (`people_payroll_rd_work_review_requester_legal_name`,
//! `people_payroll_rd_expense_people_options`,
//! `people_payroll_rd_expense_accounts`,
//! `people_payroll_rd_expense_open_periods`,
//! `people_payroll_rd_expense_payees` and the lane-9 `SQL_ROUTE_PEOPLE`),
//! with `?` binds rewritten to `$n`. The caller owns authorization
//! composition and the serializable Holding transaction; every read
//! here runs on the caller's connection and grants nothing.
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

/// `SELECT legal_name FROM hr_people WHERE company_id=? AND user_id=? AND merged_into_id IS NULL LIMIT 1`
pub const SQL_WORK_REVIEW_REQUESTER_LEGAL_NAME: &str = "SELECT legal_name FROM hr_people WHERE company_id=$1 AND user_id=$2 AND merged_into_id IS NULL LIMIT 1";

/// Lane-9 owner `SQL_ROUTE_PEOPLE`, verbatim.
pub const SQL_ROUTE_PEOPLE: &str = "SELECT user_id,legal_name FROM hr_people WHERE company_id=$1 AND user_id IN (SELECT jsonb_array_elements_text($2::jsonb)) AND merged_into_id IS NULL";

/// `people_payroll_rd_expense_people_options`, binds rewritten.
pub const SQL_EXPENSE_PEOPLE_OPTIONS: &str = "SELECT p.id,p.legal_name,p.user_id,e.branch_id FROM hr_people p JOIN hr_engagements e ON e.id=(SELECT id FROM hr_engagements WHERE person_id=p.id AND status='active' ORDER BY start_date DESC LIMIT 1) WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND (p.user_id=$2 OR (($3::text IS NULL OR e.branch_id=$4) AND ($5::text IS NULL OR e.department_id=$6) AND $7=1)) ORDER BY p.legal_name";

/// `people_payroll_rd_expense_accounts`, binds rewritten.
pub const SQL_EXPENSE_ACCOUNTS: &str = "SELECT a.id,a.name,a.code,a.currency FROM (SELECT \"id\",\"chart_id\",\"company_id\",\"code\",\"name\",\"category\",\"parent_id\",\"currency\",\"is_control\",\"status\",\"version\",\"created_at\",\"updated_at\",\"control_kind\" FROM finance_accounts) a JOIN (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) s ON s.chart_id=a.chart_id AND s.company_id=a.company_id WHERE a.company_id=$1 AND a.category='expense' AND a.status='active' ORDER BY CASE WHEN a.code='5100' THEN 0 ELSE 1 END,a.code";

/// `people_payroll_rd_expense_open_periods`, binds rewritten.
pub const SQL_EXPENSE_OPEN_PERIODS: &str = "SELECT id,name,start_date,end_date FROM (SELECT \"id\",\"company_id\",\"name\",\"start_date\",\"end_date\",\"state\",\"close_version\",\"closed_by\",\"closed_at\",\"created_at\",\"close_started_by\",\"reconciliation_hash\" FROM finance_periods) finance_periods WHERE company_id=$1 AND state='open' AND EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) assignments WHERE company_id=$2 AND id=$3 AND iam_role_allows(role,company_id,'finance.period.select') AND revoked_at IS NULL AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND valid_from<=$4 AND valid_until>$5) ORDER BY start_date DESC";

/// `people_payroll_rd_expense_payees`, binds rewritten.
pub const SQL_EXPENSE_PAYEES: &str = "SELECT id,name,currency FROM (SELECT \"id\",\"company_id\",\"kind\",\"code\",\"name\",\"currency\",\"tax_registration\",\"payment_terms_days\",\"credit_limit_minor\",\"status\",\"version\",\"created_at\",\"updated_at\",\"person_id\",\"notification_email\",\"notification_consent\",\"merged_into_id\",\"merged_at\",\"merged_by\",\"phone\",\"address_json\" FROM finance_parties) finance_parties WHERE company_id=$1 AND kind='supplier' AND status='active' ORDER BY name";

/// Lane-9 person-route bounds (`MAX_USERS` / `MAX_ROWS`).
pub const MAX_ROUTE_USERS: usize = 200;
pub const MAX_ROUTE_ROWS: usize = 1_000;

/// Actor scope for `expenseOptions`; `can_manage_people` is the
/// already-authorized `canManagePeople(actor)` fact and `now_ms` is
/// the caller's `Date.now()`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ExpenseOptionsScope {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub can_manage_people: bool,
    pub now_ms: i64,
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORK_REVIEW_PEOPLE_UNAVAILABLE",
        "The native People Payroll person-route service is unavailable.",
    )
}

fn db(error: sqlx::Error) -> BusinessError {
    let _ = error;
    unavailable()
}

fn wrapped(sql: &str) -> String {
    format!("SELECT to_jsonb(r) AS j FROM ({sql}) r")
}

fn collect_rows(rows: &[sqlx::postgres::PgRow]) -> Result<Vec<Value>, BusinessError> {
    rows.iter()
        .map(|row| row.try_get::<Value, _>("j").map_err(db))
        .collect()
}

/// PostgreSQL people/options ports over a caller-owned connection.
pub struct PgWorkIntakeReviewPeople<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgWorkIntakeReviewPeople<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    /// `requester(companyId, userId)`: legal name or `None`.
    pub async fn requester_legal_name(
        &mut self,
        company_id: &str,
        user_id: &str,
    ) -> Result<Option<String>, BusinessError> {
        let row = sqlx::query(SQL_WORK_REVIEW_REQUESTER_LEGAL_NAME)
            .bind(company_id)
            .bind(user_id)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(db)?;
        match row {
            Some(row) => Ok(Some(row.try_get::<String, _>("legal_name").map_err(db)?)),
            None => Ok(None),
        }
    }

    /// `routePeople(companyId, ids)`: Company-scoped legal names for
    /// the saved route steps, bounded like the lane-9 owner read.
    pub async fn route_people(
        &mut self,
        company_id: &str,
        user_ids: &[String],
    ) -> Result<Vec<(String, String)>, BusinessError> {
        if user_ids.is_empty() || user_ids.len() > MAX_ROUTE_USERS {
            return Err(unavailable());
        }
        let image = serde_json::to_value(user_ids).map_err(|_| unavailable())?;
        let rows = sqlx::query(SQL_ROUTE_PEOPLE)
            .bind(company_id)
            .bind(sqlx::types::Json(image))
            .fetch_all(&mut *self.connection)
            .await
            .map_err(db)?;
        if rows.len() > MAX_ROUTE_ROWS {
            return Err(unavailable());
        }
        rows.iter()
            .map(|row| {
                Ok((
                    row.try_get::<String, _>("user_id").map_err(db)?,
                    row.try_get::<String, _>("legal_name").map_err(db)?,
                ))
            })
            .collect()
    }

    /// `expenseOptions(actor)`: people, accounts, open periods and
    /// payees with the retained `createExpenseOptions` payload shape.
    pub async fn expense_options(
        &mut self,
        scope: &ExpenseOptionsScope,
    ) -> Result<Value, BusinessError> {
        let manage: i32 = if scope.can_manage_people { 1 } else { 0 };
        let people_rows = sqlx::query_with(
            sqlx::AssertSqlSafe(wrapped(SQL_EXPENSE_PEOPLE_OPTIONS)),
            sqlx::postgres::PgArguments::default(),
        )
        .bind(&scope.company_id)
        .bind(&scope.user_id)
        .bind(scope.branch_id.as_deref())
        .bind(scope.branch_id.as_deref())
        .bind(scope.department_id.as_deref())
        .bind(scope.department_id.as_deref())
        .bind(manage)
        .fetch_all(&mut *self.connection)
        .await
        .map_err(db)?;
        let people = collect_rows(&people_rows)?;

        let account_rows = sqlx::query_with(
            sqlx::AssertSqlSafe(wrapped(SQL_EXPENSE_ACCOUNTS)),
            sqlx::postgres::PgArguments::default(),
        )
        .bind(&scope.company_id)
        .fetch_all(&mut *self.connection)
        .await
        .map_err(db)?;
        let accounts = collect_rows(&account_rows)?;

        let period_rows = sqlx::query_with(
            sqlx::AssertSqlSafe(wrapped(SQL_EXPENSE_OPEN_PERIODS)),
            sqlx::postgres::PgArguments::default(),
        )
        .bind(&scope.company_id)
        .bind(&scope.company_id)
        .bind(&scope.assignment_id)
        .bind(scope.now_ms)
        .bind(scope.now_ms)
        .fetch_all(&mut *self.connection)
        .await
        .map_err(db)?;
        let periods = collect_rows(&period_rows)?;

        let payee_rows = sqlx::query_with(
            sqlx::AssertSqlSafe(wrapped(SQL_EXPENSE_PAYEES)),
            sqlx::postgres::PgArguments::default(),
        )
        .bind(&scope.company_id)
        .fetch_all(&mut *self.connection)
        .await
        .map_err(db)?;
        let payees = collect_rows(&payee_rows)?;

        Ok(json!({
            "people": people,
            "accounts": accounts,
            "periods": periods,
            "payees": payees,
            "selfUserId": scope.user_id,
            "companyId": scope.company_id,
            "assignmentId": scope.assignment_id,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retained_sql_keeps_owner_scopes_and_guards() {
        assert!(SQL_WORK_REVIEW_REQUESTER_LEGAL_NAME.contains("merged_into_id IS NULL"));
        assert!(SQL_ROUTE_PEOPLE.contains("jsonb_array_elements_text($2::jsonb)"));
        assert!(SQL_EXPENSE_PEOPLE_OPTIONS.contains("p.merged_into_id IS NULL"));
        assert!(SQL_EXPENSE_PEOPLE_OPTIONS.contains("$7=1"));
        assert!(SQL_EXPENSE_ACCOUNTS.contains("a.category='expense'"));
        assert!(SQL_EXPENSE_ACCOUNTS.contains("a.status='active'"));
        assert!(SQL_EXPENSE_OPEN_PERIODS.contains("state='open'"));
        assert!(
            SQL_EXPENSE_OPEN_PERIODS
                .contains("iam_role_allows(role,company_id,'finance.period.select')")
        );
        assert!(SQL_EXPENSE_PAYEES.contains("kind='supplier'"));
        assert_eq!(MAX_ROUTE_USERS, 200);
        assert_eq!(MAX_ROUTE_ROWS, 1_000);
    }

    #[test]
    fn wrapped_sql_projects_rows_as_json() {
        let sql = wrapped("SELECT id FROM t WHERE company_id=$1 ORDER BY id");
        assert_eq!(
            sql,
            "SELECT to_jsonb(r) AS j FROM (SELECT id FROM t WHERE company_id=$1 ORDER BY id) r"
        );
    }
}
