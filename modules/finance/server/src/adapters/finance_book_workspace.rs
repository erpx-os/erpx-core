//! Native Finance book workspace read for `GET .../finance/book-mappings`.
//!
//! Owner successor of the TS chain in `adapters/finance-books.ts`:
//! `financeBookWorkspace` gates the read with `withFinancePurchasedRead`
//! on the default `finance.accounting` capability (history purpose,
//! non-shared) and the application layer additionally requires
//! `finance.read`. The workspace object aggregates the seven registered
//! plans `finance_rd_book_workspace_definitions`,
//! `finance_rd_book_workspace_values`, `finance_rd_book_workspace_rules`,
//! `finance_rd_book_workspace_mappings`, `finance_rd_book_active_charts`,
//! `finance_rd_book_workspace_accounts` and
//! `finance_rd_contract_workspace_periods` (`native_finance_read_sql.rs`)
//! exactly like the TS `workspace` port returned them. Each plan
//! executes verbatim on the caller's serializable unit; only the `?`
//! placeholder is renumbered to Postgres `$1` form. The composition
//! backend witnesses the permission and purchase facts and supplies
//! them through [`ReadFacts`]; this module rechecks them before
//! reading.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection};

use super::downstream_reads::ReadFacts;
use super::native_finance_read_sql::{
    RD_BOOK_ACTIVE_CHARTS, RD_BOOK_WORKSPACE_ACCOUNTS, RD_BOOK_WORKSPACE_DEFINITIONS,
    RD_BOOK_WORKSPACE_MAPPINGS, RD_BOOK_WORKSPACE_RULES, RD_BOOK_WORKSPACE_VALUES,
    RD_CONTRACT_WORKSPACE_PERIODS, read_statement,
};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_BOOK_WORKSPACE_UNAVAILABLE",
        "The Finance book workspace is unavailable.",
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

/// Snapshot lock for the tables the seven workspace plans scan. SHARE
/// mode matches the sibling owner reads (no writer ownership is taken).
pub async fn lock_finance_book_workspace_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_dimension_definitions,finance_dimension_values,finance_book_rules,finance_book_account_mappings,finance_charts,finance_accounts,finance_periods IN SHARE MODE",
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
/// `finance.accounting` purchased read (history purpose). When package
/// enforcement is disabled the purchase fact is ignored, exactly like
/// `withFinancePurchasedRead` in the TypeScript adapter.
pub fn finance_book_workspace_authorized(facts: &ReadFacts) -> Result<(), Error> {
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

/// Book workspace: the Company's dimension definitions and values, book
/// rules with chart names, account mappings, active charts and
/// accounts, and open periods, exactly as the TS `workspace` port
/// returned them (object keys in the TS port order).
pub async fn read_finance_book_workspace(
    c: &mut PgConnection,
    company: &str,
    facts: &ReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    finance_book_workspace_authorized(facts)?;
    let definitions = json_rows(c, RD_BOOK_WORKSPACE_DEFINITIONS, &[Some(company)]).await?;
    let values = json_rows(c, RD_BOOK_WORKSPACE_VALUES, &[Some(company)]).await?;
    let rules = json_rows(c, RD_BOOK_WORKSPACE_RULES, &[Some(company)]).await?;
    let mappings = json_rows(c, RD_BOOK_WORKSPACE_MAPPINGS, &[Some(company)]).await?;
    let charts = json_rows(c, RD_BOOK_ACTIVE_CHARTS, &[Some(company)]).await?;
    let accounts = json_rows(c, RD_BOOK_WORKSPACE_ACCOUNTS, &[Some(company)]).await?;
    let periods = json_rows(c, RD_CONTRACT_WORKSPACE_PERIODS, &[Some(company)]).await?;
    Ok(serde_json::json!({
        "definitions": definitions,
        "values": values,
        "rules": rules,
        "mappings": mappings,
        "charts": charts,
        "accounts": accounts,
        "periods": periods,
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
        let cases: [(&str, &str); 7] = [
            (
                RD_BOOK_WORKSPACE_DEFINITIONS,
                "FROM finance_dimension_definitions WHERE company_id=? ORDER BY code",
            ),
            (
                RD_BOOK_WORKSPACE_VALUES,
                "FROM finance_dimension_values WHERE company_id=? ORDER BY dimension_id,code",
            ),
            (
                RD_BOOK_WORKSPACE_RULES,
                "FROM finance_book_rules r JOIN finance_charts p ON p.id=r.primary_chart_id",
            ),
            (
                RD_BOOK_WORKSPACE_MAPPINGS,
                "FROM finance_book_account_mappings m JOIN finance_book_rules r ON r.id=m.rule_id",
            ),
            (
                RD_BOOK_ACTIVE_CHARTS,
                "FROM finance_charts WHERE company_id=? AND status='active' ORDER BY name",
            ),
            (
                RD_BOOK_WORKSPACE_ACCOUNTS,
                "FROM finance_accounts WHERE company_id=? AND status='active' ORDER BY chart_id,code",
            ),
            (
                RD_CONTRACT_WORKSPACE_PERIODS,
                "FROM finance_periods WHERE company_id=? AND state='open' ORDER BY start_date DESC",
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
            postgres_sql("SELECT * FROM finance_charts WHERE company_id=? AND status='active'"),
            "SELECT * FROM finance_charts WHERE company_id=$1 AND status='active'"
        );
        assert_eq!(postgres_sql("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn validate_company_rejects_empty_and_overlong_scope() {
        assert!(valid_company("company-1").is_ok());
        assert_eq!(
            code(&valid_company("").unwrap_err()),
            "FINANCE_BOOK_WORKSPACE_UNAVAILABLE"
        );
        let overlong = "x".repeat(201);
        assert_eq!(
            code(&valid_company(&overlong).unwrap_err()),
            "FINANCE_BOOK_WORKSPACE_UNAVAILABLE"
        );
    }

    #[test]
    fn authorize_requires_permission_then_purchase() {
        let denied = finance_book_workspace_authorized(&ReadFacts {
            has_permission: false,
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&denied), "FINANCE_PERMISSION_REQUIRED");

        let unpurchased = finance_book_workspace_authorized(&ReadFacts {
            purchased: false,
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&unpurchased), "PACKAGE_REQUIRED");

        assert!(
            finance_book_workspace_authorized(&ReadFacts {
                purchased: false,
                enforcement_disabled: true,
                ..granted()
            })
            .is_ok()
        );
        assert!(finance_book_workspace_authorized(&granted()).is_ok());
    }

    #[test]
    fn parse_row_roundtrips_and_rejects_garbage() {
        let row = parse(
            r#"{"id":"rule-1","primary_name":"Main","secondary_name":"Second","status":"draft"}"#
                .to_owned(),
        )
        .unwrap();
        assert_eq!(row.get("status").and_then(Value::as_str), Some("draft"));
        assert_eq!(
            code(&parse("not-json".to_owned()).unwrap_err()),
            "FINANCE_BOOK_WORKSPACE_UNAVAILABLE"
        );
    }
}
