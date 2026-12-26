//! Native Finance accounting-profiles list and financial-events reads for
//! `GET .../finance/accounting-profiles` and `GET .../finance/financial-events`.
//!
//! Owner successors of the TS chains in `adapters/accounting-profiles.ts`:
//! the profiles list (`accountingProfiles`) and the chart-scoped event
//! history (`financialEvents`, which first requires the ledger to exist
//! in the Company). Both reads execute the registered plans
//! `finance_rd_profile_list`, `finance_rd_profile_events` and
//! `finance_rd_accounting_profile_chart_exists`
//! (`native_finance_read_sql.rs`) verbatim on the caller's serializable
//! unit, exactly like the payments list in `downstream_reads.rs`; only
//! the `?` placeholders are renumbered to Postgres `$n` form. Missing
//! event dates bind as plan NULLs, which the registered plan reads as
//! open-ended, exactly like the TS `?? null` binds. The TS adapter gates
//! both reads with `withFinancePurchasedRead` on `finance.accounting`
//! (shared-configuration for the profiles list); the composition backend
//! witnesses those gates and supplies the decided [`ReadFacts`], and this
//! module rechecks permission + purchase before reading.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection};

use super::downstream_reads::ReadFacts;
use super::native_finance_read_sql::{
    FINANCE_RD_ACCOUNTING_PROFILE_CHART_EXISTS, RD_PROFILE_EVENTS, RD_PROFILE_LIST, read_statement,
};

type Error = PgTransactionError<BusinessError>;

fn list_unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_ACCOUNTING_PROFILES_LIST_UNAVAILABLE",
        "The accounting profiles list is unavailable.",
    )
    .into()
}

fn events_unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_FINANCIAL_EVENTS_UNAVAILABLE",
        "The financial events are unavailable.",
    )
    .into()
}

fn forbidden(code: &'static str, message: &'static str) -> Error {
    BusinessError::new(FailureKind::Forbidden, code, message).into()
}

fn chart_not_found() -> Error {
    BusinessError::new(
        FailureKind::NotFound,
        "CHART_NOT_FOUND",
        "Ledger not found in this Company.",
    )
    .into()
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

/// Snapshot lock for the tables the profiles list scans (the join reads
/// the chart name and base currency). Shared mode matches the sibling
/// owner reads: no writer ownership is taken.
pub async fn lock_accounting_profiles_list_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query("LOCK TABLE finance_accounting_profiles,finance_charts IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}

/// Snapshot lock for the tables the financial-events read scans (the
/// chart-existence witness plus the event history).
pub async fn lock_financial_events_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query("LOCK TABLE finance_financial_events,finance_charts IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}

fn valid_company(company: &str) -> Result<(), Error> {
    if company.is_empty() || company.chars().count() > 200 {
        return Err(list_unavailable());
    }
    Ok(())
}

fn valid_chart(chart: &str) -> Result<(), Error> {
    if chart.is_empty() {
        return Err(events_unavailable());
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

/// Profiles-list gate (`finance.accounting` purchase, shared-configuration
/// read in the TS adapter).
pub fn accounting_profiles_list_authorized(facts: &ReadFacts) -> Result<(), Error> {
    authorize_read(facts)
}

/// Financial-events gate (`finance.accounting` purchased read in the TS
/// adapter).
pub fn financial_events_authorized(facts: &ReadFacts) -> Result<(), Error> {
    authorize_read(facts)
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
    serde_json::from_str(&value).map_err(|_| list_unavailable())
}

/// Execute a plan whose binds are all text (or null).
async fn json_rows(
    c: &mut PgConnection,
    kind: &str,
    binds: &[Option<&str>],
) -> Result<Vec<Value>, Error> {
    let plan = read_statement(kind).ok_or_else(list_unavailable)?;
    if plan.bind_count != binds.len() {
        return Err(list_unavailable());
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

/// Accounting profiles (`finance_rd_profile_list`): the Company's profiles
/// newest first, each row carrying the statutory chart's name and base
/// currency from the registered join, exactly as the TS `profiles` port
/// returned them.
pub async fn read_accounting_profiles_list(
    c: &mut PgConnection,
    company: &str,
    facts: &ReadFacts,
) -> Result<Vec<Value>, Error> {
    serializable(c).await?;
    valid_company(company)?;
    accounting_profiles_list_authorized(facts)?;
    json_rows(c, RD_PROFILE_LIST, &[Some(company)]).await
}

/// Financial events (`finance_rd_profile_events`): the chart's posted
/// journal events in the optional date window, after the registered
/// chart-existence witness (`finance_rd_accounting_profile_chart_exists`)
/// proves the ledger belongs to the Company. A missing ledger fails with
/// the TS chain's `CHART_NOT_FOUND` 404.
pub async fn read_financial_events(
    c: &mut PgConnection,
    company: &str,
    chart_id: &str,
    start_date: Option<&str>,
    end_date: Option<&str>,
    facts: &ReadFacts,
) -> Result<Vec<Value>, Error> {
    serializable(c).await?;
    valid_company(company)?;
    valid_chart(chart_id)?;
    financial_events_authorized(facts)?;
    let plan = read_statement(FINANCE_RD_ACCOUNTING_PROFILE_CHART_EXISTS)
        .ok_or_else(events_unavailable)?;
    if plan.bind_count != 2 {
        return Err(events_unavailable());
    }
    let exists = sqlx::query_scalar::<_, Option<i32>>(sqlx::AssertSqlSafe(postgres_sql(plan.sql)))
        .bind(chart_id)
        .bind(company)
        .fetch_optional(&mut *c)
        .await?;
    if exists.is_none() {
        return Err(chart_not_found());
    }
    json_rows(
        c,
        RD_PROFILE_EVENTS,
        &[
            Some(company),
            Some(chart_id),
            start_date,
            start_date,
            end_date,
            end_date,
        ],
    )
    .await
    .map_err(|error| match error {
        Error::Business(BusinessError {
            kind: FailureKind::Unavailable,
            ..
        }) => events_unavailable(),
        other => other,
    })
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
    fn profile_plans_resolve_with_registered_bind_counts() {
        let list = read_statement(RD_PROFILE_LIST).unwrap();
        assert_eq!(list.bind_count, 1);
        assert!(list.sql.contains("FROM finance_accounting_profiles p"));
        assert!(list.sql.contains("JOIN finance_charts c"));
        assert!(list.sql.contains("ORDER BY p.created_at DESC,p.id"));
        let events = read_statement(RD_PROFILE_EVENTS).unwrap();
        assert_eq!(events.bind_count, 6);
        assert!(events.sql.contains("FROM finance_financial_events"));
        assert!(events.sql.contains("LIMIT 1000"));
        let exists = read_statement(FINANCE_RD_ACCOUNTING_PROFILE_CHART_EXISTS).unwrap();
        assert_eq!(exists.bind_count, 2);
        assert!(
            exists
                .sql
                .contains("FROM finance_charts WHERE id=? AND company_id=?")
        );
    }

    #[test]
    fn postgres_sql_renumbers_placeholders_in_order() {
        assert_eq!(
            postgres_sql("SELECT * FROM t WHERE a=? AND (?::text IS NULL OR b>=?)"),
            "SELECT * FROM t WHERE a=$1 AND ($2::text IS NULL OR b>=$3)"
        );
    }

    #[test]
    fn validate_company_and_chart_reject_empty_scopes() {
        assert!(valid_company("company-1").is_ok());
        assert_eq!(
            code(&valid_company("").unwrap_err()),
            "FINANCE_ACCOUNTING_PROFILES_LIST_UNAVAILABLE"
        );
        assert!(valid_chart("chart-1").is_ok());
        assert_eq!(
            code(&valid_chart("").unwrap_err()),
            "FINANCE_FINANCIAL_EVENTS_UNAVAILABLE"
        );
    }

    #[test]
    fn authorize_requires_permission_then_purchase() {
        for authorize in [
            accounting_profiles_list_authorized as fn(&ReadFacts) -> Result<(), Error>,
            financial_events_authorized,
        ] {
            let denied = authorize(&ReadFacts {
                has_permission: false,
                purchased: true,
                enforcement_disabled: false,
            })
            .unwrap_err();
            assert_eq!(code(&denied), "FINANCE_PERMISSION_REQUIRED");
            let unpurchased = authorize(&ReadFacts {
                has_permission: true,
                purchased: false,
                enforcement_disabled: false,
            })
            .unwrap_err();
            assert_eq!(code(&unpurchased), "PACKAGE_REQUIRED");
            assert!(
                authorize(&ReadFacts {
                    has_permission: true,
                    purchased: false,
                    enforcement_disabled: true,
                })
                .is_ok()
            );
        }
    }

    #[test]
    fn chart_not_found_pins_the_ts_404() {
        let error = chart_not_found();
        match &error {
            Error::Business(error) => {
                assert_eq!(error.kind, FailureKind::NotFound);
                assert_eq!(error.code, "CHART_NOT_FOUND");
                assert_eq!(error.message, "Ledger not found in this Company.");
            }
            Error::Persistence(_) => panic!("chart not found must stay a business error"),
        }
    }

    #[test]
    fn parse_row_roundtrips_and_rejects_garbage() {
        let row = parse(r#"{"id":"profile-1","chart_name":"Main ledger"}"#.to_owned()).unwrap();
        assert_eq!(
            row.get("chart_name").and_then(Value::as_str),
            Some("Main ledger")
        );
        assert_eq!(
            code(&parse("not-json".to_owned()).unwrap_err()),
            "FINANCE_ACCOUNTING_PROFILES_LIST_UNAVAILABLE"
        );
    }
}
