//! Native Finance operations workspace reads for four TsOnly GET arms
//! of the finance catch-all: `bank-match-groups`, `collection-cases`,
//! `cash-forecast` and `consolidation-runs`.
//!
//! Owner successors of the TS chains in `adapters/finance-bank-automation.ts`,
//! `adapters/finance-collections.ts` and `adapters/finance-consolidation.ts`.
//! Each reader re-executes the registered `native_finance_read_sql` plans
//! the TS repository ports bind, in the TS order and with the TS binds, and
//! applies the TS application shaping: the `readListPage` cursor policy for
//! the three picker pages, the bank-match suggestions, the twelve-month
//! cash-due forecast buckets and the consolidation eliminations grouping.
//!
//! Gates mirror the TS wrappers: `withFinancePurchasedRead` on
//! `finance.banking` (bank-match-groups), `finance.receivables`
//! (collection-cases), `finance.banking` (cash-forecast) and
//! `finance.advanced` (consolidation-runs), each history purpose, plus
//! `finance.read`. Consolidation additionally requires a Holding-scoped
//! assignment (the TS `holdingActor` check) and selects the plain or
//! `_enforced` plan variants from the group-history mode fact
//! (`enforced` is true only in enforced package mode, exactly like the
//! TS `groupHistoryPredicate` comparison). The composition backend
//! witnesses those facts through [`FinanceOpsReadFacts`] and this
//! module rechecks them before reading.
//!
//! Each plan executes verbatim on the caller's serializable unit; only
//! the `?` placeholder is renumbered to Postgres `$n` form (the plans
//! used here carry no `?` inside string literals).
use base64::Engine;
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};
use std::collections::HashMap;

use super::downstream_reads::ReadFacts;
use super::native_finance_read_sql::{
    FINANCE_RD_BANK_AUTOMATION_CASH_LINES_PAGED, FINANCE_RD_BANK_AUTOMATION_MATCH_GROUPS_PAGED,
    FINANCE_RD_BANK_AUTOMATION_UNMATCHED_PAGED, FINANCE_RD_BANK_CSV_MAPPING_LIST,
    FINANCE_RD_CONSOLIDATION_ACCOUNTS_CHART, FINANCE_RD_CONSOLIDATION_ACCOUNTS_CHART_ENFORCED,
    FINANCE_RD_CONSOLIDATION_ELIM_HOLDING, FINANCE_RD_CONSOLIDATION_ELIM_HOLDING_ENFORCED,
    FINANCE_RD_CONSOLIDATION_RUN_LIST, FINANCE_RD_CONSOLIDATION_RUN_LIST_ENFORCED,
    RD_BANK_MATCH_CANDIDATES, RD_BANK_SUGGESTION_TARGETS, RD_COLLECTION_BANK_OPENING,
    RD_COLLECTION_BOOK_SOURCE, RD_COLLECTION_CASES_PAGED, RD_COLLECTION_EXPOSURES,
    RD_COLLECTION_INVOICES_PAGED, RD_FIN5_CHART_CURRENCY, read_statement,
};

type Error = PgTransactionError<BusinessError>;

const PAGE_SIZE: usize = 30;

/// Permission, purchase and scope facts for the operations reads.
/// `read.purchased` witnesses the applicable capability's history read
/// for the route being served. `holding_scoped` is the consolidation
/// Holding-scope witness; `can_write`/`can_approve` mirror the TS
/// `hasPermission` facts it echoes; `enforced` selects the enforced
/// consolidation plan variants.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FinanceOpsReadFacts {
    pub read: ReadFacts,
    pub holding_scoped: bool,
    pub can_write: bool,
    pub can_approve: bool,
    pub enforced: bool,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_OPS_WORKSPACE_UNAVAILABLE",
        "The Finance operations workspace is unavailable.",
    )
    .into()
}

fn forbidden(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message).into()
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
}

fn invalid_query(message: &'static str) -> Error {
    invalid("FINANCE_OPS_WORKSPACE_QUERY_INVALID", message)
}

fn invalid_cursor() -> Error {
    invalid("INVALID_CURSOR", "Restart this search to load results.")
}

fn not_found(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::NotFound, code, message).into()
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

/// Snapshot lock for the tables the operations workspace plans scan.
/// SHARE mode matches the sibling owner reads (no writer ownership).
pub async fn lock_finance_ops_workspace_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_bank_transactions,finance_bank_statements,finance_accounts,finance_charts,finance_journals,finance_journal_lines,finance_bank_match_groups,finance_bank_match_targets,finance_bank_csv_mappings,finance_payments,pos_settlements,finance_invoices,finance_parties,finance_collection_cases,finance_book_rules,commerce_returns,finance_allocations,finance_payment_reversals,finance_billing_corrections,finance_refund_obligations,finance_refund_instructions,finance_fx_revaluation_lines,finance_fx_revaluation_runs,finance_periods,finance_consolidation_runs,finance_consolidation_eliminations,finance_group_entities IN SHARE MODE",
    )
    .execute(c)
    .await?;
    Ok(())
}

fn valid_company(company: &str) -> Result<(), Error> {
    if company.is_empty() || company.chars().count() > 200 {
        return Err(unavailable());
    }
    Ok(())
}

fn valid_id(id: &str) -> Result<(), Error> {
    if id.is_empty() || id.chars().count() > 200 {
        return Err(unavailable());
    }
    Ok(())
}

/// The TS `z.string().date()` shape: a real `YYYY-MM-DD` calendar date.
fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes[..4].iter().all(|byte| byte.is_ascii_digit())
        || !bytes[5..7].iter().all(|byte| byte.is_ascii_digit())
        || !bytes[8..].iter().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    let year: i64 = value[..4].parse().unwrap_or(0);
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..].parse().unwrap_or(0);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

fn resolve_as_of(as_of: Option<&str>, today: &str) -> Result<String, Error> {
    let value = as_of.unwrap_or(today);
    if !valid_date(value) {
        return Err(invalid_query("asOf must be a YYYY-MM-DD date."));
    }
    Ok(value.to_owned())
}

fn bounded(value: &str, max: usize, message: &'static str) -> Result<(), Error> {
    if value.chars().count() > max {
        return Err(invalid_query(message));
    }
    Ok(())
}

/// TS gate order shared by the four reads: `finance.read`, then the
/// purchased history read. When package enforcement is disabled the
/// purchase fact is ignored, exactly like `withFinancePurchasedRead`
/// in the TypeScript adapters.
fn read_authorized(facts: &FinanceOpsReadFacts) -> Result<(), Error> {
    if !facts.read.has_permission {
        return Err(forbidden(
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        ));
    }
    if !facts.read.enforcement_disabled && !facts.read.purchased {
        return Err(forbidden(
            "PACKAGE_REQUIRED",
            "An accounting product or included foundation is required.",
        ));
    }
    Ok(())
}

/// Holding scope on top of the read gate: the TS consolidation
/// `holdingActor` check (403 `HOLDING_FINANCE_REQUIRED`).
fn holding_authorized(facts: &FinanceOpsReadFacts) -> Result<(), Error> {
    read_authorized(facts)?;
    if !facts.holding_scoped {
        return Err(forbidden(
            "HOLDING_FINANCE_REQUIRED",
            "Group consolidation requires a Holding-scoped Finance assignment.",
        ));
    }
    Ok(())
}

/// Renumber plan `?` placeholders to Postgres `$n`. The plans used here
/// carry no `?` inside string literals, so a positional rewrite is exact.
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

/// Execute one registered plan SQL text whose binds are all text (or null).
async fn json_rows_sql(
    c: &mut PgConnection,
    sql: &str,
    binds: &[Option<&str>],
) -> Result<Vec<Value>, Error> {
    let wrapped = format!("SELECT to_jsonb(t)::text FROM ({}) t", postgres_sql(sql));
    let mut statement = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(wrapped));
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

/// Execute a Finance read plan whose binds are all text (or null).
async fn json_rows(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Vec<Value>, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    json_rows_sql(c, plan.sql, binds).await
}

async fn json_first(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Option<Value>, Error> {
    Ok(json_rows(c, kind, binds).await?.into_iter().next())
}

fn text_field<'a>(row: &'a Value, field: &str) -> Result<&'a str, Error> {
    row.get(field)
        .and_then(Value::as_str)
        .ok_or_else(unavailable)
}

fn text_field_opt<'a>(row: &'a Value, field: &str) -> Option<&'a str> {
    row.get(field).and_then(Value::as_str)
}

fn number_field(row: &Value, field: &str) -> Result<i64, Error> {
    match row.get(field) {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|value| value as i64))
            .ok_or_else(unavailable),
        Some(Value::String(text)) => text.parse().map_err(|_| unavailable()),
        _ => Err(unavailable()),
    }
}

/// Signed minor units as the exact integer behind a JSON number or a
/// numeric string (the paged plans project bigint columns both ways).
fn minor_field(row: &Value, field: &str) -> Result<i128, Error> {
    match row.get(field) {
        Some(Value::Number(number)) => number
            .as_i64()
            .map(i128::from)
            .or_else(|| number.as_u64().map(i128::from))
            .ok_or_else(unavailable),
        Some(Value::String(text)) => text.parse().map_err(|_| unavailable()),
        _ => Err(unavailable()),
    }
}

/// The TS `minorToDecimal` port at the ledger's fixed scale of two:
/// exact signed minor units to a decimal string.
fn minor_to_decimal(value: i128) -> String {
    let negative = value < 0;
    let absolute = value.unsigned_abs();
    format!(
        "{}{}.{:02}",
        if negative { "-" } else { "" },
        absolute / 100,
        absolute % 100
    )
}

#[derive(Clone, Debug, Deserialize, Serialize)]
struct Cursor {
    key: String,
    id: String,
    reverse: bool,
    scope: String,
}

struct Page {
    items: Vec<Value>,
    next_cursor: Option<String>,
    previous_cursor: Option<String>,
}

fn hash(value: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Mirrors `readListPage`: the scope is the caller value, hashed as
/// canonical JSON `[scope, descending, 30]` with lowercase hex SHA-256.
fn scope_hash(scope: &Value, descending: bool) -> Result<String, Error> {
    let raw = serde_json::json!([scope, descending, PAGE_SIZE]).to_string();
    Ok(hash(&raw))
}

fn encode_cursor(key: &str, id: &str, reverse: bool, scope: &str) -> Result<String, Error> {
    serde_json::to_vec(&Cursor {
        key: key.to_owned(),
        id: id.to_owned(),
        reverse,
        scope: scope.to_owned(),
    })
    .map(|raw| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw))
    .map_err(|_| unavailable())
}

/// Mirrors `readListPage`: an absent or empty cursor reads as no
/// cursor; anything else must decode to a scope-matching cursor.
fn decode_cursor(raw: Option<&str>, scope: &str) -> Result<Option<Cursor>, Error> {
    let Some(raw) = raw.filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    if raw.chars().count() > 4096 {
        return Err(invalid_cursor());
    }
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(raw)
        .map_err(|_| invalid_cursor())?;
    let cursor: Cursor = serde_json::from_slice(&bytes).map_err(|_| invalid_cursor())?;
    if cursor.scope != scope {
        return Err(invalid_cursor());
    }
    Ok(Some(cursor))
}

/// The `readListPage` fragment wrapper over one renumbered plan: the
/// cursor seek binds after the plan binds and the page limit binds
/// last. Placeholder numbers are computed, never spliced from caller
/// text.
fn page_sql(sql: &str, bind_count: usize, has_cursor: bool, descending: bool) -> String {
    let direction = if descending { "DESC" } else { "ASC" };
    let comparison = if descending { "<" } else { ">" };
    let (cursor_clause, limit) = if has_cursor {
        (
            format!(
                "WHERE (page_key,id) {comparison} (${},${})",
                bind_count + 1,
                bind_count + 2
            ),
            bind_count + 3,
        )
    } else {
        (String::new(), bind_count + 1)
    };
    format!(
        "WITH list AS ({}) SELECT to_jsonb(t)::text FROM list t {cursor_clause} ORDER BY page_key {direction},id {direction} LIMIT ${limit}",
        postgres_sql(sql)
    )
}

/// One `readListPage` execution: fetch page-size-plus-one rows in the
/// effective direction (a reverse cursor flips it), truncate, reverse
/// back, and emit next/previous cursors under the TS policy
/// (previous = reverse ? overflow : had cursor; next = mirror).
async fn page(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
    cursor_raw: Option<&str>,
    scope: &Value,
    descending: bool,
) -> Result<Page, Error> {
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(unavailable());
    }
    let scope = scope_hash(scope, descending)?;
    let cursor = decode_cursor(cursor_raw, &scope)?;
    let reverse = cursor.as_ref().is_some_and(|cursor| cursor.reverse);
    let effective_descending = descending != reverse;
    let sql = page_sql(
        plan.sql,
        binds.len(),
        cursor.is_some(),
        effective_descending,
    );
    let mut statement = sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql));
    for bind in binds {
        statement = statement.bind(*bind);
    }
    if let Some(cursor) = &cursor {
        statement = statement.bind(&cursor.key).bind(&cursor.id);
    }
    let mut rows = statement
        .bind((PAGE_SIZE + 1) as i64)
        .fetch_all(&mut *c)
        .await?;
    let overflow = rows.len() > PAGE_SIZE;
    rows.truncate(PAGE_SIZE);
    if reverse {
        rows.reverse();
    }
    let items = rows.into_iter().map(parse).collect::<Result<Vec<_>, _>>()?;
    let had_cursor = cursor.is_some();
    let previous_cursor = if !items.is_empty() && (if reverse { overflow } else { had_cursor }) {
        Some(encode_cursor(
            text_field(&items[0], "page_key")?,
            text_field(&items[0], "id")?,
            true,
            &scope,
        )?)
    } else {
        None
    };
    let next_cursor = if !items.is_empty() && (if reverse { had_cursor } else { overflow }) {
        let last = &items[items.len() - 1];
        Some(encode_cursor(
            text_field(last, "page_key")?,
            text_field(last, "id")?,
            false,
            &scope,
        )?)
    } else {
        None
    };
    Ok(Page {
        items,
        next_cursor,
        previous_cursor,
    })
}

fn page_cursors(page: &Page) -> Value {
    serde_json::json!({
        "nextCursor": page.next_cursor,
        "previousCursor": page.previous_cursor,
    })
}

/// Collection workspace (`collection-cases`): the overdue-invoice
/// picker and the collection-case picker pages, exactly as the TS
/// `collectionWorkspace` returned them. `as_of` mirrors the TS route
/// default (an absent selector reads as `today`, the caller's current
/// UTC date); an explicit empty selector reads as invalid, like the
/// TS date parse.
#[allow(clippy::too_many_arguments)]
pub async fn read_finance_collection_workspace(
    c: &mut PgConnection,
    company: &str,
    as_of: Option<&str>,
    today: &str,
    invoice_cursor: Option<&str>,
    case_cursor: Option<&str>,
    q: Option<&str>,
    facts: &FinanceOpsReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    read_authorized(facts)?;
    let as_of = resolve_as_of(as_of, today)?;
    let search = q.unwrap_or("");
    bounded(search, 200, "q exceeds the supported length.")?;
    let invoices = page(
        c,
        RD_COLLECTION_INVOICES_PAGED,
        &[Some(company), Some(&as_of), Some(search), Some(search)],
        invoice_cursor,
        &serde_json::json!([company, "finance-collection-invoices", as_of, search]),
        false,
    )
    .await?;
    let cases = page(
        c,
        RD_COLLECTION_CASES_PAGED,
        &[Some(company), Some(search), Some(search)],
        case_cursor,
        &serde_json::json!([company, "finance-collection-cases", search]),
        true,
    )
    .await?;
    Ok(serde_json::json!({
        "asOf": as_of,
        "invoices": invoices.items,
        "cases": cases.items,
        "pages": {
            "invoices": page_cursors(&invoices),
            "cases": page_cursors(&cases),
        },
    }))
}

/// The TS `cashDueForecast` month shaping over the historical
/// exposures: twelve months from the `asOf` month, each exposure
/// bucketed at its due month (or the `asOf` month when already due),
/// signed by kind, with the running closing checked against the JS
/// safe-integer bound.
fn forecast_months(
    as_of: &str,
    opening: i128,
    exposures: &[Value],
) -> Result<(String, Vec<Value>), Error> {
    const MAX_SAFE: i128 = 9_007_199_254_740_991;
    let as_of_month = &as_of[..7];
    let year: i64 = as_of[..4].parse().map_err(|_| unavailable())?;
    let month: i64 = as_of[5..7].parse().map_err(|_| unavailable())?;
    let mut cash = opening;
    let mut months = Vec::with_capacity(12);
    for offset in 0..12i64 {
        let index = (month - 1) + offset;
        let bucket_year = year + index / 12;
        let bucket_month = index % 12 + 1;
        let bucket = format!("{bucket_year:04}-{bucket_month:02}");
        let mut movement: i128 = 0;
        let mut invoice_ids = Vec::new();
        for row in exposures {
            let due_date = text_field(row, "due_date")?;
            let due_month = if due_date.chars().count() >= 7 && due_date.is_char_boundary(7) {
                &due_date[..7]
            } else {
                return Err(unavailable());
            };
            let effective = if due_month < as_of_month {
                as_of_month
            } else {
                due_month
            };
            if effective == bucket {
                let base = minor_field(row, "historical_base_outstanding_minor")?;
                let kind = text_field(row, "kind")?;
                movement += if kind == "receivable" { base } else { -base };
                invoice_ids.push(Value::String(text_field(row, "id")?.to_owned()));
            }
        }
        cash += movement;
        if !(-MAX_SAFE..=MAX_SAFE).contains(&cash) {
            return Err(invalid(
                "MONEY_OVERFLOW",
                "Forecast exceeds supported precision.",
            ));
        }
        months.push(serde_json::json!({
            "month": bucket,
            "movement": minor_to_decimal(movement),
            "closing": minor_to_decimal(cash),
            "invoiceIds": invoice_ids,
        }));
    }
    Ok((minor_to_decimal(opening), months))
}

/// Cash-due forecast (`cash-forecast`): the Company book must exist,
/// then the selected book's historical exposures and bank opening are
/// bucketed over twelve months, exactly as the TS `cashDueForecast`
/// returned them. `chart_id` mirrors the TS route default (absent
/// reads as empty and fails the TS non-empty parse); `as_of` mirrors
/// the collection default.
pub async fn read_finance_cash_forecast(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    as_of: Option<&str>,
    today: &str,
    facts: &FinanceOpsReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    read_authorized(facts)?;
    if chart_id.is_empty() {
        return Err(invalid_query("chartId is required."));
    }
    let as_of = resolve_as_of(as_of, today)?;
    let chart = json_first(c, RD_FIN5_CHART_CURRENCY, &[Some(chart_id), Some(company)])
        .await?
        .ok_or_else(|| not_found("CHART_NOT_FOUND", "Company book not found."))?;
    let currency = text_field(&chart, "base_currency")?.to_owned();
    let book_source = json_first(
        c,
        RD_COLLECTION_BOOK_SOURCE,
        &[Some(company), Some(chart_id), Some(&as_of)],
    )
    .await?;
    let exposure_chart = book_source
        .as_ref()
        .and_then(|row| text_field_opt(row, "primary_chart_id"))
        .unwrap_or(chart_id)
        .to_owned();
    let exposures = json_rows(
        c,
        RD_COLLECTION_EXPOSURES,
        &[Some(company), Some(&as_of), Some(&exposure_chart)],
    )
    .await?;
    let opening_row = json_first(
        c,
        RD_COLLECTION_BANK_OPENING,
        &[Some(company), Some(chart_id), Some(&as_of)],
    )
    .await?;
    let opening = match opening_row.as_ref().and_then(|row| row.get("value")) {
        None | Some(Value::Null) => 0,
        Some(Value::Number(_)) | Some(Value::String(_)) => {
            minor_field(opening_row.as_ref().expect("row present"), "value")?
        }
        _ => return Err(unavailable()),
    };
    let (opening_text, months) = forecast_months(&as_of, opening, &exposures)?;
    Ok(serde_json::json!({
        "chartId": chart_id,
        "asOf": as_of,
        "currency": currency,
        "opening": opening_text,
        "basis": "Due dates and recorded functional carrying amounts; future FX and unissued business are not estimated.",
        "months": months,
    }))
}

/// The TS bank-automation suggestion shaping over one unmatched page:
/// a unique exact-amount candidate wins `amount_date`, a same-day set
/// totalling the movement wins `same_day_total`, anything else needs
/// review. Returns the suggestions and the deduplicated target ids in
/// first-seen order.
fn suggestions(rows: &[Value], candidates: &[Value]) -> Result<(Vec<Value>, Vec<String>), Error> {
    let mut by_id: HashMap<&str, &Value> = HashMap::new();
    for candidate in candidates {
        by_id.insert(text_field(candidate, "id")?, candidate);
    }
    let mut out = Vec::with_capacity(rows.len());
    let mut suggested_ids: Vec<String> = Vec::new();
    for row in rows {
        let id = text_field(row, "id")?;
        let amount = minor_field(row, "amount_minor")?;
        let amount_text = minor_to_decimal(amount);
        let candidate = by_id.get(id);
        let exact_id = candidate.and_then(|row| text_field_opt(row, "exact_id"));
        let exact_count = candidate
            .map(|row| number_field(row, "exact_count"))
            .transpose()?;
        let suggestion = if exact_count == Some(1) {
            match exact_id {
                Some(exact) => serde_json::json!({
                    "bankTransactionIds": [id],
                    "journalLineIds": [exact],
                    "confidence": "amount_date",
                    "amount": amount_text,
                }),
                None => serde_json::json!({
                    "bankTransactionIds": [id],
                    "journalLineIds": [],
                    "confidence": "needs_review",
                    "amount": amount_text,
                }),
            }
        } else if let Some(candidate) = candidate {
            let same_day_count = number_field(candidate, "same_day_count")?;
            let same_day_amount = minor_field(candidate, "same_day_amount")?;
            if (2..=100).contains(&same_day_count) && same_day_amount == amount {
                let ids_text = text_field(candidate, "same_day_ids")?;
                let ids: Vec<Value> = serde_json::from_str(ids_text).map_err(|_| unavailable())?;
                serde_json::json!({
                    "bankTransactionIds": [id],
                    "journalLineIds": ids,
                    "confidence": "same_day_total",
                    "amount": amount_text,
                })
            } else {
                serde_json::json!({
                    "bankTransactionIds": [id],
                    "journalLineIds": [],
                    "confidence": "needs_review",
                    "amount": amount_text,
                })
            }
        } else {
            serde_json::json!({
                "bankTransactionIds": [id],
                "journalLineIds": [],
                "confidence": "needs_review",
                "amount": amount_text,
            })
        };
        if let Some(ids) = suggestion.get("journalLineIds").and_then(Value::as_array) {
            for target in ids {
                if let Some(target) = target.as_str()
                    && !suggested_ids.iter().any(|seen| seen == target) {
                        suggested_ids.push(target.to_owned());
                    }
            }
        }
        out.push(suggestion);
    }
    Ok((out, suggested_ids))
}

/// Bank-match workspace (`bank-match-groups`): the CSV mappings, the
/// proposed match-group page, the unmatched bank page and the cash
/// line page, plus per-row suggestions aggregated over every eligible
/// cash line, exactly as the TS `bankAutomationWorkspace` returned
/// them.
#[allow(clippy::too_many_arguments)]
pub async fn read_finance_bank_match_workspace(
    c: &mut PgConnection,
    company: &str,
    bank_cursor: Option<&str>,
    cash_cursor: Option<&str>,
    group_cursor: Option<&str>,
    chart: &str,
    q: &str,
    cash_query: &str,
    facts: &FinanceOpsReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    read_authorized(facts)?;
    bounded(chart, 180, "chart exceeds the supported length.")?;
    bounded(q, 200, "q exceeds the supported length.")?;
    bounded(cash_query, 200, "cashQuery exceeds the supported length.")?;
    let mappings = json_rows(c, FINANCE_RD_BANK_CSV_MAPPING_LIST, &[Some(company)]).await?;
    let groups = page(
        c,
        FINANCE_RD_BANK_AUTOMATION_MATCH_GROUPS_PAGED,
        &[Some(company)],
        group_cursor,
        &serde_json::json!([company, "finance-bank-match-groups"]),
        true,
    )
    .await?;
    let rows_page = page(
        c,
        FINANCE_RD_BANK_AUTOMATION_UNMATCHED_PAGED,
        &[Some(company), Some(chart), Some(chart), Some(q), Some(q)],
        bank_cursor,
        &serde_json::json!([company, "finance-bank-unmatched", chart, q]),
        false,
    )
    .await?;
    let targets = page(
        c,
        FINANCE_RD_BANK_AUTOMATION_CASH_LINES_PAGED,
        &[
            Some(company),
            Some(chart),
            Some(chart),
            Some(cash_query),
            Some(cash_query),
        ],
        cash_cursor,
        &serde_json::json!([company, "finance-bank-cash-lines", chart, cash_query]),
        true,
    )
    .await?;
    let candidates = if rows_page.items.is_empty() {
        Vec::new()
    } else {
        let ids = rows_page
            .items
            .iter()
            .map(|row| text_field(row, "id"))
            .collect::<Result<Vec<_>, _>>()?
            .join(",");
        json_rows(
            c,
            RD_BANK_MATCH_CANDIDATES,
            &[
                Some(company),
                Some(chart),
                Some(chart),
                Some(company),
                Some(&ids),
            ],
        )
        .await?
    };
    let (suggestion_rows, suggested_ids) = suggestions(&rows_page.items, &candidates)?;
    let suggestion_targets = if suggested_ids.is_empty() {
        Vec::new()
    } else {
        json_rows(
            c,
            RD_BANK_SUGGESTION_TARGETS,
            &[
                Some(company),
                Some(chart),
                Some(chart),
                Some(&suggested_ids.join(",")),
            ],
        )
        .await?
    };
    Ok(serde_json::json!({
        "mappings": mappings,
        "groups": groups.items,
        "suggestions": suggestion_rows,
        "suggestionTargets": suggestion_targets,
        "rows": rows_page.items,
        "targets": targets.items,
        "pages": {
            "bank": page_cursors(&rows_page),
            "cash": page_cursors(&targets),
            "groups": page_cursors(&groups),
        },
    }))
}

/// Attach each run's eliminations in elimination order, exactly like
/// the TS workspace grouping (eliminations naming an unknown run are
/// not surfaced).
fn with_eliminations(runs: Vec<Value>, eliminations: Vec<Value>) -> Result<Vec<Value>, Error> {
    let mut by_run: HashMap<String, Vec<Value>> = HashMap::new();
    for elimination in eliminations {
        let run_id = text_field(&elimination, "run_id")?.to_owned();
        by_run.entry(run_id).or_default().push(elimination);
    }
    let mut out = Vec::with_capacity(runs.len());
    for mut run in runs {
        let id = text_field(&run, "id")?.to_owned();
        let own = by_run.remove(&id).unwrap_or_default();
        match run.as_object_mut() {
            Some(object) => {
                object.insert("eliminations".to_owned(), Value::Array(own));
            }
            None => return Err(unavailable()),
        }
        out.push(run);
    }
    Ok(out)
}

/// Consolidation workspace (`consolidation-runs`): the Holding's runs
/// with their eliminations attached, its entity accounts, and the
/// caller's write/approve facts, exactly as the TS
/// `consolidationRunWorkspace` returned them. The plain or enforced
/// plan variants follow `facts.enforced`.
pub async fn read_finance_consolidation_workspace(
    c: &mut PgConnection,
    holding_id: &str,
    facts: &FinanceOpsReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_id(holding_id)?;
    holding_authorized(facts)?;
    let (run_kind, elim_kind, accounts_kind) = if facts.enforced {
        (
            FINANCE_RD_CONSOLIDATION_RUN_LIST_ENFORCED,
            FINANCE_RD_CONSOLIDATION_ELIM_HOLDING_ENFORCED,
            FINANCE_RD_CONSOLIDATION_ACCOUNTS_CHART_ENFORCED,
        )
    } else {
        (
            FINANCE_RD_CONSOLIDATION_RUN_LIST,
            FINANCE_RD_CONSOLIDATION_ELIM_HOLDING,
            FINANCE_RD_CONSOLIDATION_ACCOUNTS_CHART,
        )
    };
    let runs = json_rows(c, run_kind, &[Some(holding_id)]).await?;
    let eliminations = json_rows(c, elim_kind, &[Some(holding_id)]).await?;
    let accounts = json_rows(c, accounts_kind, &[Some(holding_id)]).await?;
    Ok(serde_json::json!({
        "runs": with_eliminations(runs, eliminations)?,
        "accounts": accounts,
        "canWrite": facts.can_write,
        "canApprove": facts.can_approve,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(
        has_permission: bool,
        purchased: bool,
        enforcement_disabled: bool,
    ) -> FinanceOpsReadFacts {
        FinanceOpsReadFacts {
            read: ReadFacts {
                has_permission,
                purchased,
                enforcement_disabled,
            },
            holding_scoped: true,
            can_write: true,
            can_approve: false,
            enforced: false,
        }
    }

    fn code(error: &Error) -> (&'static str, String) {
        match error {
            PgTransactionError::Business(business) => (business.code, business.message.to_string()),
            other => panic!("expected business error, got {other:?}"),
        }
    }

    #[test]
    fn gate_order_permission_then_purchase_then_holding() {
        let denied = read_authorized(&facts(false, false, false)).unwrap_err();
        assert_eq!(code(&denied).0, "FINANCE_PERMISSION_REQUIRED");
        let denied = read_authorized(&facts(true, false, false)).unwrap_err();
        assert_eq!(code(&denied).0, "PACKAGE_REQUIRED");
        assert!(read_authorized(&facts(true, false, true)).is_ok());
        assert!(read_authorized(&facts(true, true, false)).is_ok());
        let mut unscoped = facts(true, true, false);
        unscoped.holding_scoped = false;
        let denied = holding_authorized(&unscoped).unwrap_err();
        assert_eq!(code(&denied).0, "HOLDING_FINANCE_REQUIRED");
    }

    #[test]
    fn plan_binds_match_registered_statements() {
        for (kind, binds) in [
            (RD_COLLECTION_INVOICES_PAGED, 4),
            (RD_COLLECTION_CASES_PAGED, 3),
            (RD_FIN5_CHART_CURRENCY, 2),
            (RD_COLLECTION_BOOK_SOURCE, 3),
            (RD_COLLECTION_EXPOSURES, 3),
            (RD_COLLECTION_BANK_OPENING, 3),
            (FINANCE_RD_BANK_AUTOMATION_UNMATCHED_PAGED, 5),
            (FINANCE_RD_BANK_AUTOMATION_MATCH_GROUPS_PAGED, 1),
            (FINANCE_RD_BANK_AUTOMATION_CASH_LINES_PAGED, 5),
            (FINANCE_RD_BANK_CSV_MAPPING_LIST, 1),
            (RD_BANK_MATCH_CANDIDATES, 5),
            (RD_BANK_SUGGESTION_TARGETS, 4),
            (FINANCE_RD_CONSOLIDATION_RUN_LIST, 1),
            (FINANCE_RD_CONSOLIDATION_RUN_LIST_ENFORCED, 1),
            (FINANCE_RD_CONSOLIDATION_ELIM_HOLDING, 1),
            (FINANCE_RD_CONSOLIDATION_ELIM_HOLDING_ENFORCED, 1),
            (FINANCE_RD_CONSOLIDATION_ACCOUNTS_CHART, 1),
            (FINANCE_RD_CONSOLIDATION_ACCOUNTS_CHART_ENFORCED, 1),
        ] {
            let plan = read_statement(kind).unwrap_or_else(|| panic!("{kind} registered"));
            assert_eq!(plan.bind_count, binds, "{kind}");
        }
    }

    #[test]
    fn scope_hashes_match_read_list_page_contract() {
        let invoices = scope_hash(
            &serde_json::json!(["co-1", "finance-collection-invoices", "2026-01-01", ""]),
            false,
        )
        .unwrap();
        assert_eq!(
            invoices,
            "20c95bf69979fe62962855267f8ca5ca89118dec37c9e9c758cff40ad1d25eef"
        );
        let groups = scope_hash(
            &serde_json::json!(["co-1", "finance-bank-match-groups"]),
            true,
        )
        .unwrap();
        assert_eq!(
            groups,
            "30bcfa015da1a877a4708b6cea204d1d62982468f41474a3c802535c8bffd60b"
        );
    }

    #[test]
    fn cursor_round_trip_and_rejections() {
        let scope = "a".repeat(64);
        let encoded = encode_cursor("2026-01-15", "row-1", false, &scope).unwrap();
        let decoded = decode_cursor(Some(&encoded), &scope).unwrap().unwrap();
        assert_eq!(
            (decoded.key.as_str(), decoded.id.as_str(), decoded.reverse),
            ("2026-01-15", "row-1", false)
        );
        assert!(decode_cursor(None, &scope).unwrap().is_none());
        assert!(decode_cursor(Some(""), &scope).unwrap().is_none());
        for raw in ["not-base64!!", &"x".repeat(4097)] {
            let error = decode_cursor(Some(raw), &scope).unwrap_err();
            assert_eq!(code(&error).0, "INVALID_CURSOR", "{raw}");
        }
        let foreign = encode_cursor("k", "i", true, &"b".repeat(64)).unwrap();
        let error = decode_cursor(Some(&foreign), &scope).unwrap_err();
        assert_eq!(code(&error).0, "INVALID_CURSOR");
    }

    #[test]
    fn page_sql_numbering_matches_fragment_wrapper() {
        assert_eq!(
            page_sql("SELECT * FROM t WHERE a=? AND b=?", 2, false, true),
            "WITH list AS (SELECT * FROM t WHERE a=$1 AND b=$2) SELECT to_jsonb(t)::text FROM list t  ORDER BY page_key DESC,id DESC LIMIT $3"
        );
        assert_eq!(
            page_sql("SELECT * FROM t WHERE a=?", 1, true, false),
            "WITH list AS (SELECT * FROM t WHERE a=$1) SELECT to_jsonb(t)::text FROM list t WHERE (page_key,id) > ($2,$3) ORDER BY page_key ASC,id ASC LIMIT $4"
        );
    }

    #[test]
    fn date_validation_matches_zod_date() {
        for valid in ["2026-02-28", "2024-02-29", "2026-12-31"] {
            assert!(valid_date(valid), "{valid}");
        }
        for invalid_date in [
            "2026-02-29",
            "2026-13-01",
            "2026-00-10",
            "2026-01-00",
            "2026-1-01",
            "2026/01/01",
            "",
            "2026-02-30",
        ] {
            assert!(!valid_date(invalid_date), "{invalid_date}");
        }
        assert_eq!(resolve_as_of(None, "2026-03-04").unwrap(), "2026-03-04");
        assert_eq!(
            code(&resolve_as_of(Some(""), "2026-03-04").unwrap_err()).0,
            "FINANCE_OPS_WORKSPACE_QUERY_INVALID"
        );
    }

    #[test]
    fn minor_decimal_shaping() {
        assert_eq!(minor_to_decimal(0), "0.00");
        assert_eq!(minor_to_decimal(5), "0.05");
        assert_eq!(minor_to_decimal(-12345), "-123.45");
        assert_eq!(minor_to_decimal(100), "1.00");
    }

    #[test]
    fn forecast_buckets_signs_and_overflow() {
        let exposures = vec![
            serde_json::json!({"id": "inv-old", "kind": "receivable", "due_date": "2025-12-31", "historical_base_outstanding_minor": 10000}),
            serde_json::json!({"id": "inv-pay", "kind": "payable", "due_date": "2026-01-20", "historical_base_outstanding_minor": 3000}),
            serde_json::json!({"id": "inv-future", "kind": "receivable", "due_date": "2026-03-05", "historical_base_outstanding_minor": 5000}),
            serde_json::json!({"id": "inv-late", "kind": "receivable", "due_date": "2027-06-01", "historical_base_outstanding_minor": 7000}),
        ];
        let (opening, months) = forecast_months("2026-01-15", 1000, &exposures).unwrap();
        assert_eq!(opening, "10.00");
        assert_eq!(months.len(), 12);
        assert_eq!(months[0]["month"], "2026-01");
        assert_eq!(months[0]["movement"], "70.00");
        assert_eq!(months[0]["closing"], "80.00");
        assert_eq!(
            months[0]["invoiceIds"],
            serde_json::json!(["inv-old", "inv-pay"])
        );
        assert_eq!(months[2]["month"], "2026-03");
        assert_eq!(months[2]["movement"], "50.00");
        assert_eq!(months[2]["closing"], "130.00");
        assert_eq!(months[3]["movement"], "0.00");
        assert_eq!(months[3]["closing"], "130.00");
        // Due beyond the twelve-month window never buckets.
        let all_ids: Vec<&Value> = months
            .iter()
            .flat_map(|month| month["invoiceIds"].as_array().unwrap().iter())
            .collect();
        assert!(!all_ids.contains(&&serde_json::json!("inv-late")));

        let huge = vec![
            serde_json::json!({"id": "inv-big", "kind": "receivable", "due_date": "2026-01-01", "historical_base_outstanding_minor": 9007199254740991i64}),
        ];
        let error = forecast_months("2026-01-15", 1, &huge).unwrap_err();
        assert_eq!(code(&error).0, "MONEY_OVERFLOW");
    }

    #[test]
    fn suggestion_shaping_exact_same_day_and_review() {
        let rows = vec![
            serde_json::json!({"id": "bank-1", "amount_minor": 1200}),
            serde_json::json!({"id": "bank-2", "amount_minor": -500}),
            serde_json::json!({"id": "bank-3", "amount_minor": 700}),
        ];
        let candidates = vec![
            serde_json::json!({"id": "bank-1", "exact_count": 1, "exact_id": "line-1", "same_day_count": 4, "same_day_amount": "9999", "same_day_ids": "[]"}),
            serde_json::json!({"id": "bank-2", "exact_count": 0, "exact_id": null, "same_day_count": 2, "same_day_amount": "-500", "same_day_ids": "[\"line-2\",\"line-3\"]"}),
            serde_json::json!({"id": "bank-3", "exact_count": 2, "exact_id": "line-9", "same_day_count": 101, "same_day_amount": "700", "same_day_ids": "[]"}),
        ];
        let (suggestion_rows, ids) = suggestions(&rows, &candidates).unwrap();
        assert_eq!(suggestion_rows[0]["confidence"], "amount_date");
        assert_eq!(suggestion_rows[0]["amount"], "12.00");
        assert_eq!(
            suggestion_rows[0]["journalLineIds"],
            serde_json::json!(["line-1"])
        );
        assert_eq!(suggestion_rows[1]["confidence"], "same_day_total");
        assert_eq!(
            suggestion_rows[1]["journalLineIds"],
            serde_json::json!(["line-2", "line-3"])
        );
        assert_eq!(suggestion_rows[2]["confidence"], "needs_review");
        assert_eq!(suggestion_rows[2]["journalLineIds"], serde_json::json!([]));
        assert_eq!(ids, vec!["line-1", "line-2", "line-3"]);
    }

    #[test]
    fn consolidation_grouping_attaches_and_drops_orphans() {
        let runs = vec![
            serde_json::json!({"id": "run-1"}),
            serde_json::json!({"id": "run-2"}),
        ];
        let eliminations = vec![
            serde_json::json!({"id": "elim-1", "run_id": "run-2"}),
            serde_json::json!({"id": "elim-2", "run_id": "run-1"}),
            serde_json::json!({"id": "elim-3", "run_id": "run-2"}),
            serde_json::json!({"id": "elim-4", "run_id": "run-ghost"}),
        ];
        let grouped = with_eliminations(runs, eliminations).unwrap();
        assert_eq!(
            grouped[0]["eliminations"],
            serde_json::json!([{"id": "elim-2", "run_id": "run-1"}])
        );
        assert_eq!(
            grouped[1]["eliminations"],
            serde_json::json!([{"id": "elim-1", "run_id": "run-2"}, {"id": "elim-3", "run_id": "run-2"}])
        );
    }
}
