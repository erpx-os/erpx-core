//! sqlx execution of the migrated payroll tail reads. Statements are the
//! Rust-owned `people_payroll_rd_*` contracts from `native_read_sql.rs` and
//! the finance-owned `finance_rd_*` contracts from the finance owner
//! (executed here because the retained TypeScript reads run on the same
//! holding database), with `?` rewritten to `$n`. Wide rows are wrapped in
//! `to_jsonb(x)` like the money-reads slice, with the `OFFSET 0` ordering
//! fence. Export file bytes resolve through the composition `PayrollFileRead`
//! port; a missing object fails with the retained 503.

use super::application::{
    FinishRequest, InsertProfile, PayrollFileRead, PayrollTailRead, TailFile, TailReadFuture,
    ThaiProfileWrite, ThaiProfileWriteStore, ThaiWriteFuture, create_thai_profile,
    decide_thai_profile,
};
use super::domain::{
    CreateThaiProfileInput, DecideThaiProfileInput, PostedRun, ReceiptRow, ScheduleDto, TailActor,
    ThaiProfileReadRow, payment_file_unavailable, review_export_unavailable, unavailable,
};
use crate::adapters::native_guard_sql::{
    PP_GUARD_THAI_ENGAGEMENT_VERSION, PP_GUARD_THAI_PROFILE_OVERLAP, PP_GUARD_THAI_PROFILE_VERSION,
    guard_statement,
};
use crate::adapters::native_lock_sql::{PP_LOCK_ADVISORY, lock_statement};
use crate::adapters::native_read_sql::{RD_THAI_PAYROLL_PROFILE, read_statement};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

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

/// `payroll_statutory_profile_insert` verbatim (collaboration owner registry,
/// `?` renumbered to `$n`).
pub const SQL_CREATE_THAI_PROFILE: &str = r#"INSERT INTO hr_thai_payroll_profiles(id,company_id,engagement_id,tax_year,effective_from,effective_to,annual_deductions_minor,scheduled_pays,social_security_eligible,social_security_exemption_evidence,opening_through_date,opening_taxable_minor,opening_irregular_minor,opening_withheld_minor,prior_income_complete,evidence_ref,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19) ON CONFLICT (id) DO NOTHING"#;
/// `payroll_statutory_profile_decide` verbatim (collaboration owner registry).
pub const SQL_DECIDE_THAI_PROFILE: &str = r#"UPDATE hr_thai_payroll_profiles SET status=$1,approved_by=CASE WHEN $2='approved' THEN $3 ELSE approved_by END,version=version+1,updated_at=$4 WHERE id=$5 AND version=$6 AND status=$7"#;
/// `pp_guard_thai_engagement_version` condition verbatim (owner guard registry).
pub const SQL_THAI_ENGAGEMENT_GUARD: &str = "EXISTS(SELECT 1 FROM hr_engagements WHERE id=? AND company_id=? AND version=? AND currency='THB' AND worker_type='employee')";
/// `pp_guard_thai_profile_version` condition verbatim (owner guard registry).
pub const SQL_THAI_PROFILE_GUARD: &str = "EXISTS(SELECT 1 FROM hr_thai_payroll_profiles WHERE id=? AND company_id=? AND status=? AND version=?) OR EXISTS(SELECT 1 FROM hr_thai_payroll_profiles WHERE id=? AND company_id=? AND status IN ('approved','superseded') AND version=?+1 AND approved_by=?)";
/// `pp_guard_thai_profile_overlap` condition verbatim (owner guard registry).
pub const SQL_THAI_OVERLAP_GUARD: &str = "NOT EXISTS(SELECT 1 FROM hr_thai_payroll_profiles WHERE engagement_id=? AND company_id=? AND tax_year=? AND status='approved' AND effective_from<=? AND effective_to>=? AND id<>?)";
/// `people_payroll_rd_thai_payroll_profile` verbatim (owner read registry).
pub const SQL_READ_THAI_PROFILE: &str = "SELECT * FROM hr_thai_payroll_profiles WHERE id=? AND company_id=?";
/// `pp_lock_advisory` verbatim (owner lock registry).
pub const SQL_THAI_LOCK: &str = "SELECT pg_advisory_xact_lock(hashtextextended(?,0))";
/// `wf_native_payroll_statutory_decision_effects_17` verbatim (workflow owner registry).
pub const SQL_THAI_DECISION_EVIDENCE: &str = "INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9)";

/// `?` to `$n` outside single-quoted literals (registry SQL shape).
pub fn renumber(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
    let mut chars = sql.chars().peekable();
    let mut in_literal = false;
    while let Some(ch) = chars.next() {
        match ch {
            '\'' => {
                out.push(ch);
                if in_literal && chars.peek() == Some(&'\'') {
                    out.push(chars.next().unwrap());
                } else {
                    in_literal = !in_literal;
                }
            }
            '?' if !in_literal => {
                index += 1;
                out.push('$');
                out.push_str(&index.to_string());
            }
            _ => out.push(ch),
        }
    }
    out
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

fn image_text(row: &Value, key: &str) -> Result<String, BusinessError> {
    row.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(unavailable)
}

fn image_int(row: &Value, key: &str) -> Result<i64, BusinessError> {
    row.get(key)
        .and_then(|value| {
            value
                .as_i64()
                .or_else(|| value.as_str().and_then(|raw| raw.parse().ok()))
        })
        .ok_or_else(unavailable)
}

pub struct PgThaiProfileWriteStore<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgThaiProfileWriteStore<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    fn in_transaction(&self) -> Result<(), BusinessError> {
        if self.connection.is_in_transaction() {
            Ok(())
        } else {
            Err(unavailable())
        }
    }
}

impl ThaiProfileWriteStore for PgThaiProfileWriteStore<'_> {
    fn current_receipt<'a>(&'a mut self, key: &'a str) -> ThaiWriteFuture<'a, Option<ReceiptRow>> {
        Box::pin(async move {
            self.in_transaction()?;
            let row = sqlx::query(
                "SELECT record_id,request_hash,result_json FROM command_receipts WHERE command_id=$1",
            )
            .bind(key)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
            row.map(|row| {
                Ok(ReceiptRow {
                    record_id: row.try_get("record_id").map_err(|_| unavailable())?,
                    request_hash: row.try_get("request_hash").map_err(|_| unavailable())?,
                    result_json: row
                        .try_get::<Option<String>, _>("result_json")
                        .map_err(|_| unavailable())?,
                })
            })
            .transpose()
        })
    }

    fn finish<'a>(&'a mut self, request: &'a FinishRequest) -> ThaiWriteFuture<'a, ()> {
        Box::pin(async move {
            self.in_transaction()?;
            let changed = sqlx::query(
                "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
            )
            .bind(&request.key)
            .bind(&request.operation)
            .bind(&request.user_id)
            .bind(&request.request_hash)
            .bind(&request.record_id)
            .bind(request.result.to_string())
            .bind(request.now)
            .bind(&request.authority_json)
            .execute(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?
            .rows_affected();
            if changed != 1 {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "IDEMPOTENCY_CONFLICT",
                    "This command key belongs to a different request.",
                ));
            }
            sqlx::query(
                "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,'hr_thai_payroll_profile',$6,$7,$8,$9,$10)",
            )
            .bind(format!("thai-profile-audit-{}", request.key))
            .bind(&request.key)
            .bind(&request.user_id)
            .bind(&request.assignment_id)
            .bind(&request.operation)
            .bind(&request.record_id)
            .bind(request.version)
            .bind(&request.operation)
            .bind(request.now)
            .bind(&request.authority_json)
            .execute(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
            let authority: Value =
                serde_json::from_str(&request.authority_json).unwrap_or(Value::Null);
            let payload = serde_json::json!({
                "authority": authority,
                "id": request.record_id,
                "state": request.result.get("status").and_then(Value::as_str).unwrap_or(""),
                "companyId": request.company_id,
                "version": request.version,
            })
            .to_string();
            sqlx::query(
                "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,'hr_thai_payroll_profile',$4,$5,$6,$7)",
            )
            .bind(format!("thai-profile-outbox-{}", request.key))
            .bind(&request.key)
            .bind(&request.operation)
            .bind(&request.record_id)
            .bind(request.version)
            .bind(payload)
            .bind(request.now)
            .execute(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
            Ok(())
        })
    }

    fn guard_engagement<'a>(
        &'a mut self,
        engagement_id: &'a str,
        company_id: &'a str,
        expected_version: i64,
        fail: BusinessError,
    ) -> ThaiWriteFuture<'a, ()> {
        Box::pin(async move {
            self.in_transaction()?;
            let statement = guard_statement(PP_GUARD_THAI_ENGAGEMENT_VERSION).ok_or_else(unavailable)?;
            debug_assert_eq!(statement.condition, SQL_THAI_ENGAGEMENT_GUARD);
            let sql = format!("SELECT {}", renumber(statement.condition));
            let held: bool = sqlx::query(AssertSqlSafe(sql))
                .bind(engagement_id)
                .bind(company_id)
                .bind(expected_version)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?
                .try_get(0)
                .map_err(|_| unavailable())?;
            if held { Ok(()) } else { Err(fail) }
        })
    }

    fn insert_profile<'a>(&'a mut self, profile: &'a InsertProfile) -> ThaiWriteFuture<'a, ()> {
        Box::pin(async move {
            self.in_transaction()?;
            sqlx::query(AssertSqlSafe(SQL_CREATE_THAI_PROFILE))
                .bind(&profile.id)
                .bind(&profile.company_id)
                .bind(&profile.engagement_id)
                .bind(profile.tax_year)
                .bind(&profile.effective_from)
                .bind(&profile.effective_to)
                .bind(profile.annual_deductions_minor)
                .bind(profile.scheduled_pays)
                .bind(profile.social_security_eligible)
                .bind(&profile.exemption_evidence)
                .bind(&profile.opening_through_date)
                .bind(profile.opening_taxable_minor)
                .bind(profile.opening_irregular_minor)
                .bind(profile.opening_withheld_minor)
                .bind(profile.prior_income_complete)
                .bind(&profile.evidence_ref)
                .bind(&profile.user_id)
                .bind(profile.now)
                .bind(profile.now)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }

    fn read_profile<'a>(
        &'a mut self,
        profile_id: &'a str,
        company_id: &'a str,
    ) -> ThaiWriteFuture<'a, Option<ThaiProfileReadRow>> {
        Box::pin(async move {
            self.in_transaction()?;
            let statement = read_statement(RD_THAI_PAYROLL_PROFILE).ok_or_else(unavailable)?;
            debug_assert_eq!(statement.sql, SQL_READ_THAI_PROFILE);
            let sql = format!(
                "SELECT to_jsonb(x)::text AS image FROM ({}) x",
                renumber(statement.sql)
            );
            let row = sqlx::query(AssertSqlSafe(sql))
                .bind(profile_id)
                .bind(company_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            row.map(|row| {
                let image: String = row.try_get("image").map_err(|_| unavailable())?;
                let value: Value = serde_json::from_str(&image).map_err(|_| unavailable())?;
                Ok(ThaiProfileReadRow {
                    engagement_id: image_text(&value, "engagement_id")?,
                    tax_year: image_int(&value, "tax_year")?,
                    effective_from: image_text(&value, "effective_from")?,
                    effective_to: image_text(&value, "effective_to")?,
                    status: image_text(&value, "status")?,
                    created_by: value
                        .get("created_by")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    version: image_int(&value, "version")?,
                    row: value,
                })
            })
            .transpose()
        })
    }

    fn lock_profile<'a>(&'a mut self, lock_key: &'a str) -> ThaiWriteFuture<'a, ()> {
        Box::pin(async move {
            self.in_transaction()?;
            let statement = lock_statement(PP_LOCK_ADVISORY).ok_or_else(unavailable)?;
            debug_assert_eq!(statement.sql, SQL_THAI_LOCK);
            sqlx::query(AssertSqlSafe(renumber(statement.sql)))
                .bind(lock_key)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }

    fn guard_profile_version<'a>(
        &'a mut self,
        profile_id: &'a str,
        company_id: &'a str,
        status: &'a str,
        version: i64,
        user_id: &'a str,
        fail: BusinessError,
    ) -> ThaiWriteFuture<'a, ()> {
        Box::pin(async move {
            self.in_transaction()?;
            let statement = guard_statement(PP_GUARD_THAI_PROFILE_VERSION).ok_or_else(unavailable)?;
            debug_assert_eq!(statement.condition, SQL_THAI_PROFILE_GUARD);
            let sql = format!("SELECT {}", renumber(statement.condition));
            let held: bool = sqlx::query(AssertSqlSafe(sql))
                .bind(profile_id)
                .bind(company_id)
                .bind(status)
                .bind(version)
                .bind(profile_id)
                .bind(company_id)
                .bind(version)
                .bind(user_id)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?
                .try_get(0)
                .map_err(|_| unavailable())?;
            if held { Ok(()) } else { Err(fail) }
        })
    }

    fn guard_no_overlap<'a>(
        &'a mut self,
        engagement_id: &'a str,
        company_id: &'a str,
        tax_year: i64,
        effective_to: &'a str,
        effective_from: &'a str,
        profile_id: &'a str,
        fail: BusinessError,
    ) -> ThaiWriteFuture<'a, ()> {
        Box::pin(async move {
            self.in_transaction()?;
            let statement = guard_statement(PP_GUARD_THAI_PROFILE_OVERLAP).ok_or_else(unavailable)?;
            debug_assert_eq!(statement.condition, SQL_THAI_OVERLAP_GUARD);
            let sql = format!("SELECT {}", renumber(statement.condition));
            let held: bool = sqlx::query(AssertSqlSafe(sql))
                .bind(engagement_id)
                .bind(company_id)
                .bind(tax_year)
                .bind(effective_to)
                .bind(effective_from)
                .bind(profile_id)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?
                .try_get(0)
                .map_err(|_| unavailable())?;
            if held { Ok(()) } else { Err(fail) }
        })
    }

    fn decide_profile<'a>(
        &'a mut self,
        status: &'a str,
        user_id: &'a str,
        now: i64,
        profile_id: &'a str,
        expected_status: &'a str,
        expected_version: i64,
        fail: BusinessError,
    ) -> ThaiWriteFuture<'a, ()> {
        Box::pin(async move {
            self.in_transaction()?;
            let updated = sqlx::query(AssertSqlSafe(SQL_DECIDE_THAI_PROFILE))
                .bind(status)
                .bind(status)
                .bind(user_id)
                .bind(now)
                .bind(profile_id)
                .bind(expected_version)
                .bind(expected_status)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            if updated.rows_affected() == 1 {
                Ok(())
            } else {
                Err(fail)
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn insert_decision_evidence<'a>(
        &'a mut self,
        id: &'a str,
        command_id: &'a str,
        profile_id: &'a str,
        action: &'a str,
        user_id: &'a str,
        assignment_id: &'a str,
        reviewed_version: i64,
        input_digest: &'a str,
        now: i64,
    ) -> ThaiWriteFuture<'a, ()> {
        Box::pin(async move {
            self.in_transaction()?;
            sqlx::query(AssertSqlSafe(SQL_THAI_DECISION_EVIDENCE))
                .bind(id)
                .bind(command_id)
                .bind(profile_id)
                .bind(action)
                .bind(user_id)
                .bind(assignment_id)
                .bind(reviewed_version)
                .bind(input_digest)
                .bind(now)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(())
        })
    }
}

pub struct PgThaiProfileWrite {
    pool: DatabasePool,
}

impl PgThaiProfileWrite {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl ThaiProfileWrite for PgThaiProfileWrite {
    fn create<'a>(
        &'a self,
        actor: &'a TailActor,
        input: &'a CreateThaiProfileInput,
        key: &'a str,
    ) -> ThaiWriteFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let now = now_ms();
        let actor = actor.clone();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let key = key.clone();
                Box::pin(async move {
                    let mut store = PgThaiProfileWriteStore::new(connection);
                    create_thai_profile(&mut store, &actor, &input, &key, now)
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

    fn decide<'a>(
        &'a self,
        actor: &'a TailActor,
        profile_id: &'a str,
        input: &'a DecideThaiProfileInput,
        key: &'a str,
    ) -> ThaiWriteFuture<'a, Value> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let evidence_id = uuid::Uuid::new_v4().to_string();
        let now = now_ms();
        let actor = actor.clone();
        let profile_id = profile_id.to_owned();
        let input = input.clone();
        let key = key.to_owned();
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let profile_id = profile_id.clone();
                let input = input.clone();
                let key = key.clone();
                let evidence_id = evidence_id.clone();
                Box::pin(async move {
                    let mut store = PgThaiProfileWriteStore::new(connection);
                    decide_thai_profile(
                        &mut store,
                        &actor,
                        &profile_id,
                        &input,
                        &key,
                        &evidence_id,
                        now,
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

    #[test]
    fn thai_write_statements_match_registries_verbatim() {
        assert_eq!(
            guard_statement(PP_GUARD_THAI_ENGAGEMENT_VERSION).unwrap().condition,
            SQL_THAI_ENGAGEMENT_GUARD
        );
        assert_eq!(
            guard_statement(PP_GUARD_THAI_PROFILE_VERSION).unwrap().condition,
            SQL_THAI_PROFILE_GUARD
        );
        assert_eq!(
            guard_statement(PP_GUARD_THAI_PROFILE_OVERLAP).unwrap().condition,
            SQL_THAI_OVERLAP_GUARD
        );
        assert_eq!(
            read_statement(RD_THAI_PAYROLL_PROFILE).unwrap().sql,
            SQL_READ_THAI_PROFILE
        );
        assert_eq!(lock_statement(PP_LOCK_ADVISORY).unwrap().sql, SQL_THAI_LOCK);
        assert_eq!(
            renumber(SQL_THAI_LOCK),
            "SELECT pg_advisory_xact_lock(hashtextextended($1,0))"
        );
        assert_eq!(
            renumber(SQL_READ_THAI_PROFILE),
            "SELECT * FROM hr_thai_payroll_profiles WHERE id=$1 AND company_id=$2"
        );
        assert!(SQL_CREATE_THAI_PROFILE.contains("VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19)"));
        assert!(SQL_CREATE_THAI_PROFILE.ends_with(" ON CONFLICT (id) DO NOTHING"));
        assert!(!SQL_CREATE_THAI_PROFILE.contains('?'));
        assert!(SQL_DECIDE_THAI_PROFILE.contains("CASE WHEN $2='approved' THEN $3 ELSE approved_by END"));
        assert!(SQL_DECIDE_THAI_PROFILE.ends_with("WHERE id=$5 AND version=$6 AND status=$7"));
        assert!(SQL_THAI_DECISION_EVIDENCE.starts_with("INSERT INTO decision_evidence(id,command_id,record_id,action,actor_id,assignment_id,reviewed_version,input_digest,created_at)"));
    }
}
