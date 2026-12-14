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

/// Organization `records_request_page_nodes`, binds rewritten; the
/// caller repeats its selected branch three times and department
/// twice, exactly as the retained application call did.
pub const SQL_REQUEST_PAGE_NODES: &str = "SELECT id,kind,display_name,branch_id FROM organization_nodes WHERE company_id=$1 AND status='active' AND kind IN ('company','branch','department') AND ($2::text IS NULL OR id=$3 OR branch_id=$4) AND ($5::text IS NULL OR kind='branch' OR id=$6) ORDER BY display_name";

/// Commerce request-page currency read, binds rewritten.
pub const SQL_REQUEST_PAGE_CURRENCY: &str = "SELECT currency FROM commerce_settings WHERE company_id=$1";

/// Leave summary active-staff read from the People Payroll owner
/// (`SQL_ACTIVE_STAFF`, verbatim); binds are company, user, now, now.
pub const SQL_LEAVE_ACTIVE_STAFF: &str = r#"SELECT e.id AS engagement_id FROM hr_people p
JOIN hr_engagements e ON e.person_id=p.id AND e.company_id=p.company_id
WHERE p.company_id=$1 AND p.status='active' AND p.merged_into_id IS NULL AND p.user_id=$2
AND e.status='active'
AND e.start_date<=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD')
AND (e.end_date IS NULL OR e.end_date>=to_char(current_timestamp AT TIME ZONE 'UTC','YYYY-MM-DD'))
AND iam_same_person(p.user_id,$2,p.company_id)
AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=p.user_id AND a.company_id=p.company_id
  AND a.revoked_at IS NULL AND iam_assignment_active(a.id,$3) AND iam_principal_active(a.user_id,a.company_id,$3)
  AND a.valid_from<=$4 AND a.valid_until>$4)
LIMIT 2"#;

/// Leave summary policy match from the People Payroll owner
/// (`SQL_POLICY_MATCH`, verbatim); binds are company, engagement and
/// today four times.
pub const SQL_LEAVE_POLICY_MATCH: &str = r#"SELECT a.id assignment_id,p.id policy_version_id,p.name policy_name,p.version::int8 policy_version,p.timezone,a.holiday_calendar_id
    FROM leave_policy_assignments a JOIN leave_policy_versions p ON p.id=a.policy_version_id AND p.company_id=a.company_id
    WHERE a.company_id=$1 AND a.engagement_id=$2 AND p.status='active' AND a.effective_from<=$3 AND (a.effective_to IS NULL OR a.effective_to>=$4)
    AND p.effective_from<=$5 AND (p.effective_to IS NULL OR p.effective_to>=$6) ORDER BY a.effective_from DESC,p.version DESC LIMIT 2"#;

/// Leave summary types from the People Payroll owner
/// (`SQL_SUMMARY_TYPES`, verbatim); one bind: policy version id.
pub const SQL_LEAVE_SUMMARY_TYPES: &str = r#"SELECT t.id,t.code,t.name,t.description,t.tracked,t.evidence_after_units::float8,t.evidence_note,
      r.evidence_min_units::float8,r.evidence_purpose,r.evidence_min_count::int8,r.evidence_due_stage,r.evidence_grace_days::int8,
      r.evidence_note rule_evidence_note,r.evidence_privacy,
      r.grant_kind,r.grant_units::float8,r.accrual_units::float8,r.accrual_period,r.carryover_limit::float8,r.employee_eligible,r.contractor_eligible
    FROM leave_policy_rules r JOIN leave_types t ON t.id=r.leave_type_id WHERE r.policy_version_id=$1 AND t.active=true ORDER BY t.name"#;

/// Leave summary balance from the People Payroll owner
/// (`SQL_SUMMARY_BALANCE`, verbatim); binds are company, engagement,
/// leave type and entitlement year.
pub const SQL_LEAVE_SUMMARY_BALANCE: &str = r#"SELECT
    coalesce(sum(units),0)::float8 available,
    coalesce(-sum(units) FILTER (WHERE kind IN ('reservation','reservation_release')),0)::float8 reserved,
    coalesce(-sum(units) FILTER (WHERE kind IN ('usage','usage_reversal')),0)::float8 used,
    coalesce(sum(units) FILTER (WHERE kind='accrual'),0)::float8 accrued
    FROM leave_balance_entries WHERE company_id=$1 AND engagement_id=$2 AND leave_type_id=$3 AND entitlement_year=$4"#;

/// Leave summary requests from the People Payroll owner
/// (`SQL_SUMMARY_REQUESTS`, verbatim); binds are company, engagement.
pub const SQL_LEAVE_SUMMARY_REQUESTS: &str = r#"SELECT r.id,r.number,r.start_date,r.end_date,r.start_segment,r.end_segment,r.calculated_units::float8,r.days,r.state,r.cancellation_state,r.version,r.created_at,r.updated_at,r.decision_note,t.name leave_type_name
    FROM leave_requests r LEFT JOIN leave_types t ON t.id=r.leave_type_id WHERE r.company_id=$1 AND r.engagement_id=$2 ORDER BY r.created_at DESC,r.id DESC LIMIT 100"#;

/// Leave summary holidays from the People Payroll owner
/// (`SQL_SUMMARY_HOLIDAYS`, verbatim); one bind: holiday calendar id.
pub const SQL_LEAVE_SUMMARY_HOLIDAYS: &str = r#"SELECT h.holiday_date,h.name FROM leave_holidays h WHERE h.calendar_id=$1 AND h.holiday_date>=to_char(current_date,'YYYY-MM-DD') ORDER BY h.holiday_date LIMIT 8"#;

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

/// Actor scope for `leaveSummary`; `now_ms` is the caller's
/// `Date.now()` and `purchase` is the already-decided package
/// controls the composition supplies when enforcement is enabled.
#[derive(Clone, Debug, PartialEq)]
pub struct LeaveSummaryScope {
    pub company_id: String,
    pub user_id: String,
    pub now_ms: i64,
    pub purchase: Option<Value>,
}

/// Actor scope for `requestPageOptions`; `service_scope` is the
/// staff branch/department when the actor works in the service
/// workspace, mirroring the retained scope replacement.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RequestPageScope {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub service_scope: Option<(Option<String>, Option<String>)>,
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

    /// `requestPageOptions(actor)`: organization nodes and the
    /// Commerce currency with the retained payload shape.
    pub async fn request_page_options(
        &mut self,
        scope: &RequestPageScope,
    ) -> Result<Value, BusinessError> {
        let node_rows = sqlx::query_with(
            sqlx::AssertSqlSafe(wrapped(SQL_REQUEST_PAGE_NODES)),
            sqlx::postgres::PgArguments::default(),
        )
        .bind(&scope.company_id)
        .bind(scope.branch_id.as_deref())
        .bind(scope.branch_id.as_deref())
        .bind(scope.branch_id.as_deref())
        .bind(scope.department_id.as_deref())
        .bind(scope.department_id.as_deref())
        .fetch_all(&mut *self.connection)
        .await
        .map_err(db)?;
        let currency_row = sqlx::query(SQL_REQUEST_PAGE_CURRENCY)
            .bind(&scope.company_id)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(db)?;
        let currency = match currency_row {
            Some(row) => Some(row.try_get::<String, _>("currency").map_err(db)?),
            None => None,
        };
        Ok(crate::domain::work_intake_review::intake_request_page_options(
            &crate::domain::work_intake_review::RequestPageOptionsFacts {
                nodes: json!(collect_rows(&node_rows)?),
                currency,
                company_id: scope.company_id.clone(),
                user_id: scope.user_id.clone(),
                assignment_id: scope.assignment_id.clone(),
                branch_id: scope.branch_id.clone(),
                department_id: scope.department_id.clone(),
                service_scope: scope.service_scope.clone(),
            },
        ))
    }

    /// `leaveSummary(actor)`: active engagement, assigned policy,
    /// types with balances, requests and holidays, shaped by the
    /// domain assembly. Two assignments with different ids fail
    /// closed as `LEAVE_POLICY_AMBIGUOUS`.
    pub async fn leave_summary(
        &mut self,
        scope: &LeaveSummaryScope,
    ) -> Result<Value, BusinessError> {
        use crate::domain::work_intake_review::{
            LeaveSummaryAssembly, assemble_intake_leave_summary, utc_date, utc_year,
        };
        let today = utc_date(scope.now_ms);
        let staff = sqlx::query(SQL_LEAVE_ACTIVE_STAFF)
            .bind(&scope.company_id)
            .bind(&scope.user_id)
            .bind(scope.now_ms)
            .bind(scope.now_ms)
            .fetch_all(&mut *self.connection)
            .await
            .map_err(db)?;
        if staff.len() != 1 {
            return Ok(assemble_intake_leave_summary(
                scope.now_ms,
                &today,
                LeaveSummaryAssembly {
                    staff_linked: false,
                    policy: None,
                    balances: vec![],
                    requests: vec![],
                    holidays: vec![],
                    purchase: scope.purchase.clone(),
                },
            ));
        }
        let engagement: String = staff[0].try_get("engagement_id").map_err(db)?;
        let match_rows = sqlx::query_with(
            sqlx::AssertSqlSafe(wrapped(SQL_LEAVE_POLICY_MATCH)),
            sqlx::postgres::PgArguments::default(),
        )
        .bind(&scope.company_id)
        .bind(&engagement)
        .bind(&today)
        .bind(&today)
        .bind(&today)
        .bind(&today)
        .fetch_all(&mut *self.connection)
        .await
        .map_err(db)?;
        let matches = collect_rows(&match_rows)?;
        if matches.len() > 1
            && matches[0].get("assignment_id") != matches[1].get("assignment_id")
        {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "LEAVE_POLICY_AMBIGUOUS",
                "HR must resolve overlapping leave policy assignments.",
            ));
        }
        let policy_row = matches.first().cloned();
        let request_rows = sqlx::query_with(
            sqlx::AssertSqlSafe(wrapped(SQL_LEAVE_SUMMARY_REQUESTS)),
            sqlx::postgres::PgArguments::default(),
        )
        .bind(&scope.company_id)
        .bind(&engagement)
        .fetch_all(&mut *self.connection)
        .await
        .map_err(db)?;
        let requests = collect_rows(&request_rows)?;
        let (policy, balances, holidays) = match &policy_row {
            Some(row) => {
                let policy_version_id = row
                    .get("policy_version_id")
                    .and_then(Value::as_str)
                    .ok_or_else(unavailable)?;
                let type_rows = sqlx::query_with(
                    sqlx::AssertSqlSafe(wrapped(SQL_LEAVE_SUMMARY_TYPES)),
                    sqlx::postgres::PgArguments::default(),
                )
                .bind(policy_version_id)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(db)?;
                let types = collect_rows(&type_rows)?;
                let mut balances = Vec::with_capacity(types.len());
                for leave_type in &types {
                    let leave_type_id = leave_type
                        .get("id")
                        .and_then(Value::as_str)
                        .ok_or_else(unavailable)?;
                    let balance = sqlx::query(SQL_LEAVE_SUMMARY_BALANCE)
                        .bind(&scope.company_id)
                        .bind(&engagement)
                        .bind(leave_type_id)
                        .bind(utc_year(scope.now_ms))
                        .fetch_one(&mut *self.connection)
                        .await
                        .map_err(db)?;
                    balances.push(json!({
                        "type": leave_type,
                        "available": balance.try_get::<f64, _>("available").map_err(db)?,
                        "reserved": balance.try_get::<f64, _>("reserved").map_err(db)?,
                        "used": balance.try_get::<f64, _>("used").map_err(db)?,
                        "accrued": balance.try_get::<f64, _>("accrued").map_err(db)?,
                    }));
                }
                let holidays = match row.get("holiday_calendar_id").and_then(Value::as_str) {
                    Some(calendar_id) => {
                        let holiday_rows = sqlx::query_with(
                            sqlx::AssertSqlSafe(wrapped(SQL_LEAVE_SUMMARY_HOLIDAYS)),
                            sqlx::postgres::PgArguments::default(),
                        )
                        .bind(calendar_id)
                        .fetch_all(&mut *self.connection)
                        .await
                        .map_err(db)?;
                        collect_rows(&holiday_rows)?
                    }
                    None => vec![],
                };
                (
                    Some(json!({
                        "id": row.get("policy_version_id").cloned().unwrap_or(Value::Null),
                        "name": row.get("policy_name").cloned().unwrap_or(Value::Null),
                        "version": row.get("policy_version").cloned().unwrap_or(Value::Null),
                        "timezone": row.get("timezone").cloned().unwrap_or(Value::Null),
                    })),
                    balances,
                    holidays,
                )
            }
            None => (None, vec![], vec![]),
        };
        Ok(assemble_intake_leave_summary(
            scope.now_ms,
            &today,
            LeaveSummaryAssembly {
                staff_linked: true,
                policy,
                balances,
                requests,
                holidays,
                purchase: scope.purchase.clone(),
            },
        ))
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
    fn retained_leave_and_request_sql_keeps_owner_scopes() {
        assert!(SQL_REQUEST_PAGE_NODES.contains("kind IN ('company','branch','department')"));
        assert!(SQL_REQUEST_PAGE_NODES.contains("ORDER BY display_name"));
        assert!(SQL_REQUEST_PAGE_CURRENCY.contains("commerce_settings WHERE company_id=$1"));
        assert!(SQL_LEAVE_ACTIVE_STAFF.contains("iam_same_person(p.user_id,$2,p.company_id)"));
        assert!(SQL_LEAVE_ACTIVE_STAFF.contains("e.status='active'"));
        assert!(SQL_LEAVE_POLICY_MATCH.contains("p.status='active'"));
        assert!(SQL_LEAVE_POLICY_MATCH.contains("ORDER BY a.effective_from DESC,p.version DESC LIMIT 2"));
        assert!(SQL_LEAVE_SUMMARY_TYPES.contains("FROM leave_policy_rules r JOIN leave_types t"));
        assert!(SQL_LEAVE_SUMMARY_BALANCE.contains("entitlement_year=$4"));
        assert!(SQL_LEAVE_SUMMARY_REQUESTS.contains("ORDER BY r.created_at DESC,r.id DESC LIMIT 100"));
        assert!(SQL_LEAVE_SUMMARY_HOLIDAYS.contains("ORDER BY h.holiday_date LIMIT 8"));
        for sql in [
            SQL_REQUEST_PAGE_NODES,
            SQL_REQUEST_PAGE_CURRENCY,
            SQL_LEAVE_ACTIVE_STAFF,
            SQL_LEAVE_POLICY_MATCH,
            SQL_LEAVE_SUMMARY_TYPES,
            SQL_LEAVE_SUMMARY_BALANCE,
            SQL_LEAVE_SUMMARY_REQUESTS,
            SQL_LEAVE_SUMMARY_HOLIDAYS,
        ] {
            assert!(!sql.contains('?'), "placeholder must be $n: {sql}");
        }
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
