//! Native Finance business-contract workspace read for
//! `GET .../finance/business-contracts`.
//!
//! Owner successor of the TS chain in
//! `adapters/finance-business-contracts.ts`: `businessContractWorkspace`
//! gates the read with `withFinancePurchasedRead` on the default
//! `finance.accounting` capability (history purpose, non-shared) and
//! the application layer additionally requires `finance.read`. The
//! workspace object aggregates the eight registered plans
//! `finance_rd_contract_workspace_contracts`,
//! `finance_rd_contract_workspace_bills`,
//! `finance_rd_contract_workspace_recognitions`,
//! `finance_rd_contract_workspace_accounts`,
//! `finance_rd_contract_workspace_customers`,
//! `finance_rd_contract_workspace_charts`,
//! `finance_rd_contract_workspace_periods` and
//! `finance_rd_contract_workspace_corrections`
//! (`native_finance_read_sql.rs`) exactly like the TS repository ports
//! returned them. Each plan executes verbatim on the caller's
//! serializable unit; only the `?` placeholder is renumbered to
//! Postgres `$1` form. The composition backend witnesses the
//! permission and purchase facts and supplies them through
//! [`ReadFacts`]; this module rechecks them before reading.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection};

use super::downstream_reads::ReadFacts;
use super::native_finance_read_sql::{
    RD_CONTRACT_WORKSPACE_ACCOUNTS, RD_CONTRACT_WORKSPACE_BILLS, RD_CONTRACT_WORKSPACE_CHARTS,
    RD_CONTRACT_WORKSPACE_CONTRACTS, RD_CONTRACT_WORKSPACE_CORRECTIONS,
    RD_CONTRACT_WORKSPACE_CUSTOMERS, RD_CONTRACT_WORKSPACE_PERIODS,
    RD_CONTRACT_WORKSPACE_RECOGNITIONS, read_statement,
};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_BUSINESS_CONTRACT_WORKSPACE_UNAVAILABLE",
        "The Finance business-contract workspace is unavailable.",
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

/// Snapshot lock for the tables the eight workspace plans scan. SHARE
/// mode matches the sibling owner reads (no writer ownership is taken).
pub async fn lock_finance_business_contract_workspace_sources(
    c: &mut PgConnection,
) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_business_contracts,finance_business_billing_runs,finance_invoices,finance_recognition_runs,finance_accounts,finance_parties,finance_charts,finance_book_rules,finance_periods,finance_billing_corrections IN SHARE MODE",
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
pub fn finance_business_contract_workspace_authorized(facts: &ReadFacts) -> Result<(), Error> {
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

/// Business-contract workspace: the Company's corrections, contracts
/// with effective billing runs, recognitions, accounts, customers,
/// charts and open periods, exactly as the TS repository ports
/// returned them (object keys in the TS port order).
pub async fn read_finance_business_contract_workspace(
    c: &mut PgConnection,
    company: &str,
    facts: &ReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    finance_business_contract_workspace_authorized(facts)?;
    let contracts = json_rows(c, RD_CONTRACT_WORKSPACE_CONTRACTS, &[Some(company)]).await?;
    let bills = json_rows(c, RD_CONTRACT_WORKSPACE_BILLS, &[Some(company)]).await?;
    let recognitions = json_rows(c, RD_CONTRACT_WORKSPACE_RECOGNITIONS, &[Some(company)]).await?;
    let accounts = json_rows(c, RD_CONTRACT_WORKSPACE_ACCOUNTS, &[Some(company)]).await?;
    let parties = json_rows(c, RD_CONTRACT_WORKSPACE_CUSTOMERS, &[Some(company)]).await?;
    let charts = json_rows(c, RD_CONTRACT_WORKSPACE_CHARTS, &[Some(company)]).await?;
    let periods = json_rows(c, RD_CONTRACT_WORKSPACE_PERIODS, &[Some(company)]).await?;
    let corrections = json_rows(c, RD_CONTRACT_WORKSPACE_CORRECTIONS, &[Some(company)]).await?;
    Ok(serde_json::json!({
        "corrections": corrections,
        "contracts": contracts,
        "bills": bills,
        "recognitions": recognitions,
        "accounts": accounts,
        "parties": parties,
        "charts": charts,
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
        let cases: [(&str, &str); 8] = [
            (
                RD_CONTRACT_WORKSPACE_CONTRACTS,
                "FROM finance_business_contracts WHERE company_id=? ORDER BY created_at DESC LIMIT 200",
            ),
            (
                RD_CONTRACT_WORKSPACE_BILLS,
                "FROM finance_business_billing_runs b",
            ),
            (
                RD_CONTRACT_WORKSPACE_RECOGNITIONS,
                "FROM finance_recognition_runs WHERE company_id=? ORDER BY created_at DESC LIMIT 500",
            ),
            (
                RD_CONTRACT_WORKSPACE_ACCOUNTS,
                "FROM finance_accounts WHERE company_id=? AND status='active' ORDER BY code",
            ),
            (
                RD_CONTRACT_WORKSPACE_CUSTOMERS,
                "FROM finance_parties WHERE company_id=? AND kind='customer' AND status='active'",
            ),
            (
                RD_CONTRACT_WORKSPACE_CHARTS,
                "FROM finance_charts c WHERE c.company_id=? AND c.status='active'",
            ),
            (
                RD_CONTRACT_WORKSPACE_PERIODS,
                "FROM finance_periods WHERE company_id=? AND state='open' ORDER BY start_date DESC",
            ),
            (
                RD_CONTRACT_WORKSPACE_CORRECTIONS,
                "FROM finance_billing_corrections WHERE company_id=? ORDER BY created_at DESC LIMIT 500",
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
            postgres_sql("SELECT * FROM finance_business_contracts WHERE company_id=?"),
            "SELECT * FROM finance_business_contracts WHERE company_id=$1"
        );
        assert_eq!(postgres_sql("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn validate_company_rejects_empty_and_overlong_scope() {
        assert!(valid_company("company-1").is_ok());
        assert_eq!(
            code(&valid_company("").unwrap_err()),
            "FINANCE_BUSINESS_CONTRACT_WORKSPACE_UNAVAILABLE"
        );
        let overlong = "x".repeat(201);
        assert_eq!(
            code(&valid_company(&overlong).unwrap_err()),
            "FINANCE_BUSINESS_CONTRACT_WORKSPACE_UNAVAILABLE"
        );
    }

    #[test]
    fn authorize_requires_permission_then_purchase() {
        let denied = finance_business_contract_workspace_authorized(&ReadFacts {
            has_permission: false,
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&denied), "FINANCE_PERMISSION_REQUIRED");

        let unpurchased = finance_business_contract_workspace_authorized(&ReadFacts {
            purchased: false,
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&unpurchased), "PACKAGE_REQUIRED");

        assert!(
            finance_business_contract_workspace_authorized(&ReadFacts {
                purchased: false,
                enforcement_disabled: true,
                ..granted()
            })
            .is_ok()
        );
        assert!(finance_business_contract_workspace_authorized(&granted()).is_ok());
    }

    #[test]
    fn parse_row_roundtrips_and_rejects_garbage() {
        let row = parse(r#"{"id":"contract-1","status":"active"}"#.to_owned()).unwrap();
        assert_eq!(row.get("status").and_then(Value::as_str), Some("active"));
        assert_eq!(
            code(&parse("not-json".to_owned()).unwrap_err()),
            "FINANCE_BUSINESS_CONTRACT_WORKSPACE_UNAVAILABLE"
        );
    }
}
