//! Native Finance statement-package commands
//! (`prepareStatementPackage` / `decideStatementPackage`).
//!
//! Owner successors of the retained TS chain
//! `application/reporting.ts` (`prepareStatementPackage` :113-138,
//! `decideStatementPackage` :139-160) over
//! `adapters/finance-reporting.ts` (purchase boundary, read ports,
//! `commitStatement`/`commitStatementDecision` guard sets) for
//! `POST .../finance/statement-packages` (201) and
//! `POST .../finance/statement-packages/{id}/issue|reject|cancel`
//! (200). The reads execute the registered plans
//! `finance_rd_report_chart`, `finance_rd_report_profile`,
//! `finance_rd_report_revision`, `finance_rd_report_totals`,
//! `finance_rd_reporting_source_lines`,
//! `finance_rd_report_previous_package`,
//! `finance_rd_report_next_edition` and `finance_rd_report_package`
//! verbatim, plus the row lock `finance_lock_reporting_revisions_rowu`,
//! on the caller's serializable unit; the writes commit through the
//! already-admitted owner-write kinds `collab_statement_package`
//! (27 binds: 20-column package insert + 7-bind prepared event) and
//! `collab_statement_package_decision` (17 binds: 8-bind package
//! update + 9-bind decision event) via
//! `finance_statement_package_insert_statement` /
//! `_decision_statement` / `finance_statement_event_*_statement`
//! in `finance_owner_write_postgres`, exactly like the TS
//! `nativeFinanceCommit` transport. The TS commit guard sets
//! (`finance_guard_reporting_revision`,
//! `finance_guard_reporting_profile`,
//! `finance_guard_statement_edition_new`,
//! `finance_guard_statement_package_draft_version`) are rechecked
//! as reads under the source lock, the landed bank-match idiom;
//! the edition race TS closes with the guard is closed here by the
//! `LOCK TABLE ... IN SHARE MODE` in
//! [`lock_finance_statement_package_command_sources`] (SHARE
//! conflicts with the INSERT's ROW EXCLUSIVE) plus the
//! statement-packages UNIQUE(chart,start,end,edition) backstop.
//! Replay reads `command_receipts` first (record-bound fingerprint)
//! so a key replayed across the TS/Rust cutover returns the stored
//! result and a mismatched key fails 409 `IDEMPOTENCY_CONFLICT`.
//! Composition owns the session, permissions, the
//! `finance.accounting` purchase decision and the serializable unit
//! (see `FinanceStatementPackageFacts`); this module rechecks the
//! decided facts and never mints authority.
use super::finance_owner_write_postgres::PgFinanceOwnerWriteRepository;
use super::native_finance_lock_sql::{FINANCE_LOCK_REPORTING_REVISIONS_ROWU, lock_statement};
use super::native_finance_read_sql::{
    FINANCE_RD_REPORT_TOTALS, FINANCE_RD_REPORTING_SOURCE_LINES, RD_REPORT_CHART,
    RD_REPORT_NEXT_EDITION, RD_REPORT_PACKAGE, RD_REPORT_PREVIOUS_PACKAGE, RD_REPORT_PROFILE,
    RD_REPORT_REVISION, read_statement,
};
use crate::application::finance_owner_write::{OwnerWriteRepository, execute_command};
use crate::application::finance_statement_package::{
    Error, FinanceStatementPackageActor, FinanceStatementPackageFacts, PREPARE_OPERATION,
    actor_coherent, authority_value, authorize_cancel_recheck, authorize_decide_precheck,
    authorize_write, company_scope, conflict, decide_operation, fingerprint, same_person,
    sha256_hex, unavailable,
};
use crate::domain::finance_statement_package::{
    AccountRow, ChartRow, DecidedStatementResult, PreparedReportingDecision,
    PreparedStatementPackage, PreparedStatementResult, ProfileRow, ReportingDecisionInput,
    SourceLineRow, StandardsSource, StatementPackageInput, StatementSnapshot, decision_input_json,
    notes_json, presentation_json, statement, statement_html, statement_input_json,
    validate_reporting_decision, validate_statement_input,
};
use erpx_platform_runtime_server::public::postgres::PersistenceError;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row};
use std::collections::BTreeSet;

const PREPARE_KIND: &str = "collab_statement_package";
const DECIDE_KIND: &str = "collab_statement_package_decision";

fn invalid_decision() -> Error {
    BusinessError::invalid("VALIDATION_FAILED", "Review the statement decision.").into()
}

fn not_found(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::NotFound, code, message).into()
}

fn source_changed() -> Error {
    conflict(
        "REPORTING_SOURCE_CHANGED",
        "Ledger data changed while preparing the statement. Refresh and prepare again.",
    )
}

fn idempotency_conflict() -> Error {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("FINANCE_OWNER_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("FINANCE_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Snapshot lock for every table the statement-package commands
/// read and write. Shared mode matches the sibling owner commands;
/// it also serializes edition minting (see module docs).
pub async fn lock_finance_statement_package_command_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_statement_packages,finance_statement_events,finance_charts,finance_accounts,finance_accounting_profiles,finance_reporting_revisions,finance_journals,finance_journal_lines IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

/// Renumber plan `?` placeholders to Postgres `$n` (same rewrite as
/// the sibling owner reads; these plans carry no `?` in literals).
fn postgres_sql(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut position = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            position += 1;
            out.push('$');
            out.push_str(&position.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

async fn plan_sql(kind: &str, binds: usize) -> Result<String, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds {
        return Err(unavailable());
    }
    Ok(postgres_sql(plan.sql))
}

/// The retained `finance_lock_reporting_revisions_rowu` row lock
/// (`sourceGuards` lock effect), executed once the chart is known.
async fn lock_revision_row(c: &mut PgConnection, chart_id: &str) -> Result<(), Error> {
    let lock = lock_statement(FINANCE_LOCK_REPORTING_REVISIONS_ROWU).ok_or_else(unavailable)?;
    if lock.bind_count != 1 {
        return Err(unavailable());
    }
    sqlx::query(sqlx::AssertSqlSafe(postgres_sql(lock.sql)))
        .bind(chart_id)
        .execute(&mut *c)
        .await?;
    Ok(())
}

struct ReceiptRow {
    operation: String,
    request_hash: String,
    result_json: String,
}

async fn read_receipt(
    c: &mut PgConnection,
    command: &CommandKey,
) -> Result<Option<ReceiptRow>, Error> {
    let saved = sqlx::query(
        "SELECT operation,request_hash,record_id,result_json FROM command_receipts \
         WHERE command_id=$1 FOR UPDATE",
    )
    .bind(command.as_str())
    .fetch_optional(&mut *c)
    .await?;
    saved
        .map(|row| -> Result<_, Error> {
            Ok(ReceiptRow {
                operation: row.try_get("operation")?,
                request_hash: row.try_get("request_hash")?,
                result_json: row
                    .try_get::<Option<String>, _>("result_json")?
                    .ok_or_else(unavailable)?,
            })
        })
        .transpose()
}

/// Replay port (TS `replay`/`replayCommand`): a stored receipt is
/// verified against the fingerprint bound to `record_id`; a miss
/// returns `None`. Prepare binds the deterministic record id
/// `statement-package-{key}`; decide binds the package id.
async fn replay(
    c: &mut PgConnection,
    actor: &FinanceStatementPackageActor,
    command: &CommandKey,
    operation: &str,
    record_id: &str,
    input_json: &str,
) -> Result<Option<String>, Error> {
    let Some(receipt) = read_receipt(c, command).await? else {
        return Ok(None);
    };
    let expected = fingerprint(actor, operation, record_id, input_json);
    if receipt.operation != operation || receipt.request_hash != expected {
        return Err(idempotency_conflict());
    }
    Ok(Some(receipt.result_json))
}

struct CommitParams<'a, T> {
    c: &'a mut PgConnection,
    actor: &'a FinanceStatementPackageActor,
    kind: &'a str,
    values: Vec<Value>,
    key: &'a CommandKey,
    now: i64,
    operation: &'a str,
    record_id: &'a str,
    request_hash: &'a str,
    expected_rows: u64,
    result: &'a T,
}

async fn commit<T>(params: CommitParams<'_, T>) -> Result<T, Error>
where
    T: Clone + Serialize,
{
    let CommitParams {
        c,
        actor,
        kind,
        values,
        key,
        now,
        operation,
        record_id,
        request_hash,
        expected_rows,
        result,
    } = params;
    let company = CompanyId::new(actor.company_id.clone()).map_err(|_| unavailable())?;
    let expected = serde_json::to_value(result).map_err(|_| unavailable())?;
    let mut repository = PgFinanceOwnerWriteRepository::new(&mut *c, company);
    {
        let envelope = repository.envelope_mut();
        envelope.operation = Some(operation.to_owned());
        envelope.record_id = Some(record_id.to_owned());
        envelope.request_hash = Some(request_hash.to_owned());
        envelope.result = Some(expected.clone());
        envelope.authority = Some(authority_value(actor));
    }
    let outcome = execute_command(kind, values, key.as_str(), now, &mut repository)
        .await
        .map_err(Error::from)?;
    if outcome.rows != expected_rows || outcome.result.as_ref() != Some(&expected) {
        return Err(unavailable());
    }
    Ok(result.clone())
}

async fn read_chart(
    c: &mut PgConnection,
    chart_id: &str,
    company: &str,
) -> Result<Option<ChartRow>, Error> {
    let sql = plan_sql(RD_REPORT_CHART, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(chart_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(ChartRow {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            base_currency: row.try_get("base_currency")?,
            status: row.try_get("status")?,
            company_name: row.try_get("company_name")?,
        })
    })
    .transpose()
}

/// First approved NPAES profile for the chart effective at `start`
/// (`finance_rd_report_profile` binds `[companyId, chartId, startDate]`;
/// the retained port returns the first row, no ORDER BY in the plan).
async fn read_profile(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    start_date: &str,
) -> Result<Option<ProfileRow>, Error> {
    let sql = plan_sql(RD_REPORT_PROFILE, 3).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(chart_id)
        .bind(start_date)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(ProfileRow {
            id: row.try_get("id")?,
            version: row.try_get("version")?,
            statutory_chart_id: row.try_get("statutory_chart_id")?,
            fiscal_start_month: row.try_get("fiscal_start_month")?,
            effective_date: row.try_get("effective_date")?,
            policy_evidence: row.try_get("policy_evidence")?,
            eligibility_evidence: row.try_get("eligibility_evidence")?,
            inventory_policy: row.try_get("inventory_policy")?,
            depreciation_policy: row.try_get("depreciation_policy")?,
            tax_basis: row.try_get("tax_basis")?,
        })
    })
    .transpose()
}

async fn read_revision(c: &mut PgConnection, chart_id: &str) -> Result<i64, Error> {
    let sql = plan_sql(RD_REPORT_REVISION, 1).await?;
    let revision = sqlx::query_scalar::<_, Option<i64>>(sqlx::AssertSqlSafe(sql))
        .bind(chart_id)
        .fetch_optional(&mut *c)
        .await?;
    Ok(revision.flatten().unwrap_or(0))
}

async fn read_totals(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    start: &str,
    end: &str,
) -> Result<Vec<AccountRow>, Error> {
    let sql = plan_sql(FINANCE_RD_REPORT_TOTALS, 4).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(start)
        .bind(end)
        .bind(company)
        .bind(chart_id)
        .fetch_all(&mut *c)
        .await?;
    rows.iter()
        .map(|row| -> Result<_, Error> {
            Ok(AccountRow {
                id: row.try_get("id")?,
                code: row.try_get("code")?,
                name: row.try_get("name")?,
                category: row.try_get("category")?,
                currency: row.try_get("currency")?,
                status: row.try_get("status")?,
                balance_minor: row.try_get("balance_minor")?,
                opening_minor: row.try_get("opening_minor")?,
                income_minor: row.try_get("income_minor")?,
                owner_movements_minor: row.try_get("owner_movements_minor")?,
                closing_transfer_minor: row.try_get("closing_transfer_minor")?,
            })
        })
        .collect::<Result<Vec<_>, _>>()}

async fn read_evidence(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    end_date: &str,
) -> Result<Vec<SourceLineRow>, Error> {
    let sql = plan_sql(FINANCE_RD_REPORTING_SOURCE_LINES, 3).await?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(chart_id)
        .bind(end_date)
        .fetch_all(&mut *c)
        .await?;
    rows.iter()
        .map(|row| -> Result<_, Error> {
            Ok(SourceLineRow {
                id: row.try_get("id")?,
                version: row.try_get("version")?,
                entry_date: row.try_get("entry_date")?,
                source_type: row.try_get("source_type")?,
                source_id: row.try_get("source_id")?,
                currency: row.try_get("currency")?,
                fx_rate_micros: row.try_get("fx_rate_micros")?,
                line_id: row.try_get("line_id")?,
                account_id: row.try_get("account_id")?,
                base_debit_minor: row.try_get("base_debit_minor")?,
                base_credit_minor: row.try_get("base_credit_minor")?,
                ordinal: row.try_get("ordinal")?,
            })
        })
        .collect::<Result<Vec<_>, _>>()}

async fn read_previous_package(
    c: &mut PgConnection,
    company: &str,
    input: &PreparedStatementPackage,
) -> Result<Option<String>, Error> {
    let sql = plan_sql(RD_REPORT_PREVIOUS_PACKAGE, 5).await?;
    sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql))
        .bind(input.previous_package_id.as_deref().unwrap_or_default())
        .bind(company)
        .bind(&input.chart_id)
        .bind(&input.start_date)
        .bind(&input.end_date)
        .fetch_optional(&mut *c)
        .await
        .map_err(Error::from)
}

async fn read_next_edition(
    c: &mut PgConnection,
    input: &PreparedStatementPackage,
) -> Result<i64, Error> {
    let sql = plan_sql(RD_REPORT_NEXT_EDITION, 3).await?;
    sqlx::query_scalar::<_, i64>(sqlx::AssertSqlSafe(sql))
        .bind(&input.chart_id)
        .bind(&input.start_date)
        .bind(&input.end_date)
        .fetch_one(&mut *c)
        .await
        .map_err(Error::from)
}

struct PackageRow {
    chart_id: String,
    profile_id: String,
    profile_version: i64,
    start_date: String,
    edition: i64,
    source_revision: i64,
    snapshot_json: String,
    status: String,
    prepared_by: String,
    version: i64,
}

async fn read_package(
    c: &mut PgConnection,
    id: &str,
    company: &str,
) -> Result<Option<PackageRow>, Error> {
    let sql = plan_sql(RD_REPORT_PACKAGE, 2).await?;
    let row = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    row.map(|row| {
        Ok(PackageRow {
            chart_id: row.try_get("chart_id")?,
            profile_id: row.try_get("profile_id")?,
            profile_version: row.try_get("profile_version")?,
            start_date: row.try_get("start_date")?,
            edition: row.try_get("edition")?,
            source_revision: row.try_get("source_revision")?,
            snapshot_json: row.try_get("snapshot_json")?,
            status: row.try_get("status")?,
            prepared_by: row.try_get("prepared_by")?,
            version: row.try_get("version")?,
        })
    })
    .transpose()
}

/// Source fingerprint over the digest input in TS key order
/// (`{chart, profile, accounts, evidence}`). Waiver CB-1 (REPORT):
/// byte parity with TS `JSON.stringify` of the raw read rows is not
/// claimed — Rust serializes the typed rows; the stored fingerprint
/// is self-consistent for Rust prepares and the retained TS
/// source-accounts GET will mismatch on Rust-prepared packages
/// until that GET migrates.
fn source_fingerprint(
    chart: &ChartRow,
    profile: &ProfileRow,
    accounts: &[AccountRow],
    evidence: &[SourceLineRow],
) -> String {
    let canonical = format!(
        "{{\"chart\":{},\"profile\":{},\"accounts\":{},\"evidence\":{}}}",
        serde_json::to_string(chart).unwrap_or_default(),
        serde_json::to_string(profile).unwrap_or_default(),
        serde_json::to_string(accounts).unwrap_or_default(),
        serde_json::to_string(evidence).unwrap_or_default(),
    );
    sha256_hex(&canonical)
}

fn source_changed_conflict() -> Error {
    conflict(
        "REPORTING_SOURCE_CHANGED",
        "Ledger data changed after preparation. Retain this draft and prepare a new edition.",
    )
}

fn check_issue_fingerprint(
    stored: &str,
    chart: &ChartRow,
    profile: &ProfileRow,
    accounts: &[AccountRow],
    evidence: &[SourceLineRow],
) -> Result<(), Error> {
    if source_fingerprint(chart, profile, accounts, evidence) != stored {
        return Err(source_changed_conflict());
    }
    Ok(())
}

fn issued_copy(snapshot: &StatementSnapshot, edition: i64) -> (String, String) {
    let html = statement_html(snapshot, edition);
    let sha256 = sha256_hex(&html);
    (html, sha256)
}

/// Prepare a statement package on the caller's open serializable
/// transaction (lock the sources first with
/// [`lock_finance_statement_package_command_sources`]). Retained
/// order: purchase + write permission, Company scope, schema
/// validation, replay, date ordering, presentation duplicates,
/// chart + profile, revision snapshot, revision-row lock, totals +
/// evidence, presentation subset, fingerprint + snapshot build
/// (policy errors), revision recheck, previous-package check,
/// next edition, then the `collab_statement_package` commit.
/// Result `{id,status:"draft",version:1,edition,sourceFingerprint}`;
/// `id` is the retained deterministic `statement-package-{key}`.
pub async fn prepare_statement_package(
    c: &mut PgConnection,
    actor: &FinanceStatementPackageActor,
    facts: &FinanceStatementPackageFacts,
    command: &CommandKey,
    input: &StatementPackageInput,
    now: i64,
) -> Result<PreparedStatementResult, Error> {
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    authorize_write(facts)?;
    company_scope(actor)?;
    let prepared: PreparedStatementPackage =
        validate_statement_input(input).map_err(Error::from)?;
    let id = format!("statement-package-{}", command.as_str());
    let input_json = statement_input_json(&prepared);
    if let Some(raw) = replay(c, actor, command, PREPARE_OPERATION, &id, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    if prepared.start_date > prepared.end_date
        || prepared.comparative_start_date > prepared.comparative_end_date
        || prepared.comparative_end_date >= prepared.start_date
    {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "STATEMENT_DATES_INVALID",
            "Current and preceding comparative dates must be ordered and separate.",
        )
        .into());
    }
    let presentation_ids: BTreeSet<&str> = prepared
        .presentation
        .iter()
        .map(|row| row.account_id.as_str())
        .collect();
    if presentation_ids.len() != prepared.presentation.len() {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "STATEMENT_PRESENTATION_DUPLICATE",
            "Classify each ledger account once.",
        )
        .into());
    }
    let Some(chart) = read_chart(c, &prepared.chart_id, &actor.company_id).await? else {
        return Err(not_found(
            "CHART_NOT_FOUND",
            "Company reporting ledger not found.",
        ));
    };
    let Some(profile) = read_profile(
        c,
        &actor.company_id,
        &prepared.chart_id,
        &prepared.start_date,
    )
    .await?
    else {
        return Err(conflict(
            "NPAES_PROFILE_REQUIRED",
            "Review the Company's statutory ledger and accounting policies before preparing NPAEs statements.",
        ));
    };
    let source_revision = read_revision(c, &prepared.chart_id).await?;
    lock_revision_row(c, &prepared.chart_id).await?;
    let current = read_totals(
        c,
        &actor.company_id,
        &prepared.chart_id,
        &prepared.start_date,
        &prepared.end_date,
    )
    .await?;
    let comparative = read_totals(
        c,
        &actor.company_id,
        &prepared.chart_id,
        &prepared.comparative_start_date,
        &prepared.comparative_end_date,
    )
    .await?;
    let evidence =
        read_evidence(c, &actor.company_id, &prepared.chart_id, &prepared.end_date).await?;
    let allowed: BTreeSet<&str> = current.iter().map(|row| row.id.as_str()).collect();
    if prepared
        .presentation
        .iter()
        .any(|row| !allowed.contains(row.account_id.as_str()))
    {
        return Err(BusinessError::new(
            FailureKind::InvalidInput,
            "STATEMENT_PRESENTATION_INVALID",
            "Every classified account must belong to this Company ledger.",
        )
        .into());
    }
    let source_fingerprint = source_fingerprint(&chart, &profile, &current, &evidence);
    let snapshot = StatementSnapshot {
        standard: "TFRS for NPAEs (revised 2022)".to_owned(),
        certified: false,
        company: chart.company_name.clone(),
        chart: chart.clone(),
        profile: profile.clone(),
        current: statement(
            &current,
            &prepared.presentation,
            &prepared.start_date,
            &prepared.end_date,
        )
        .map_err(Error::from)?,
        comparative: statement(
            &comparative,
            &prepared.presentation,
            &prepared.comparative_start_date,
            &prepared.comparative_end_date,
        )
        .map_err(Error::from)?,
        notes: prepared.notes.clone(),
        source_fingerprint: source_fingerprint.clone(),
        source_revision,
        standards_source: StandardsSource {
            url: "https://acpro-std.tfac.or.th/standard/2/-NPAEs".to_owned(),
            effective_from: "2023-01-01".to_owned(),
            verified_on: "2026-10-03".to_owned(),
        },
    };
    if read_revision(c, &prepared.chart_id).await? != source_revision {
        return Err(source_changed());
    }
    if prepared.previous_package_id.is_some()
        && read_previous_package(c, &actor.company_id, &prepared)
            .await?
            .is_none()
    {
        return Err(conflict(
            "STATEMENT_PREVIOUS_INVALID",
            "An amended edition must reference the issued statement for the same Company ledger and dates.",
        ));
    }
    let edition = read_next_edition(c, &prepared).await?;
    let request_hash = fingerprint(actor, PREPARE_OPERATION, &id, &input_json);
    let result = PreparedStatementResult {
        id: id.clone(),
        status: "draft".to_owned(),
        version: 1,
        edition,
        source_fingerprint: source_fingerprint.clone(),
    };
    let snapshot_json = serde_json::to_string(&snapshot).map_err(|_| unavailable())?;
    let values = vec![
        json!(id),
        json!(actor.company_id),
        json!(prepared.chart_id),
        json!(profile.id),
        json!(profile.version),
        json!(prepared.start_date),
        json!(prepared.end_date),
        json!(prepared.comparative_start_date),
        json!(prepared.comparative_end_date),
        prepared
            .previous_package_id
            .clone()
            .map_or(Value::Null, |value| json!(value)),
        json!(edition),
        json!(source_revision),
        json!(source_fingerprint),
        json!(presentation_json(&prepared.presentation)),
        json!(notes_json(&prepared.notes)),
        json!(snapshot_json),
        json!(prepared.reason),
        json!(actor.user_id),
        json!(now),
        json!(now),
        json!(format!("statement-event-{}", command.as_str())),
        json!(id),
        json!(actor.company_id),
        json!(actor.user_id),
        json!(prepared.reason),
        json!(command.as_str()),
        json!(now),
    ];
    commit(CommitParams {
        c,
        actor,
        kind: PREPARE_KIND,
        values,
        key: command,
        now,
        operation: PREPARE_OPERATION,
        record_id: &id,
        request_hash: &request_hash,
        expected_rows: 2,
        result: &result,
    })
    .await
}

pub struct DecideStatementPackageParams<'a> {
    pub c: &'a mut PgConnection,
    pub actor: &'a FinanceStatementPackageActor,
    pub facts: &'a FinanceStatementPackageFacts,
    pub command: &'a CommandKey,
    pub package_id: &'a str,
    pub action: &'a str,
    pub input: &'a ReportingDecisionInput,
    pub now: i64,
}

/// Decide a statement package (`issue` / `reject` / `cancel`) on the
/// caller's open serializable transaction. Retained order:
/// purchase + permission precheck, Company scope, schema
/// validation, replay, package row, draft + expected-version,
/// independent reviewer (issue/reject), cancel approve recheck,
/// issue-only revision + profile guard rechecks as reads, revision
/// row lock (issue), then the `collab_statement_package_decision`
/// commit. Result `{id,status,version:next,edition,sha256}`.
pub async fn decide_statement_package(
    params: DecideStatementPackageParams<'_>,
) -> Result<DecidedStatementResult, Error> {
    let DecideStatementPackageParams {
        c,
        actor,
        facts,
        command,
        package_id,
        action,
        input,
        now,
    } = params;
    serializable(c).await?;
    if !actor_coherent(actor) {
        return Err(unavailable());
    }
    let status = match action {
        "issue" => "issued",
        "reject" => "rejected",
        "cancel" => "cancelled",
        _ => return Err(invalid_decision()),
    };
    authorize_decide_precheck(facts, action)?;
    company_scope(actor)?;
    let decision: PreparedReportingDecision =
        validate_reporting_decision(input).map_err(Error::from)?;
    let operation = decide_operation(action);
    let input_json = decision_input_json(&decision);
    if let Some(raw) = replay(c, actor, command, &operation, package_id, &input_json).await? {
        return serde_json::from_str(&raw).map_err(|_| unavailable());
    }
    let Some(row) = read_package(c, package_id, &actor.company_id).await? else {
        return Err(not_found(
            "STATEMENT_PACKAGE_NOT_FOUND",
            "Statement package not found.",
        ));
    };
    if row.status != "draft" || row.version != decision.expected_version {
        return Err(conflict(
            "VERSION_CONFLICT",
            "Refresh the prepared statement before reviewing it.",
        ));
    }
    let preparer_is_actor = same_person(actor, &row.prepared_by);
    if action != "cancel" && preparer_is_actor {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "INDEPENDENT_APPROVER_REQUIRED",
            "A different Finance approver must issue the statement package.",
        )
        .into());
    }
    authorize_cancel_recheck(facts, action, preparer_is_actor)?;
    let snapshot: StatementSnapshot =
        serde_json::from_str(&row.snapshot_json).map_err(|_| unavailable())?;
    let (html, sha256) = if action == "issue" {
        // Guard rechecks as reads (`sourceGuards` on issue only):
        // revision still current, profile still the approved row
        // the draft was prepared against. A miss is the retained
        // REPORTING_SOURCE_CHANGED conflict (verify point VP-3).
        if read_revision(c, &row.chart_id).await? != row.source_revision {
            return Err(source_changed_conflict());
        }
        let profile = read_profile(c, &actor.company_id, &row.chart_id, &row.start_date).await?;
        let profile_ok = profile.as_ref().is_some_and(|profile| {
            profile.id == row.profile_id && profile.version == row.profile_version
        });
        if !profile_ok {
            return Err(source_changed_conflict());
        }
        lock_revision_row(c, &row.chart_id).await?;
        let Some(chart) = read_chart(c, &row.chart_id, &actor.company_id).await? else {
            return Err(source_changed_conflict());
        };
        let Some(profile) = profile else {
            return Err(source_changed_conflict());
        };
        let accounts = read_totals(
            c,
            &actor.company_id,
            &row.chart_id,
            &snapshot.current.dates.start,
            &snapshot.current.dates.end,
        )
        .await?;
        let evidence = read_evidence(
            c,
            &actor.company_id,
            &row.chart_id,
            &snapshot.current.dates.end,
        )
        .await?;
        check_issue_fingerprint(
            &snapshot.source_fingerprint,
            &chart,
            &profile,
            &accounts,
            &evidence,
        )?;
        let (html, sha256) = issued_copy(&snapshot, row.edition);
        (Some(html), Some(sha256))
    } else {
        (None, None)
    };
    let next = decision.expected_version + 1;
    let result = DecidedStatementResult {
        id: package_id.to_owned(),
        status: status.to_owned(),
        version: next,
        edition: row.edition,
        sha256: sha256.clone(),
    };
    let request_hash = fingerprint(actor, &operation, package_id, &input_json);
    let values = vec![
        json!(status),
        json!(actor.user_id),
        json!(decision.reason),
        json!(now),
        html.clone().map_or(Value::Null, |value| json!(value)),
        sha256.clone().map_or(Value::Null, |value| json!(value)),
        json!(now),
        json!(package_id),
        json!(format!("statement-event-{}", command.as_str())),
        json!(package_id),
        json!(actor.company_id),
        json!(status),
        json!(actor.user_id),
        json!(next),
        json!(decision.reason),
        json!(command.as_str()),
        json!(now),
    ];
    commit(CommitParams {
        c,
        actor,
        kind: DECIDE_KIND,
        values,
        key: command,
        now,
        operation: &operation,
        record_id: package_id,
        request_hash: &request_hash,
        expected_rows: 2,
        result: &result,
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::finance_statement_package::{
        StatementDates, StatementNotesInput, StatementSet,
    };
    use erpx_platform_runtime_server::public::postgres::PgTransactionError;

    fn chart() -> ChartRow {
        ChartRow {
            id: "chart-1".to_owned(),
            name: "Main".to_owned(),
            base_currency: "THB".to_owned(),
            status: "active".to_owned(),
            company_name: "Acme".to_owned(),
        }
    }

    fn profile() -> ProfileRow {
        ProfileRow {
            id: "profile-1".to_owned(),
            version: 1,
            statutory_chart_id: "chart-1".to_owned(),
            fiscal_start_month: 1,
            effective_date: "2026-01-01".to_owned(),
            policy_evidence: "policy".to_owned(),
            eligibility_evidence: "eligible".to_owned(),
            inventory_policy: "fifo".to_owned(),
            depreciation_policy: "straight".to_owned(),
            tax_basis: "accrual".to_owned(),
        }
    }

    fn account(balance: i64) -> AccountRow {
        AccountRow {
            id: "a1".to_owned(),
            code: "1000".to_owned(),
            name: "Cash".to_owned(),
            category: "asset".to_owned(),
            currency: "THB".to_owned(),
            status: "active".to_owned(),
            balance_minor: balance,
            opening_minor: 0,
            income_minor: 0,
            owner_movements_minor: 0,
            closing_transfer_minor: 0,
        }
    }

    fn snapshot() -> StatementSnapshot {
        StatementSnapshot {
            standard: "TFRS for NPAEs (revised 2022)".to_owned(),
            certified: false,
            company: "Acme".to_owned(),
            chart: chart(),
            profile: profile(),
            current: StatementSet {
                dates: StatementDates {
                    start: "2026-01-01".to_owned(),
                    end: "2026-12-31".to_owned(),
                },
                ..Default::default()
            },
            comparative: StatementSet::default(),
            notes: StatementNotesInput::default(),
            source_fingerprint: source_fingerprint(&chart(), &profile(), &[account(100)], &[]),
            source_revision: 1,
            standards_source: StandardsSource {
                url: "https://acpro-std.tfac.or.th/standard/2/-NPAEs".to_owned(),
                effective_from: "2023-01-01".to_owned(),
                verified_on: "2026-10-03".to_owned(),
            },
        }
    }

    #[test]
    fn unchanged_sources_pass_issue_fingerprint() {
        let stored = source_fingerprint(&chart(), &profile(), &[account(100)], &[]);
        assert!(
            check_issue_fingerprint(&stored, &chart(), &profile(), &[account(100)], &[]).is_ok()
        );
    }

    #[test]
    fn changed_account_rejects_stale_issue() {
        let stored = source_fingerprint(&chart(), &profile(), &[account(100)], &[]);
        let error = check_issue_fingerprint(&stored, &chart(), &profile(), &[account(101)], &[])
            .unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref e) if e.code == "REPORTING_SOURCE_CHANGED"
        ));
    }

    #[test]
    fn changed_profile_policy_rejects_stale_issue() {
        let stored = source_fingerprint(&chart(), &profile(), &[account(100)], &[]);
        let mut changed = profile();
        changed.inventory_policy = "weighted-average".to_owned();
        let error =
            check_issue_fingerprint(&stored, &chart(), &changed, &[account(100)], &[]).unwrap_err();
        assert!(matches!(
            error,
            PgTransactionError::Business(ref e) if e.code == "REPORTING_SOURCE_CHANGED"
        ));
    }

    fn evidence(source_id: Option<String>) -> SourceLineRow {
        SourceLineRow {
            id: "journal-1".to_owned(),
            version: 1,
            entry_date: "2026-06-01".to_owned(),
            source_type: "journal".to_owned(),
            source_id,
            currency: "THB".to_owned(),
            fx_rate_micros: 1000000,
            line_id: "line-1".to_owned(),
            account_id: "a1".to_owned(),
            base_debit_minor: 100,
            base_credit_minor: 0,
            ordinal: 1,
        }
    }

    #[test]
    fn null_source_id_fingerprint_differs_from_populated() {
        let null_row = evidence(None);
        let populated_row = evidence(Some("src-1".to_owned()));
        assert!(
            serde_json::to_string(&null_row)
                .unwrap()
                .contains("\"source_id\":null")
        );
        assert!(
            serde_json::to_string(&populated_row)
                .unwrap()
                .contains("\"source_id\":\"src-1\"")
        );
        let null_fingerprint =
            source_fingerprint(&chart(), &profile(), &[account(100)], &[null_row.clone()]);
        assert_eq!(
            null_fingerprint,
            source_fingerprint(&chart(), &profile(), &[account(100)], &[null_row])
        );
        assert_ne!(
            null_fingerprint,
            source_fingerprint(&chart(), &profile(), &[account(100)], &[populated_row])
        );
    }

    #[test]
    fn issued_copy_checksum_is_stable_for_stored_snapshot() {
        let snap = snapshot();
        let (html, sha256) = issued_copy(&snap, 1);
        let (again_html, again_sha256) = issued_copy(&snap, 1);
        assert_eq!(html, again_html);
        assert_eq!(sha256, again_sha256);
        assert_eq!(sha256, sha256_hex(&html));
        assert_eq!(sha256.len(), 64);
        let (_, other_edition_sha256) = issued_copy(&snap, 2);
        assert_ne!(sha256, other_edition_sha256);
    }
}
