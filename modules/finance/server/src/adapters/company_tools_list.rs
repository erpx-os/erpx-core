//! Native Finance company-tools list read for `GET .../finance/company-tools`.
//!
//! Owner successor of the TS `financeCompanyTools` chain
//! (`adapters/finance-company-tools.ts` → `application/company-tools.ts`):
//! every tool row of the selected Company, ordered by tool, returned as
//! the route's bare `data` array. The read executes the registered
//! `finance_rd_company_tool_list` plan (`native_finance_read_sql.rs`)
//! verbatim on the caller's serializable unit, exactly like the payments
//! list in `downstream_reads.rs`; only the `?` placeholder is renumbered
//! to Postgres `$n` form. The TS adapter gates the read with
//! `withFinancePurchasedRead(..., "finance.accounting", true)`; the
//! composition backend witnesses that gate and supplies the decided
//! [`ReadFacts`], and this module rechecks permission + purchase before
//! reading.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection};

use super::downstream_reads::ReadFacts;
use super::native_finance_read_sql::{FINANCE_RD_COMPANY_TOOL_LIST, read_statement};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_COMPANY_TOOLS_LIST_UNAVAILABLE",
        "The company tools list is unavailable.",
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

/// Snapshot lock for the table the read scans. Shared mode matches the
/// sibling owner reads: no writer ownership is taken.
pub async fn lock_company_tools_list_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query("LOCK TABLE finance_company_tools IN SHARE MODE")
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

/// Company-tools gate (`finance.accounting` purchase, shared-configuration
/// read in the TS adapter).
pub fn company_tools_list_authorized(facts: &ReadFacts) -> Result<(), Error> {
    authorize_read(facts)
}

/// Renumber plan `?` placeholders to Postgres `$n`. The plan used here
/// carries no `?` inside string literals, so a positional rewrite is exact.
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

/// Company tools (`finance_rd_company_tool_list`): the Company's tool rows
/// ordered by tool, exactly as the TS `rows` port returned them.
pub async fn read_company_tools_list(
    c: &mut PgConnection,
    company: &str,
    facts: &ReadFacts,
) -> Result<Vec<Value>, Error> {
    serializable(c).await?;
    valid_company(company)?;
    company_tools_list_authorized(facts)?;
    json_rows(c, FINANCE_RD_COMPANY_TOOL_LIST, &[Some(company)]).await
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

    #[test]
    fn company_tool_plan_resolves_with_one_company_bind() {
        let plan = read_statement(FINANCE_RD_COMPANY_TOOL_LIST).unwrap();
        assert_eq!(plan.bind_count, 1);
        assert!(plan.sql.contains("FROM finance_company_tools"));
        assert!(plan.sql.contains("WHERE company_id=?"));
        assert!(plan.sql.contains("ORDER BY tool"));
    }

    #[test]
    fn postgres_sql_renumbers_placeholders_in_order() {
        assert_eq!(
            postgres_sql("SELECT * FROM t WHERE a=? AND b=?"),
            "SELECT * FROM t WHERE a=$1 AND b=$2"
        );
        assert_eq!(postgres_sql("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn validate_company_rejects_empty_and_overlong_scope() {
        assert!(valid_company("company-1").is_ok());
        assert_eq!(
            code(&valid_company("").unwrap_err()),
            "FINANCE_COMPANY_TOOLS_LIST_UNAVAILABLE"
        );
        let overlong = "x".repeat(201);
        assert_eq!(
            code(&valid_company(&overlong).unwrap_err()),
            "FINANCE_COMPANY_TOOLS_LIST_UNAVAILABLE"
        );
    }

    #[test]
    fn authorize_requires_permission_then_purchase() {
        let denied = company_tools_list_authorized(&ReadFacts {
            has_permission: false,
            purchased: true,
            enforcement_disabled: false,
        })
        .unwrap_err();
        assert_eq!(code(&denied), "FINANCE_PERMISSION_REQUIRED");
        let unpurchased = company_tools_list_authorized(&ReadFacts {
            has_permission: true,
            purchased: false,
            enforcement_disabled: false,
        })
        .unwrap_err();
        assert_eq!(code(&unpurchased), "PACKAGE_REQUIRED");
        assert!(
            company_tools_list_authorized(&ReadFacts {
                has_permission: true,
                purchased: false,
                enforcement_disabled: true,
            })
            .is_ok()
        );
        assert!(
            company_tools_list_authorized(&ReadFacts {
                has_permission: true,
                purchased: true,
                enforcement_disabled: false,
            })
            .is_ok()
        );
    }

    #[test]
    fn parse_row_roundtrips_and_rejects_garbage() {
        let row = parse(r#"{"tool":"planning","enabled":1,"version":2}"#.to_owned()).unwrap();
        assert_eq!(row.get("tool").and_then(Value::as_str), Some("planning"));
        assert_eq!(
            code(&parse("not-json".to_owned()).unwrap_err()),
            "FINANCE_COMPANY_TOOLS_LIST_UNAVAILABLE"
        );
    }
}
