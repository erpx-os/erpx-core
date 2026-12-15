//! sqlx execution of the migrated payroll tail reads. Statements are the
//! Rust-owned `people_payroll_rd_*` contracts from `native_read_sql.rs` and
//! the finance-owned `finance_rd_*` contracts from the finance owner
//! (executed here because the retained TypeScript reads run on the same
//! holding database), with `?` rewritten to `$n`. Wide rows are wrapped in
//! `to_jsonb(x)` like the money-reads slice, with the `OFFSET 0` ordering
//! fence. Export file bytes resolve through the composition `PayrollFileRead`
//! port; a missing object fails with the retained 503.

use super::application::{PayrollFileRead, PayrollTailRead, TailFile, TailReadFuture};
use super::domain::{
    PostedRun, ScheduleDto, payment_file_unavailable, review_export_unavailable, unavailable,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::Row;
use std::sync::Arc;

/// `people_payroll_rd_thai_profiles_optional` (`?` rewritten to `$n`).
pub const SQL_THAI_PROFILES: &str = "SELECT * FROM hr_thai_payroll_profiles WHERE company_id=$1 AND ($2::text IS NULL OR engagement_id=$3) ORDER BY created_at DESC,id";
/// `people_payroll_rd_thai_statutory_employees`.
pub const SQL_THAI_EMPLOYEES: &str = "SELECT e.id,e.version,e.status,e.worker_type,e.employment_type,p.legal_name FROM hr_engagements e JOIN hr_people p ON p.id=e.person_id WHERE e.company_id=$1 AND e.currency='THB' AND e.worker_type='employee' ORDER BY p.legal_name,e.id";
/// `finance_rd_book_active_charts`.
pub const SQL_POSTING_CHARTS: &str = "SELECT id,name,base_currency FROM finance_charts WHERE company_id=$1 AND status='active' ORDER BY name";
/// `finance_rd_payroll_open_period_list`.
pub const SQL_POSTING_PERIODS: &str = "SELECT id,name,start_date,end_date FROM finance_periods WHERE company_id=$1 AND state='open' ORDER BY start_date DESC";
/// `people_payroll_rd_payroll_posting_account_mappings`.
pub const SQL_POSTING_MAPPINGS: &str = "SELECT id,pay_group_id,chart_id,accounts_json,status,version,created_by,approved_by FROM hr_payroll_account_mappings WHERE company_id=$1 AND status IN ('draft','approved') ORDER BY pay_group_id,created_at DESC";
/// `people_payroll_rd_payroll_options_groups`.
pub const SQL_POSTING_GROUPS: &str = "SELECT id,name,currency,frequency FROM hr_pay_groups WHERE company_id=$1 AND status='active' ORDER BY name";
/// `finance_rd_payroll_accounts_by_charts`; `$2` is the retained
/// `JSON.stringify(chartIds)` bind.
pub const SQL_POSTING_ACCOUNTS: &str = "SELECT id,chart_id,code,name,category,currency FROM finance_accounts WHERE company_id=$1 AND status='active' AND chart_id IN (SELECT jsonb_array_elements_text($2::jsonb)) ORDER BY code";
/// `people_payroll_rd_payroll_cost_engagement`.
pub const SQL_COST_ENGAGEMENT: &str = "SELECT id FROM hr_engagements WHERE id=$1 AND company_id=$2";
/// `people_payroll_rd_payroll_cost_assignments`.
pub const SQL_COST_ASSIGNMENTS: &str = "SELECT a.id,a.effective_from,a.effective_to,a.branch_id,a.department_id,a.evidence_status,a.source,a.version,v.evidence_ref,v.verified_by,v.created_at verified_at FROM hr_payroll_cost_assignments a LEFT JOIN hr_payroll_cost_assignment_verifications v ON v.assignment_id=a.id WHERE a.engagement_id=$1 AND a.company_id=$2 AND a.status='active' ORDER BY a.effective_from,a.id";
/// `people_payroll_rd_payroll_schedule_group`.
pub const SQL_SCHEDULE_GROUP: &str = "SELECT id,frequency,timezone,currency,schedule_enabled,pay_delay_days,schedule_anchor_date,schedule_version FROM hr_pay_groups WHERE id=$1 AND company_id=$2";
/// `finance_rd_payroll_remittance_posted_run`, verbatim subquery image.
pub const SQL_POSTED_RUN: &str = r#"SELECT r.id,r.version,r.currency,r.period_end,j.chart_id,p.journal_id FROM (SELECT "id","company_id","pay_group_id","country_pack_id","period_start","period_end","pay_date","currency","mode","status","revision","totals_json","input_digest","error_message","version","created_by","approved_by","posted_by","created_at","updated_at","scope_engagement_id","submitted_by","submitted_digest","submitted_at","adjustment_of_run_id" FROM hr_payroll_runs) r JOIN (SELECT "id","run_id","journal_id","created_at","account_mapping_id","account_mapping_version" FROM hr_payroll_postings) p ON p.run_id=r.id JOIN finance_journals j ON j.id=p.journal_id AND j.status='posted' WHERE r.id=$1 AND r.company_id=$2 AND r.status='posted'"#;
/// `finance_rd_payroll_remittance_credits`, verbatim.
pub const SQL_LIABILITY_CREDITS: &str = "SELECT account_id,SUM(credit_minor-debit_minor) AS amount_minor FROM finance_journal_lines WHERE journal_id=$1 AND description=$2 GROUP BY account_id";
/// `people_payroll_rd_statutory_remitted`; the retained SUM is cast to text
/// so the i64 parse matches the TypeScript `Number(...)` conversion.
pub const SQL_STATUTORY_REMITTED: &str = "SELECT COALESCE(SUM(amount_minor),0)::text AS amount_minor FROM hr_payroll_statutory_remittances WHERE run_id=$1 AND kind=$2";
/// `people_payroll_rd_payroll_review_file`.
pub const SQL_REVIEW_FILE: &str = "SELECT e.file_key,e.checksum_sha256 FROM hr_payroll_review_exports e JOIN hr_payroll_runs r ON r.id=e.run_id WHERE e.run_id=$1 AND e.run_revision=$2 AND r.company_id=$3";
/// `people_payroll_rd_payment_batch_file`.
pub const SQL_PAYMENT_FILE: &str = "SELECT file_key,file_checksum FROM hr_payment_batches WHERE id=$1 AND company_id=$2 AND status IN ('exported','partially_settled','settled')";
/// `people_payroll_rd_payroll_summary_people`, verbatim.
pub const SQL_SUMMARY_PEOPLE: &str = "SELECT COUNT(DISTINCT p.id) AS count FROM hr_people p JOIN hr_engagements e ON e.person_id=p.id WHERE e.company_id=$1 AND (CASE $2 WHEN 'department' THEN e.department_id WHEN 'branch' THEN e.branch_id ELSE e.company_id END)=$3 AND p.status!='archived' AND p.merged_into_id IS NULL";
/// `people_payroll_rd_payroll_summary_active`, verbatim.
pub const SQL_SUMMARY_ACTIVE: &str = "SELECT COUNT(*) AS count FROM hr_engagements e WHERE e.company_id=$1 AND (CASE $2 WHEN 'department' THEN e.department_id WHEN 'branch' THEN e.branch_id ELSE e.company_id END)=$3 AND e.status='active'";
/// `people_payroll_rd_payroll_summary_contractor`, verbatim.
pub const SQL_SUMMARY_CONTRACTOR: &str = "SELECT COUNT(*) AS count FROM hr_engagements e WHERE e.company_id=$1 AND (CASE $2 WHEN 'department' THEN e.department_id WHEN 'branch' THEN e.branch_id ELSE e.company_id END)=$3 AND e.worker_type='contractor' AND e.status='active'";
/// `people_payroll_rd_payroll_runs_open_count`, verbatim.
pub const SQL_SUMMARY_RUNS: &str = "SELECT COUNT(*) AS count FROM hr_payroll_runs WHERE company_id=$1 AND status IN ('draft','calculating','preview')";
/// `people_payroll_rd_payroll_summary_pending_leave`, verbatim; `$4` is the
/// retained `canManagePeople ? 1 : 0` integer bind.
pub const SQL_SUMMARY_PENDING_LEAVE: &str = "SELECT COUNT(*) AS count FROM leave_requests e WHERE e.company_id=$1 AND (CASE $2 WHEN 'department' THEN e.department_id WHEN 'branch' THEN e.branch_id ELSE e.company_id END)=$3 AND e.state='pending_approval' AND ($4=1 OR e.created_by=$5)";

/// One scoped summary count over the `(company, kind, id)` bind triple.
async fn scoped_count(
    pool: &DatabasePool,
    statement: &'static str,
    company: &str,
    kind: &str,
    id: &str,
) -> Result<i64, BusinessError> {
    let row = sqlx::query(statement)
        .bind(company)
        .bind(kind)
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    integer(&row, "count")
}

fn wrap_json_row(statement: &str) -> String {
    format!("SELECT to_jsonb(x)::text AS image FROM ({statement} OFFSET 0) x")
}

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    if let Ok(Some(value)) = row.try_get::<Option<String>, _>(column) {
        return Ok(value);
    }
    if let Ok(Some(value)) = row.try_get::<Option<i64>, _>(column) {
        return Ok(value.to_string());
    }
    row.try_get::<Option<i32>, _>(column)
        .ok()
        .flatten()
        .map(|value| value.to_string())
        .ok_or_else(unavailable)
}

fn option_text(row: &sqlx::postgres::PgRow, column: &str) -> Result<Option<String>, BusinessError> {
    if let Ok(value) = row.try_get::<Option<String>, _>(column) {
        return Ok(value);
    }
    if let Ok(value) = row.try_get::<Option<i64>, _>(column) {
        return Ok(value.map(|item| item.to_string()));
    }
    row.try_get::<Option<i32>, _>(column)
        .map(|value| value.map(|item| item.to_string()))
        .map_err(|_| unavailable())
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get::<i64, _>(column)
        .or_else(|_| row.try_get::<i32, _>(column).map(i64::from))
        .or_else(|_| {
            row.try_get::<String, _>(column)
                .and_then(|value| value.parse::<i64>().map_err(|_| sqlx::Error::RowNotFound))
        })
        .map_err(|_| unavailable())
}

fn boolean(row: &sqlx::postgres::PgRow, column: &str) -> Result<bool, BusinessError> {
    row.try_get::<bool, _>(column).map_err(|_| unavailable())
}

fn image_rows(rows: &[sqlx::postgres::PgRow]) -> Result<Vec<Value>, BusinessError> {
    rows.iter()
        .map(|row| {
            let image = text(row, "image")?;
            serde_json::from_str(&image).map_err(|_| unavailable())
        })
        .collect()
}

async fn wide(
    pool: &DatabasePool,
    statement: &str,
    binds: &[&str],
) -> Result<Vec<Value>, BusinessError> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(statement)));
    for bind in binds {
        query = query.bind(*bind);
    }
    let rows = query
        .fetch_all(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    image_rows(&rows)
}

pub struct PgPayrollTailRead {
    pool: DatabasePool,
    files: Arc<dyn PayrollFileRead>,
}

impl PgPayrollTailRead {
    pub fn new(pool: DatabasePool, files: Arc<dyn PayrollFileRead>) -> Self {
        Self { pool, files }
    }
}

impl PayrollTailRead for PgPayrollTailRead {
    fn thai_profiles<'a>(
        &'a self,
        company: &'a str,
        engagement: Option<&'a str>,
    ) -> TailReadFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let (company, engagement) = (company.to_owned(), engagement.map(str::to_owned));
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(wrap_json_row(SQL_THAI_PROFILES)))
                .bind(company.as_str())
                .bind(engagement.as_deref())
                .bind(engagement.as_deref())
                .fetch_all(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            image_rows(&rows)
        })
    }

    fn thai_employees<'a>(&'a self, company: &'a str) -> TailReadFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let company = company.to_owned();
        Box::pin(async move { wide(&pool, SQL_THAI_EMPLOYEES, &[&company]).await })
    }

    fn posting_charts<'a>(&'a self, company: &'a str) -> TailReadFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let company = company.to_owned();
        Box::pin(async move { wide(&pool, SQL_POSTING_CHARTS, &[&company]).await })
    }

    fn posting_periods<'a>(&'a self, company: &'a str) -> TailReadFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let company = company.to_owned();
        Box::pin(async move { wide(&pool, SQL_POSTING_PERIODS, &[&company]).await })
    }

    fn posting_mappings<'a>(&'a self, company: &'a str) -> TailReadFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let company = company.to_owned();
        Box::pin(async move { wide(&pool, SQL_POSTING_MAPPINGS, &[&company]).await })
    }

    fn posting_groups<'a>(&'a self, company: &'a str) -> TailReadFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let company = company.to_owned();
        Box::pin(async move { wide(&pool, SQL_POSTING_GROUPS, &[&company]).await })
    }

    fn posting_accounts<'a>(
        &'a self,
        company: &'a str,
        chart_ids: &'a [String],
    ) -> TailReadFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let company = company.to_owned();
        let joined = serde_json::to_string(chart_ids).unwrap_or_else(|_| "[]".into());
        Box::pin(async move { wide(&pool, SQL_POSTING_ACCOUNTS, &[&company, &joined]).await })
    }

    fn cost_engagement<'a>(
        &'a self,
        company: &'a str,
        engagement: &'a str,
    ) -> TailReadFuture<'a, bool> {
        let pool = self.pool.clone();
        let (company, engagement) = (company.to_owned(), engagement.to_owned());
        Box::pin(async move {
            let row = sqlx::query(SQL_COST_ENGAGEMENT)
                .bind(engagement.as_str())
                .bind(company.as_str())
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn cost_assignments<'a>(
        &'a self,
        company: &'a str,
        engagement: &'a str,
    ) -> TailReadFuture<'a, Vec<Value>> {
        let pool = self.pool.clone();
        let (company, engagement) = (company.to_owned(), engagement.to_owned());
        Box::pin(async move { wide(&pool, SQL_COST_ASSIGNMENTS, &[&engagement, &company]).await })
    }

    fn schedule<'a>(
        &'a self,
        company: &'a str,
        group: &'a str,
    ) -> TailReadFuture<'a, Option<ScheduleDto>> {
        let pool = self.pool.clone();
        let (company, group) = (company.to_owned(), group.to_owned());
        Box::pin(async move {
            let row = sqlx::query(SQL_SCHEDULE_GROUP)
                .bind(group.as_str())
                .bind(company.as_str())
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.map(|row| {
                Ok(ScheduleDto {
                    id: text(&row, "id")?,
                    frequency: text(&row, "frequency")?,
                    timezone: text(&row, "timezone")?,
                    currency: text(&row, "currency")?,
                    enabled: boolean(&row, "schedule_enabled")?,
                    pay_delay_days: integer(&row, "pay_delay_days")?,
                    anchor_date: option_text(&row, "schedule_anchor_date")?,
                    version: integer(&row, "schedule_version")?,
                })
            })
            .transpose()
        })
    }

    fn posted_run<'a>(
        &'a self,
        company: &'a str,
        run: &'a str,
    ) -> TailReadFuture<'a, Option<PostedRun>> {
        let pool = self.pool.clone();
        let (company, run) = (company.to_owned(), run.to_owned());
        Box::pin(async move {
            let row = sqlx::query(SQL_POSTED_RUN)
                .bind(run.as_str())
                .bind(company.as_str())
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.map(|row| {
                Ok(PostedRun {
                    id: text(&row, "id")?,
                    version: integer(&row, "version")?,
                    currency: text(&row, "currency")?,
                    period_end: text(&row, "period_end")?,
                    chart_id: text(&row, "chart_id")?,
                    journal_id: text(&row, "journal_id")?,
                })
            })
            .transpose()
        })
    }

    fn liability_credits<'a>(
        &'a self,
        journal: &'a str,
        description: &'a str,
    ) -> TailReadFuture<'a, Vec<(String, i64)>> {
        let pool = self.pool.clone();
        let (journal, description) = (journal.to_owned(), description.to_owned());
        Box::pin(async move {
            let rows = sqlx::query(SQL_LIABILITY_CREDITS)
                .bind(journal.as_str())
                .bind(description.as_str())
                .fetch_all(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.iter()
                .map(|row| Ok((text(row, "account_id")?, integer(row, "amount_minor")?)))
                .collect()
        })
    }

    fn statutory_remitted<'a>(&'a self, run: &'a str, kind: &'a str) -> TailReadFuture<'a, i64> {
        let pool = self.pool.clone();
        let (run, kind) = (run.to_owned(), kind.to_owned());
        Box::pin(async move {
            let row = sqlx::query(SQL_STATUTORY_REMITTED)
                .bind(run.as_str())
                .bind(kind.as_str())
                .fetch_one(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            integer(&row, "amount_minor")
        })
    }

    fn review_file<'a>(
        &'a self,
        company: &'a str,
        run: &'a str,
        revision: i64,
    ) -> TailReadFuture<'a, Option<TailFile>> {
        let pool = self.pool.clone();
        let files = self.files.clone();
        let (company, run) = (company.to_owned(), run.to_owned());
        Box::pin(async move {
            let row = sqlx::query(SQL_REVIEW_FILE)
                .bind(run.as_str())
                .bind(revision)
                .bind(company.as_str())
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let Some(row) = row else { return Ok(None) };
            let key = text(&row, "file_key")?;
            let checksum = option_text(&row, "checksum_sha256")?;
            let body = files
                .get(&key)
                .await?
                .ok_or_else(review_export_unavailable)?;
            Ok(Some(TailFile { body, checksum }))
        })
    }

    fn payment_file<'a>(
        &'a self,
        company: &'a str,
        batch: &'a str,
    ) -> TailReadFuture<'a, Option<TailFile>> {
        let pool = self.pool.clone();
        let files = self.files.clone();
        let (company, batch) = (company.to_owned(), batch.to_owned());
        Box::pin(async move {
            let row = sqlx::query(SQL_PAYMENT_FILE)
                .bind(batch.as_str())
                .bind(company.as_str())
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let Some(row) = row else { return Ok(None) };
            let Some(key) = option_text(&row, "file_key")? else {
                return Ok(None);
            };
            let checksum = option_text(&row, "file_checksum")?;
            let body = files
                .get(&key)
                .await?
                .ok_or_else(payment_file_unavailable)?;
            Ok(Some(TailFile { body, checksum }))
        })
    }

    fn summary_people<'a>(
        &'a self,
        company: &'a str,
        kind: &'a str,
        id: &'a str,
    ) -> TailReadFuture<'a, i64> {
        let pool = self.pool.clone();
        let (company, kind, id) = (company.to_owned(), kind.to_owned(), id.to_owned());
        Box::pin(async move { scoped_count(&pool, SQL_SUMMARY_PEOPLE, &company, &kind, &id).await })
    }

    fn summary_active<'a>(
        &'a self,
        company: &'a str,
        kind: &'a str,
        id: &'a str,
    ) -> TailReadFuture<'a, i64> {
        let pool = self.pool.clone();
        let (company, kind, id) = (company.to_owned(), kind.to_owned(), id.to_owned());
        Box::pin(async move { scoped_count(&pool, SQL_SUMMARY_ACTIVE, &company, &kind, &id).await })
    }

    fn summary_contractor<'a>(
        &'a self,
        company: &'a str,
        kind: &'a str,
        id: &'a str,
    ) -> TailReadFuture<'a, i64> {
        let pool = self.pool.clone();
        let (company, kind, id) = (company.to_owned(), kind.to_owned(), id.to_owned());
        Box::pin(
            async move { scoped_count(&pool, SQL_SUMMARY_CONTRACTOR, &company, &kind, &id).await },
        )
    }

    fn summary_runs<'a>(&'a self, company: &'a str) -> TailReadFuture<'a, i64> {
        let pool = self.pool.clone();
        let company = company.to_owned();
        Box::pin(async move {
            let row = sqlx::query(SQL_SUMMARY_RUNS)
                .bind(company.as_str())
                .fetch_one(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            integer(&row, "count")
        })
    }

    fn summary_pending_leave<'a>(
        &'a self,
        company: &'a str,
        kind: &'a str,
        id: &'a str,
        manage: bool,
        user: &'a str,
    ) -> TailReadFuture<'a, i64> {
        let pool = self.pool.clone();
        let (company, kind, id, user) = (
            company.to_owned(),
            kind.to_owned(),
            id.to_owned(),
            user.to_owned(),
        );
        Box::pin(async move {
            let row = sqlx::query(SQL_SUMMARY_PENDING_LEAVE)
                .bind(company.as_str())
                .bind(kind.as_str())
                .bind(id.as_str())
                .bind(i32::from(manage))
                .bind(user.as_str())
                .fetch_one(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            integer(&row, "count")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_payroll_tail_reads::domain::valid_id;

    #[test]
    fn tail_statements_keep_retained_kinds_and_binds() {
        assert!(SQL_THAI_PROFILES.contains("($2::text IS NULL OR engagement_id=$3)"));
        assert!(SQL_THAI_EMPLOYEES.contains("e.currency='THB'"));
        assert!(SQL_POSTING_CHARTS.contains("finance_charts"));
        assert!(SQL_POSTING_PERIODS.contains("state='open'"));
        assert!(SQL_POSTING_MAPPINGS.contains("hr_payroll_account_mappings"));
        assert!(SQL_POSTING_GROUPS.contains("hr_pay_groups"));
        assert!(SQL_POSTING_ACCOUNTS.contains("jsonb_array_elements_text($2::jsonb)"));
        assert!(SQL_COST_ENGAGEMENT.ends_with("company_id=$2"));
        assert!(SQL_COST_ASSIGNMENTS.contains("a.engagement_id=$1 AND a.company_id=$2"));
        assert!(SQL_SCHEDULE_GROUP.contains("schedule_anchor_date"));
        assert!(SQL_POSTED_RUN.contains("r.status='posted'"));
        assert!(SQL_POSTED_RUN.contains("hr_payroll_runs"));
        assert!(SQL_LIABILITY_CREDITS.contains("finance_journal_lines"));
        assert!(SQL_STATUTORY_REMITTED.contains("hr_payroll_statutory_remittances"));
        assert!(SQL_REVIEW_FILE.contains("e.run_revision=$2"));
        assert!(SQL_PAYMENT_FILE.contains("status IN ('exported','partially_settled','settled')"));
        assert!(SQL_SUMMARY_PEOPLE.contains("COUNT(DISTINCT p.id)"));
        assert!(SQL_SUMMARY_PEOPLE.contains("p.status!='archived' AND p.merged_into_id IS NULL"));
        assert!(SQL_SUMMARY_PEOPLE.contains("(CASE $2 WHEN 'department' THEN e.department_id"));
        assert!(SQL_SUMMARY_ACTIVE.contains("e.status='active'"));
        assert!(
            SQL_SUMMARY_CONTRACTOR.contains("e.worker_type='contractor' AND e.status='active'")
        );
        assert!(SQL_SUMMARY_RUNS.contains("status IN ('draft','calculating','preview')"));
        assert!(SQL_SUMMARY_RUNS.contains("company_id=$1"));
        assert!(
            SQL_SUMMARY_PENDING_LEAVE
                .contains("e.state='pending_approval' AND ($4=1 OR e.created_by=$5)")
        );
        let wrapped = wrap_json_row(SQL_POSTING_CHARTS);
        assert!(wrapped.starts_with("SELECT to_jsonb(x)::text AS image FROM (SELECT id,name"));
        assert!(wrapped.ends_with("OFFSET 0) x"));
        assert!(valid_id("acme-co"));
    }
}
