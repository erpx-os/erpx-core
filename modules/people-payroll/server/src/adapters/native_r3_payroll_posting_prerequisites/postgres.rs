//! PostgreSQL execution for the posting-prerequisite writes, the
//! final-pay cancellation and the posted-payslip issue. Finance
//! and collaboration statements copy their owner-registry SQL
//! verbatim (renumbered `?` -> `$n`); people reads, guards and
//! locks resolve the owner registries in `native_read_sql`,
//! `native_guard_sql` and `native_lock_sql`. Date/numeric columns
//! are cast to text so row images match the retained projections.
//! Values are always bound, never interpolated.

use super::application::{PostingStore, PreparedSlip};
use super::domain::{
    AccountInput, AccountResult, AccountRow, ChartInput, ChartResult, ChartRow, FinalPayInput,
    FinalPayResult, FinalPaySource, IssuableItem, IssuableRun, MoneyRow, OP_ACCOUNT, OP_CHART,
    OP_FINAL_PAY_CANCEL, OP_ISSUE_PAYSLIPS, OP_PERIOD, OP_RATE, PayGroupRow, PeriodInput,
    PeriodResult, PeriodRow, PostingActor, RateInput, RateResult, RateRow, References,
    final_pay_changed, fingerprint, idempotency_conflict, payslip_changed_identity,
    payslip_changed_posting, unavailable,
};
use crate::adapters::native_guard_sql::guard_statement;
use crate::adapters::native_lock_sql::lock_statement;
use crate::adapters::native_read_sql::read_statement;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{AssertSqlSafe, PgConnection, Row};

/// `finance_rd_commerce_posting_charts` (finance registry, verbatim).
pub const SQL_CHARTS: &str = "SELECT c.id,c.name,c.base_currency,c.status,c.version,to_jsonb(c)::text source FROM finance_charts c WHERE c.company_id=$1 ORDER BY c.id";
/// `finance_rd_commerce_posting_accounts` (finance registry, verbatim).
pub const SQL_ACCOUNTS: &str = "SELECT a.id,a.chart_id,a.code,a.name,a.category,a.currency,a.control_kind,a.status,a.version,to_jsonb(a)::text source FROM finance_accounts a WHERE a.company_id=$1 ORDER BY a.id";
/// `finance_rd_posting_prereq_periods` (finance registry; dates as text).
pub const SQL_PERIODS: &str = "SELECT p.id,p.name,p.start_date::text start_date,p.end_date::text end_date,p.state,p.close_version version,to_jsonb(p)::text source FROM finance_periods p WHERE p.company_id=$1 ORDER BY p.id";
/// `finance_rd_posting_prereq_fx_rates` (finance registry, verbatim).
pub const SQL_RATES: &str = "SELECT r.id,r.currency,r.effective_date::text effective_date,r.currency_per_usd::text,r.confirmed_at,to_jsonb(r)::text source FROM company_fx_rates r WHERE r.company_id=$1 ORDER BY r.id";
/// `finance_rd_posting_prereq_money_image` (finance registry, verbatim).
pub const SQL_MONEY: &str = "SELECT 'settings' kind,to_jsonb(s)::text source FROM company_money_settings s WHERE s.company_id=$1 UNION ALL SELECT 'scale:'||s.currency kind,to_jsonb(s)::text source FROM company_currency_scales s WHERE s.company_id=$2 ORDER BY kind";
/// `people_payroll_rd_payroll_posting_group` (people registry, verbatim).
pub const SQL_GROUPS: &str = "SELECT g.id,g.name,g.currency,g.status,to_jsonb(g)::text source FROM hr_pay_groups g WHERE g.company_id=$1 ORDER BY g.id";
/// `people_payroll_rd_payroll_posting_mapping` (people registry, verbatim).
pub const SQL_MAPPINGS: &str = "SELECT m.id,to_jsonb(m)::text source FROM hr_payroll_account_mappings m WHERE m.company_id=$1 ORDER BY m.id";
/// `finance_rd_money_scale` (finance registry, verbatim).
pub const SQL_MONEY_SCALE: &str =
    "SELECT scale FROM company_currency_scales WHERE company_id=$1 AND currency=$2";
/// `finance_rd_posting_receipt_image` (finance registry, verbatim).
pub const SQL_RECEIPT_IMAGE: &str = "SELECT to_jsonb(r)::text image,r.record_id FROM command_receipts r WHERE r.command_id=$1 AND r.operation=$2 AND r.actor_id=$3 AND r.authority_json::jsonb->>'companyId'=$4";
/// `finance_rd_command_receipt_record_image` (finance registry, verbatim).
pub const SQL_COMMAND_RECEIPT_RECORD: &str = "SELECT r.record_id,to_jsonb(r)::text image FROM command_receipts r WHERE r.command_id=$1 AND r.operation=$2 AND r.actor_id=$3 AND r.authority_json::jsonb->>'companyId'=$4";
/// `finance_rd_finance_receipt_image` (finance registry, verbatim).
pub const SQL_RECEIPT_IMAGE_BY_KEY: &str =
    "SELECT to_jsonb(r)::text image FROM command_receipts r WHERE r.command_id=$1";
/// `finance_rd_fin_chart_row` (finance registry, verbatim).
pub const SQL_CHART_ROW: &str =
    "SELECT id,base_currency FROM finance_charts WHERE id=$1 AND company_id=$2";
/// `finance_stmt_1` chart insert (finance owner-write registry).
pub const SQL_CHART_INSERT: &str = "INSERT INTO finance_charts(id,company_id,name,base_currency,accounting_basis,created_by,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)";
/// `finance_stmt_2` account insert (finance owner-write registry).
pub const SQL_ACCOUNT_INSERT: &str = "INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,parent_id,currency,is_control,control_kind,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)";
/// `finance_stmt_4` period insert (finance owner-write registry).
pub const SQL_PERIOD_INSERT: &str = "INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES($1,$2,$3,$4,$5,$6)";
/// `fx_rate_insert` (finance owner-write registry).
pub const SQL_RATE_INSERT: &str = "INSERT INTO company_fx_rates(id,company_id,currency,effective_date,currency_per_usd,confirmed_by,confirmed_at,note) VALUES($1,$2,$3,$4::date,$5::numeric,$6,$7,$8)";
/// `finance_lock_command_receipts_sre` (finance lock registry).
pub const SQL_LOCK_RECEIPTS: &str = "LOCK TABLE command_receipts IN SHARE ROW EXCLUSIVE MODE";
/// `finance_lock_charts_settings_share` (finance lock registry).
pub const SQL_LOCK_CHARTS_SETTINGS: &str = "LOCK TABLE finance_charts,finance_accounts,finance_periods,company_money_settings,company_currency_scales,company_fx_rates IN SHARE MODE";
/// `finance_lock_writer_chart_sre` (finance lock registry).
pub const SQL_LOCK_WRITER_CHART: &str = "LOCK TABLE finance_charts IN SHARE ROW EXCLUSIVE MODE";
/// `finance_lock_writer_account_sre` (finance lock registry).
pub const SQL_LOCK_WRITER_ACCOUNT: &str = "LOCK TABLE finance_accounts IN SHARE ROW EXCLUSIVE MODE";
/// `finance_lock_writer_period_sre` (finance lock registry).
pub const SQL_LOCK_WRITER_PERIOD: &str = "LOCK TABLE finance_periods IN SHARE ROW EXCLUSIVE MODE";
/// `finance_lock_writer_rate_sre` (finance lock registry).
pub const SQL_LOCK_WRITER_RATE: &str = "LOCK TABLE company_fx_rates IN SHARE ROW EXCLUSIVE MODE";
/// `finance_lock_payroll_final_pay_journals_share` (finance lock registry).
pub const SQL_LOCK_FINAL_JOURNALS: &str = "LOCK TABLE finance_journals IN SHARE MODE";
/// `files_lock_record_version_sources` (files lock registry).
pub const SQL_LOCK_ATTACHMENT_SOURCES: &str =
    "LOCK TABLE attachment_sets,attachment_events,command_receipts IN SHARE MODE";
/// `finance_rd_payroll_final_pay_cancellation_money` (finance registry).
pub const SQL_FINAL_MONEY: &str = "SELECT count(*)>0 present,COALESCE(jsonb_agg(to_jsonb(j) ORDER BY j.id),'[]'::jsonb)::text image FROM finance_journals j WHERE j.company_id=$1 AND j.source_type='payroll' AND j.source_id=$2";
/// `pc_payroll_cancellation_grant` (identity registry, renumbered).
pub const SQL_CANCELLATION_GRANT: &str = "SELECT 1 WHERE EXISTS(SELECT 1 FROM assignments a WHERE a.id=$1 AND a.company_id=$2 AND a.user_id=$3 AND a.role=$4 AND a.scope_kind='holding' AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) AND iam_role_allows(a.role,a.company_id,'payroll.prepare') AND EXISTS(SELECT 1 FROM (SELECT \"id\", \"kind\", \"slug\", \"display_name\", \"parent_id\", \"company_id\", \"branch_id\", \"status\", \"hierarchy_revision\" FROM organization_nodes) c WHERE c.id=a.company_id AND c.status='active'))";
/// `payroll_final_pay_cancel_event` (collaboration registry).
pub const SQL_FINAL_EVENT: &str = "INSERT INTO hr_payroll_final_pay_events(id,preparation_id,task_id,run_id,company_id,action,actor_id,task_version,evidence_json,created_at) VALUES($1,$2,$3,$4,$5,'cancelled',$6,$7,$8,$9)";
/// `payroll_run_cancel` (collaboration registry).
pub const SQL_RUN_CANCEL: &str = "UPDATE hr_payroll_runs SET status='cancelled',version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3 AND version=$4";
/// `payroll_final_pay_prep_cancel` (collaboration registry).
pub const SQL_PREP_CANCEL: &str = "UPDATE hr_payroll_final_pay_preparations SET status='cancelled',version=version+1,updated_at=$1 WHERE id=$2 AND company_id=$3 AND version=$4";
/// `finance_rd_payroll_payslip_posting` (finance registry, renumbered).
pub const SQL_PAYSLIP_POSTING: &str = "SELECT p.journal_id,r.version FROM (SELECT \"id\",\"run_id\",\"journal_id\",\"created_at\",\"account_mapping_id\",\"account_mapping_version\" FROM hr_payroll_postings) p JOIN (SELECT \"id\",\"company_id\",\"pay_group_id\",\"country_pack_id\",\"period_start\",\"period_end\",\"pay_date\",\"currency\",\"mode\",\"status\",\"revision\",\"totals_json\",\"input_digest\",\"error_message\",\"version\",\"created_by\",\"approved_by\",\"posted_by\",\"created_at\",\"updated_at\",\"scope_engagement_id\",\"submitted_by\",\"submitted_digest\",\"submitted_at\",\"adjustment_of_run_id\" FROM hr_payroll_runs) r ON r.id=p.run_id JOIN finance_journals j ON j.id=p.journal_id WHERE r.id=$1 AND r.company_id=$2 AND r.status='posted' AND r.version=$3 AND j.status='posted'";
/// `payslip_issuable_run` consumed projection (native-lane-8 read).
pub const SQL_ISSUABLE_RUN: &str = "SELECT revision,version,mode,period_start::text period_start,period_end::text period_end,pay_date::text pay_date,currency,input_digest FROM hr_payroll_runs WHERE id=$1 AND company_id=$2 AND status IN ('approved','posted')";
/// `payslip_issuable_items` (native-lane-8 read, verbatim).
pub const SQL_ISSUABLE_ITEMS: &str = "SELECT i.id,i.engagement_id,e.person_id,p.user_id recipient_user_id,i.input_snapshot_json::text input_snapshot_json,i.result_json::text result_json,i.gross_minor,i.deductions_minor,i.employer_cost_minor,i.net_minor FROM hr_payroll_items i JOIN hr_engagements e ON e.id=i.engagement_id AND e.company_id=$1 JOIN hr_people p ON p.id=e.person_id AND p.company_id=e.company_id WHERE i.run_id=$2 AND i.worker_type='employee' AND i.status IN ('calculated','approved','posted') ORDER BY i.id";
/// `org_read_company_display_name` (organization registry, verbatim).
pub const SQL_COMPANY_NAME: &str =
    "SELECT display_name FROM organization_nodes WHERE id=$1 AND kind='company'";
/// `pc_payroll_active_grant` (identity registry, renumbered).
pub const SQL_ACTIVE_GRANT: &str = "SELECT 1 FROM assignments a WHERE a.id=$1 AND a.company_id=$2 AND a.user_id=$3 AND a.role=$4 AND iam_assignment_active(a.id,$5) AND iam_principal_active(a.user_id,a.company_id,$6) AND iam_role_allows(a.role,a.company_id,$7) AND (a.scope_kind='holding' OR a.scope_kind='branch' AND a.scope_node_id=$8 OR a.scope_kind='department' AND a.scope_node_id=$9)";
/// `people_issued_payslip` (collaboration registry, renumbered).
pub const SQL_PAYSLIP_INSERT: &str = "INSERT INTO hr_issued_payslips(id,company_id,run_id,run_revision,run_version,item_id,engagement_id,person_id,recipient_user_id,pay_date,currency,gross_minor,deductions_minor,net_minor,source_digest,snapshot_json,export_html,export_sha256,issued_by,command_id,issued_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21)";
/// IAM same-person probe (`iam_same_person` owner function).
pub const SQL_SAME_PERSON: &str = "SELECT iam_same_person($1,$2,$3)";

/// `?` -> `$n` outside single-quoted literals (registry SQL shape).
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

fn text(row: &sqlx::postgres::PgRow, column: &str) -> Result<String, BusinessError> {
    row.try_get::<String, _>(column).map_err(|_| unavailable())
}

fn optional_text(
    row: &sqlx::postgres::PgRow,
    column: &str,
) -> Result<Option<String>, BusinessError> {
    row.try_get::<Option<String>, _>(column)
        .map_err(|_| unavailable())
}

fn integer(row: &sqlx::postgres::PgRow, column: &str) -> Result<i64, BusinessError> {
    row.try_get::<i64, _>(column).map_err(|_| unavailable())
}

fn flag(row: &sqlx::postgres::PgRow, column: &str) -> Result<bool, BusinessError> {
    row.try_get::<bool, _>(column).map_err(|_| unavailable())
}

/// Pg store on the caller's serializable unit.
pub struct PgPostingStore<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgPostingStore<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn exec(&mut self, sql: &str) -> Result<(), BusinessError> {
        sqlx::query(AssertSqlSafe(sql))
            .execute(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }

    async fn registry_lock(&mut self, kind: &str) -> Result<(), BusinessError> {
        let statement = lock_statement(kind).ok_or_else(unavailable)?;
        if statement.bind_count != 0 {
            return Err(unavailable());
        }
        self.exec(&renumber(statement.sql)).await
    }

    async fn registry_read_bool(
        &mut self,
        kind: &str,
        binds: Vec<Value>,
    ) -> Result<bool, BusinessError> {
        let statement = read_statement(kind).ok_or_else(unavailable)?;
        if statement.bind_count != binds.len() {
            return Err(unavailable());
        }
        let sql = renumber(statement.sql);
        let mut query = sqlx::query(AssertSqlSafe(sql.as_str()));
        for bind in &binds {
            query = match bind {
                Value::String(text) => query.bind(text.clone()),
                Value::Number(number) => match number.as_i64() {
                    Some(int) => query.bind(int),
                    None => query.bind(number.as_f64().unwrap_or(0.0)),
                },
                Value::Null => query.bind(Option::<String>::None),
                other => query.bind(other.to_string()),
            };
        }
        let row = query
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(row.is_some())
    }
}

fn authority_json(actor: &PostingActor) -> String {
    serde_json::json!({
        "role": actor.role,
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "branchId": actor.branch_id,
        "departmentId": actor.department_id,
        "userId": actor.user_id,
    })
    .to_string()
}

/// Receipt/audit/outbox ledger finish (people owner shape).
#[allow(clippy::too_many_arguments)]
async fn insert_ledger(
    connection: &mut PgConnection,
    actor: &PostingActor,
    key: &str,
    operation: &str,
    record_type: &str,
    audit_stem: &str,
    record_id: &str,
    version: i64,
    result_json: &str,
    state: &str,
    hash: &str,
    now_ms: i64,
) -> Result<(), BusinessError> {
    let authority = authority_json(actor);
    let changed = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind(operation)
    .bind(&actor.user_id)
    .bind(hash)
    .bind(record_id)
    .bind(result_json)
    .bind(now_ms)
    .bind(&authority)
    .execute(&mut *connection)
    .await
    .map_err(|_| unavailable())?
    .rows_affected();
    if changed != 1 {
        return Err(idempotency_conflict());
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$7,$9,$10) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("{audit_stem}-audit-{key}"))
    .bind(key)
    .bind(&actor.user_id)
    .bind(&actor.assignment_id)
    .bind(operation)
    .bind(record_type)
    .bind(record_id)
    .bind(version)
    .bind(now_ms)
    .bind(&authority)
    .execute(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    let payload = serde_json::json!({
        "authority": serde_json::from_str::<Value>(&authority).unwrap_or(Value::Null),
        "id": record_id,
        "state": state,
        "companyId": actor.company_id,
        "version": version,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(format!("{audit_stem}-outbox-{key}"))
    .bind(key)
    .bind(operation)
    .bind(record_type)
    .bind(record_id)
    .bind(version)
    .bind(payload)
    .bind(now_ms)
    .execute(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    Ok(())
}

impl PostingStore for PgPostingStore<'_> {
    fn references(
        &mut self,
        actor: &PostingActor,
    ) -> super::application::PostingFuture<'_, References> {
        let company = actor.company_id.clone();
        Box::pin(async move {
            let chart_rows = sqlx::query(SQL_CHARTS)
                .bind(&company)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let mut charts = Vec::new();
            for row in &chart_rows {
                charts.push(ChartRow {
                    id: text(row, "id")?,
                    name: text(row, "name")?,
                    base_currency: text(row, "base_currency")?,
                    status: text(row, "status")?,
                    version: integer(row, "version")?,
                    source: text(row, "source")?,
                });
            }
            let account_rows = sqlx::query(SQL_ACCOUNTS)
                .bind(&company)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let mut accounts = Vec::new();
            for row in &account_rows {
                accounts.push(AccountRow {
                    id: text(row, "id")?,
                    chart_id: text(row, "chart_id")?,
                    code: text(row, "code")?,
                    name: text(row, "name")?,
                    category: text(row, "category")?,
                    currency: optional_text(row, "currency")?,
                    control_kind: text(row, "control_kind")?,
                    status: text(row, "status")?,
                    version: integer(row, "version")?,
                    source: text(row, "source")?,
                });
            }
            let period_rows = sqlx::query(SQL_PERIODS)
                .bind(&company)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let mut periods = Vec::new();
            for row in &period_rows {
                periods.push(PeriodRow {
                    id: text(row, "id")?,
                    name: text(row, "name")?,
                    start_date: text(row, "start_date")?,
                    end_date: text(row, "end_date")?,
                    state: text(row, "state")?,
                    version: integer(row, "version")?,
                    source: text(row, "source")?,
                });
            }
            let rate_rows = sqlx::query(SQL_RATES)
                .bind(&company)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let mut rates = Vec::new();
            for row in &rate_rows {
                rates.push(RateRow {
                    id: text(row, "id")?,
                    currency: text(row, "currency")?,
                    effective_date: text(row, "effective_date")?,
                    currency_per_usd: text(row, "currency_per_usd")?,
                    confirmed_at: integer(row, "confirmed_at")?,
                    source: text(row, "source")?,
                });
            }
            let money_rows = sqlx::query(SQL_MONEY)
                .bind(&company)
                .bind(&company)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let mut money = Vec::new();
            for row in &money_rows {
                money.push(MoneyRow {
                    kind: text(row, "kind")?,
                    source: text(row, "source")?,
                });
            }
            let group_rows = sqlx::query(SQL_GROUPS)
                .bind(&company)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let mut groups = Vec::new();
            for row in &group_rows {
                groups.push(PayGroupRow {
                    id: text(row, "id")?,
                    name: text(row, "name")?,
                    currency: text(row, "currency")?,
                    status: text(row, "status")?,
                    source: text(row, "source")?,
                });
            }
            let mapping_rows = sqlx::query(SQL_MAPPINGS)
                .bind(&company)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let mut mapping_sources = Vec::new();
            for row in &mapping_rows {
                mapping_sources.push(text(row, "source")?);
            }
            Ok(References {
                charts,
                accounts,
                periods,
                rates,
                money,
                groups,
                mapping_sources,
            })
        })
    }

    fn money_scale(
        &mut self,
        company_id: &str,
        currency: &str,
    ) -> super::application::PostingFuture<'_, Option<i64>> {
        let company = company_id.to_owned();
        let currency = currency.to_owned();
        Box::pin(async move {
            let row = sqlx::query(SQL_MONEY_SCALE)
                .bind(&company)
                .bind(&currency)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            match row {
                Some(row) => Ok(Some(integer(&row, "scale")?)),
                None => Ok(None),
            }
        })
    }

    fn lock_posting(&mut self, kind: &str) -> super::application::PostingFuture<'_, ()> {
        let kind = kind.to_owned();
        Box::pin(async move {
            self.exec(SQL_LOCK_RECEIPTS).await?;
            let writer = match kind.as_str() {
                "chart" => Some(SQL_LOCK_WRITER_CHART),
                "account" => Some(SQL_LOCK_WRITER_ACCOUNT),
                "period" => Some(SQL_LOCK_WRITER_PERIOD),
                "rate" => Some(SQL_LOCK_WRITER_RATE),
                _ => None,
            };
            if let Some(sql) = writer {
                self.exec(sql).await?;
            }
            self.exec(SQL_LOCK_CHARTS_SETTINGS).await?;
            self.registry_lock("pp_lock_table_payroll_posting_prerequisites")
                .await
        })
    }

    fn lock_final_pay(&mut self) -> super::application::PostingFuture<'_, ()> {
        Box::pin(async move {
            self.registry_lock("pp_lock_table_receipts").await?;
            self.registry_lock("pp_lock_table_final_pay_run").await?;
            self.registry_lock("pp_lock_table_final_pay_settlement")
                .await?;
            self.exec(SQL_LOCK_FINAL_JOURNALS).await?;
            self.exec(SQL_LOCK_ATTACHMENT_SOURCES).await
        })
    }

    fn receipt_image(
        &mut self,
        key: &str,
        operation: &str,
        actor: &PostingActor,
    ) -> super::application::PostingFuture<'_, Option<(String, String)>> {
        let key = key.to_owned();
        let operation = operation.to_owned();
        let user = actor.user_id.clone();
        let company = actor.company_id.clone();
        Box::pin(async move {
            let row = sqlx::query(SQL_RECEIPT_IMAGE)
                .bind(&key)
                .bind(&operation)
                .bind(&user)
                .bind(&company)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            match row {
                Some(row) => Ok(Some((text(&row, "image")?, text(&row, "record_id")?))),
                None => Ok(None),
            }
        })
    }

    fn receipt_image_by_key(
        &mut self,
        key: &str,
    ) -> super::application::PostingFuture<'_, Option<String>> {
        let key = key.to_owned();
        Box::pin(async move {
            let row = sqlx::query(SQL_RECEIPT_IMAGE_BY_KEY)
                .bind(&key)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            match row {
                Some(row) => Ok(Some(text(&row, "image")?)),
                None => Ok(None),
            }
        })
    }

    fn command_receipt_record(
        &mut self,
        key: &str,
        operation: &str,
        actor: &PostingActor,
    ) -> super::application::PostingFuture<'_, Option<(String, String)>> {
        let key = key.to_owned();
        let operation = operation.to_owned();
        let user = actor.user_id.clone();
        let company = actor.company_id.clone();
        Box::pin(async move {
            let row = sqlx::query(SQL_COMMAND_RECEIPT_RECORD)
                .bind(&key)
                .bind(&operation)
                .bind(&user)
                .bind(&company)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            match row {
                Some(row) => Ok(Some((text(&row, "record_id")?, text(&row, "image")?))),
                None => Ok(None),
            }
        })
    }

    fn receipt_exists(&mut self, key: &str) -> super::application::PostingFuture<'_, bool> {
        let key = key.to_owned();
        Box::pin(async move {
            self.registry_read_bool(
                "people_payroll_rd_cancellation_receipt_prior",
                vec![Value::String(key)],
            )
            .await
        })
    }

    fn replay(
        &mut self,
        actor: &PostingActor,
        key: &str,
        operation: &str,
        record_id: &str,
        hash: &str,
    ) -> super::application::PostingFuture<'_, Option<Value>> {
        let key = key.to_owned();
        let operation = operation.to_owned();
        let record_id = record_id.to_owned();
        let hash = hash.to_owned();
        let user = actor.user_id.clone();
        let company = actor.company_id.clone();
        Box::pin(async move {
            let row = sqlx::query(
                "SELECT result_json FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND authority_json::jsonb->>'companyId'=$4 AND record_id=$5 AND request_hash=$6 FOR UPDATE",
            )
            .bind(&key)
            .bind(&operation)
            .bind(&user)
            .bind(&company)
            .bind(&record_id)
            .bind(&hash)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
            if let Some(row) = row {
                let raw: Option<String> =
                    row.try_get("result_json").map_err(|_| unavailable())?;
                let text = raw.ok_or_else(unavailable)?;
                let value: Value = serde_json::from_str(&text).map_err(|_| unavailable())?;
                return Ok(Some(value));
            }
            let prior =
                sqlx::query("SELECT 1 FROM command_receipts WHERE command_id=$1 FOR UPDATE")
                    .bind(&key)
                    .fetch_optional(&mut *self.connection)
                    .await
                    .map_err(|_| unavailable())?;
            if prior.is_some() {
                return Err(idempotency_conflict());
            }
            Ok(None)
        })
    }

    fn chart_row(
        &mut self,
        chart_id: &str,
        company_id: &str,
    ) -> super::application::PostingFuture<'_, Option<(String, String)>> {
        let chart_id = chart_id.to_owned();
        let company = company_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(SQL_CHART_ROW)
                .bind(&chart_id)
                .bind(&company)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            match row {
                Some(row) => Ok(Some((text(&row, "id")?, text(&row, "base_currency")?))),
                None => Ok(None),
            }
        })
    }

    fn commit_chart(
        &mut self,
        actor: &PostingActor,
        key: &str,
        request: &ChartInput,
        chart_id: &str,
        now_ms: i64,
    ) -> super::application::PostingFuture<'_, ChartResult> {
        let actor = actor.clone();
        let key = key.to_owned();
        let request = request.clone();
        let chart_id = chart_id.to_owned();
        Box::pin(async move {
            let result = ChartResult {
                id: chart_id.clone(),
                company_id: actor.company_id.clone(),
                name: request.name.clone(),
                base_currency: request.base_currency.clone(),
                accounting_basis: request.accounting_basis.clone(),
                version: 1,
            };
            sqlx::query(SQL_CHART_INSERT)
                .bind(&chart_id)
                .bind(&actor.company_id)
                .bind(&request.name)
                .bind(&request.base_currency)
                .bind(&request.accounting_basis)
                .bind(&actor.user_id)
                .bind(now_ms)
                .bind(now_ms)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let hash = fingerprint(
                &actor,
                OP_CHART,
                &chart_id,
                &super::domain::chart_request_json(&request),
            );
            let result_json = serde_json::to_string(&result).map_err(|_| unavailable())?;
            insert_ledger(
                self.connection,
                &actor,
                &key,
                OP_CHART,
                "finance_charts",
                "finance-chart",
                &chart_id,
                1,
                &result_json,
                "active",
                &hash,
                now_ms,
            )
            .await?;
            Ok(result)
        })
    }

    fn commit_account(
        &mut self,
        actor: &PostingActor,
        key: &str,
        request: &AccountInput,
        account_id: &str,
        currency: &str,
        now_ms: i64,
    ) -> super::application::PostingFuture<'_, AccountResult> {
        let actor = actor.clone();
        let key = key.to_owned();
        let request = request.clone();
        let account_id = account_id.to_owned();
        let currency = currency.to_owned();
        Box::pin(async move {
            let parent: Option<String> = match &request.parent_id {
                Some(Some(parent)) => Some(parent.clone()),
                _ => None,
            };
            let is_control = request.is_control || request.control_kind != "none";
            let result = AccountResult {
                id: account_id.clone(),
                company_id: actor.company_id.clone(),
                chart_id: request.chart_id.clone(),
                code: request.code.clone(),
                name: request.name.clone(),
                category: request.category.clone(),
                parent_id: request.parent_id.clone(),
                currency: currency.clone(),
                is_control,
                control_kind: request.control_kind.clone(),
                version: 1,
            };
            sqlx::query(SQL_ACCOUNT_INSERT)
                .bind(&account_id)
                .bind(&request.chart_id)
                .bind(&actor.company_id)
                .bind(&request.code)
                .bind(&request.name)
                .bind(&request.category)
                .bind(parent.as_deref())
                .bind(&currency)
                .bind(i64::from(is_control))
                .bind(&request.control_kind)
                .bind(now_ms)
                .bind(now_ms)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let hash = fingerprint(
                &actor,
                OP_ACCOUNT,
                &account_id,
                &super::domain::account_request_json(&request),
            );
            let result_json = serde_json::to_string(&result).map_err(|_| unavailable())?;
            insert_ledger(
                self.connection,
                &actor,
                &key,
                OP_ACCOUNT,
                "finance_accounts",
                "finance-account",
                &account_id,
                1,
                &result_json,
                "active",
                &hash,
                now_ms,
            )
            .await?;
            Ok(result)
        })
    }

    fn commit_period(
        &mut self,
        actor: &PostingActor,
        key: &str,
        request: &PeriodInput,
        period_id: &str,
        now_ms: i64,
    ) -> super::application::PostingFuture<'_, PeriodResult> {
        let actor = actor.clone();
        let key = key.to_owned();
        let request = request.clone();
        let period_id = period_id.to_owned();
        Box::pin(async move {
            let result = PeriodResult {
                id: period_id.clone(),
                company_id: actor.company_id.clone(),
                name: request.name.clone(),
                start_date: request.start_date.clone(),
                end_date: request.end_date.clone(),
                state: "open".to_owned(),
                version: 0,
            };
            sqlx::query(SQL_PERIOD_INSERT)
                .bind(&period_id)
                .bind(&actor.company_id)
                .bind(&request.name)
                .bind(&request.start_date)
                .bind(&request.end_date)
                .bind(now_ms)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let hash = fingerprint(
                &actor,
                OP_PERIOD,
                &period_id,
                &super::domain::period_request_json(&request),
            );
            let result_json = serde_json::to_string(&result).map_err(|_| unavailable())?;
            insert_ledger(
                self.connection,
                &actor,
                &key,
                OP_PERIOD,
                "finance_periods",
                "finance-period",
                &period_id,
                0,
                &result_json,
                "open",
                &hash,
                now_ms,
            )
            .await?;
            Ok(result)
        })
    }

    fn commit_rate(
        &mut self,
        actor: &PostingActor,
        key: &str,
        request: &RateInput,
        rate_id: &str,
        now_ms: i64,
    ) -> super::application::PostingFuture<'_, RateResult> {
        let actor = actor.clone();
        let key = key.to_owned();
        let request = request.clone();
        let rate_id = rate_id.to_owned();
        Box::pin(async move {
            let result = RateResult {
                id: rate_id.clone(),
                currency: request.currency.clone(),
                effective_date: request.effective_date.clone(),
                currency_per_usd: request.currency_per_usd.clone(),
                confirmed_at: now_ms,
            };
            sqlx::query(SQL_RATE_INSERT)
                .bind(&rate_id)
                .bind(&actor.company_id)
                .bind(&request.currency)
                .bind(&request.effective_date)
                .bind(&request.currency_per_usd)
                .bind(&actor.user_id)
                .bind(now_ms)
                .bind(&request.note)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let hash = fingerprint(
                &actor,
                OP_RATE,
                &rate_id,
                &super::domain::rate_request_json(&request),
            );
            let result_json = serde_json::to_string(&result).map_err(|_| unavailable())?;
            insert_ledger(
                self.connection,
                &actor,
                &key,
                OP_RATE,
                "company_fx_rates",
                "money-rate",
                &rate_id,
                1,
                &result_json,
                "confirmed",
                &hash,
                now_ms,
            )
            .await?;
            Ok(result)
        })
    }

    fn final_pay_schema(&mut self) -> super::application::PostingFuture<'_, bool> {
        Box::pin(async move {
            let statement =
                read_statement("people_payroll_rd_final_pay_cancellation_schema_available")
                    .ok_or_else(unavailable)?;
            let sql = statement.sql.to_owned();
            let row = sqlx::query(AssertSqlSafe(sql.as_str()))
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            match row {
                Some(row) => Ok(flag(&row, "ready")?),
                None => Ok(false),
            }
        })
    }

    fn final_pay_source(
        &mut self,
        actor: &PostingActor,
        run_id: &str,
        exclude_event_id: &str,
    ) -> super::application::PostingFuture<'_, Option<FinalPaySource>> {
        let run_id = run_id.to_owned();
        let exclude = exclude_event_id.to_owned();
        let company = actor.company_id.clone();
        Box::pin(async move {
            let statement = read_statement("people_payroll_rd_final_pay_cancellation_source")
                .ok_or_else(unavailable)?;
            if statement.bind_count != 3 {
                return Err(unavailable());
            }
            let sql = renumber(statement.sql);
            let row = sqlx::query(AssertSqlSafe(sql.as_str()))
                .bind(&exclude)
                .bind(&run_id)
                .bind(&company)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let Some(row) = row else {
                return Ok(None);
            };
            let mut source = FinalPaySource {
                id: text(&row, "id")?,
                company_id: text(&row, "companyId")?,
                run_id: text(&row, "runId")?,
                task_id: text(&row, "taskId")?,
                case_id: text(&row, "caseId")?,
                engagement_id: text(&row, "engagementId")?,
                version: integer(&row, "version")?,
                run_version: integer(&row, "runVersion")?,
                task_version: integer(&row, "taskVersion")?,
                case_version: integer(&row, "caseVersion")?,
                status: text(&row, "status")?,
                run_status: text(&row, "runStatus")?,
                mode: text(&row, "mode")?,
                prepared_by: text(&row, "preparedBy")?,
                assignee_id: optional_text(&row, "assigneeId")?,
                task_status: text(&row, "taskStatus")?,
                case_status: text(&row, "caseStatus")?,
                clearance_type: optional_text(&row, "clearanceType")?,
                reviewed: flag(&row, "reviewed")?,
                original_preparation: flag(&row, "originalPreparation")?,
                original_parent_cancellation: flag(&row, "originalParentCancellation")?,
                no_money_effects: false,
                preparation_image: text(&row, "preparationImage")?,
                run_image: text(&row, "runImage")?,
                task_image: text(&row, "taskImage")?,
                case_image: text(&row, "caseImage")?,
                engagement_image: text(&row, "engagementImage")?,
                children_image: text(&row, "childrenImage")?,
                events_image: text(&row, "eventsImage")?,
                finance_image: String::new(),
                image: String::new(),
            };
            let money_row = sqlx::query(SQL_FINAL_MONEY)
                .bind(&company)
                .bind(&source.run_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let Some(money_row) = money_row else {
                return Err(unavailable());
            };
            let has_money = flag(&money_row, "present")?;
            let finance_image = text(&money_row, "image")?;
            let children: Value =
                serde_json::from_str(&source.children_image).map_err(|_| unavailable())?;
            let count = |key: &str| -> usize {
                children
                    .get(key)
                    .and_then(Value::as_array)
                    .map(Vec::len)
                    .unwrap_or(0)
            };
            let approved_items = children
                .get("items")
                .and_then(Value::as_array)
                .map(|items| {
                    items.iter().any(|item| {
                        item.get("status").and_then(Value::as_str) == Some("approved")
                            || item.get("status").and_then(Value::as_str) == Some("posted")
                    })
                })
                .unwrap_or(false);
            source.no_money_effects = !has_money
                && count("postings") == 0
                && count("payslips") == 0
                && count("batches") == 0
                && count("deductions") == 0
                && count("corrections") == 0
                && !approved_items;
            source.finance_image = finance_image;
            source.image = serde_json::json!([
                source.preparation_image,
                source.run_image,
                source.task_image,
                source.case_image,
                source.engagement_image,
                source.children_image,
                source.events_image,
                source.finance_image,
                source.original_preparation,
                source.original_parent_cancellation,
            ])
            .to_string();
            Ok(Some(source))
        })
    }

    fn final_pay_terminal(
        &mut self,
        company_id: &str,
        preparation_id: &str,
    ) -> super::application::PostingFuture<'_, bool> {
        let company = company_id.to_owned();
        let preparation = preparation_id.to_owned();
        Box::pin(async move {
            self.registry_read_bool(
                "people_payroll_rd_final_pay_cancellation_terminal",
                vec![
                    Value::String(company.clone()),
                    Value::String(preparation),
                    Value::String(company),
                ],
            )
            .await
        })
    }

    fn final_pay_valid(
        &mut self,
        preparation_id: &str,
    ) -> super::application::PostingFuture<'_, bool> {
        let preparation = preparation_id.to_owned();
        Box::pin(async move {
            let statement =
                read_statement("people_payroll_rd_final_pay_valid").ok_or_else(unavailable)?;
            if statement.bind_count != 1 {
                return Err(unavailable());
            }
            let sql = renumber(statement.sql);
            let row = sqlx::query(AssertSqlSafe(sql.as_str()))
                .bind(&preparation)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            match row {
                Some(row) => Ok(flag(&row, "valid").unwrap_or(false)),
                None => Ok(false),
            }
        })
    }

    fn cancellation_grant(
        &mut self,
        actor: &PostingActor,
    ) -> super::application::PostingFuture<'_, bool> {
        let assignment = actor.assignment_id.clone();
        let company = actor.company_id.clone();
        let user = actor.user_id.clone();
        let role = actor.role.clone();
        Box::pin(async move {
            let row = sqlx::query(SQL_CANCELLATION_GRANT)
                .bind(&assignment)
                .bind(&company)
                .bind(&user)
                .bind(&role)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn same_person(
        &mut self,
        actor: &PostingActor,
        user_id: &str,
    ) -> super::application::PostingFuture<'_, bool> {
        let user = actor.user_id.clone();
        let company = actor.company_id.clone();
        let other = user_id.to_owned();
        Box::pin(async move {
            let value: bool = sqlx::query_scalar(SQL_SAME_PERSON)
                .bind(&user)
                .bind(&other)
                .bind(&company)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(value)
        })
    }

    fn final_pay_guard(
        &mut self,
        source: &FinalPaySource,
    ) -> super::application::PostingFuture<'_, bool> {
        let source = source.clone();
        Box::pin(async move {
            let guard = guard_statement("pp_guard_final_pay_cancellation_source")
                .ok_or_else(unavailable)?;
            if guard.bind_count != 6 {
                return Err(unavailable());
            }
            let sql = format!("SELECT {}", renumber(guard.condition));
            let value: bool = sqlx::query_scalar(AssertSqlSafe(sql.as_str()))
                .bind(&source.id)
                .bind(&source.company_id)
                .bind(&source.preparation_image)
                .bind(&source.run_image)
                .bind(&source.task_image)
                .bind(&source.case_image)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(value)
        })
    }

    fn commit_final_pay(
        &mut self,
        actor: &PostingActor,
        source: &FinalPaySource,
        input: &FinalPayInput,
        key: &str,
        now_ms: i64,
        result: &FinalPayResult,
    ) -> super::application::PostingFuture<'_, FinalPayResult> {
        let actor = actor.clone();
        let source = source.clone();
        let input = input.clone();
        let key = key.to_owned();
        let result = result.clone();
        Box::pin(async move {
            let evidence = serde_json::json!({
                "preparation": serde_json::from_str::<Value>(&source.preparation_image).map_err(|_| unavailable())?,
                "run": serde_json::from_str::<Value>(&source.run_image).map_err(|_| unavailable())?,
                "task": serde_json::from_str::<Value>(&source.task_image).map_err(|_| unavailable())?,
                "case": serde_json::from_str::<Value>(&source.case_image).map_err(|_| unavailable())?,
                "reason": input.reason,
            })
            .to_string();
            sqlx::query(SQL_FINAL_EVENT)
                .bind(&result.cancellation_id)
                .bind(&source.id)
                .bind(&source.task_id)
                .bind(&source.run_id)
                .bind(&source.company_id)
                .bind(&actor.user_id)
                .bind(source.task_version)
                .bind(&evidence)
                .bind(now_ms)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let run_changed = sqlx::query(SQL_RUN_CANCEL)
                .bind(now_ms)
                .bind(&source.run_id)
                .bind(&source.company_id)
                .bind(source.run_version)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?
                .rows_affected();
            if run_changed != 1 {
                return Err(final_pay_changed());
            }
            let prep_changed = sqlx::query(SQL_PREP_CANCEL)
                .bind(now_ms)
                .bind(&source.id)
                .bind(&source.company_id)
                .bind(source.version)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?
                .rows_affected();
            if prep_changed != 1 {
                return Err(final_pay_changed());
            }
            let hash = fingerprint(
                &actor,
                OP_FINAL_PAY_CANCEL,
                &source.id,
                &super::domain::final_pay_json(&input),
            );
            let result_json = serde_json::to_string(&result).map_err(|_| unavailable())?;
            insert_ledger(
                self.connection,
                &actor,
                &key,
                OP_FINAL_PAY_CANCEL,
                "hr_payroll_final_pay_preparations",
                "people-payroll-final-pay-cancel",
                &source.id,
                result.version,
                &result_json,
                "cancelled",
                &hash,
                now_ms,
            )
            .await?;
            Ok(result)
        })
    }

    fn active_grant(
        &mut self,
        actor: &PostingActor,
        permission: &str,
        now_ms: i64,
    ) -> super::application::PostingFuture<'_, bool> {
        let assignment = actor.assignment_id.clone();
        let company = actor.company_id.clone();
        let user = actor.user_id.clone();
        let role = actor.role.clone();
        let permission = permission.to_owned();
        let branch = actor.branch_id.clone();
        let department = actor.department_id.clone();
        Box::pin(async move {
            let row = sqlx::query(SQL_ACTIVE_GRANT)
                .bind(&assignment)
                .bind(&company)
                .bind(&user)
                .bind(&role)
                .bind(now_ms)
                .bind(now_ms)
                .bind(&permission)
                .bind(branch.as_deref())
                .bind(department.as_deref())
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn payslip_posting(
        &mut self,
        run_id: &str,
        company_id: &str,
        expected_version: i64,
    ) -> super::application::PostingFuture<'_, Option<(String, i64)>> {
        let run_id = run_id.to_owned();
        let company = company_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(SQL_PAYSLIP_POSTING)
                .bind(&run_id)
                .bind(&company)
                .bind(expected_version)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            match row {
                Some(row) => Ok(Some((text(&row, "journal_id")?, integer(&row, "version")?))),
                None => Ok(None),
            }
        })
    }

    fn issuable_run(
        &mut self,
        run_id: &str,
        company_id: &str,
    ) -> super::application::PostingFuture<'_, Option<IssuableRun>> {
        let run_id = run_id.to_owned();
        let company = company_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(SQL_ISSUABLE_RUN)
                .bind(&run_id)
                .bind(&company)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            match row {
                Some(row) => Ok(Some(IssuableRun {
                    revision: integer(&row, "revision")?,
                    version: integer(&row, "version")?,
                    mode: text(&row, "mode")?,
                    period_start: text(&row, "period_start")?,
                    period_end: text(&row, "period_end")?,
                    pay_date: text(&row, "pay_date")?,
                    currency: text(&row, "currency")?,
                    input_digest: optional_text(&row, "input_digest")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn issuable_items(
        &mut self,
        company_id: &str,
        run_id: &str,
    ) -> super::application::PostingFuture<'_, Vec<IssuableItem>> {
        let company = company_id.to_owned();
        let run_id = run_id.to_owned();
        Box::pin(async move {
            let rows = sqlx::query(SQL_ISSUABLE_ITEMS)
                .bind(&company)
                .bind(&run_id)
                .fetch_all(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            let mut items = Vec::new();
            for row in &rows {
                items.push(IssuableItem {
                    id: text(row, "id")?,
                    engagement_id: text(row, "engagement_id")?,
                    person_id: text(row, "person_id")?,
                    recipient_user_id: optional_text(row, "recipient_user_id")?,
                    input_snapshot_json: text(row, "input_snapshot_json")?,
                    result_json: text(row, "result_json")?,
                    gross_minor: integer(row, "gross_minor")?,
                    deductions_minor: integer(row, "deductions_minor")?,
                    employer_cost_minor: integer(row, "employer_cost_minor")?,
                    net_minor: integer(row, "net_minor")?,
                });
            }
            Ok(items)
        })
    }

    fn company_name(
        &mut self,
        company_id: &str,
    ) -> super::application::PostingFuture<'_, Option<String>> {
        let company = company_id.to_owned();
        Box::pin(async move {
            let row = sqlx::query(SQL_COMPANY_NAME)
                .bind(&company)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(|_| unavailable())?;
            match row {
                Some(row) => Ok(Some(text(&row, "display_name")?)),
                None => Ok(None),
            }
        })
    }

    fn commit_payslips(
        &mut self,
        actor: &PostingActor,
        key: &str,
        input: &super::domain::IssueInput,
        run_id: &str,
        expected_version: i64,
        posting_version: i64,
        prepared: Vec<PreparedSlip>,
        now_ms: i64,
    ) -> super::application::PostingFuture<'_, super::domain::IssueResult> {
        let actor = actor.clone();
        let key = key.to_owned();
        let input = input.clone();
        let run_id = run_id.to_owned();
        Box::pin(async move {
            let guard_ok = |kind: &str| -> Result<String, BusinessError> {
                let guard = guard_statement(kind).ok_or_else(unavailable)?;
                Ok(renumber(guard.condition))
            };
            let source_sql = guard_ok("pp_guard_payslip_source_run")?;
            let source_ok: bool =
                sqlx::query_scalar(AssertSqlSafe(format!("SELECT {source_sql}").as_str()))
                    .bind(&run_id)
                    .bind(&actor.company_id)
                    .bind(expected_version)
                    .fetch_one(&mut *self.connection)
                    .await
                    .map_err(|_| unavailable())?;
            if !source_ok {
                return Err(payslip_changed_posting());
            }
            let issued_sql = guard_ok("pp_guard_payslips_not_issued")?;
            let not_issued: bool =
                sqlx::query_scalar(AssertSqlSafe(format!("SELECT {issued_sql}").as_str()))
                    .bind(&run_id)
                    .fetch_one(&mut *self.connection)
                    .await
                    .map_err(|_| unavailable())?;
            if !not_issued {
                return Err(payslip_changed_posting());
            }
            let item_sql = format!("SELECT {}", guard_ok("pp_guard_payslip_item_recipient")?);
            for slip in &prepared {
                let ok: bool = sqlx::query_scalar(AssertSqlSafe(item_sql.as_str()))
                    .bind(&slip.item_id)
                    .bind(&run_id)
                    .bind(&actor.company_id)
                    .bind(&slip.person_id)
                    .bind(slip.recipient_user_id.as_deref())
                    .bind(&slip.input_snapshot_json)
                    .bind(&slip.result_json)
                    .bind(slip.net_minor)
                    .fetch_one(&mut *self.connection)
                    .await
                    .map_err(|_| unavailable())?;
                if !ok {
                    return Err(payslip_changed_identity());
                }
            }
            for slip in &prepared {
                sqlx::query(SQL_PAYSLIP_INSERT)
                    .bind(&slip.id)
                    .bind(&actor.company_id)
                    .bind(&run_id)
                    .bind(slip.run_revision)
                    .bind(slip.run_version)
                    .bind(&slip.item_id)
                    .bind(&slip.engagement_id)
                    .bind(&slip.person_id)
                    .bind(slip.recipient_user_id.as_deref())
                    .bind(&slip.pay_date)
                    .bind(&slip.currency)
                    .bind(slip.gross_minor)
                    .bind(slip.deductions_minor)
                    .bind(slip.net_minor)
                    .bind(&slip.source_digest)
                    .bind(&slip.snapshot_json)
                    .bind(&slip.html)
                    .bind(&slip.checksum)
                    .bind(&actor.user_id)
                    .bind(&key)
                    .bind(now_ms)
                    .execute(&mut *self.connection)
                    .await
                    .map_err(|_| unavailable())?;
            }
            let result = super::domain::IssueResult {
                run_id: run_id.clone(),
                payslip_ids: prepared.iter().map(|slip| slip.id.clone()).collect(),
            };
            let hash = fingerprint(
                &actor,
                OP_ISSUE_PAYSLIPS,
                &run_id,
                &super::domain::issue_json(&input),
            );
            let result_json = serde_json::to_string(&result).map_err(|_| unavailable())?;
            insert_ledger(
                self.connection,
                &actor,
                &key,
                OP_ISSUE_PAYSLIPS,
                "hr_payroll_runs",
                "people-payroll-payslips-issue",
                &run_id,
                posting_version,
                &result_json,
                "issued",
                &hash,
                now_ms,
            )
            .await?;
            Ok(result)
        })
    }
}

#[cfg(test)]
mod execution_tests {
    use super::*;
    use crate::adapters::native_r3_payroll_posting_prerequisites::application::{
        ModulePort, PostingFuture, PostingPorts, PurchasePort,
    };
    use crate::adapters::native_r3_payroll_posting_prerequisites::domain::{
        IssueInput, OP_CHART, OP_ISSUE_PAYSLIPS, PostingActor, context_key, fingerprint,
        issue_json,
    };
    use crate::adapters::native_r3_payroll_posting_prerequisites::http::{PostingTarget, router};
    use erpx_platform_runtime_server::public::http_support::{Router, serve};
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, DatabasePool, MigrationTrack, PoolLimits, connect_pool, load_migrations,
        migrate_database,
    };
    use sqlx::{AssertSqlSafe, Connection, PgConnection, postgres::PgConnectOptions};
    use std::str::FromStr;
    use std::time::Duration;

    struct GrantPurchase;
    impl PurchasePort for GrantPurchase {
        fn check<'a>(
            &'a self,
            _actor: &'a PostingActor,
            _capability: &'a str,
            _purpose: &'a str,
        ) -> PostingFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
    }

    struct GrantModule;
    impl ModulePort for GrantModule {
        fn assert_enabled<'a>(
            &'a self,
            _actor: &'a PostingActor,
            _features: &'a [&'static str],
        ) -> PostingFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
    }

    fn header_actor() -> PostingActor {
        PostingActor {
            company_id: "co".to_owned(),
            holding_id: Some("hold-1".to_owned()),
            user_id: "user-1".to_owned(),
            assignment_id: "assign-1".to_owned(),
            role: "role-1".to_owned(),
            permissions: vec![
                "finance.write".to_owned(),
                "finance.read".to_owned(),
                "finance.approve".to_owned(),
                "payroll.read".to_owned(),
                "payroll.prepare".to_owned(),
            ],
            branch_id: None,
            department_id: None,
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        )
    }

    fn post(route: &str, key: &str, body: &str) -> String {
        format!(
            "POST {route} HTTP/1.1\r\nHost: acme.example\r\nConnection: close\r\norigin: https://acme.example\r\nidempotency-key: {key}\r\nx-erpx-context-company: co\r\nx-erpx-context-holding: hold-1\r\nx-erpx-context-user: user-1\r\nx-erpx-context-assignment: assign-1\r\nx-erpx-context-role: role-1\r\nx-erpx-context-permissions: finance.write,finance.read,finance.approve,payroll.read,payroll.prepare\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    async fn serve_router(router: Router) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (addr, server)
    }

    /// Real-Postgres execution proof for D2–D5+D7 (leased
    /// `erpx_dev_rust_*` database; skipped when the suite admin
    /// URL is not configured). D6 execution needs the full
    /// original-preparation receipt/event chain seeded; see the
    /// lane report waiver.
    #[tokio::test]
    async fn posting_prerequisites_execute_on_postgres() {
        let Ok(admin_url) = std::env::var("ERPX_TEST_ADMIN_URL") else {
            return;
        };
        let admin_options = PgConnectOptions::from_str(&admin_url).unwrap();
        let mut admin = PgConnection::connect_with(&admin_options).await.unwrap();
        let token = uuid::Uuid::new_v4().simple().to_string();
        let name = format!("erpx_dev_rust_{token}");
        sqlx::raw_sql(AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let db_name = name.clone();
        let result = tokio::spawn(async move {
            let config =
                DatabaseConfig::from_options(admin_options.database(&db_name)).unwrap();
            let pool = connect_pool(
                &config,
                PoolLimits {
                    max_connections: 4,
                    acquire_timeout: Duration::from_secs(5),
                },
            )
            .await
            .unwrap();
            let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../../migrations/postgres");
            let files = load_migrations(&root, MigrationTrack::HoldingWrite)
                .await
                .unwrap();
            migrate_database(&pool, MigrationTrack::HoldingWrite, &files)
                .await
                .unwrap();
            let mut connection = pool.raw().acquire().await.unwrap();
            sqlx::raw_sql(AssertSqlSafe(
                "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status,hierarchy_revision) VALUES('co','company','acme','Acme Co',NULL,'co',NULL,'active',1);\
                 INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('co','role-1','Payroll',true,1,'active');\
                 INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('co','role-1',1,'[\"payroll.read\",\"finance.approve\",\"payroll.prepare\"]','[]','[\"holding\"]','user-1',1);\
                 INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('assign-1','user-1','role-1','[\"people.payroll\",\"finance\"]','co',0,4102444800000,1,'holding');\
                 INSERT INTO hr_pay_groups(id,company_id,name,country_code,currency,frequency,timezone,status,created_by,created_at,updated_at) VALUES('grp-1','co','Monthly','TH','THB','monthly','UTC','active','user-1',1,1);\
                 INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES('person-1','user-1','co','Ada Example','TH','active',1,'user-1',1,1);\
                 INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,version,created_by,created_at,updated_at,pay_group_id) VALUES('eng-1','person-1','co','employee','salaried','active','2026-01-01','Developer','THB',1,'user-1',1,1,'grp-1');\
                 INSERT INTO hr_country_packs(id,country_code,version,status,rules_json,created_by,created_at,updated_at) VALUES('pack-th','TH','1','active','{}','user-1',1,1);\
                 INSERT INTO hr_payroll_runs(id,company_id,pay_group_id,country_pack_id,period_start,period_end,pay_date,currency,mode,status,revision,totals_json,input_digest,version,created_by,approved_by,posted_by,created_at,updated_at) VALUES('run-1','co','grp-1','pack-th','2026-01-01','2026-01-31','2026-01-31','THB','production','posted',1,'{}','digest-1',2,'user-1','user-1','user-1',1,1);\
                 INSERT INTO hr_payroll_items(id,run_id,engagement_id,worker_type,input_snapshot_json,result_json,gross_minor,deductions_minor,employer_cost_minor,net_minor,currency,status,created_at) VALUES('item-1','run-1','eng-1','employee','{\"payee\":{\"id\":\"person-1\",\"legal_name\":\"Ada Example\"},\"engagement\":{\"job_title\":\"Developer\"}}','{\"explanation\":{\"components\":[],\"regularHours\":160,\"overtimeHours\":0,\"overtimeMinor\":0}}',100000,10000,5000,90000,'THB','posted',1);\
                 INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES('chart-x','co','Seed chart','THB','user-1',1,1);\
                 INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES('period-x','co','Seed period','2026-02-01','2026-02-28',1);\
                 INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,source_id,status,created_by,created_at,updated_at) VALUES('journal-1','co','chart-x','period-x','JV-1','2026-01-31','THB','payroll','run-1','posted','user-1',1,1);\
                 INSERT INTO hr_payroll_postings(id,run_id,journal_id,created_at) VALUES('post-1','run-1','journal-1',1);",
            ))
            .execute(&mut *connection)
            .await
            .unwrap();
            drop(connection);

            let ports = PostingPorts {
                purchase: std::sync::Arc::new(GrantPurchase),
                module: std::sync::Arc::new(GrantModule),
            };
            let app = router(vec![(
                PostingTarget {
                    host: "acme.example".to_owned(),
                    holding_slug: "acme".to_owned(),
                    origin: "https://acme.example".to_owned(),
                },
                pool.clone(),
                ports,
            )])
            .unwrap();
            let (addr, server) = serve_router(app).await;
            let actor = header_actor();

            async fn fresh_key(pool: &DatabasePool, actor: &PostingActor) -> String {
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut store = PgPostingStore::new(&mut connection);
                let refs = store.references(actor).await.unwrap();
                context_key(actor, &refs, "grp-1")
            }

            // D2 chart create + replay.
            let key1 = fresh_key(&pool, &actor).await;
            let chart_body = format!(
                "{{\"payGroupId\":\"grp-1\",\"expectedVersion\":0,\"contextKey\":\"{key1}\",\"input\":{{\"name\":\"Main chart\",\"baseCurrency\":\"THB\"}}}}"
            );
            let (status, body) = http(
                addr,
                post(
                    "/api/v1/holdings/acme/people/payroll/posting-prerequisites/charts",
                    "chart-create-1",
                    &chart_body,
                ),
            )
            .await;
            assert_eq!(status, 201, "chart create: {body}");
            let chart_id = body["data"]["id"].as_str().unwrap().to_owned();
            assert_eq!(body["data"]["version"], 1);
            let (status, body) = http(
                addr,
                post(
                    "/api/v1/holdings/acme/people/payroll/posting-prerequisites/charts",
                    "chart-create-1",
                    &chart_body,
                ),
            )
            .await;
            assert_eq!(status, 201, "chart replay: {body}");
            assert_eq!(body["data"]["id"].as_str().unwrap(), chart_id);

            // D3 account create (chart-base currency fallback).
            let key2 = fresh_key(&pool, &actor).await;
            let account_body = format!(
                "{{\"payGroupId\":\"grp-1\",\"expectedVersion\":0,\"contextKey\":\"{key2}\",\"input\":{{\"chartId\":\"{chart_id}\",\"code\":\"5100\",\"name\":\"Salaries\",\"category\":\"expense\"}}}}"
            );
            let (status, body) = http(
                addr,
                post(
                    "/api/v1/holdings/acme/people/payroll/posting-prerequisites/accounts",
                    "account-create-1",
                    &account_body,
                ),
            )
            .await;
            assert_eq!(status, 201, "account create: {body}");
            assert_eq!(body["data"]["currency"], "THB");
            assert_eq!(body["data"]["isControl"], false);

            // D4 period create.
            let key3 = fresh_key(&pool, &actor).await;
            let period_body = format!(
                "{{\"payGroupId\":\"grp-1\",\"expectedVersion\":0,\"contextKey\":\"{key3}\",\"input\":{{\"name\":\"Jan 2026\",\"startDate\":\"2026-01-01\",\"endDate\":\"2026-01-31\"}}}}"
            );
            let (status, body) = http(
                addr,
                post(
                    "/api/v1/holdings/acme/people/payroll/posting-prerequisites/periods",
                    "period-create-1",
                    &period_body,
                ),
            )
            .await;
            assert_eq!(status, 201, "period create: {body}");
            assert_eq!(body["data"]["state"], "open");
            assert_eq!(body["data"]["version"], 0);

            // D5 manual rate confirm.
            let key4 = fresh_key(&pool, &actor).await;
            let rate_body = format!(
                "{{\"payGroupId\":\"grp-1\",\"expectedVersion\":0,\"contextKey\":\"{key4}\",\"input\":{{\"currency\":\"THB\",\"effectiveDate\":\"2026-01-01\",\"currencyPerUsd\":\"35.5\"}}}}"
            );
            let (status, body) = http(
                addr,
                post(
                    "/api/v1/holdings/acme/people/payroll/posting-prerequisites/rates",
                    "rate-confirm-1",
                    &rate_body,
                ),
            )
            .await;
            assert_eq!(status, 201, "rate confirm: {body}");
            assert_eq!(body["data"]["currency"], "THB");

            // D1 confirmation of the original chart receipt.
            let confirm_body = format!("{{\"kind\":\"chart\",\"request\":{chart_body}}}");
            let (status, body) = http(
                addr,
                post(
                    "/api/v1/holdings/acme/people/payroll/posting-prerequisites/confirmations",
                    "chart-create-1",
                    &confirm_body,
                ),
            )
            .await;
            assert_eq!(status, 200, "confirmation: {body}");
            assert_eq!(body["data"]["id"].as_str().unwrap(), chart_id);
            assert_eq!(body["data"]["status"], "active");
            assert_eq!(body["data"]["version"], 1);

            // Stale context fails closed on a fresh key.
            let stale = format!(
                "{{\"payGroupId\":\"grp-1\",\"expectedVersion\":0,\"contextKey\":\"{}\",\"input\":{{\"name\":\"Other chart\",\"baseCurrency\":\"THB\"}}}}",
                "0".repeat(64)
            );
            let (status, body) = http(
                addr,
                post(
                    "/api/v1/holdings/acme/people/payroll/posting-prerequisites/charts",
                    "chart-stale-1",
                    &stale,
                ),
            )
            .await;
            assert_eq!(status, 409, "stale context: {body}");
            assert_eq!(body["error"]["code"], "PAYROLL_POSTING_CONTEXT_CHANGED");

            // D7 posted-payslip issue + replay.
            let issue_body = "{\"expectedVersion\":2,\"reason\":\"issue posted payslips now\"}";
            let (status, body) = http(
                addr,
                post(
                    "/api/v1/holdings/acme/people/payroll/runs/run-1/issue-payslips",
                    "issue-key-1",
                    issue_body,
                ),
            )
            .await;
            assert_eq!(status, 201, "issue payslips: {body}");
            assert_eq!(body["data"]["payslipIds"][0], "payslip-run-1-item-1");
            let (status, body) = http(
                addr,
                post(
                    "/api/v1/holdings/acme/people/payroll/runs/run-1/issue-payslips",
                    "issue-key-1",
                    issue_body,
                ),
            )
            .await;
            assert_eq!(status, 201, "issue replay: {body}");
            assert_eq!(body["data"]["payslipIds"][0], "payslip-run-1-item-1");

            {
                let mut connection = pool.raw().acquire().await.unwrap();
                let mut store = PgPostingStore::new(&mut *connection);
                let input = IssueInput {
                    expected_version: 2,
                    reason: "issue posted payslips now".to_owned(),
                };
                let hash = fingerprint(&actor, OP_ISSUE_PAYSLIPS, "run-1", &issue_json(&input));
                let valid = store
                    .replay(&actor, "issue-key-1", OP_ISSUE_PAYSLIPS, "run-1", &hash)
                    .await
                    .unwrap();
                assert!(valid.is_some(), "valid replay: {valid:?}");
                let mut other_user = actor.clone();
                other_user.user_id = "user-2".to_owned();
                let cross_user = store
                    .replay(&other_user, "issue-key-1", OP_ISSUE_PAYSLIPS, "run-1", &hash)
                    .await;
                assert_eq!(cross_user.unwrap_err().code, "IDEMPOTENCY_CONFLICT");
                let mut other_company = actor.clone();
                other_company.company_id = "co-2".to_owned();
                let cross_company = store
                    .replay(&other_company, "issue-key-1", OP_ISSUE_PAYSLIPS, "run-1", &hash)
                    .await;
                assert_eq!(cross_company.unwrap_err().code, "IDEMPOTENCY_CONFLICT");
                let cross_operation = store
                    .replay(&actor, "issue-key-1", OP_CHART, "run-1", &hash)
                    .await;
                assert_eq!(
                    cross_operation.unwrap_err().code,
                    "IDEMPOTENCY_CONFLICT"
                );
                let cross_record = store
                    .replay(&actor, "issue-key-1", OP_ISSUE_PAYSLIPS, "run-2", &hash)
                    .await;
                assert_eq!(cross_record.unwrap_err().code, "IDEMPOTENCY_CONFLICT");
                let absent = store
                    .replay(&actor, "absent-key-1", OP_ISSUE_PAYSLIPS, "run-1", &hash)
                    .await
                    .unwrap();
                assert!(absent.is_none(), "absent replay: {absent:?}");
            }

            let mut connection = pool.raw().acquire().await.unwrap();
            let charts: i64 = sqlx::query_scalar("SELECT count(*) FROM finance_charts WHERE company_id='co' AND name='Main chart'")
                .fetch_one(&mut *connection)
                .await
                .unwrap();
            assert_eq!(charts, 1);
            let slips: i64 =
                sqlx::query_scalar("SELECT count(*) FROM hr_issued_payslips WHERE run_id='run-1'")
                    .fetch_one(&mut *connection)
                    .await
                    .unwrap();
            assert_eq!(slips, 1);
            let html: String =
                sqlx::query_scalar("SELECT export_html FROM hr_issued_payslips WHERE id='payslip-run-1-item-1'")
                    .fetch_one(&mut *connection)
                    .await
                    .unwrap();
            assert!(html.contains("Ada Example"), "payslip html: {html}");
            drop(connection);
            server.abort();
            pool.close().await;
        })
        .await;
        result.unwrap();
        sqlx::raw_sql(AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
            .execute(&mut admin)
            .await
            .unwrap();
    }
}
