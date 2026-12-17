//! Native Finance due-draft workspace read for `GET .../finance/due-drafts`.
//!
//! Owner successor of the TS chain in `adapters/finance-due-drafts.ts`:
//! `financeDueWorkspace` gates the read with `withFinancePurchasedRead`
//! on `finance.accounting` (history purpose, non-shared) and the
//! application layer additionally requires a Holding-scoped assignment
//! (`FINANCE_SCHEDULE_HOLDING_REQUIRED`). The workspace rows come from
//! the registered plans `finance_rd_due_workspace_open` /
//! `finance_rd_due_workspace_scoped` (`native_finance_read_sql.rs`):
//! enforced package mode selects the scoped plan (which filters rows by
//! the Company's package grants), every other mode selects the open
//! plan, exactly like the TS `workspace` port. Both plans execute
//! verbatim on the caller's serializable unit; only the `?`
//! placeholder is renumbered to Postgres `$1` form. The composition
//! backend witnesses the permission, purchase and Holding-scope facts
//! and supplies them through [`ReadFacts`] plus its arguments; this
//! module rechecks them before reading.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection};

use super::downstream_reads::ReadFacts;
use super::native_finance_read_sql::{
    RD_DUE_WORKSPACE_OPEN, RD_DUE_WORKSPACE_SCOPED, read_statement,
};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_DUE_WORKSPACE_UNAVAILABLE",
        "The Finance due-draft workspace is unavailable.",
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

/// Snapshot lock for the tables the workspace plans scan. The scoped
/// plan also reads the Company package-grant tables, so they are
/// locked in the same statement; SHARE mode matches the sibling owner
/// reads (no writer ownership is taken).
pub async fn lock_finance_due_workspace_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE finance_due_drafts,company_package_grants,company_package_history_rights IN SHARE MODE",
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

/// TS gate order: `finance.read` (route and service), then the
/// `finance.accounting` purchased read (history purpose), then the
/// Holding-scope requirement of the application layer. When package
/// enforcement is disabled the purchase fact is ignored, exactly like
/// `withFinancePurchasedRead` in the TypeScript adapter.
pub fn finance_due_workspace_authorized(
    facts: &ReadFacts,
    holding_scope: bool,
) -> Result<(), Error> {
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
    if !holding_scope {
        return Err(forbidden(
            "FINANCE_SCHEDULE_HOLDING_REQUIRED",
            "Schedule Company-wide Finance drafts with a Holding Finance assignment.",
        ));
    }
    Ok(())
}

/// Renumber plan `?` placeholders to Postgres `$n`. The workspace
/// plans carry one bind and no `?` inside string literals, so a
/// positional rewrite is exact.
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

/// Due-draft workspace rows: the Company's scheduled Finance drafts,
/// newest run first (500 at most), from the registered open or scoped
/// plan selected by the caller's enforcement mode.
pub async fn read_finance_due_workspace(
    c: &mut PgConnection,
    company: &str,
    facts: &ReadFacts,
    holding_scope: bool,
    enforced: bool,
) -> Result<Vec<Value>, Error> {
    serializable(c).await?;
    valid_company(company)?;
    finance_due_workspace_authorized(facts, holding_scope)?;
    let kind = if enforced {
        RD_DUE_WORKSPACE_SCOPED
    } else {
        RD_DUE_WORKSPACE_OPEN
    };
    let plan = read_statement(kind).ok_or_else(unavailable)?;
    if plan.bind_count != 1 {
        return Err(unavailable());
    }
    let sql = format!(
        "SELECT to_jsonb(t)::text FROM ({}) t",
        postgres_sql(plan.sql)
    );
    sqlx::query_scalar::<_, String>(sqlx::AssertSqlSafe(sql))
        .bind(company)
        .fetch_all(&mut *c)
        .await?
        .into_iter()
        .map(parse)
        .collect()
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
    fn workspace_plans_resolve_with_registered_bind_counts() {
        for kind in [RD_DUE_WORKSPACE_OPEN, RD_DUE_WORKSPACE_SCOPED] {
            let plan = read_statement(kind).unwrap();
            assert_eq!(plan.bind_count, 1, "{kind}");
            assert!(plan.sql.contains("FROM finance_due_drafts d"), "{kind}");
            assert!(plan.sql.contains("WHERE d.company_id=?"), "{kind}");
            assert!(
                plan.sql.contains("ORDER BY run_on DESC,created_at DESC"),
                "{kind}"
            );
            assert!(plan.sql.contains("LIMIT 500"), "{kind}");
        }
        let scoped = read_statement(RD_DUE_WORKSPACE_SCOPED).unwrap();
        assert!(scoped.sql.contains("finance-advanced"), "scoped plan");
        assert!(
            scoped.sql.contains("company_package_history_rights"),
            "scoped plan"
        );
        let open = read_statement(RD_DUE_WORKSPACE_OPEN).unwrap();
        assert!(
            open.sql.contains("AND TRUE"),
            "open plan mirrors TS open read"
        );
    }

    #[test]
    fn postgres_sql_renumbers_the_single_bind() {
        assert_eq!(
            postgres_sql("SELECT d.* FROM finance_due_drafts d WHERE d.company_id=?"),
            "SELECT d.* FROM finance_due_drafts d WHERE d.company_id=$1"
        );
    }

    #[test]
    fn validate_company_rejects_empty_and_overlong_scope() {
        assert!(valid_company("company-1").is_ok());
        assert_eq!(
            code(&valid_company("").unwrap_err()),
            "FINANCE_DUE_WORKSPACE_UNAVAILABLE"
        );
        let overlong = "x".repeat(201);
        assert_eq!(
            code(&valid_company(&overlong).unwrap_err()),
            "FINANCE_DUE_WORKSPACE_UNAVAILABLE"
        );
    }

    #[test]
    fn authorize_requires_permission_then_purchase_then_holding_scope() {
        let denied = finance_due_workspace_authorized(
            &ReadFacts {
                has_permission: false,
                ..granted()
            },
            true,
        )
        .unwrap_err();
        assert_eq!(code(&denied), "FINANCE_PERMISSION_REQUIRED");

        let unpurchased = finance_due_workspace_authorized(
            &ReadFacts {
                purchased: false,
                ..granted()
            },
            true,
        )
        .unwrap_err();
        assert_eq!(code(&unpurchased), "PACKAGE_REQUIRED");

        let unscoped = finance_due_workspace_authorized(&granted(), false).unwrap_err();
        match &unscoped {
            Error::Business(error) => {
                assert_eq!(error.kind, FailureKind::Forbidden);
                assert_eq!(error.code, "FINANCE_SCHEDULE_HOLDING_REQUIRED");
                assert_eq!(
                    error.message,
                    "Schedule Company-wide Finance drafts with a Holding Finance assignment."
                );
            }
            Error::Persistence(_) => panic!("holding-scope denial must stay a business error"),
        }

        // Purchase is checked before Holding scope (TS gate order), and
        // disabled enforcement ignores the purchase fact entirely.
        let unpurchased_unscoped = finance_due_workspace_authorized(
            &ReadFacts {
                purchased: false,
                ..granted()
            },
            false,
        )
        .unwrap_err();
        assert_eq!(code(&unpurchased_unscoped), "PACKAGE_REQUIRED");
        assert!(
            finance_due_workspace_authorized(
                &ReadFacts {
                    purchased: false,
                    enforcement_disabled: true,
                    ..granted()
                },
                true,
            )
            .is_ok()
        );
    }

    #[test]
    fn parse_row_roundtrips_and_rejects_garbage() {
        let row =
            parse(r#"{"id":"draft-1","kind":"billing","status":"scheduled"}"#.to_owned()).unwrap();
        assert_eq!(row.get("kind").and_then(Value::as_str), Some("billing"));
        assert_eq!(
            code(&parse("not-json".to_owned()).unwrap_err()),
            "FINANCE_DUE_WORKSPACE_UNAVAILABLE"
        );
    }
}
