//! Native Finance accrual-schedule page read for
//! `GET .../finance/accrual-schedules`.
//!
//! Owner successor of the TS chain in `adapters/finance-accruals.ts`:
//! `accrualSchedulePage` gates the read with `withFinancePurchasedRead`
//! on the default `finance.accounting` capability (history purpose,
//! non-shared) and the application layer additionally requires
//! `finance.read`. The page object aggregates the three registered
//! plans `finance_rd_accrual_schedule_rows`,
//! `finance_rd_accrual_run_rows` and `finance_rd_active_account_list`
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
    FINANCE_RD_ACCRUAL_RUN_ROWS, FINANCE_RD_ACCRUAL_SCHEDULE_ROWS, RD_ACTIVE_ACCOUNT_LIST,
    read_statement,
};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_ACCRUAL_WORKSPACE_UNAVAILABLE",
        "The Finance accrual workspace is unavailable.",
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

/// Snapshot lock for the tables the three page plans scan. SHARE mode
/// matches the sibling owner reads (no writer ownership is taken).
pub async fn lock_finance_accrual_workspace_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_accrual_schedules,finance_accrual_schedule_runs,finance_accounts IN SHARE MODE",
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
pub fn finance_accrual_workspace_authorized(facts: &ReadFacts) -> Result<(), Error> {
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

/// Renumber plan `?` placeholders to Postgres `$n`. The page plans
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

fn fence_once(sql: &str, fragment: &str, replacement: &str) -> Result<String, Error> {
    if sql.matches(fragment).count() != 1 {
        return Err(unavailable());
    }
    Ok(sql.replacen(fragment, replacement, 1))
}

fn fenced_sql(kind: &str, sql: &str) -> Result<String, Error> {
    match kind {
        FINANCE_RD_ACCRUAL_SCHEDULE_ROWS => {
            let sql = fence_once(
                sql,
                "JOIN finance_accounts da ON da.id=s.debit_account_id",
                "JOIN finance_accounts da ON da.id=s.debit_account_id AND da.company_id=s.company_id",
            )?;
            fence_once(
                &sql,
                "JOIN finance_accounts ca ON ca.id=s.credit_account_id",
                "JOIN finance_accounts ca ON ca.id=s.credit_account_id AND ca.company_id=s.company_id",
            )
        }
        FINANCE_RD_ACCRUAL_RUN_ROWS => fence_once(
            sql,
            "JOIN finance_accrual_schedules s ON s.id=r.schedule_id",
            "JOIN finance_accrual_schedules s ON s.id=r.schedule_id AND s.company_id=r.company_id",
        ),
        RD_ACTIVE_ACCOUNT_LIST => Ok(sql.to_owned()),
        _ => Err(unavailable()),
    }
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
        postgres_sql(&fenced_sql(kind, plan.sql)?)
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

/// Accrual-schedule page: the Company's schedules with account names,
/// their runs and active accounts, exactly as the TS repository ports
/// returned them (object keys in the TS port order).
pub async fn read_finance_accrual_workspace(
    c: &mut PgConnection,
    company: &str,
    facts: &ReadFacts,
) -> Result<Value, Error> {
    serializable(c).await?;
    valid_company(company)?;
    finance_accrual_workspace_authorized(facts)?;
    let schedules = json_rows(c, FINANCE_RD_ACCRUAL_SCHEDULE_ROWS, &[Some(company)]).await?;
    let runs = json_rows(c, FINANCE_RD_ACCRUAL_RUN_ROWS, &[Some(company)]).await?;
    let accounts = json_rows(c, RD_ACTIVE_ACCOUNT_LIST, &[Some(company)]).await?;
    Ok(serde_json::json!({
        "schedules": schedules,
        "runs": runs,
        "accounts": accounts,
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
    fn page_plans_resolve_with_one_company_bind_each() {
        let cases: [(&str, &str); 3] = [
            (
                FINANCE_RD_ACCRUAL_SCHEDULE_ROWS,
                "FROM finance_accrual_schedules s JOIN finance_accounts da ON da.id=s.d",
            ),
            (
                FINANCE_RD_ACCRUAL_RUN_ROWS,
                "FROM finance_accrual_schedule_runs r JOIN finance_accrual_schedules s ON s.id=r.schedule_id WHERE r.company_id=?",
            ),
            (
                RD_ACTIVE_ACCOUNT_LIST,
                "FROM finance_accounts WHERE company_id=? AND status='active' ORDER BY code",
            ),
        ];
        for (kind, fragment) in cases {
            let plan = read_statement(kind).unwrap();
            assert_eq!(plan.bind_count, 1, "{kind}");
            assert!(plan.sql.contains(fragment), "{kind}: {}", plan.sql);
        }
    }

    #[test]
    fn fenced_sql_adds_same_company_to_schedule_account_and_run_joins() {
        let cases: [(&str, &[&str]); 3] = [
            (
                FINANCE_RD_ACCRUAL_SCHEDULE_ROWS,
                &[
                    "JOIN finance_accounts da ON da.id=s.debit_account_id AND da.company_id=s.company_id",
                    "JOIN finance_accounts ca ON ca.id=s.credit_account_id AND ca.company_id=s.company_id",
                ],
            ),
            (
                FINANCE_RD_ACCRUAL_RUN_ROWS,
                &["JOIN finance_accrual_schedules s ON s.id=r.schedule_id AND s.company_id=r.company_id"],
            ),
            (RD_ACTIVE_ACCOUNT_LIST, &[]),
        ];
        for (kind, fragments) in cases {
            let plan = read_statement(kind).unwrap();
            let fenced = fenced_sql(kind, plan.sql).unwrap();
            assert_eq!(fenced.matches('?').count(), 1, "{kind}");
            for fragment in fragments {
                assert!(fenced.contains(fragment), "{kind}: {fenced}");
            }
        }
        let drifted = fenced_sql(FINANCE_RD_ACCRUAL_SCHEDULE_ROWS, "SELECT 1").unwrap_err();
        assert_eq!(code(&drifted), "FINANCE_ACCRUAL_WORKSPACE_UNAVAILABLE");
        let unknown = fenced_sql("unknown_kind", "SELECT 1").unwrap_err();
        assert_eq!(code(&unknown), "FINANCE_ACCRUAL_WORKSPACE_UNAVAILABLE");
    }

    #[test]
    fn postgres_sql_renumbers_the_single_bind() {
        assert_eq!(
            postgres_sql("SELECT id,code FROM finance_accounts WHERE company_id=?"),
            "SELECT id,code FROM finance_accounts WHERE company_id=$1"
        );
        assert_eq!(postgres_sql("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn validate_company_rejects_empty_and_overlong_scope() {
        assert!(valid_company("company-1").is_ok());
        assert_eq!(
            code(&valid_company("").unwrap_err()),
            "FINANCE_ACCRUAL_WORKSPACE_UNAVAILABLE"
        );
        let overlong = "x".repeat(201);
        assert_eq!(
            code(&valid_company(&overlong).unwrap_err()),
            "FINANCE_ACCRUAL_WORKSPACE_UNAVAILABLE"
        );
    }

    #[test]
    fn authorize_requires_permission_then_purchase() {
        let denied = finance_accrual_workspace_authorized(&ReadFacts {
            has_permission: false,
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&denied), "FINANCE_PERMISSION_REQUIRED");

        let unpurchased = finance_accrual_workspace_authorized(&ReadFacts {
            purchased: false,
            ..granted()
        })
        .unwrap_err();
        assert_eq!(code(&unpurchased), "PACKAGE_REQUIRED");

        assert!(
            finance_accrual_workspace_authorized(&ReadFacts {
                purchased: false,
                enforcement_disabled: true,
                ..granted()
            })
            .is_ok()
        );
        assert!(finance_accrual_workspace_authorized(&granted()).is_ok());
    }

    #[test]
    fn parse_row_roundtrips_and_rejects_garbage() {
        let row = parse(r#"{"id":"accrual-1","status":"active"}"#.to_owned()).unwrap();
        assert_eq!(row.get("status").and_then(Value::as_str), Some("active"));
        assert_eq!(
            code(&parse("not-json".to_owned()).unwrap_err()),
            "FINANCE_ACCRUAL_WORKSPACE_UNAVAILABLE"
        );
    }
}
