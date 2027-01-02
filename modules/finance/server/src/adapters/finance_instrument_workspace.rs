//! Native Finance instrument workspace read for `GET .../finance/instruments`.
//!
//! Owner successor of the TS chain in `adapters/finance-instruments.ts`:
//! `instrumentWorkspace` gates the read with `withFinancePurchasedRead`
//! on the `finance.advanced` capability (history purpose, non-shared)
//! and the application layer additionally requires `finance.read`. The
//! workspace object aggregates the five registered plans
//! `finance_rd_instrument_edition_list`, `finance_rd_instrument_run_list`,
//! `finance_rd_instrument_account_options`,
//! `finance_rd_asset_policy_workspace_periods` and
//! `finance_rd_instrument_workspace_bank` (`native_finance_read_sql.rs`)
//! exactly like the TS `workspace` port returned them. Each plan
//! executes verbatim on the caller's serializable unit; only the `?`
//! placeholder is renumbered to Postgres `$1` form. The composition
//! backend witnesses the permission and the `finance.advanced`
//! purchase facts and supplies them through [`ReadFacts`]; this module
//! rechecks them before reading.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection};

use super::downstream_reads::ReadFacts;
use super::native_finance_read_sql::{
    FINANCE_RD_INSTRUMENT_ACCOUNT_OPTIONS, FINANCE_RD_INSTRUMENT_EDITION_LIST,
    FINANCE_RD_INSTRUMENT_RUN_LIST, RD_ASSET_POLICY_WORKSPACE_PERIODS,
    RD_INSTRUMENT_WORKSPACE_BANK, read_statement,
};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_INSTRUMENT_WORKSPACE_UNAVAILABLE",
        "The Finance instrument workspace is unavailable.",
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

/// Snapshot lock for the tables the five workspace plans scan. SHARE
/// mode matches the sibling owner reads (no writer ownership is taken).
pub async fn lock_finance_instrument_workspace_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_instrument_editions,finance_instrument_runs,finance_accounts,finance_charts,finance_book_rules,finance_periods,finance_bank_transactions,finance_bank_statements IN SHARE MODE",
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

/// TS gate order: `finance.read` (route and application), then the
/// `finance.advanced` purchased read (history purpose). When package
/// enforcement is disabled the purchase fact is ignored, exactly like
/// `withFinancePurchasedRead` in the TypeScript adapter.
pub fn finance_instrument_workspace_authorized(facts: &ReadFacts) -> Result<(), Error> {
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

/// Renumber plan `?` placeholders to Postgres `$n`. The workspace plans
/// carry one bind and no `?` inside string literals, so a positional
/// rewrite is exact.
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

/// Execute a plan whose binds are all text (or null).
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

/// Instrument workspace: the Company's editions, runs, chart account
/// options, open periods and bank candidates, exactly as the TS
/// `workspace` port returned them (object keys in the TS port order).
pub async fn read_finance_instrument_workspace(
    c: &mut PgConnection,
    company: &str,
    facts: &ReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    finance_instrument_workspace_authorized(facts)?;
    let editions = json_rows(c, FINANCE_RD_INSTRUMENT_EDITION_LIST, &[Some(company)]).await?;
    let runs = json_rows(c, FINANCE_RD_INSTRUMENT_RUN_LIST, &[Some(company)]).await?;
    let accounts = json_rows(c, FINANCE_RD_INSTRUMENT_ACCOUNT_OPTIONS, &[Some(company)]).await?;
    let periods = json_rows(c, RD_ASSET_POLICY_WORKSPACE_PERIODS, &[Some(company)]).await?;
    let bank = json_rows(c, RD_INSTRUMENT_WORKSPACE_BANK, &[Some(company)]).await?;
    Ok(serde_json::json!({
        "editions": editions,
        "runs": runs,
        "accounts": accounts,
        "periods": periods,
        "bank": bank,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(error: &Error) -> &str {
        match error {
            Error::Business(error) => &error.code,
            Error::Persistence(error) => error.code,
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
    fn workspace_plans_resolve_with_one_company_bind_each() {
        let cases: [(&str, &str); 5] = [
            (
                FINANCE_RD_INSTRUMENT_EDITION_LIST,
                "FROM finance_instrument_editions WHERE company_id=? ORDER BY created_at DESC,id LIMIT 500",
            ),
            (
                FINANCE_RD_INSTRUMENT_RUN_LIST,
                "FROM finance_instrument_runs WHERE company_id=? ORDER BY created_at DESC,id LIMIT 500",
            ),
            (
                FINANCE_RD_INSTRUMENT_ACCOUNT_OPTIONS,
                "FROM finance_accounts a JOIN finance_charts c ON c.id=a.chart_id",
            ),
            (
                RD_ASSET_POLICY_WORKSPACE_PERIODS,
                "FROM finance_periods WHERE company_id=? AND state='open' ORDER BY start_date",
            ),
            (
                RD_INSTRUMENT_WORKSPACE_BANK,
                "FROM finance_bank_transactions t JOIN finance_bank_statements s",
            ),
        ];
        for (kind, fragment) in cases {
            let plan = read_statement(kind).unwrap();
            assert_eq!(plan.bind_count, 1, "{kind}");
            assert!(plan.sql.contains(fragment), "{kind}: {}", plan.sql);
        }
    }

    #[test]
    fn postgres_sql_renumbers_the_single_bind() {
        assert_eq!(
            postgres_sql("SELECT * FROM finance_instrument_runs WHERE company_id=?"),
            "SELECT * FROM finance_instrument_runs WHERE company_id=$1"
        );
        assert_eq!(postgres_sql("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn validate_company_rejects_empty_and_overlong_scope() {
        assert!(valid_company("company-1").is_ok());
        assert_eq!(
            code(&valid_company("").unwrap_err()),
            "FINANCE_INSTRUMENT_WORKSPACE_UNAVAILABLE"
        );
        let overlong = "x".repeat(201);
        assert_eq!(
            code(&valid_company(&overlong).unwrap_err()),
            "FINANCE_INSTRUMENT_WORKSPACE_UNAVAILABLE"
        );
    }

    #[test]
    fn authorize_requires_permission_then_advanced_purchase() {
        let denied = finance_instrument_workspace_authorized(&ReadFacts {
            has_permission: false,
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&denied), "FINANCE_PERMISSION_REQUIRED");

        let unpurchased = finance_instrument_workspace_authorized(&ReadFacts {
            purchased: false,
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&unpurchased), "PACKAGE_REQUIRED");

        assert!(
            finance_instrument_workspace_authorized(&ReadFacts {
                purchased: false,
                enforcement_disabled: true,
                ..granted()
            })
            .is_ok()
        );
        assert!(finance_instrument_workspace_authorized(&granted()).is_ok());
    }

    #[test]
    fn parse_row_roundtrips_and_rejects_garbage() {
        let row = parse(r#"{"id":"inst-1","status":"draft"}"#.to_owned()).unwrap();
        assert_eq!(row.get("status").and_then(Value::as_str), Some("draft"));
        assert_eq!(
            code(&parse("not-json".to_owned()).unwrap_err()),
            "FINANCE_INSTRUMENT_WORKSPACE_UNAVAILABLE"
        );
    }
}
