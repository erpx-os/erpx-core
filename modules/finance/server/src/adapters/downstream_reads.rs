//! Owner-local signed reads for the nested Finance payments list, financial
//! statements and trial balance (`GET /finance/payments`,
//! `GET /finance/statements`, `GET /finance/trial-balance`).
//!
//! These execute the existing `native_finance_read_sql` plans natively on the
//! caller's `PgConnection` instead of returning SQL for a TypeScript caller to
//! bind. The plan SQL text is reused verbatim; only the `?` placeholders are
//! renumbered to Postgres `$n` form. The caller owns the Holding transaction,
//! the `finance.read` authorisation and the purchase witness; [`ReadFacts`]
//! carries those already-decided facts so composition stays a thin mount.
//!
//! The payments list is company-scoped with a `LIMIT` only, exactly like the
//! TypeScript `listPayments` chain (no branch/department filter in SQL; scope
//! is the authorised Company). Statements resolve an optional period to its
//! dates, resolve the ledger (single-chart default, explicit chart required
//! when several exist) and aggregate three trial-balance row sets, mirroring
//! `application/finance-reads.ts` `statements`/`trialBalance`. The
//! trial-balance read instead binds a supplied period into the same plan
//! after an existence check, exactly like the TypeScript `trialBalance`
//! entry point behind `route.ts:211` (no date override; `excludeYearClose`
//! is not a route option, so the route-shaped read stays `false` while
//! [`read_trial_balance_excluding_year_close`] is the downstream variant
//! the records income leg mounts).
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection};

use super::native_finance_read_sql::{
    FINANCE_RD_INVOICE_TRIAL_BALANCE, RD_INVOICE_CHART_EXISTS, RD_INVOICE_PERIOD_DATES,
    RD_INVOICE_PERIOD_EXISTS, RD_INVOICE_REPORT_CHARTS, RD_INVOICE2_PAYMENTS, read_statement,
};

type Error = PgTransactionError<BusinessError>;

/// Facts the caller (composition) already proved. `purchased` is capability
/// specific: `finance.banking` for the payments list, `finance.accounting`
/// for statements, matching the TypeScript `purchasedFinanceRead` call sites.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadFacts {
    pub has_permission: bool,
    pub purchased: bool,
    pub enforcement_disabled: bool,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentsListQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct StatementsQuery {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_date: Option<String>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Query for `GET /finance/trial-balance`, mirroring `route.ts:211`
/// (`trialBalance(actor, periodId, chartId, dates)` with no options):
/// `excludeYearClose` is not a route parameter and stays `false` there.
/// Downstream (non-route) callers may set it — the TypeScript
/// `options.excludeYearClose` — as records does for its income leg;
/// [`read_trial_balance_excluding_year_close`] forces it `true`.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct TrialBalanceQuery {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub period_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chart_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_date: Option<String>,
    #[serde(skip_serializing_if = "is_false")]
    pub exclude_year_close: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReportDates {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BalanceSheet {
    pub assets: String,
    pub liabilities: String,
    pub equity: String,
    pub recorded_equity: String,
    pub unclosed_profit: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfitAndLoss {
    pub revenue: String,
    pub expenses: String,
    pub other_income: String,
    pub other_expenses: String,
    pub net_profit: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Statements {
    pub dates: ReportDates,
    pub balance_sheet: BalanceSheet,
    pub profit_and_loss: ProfitAndLoss,
    pub trial_balance: Vec<Value>,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_DOWNSTREAM_READ_UNAVAILABLE",
        "The finance read is unavailable.",
    )
    .into()
}

fn forbidden(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message).into()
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

/// Snapshot lock for the tables both reads scan. Shared mode matches the
/// sibling owner reads: no writer ownership is taken.
pub async fn lock_downstream_read_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_payments,finance_parties,finance_charts,finance_periods,\
         finance_journals,finance_journal_lines,finance_accounts IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

fn valid_company(company: &str) -> Result<(), Error> {
    if company.is_empty() || company.len() > 200 {
        return Err(unavailable());
    }
    Ok(())
}

/// Route/authorizer permission first, then the purchase gate. When package
/// enforcement is disabled the purchase fact is ignored, exactly like
/// `purchasedFinanceRead` in the TypeScript adapter.
fn authorize_read(facts: &ReadFacts) -> Result<(), Error> {
    if !facts.has_permission {
        return Err(forbidden(
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        ));
    }
    if !facts.enforcement_disabled && !facts.purchased {
        return Err(forbidden(
            "PACKAGE_REQUIRED",
            "An accounting product or included foundation is required.",
        ));
    }
    Ok(())
}

/// Payments list gate (`finance.banking` purchase).
pub fn payments_list_authorized(facts: &ReadFacts) -> Result<(), Error> {
    authorize_read(facts)
}

/// Statements gate (`finance.accounting` purchase).
pub fn statements_authorized(facts: &ReadFacts) -> Result<(), Error> {
    authorize_read(facts)
}

/// Trial-balance gate (`finance.accounting` purchase), the same witness the
/// TypeScript route-side `purchasedFinanceRead` defaults to for statements
/// and trial balance alike.
pub fn trial_balance_authorized(facts: &ReadFacts) -> Result<(), Error> {
    authorize_read(facts)
}

/// TypeScript clamps with `Math.max(1, Math.min(limit, 100))`.
fn clamped_limit(limit: i64) -> i64 {
    limit.clamp(1, 100)
}

/// Renumber plan `?` placeholders to Postgres `$n`. The plans used here carry
/// no `?` inside string literals, so a positional rewrite is exact.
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

fn parse(value: String) -> Result<Value, Error> {
    serde_json::from_str(&value).map_err(|_| unavailable())
}

/// Execute a plan whose binds are all text (or null). Booleans/dates ride the
/// plan's own `::boolean`/`::date` casts from text binds.
async fn json_rows(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Vec<Value>, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    let sql = format!(
        "SELECT to_jsonb(t)::text FROM ({}) t",
        postgres_sql(plan.sql)
    );
    let mut statement = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        statement = statement.bind(*bind);
    }
    statement
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .map(parse)
        .collect()
}

/// Payments list (`finance_rd_invoice2_payments`): newest payments first,
/// `LIMIT` clamped to 1..=100, defaulting to 100 like the route.
pub async fn read_payments_list(
    c: &mut PgConnection,
    company: &str,
    facts: &ReadFacts,
    query: &PaymentsListQuery,
) -> Result<Vec<Value>, Error> {
    serializable(c).await?;
    valid_company(company)?;
    payments_list_authorized(facts)?;
    let plan = read_statement(RD_INVOICE2_PAYMENTS).ok_or_else(unavailable)?;
    let sql = format!(
        "SELECT to_jsonb(t)::text FROM ({}) t",
        postgres_sql(plan.sql)
    );
    let limit = clamped_limit(query.limit.unwrap_or(100));
    sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .bind(limit)
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .map(parse)
        .collect()
}

fn valid_date_shape(value: &str) -> bool {
    value.len() == 10
        && value.as_bytes()[4] == b'-'
        && value.as_bytes()[7] == b'-'
        && value
            .bytes()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
}

fn valid_calendar_date(value: &str) -> bool {
    if !valid_date_shape(value) {
        return false;
    }
    let year = value[0..4].parse::<i32>().ok();
    let month = value[5..7].parse::<usize>().ok();
    let day = value[8..10].parse::<u32>().ok();
    let (Some(year), Some(month), Some(day)) = (year, month, day) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    (1..=12).contains(&month) && day >= 1 && day <= days[month - 1]
}

fn invalid_dates() -> Error {
    BusinessError::invalid(
        "FINANCE_STATEMENTS_QUERY_INVALID",
        "Use valid report dates.",
    )
    .into()
}

fn invalid_trial_balance_dates() -> Error {
    BusinessError::invalid(
        "FINANCE_TRIAL_BALANCE_QUERY_INVALID",
        "Use valid report dates.",
    )
    .into()
}

fn period_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "PERIOD_NOT_FOUND",
        "Report period not found in this Company.",
    )
    .into()
}

/// Empty query values count as omitted, matching the TypeScript
/// `search.get(...) ?? undefined` route reads plus the `value || null`
/// binds in the trial-rows adapter.
fn present(value: &Option<String>) -> Option<&str> {
    value.as_deref().filter(|value| !value.is_empty())
}

/// Mirrors `reportDateSchema.parse` in the TypeScript `trialBalance`:
/// calendar-valid optional dates with start not after end. Unlike
/// `statements`, a period does not replace these dates here; the period id
/// is existence-checked and bound into the trial SQL as its own filter.
fn trial_balance_dates(query: &TrialBalanceQuery) -> Result<ReportDates, Error> {
    let start_date = present(&query.start_date).map(ToOwned::to_owned);
    let end_date = present(&query.end_date).map(ToOwned::to_owned);
    for value in [&start_date, &end_date] {
        if let Some(value) = value {
            if !valid_calendar_date(value) {
                return Err(invalid_trial_balance_dates());
            }
        }
    }
    if let (Some(start), Some(end)) = (&start_date, &end_date) {
        if start > end {
            return Err(invalid_trial_balance_dates());
        }
    }
    Ok(ReportDates {
        start_date,
        end_date,
    })
}

/// A supplied period must exist in the Company (the TypeScript
/// `reportPeriod` guard in `trialBalance`).
fn ensure_period_found(requested: Option<&str>, exists: bool) -> Result<(), Error> {
    if requested.is_some() && !exists {
        return Err(period_not_found());
    }
    Ok(())
}

/// `reportDateSchema.parse` for the statements query: calendar-valid
/// optional dates with start not after end (the schema refine). The
/// TypeScript `statements` runs this before `reportPeriodDates`, so a
/// validation failure wins over an unknown period.
fn validate_statement_query_dates(query: &StatementsQuery) -> Result<(), Error> {
    for value in [&query.start_date, &query.end_date] {
        if let Some(value) = value {
            if !valid_calendar_date(value) {
                return Err(invalid_dates());
            }
        }
    }
    if let (Some(start), Some(end)) = (&query.start_date, &query.end_date) {
        if start > end {
            return Err(invalid_dates());
        }
    }
    Ok(())
}

/// Mirrors `reportDateSchema.parse` followed by the period override in
/// `statements`: query dates are validated first, then a resolved period
/// replaces them; an unknown period is a 404. An empty period id counts
/// as omitted, matching the TypeScript `if (periodId)` guard.
fn resolve_dates(
    query: &StatementsQuery,
    period: Option<(String, String)>,
) -> Result<ReportDates, Error> {
    validate_statement_query_dates(query)?;
    if present(&query.period_id).is_some() {
        let (start_date, end_date) = period.ok_or_else(period_not_found)?;
        return Ok(ReportDates {
            start_date: Some(start_date),
            end_date: Some(end_date),
        });
    }
    Ok(ReportDates {
        start_date: query.start_date.clone(),
        end_date: query.end_date.clone(),
    })
}

/// Mirrors the chart selection in `trialBalance`: an explicit chart must
/// exist in the Company; without one, several charts require an explicit
/// choice and zero/one chart falls through (one chart is the default, none
/// means the unfiltered trial rows).
fn resolve_chart(requested: Option<&str>, chart_ids: &[String]) -> Result<Option<String>, Error> {
    if let Some(requested) = requested {
        if chart_ids.iter().any(|id| id == requested) {
            return Ok(Some(requested.to_owned()));
        }
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "CHART_NOT_FOUND",
            "Ledger not found in this Company.",
        )
        .into());
    }
    match chart_ids.len() {
        0 => Ok(None),
        1 => Ok(Some(chart_ids[0].clone())),
        _ => Err(BusinessError::invalid(
            "CHART_REQUIRED",
            "Select a ledger explicitly when the Company has multiple ledgers, including archived ledgers.",
        )
        .into()),
    }
}

async fn chart_ids(c: &mut PgConnection, company: &str) -> Result<Vec<String>, Error> {
    let rows = json_rows(c, RD_INVOICE_REPORT_CHARTS, &[Some(company)]).await?;
    Ok(rows
        .iter()
        .filter_map(|row| row.get("id").and_then(Value::as_str).map(ToOwned::to_owned))
        .collect())
}

async fn chart_exists(c: &mut PgConnection, company: &str, chart_id: &str) -> Result<bool, Error> {
    let rows = json_rows(c, RD_INVOICE_CHART_EXISTS, &[Some(chart_id), Some(company)]).await?;
    Ok(!rows.is_empty())
}

async fn period_dates(
    c: &mut PgConnection,
    company: &str,
    period_id: &str,
) -> Result<Option<(String, String)>, Error> {
    let rows = json_rows(
        c,
        RD_INVOICE_PERIOD_DATES,
        &[Some(period_id), Some(company)],
    )
    .await?;
    Ok(rows.first().and_then(|row| {
        let start = row.get("start_date")?.as_str()?;
        let end = row.get("end_date")?.as_str()?;
        Some((start.to_owned(), end.to_owned()))
    }))
}

async fn period_exists(
    c: &mut PgConnection,
    company: &str,
    period_id: &str,
) -> Result<bool, Error> {
    let rows = json_rows(
        c,
        RD_INVOICE_PERIOD_EXISTS,
        &[Some(period_id), Some(company)],
    )
    .await?;
    Ok(!rows.is_empty())
}

/// Exact TypeScript bind order for the trial-balance plan: company,
/// period (twice), exclude-year-close, chart (twice), from (twice),
/// to (twice).
fn trial_binds<'a>(
    company: &'a str,
    period_id: Option<&'a str>,
    chart_id: Option<&'a str>,
    dates: &'a ReportDates,
    exclude_year_close: bool,
) -> [Option<&'a str>; 10] {
    let from = dates.start_date.as_deref();
    let to = dates.end_date.as_deref();
    let exclude = if exclude_year_close { "true" } else { "false" };
    [
        Some(company),
        period_id,
        period_id,
        Some(exclude),
        chart_id,
        chart_id,
        from,
        from,
        to,
        to,
    ]
}

/// Trial rows on the `finance_rd_invoice_trial_balance` plan. Statements
/// calls it three times with period `None`; `read_trial_balance` binds
/// the supplied period.
async fn trial_rows(
    c: &mut PgConnection,
    company: &str,
    period_id: Option<&str>,
    chart_id: Option<&str>,
    dates: &ReportDates,
    exclude_year_close: bool,
) -> Result<Vec<Value>, Error> {
    let binds = trial_binds(company, period_id, chart_id, dates, exclude_year_close);
    json_rows(c, FINANCE_RD_INVOICE_TRIAL_BALANCE, &binds).await
}

fn minor_to_decimal(minor: i64) -> String {
    let value = i128::from(minor);
    let sign = if value < 0 { "-" } else { "" };
    let absolute = value.unsigned_abs();
    format!("{sign}{}.{:02}", absolute / 100, absolute % 100)
}

fn row_minor(row: &Value, field: &str) -> i64 {
    row.get(field).and_then(Value::as_i64).unwrap_or(0)
}

/// Sum of `debit - credit` minor units for one account category, before any
/// decimal rendering (the TypeScript `category` reducer).
fn category_balance_minor(rows: &[Value], category: &str) -> i64 {
    rows.iter()
        .filter(|row| row.get("category").and_then(Value::as_str) == Some(category))
        .map(|row| row_minor(row, "debit") - row_minor(row, "credit"))
        .sum()
}

/// Render trial rows like the TypeScript `trialBalance` mapping: minor
/// integers become decimal strings and `balance` is debit minus credit.
fn with_trial_amounts(rows: &[Value]) -> Vec<Value> {
    rows.iter()
        .map(|row| {
            let debit = row_minor(row, "debit");
            let credit = row_minor(row, "credit");
            let mut rendered = row.clone();
            if let Value::Object(object) = &mut rendered {
                object.insert("debit".into(), json!(minor_to_decimal(debit)));
                object.insert("credit".into(), json!(minor_to_decimal(credit)));
                object.insert("balance".into(), json!(minor_to_decimal(debit - credit)));
            }
            rendered
        })
        .collect()
}

/// Profit-and-loss leg over the year-close-excluded trial rows (raw
/// minor-integer `debit`/`credit`). Field formulas mirror the TypeScript
/// `statements` composition exactly.
fn profit_and_loss(income: &[Value]) -> ProfitAndLoss {
    let net_profit = -category_balance_minor(income, "revenue")
        - category_balance_minor(income, "expense")
        - category_balance_minor(income, "other_income")
        - category_balance_minor(income, "other_expense");
    ProfitAndLoss {
        revenue: minor_to_decimal(-category_balance_minor(income, "revenue")),
        expenses: minor_to_decimal(category_balance_minor(income, "expense")),
        other_income: minor_to_decimal(-category_balance_minor(income, "other_income")),
        other_expenses: minor_to_decimal(category_balance_minor(income, "other_expense")),
        net_profit: minor_to_decimal(net_profit),
    }
}

/// Pure aggregation behind `statements`: balance sheet from the cumulative
/// rows, profit and loss from the year-close-excluded rows. Field formulas
/// mirror `finance-reads.ts` exactly, including the unclosed-profit equity
/// adjustment.
fn build_statements(
    dates: ReportDates,
    trial: &[Value],
    balance: &[Value],
    income: &[Value],
) -> Statements {
    let recorded_equity = -category_balance_minor(balance, "equity");
    let unclosed_profit = -category_balance_minor(balance, "revenue")
        - category_balance_minor(balance, "other_income")
        - category_balance_minor(balance, "expense")
        - category_balance_minor(balance, "other_expense");
    Statements {
        dates,
        balance_sheet: BalanceSheet {
            assets: minor_to_decimal(category_balance_minor(balance, "asset")),
            liabilities: minor_to_decimal(-category_balance_minor(balance, "liability")),
            equity: minor_to_decimal(recorded_equity + unclosed_profit),
            recorded_equity: minor_to_decimal(recorded_equity),
            unclosed_profit: minor_to_decimal(unclosed_profit),
        },
        profit_and_loss: profit_and_loss(income),
        trial_balance: with_trial_amounts(trial),
    }
}

/// Financial statements for one Company: period dates (when a period is
/// selected), ledger resolution, then the three trial row sets the TypeScript
/// `statements` composes. `balance` is cumulative to the end date;
/// `income` excludes year-close journals.
pub async fn read_statements(
    c: &mut PgConnection,
    company: &str,
    facts: &ReadFacts,
    query: &StatementsQuery,
) -> Result<Statements, Error> {
    serializable(c).await?;
    valid_company(company)?;
    statements_authorized(facts)?;
    validate_statement_query_dates(query)?;
    let period = match present(&query.period_id) {
        Some(period_id) => period_dates(c, company, period_id).await?,
        None => None,
    };
    let dates = resolve_dates(query, period)?;
    let charts = chart_ids(c, company).await?;
    let chart_id = resolve_chart(present(&query.chart_id), &charts)?;
    if let Some(chart_id) = &chart_id {
        if !chart_exists(c, company, chart_id).await? {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "CHART_NOT_FOUND",
                "Ledger not found in this Company.",
            )
            .into());
        }
    }
    let trial = trial_rows(c, company, None, chart_id.as_deref(), &dates, false).await?;
    let cumulative = ReportDates {
        start_date: None,
        end_date: dates.end_date.clone(),
    };
    let balance = trial_rows(c, company, None, chart_id.as_deref(), &cumulative, false).await?;
    let income = trial_rows(c, company, None, chart_id.as_deref(), &dates, true).await?;
    Ok(build_statements(dates, &trial, &balance, &income))
}

/// Trial balance for one Company on the `finance_rd_invoice_trial_balance`
/// plan. Checks run permission, then purchase, then dates, then chart
/// resolution and existence, then period existence — the TypeScript guard
/// order. Rows render debit/credit/balance as scale-two decimal strings.
async fn read_trial_balance_with_exclude(
    c: &mut PgConnection,
    company: &str,
    facts: &ReadFacts,
    query: &TrialBalanceQuery,
    exclude_year_close: bool,
) -> Result<Vec<Value>, Error> {
    serializable(c).await?;
    valid_company(company)?;
    trial_balance_authorized(facts)?;
    let dates = trial_balance_dates(query)?;
    let charts = chart_ids(c, company).await?;
    let chart_id = resolve_chart(present(&query.chart_id), &charts)?;
    if let Some(chart_id) = &chart_id {
        if !chart_exists(c, company, chart_id).await? {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "CHART_NOT_FOUND",
                "Ledger not found in this Company.",
            )
            .into());
        }
    }
    let period_id = present(&query.period_id);
    if let Some(period_id) = period_id {
        let exists = period_exists(c, company, period_id).await?;
        ensure_period_found(Some(period_id), exists)?;
    }
    let rows = trial_rows(
        c,
        company,
        period_id,
        chart_id.as_deref(),
        &dates,
        exclude_year_close,
    )
    .await?;
    Ok(with_trial_amounts(&rows))
}

/// Trial balance for one Company: the route-shaped counterpart of the
/// TypeScript `trialBalance` entry point (`route.ts:211`). Honours
/// `query.exclude_year_close` (default `false`, so the route-shaped read
/// is unchanged); downstream callers that need the flag unconditionally
/// use [`read_trial_balance_excluding_year_close`].
pub async fn read_trial_balance(
    c: &mut PgConnection,
    company: &str,
    facts: &ReadFacts,
    query: &TrialBalanceQuery,
) -> Result<Vec<Value>, Error> {
    read_trial_balance_with_exclude(c, company, facts, query, query.exclude_year_close).await
}

/// Exclude-year-close variant of [`read_trial_balance`]: the TypeScript
/// `trialBalance(..., { excludeYearClose: true })` counterpart used by the
/// records income leg (`record-details.ts:278,301`) and by `statements`
/// for its profit-and-loss rows. Forces the flag `true` regardless of
/// `query.exclude_year_close`; every other check, failure and decimal
/// rendering is identical to [`read_trial_balance`]. The plan then drops
/// `fiscal_close` journals and their `book_projection` follow-ups.
pub async fn read_trial_balance_excluding_year_close(
    c: &mut PgConnection,
    company: &str,
    facts: &ReadFacts,
    query: &TrialBalanceQuery,
) -> Result<Vec<Value>, Error> {
    read_trial_balance_with_exclude(c, company, facts, query, true).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn err_code(result: &Result<(), Error>) -> String {
        match result {
            Ok(()) => "OK".into(),
            Err(PgTransactionError::Business(error)) => error.code.to_string(),
            Err(PgTransactionError::Persistence(_)) => "PERSISTENCE".into(),
        }
    }

    fn granted() -> ReadFacts {
        ReadFacts {
            has_permission: true,
            purchased: true,
            enforcement_disabled: false,
        }
    }

    #[test]
    fn plans_are_reused_with_expected_binds() {
        for (kind, binds) in [
            (RD_INVOICE2_PAYMENTS, 2),
            (FINANCE_RD_INVOICE_TRIAL_BALANCE, 10),
            (RD_INVOICE_REPORT_CHARTS, 1),
            (RD_INVOICE_CHART_EXISTS, 2),
            (RD_INVOICE_PERIOD_DATES, 2),
            (RD_INVOICE_PERIOD_EXISTS, 2),
        ] {
            let plan = read_statement(kind).unwrap_or_else(|| panic!("missing plan {kind}"));
            assert_eq!(plan.bind_count, binds, "bind count for {kind}");
            assert_eq!(plan.scope, "holding", "scope for {kind}");
        }
    }

    #[test]
    fn postgres_conversion_renumbers_every_placeholder() {
        let payments = postgres_sql(read_statement(RD_INVOICE2_PAYMENTS).unwrap().sql);
        assert!(
            payments.contains("$1") && payments.contains("$2"),
            "{payments}"
        );
        assert!(!payments.contains('?'), "{payments}");
        let trial = postgres_sql(
            read_statement(FINANCE_RD_INVOICE_TRIAL_BALANCE)
                .unwrap()
                .sql,
        );
        assert!(trial.contains("$10"), "{trial}");
        assert!(!trial.contains('?'), "{trial}");
    }

    #[test]
    fn payments_limit_clamps_like_typescript() {
        assert_eq!(clamped_limit(-5), 1);
        assert_eq!(clamped_limit(0), 1);
        assert_eq!(clamped_limit(50), 50);
        assert_eq!(clamped_limit(100), 100);
        assert_eq!(clamped_limit(500), 100);
    }

    #[test]
    fn authorization_requires_permission_then_purchase() {
        let no_permission = ReadFacts {
            has_permission: false,
            ..granted()
        };
        assert_eq!(
            err_code(&payments_list_authorized(&no_permission)),
            "FINANCE_PERMISSION_REQUIRED"
        );
        let unpurchased = ReadFacts {
            purchased: false,
            ..granted()
        };
        assert_eq!(
            err_code(&payments_list_authorized(&unpurchased)),
            "PACKAGE_REQUIRED"
        );
        assert_eq!(
            err_code(&statements_authorized(&unpurchased)),
            "PACKAGE_REQUIRED"
        );
        let enforcement_off = ReadFacts {
            purchased: false,
            enforcement_disabled: true,
            ..granted()
        };
        assert!(payments_list_authorized(&enforcement_off).is_ok());
        assert!(statements_authorized(&enforcement_off).is_ok());
        assert!(payments_list_authorized(&granted()).is_ok());
        assert!(statements_authorized(&granted()).is_ok());
    }

    #[test]
    fn chart_resolution_matches_trial_balance_scope() {
        let one = vec!["chart-a".to_owned()];
        assert_eq!(
            resolve_chart(Some("chart-a"), &one).unwrap(),
            Some("chart-a".to_owned())
        );
        assert_eq!(
            err_code(&resolve_chart(Some("chart-x"), &one).map(|_| ())),
            "CHART_NOT_FOUND"
        );
        let two = vec!["chart-a".to_owned(), "chart-b".to_owned()];
        assert_eq!(
            err_code(&resolve_chart(None, &two).map(|_| ())),
            "CHART_REQUIRED"
        );
        assert_eq!(
            resolve_chart(None, &one).unwrap(),
            Some("chart-a".to_owned())
        );
        assert_eq!(resolve_chart(None, &[]).unwrap(), None);
    }

    #[test]
    fn date_resolution_validates_then_period_overrides() {
        let query = StatementsQuery {
            period_id: Some("period-1".into()),
            start_date: Some("2026-01-01".into()),
            end_date: Some("2026-01-31".into()),
            ..StatementsQuery::default()
        };
        let resolved =
            resolve_dates(&query, Some(("2026-02-01".into(), "2026-02-28".into()))).unwrap();
        assert_eq!(resolved.start_date.as_deref(), Some("2026-02-01"));
        assert_eq!(resolved.end_date.as_deref(), Some("2026-02-28"));
        assert_eq!(
            err_code(&resolve_dates(&query, None).map(|_| ())),
            "PERIOD_NOT_FOUND"
        );

        let plain = StatementsQuery {
            start_date: Some("2026-03-01".into()),
            ..StatementsQuery::default()
        };
        assert_eq!(
            resolve_dates(&plain, None).unwrap().start_date.as_deref(),
            Some("2026-03-01")
        );
        let invalid = StatementsQuery {
            start_date: Some("2026-02-30".into()),
            ..StatementsQuery::default()
        };
        assert_eq!(
            err_code(&resolve_dates(&invalid, None).map(|_| ())),
            "FINANCE_STATEMENTS_QUERY_INVALID"
        );
    }

    #[test]
    fn statements_dates_refine_rejects_reversed_and_empty_period_is_omitted() {
        // `reportDateSchema` refine: start after end fails the parse, so it
        // wins over both the period override and the period 404.
        let reversed = StatementsQuery {
            period_id: Some("period-1".into()),
            start_date: Some("2026-02-01".into()),
            end_date: Some("2026-01-31".into()),
            ..StatementsQuery::default()
        };
        assert_eq!(
            err_code(&validate_statement_query_dates(&reversed)),
            "FINANCE_STATEMENTS_QUERY_INVALID"
        );
        assert_eq!(
            err_code(
                &resolve_dates(&reversed, Some(("2026-03-01".into(), "2026-03-31".into())),)
                    .map(|_| ())
            ),
            "FINANCE_STATEMENTS_QUERY_INVALID"
        );
        assert_eq!(
            err_code(&resolve_dates(&reversed, None).map(|_| ())),
            "FINANCE_STATEMENTS_QUERY_INVALID"
        );
        // An empty period id is falsy in the TypeScript `if (periodId)`
        // guard: no lookup, no override, query dates stand.
        let empty_period = StatementsQuery {
            period_id: Some(String::new()),
            start_date: Some("2026-01-01".into()),
            ..StatementsQuery::default()
        };
        let resolved = resolve_dates(&empty_period, None).unwrap();
        assert_eq!(resolved.start_date.as_deref(), Some("2026-01-01"));
        assert_eq!(present(&empty_period.chart_id), None);
    }

    fn row(category: &str, debit: i64, credit: i64) -> Value {
        json!({"category": category, "debit": debit, "credit": credit})
    }

    #[test]
    fn statements_aggregation_matches_typescript_formulas() {
        let trial = vec![json!({
            "id": "a1", "code": "1000", "name": "Cash", "category": "asset",
            "debit": 100000, "credit": 0
        })];
        let balance = vec![
            row("asset", 100000, 0),
            row("liability", 0, 40000),
            row("equity", 0, 60000),
            row("revenue", 0, 20000),
            row("expense", 5000, 0),
        ];
        let income = vec![
            row("revenue", 0, 30000),
            row("expense", 12000, 0),
            row("other_income", 0, 1000),
            row("other_expense", 500, 0),
        ];
        let statements = build_statements(ReportDates::default(), &trial, &balance, &income);
        assert_eq!(statements.balance_sheet.assets, "1000.00");
        assert_eq!(statements.balance_sheet.liabilities, "400.00");
        assert_eq!(statements.balance_sheet.recorded_equity, "600.00");
        assert_eq!(statements.balance_sheet.unclosed_profit, "150.00");
        assert_eq!(statements.balance_sheet.equity, "750.00");
        assert_eq!(statements.profit_and_loss.revenue, "300.00");
        assert_eq!(statements.profit_and_loss.expenses, "120.00");
        assert_eq!(statements.profit_and_loss.other_income, "10.00");
        assert_eq!(statements.profit_and_loss.other_expenses, "5.00");
        assert_eq!(statements.profit_and_loss.net_profit, "185.00");
        let rendered = &statements.trial_balance[0];
        assert_eq!(rendered["debit"], json!("1000.00"));
        assert_eq!(rendered["credit"], json!("0.00"));
        assert_eq!(rendered["balance"], json!("1000.00"));
    }

    #[test]
    fn minor_decimals_render_at_scale_two() {
        assert_eq!(minor_to_decimal(0), "0.00");
        assert_eq!(minor_to_decimal(5), "0.05");
        assert_eq!(minor_to_decimal(-5), "-0.05");
        assert_eq!(minor_to_decimal(100000), "1000.00");
        assert_eq!(minor_to_decimal(-123456), "-1234.56");
    }

    #[test]
    fn trial_balance_authorization_requires_permission_then_purchase() {
        let no_permission = ReadFacts {
            has_permission: false,
            ..granted()
        };
        assert_eq!(
            err_code(&trial_balance_authorized(&no_permission)),
            "FINANCE_PERMISSION_REQUIRED"
        );
        let unpurchased = ReadFacts {
            purchased: false,
            ..granted()
        };
        assert_eq!(
            err_code(&trial_balance_authorized(&unpurchased)),
            "PACKAGE_REQUIRED"
        );
        let enforcement_off = ReadFacts {
            purchased: false,
            enforcement_disabled: true,
            ..granted()
        };
        assert!(trial_balance_authorized(&enforcement_off).is_ok());
        assert!(trial_balance_authorized(&granted()).is_ok());
    }

    #[test]
    fn trial_balance_dates_validate_calendar_order_and_empty() {
        let query = TrialBalanceQuery {
            start_date: Some("2026-01-01".into()),
            end_date: Some("2026-01-31".into()),
            ..TrialBalanceQuery::default()
        };
        let dates = trial_balance_dates(&query).unwrap();
        assert_eq!(dates.start_date.as_deref(), Some("2026-01-01"));
        assert_eq!(dates.end_date.as_deref(), Some("2026-01-31"));

        let bad_calendar = TrialBalanceQuery {
            start_date: Some("2026-02-30".into()),
            ..TrialBalanceQuery::default()
        };
        assert_eq!(
            err_code(&trial_balance_dates(&bad_calendar).map(|_| ())),
            "FINANCE_TRIAL_BALANCE_QUERY_INVALID"
        );
        let reversed = TrialBalanceQuery {
            start_date: Some("2026-02-01".into()),
            end_date: Some("2026-01-31".into()),
            ..TrialBalanceQuery::default()
        };
        assert_eq!(
            err_code(&trial_balance_dates(&reversed).map(|_| ())),
            "FINANCE_TRIAL_BALANCE_QUERY_INVALID"
        );

        let empty = Some(String::new());
        assert_eq!(present(&empty), None);
        let present_value = Some("chart-a".to_owned());
        assert_eq!(present(&present_value), Some("chart-a"));
        let blank = TrialBalanceQuery {
            start_date: empty.clone(),
            ..TrialBalanceQuery::default()
        };
        assert_eq!(trial_balance_dates(&blank).unwrap().start_date, None);
    }

    #[test]
    fn trial_balance_period_must_exist_when_supplied() {
        assert_eq!(
            err_code(&ensure_period_found(Some("period-1"), false)),
            "PERIOD_NOT_FOUND"
        );
        assert!(ensure_period_found(Some("period-1"), true).is_ok());
        assert!(ensure_period_found(None, false).is_ok());
        let not_found: Result<(), Error> = Err(period_not_found());
        assert_eq!(err_code(&not_found), "PERIOD_NOT_FOUND");
    }

    #[test]
    fn trial_balance_rendering_converts_minor_and_keeps_category() {
        let rows = vec![
            json!({
                "id": "a1", "code": "1000", "name": "Cash", "category": "asset",
                "debit": 150050, "credit": 50025, "balance": "999"
            }),
            json!({
                "id": "r1", "code": "4000", "name": "Revenue", "category": "revenue",
                "debit": 0, "credit": 5
            }),
        ];
        let rendered = with_trial_amounts(&rows);
        assert_eq!(rendered[0]["id"], json!("a1"));
        assert_eq!(rendered[0]["code"], json!("1000"));
        assert_eq!(rendered[0]["category"], json!("asset"));
        assert_eq!(rendered[0]["debit"], json!("1500.50"));
        assert_eq!(rendered[0]["credit"], json!("500.25"));
        assert_eq!(rendered[0]["balance"], json!("1000.25"));
        assert_eq!(rendered[1]["category"], json!("revenue"));
        assert_eq!(rendered[1]["balance"], json!("-0.05"));
        assert!(with_trial_amounts(&[]).is_empty());
    }

    #[test]
    fn trial_binds_match_typescript_order_for_both_exclude_flags() {
        let dates = ReportDates {
            start_date: Some("2026-01-01".into()),
            end_date: Some("2026-01-31".into()),
        };
        let included = trial_binds("co-1", Some("period-1"), Some("chart-1"), &dates, false);
        assert_eq!(
            included,
            [
                Some("co-1"),
                Some("period-1"),
                Some("period-1"),
                Some("false"),
                Some("chart-1"),
                Some("chart-1"),
                Some("2026-01-01"),
                Some("2026-01-01"),
                Some("2026-01-31"),
                Some("2026-01-31"),
            ]
        );
        let excluded = trial_binds("co-1", Some("period-1"), Some("chart-1"), &dates, true);
        assert_eq!(excluded[3], Some("true"));
        for index in [0, 1, 2, 4, 5, 6, 7, 8, 9] {
            assert_eq!(excluded[index], included[index], "bind {index}");
        }
        let empty_dates = ReportDates::default();
        let bare = trial_binds("co-1", None, None, &empty_dates, true);
        assert_eq!(
            bare,
            [
                Some("co-1"),
                None,
                None,
                Some("true"),
                None,
                None,
                None,
                None,
                None,
                None,
            ]
        );
    }

    #[test]
    fn trial_balance_query_exclude_flag_defaults_false_and_round_trips() {
        let plain: TrialBalanceQuery = serde_json::from_str(r#"{"periodId":"p1"}"#).unwrap();
        assert!(!plain.exclude_year_close);
        assert_eq!(plain.period_id.as_deref(), Some("p1"));
        let rendered = serde_json::to_value(&plain).unwrap();
        assert!(
            rendered.get("excludeYearClose").is_none(),
            "default false keeps the previous wire shape: {rendered}"
        );

        let excluded: TrialBalanceQuery =
            serde_json::from_str(r#"{"excludeYearClose":true}"#).unwrap();
        assert!(excluded.exclude_year_close);
        let rendered = serde_json::to_value(&excluded).unwrap();
        assert_eq!(rendered["excludeYearClose"], json!(true));
    }

    fn rendered_balance_minor(row: &Value) -> i64 {
        let text = row["balance"].as_str().unwrap();
        let (sign, text) = match text.strip_prefix('-') {
            Some(rest) => (-1i64, rest),
            None => (1, text),
        };
        let mut parts = text.split('.');
        let whole: i64 = parts.next().unwrap().parse().unwrap();
        let fraction: i64 = parts.next().unwrap().parse().unwrap();
        sign * (whole * 100 + fraction)
    }

    #[test]
    fn income_leg_aggregation_matches_statements_profit_and_loss() {
        let income = vec![
            row("revenue", 0, 30000),
            row("expense", 12000, 0),
            row("other_income", 0, 1000),
            row("other_expense", 500, 0),
        ];
        let statements = build_statements(ReportDates::default(), &[], &[], &income);
        // The extracted income-leg helper is the one `read_statements` uses.
        assert_eq!(profit_and_loss(&income), statements.profit_and_loss);
        // Aggregating the rendered exclude-year-close rows the TypeScript
        // way (decimal balance back to minor, per category) agrees too.
        let rendered = with_trial_amounts(&income);
        let category = |name: &str| -> i64 {
            rendered
                .iter()
                .filter(|item| item["category"].as_str() == Some(name))
                .map(rendered_balance_minor)
                .sum()
        };
        let pnl = &statements.profit_and_loss;
        assert_eq!(pnl.revenue, minor_to_decimal(-category("revenue")));
        assert_eq!(pnl.expenses, minor_to_decimal(category("expense")));
        assert_eq!(
            pnl.other_income,
            minor_to_decimal(-category("other_income"))
        );
        assert_eq!(
            pnl.other_expenses,
            minor_to_decimal(category("other_expense"))
        );
        assert_eq!(
            pnl.net_profit,
            minor_to_decimal(
                -category("revenue")
                    - category("expense")
                    - category("other_income")
                    - category("other_expense")
            )
        );
    }

    #[test]
    fn exclude_flag_does_not_change_trial_balance_failures() {
        for exclude_year_close in [false, true] {
            let invalid = TrialBalanceQuery {
                start_date: Some("2026-02-30".into()),
                exclude_year_close,
                ..TrialBalanceQuery::default()
            };
            assert_eq!(
                err_code(&trial_balance_dates(&invalid).map(|_| ())),
                "FINANCE_TRIAL_BALANCE_QUERY_INVALID"
            );
            let reversed = TrialBalanceQuery {
                start_date: Some("2026-02-01".into()),
                end_date: Some("2026-01-31".into()),
                exclude_year_close,
                ..TrialBalanceQuery::default()
            };
            assert_eq!(
                err_code(&trial_balance_dates(&reversed).map(|_| ())),
                "FINANCE_TRIAL_BALANCE_QUERY_INVALID"
            );
        }
        assert_eq!(
            err_code(&ensure_period_found(Some("period-1"), false)),
            "PERIOD_NOT_FOUND"
        );
        assert_eq!(
            err_code(&resolve_chart(Some("chart-x"), &["chart-a".to_owned()]).map(|_| ())),
            "CHART_NOT_FOUND"
        );
    }
}
