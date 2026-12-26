//! Native Finance company workspace reads for six TsOnly GET arms of
//! the finance catch-all: `planning`, `budget-revisions/{id}/actuals`,
//! `statement-packages` + `year-closings` (list), `statement-packages/{id}`,
//! `assets` and `assets/{id}`.
//!
//! Owner successors of the TS chains in `adapters/finance-planning.ts`,
//! `adapters/finance-reporting.ts` and `adapters/finance-assets.ts`.
//! Each reader re-executes the registered `native_finance_read_sql`
//! plans the TS repository ports bind, in the TS order and with the TS
//! binds, and applies the TS application shaping (parsed statement
//! snapshot, budget actuals with natural-sign conversion and variance).
//!
//! Gates mirror the TS wrappers: `withFinancePurchasedRead` on
//! `finance.accounting` (history purpose) plus `finance.read`; the
//! asset reads accept any of `finance.accounting`,
//! `finance.asset-recognition` or `finance.asset-disposal` (the TS
//! alternative-capabilities gate); the statement reads additionally
//! require Company scope (no branch/department assignment, the TS
//! `companyScope` check). The composition backend witnesses those
//! facts through [`FinanceCompanyReadFacts`] and this module rechecks
//! them before reading. The planning workspace also rechecks the
//! Company Money currency scale for the book's base currency: the
//! scale value is a Company Money native-transport fact, so the
//! caller supplies the configured scale it resolved for that currency.
//!
//! Each plan executes verbatim on the caller's serializable unit; only
//! the `?` placeholder is renumbered to Postgres `$n` form (the plans
//! used here carry no `?` inside string literals).
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection};

use super::downstream_reads::ReadFacts;
use super::money_snapshot::money_snapshot_scale;
use super::native_finance_read_sql::{
    FINANCE_RD_PLAN_ACTUAL, RD_ACTIVE_CHART_BASE_CURRENCY, RD_ASSET_DEPRECIATIONS,
    RD_ASSET_DISPOSAL_LIST, RD_ASSET_EVENT_LIST, RD_ASSET_REFERENCE_LIST, RD_ASSET_ROW,
    RD_PLAN_ACCOUNTS, RD_PLAN_CATEGORY, RD_PLAN_EDITION_APPROVED_POINT, RD_PLAN_EDITIONS,
    RD_PLAN_SNAPSHOTS, RD_REPORT_ACCOUNT_LIST, RD_REPORT_CHART_EXISTS, RD_REPORT_CLOSING_LIST,
    RD_REPORT_PACKAGE, RD_REPORT_PACKAGE_LIST, RD_REPORT_STATEMENT_HISTORY, read_statement,
};

type Error = PgTransactionError<BusinessError>;

/// Permission, purchase and Company-scope facts for the company reads.
/// `read.purchased` witnesses the `finance.accounting` history read;
/// `asset_purchased` witnesses history access to any of
/// `finance.accounting`, `finance.asset-recognition` or
/// `finance.asset-disposal` (exactly the TS alternative-capabilities
/// set). `company_scoped` is the TS `companyScope` witness: the
/// assignment carries neither a branch nor a department.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FinanceCompanyReadFacts {
    pub read: ReadFacts,
    pub company_scoped: bool,
    pub asset_purchased: bool,
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_COMPANY_WORKSPACE_UNAVAILABLE",
        "The Finance company workspace is unavailable.",
    )
    .into()
}

fn forbidden(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message).into()
}

fn invalid(code: &'static str, message: &'static str) -> Error {
    BusinessError::invalid(code, message).into()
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

/// Snapshot lock for the tables the company workspace plans scan.
/// SHARE mode matches the sibling owner reads (no writer ownership).
pub async fn lock_finance_company_workspace_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_charts,finance_accounts,finance_statement_packages,finance_statement_events,finance_year_closings,finance_assets,finance_asset_events,finance_asset_depreciations,finance_asset_disposals,finance_plan_editions,finance_report_snapshots,finance_journals,finance_journal_lines IN SHARE MODE",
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

/// TS gate order shared by the reporting/planning reads:
/// `finance.read`, then the purchased history read. When package
/// enforcement is disabled the purchase fact is ignored, exactly like
/// `withFinancePurchasedRead` in the TypeScript adapter.
fn read_authorized(facts: &FinanceCompanyReadFacts) -> Result<(), Error> {
    permission(facts)?;
    if !facts.read.enforcement_disabled && !facts.read.purchased {
        return Err(forbidden(
            "PACKAGE_REQUIRED",
            "An accounting product or included foundation is required.",
        ));
    }
    Ok(())
}

/// The asset alternate-capability gate: history access to the
/// accounting capability or either asset foundation, with its own TS
/// purchase message.
fn asset_authorized(facts: &FinanceCompanyReadFacts) -> Result<(), Error> {
    permission(facts)?;
    if !facts.read.enforcement_disabled && !facts.asset_purchased {
        return Err(forbidden(
            "PACKAGE_REQUIRED",
            "An accounting product or the actual included owner foundation is required.",
        ));
    }
    Ok(())
}

fn permission(facts: &FinanceCompanyReadFacts) -> Result<(), Error> {
    if !facts.read.has_permission {
        return Err(forbidden(
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        ));
    }
    Ok(())
}

/// Company scope on top of the read gate: the TS statement `companyScope`
/// check (403 `COMPANY_FINANCE_REQUIRED`).
fn company_authorized(facts: &FinanceCompanyReadFacts) -> Result<(), Error> {
    read_authorized(facts)?;
    if !facts.company_scoped {
        return Err(forbidden(
            "COMPANY_FINANCE_REQUIRED",
            "Use a Company Finance assignment for statements and fiscal closing.",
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

/// The TS planning-calculations `safe` bound on the variance: a JS
/// safe integer, else 422 `MONEY_OVERFLOW`.
fn safe_variance(value: i128) -> Result<i64, Error> {
    const MAX_SAFE: i128 = 9_007_199_254_740_991;
    if !(-MAX_SAFE..=MAX_SAFE).contains(&value) {
        return Err(invalid(
            "MONEY_OVERFLOW",
            "Amount exceeds supported precision.",
        ));
    }
    Ok(value as i64)
}

/// Credit-normal categories read actuals negated in the TS budget
/// shaping; every other category keeps the ledger sign.
fn natural_minor(actual: i64, category: &str) -> i64 {
    if matches!(
        category,
        "liability" | "equity" | "revenue" | "other_income"
    ) {
        -actual
    } else {
        actual
    }
}

/// The TS `canonicalDimensions` port: compact JSON with entries sorted
/// by dimension code. Dimension values are strings in the retained
/// budget schema.
fn canonical_dimensions(value: &Value) -> Result<String, Error> {
    let object = value.as_object().ok_or_else(unavailable)?;
    let mut entries: Vec<(&String, &str)> = Vec::with_capacity(object.len());
    for (code, dimension) in object {
        entries.push((code, dimension.as_str().ok_or_else(unavailable)?));
    }
    entries.sort_by(|left, right| left.0.cmp(right.0));
    let sorted: std::collections::BTreeMap<&str, &str> = entries
        .into_iter()
        .map(|(code, dimension)| (code.as_str(), dimension))
        .collect();
    serde_json::to_string(&sorted).map_err(|_| unavailable())
}

/// The TS planning-workspace money-scale recheck: the resolved scale
/// for the book currency must be two. `configured_scale` is the
/// Company Money transport value for that currency (null when the
/// transport reports none); a fixed ISO scale wins over it.
fn require_two_decimal_scale(currency: &str, configured_scale: Option<i64>) -> Result<(), Error> {
    match money_snapshot_scale(currency, configured_scale) {
        Err(_) => Err(invalid(
            "CURRENCY_SCALE_REQUIRED",
            "Use a configured ISO currency scale.",
        )),
        Ok(2) => Ok(()),
        Ok(_) => Err(invalid(
            "FINANCE_CURRENCY_SCALE_UNSUPPORTED",
            "This Finance ledger currently accepts currencies with two minor-unit decimals. Historical amounts retain their recorded scale; use a supported currency for a new document.",
        )),
    }
}

/// Reporting workspace (`statement-packages` and `year-closings` list):
/// the chart must exist in this Company, then its statement packages,
/// year closings and accounts, exactly as the TS `reportingWorkspace`
/// returned them. `chart_id` mirrors the TS `??` default (an explicit
/// empty chart stays empty and reads as not found).
pub async fn read_finance_reporting_workspace(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    facts: &FinanceCompanyReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    company_authorized(facts)?;
    if json_first(c, RD_REPORT_CHART_EXISTS, &[Some(chart_id), Some(company)])
        .await?
        .is_none()
    {
        return Err(not_found("CHART_NOT_FOUND", "Company ledger not found."));
    }
    let packages = json_rows(c, RD_REPORT_PACKAGE_LIST, &[Some(company), Some(chart_id)]).await?;
    let closings = json_rows(c, RD_REPORT_CLOSING_LIST, &[Some(company), Some(chart_id)]).await?;
    let accounts = json_rows(c, RD_REPORT_ACCOUNT_LIST, &[Some(company), Some(chart_id)]).await?;
    Ok(serde_json::json!({
        "packages": packages,
        "closings": closings,
        "accounts": accounts,
    }))
}

/// Statement package detail: the retained package row, its parsed
/// snapshot and its event history, exactly as the TS
/// `statementPackageDetail` returned them. A missing package is the
/// TS `STATEMENT_PACKAGE_NOT_FOUND` 404.
pub async fn read_finance_statement_package_detail(
    c: &mut PgConnection,
    company: &str,
    id: &str,
    facts: &FinanceCompanyReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    company_authorized(facts)?;
    let row = json_first(c, RD_REPORT_PACKAGE, &[Some(id), Some(company)])
        .await?
        .ok_or_else(|| {
            not_found(
                "STATEMENT_PACKAGE_NOT_FOUND",
                "Statement package not found.",
            )
        })?;
    let snapshot: Value =
        serde_json::from_str(text_field(&row, "snapshot_json")?).map_err(|_| unavailable())?;
    let history = json_rows(c, RD_REPORT_STATEMENT_HISTORY, &[Some(id)]).await?;
    Ok(serde_json::json!({
        "row": row,
        "snapshot": snapshot,
        "history": history,
    }))
}

/// Asset page: every asset reference row in this Company, exactly as
/// the TS `assetPage` returned the bare array.
pub async fn read_finance_asset_page(
    c: &mut PgConnection,
    company: &str,
    facts: &FinanceCompanyReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    asset_authorized(facts)?;
    let rows = json_rows(c, RD_ASSET_REFERENCE_LIST, &[Some(company)]).await?;
    Ok(Value::Array(rows))
}

/// Asset detail: the asset row with its events, depreciations and
/// disposals, exactly as the TS `assetDetail` returned them. A missing
/// asset is the TS `ASSET_NOT_FOUND` 404.
pub async fn read_finance_asset_detail(
    c: &mut PgConnection,
    company: &str,
    id: &str,
    facts: &FinanceCompanyReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    asset_authorized(facts)?;
    let asset = json_first(c, RD_ASSET_ROW, &[Some(id), Some(company)])
        .await?
        .ok_or_else(|| not_found("ASSET_NOT_FOUND", "Asset not found."))?;
    let events = json_rows(c, RD_ASSET_EVENT_LIST, &[Some(id)]).await?;
    let depreciations = json_rows(c, RD_ASSET_DEPRECIATIONS, &[Some(id)]).await?;
    let disposals = json_rows(c, RD_ASSET_DISPOSAL_LIST, &[Some(id)]).await?;
    Ok(serde_json::json!({
        "asset": asset,
        "events": events,
        "depreciations": depreciations,
        "disposals": disposals,
    }))
}

/// Planning workspace: the selected book's active accounts (after the
/// active-book and two-decimal scale rechecks), its editions and its
/// retained snapshots, exactly as the TS `financePlanningWorkspace`
/// returned them. `configured_scale` is the Company Money transport
/// scale for the book base currency, resolved by the caller.
pub async fn read_finance_planning_workspace(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    configured_scale: Option<i64>,
    facts: &FinanceCompanyReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    read_authorized(facts)?;
    let book = json_first(
        c,
        RD_ACTIVE_CHART_BASE_CURRENCY,
        &[Some(chart_id), Some(company)],
    )
    .await?
    .ok_or_else(|| not_found("CHART_NOT_FOUND", "Select an active Company book."))?;
    require_two_decimal_scale(text_field(&book, "base_currency")?, configured_scale)?;
    let accounts = json_rows(c, RD_PLAN_ACCOUNTS, &[Some(chart_id), Some(company)]).await?;
    let editions = json_rows(c, RD_PLAN_EDITIONS, &[Some(company), Some(chart_id)]).await?;
    let snapshots = json_rows(c, RD_PLAN_SNAPSHOTS, &[Some(company), Some(chart_id)]).await?;
    Ok(serde_json::json!({
        "accounts": accounts,
        "editions": editions,
        "snapshots": snapshots,
    }))
}

/// Budget actuals for one approved budget edition: each retained line
/// gains its ledger actual (natural sign), budget, actual and variance
/// decimals plus `actualMinor`, exactly as the TS `budgetActuals`
/// shaping. A missing or unapproved edition is the TS
/// `APPROVED_PLAN_NOT_FOUND` 404.
pub async fn read_finance_budget_actuals(
    c: &mut PgConnection,
    company: &str,
    id: &str,
    facts: &FinanceCompanyReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    read_authorized(facts)?;
    let row = json_first(
        c,
        RD_PLAN_EDITION_APPROVED_POINT,
        &[Some(id), Some(company), Some("budget")],
    )
    .await?
    .ok_or_else(|| {
        not_found(
            "APPROVED_PLAN_NOT_FOUND",
            "Select an approved Company edition.",
        )
    })?;
    let chart_id = text_field(&row, "chart_id")?.to_owned();
    let content_text = text_field(&row, "content_json")?;
    let content: Value = serde_json::from_str(content_text).map_err(|_| unavailable())?;
    let source_lines = content
        .get("lines")
        .and_then(Value::as_array)
        .ok_or_else(unavailable)?;
    let mut lines = Vec::with_capacity(source_lines.len());
    for line in source_lines {
        let account_id = text_field(line, "accountId")?;
        let month = text_field(line, "month")?;
        let dimensions = canonical_dimensions(line.get("dimensions").ok_or_else(unavailable)?)?;
        let actual_row = json_first(
            c,
            FINANCE_RD_PLAN_ACTUAL,
            &[
                Some(company),
                Some(&chart_id),
                Some(account_id),
                Some(month),
                Some(&dimensions),
            ],
        )
        .await?;
        let actual = match &actual_row {
            Some(found) => number_field(found, "value")?,
            None => 0,
        };
        let category_row = json_first(c, RD_PLAN_CATEGORY, &[Some(account_id)]).await?;
        let category = match &category_row {
            Some(found) => text_field(found, "category")?.to_owned(),
            None => return Err(unavailable()),
        };
        let natural = natural_minor(actual, &category);
        let minor = number_field(line, "minor")?;
        let variance = safe_variance(i128::from(natural) - i128::from(minor))?;
        let mut shaped = line.clone();
        if let Value::Object(map) = &mut shaped {
            map.insert(
                "budget".to_owned(),
                Value::String(minor_to_decimal(i128::from(minor))),
            );
            map.insert(
                "actual".to_owned(),
                Value::String(minor_to_decimal(i128::from(natural))),
            );
            map.insert(
                "variance".to_owned(),
                Value::String(minor_to_decimal(i128::from(variance))),
            );
            map.insert("actualMinor".to_owned(), Value::from(natural));
        }
        lines.push(shaped);
    }
    Ok(serde_json::json!({
        "id": id,
        "edition": row.get("edition").cloned().ok_or_else(unavailable)?,
        "chartId": chart_id,
        "year": content.get("year").cloned().ok_or_else(unavailable)?,
        "lines": lines,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(
        has_permission: bool,
        purchased: bool,
        enforcement_disabled: bool,
        company_scoped: bool,
        asset_purchased: bool,
    ) -> FinanceCompanyReadFacts {
        FinanceCompanyReadFacts {
            read: ReadFacts {
                has_permission,
                purchased,
                enforcement_disabled,
            },
            company_scoped,
            asset_purchased,
        }
    }

    fn code(error: &Error) -> (&'static str, &'static str) {
        match error {
            PgTransactionError::Business(error) => (error.code, error.message),
            PgTransactionError::Persistence(error) => (error.code, error.code),
        }
    }

    #[test]
    fn gate_order_permission_then_purchase_then_company() {
        let denied = facts(false, false, false, false, false);
        assert_eq!(
            code(&read_authorized(&denied).unwrap_err()).0,
            "FINANCE_PERMISSION_REQUIRED"
        );
        let unpaid = facts(true, false, false, false, false);
        assert_eq!(
            code(&read_authorized(&unpaid).unwrap_err()).0,
            "PACKAGE_REQUIRED"
        );
        assert_eq!(
            code(&read_authorized(&unpaid).unwrap_err()).1,
            "An accounting product or included foundation is required."
        );
        let scoped_out = facts(true, true, false, false, false);
        assert_eq!(
            code(&company_authorized(&scoped_out).unwrap_err()).0,
            "COMPANY_FINANCE_REQUIRED"
        );
        let open = facts(true, false, true, true, false);
        assert!(read_authorized(&open).is_ok());
        assert!(company_authorized(&open).is_ok());
    }

    #[test]
    fn asset_gate_uses_alternative_purchase_message() {
        let unpaid = facts(true, true, false, true, false);
        let error = asset_authorized(&unpaid).unwrap_err();
        assert_eq!(code(&error).0, "PACKAGE_REQUIRED");
        assert_eq!(
            code(&error).1,
            "An accounting product or the actual included owner foundation is required."
        );
        let via_foundation = facts(true, false, false, false, true);
        assert!(asset_authorized(&via_foundation).is_ok());
        let disabled = facts(true, false, true, false, false);
        assert!(asset_authorized(&disabled).is_ok());
    }

    #[test]
    fn plan_binds_match_registered_statements() {
        for (kind, binds) in [
            (RD_REPORT_CHART_EXISTS, 2),
            (RD_REPORT_PACKAGE_LIST, 2),
            (RD_REPORT_CLOSING_LIST, 2),
            (RD_REPORT_ACCOUNT_LIST, 2),
            (RD_REPORT_PACKAGE, 2),
            (RD_REPORT_STATEMENT_HISTORY, 1),
            (RD_ASSET_REFERENCE_LIST, 1),
            (RD_ASSET_ROW, 2),
            (RD_ASSET_EVENT_LIST, 1),
            (RD_ASSET_DEPRECIATIONS, 1),
            (RD_ASSET_DISPOSAL_LIST, 1),
            (RD_ACTIVE_CHART_BASE_CURRENCY, 2),
            (RD_PLAN_ACCOUNTS, 2),
            (RD_PLAN_EDITIONS, 2),
            (RD_PLAN_SNAPSHOTS, 2),
            (RD_PLAN_EDITION_APPROVED_POINT, 3),
            (RD_PLAN_CATEGORY, 1),
            (FINANCE_RD_PLAN_ACTUAL, 5),
        ] {
            assert_eq!(read_statement(kind).unwrap().bind_count, binds, "{kind}");
        }
    }

    #[test]
    fn minor_and_variance_shaping() {
        assert_eq!(minor_to_decimal(0), "0.00");
        assert_eq!(minor_to_decimal(5), "0.05");
        assert_eq!(minor_to_decimal(-12345), "-123.45");
        assert_eq!(natural_minor(700, "revenue"), -700);
        assert_eq!(natural_minor(700, "other_income"), -700);
        assert_eq!(natural_minor(700, "liability"), -700);
        assert_eq!(natural_minor(700, "equity"), -700);
        assert_eq!(natural_minor(700, "asset"), 700);
        assert_eq!(natural_minor(700, "expense"), 700);
        assert_eq!(safe_variance(-250).unwrap(), -250);
        let overflow = safe_variance(9_007_199_254_740_992).unwrap_err();
        assert_eq!(code(&overflow).0, "MONEY_OVERFLOW");
    }

    #[test]
    fn canonical_dimensions_sort_keys() {
        let value = serde_json::json!({"region": "north", "costCentre": "cc-1"});
        assert_eq!(
            canonical_dimensions(&value).unwrap(),
            "{\"costCentre\":\"cc-1\",\"region\":\"north\"}"
        );
        assert_eq!(canonical_dimensions(&serde_json::json!({})).unwrap(), "{}");
        assert!(canonical_dimensions(&serde_json::json!({"a": 1})).is_err());
    }

    #[test]
    fn two_decimal_scale_recheck() {
        assert!(require_two_decimal_scale("THB", None).is_ok());
        assert!(require_two_decimal_scale("USD", Some(2)).is_ok());
        let unsupported = require_two_decimal_scale("JPY", None).unwrap_err();
        assert_eq!(code(&unsupported).0, "FINANCE_CURRENCY_SCALE_UNSUPPORTED");
        let required = require_two_decimal_scale("ZZZ", None).unwrap_err();
        assert_eq!(code(&required).0, "CURRENCY_SCALE_REQUIRED");
    }
}
