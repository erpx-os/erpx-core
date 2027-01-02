//! Executing portal package-obligation fact read.
//!
//! Runs the registered `c360_rd_portal_package_obligations` UNION (owned by
//! `native_360_read_sql`, one Company bind) on the caller's connection and
//! returns its rows as data. No SQL text is accepted from a caller; the
//! statement is resolved from the closed registry and its single `?`
//! placeholder is rebound positionally for PostgreSQL. The TypeScript
//! settlement caller still executes the plan on its own locked transaction
//! until composition rewires it (STOP-listed); this handler is the direct
//! execution the mounted route and Rust composition callers use.
use crate::adapters::native_360_read_sql::{RD_PORTAL_PACKAGE_OBLIGATIONS, plan_for};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use serde::Serialize;
use serde_json::Value;
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// One fact row of the portal package-obligation UNION.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PortalPackageObligationFact {
    pub kind: String,
    pub id: String,
    pub fact: Value,
    pub pending: Option<bool>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_360_PACKAGE_OBLIGATIONS_INVALID",
        "Use the registered Holding Company.",
    )
}

/// Closed query preparation: the registered statement for the obligations
/// kind with its sole placeholder rebound as `$1`. Fails closed on an empty
/// Company or any registry drift (bind count, placeholder count).
fn obligations_query(company_id: &str) -> Result<String, BusinessError> {
    if company_id.is_empty() || company_id.chars().count() > 200 {
        return Err(invalid());
    }
    let plan = plan_for(RD_PORTAL_PACKAGE_OBLIGATIONS, 1)?;
    if plan.bind_count != 1 || plan.sql.matches('?').count() != 1 {
        return Err(invalid());
    }
    Ok(plan.sql.replace('?', "$1"))
}

/// Read every portal package-obligation fact for one Company on the caller's
/// connection. The caller owns its transaction, locks and authority checks.
pub async fn portal_package_obligations(
    connection: &mut PgConnection,
    company_id: &str,
) -> Result<Vec<PortalPackageObligationFact>, Error> {
    let sql = obligations_query(company_id)
        .map_err(PgTransactionError::<BusinessError>::Business)?;
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(company_id)
        .fetch_all(&mut *connection)
        .await?;
    rows.into_iter()
        .map(|row| {
            Ok(PortalPackageObligationFact {
                kind: row.try_get("kind")?,
                id: row.try_get("id")?,
                fact: row.try_get("fact")?,
                pending: row.try_get("pending")?,
            })
        })
        .collect::<Result<Vec<_>, sqlx::Error>>()
        .map_err(|_| PersistenceError::new("CUSTOMER_360_PACKAGE_OBLIGATIONS_INVALID").into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;

    #[test]
    fn query_rebinds_the_single_registry_placeholder() {
        let sql = obligations_query("company").expect("query");
        assert!(sql.contains("$1::text company_id"), "{sql:.80}");
        assert_eq!(sql.matches('?').count(), 0);
        assert_eq!(
            plan_for(RD_PORTAL_PACKAGE_OBLIGATIONS, 1)
                .expect("plan")
                .bind_count,
            1
        );
        assert!(plan_for(RD_PORTAL_PACKAGE_OBLIGATIONS, 0).is_err());
        assert!(plan_for(RD_PORTAL_PACKAGE_OBLIGATIONS, 2).is_err());
    }

    #[test]
    fn query_fails_closed_on_empty_or_oversized_company() {
        assert_eq!(
            obligations_query("").unwrap_err().code,
            "CUSTOMER_360_PACKAGE_OBLIGATIONS_INVALID"
        );
        assert!(obligations_query(&"x".repeat(201)).is_err());
        assert!(obligations_query("company").is_ok());
        assert!(obligations_query(&"é".repeat(200)).is_ok());
        assert!(obligations_query(&"é".repeat(201)).is_err());
    }

    #[test]
    fn invalid_uses_the_pinned_business_code() {
        let error = invalid();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "CUSTOMER_360_PACKAGE_OBLIGATIONS_INVALID");
    }
}
