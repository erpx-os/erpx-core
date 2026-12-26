//! Native Finance periods list read for `GET .../finance/periods`.
//! Mirrors the TS entrypoint read (`finance_rd_all_periods` in
//! `native_finance_read_sql.rs`): every period of the selected Company,
//! newest first, returned as the route's bare `data` array. The `,p.id`
//! tiebreak only orders same-start rows deterministically (cf. the periods
//! arm of `journal_list.rs`); the Company scope and `start_date DESC`
//! ordering are the registered plan's semantics.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_PERIODS_LIST_UNAVAILABLE",
        "The periods list is unavailable.",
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

pub async fn lock_periods_list_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query("LOCK TABLE finance_periods IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}

fn parse(value: String) -> Result<Value, Error> {
    serde_json::from_str(&value).map_err(|_| unavailable())
}

fn validate_company(company: &str) -> Result<(), Error> {
    if company.is_empty() || company.chars().count() > 200 {
        return Err(unavailable());
    }
    Ok(())
}

/// Owner successor of the `finance_rd_all_periods` read plan.
const PERIODS_SQL: &str = "SELECT to_jsonb(p)::text FROM finance_periods p WHERE p.company_id=$1 ORDER BY p.start_date DESC,p.id";

pub async fn read_periods_list(c: &mut PgConnection, company: &str) -> Result<Vec<Value>, Error> {
    serializable(c).await?;
    validate_company(company)?;
    sqlx::query_scalar::<_, String>(PERIODS_SQL)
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

    #[test]
    fn periods_sql_is_company_scoped_and_newest_first() {
        assert!(PERIODS_SQL.contains("FROM finance_periods p WHERE p.company_id=$1"));
        assert!(PERIODS_SQL.contains("ORDER BY p.start_date DESC"));
        assert!(PERIODS_SQL.contains("to_jsonb(p)::text"));
    }

    #[test]
    fn validate_company_rejects_empty_and_overlong_scope() {
        assert!(validate_company("company-1").is_ok());
        assert_eq!(
            code(&validate_company("").unwrap_err()),
            "FINANCE_PERIODS_LIST_UNAVAILABLE"
        );
        let overlong = "x".repeat(201);
        assert_eq!(
            code(&validate_company(&overlong).unwrap_err()),
            "FINANCE_PERIODS_LIST_UNAVAILABLE"
        );
    }

    #[test]
    fn validate_company_counts_unicode_scalars() {
        assert!(validate_company(&"\u{1F600}".repeat(200)).is_ok());
        assert_eq!(
            code(&validate_company(&"\u{1F600}".repeat(201)).unwrap_err()),
            "FINANCE_PERIODS_LIST_UNAVAILABLE"
        );
    }

    #[test]
    fn parse_row_roundtrips_and_rejects_garbage() {
        let row = parse(r#"{"id":"period-1","state":"open"}"#.to_owned()).unwrap();
        assert_eq!(row.get("id").and_then(Value::as_str), Some("period-1"));
        assert_eq!(
            code(&parse("not-json".to_owned()).unwrap_err()),
            "FINANCE_PERIODS_LIST_UNAVAILABLE"
        );
    }
}
