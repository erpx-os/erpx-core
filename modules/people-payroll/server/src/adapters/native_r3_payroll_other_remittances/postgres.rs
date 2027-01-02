//! sqlx execution for the other-liability + statutory remittance
//! writes: source/state reads (people-payroll other source +
//! finance other-remittance read plans, `?` renumbered to `$n`;
//! date columns projected `::text` for the sqlx driver) and
//! one-transaction staged commits with retained-evidence proof
//! re-reads inside the unit, each closing with the workflow
//! ledger like the landed lifecycle slice.

use super::application::{
    CommitIgnore, CommitImport, CommitOther, CommitStatutory, RemitFuture, RemitReads, RemitUnit,
    StatBankTxRow, key_invalid,
};
use super::domain::{
    BankIgnoreResult, BankImportPublic, Bind, EvidenceRow, FinanceState, JournalPlan, MoneyPlan,
    OP_BANK_IGNORE, OP_BANK_IMPORT, OP_REMIT_OTHER, OP_REMIT_STATUTORY, PostedRunRow, References,
    RemitActor, RemitOtherInput, RemitOtherResult, RemitStatutoryResult, SourceImage, Stmt,
    bank_command_input_json, bank_ignore_input_json, changed_bank, changed_remit, js_stringify,
    num_field, references_unchanged, remit_other_input_json, remit_statutory_input_json,
    request_hash, retained_evidence, statutory_description, text_field, unavailable,
    valid_commit_key, valid_id,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::Row;

/// `people_payroll_rd_payroll_other_source`.
pub const SQL_OTHER_SOURCE: &str = "SELECT to_jsonb(r)::text run,p.journal_id,to_jsonb(p)::text posting,to_jsonb(c)::text receipt FROM hr_payroll_runs r JOIN hr_payroll_postings p ON p.run_id=r.id JOIN command_receipts c ON c.operation='people.payroll.post' AND c.record_id=r.id AND c.actor_id=r.posted_by AND c.authority_json::jsonb->>'companyId'=r.company_id AND c.result_json::jsonb->>'id'=r.id AND c.result_json::jsonb->>'status'='posted' AND c.result_json::jsonb->>'journalId'=p.journal_id WHERE r.id=$1 AND r.company_id=$2 AND r.status='posted'";
/// `people_payroll_rd_payroll_other_items`.
pub const SQL_OTHER_ITEMS: &str = "SELECT to_jsonb(t)::text image FROM hr_time_entries t WHERE t.engagement_id IN (SELECT e.id FROM hr_engagements e WHERE e.company_id=$1 AND EXISTS(SELECT 1 FROM hr_payroll_items i WHERE i.run_id=$2 AND i.engagement_id=e.id)) ORDER BY t.id";
/// `people_payroll_rd_payroll_other_schema_available`.
pub const SQL_SCHEMA: &str = "SELECT 1 FROM erpx_migration_receipts() WHERE name='1066_payroll_other_liability_remittances.sql'";
/// `finance_rd_payroll_other_journal_image`.
pub const SQL_JOURNAL_IMAGE: &str = "SELECT to_jsonb(j)::text image FROM finance_journals j WHERE j.id=$1 AND j.company_id=$2 AND j.status='posted' AND j.source_type='payroll' AND j.source_id=$3 AND j.currency=$4";
/// `finance_rd_payroll_journal_line_image`.
pub const SQL_LINES: &str = "SELECT to_jsonb(l)::text image FROM finance_journal_lines l WHERE l.journal_id=$1 ORDER BY l.ordinal,l.id";
/// `finance_rd_payroll_other_charts`.
pub const SQL_CHARTS: &str =
    "SELECT to_jsonb(c)::text image FROM finance_charts c WHERE c.id=$1 AND c.company_id=$2";
/// `finance_rd_payroll_other_accounts`.
pub const SQL_ACCOUNTS: &str = "SELECT to_jsonb(a)::text image FROM finance_accounts a WHERE a.chart_id=$1 AND a.company_id=$2 ORDER BY a.id";
/// `finance_rd_payroll_other_periods`.
pub const SQL_PERIODS_ALL: &str =
    "SELECT to_jsonb(p)::text image FROM finance_periods p WHERE p.company_id=$1 ORDER BY p.id";
/// `finance_rd_payroll_other_money`.
pub const SQL_MONEY_SETTINGS: &str =
    "SELECT to_jsonb(m)::text image FROM company_money_settings m WHERE m.company_id=$1";
/// `finance_rd_payroll_other_scales`.
pub const SQL_SCALES: &str = "SELECT to_jsonb(m)::text image FROM company_currency_scales m WHERE m.company_id=$1 ORDER BY m.currency";
/// `finance_rd_payroll_other_rates`.
pub const SQL_RATES: &str =
    "SELECT to_jsonb(r)::text image FROM company_fx_rates r WHERE r.company_id=$1 ORDER BY r.id";
/// `finance_rd_payroll_other_rules`.
pub const SQL_RULES: &str =
    "SELECT to_jsonb(r)::text image FROM finance_book_rules r WHERE r.company_id=$1 ORDER BY r.id";
/// `finance_rd_payroll_other_mappings`.
pub const SQL_MAPPINGS: &str = "SELECT to_jsonb(m)::text image FROM finance_book_account_mappings m JOIN finance_book_rules r ON r.id=m.rule_id WHERE r.company_id=$1 ORDER BY m.rule_id,m.primary_account_id";
/// `finance_rd_payroll_other_remittances`.
pub const SQL_REMITTANCES: &str = "SELECT to_jsonb(r)::text image FROM (SELECT * FROM hr_payroll_statutory_remittances) r WHERE r.company_id=$1 AND r.run_id=$2 ORDER BY r.id";
/// `finance_rd_payroll_other_bank_evidence` (text-cast settled
/// columns for the sqlx driver).
pub const SQL_EVIDENCE: &str = "SELECT c.command_id,c.actor_id,c.request_hash,c.result_json::text result_json,c.authority_json::text authority_json,to_jsonb(s)::text statement,to_jsonb(t)::text movement,(SELECT jsonb_agg(to_jsonb(ignored) ORDER BY ignored.command_id)::text FROM command_receipts ignored WHERE ignored.operation='payroll.liability.bank-evidence.ignore' AND ignored.record_id=t.id AND ignored.authority_json::jsonb->>'companyId'=s.company_id) ignored_receipts FROM command_receipts c JOIN finance_bank_statements s ON s.id=c.record_id AND s.company_id=$1 JOIN finance_bank_transactions t ON t.statement_id=s.id AND t.company_id=s.company_id WHERE c.operation='finance.bank.import' AND c.authority_json::jsonb->>'companyId'=s.company_id AND c.result_json::jsonb->'__payrollOtherLiabilityBankEvidence'->>'runId'=$2 ORDER BY c.command_id,t.id";
/// `finance_rd_payroll_other_journal`.
pub const SQL_JOURNAL: &str =
    "SELECT to_jsonb(j)::text image FROM finance_journals j WHERE j.id=$1 AND j.company_id=$2";
/// `finance_rd_payroll_other_money_image`.
pub const SQL_MONEY_IMAGE: &str = "SELECT (to_jsonb(m)||jsonb_build_object('amount_units',m.amount_units::text,'usd_units',m.usd_units::text))::text image FROM money_transaction_snapshots m WHERE m.company_id=$1 AND m.source_type='payroll_other_remittance' AND m.source_id=$2 AND m.amount_kind='paid'";
/// `finance_rd_payroll_remittance_posted_run` (flattened joins,
/// `period_end` cast to text).
pub const SQL_POSTED_RUN: &str = "SELECT r.id,r.version,r.currency,r.period_end::text period_end,j.chart_id,p.journal_id FROM hr_payroll_runs r JOIN hr_payroll_postings p ON p.run_id=r.id JOIN finance_journals j ON j.id=p.journal_id AND j.status='posted' WHERE r.id=$1 AND r.company_id=$2 AND r.status='posted'";
/// `finance_rd_payroll_remittance_credits`.
pub const SQL_CREDITS: &str = "SELECT account_id,SUM(credit_minor-debit_minor) AS amount_minor FROM finance_journal_lines WHERE journal_id=$1 AND description=$2 GROUP BY account_id";
/// `people_payroll_rd_statutory_remitted`.
pub const SQL_REMITTED: &str = "SELECT COALESCE(SUM(amount_minor),0)::bigint amount_minor FROM hr_payroll_statutory_remittances WHERE run_id=$1 AND kind=$2";
/// `finance_rd_payroll_remittance_bank_transaction` (`::text` date).
pub const SQL_BANK_TX: &str = "SELECT t.id,t.version,t.transaction_date::text transaction_date,t.external_id,t.amount_minor,t.currency,t.match_status,s.bank_account FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id WHERE t.id=$1 AND t.company_id=$2";
/// `finance_rd_payroll_remittance_bank_account`.
pub const SQL_BANK_ACCOUNT: &str = "SELECT id FROM finance_accounts WHERE id=$1 AND company_id=$2 AND chart_id=$3 AND category='asset' AND currency=$4 AND status='active'";
/// `finance_rd_open_period_ids`.
pub const SQL_OPEN_PERIODS: &str = "SELECT id FROM finance_periods WHERE company_id=$1 AND state='open' AND start_date<=$2 AND end_date>=$3";
/// Workflow replay read.
pub const SQL_REPLAY: &str = "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1 AND operation=$2 AND actor_id=$3 AND record_id=$4 AND authority_json::jsonb->>'companyId'=$5 AND authority_json::jsonb->>'assignmentId'=$6 AND authority_json::jsonb->>'userId'=$7";
const SQL_REPLAY_POOL: &str = "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1 AND operation=$2 AND ($3::text IS NULL OR record_id=$3)";
const SQL_REPLAY_EXISTS: &str = "SELECT 1 FROM command_receipts WHERE command_id=$1";
/// Run advisory lock (retained native lock effect shape).
pub const SQL_LOCK: &str = "SELECT pg_advisory_xact_lock(hashtextextended($1,0))";
/// Guard `finance_guard_payroll_other_bank_statement_version`.
pub const GUARD_BANK_STMT: &str = "EXISTS(SELECT 1 FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id WHERE t.id=$1 AND t.company_id=$2 AND t.version=$3 AND t.match_status IN ('unmatched','proposed') AND s.bank_account=$4 AND t.currency=$5 AND t.amount_minor=$6 AND t.external_id=$7)";
/// Guard `pp_guard_payroll_run_posted`.
pub const GUARD_RUN_POSTED: &str = "EXISTS(SELECT 1 FROM hr_payroll_runs WHERE id=$1 AND company_id=$2 AND status='posted' AND version=$3)";
/// Guard `finance_guard_payroll_remittance_liability`.
pub const GUARD_LIABILITY: &str = "(SELECT COALESCE(SUM(credit_minor-debit_minor),0) FROM finance_journal_lines WHERE journal_id=$1 AND description=$2) >= $3 + (SELECT COALESCE(SUM(amount_minor),0) FROM (SELECT \"id\",\"company_id\",\"run_id\",\"kind\",\"amount_minor\",\"liability_account_id\",\"bank_account_id\",\"bank_transaction_id\",\"journal_id\",\"bank_reference\",\"recorded_by\",\"recorded_at\" FROM hr_payroll_statutory_remittances) hr_payroll_statutory_remittances WHERE run_id=$4 AND kind=$5)";
/// Guard `finance_guard_payroll_remittance_bank_match`.
pub const GUARD_BANK_MATCH: &str = "EXISTS(SELECT 1 FROM finance_bank_transactions t JOIN finance_bank_statements s ON s.id=t.statement_id WHERE t.id=$1 AND t.company_id=$2 AND t.version=$3 AND t.match_status IN ('unmatched','proposed') AND t.amount_minor=$4 AND t.currency=$5 AND t.external_id=$6 AND t.transaction_date>=$7 AND s.bank_account=$8)";
/// `pp_payroll_other_remittance_stmt_1` remittance insert.
pub const SQL_REMIT_INSERT: &str = "INSERT INTO hr_payroll_statutory_remittances(id,company_id,run_id,kind,amount_minor,liability_account_id,bank_account_id,bank_transaction_id,journal_id,bank_reference,recorded_by,recorded_at,reason) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13)";
/// Statutory remittance insert (native `people_statutory_remittance` binds).
pub const SQL_STATUTORY_INSERT: &str = "INSERT INTO hr_payroll_statutory_remittances(id,company_id,run_id,kind,amount_minor,account_id,bank_account_id,bank_transaction_id,journal_id,bank_reference,remitted_by,remitted_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)";
/// `finance_payroll_other_match` update.
pub const SQL_MATCH_OTHER: &str = "UPDATE finance_bank_transactions SET match_status='matched',matched_type='payroll_remittance',matched_id=$1,version=version+1 WHERE id=$2 AND company_id=$3 AND version=$4";
/// `finance_payroll_remittance_match` update.
pub const SQL_MATCH_STATUTORY: &str = "UPDATE finance_bank_transactions SET match_status='matched',matched_type='payroll_remittance',matched_id=$1,version=version+1 WHERE id=$2 AND version=$3";
/// `finance_bank_ignore` update.
pub const SQL_IGNORE: &str = "UPDATE finance_bank_transactions SET match_status='ignored',matched_type=NULL,matched_id=NULL,version=version+1 WHERE id=$1 AND company_id=$2 AND version=$3 AND match_status IN ('unmatched','proposed')";

pub const ALL_STATEMENTS: [&str; 27] = [
    SQL_OTHER_SOURCE,
    SQL_OTHER_ITEMS,
    SQL_SCHEMA,
    SQL_JOURNAL_IMAGE,
    SQL_LINES,
    SQL_CHARTS,
    SQL_ACCOUNTS,
    SQL_PERIODS_ALL,
    SQL_MONEY_SETTINGS,
    SQL_SCALES,
    SQL_RATES,
    SQL_RULES,
    SQL_MAPPINGS,
    SQL_REMITTANCES,
    SQL_EVIDENCE,
    SQL_JOURNAL,
    SQL_MONEY_IMAGE,
    SQL_POSTED_RUN,
    SQL_CREDITS,
    SQL_REMITTED,
    SQL_BANK_TX,
    SQL_BANK_ACCOUNT,
    SQL_OPEN_PERIODS,
    SQL_REPLAY,
    SQL_LOCK,
    GUARD_BANK_STMT,
    GUARD_RUN_POSTED,
];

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

fn parse_json(raw: &str) -> Result<Value, BusinessError> {
    serde_json::from_str(raw).map_err(|_| unavailable())
}

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}

fn conflict() -> BusinessError {
    err(
        FailureKind::Conflict,
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn prior_result<T: serde::de::DeserializeOwned>(
    stored_hash: &str,
    raw: Option<String>,
    expected: &str,
) -> Result<T, BusinessError> {
    if stored_hash != expected {
        return Err(conflict());
    }
    let text = raw.ok_or_else(unavailable)?;
    serde_json::from_str(&text).map_err(|_| unavailable())
}

/// One Pg store implementing the remittance reads and units.
pub struct PgOtherRemittances {
    pool: DatabasePool,
}

impl PgOtherRemittances {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    fn unit(&self) -> PgUnitOfWork {
        PgUnitOfWork::new(self.pool.clone())
    }
}

async fn images(
    connection: &mut sqlx::PgConnection,
    sql: &str,
    binds: &[&str],
) -> Result<Vec<Value>, BusinessError> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        query = query.bind(*bind);
    }
    let rows = query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        out.push(parse_json(&text(row, "image")?)?);
    }
    Ok(out)
}

/// Retained `payrollOtherFinanceState` on one connection.
async fn read_state_conn(
    connection: &mut sqlx::PgConnection,
    company_id: &str,
    source: &SourceImage,
) -> Result<Option<FinanceState>, BusinessError> {
    let header_row = sqlx::query(sqlx::AssertSqlSafe(SQL_JOURNAL_IMAGE))
        .bind(&source.journal_id)
        .bind(company_id)
        .bind(source.run_id())
        .bind(source.run_currency())
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let Some(header_row) = header_row else {
        return Ok(None);
    };
    let header = parse_json(&text(&header_row, "image")?)?;
    let chart_id = text_field(&header, "chart_id");
    let lines = images(connection, SQL_LINES, &[&source.journal_id]).await?;
    let charts = images(connection, SQL_CHARTS, &[&chart_id, company_id]).await?;
    let accounts = images(connection, SQL_ACCOUNTS, &[&chart_id, company_id]).await?;
    let periods = images(connection, SQL_PERIODS_ALL, &[company_id]).await?;
    let money = images(connection, SQL_MONEY_SETTINGS, &[company_id]).await?;
    let scales = images(connection, SQL_SCALES, &[company_id]).await?;
    let rates = images(connection, SQL_RATES, &[company_id]).await?;
    let rules = images(connection, SQL_RULES, &[company_id]).await?;
    let mappings = images(connection, SQL_MAPPINGS, &[company_id]).await?;
    let remittances = images(connection, SQL_REMITTANCES, &[company_id, &source.run_id()]).await?;
    let evidence_rows = sqlx::query(sqlx::AssertSqlSafe(SQL_EVIDENCE))
        .bind(company_id)
        .bind(source.run_id())
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    let mut evidence = Vec::with_capacity(evidence_rows.len());
    for row in &evidence_rows {
        evidence.push(EvidenceRow {
            command_id: text(row, "command_id")?,
            actor_id: text(row, "actor_id")?,
            request_hash: text(row, "request_hash")?,
            result_json: text(row, "result_json")?,
            authority_json: text(row, "authority_json")?,
            statement: text(row, "statement")?,
            movement: text(row, "movement")?,
            ignored_receipts: optional_text(row, "ignored_receipts")?,
        });
    }
    Ok(Some(FinanceState {
        header,
        lines,
        references: References {
            charts,
            accounts,
            periods,
            money,
            scales,
            rates,
            rules,
            mappings,
        },
        remittances,
        evidence,
    }))
}

impl RemitReads for PgOtherRemittances {
    fn other_source<'a>(
        &'a self,
        company_id: &'a str,
        run_id: &'a str,
    ) -> RemitFuture<'a, Option<SourceImage>> {
        let (company_id, run_id) = (company_id.to_owned(), run_id.to_owned());
        Box::pin(async move {
            if !valid_id(&run_id) {
                return Ok(None);
            }
            let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_OTHER_SOURCE))
                .bind(&run_id)
                .bind(&company_id)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            let Some(row) = row else { return Ok(None) };
            let run_raw = text(&row, "run")?;
            let journal_id = text(&row, "journal_id")?;
            let posting = text(&row, "posting")?;
            let receipt = text(&row, "receipt")?;
            let run: Value = parse_json(&run_raw)?;
            // Items keep their raw `image` texts (retained
            // `{image}` rows) so the source image matches.
            let item_rows = sqlx::query(sqlx::AssertSqlSafe(SQL_OTHER_ITEMS))
                .bind(&company_id)
                .bind(&run_id)
                .fetch_all(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            let mut item_images: Vec<Value> = Vec::with_capacity(item_rows.len());
            for item in &item_rows {
                item_images.push(serde_json::json!({"image": text(item, "image")?}));
            }
            let row_obj = serde_json::json!({
                "run": run,
                "journal_id": journal_id,
                "posting": posting,
                "receipt": receipt,
            });
            let image = js_stringify(&serde_json::json!([row_obj, item_images]));
            let receipt_value: Value = parse_json(&receipt)?;
            let posting_command_id = text_field(&receipt_value, "command_id");
            let identity = super::domain::sha256_hex(&js_stringify(&serde_json::json!([
                company_id, run_id, journal_id, posting, receipt,
            ])));
            Ok(Some(SourceImage {
                run: row_obj.get("run").cloned().unwrap_or(Value::Null),
                journal_id,
                posting_command_id,
                image,
                identity,
            }))
        })
    }

    fn schema_available<'a>(&'a self) -> RemitFuture<'a, bool> {
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_SCHEMA))
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn finance_state<'a>(
        &'a self,
        company_id: &'a str,
        source: &'a SourceImage,
    ) -> RemitFuture<'a, Option<FinanceState>> {
        let (company_id, source) = (company_id.to_owned(), source.clone());
        Box::pin(async move {
            let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
            read_state_conn(&mut connection, &company_id, &source).await
        })
    }

    fn journal_image<'a>(
        &'a self,
        company_id: &'a str,
        journal_id: &'a str,
    ) -> RemitFuture<'a, Option<Value>> {
        let (company_id, journal_id) = (company_id.to_owned(), journal_id.to_owned());
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_JOURNAL))
                .bind(&journal_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(parse_json(&text(row, "image")?)?)),
                None => Ok(None),
            }
        })
    }

    fn money_image<'a>(
        &'a self,
        company_id: &'a str,
        remittance_id: &'a str,
    ) -> RemitFuture<'a, Option<Value>> {
        let (company_id, remittance_id) = (company_id.to_owned(), remittance_id.to_owned());
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_MONEY_IMAGE))
                .bind(&company_id)
                .bind(&remittance_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(parse_json(&text(row, "image")?)?)),
                None => Ok(None),
            }
        })
    }

    fn posted_run<'a>(
        &'a self,
        company_id: &'a str,
        run_id: &'a str,
    ) -> RemitFuture<'a, Option<PostedRunRow>> {
        let (company_id, run_id) = (company_id.to_owned(), run_id.to_owned());
        Box::pin(async move {
            if !valid_id(&run_id) {
                return Ok(None);
            }
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_POSTED_RUN))
                .bind(&run_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(PostedRunRow {
                    id: text(row, "id")?,
                    version: integer(row, "version")?,
                    currency: text(row, "currency")?,
                    period_end: text(row, "period_end")?,
                    chart_id: text(row, "chart_id")?,
                    journal_id: text(row, "journal_id")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn statutory_credits<'a>(
        &'a self,
        journal_id: &'a str,
        description: &'a str,
    ) -> RemitFuture<'a, Vec<(String, i64)>> {
        let (journal_id, description) = (journal_id.to_owned(), description.to_owned());
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_CREDITS))
                .bind(&journal_id)
                .bind(&description)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push((text(row, "account_id")?, integer(row, "amount_minor")?));
            }
            Ok(out)
        })
    }

    fn statutory_remitted<'a>(&'a self, run_id: &'a str, kind: &'a str) -> RemitFuture<'a, i64> {
        let (run_id, kind) = (run_id.to_owned(), kind.to_owned());
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_REMITTED))
                .bind(&run_id)
                .bind(&kind)
                .fetch_one(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            integer(&row, "amount_minor")
        })
    }

    fn remit_bank_tx<'a>(
        &'a self,
        company_id: &'a str,
        transaction_id: &'a str,
    ) -> RemitFuture<'a, Option<StatBankTxRow>> {
        let (company_id, transaction_id) = (company_id.to_owned(), transaction_id.to_owned());
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_BANK_TX))
                .bind(&transaction_id)
                .bind(&company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            match &row {
                Some(row) => Ok(Some(StatBankTxRow {
                    id: text(row, "id")?,
                    version: integer(row, "version")?,
                    amount_minor: integer(row, "amount_minor")?,
                    currency: text(row, "currency")?,
                    match_status: text(row, "match_status")?,
                    transaction_date: text(row, "transaction_date")?,
                    external_id: text(row, "external_id")?,
                    bank_account: text(row, "bank_account")?,
                })),
                None => Ok(None),
            }
        })
    }

    fn remit_bank_account<'a>(
        &'a self,
        company_id: &'a str,
        bank_account_id: &'a str,
        chart_id: &'a str,
        currency: &'a str,
    ) -> RemitFuture<'a, bool> {
        let (company_id, bank_account_id, chart_id, currency) = (
            company_id.to_owned(),
            bank_account_id.to_owned(),
            chart_id.to_owned(),
            currency.to_owned(),
        );
        Box::pin(async move {
            let row = sqlx::query(sqlx::AssertSqlSafe(SQL_BANK_ACCOUNT))
                .bind(&bank_account_id)
                .bind(&company_id)
                .bind(&chart_id)
                .bind(&currency)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.is_some())
        })
    }

    fn remit_periods<'a>(
        &'a self,
        company_id: &'a str,
        transaction_date: &'a str,
    ) -> RemitFuture<'a, Vec<String>> {
        let (company_id, transaction_date) = (company_id.to_owned(), transaction_date.to_owned());
        Box::pin(async move {
            let rows = sqlx::query(sqlx::AssertSqlSafe(SQL_OPEN_PERIODS))
                .bind(&company_id)
                .bind(&transaction_date)
                .bind(&transaction_date)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let mut out = Vec::with_capacity(rows.len());
            for row in &rows {
                out.push(text(row, "id")?);
            }
            Ok(out)
        })
    }
}

type TxError = PgTransactionError<BusinessError>;

fn biz(error: BusinessError) -> TxError {
    PgTransactionError::Business(error)
}

fn map_tx(error: TxError) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn key_gate(key: &str) -> Result<(), BusinessError> {
    if !valid_commit_key(key) {
        return Err(key_invalid());
    }
    Ok(())
}

async fn replay_in_tx<T: serde::de::DeserializeOwned>(
    connection: &mut sqlx::PgConnection,
    actor: &RemitActor,
    operation: &str,
    record_id: &str,
    key: &str,
    hash: &str,
) -> Result<Option<T>, TxError> {
    let prior = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY))
        .bind(key)
        .bind(operation)
        .bind(&actor.user_id)
        .bind(record_id)
        .bind(&actor.company_id)
        .bind(&actor.assignment_id)
        .bind(&actor.user_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    match &prior {
        Some(row) => {
            let stored: String = row
                .try_get("request_hash")
                .map_err(|_| biz(unavailable()))?;
            let raw: Option<String> = row.try_get("result_json").map_err(|_| biz(unavailable()))?;
            Ok(Some(prior_result(&stored, raw, hash).map_err(biz)?))
        }
        None => {
            let recalled: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(SQL_REPLAY_EXISTS))
                .bind(key)
                .fetch_optional(&mut *connection)
                .await
                .map_err(|_| biz(unavailable()))?;
            if recalled.is_some() {
                return Err(biz(conflict()));
            }
            Ok(None)
        }
    }
}

async fn replay_pool<T: serde::de::DeserializeOwned>(
    pool: &DatabasePool,
    key: &str,
    hash: &str,
    operation: &str,
    record_id: Option<&str>,
) -> Result<Option<T>, BusinessError> {
    let row = sqlx::query(sqlx::AssertSqlSafe(SQL_REPLAY_POOL))
        .bind(key)
        .bind(operation)
        .bind(record_id)
        .fetch_optional(pool.raw())
        .await
        .map_err(|_| unavailable())?;
    match &row {
        Some(row) => {
            let stored: String = row.try_get("request_hash").map_err(|_| unavailable())?;
            let raw: Option<String> = row.try_get("result_json").map_err(|_| unavailable())?;
            Ok(Some(prior_result(&stored, raw, hash)?))
        }
        None => {
            let recalled: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(SQL_REPLAY_EXISTS))
                .bind(key)
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            if recalled.is_some() {
                return Err(conflict());
            }
            Ok(None)
        }
    }
}

async fn exec_stmt(connection: &mut sqlx::PgConnection, stmt: &Stmt) -> Result<(), TxError> {
    let mut query = sqlx::query(sqlx::AssertSqlSafe(stmt.sql.as_str()));
    for bind in &stmt.binds {
        query = match bind {
            Bind::Text(value) => query.bind(value),
            Bind::OptText(value) => query.bind(value),
            Bind::I64(value) => query.bind(value),
            Bind::F64(value) => query.bind(value),
            Bind::Bool(value) => query.bind(value),
            Bind::Null => query.bind(Option::<String>::None),
        };
    }
    query
        .execute(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    Ok(())
}

fn guard_fail(message: &'static str) -> TxError {
    biz(err(
        FailureKind::Conflict,
        "PAYROLL_REMITTANCE_SOURCE_CHANGED",
        message,
    ))
}

fn evidence_without(state: &FinanceState, key: &str) -> String {
    let filtered: Vec<Value> = state
        .evidence_value()
        .as_array()
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|row| text_field(row, "command_id") != key)
        .collect();
    js_stringify(&Value::Array(filtered))
}

fn remittances_without(state: &FinanceState, id: &str) -> String {
    let filtered: Vec<Value> = state
        .remittances
        .iter()
        .filter(|row| text_field(row, "id") != id)
        .cloned()
        .collect();
    js_stringify(&Value::Array(filtered))
}

impl RemitUnit for PgOtherRemittances {
    fn replay_remit_other<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> RemitFuture<'a, Option<RemitOtherResult>> {
        let (key, hash) = (key.to_owned(), hash.to_owned());
        Box::pin(async move {
            replay_pool(
                &self.pool,
                &key,
                &hash,
                OP_REMIT_OTHER,
                None,
            )
            .await
        })
    }

    fn replay_bank_import<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> RemitFuture<'a, Option<Value>> {
        let (key, hash) = (key.to_owned(), hash.to_owned());
        Box::pin(async move {
            replay_pool(&self.pool, &key, &hash, OP_BANK_IMPORT, None).await
        })
    }

    fn replay_bank_ignore<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> RemitFuture<'a, Option<Value>> {
        let (key, hash) = (key.to_owned(), hash.to_owned());
        Box::pin(async move {
            replay_pool(&self.pool, &key, &hash, OP_BANK_IGNORE, None).await
        })
    }

    fn replay_remit_statutory<'a>(
        &'a self,
        key: &'a str,
        hash: &str,
    ) -> RemitFuture<'a, Option<RemitStatutoryResult>> {
        let (key, hash) = (key.to_owned(), hash.to_owned());
        Box::pin(async move {
            replay_pool(
                &self.pool,
                &key,
                &hash,
                OP_REMIT_STATUTORY,
                Some(&format!("payroll-remit-{key}")),
            )
            .await
        })
    }

    fn commit_remit_other<'a>(
        &'a self,
        req: &'a CommitOther<'a>,
    ) -> RemitFuture<'a, RemitOtherResult> {
        let CommitOther {
            actor,
            input,
            source,
            before,
            journal,
            money,
            key,
            now_ms,
        } = *req;
        let actor = actor.clone();
        let input = input.clone();
        let source = source.clone();
        let before = before.clone();
        let journal = journal.clone();
        let money = money.clone();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let run_id = source.run_id();
            let hash = request_hash(
                &actor,
                OP_REMIT_OTHER,
                &run_id,
                &remit_other_input_json(&input),
            );
            let remittance_id = format!("payroll-remit-{key}");
            let remaining = {
                let balances = super::domain::liability_balances(&before)?;
                balances
                    .iter()
                    .find(|row| {
                        row.kind == input.kind && row.account_id == input.liability_account_id
                    })
                    .map(|row| row.outstanding_minor - input.amount_minor)
                    .ok_or_else(changed_remit)?
            };
            let result = RemitOtherResult {
                id: remittance_id.clone(),
                run_id: run_id.clone(),
                kind: input.kind.clone(),
                liability_account_id: input.liability_account_id.clone(),
                amount_minor: input.amount_minor,
                journal_id: journal.journal_id.clone(),
                remaining_minor: remaining,
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let source = source.clone();
                let before = before.clone();
                let journal = journal.clone();
                let money = money.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    let run_id = source.run_id();
                    if let Some(prior) = replay_in_tx::<RemitOtherResult>(
                        &mut *connection,
                        &actor,
                        OP_REMIT_OTHER,
                        &run_id,
                        &key,
                        &hash,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    let lock_key = format!(
                        "payroll-other-remittance:{}:{}",
                        source.run_id(),
                        actor.company_id
                    );
                    let _: () = sqlx::query_scalar(sqlx::AssertSqlSafe(SQL_LOCK))
                        .bind(lock_key)
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_BANK_STMT})"
                    )))
                    .bind(&input.bank_transaction_id)
                    .bind(&actor.company_id)
                    .bind(input.bank_version)
                    .bind(&input.bank_account_id)
                    .bind(source.run_currency())
                    .bind(-input.amount_minor)
                    .bind(&input.bank_reference)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(biz(err(
                            FailureKind::InvalidInput,
                            "BANK_EVIDENCE_MISMATCH",
                            "Use the exact retained Payroll-source bank debit, account, currency, date, reference and version.",
                        )));
                    }
                    for stmt in &journal.steps {
                        exec_stmt(&mut *connection, stmt).await?;
                    }
                    exec_stmt(&mut *connection, &money.stmt).await?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_MATCH_OTHER))
                        .bind(&result.id)
                        .bind(&input.bank_transaction_id)
                        .bind(&actor.company_id)
                        .bind(input.bank_version)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_REMIT_INSERT))
                        .bind(&result.id)
                        .bind(&actor.company_id)
                        .bind(source.run_id())
                        .bind(&input.kind)
                        .bind(input.amount_minor)
                        .bind(&input.liability_account_id)
                        .bind(&input.bank_account_id)
                        .bind(&input.bank_transaction_id)
                        .bind(&journal.journal_id)
                        .bind(&input.bank_reference)
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .bind(&input.reason)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let run_id = source.run_id();
                    insert_ledger(
                        &mut *connection,
                        LedgerInsert {
                            actor: &actor,
                            key: &key,
                            operation: OP_REMIT_OTHER,
                            record_type: "hr_payroll_other_remittances",
                            audit_stem: "people-payroll-remittance",
                            record_id: &run_id,
                            version: 1,
                            result: &result,
                            state: &result.kind.clone(),
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    retain_remit_in_tx(
                        &mut *connection,
                        &actor,
                        &input,
                        &source,
                        &before,
                        &journal,
                        &money,
                        &result,
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn commit_bank_import<'a>(
        &'a self,
        req: &'a CommitImport<'a>,
    ) -> RemitFuture<'a, BankImportPublic> {
        let CommitImport {
            actor,
            input,
            source,
            before,
            plan,
            stored_result: stored,
            key,
            now_ms,
        } = *req;
        let actor = actor.clone();
        let input = input.clone();
        let source = source.clone();
        let before = before.clone();
        let plan = plan.clone();
        let stored = stored.clone();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let run_id = source.run_id();
            let command_json = bank_command_input_json(&input, &run_id, &source.identity);
            let hash = request_hash(
                &actor,
                OP_BANK_IMPORT,
                &format!("statement-{key}"),
                &command_json,
            );
            let public = BankImportPublic {
                id: plan.statement_id.clone(),
                status: "imported".to_owned(),
                imported: 1,
                payroll_run_id: run_id.clone(),
                kind: input.kind.clone(),
                liability_account_id: input.liability_account_id.clone(),
                bank_transaction_id: format!("bankrow-{key}-0"),
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let source = source.clone();
                let before = before.clone();
                let plan = plan.clone();
                let stored = stored.clone();
                let key = key.clone();
                let hash = hash.clone();
                let public = public.clone();
                Box::pin(async move {
                    if let Some(prior) = replay_in_tx::<Value>(
                        &mut *connection,
                        &actor,
                        OP_BANK_IMPORT,
                        &plan.statement_id,
                        &key,
                        &hash,
                    )
                    .await?
                    {
                        let _ = prior;
                        return Err(biz(changed_bank()));
                    }
                    for stmt in &plan.steps {
                        exec_stmt(&mut *connection, stmt).await?;
                    }
                    insert_ledger(
                        &mut *connection,
                        LedgerInsert {
                            actor: &actor,
                            key: &key,
                            operation: OP_BANK_IMPORT,
                            record_type: "finance_bank_statements",
                            audit_stem: "people-payroll-bank-evidence",
                            record_id: &plan.statement_id,
                            version: 1,
                            result: &stored,
                            state: "imported",
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    let after = read_state_conn(&mut *connection, &actor.company_id, &source)
                        .await
                        .map_err(biz)?
                        .ok_or_else(|| biz(changed_bank()))?;
                    let retained = retained_evidence(&after, &source, true).map_err(biz)?;
                    let proof = retained
                        .iter()
                        .find(|row| row.key == key)
                        .ok_or_else(|| biz(changed_bank()))?;
                    let ok = text_field(&proof.movement, "match_status") == "unmatched"
                        && num_field(&proof.movement, "version") == 1
                        && references_unchanged(&before, &after, Some(&input.bank_account))
                        && before.remittances_json() == after.remittances_json()
                        && before.evidence_json() == evidence_without(&after, &key);
                    if !ok {
                        return Err(biz(changed_bank()));
                    }
                    let again = read_state_conn(&mut *connection, &actor.company_id, &source)
                        .await
                        .map_err(biz)?
                        .ok_or_else(|| biz(changed_bank()))?;
                    if after.canonical() != again.canonical() {
                        return Err(biz(changed_bank()));
                    }
                    Ok(public)
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn commit_bank_ignore<'a>(
        &'a self,
        req: &'a CommitIgnore<'a>,
    ) -> RemitFuture<'a, BankIgnoreResult> {
        let CommitIgnore {
            actor,
            input,
            source,
            before,
            import_key,
            stored_result_json: stored_json,
            key,
            now_ms,
        } = *req;
        let actor = actor.clone();
        let input = input.clone();
        let source = source.clone();
        let before = before.clone();
        let import_key = import_key.to_owned();
        let stored_json = stored_json.to_owned();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = request_hash(
                &actor,
                OP_BANK_IGNORE,
                &input.bank_transaction_id,
                &bank_ignore_input_json(&input),
            );
            let result = BankIgnoreResult {
                id: input.bank_transaction_id.clone(),
                status: "ignored".to_owned(),
                version: input.bank_version + 1,
                payroll_run_id: source.run_id(),
                kind: input.kind.clone(),
                liability_account_id: input.liability_account_id.clone(),
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let source = source.clone();
                let before = before.clone();
                let import_key = import_key.clone();
                let stored_json = stored_json.clone();
                let key = key.clone();
                let hash = hash.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) = replay_in_tx::<Value>(
                        &mut *connection,
                        &actor,
                        OP_BANK_IGNORE,
                        &input.bank_transaction_id,
                        &key,
                        &hash,
                    )
                    .await?
                    {
                        let _ = prior;
                        return Err(biz(changed_bank()));
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_IGNORE))
                        .bind(&input.bank_transaction_id)
                        .bind(&actor.company_id)
                        .bind(input.bank_version)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let stored_value: Value =
                        serde_json::from_str(&stored_json).map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        LedgerInsert {
                            actor: &actor,
                            key: &key,
                            operation: OP_BANK_IGNORE,
                            record_type: "finance_bank_transactions",
                            audit_stem: "people-payroll-bank-ignore",
                            record_id: &input.bank_transaction_id,
                            version: input.bank_version + 1,
                            result: &stored_value,
                            state: "ignored",
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    let _ = &import_key;
                    let after = read_state_conn(&mut *connection, &actor.company_id, &source)
                        .await
                        .map_err(biz)?
                        .ok_or_else(|| biz(changed_bank()))?;
                    let retained = retained_evidence(&after, &source, true).map_err(biz)?;
                    let entry = retained
                        .iter()
                        .find(|row| text_field(&row.movement, "id") == input.bank_transaction_id)
                        .ok_or_else(|| biz(changed_bank()))?;
                    let ignored_ok = entry.ignored.as_ref().is_some_and(|ignored| {
                        js_stringify(ignored) == js_stringify(&stored_value)
                    });
                    let ok = entry.ignored.is_some()
                        && ignored_ok
                        && num_field(&entry.movement, "version") == input.bank_version + 1
                        && references_unchanged(&before, &after, None)
                        && before.remittances_json() == after.remittances_json()
                        && evidence_without(&before, &entry.key)
                            == evidence_without(&after, &entry.key);
                    if !ok {
                        return Err(biz(changed_bank()));
                    }
                    let again = read_state_conn(&mut *connection, &actor.company_id, &source)
                        .await
                        .map_err(biz)?
                        .ok_or_else(|| biz(changed_bank()))?;
                    if after.canonical() != again.canonical() {
                        return Err(biz(changed_bank()));
                    }
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }

    fn commit_remit_statutory<'a>(
        &'a self,
        req: &'a CommitStatutory<'a>,
    ) -> RemitFuture<'a, RemitStatutoryResult> {
        let CommitStatutory {
            actor,
            input,
            run,
            due_account_id,
            remittance_id,
            journal,
            remaining_minor,
            key,
            now_ms,
        } = *req;
        let actor = actor.clone();
        let input = input.clone();
        let run = run.clone();
        let due_account_id = due_account_id.to_owned();
        let remittance_id = remittance_id.to_owned();
        let journal = journal.clone();
        let key = key.to_owned();
        let unit = self.unit();
        Box::pin(async move {
            key_gate(&key)?;
            let hash = request_hash(
                &actor,
                OP_REMIT_STATUTORY,
                &run.id,
                &remit_statutory_input_json(&input),
            );
            let result = RemitStatutoryResult {
                id: remittance_id.clone(),
                run_id: run.id.clone(),
                kind: input.kind.clone(),
                amount_minor: input.amount_minor,
                journal_id: journal.journal_id.clone(),
                remaining_minor,
            };
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor = actor.clone();
                let input = input.clone();
                let run = run.clone();
                let due_account_id = due_account_id.clone();
                let key = key.clone();
                let hash = hash.clone();
                let journal = journal.clone();
                let result = result.clone();
                Box::pin(async move {
                    if let Some(prior) = replay_in_tx::<RemitStatutoryResult>(
                        &mut *connection,
                        &actor,
                        OP_REMIT_STATUTORY,
                        &result.id,
                        &key,
                        &hash,
                    )
                    .await?
                    {
                        return Ok(prior);
                    }
                    let lock_key = format!(
                        "people-payroll-remittance:{}:{}",
                        run.id, actor.company_id
                    );
                    let _: () = sqlx::query_scalar(sqlx::AssertSqlSafe(SQL_LOCK))
                        .bind(lock_key)
                        .fetch_one(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    let description = statutory_description(&input.kind);
                    let checks: Vec<(bool, BusinessError)> = Vec::new();
                    let _ = checks;
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_RUN_POSTED})"
                    )))
                    .bind(&run.id)
                    .bind(&actor.company_id)
                    .bind(input.expected_run_version)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(guard_fail(
                            "A posted payroll accrual is required before remitting statutory liabilities.",
                        ));
                    }
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_LIABILITY})"
                    )))
                    .bind(&run.journal_id)
                    .bind(description)
                    .bind(input.amount_minor)
                    .bind(&run.id)
                    .bind(&input.kind)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(biz(err(
                            FailureKind::InvalidInput,
                            "PAYROLL_LIABILITY_EXCEEDED",
                            "Remittance must not exceed the outstanding statutory liability.",
                        )));
                    }
                    let ok: bool = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
                        "SELECT ({GUARD_BANK_MATCH})"
                    )))
                    .bind(&input.bank_transaction_id)
                    .bind(&actor.company_id)
                    .bind(input.bank_version)
                    .bind(-input.amount_minor)
                    .bind(&run.currency)
                    .bind(&input.bank_reference)
                    .bind(&run.period_end)
                    .bind(&input.bank_account_id)
                    .fetch_one(&mut *connection)
                    .await
                    .map_err(|_| biz(unavailable()))?;
                    if !ok {
                        return Err(biz(err(
                            FailureKind::InvalidInput,
                            "BANK_EVIDENCE_MISMATCH",
                            "Match the exact imported bank debit, account, currency, date, reference and version.",
                        )));
                    }
                    for stmt in &journal.steps {
                        exec_stmt(&mut *connection, stmt).await?;
                    }
                    sqlx::query(sqlx::AssertSqlSafe(SQL_STATUTORY_INSERT))
                        .bind(&result.id)
                        .bind(&actor.company_id)
                        .bind(&run.id)
                        .bind(&input.kind)
                        .bind(input.amount_minor)
                        .bind(&due_account_id)
                        .bind(&input.bank_account_id)
                        .bind(&input.bank_transaction_id)
                        .bind(&journal.journal_id)
                        .bind(&input.bank_reference)
                        .bind(&actor.user_id)
                        .bind(now_ms)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    sqlx::query(sqlx::AssertSqlSafe(SQL_MATCH_STATUTORY))
                        .bind(&result.id)
                        .bind(&input.bank_transaction_id)
                        .bind(input.bank_version)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| biz(unavailable()))?;
                    insert_ledger(
                        &mut *connection,
                        LedgerInsert {
                            actor: &actor,
                            key: &key,
                            operation: OP_REMIT_STATUTORY,
                            record_type: "hr_payroll_statutory_remittances",
                            audit_stem: "people-payroll-remittance",
                            record_id: &result.id,
                            version: run.version,
                            result: &result,
                            state: &input.kind.clone(),
                            hash: &hash,
                            now_ms,
                        },
                    )
                    .await?;
                    Ok(result)
                })
            })
            .await
            .map_err(map_tx)
        })
    }
}

#[allow(clippy::too_many_arguments)]
async fn retain_remit_in_tx(
    connection: &mut sqlx::PgConnection,
    actor: &RemitActor,
    input: &RemitOtherInput,
    source: &SourceImage,
    before: &FinanceState,
    journal: &JournalPlan,
    money: &MoneyPlan,
    result: &RemitOtherResult,
) -> Result<(), TxError> {
    let after = read_state_conn(connection, &actor.company_id, source)
        .await
        .map_err(biz)?
        .ok_or_else(|| biz(changed_remit()))?;
    let row = after
        .remittances
        .iter()
        .find(|row| text_field(row, "id") == result.id)
        .ok_or_else(|| biz(changed_remit()))?;
    let retained = retained_evidence(&after, source, false).map_err(biz)?;
    let evidence = retained
        .iter()
        .find(|row| text_field(&row.movement, "id") == input.bank_transaction_id)
        .ok_or_else(|| biz(changed_remit()))?;
    let journal_row = sqlx::query(sqlx::AssertSqlSafe(SQL_JOURNAL))
        .bind(&journal.journal_id)
        .bind(&actor.company_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    let Some(journal_row) = journal_row else {
        return Err(biz(changed_remit()));
    };
    let header = parse_json(&text(&journal_row, "image").map_err(biz)?).map_err(biz)?;
    let lines = images(connection, SQL_LINES, &[&journal.journal_id])
        .await
        .map_err(biz)?;
    let money_row = sqlx::query(sqlx::AssertSqlSafe(SQL_MONEY_IMAGE))
        .bind(&actor.company_id)
        .bind(&result.id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| biz(unavailable()))?;
    let Some(money_row) = money_row else {
        return Err(biz(changed_remit()));
    };
    let captured = parse_json(&text(&money_row, "image").map_err(biz)?).map_err(biz)?;
    let date = text_field(&evidence.movement, "transaction_date");
    let row_ok = text_field(row, "run_id") == source.run_id()
        && text_field(row, "company_id") == actor.company_id
        && text_field(row, "kind") == input.kind
        && text_field(row, "liability_account_id") == input.liability_account_id
        && num_field(row, "amount_minor") == input.amount_minor
        && text_field(row, "bank_account_id") == input.bank_account_id
        && text_field(row, "bank_transaction_id") == input.bank_transaction_id
        && text_field(row, "bank_reference") == input.bank_reference
        && text_field(row, "recorded_by") == actor.user_id
        && text_field(row, "reason") == input.reason
        && text_field(row, "journal_id") == result.journal_id
        && text_field(&evidence.movement, "match_status") == "matched"
        && text_field(&evidence.movement, "matched_type") == "payroll_remittance"
        && text_field(&evidence.movement, "matched_id") == result.id
        && num_field(&evidence.movement, "version") == input.bank_version + 1;
    let journal_ok = text_field(&header, "status") == "posted"
        && text_field(&header, "company_id") == actor.company_id
        && text_field(&header, "chart_id") == text_field(&before.header, "chart_id")
        && text_field(&header, "period_id") == journal.period_id
        && text_field(&header, "entry_date") == date
        && text_field(&header, "currency") == source.run_currency()
        && text_field(&header, "source_type") == "payroll_remittance"
        && text_field(&header, "source_id") == result.id
        && text_field(&header, "memo") == input.reason
        && text_field(&header, "created_by") == actor.user_id
        && text_field(&header, "posted_by") == actor.user_id
        && num_field(&header, "version") == 1
        && num_field(&header, "is_opening") == 0
        && num_field(&header, "fx_rate_micros") == journal.fx_rate_micros
        && lines.len() == journal.prepared_lines.len()
        && lines
            .iter()
            .zip(journal.prepared_lines.iter())
            .enumerate()
            .all(|(index, (line, prepared))| {
                text_field(line, "account_id") == prepared.account_id
                    && num_field(line, "debit_minor") == prepared.debit_minor
                    && num_field(line, "credit_minor") == prepared.credit_minor
                    && num_field(line, "base_debit_minor") == prepared.base_debit_minor
                    && num_field(line, "base_credit_minor") == prepared.base_credit_minor
                    && text_field(line, "description") == prepared.description
                    && num_field(line, "ordinal") == index as i64
                    && text_field(line, "dimension_json") == prepared.dimensions_json
            });
    let money_ok = text_field(&captured, "company_id") == actor.company_id
        && text_field(&captured, "currency") == source.run_currency()
        && text_field(&captured, "transaction_date") == date
        && text_field(&captured, "amount_units") == input.amount_minor.to_string()
        && text_field(&captured, "usd_units") == money.usd_units
        && num_field(&captured, "currency_scale") == 2
        && text_field(&captured, "fx_rate_id") == money.rate_id
        && captured
            .get("used_latest_fallback")
            .and_then(Value::as_bool)
            == Some(money.used_latest_fallback);
    let refs_ok = references_unchanged(before, &after, None)
        && remittances_without(&after, &result.id) == before.remittances_json();
    if !row_ok || !journal_ok || !money_ok || !refs_ok {
        return Err(biz(changed_remit()));
    }
    Ok(())
}

struct LedgerInsert<'a, T> {
    actor: &'a RemitActor,
    key: &'a str,
    operation: &'a str,
    record_type: &'a str,
    audit_stem: &'a str,
    record_id: &'a str,
    version: i64,
    result: &'a T,
    state: &'a str,
    hash: &'a str,
    now_ms: i64,
}

async fn insert_ledger<T: serde::Serialize>(
    connection: &mut sqlx::PgConnection,
    insert: LedgerInsert<'_, T>,
) -> Result<(), TxError> {
    let LedgerInsert {
        actor,
        key,
        operation,
        record_type,
        audit_stem,
        record_id,
        version,
        result,
        state,
        hash,
        now_ms,
    } = insert;
    let authority = serde_json::json!({
        "role": actor.role,
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "branchId": serde_json::Value::Null,
        "departmentId": serde_json::Value::Null,
        "userId": actor.user_id,
    })
    .to_string();
    let changed = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind(operation)
    .bind(&actor.user_id)
    .bind(hash)
    .bind(record_id)
    .bind(serde_json::to_string(result).map_err(|_| biz(unavailable()))?)
    .bind(now_ms)
    .bind(&authority)
    .execute(&mut *connection)
    .await
    .map_err(|_| biz(unavailable()))?
    .rows_affected();
    if changed != 1 {
        return Err(biz(conflict()));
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
    .map_err(|_| biz(unavailable()))?;
    let payload = serde_json::json!({
        "authority": serde_json::from_str::<serde_json::Value>(&authority).unwrap_or(serde_json::Value::Null),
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
    .map_err(|_| biz(unavailable()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_keep_retained_shape() {
        assert!(SQL_REMIT_INSERT.contains("hr_payroll_statutory_remittances"));
        assert!(SQL_MATCH_OTHER.contains("payroll_remittance"));
        assert!(SQL_EVIDENCE.contains("__payrollOtherLiabilityBankEvidence"));
        assert_eq!(ALL_STATEMENTS.len(), 27);
    }

    #[test]
    fn replay_lookup_binds_persisted_receipt_context() {
        assert!(SQL_REPLAY.contains("operation=$2"));
        assert!(SQL_REPLAY.contains("actor_id=$3"));
        assert!(SQL_REPLAY.contains("record_id=$4"));
        assert!(SQL_REPLAY.contains("authority_json::jsonb->>'companyId'=$5"));
        assert!(SQL_REPLAY.contains("authority_json::jsonb->>'assignmentId'=$6"));
        assert!(SQL_REPLAY.contains("authority_json::jsonb->>'userId'=$7"));
        assert!(SQL_REPLAY_POOL.contains("operation=$2"));
        assert!(SQL_REPLAY_POOL.contains("($3::text IS NULL OR record_id=$3)"));
        assert_eq!(
            SQL_REPLAY_EXISTS,
            "SELECT 1 FROM command_receipts WHERE command_id=$1"
        );
    }

    #[test]
    fn prior_result_conflicts_on_digest_mismatch_before_decode() {
        let err = prior_result::<RemitStatutoryResult>("stored", Some("not-json".to_owned()), "expected")
            .unwrap_err();
        assert_eq!(err.kind, FailureKind::Conflict);
        assert_eq!(err.code, "IDEMPOTENCY_CONFLICT");
        let prior: RemitStatutoryResult = prior_result(
            "digest",
            Some(
                "{\"id\":\"payroll-remit-key-1\",\"runId\":\"run-1\",\"kind\":\"withholding_tax\",\"amountMinor\":5,\"journalId\":\"journal-1\",\"remainingMinor\":0}"
                    .to_owned(),
            ),
            "digest",
        )
        .unwrap();
        assert_eq!(prior.id, "payroll-remit-key-1");
        assert_eq!(prior.run_id, "run-1");
    }
}
