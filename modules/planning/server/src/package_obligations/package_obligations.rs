//! PostgreSQL adapter for the native Planning package-obligation read.
//!
//! Runs the registered `package.obligations` plan (owned by
//! `public::read_source`) on the caller's serializable Holding transaction
//! and hands back its fact rows as data. No caller SQL enters; the two `?`
//! placeholders are rebound positionally and the closed bind list is checked
//! before execution, mirroring the customer-360 portal obligations adapter.
//! The source-lock executor mirrors the retained TS
//! `planningPurchaseSourceReadLocks` closed table list.
use crate::read_source::planning_read_tail_sources::planning_read_tail_sources;
use crate::package_obligations::application_package_obligations::{
    PackageObligationFuture, PackageObligationRepository,
};
use crate::package_obligations::domain_package_obligations::{PackageObligationFact, source_required};
use crate::public::read_source::{BindField, RD_PACKAGE_OBLIGATIONS, plan};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{Connection, PgConnection, Row};

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PLANNING_PACKAGE_OBLIGATIONS_INVALID",
        "Use the registered Planning package-obligations read.",
    )
}

async fn serializable(connection: &mut PgConnection) -> Result<(), BusinessError> {
    if !connection.is_in_transaction() {
        return Err(source_required());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| source_required())?
        != "serializable"
    {
        return Err(source_required());
    }
    Ok(())
}

/// Closed native lock statement for the Planning purchase sources. `writer`
/// selects the ROW EXCLUSIVE variant, exactly as the retained TS
/// `planningPurchaseSourceReadLocks(database, writer)` chooses between the
/// two contract statements.
pub fn planning_purchase_source_lock_sql(writer: bool) -> &'static str {
    let sources = planning_read_tail_sources();
    if writer {
        &sources.table_lock_share_row_exclusive
    } else {
        &sources.table_lock_share
    }
}

/// Fence every Planning obligation source relation for the duration of the
/// caller's serializable unit. Mirrors the TS source-lock step the retained
/// `lockManufacturingPlanningPackageObligationSources` performs before the
/// settlement read.
pub async fn lock_planning_purchase_sources(
    connection: &mut PgConnection,
    writer: bool,
) -> Result<(), BusinessError> {
    serializable(connection).await?;
    sqlx::query(sqlx::AssertSqlSafe(planning_purchase_source_lock_sql(writer)))
        .execute(&mut *connection)
        .await
        .map_err(|_| source_required())?;
    Ok(())
}

/// SHARE-mode source lock used before a Planning obligation snapshot.
pub async fn lock_planning_package_obligation_sources(
    connection: &mut PgConnection,
) -> Result<(), BusinessError> {
    lock_planning_purchase_sources(connection, false).await
}

/// Closed query preparation: the registered statement for the obligations
/// kind with its two placeholders rebound as `$1`/`$2`. Fails closed on an
/// empty Company or any registry drift (bind list, placeholder count).
fn obligations_query(company_id: &str) -> Result<String, BusinessError> {
    if company_id.is_empty() || company_id.chars().count() > 200 {
        return Err(invalid());
    }
    let entry = plan(RD_PACKAGE_OBLIGATIONS).ok_or_else(invalid)?;
    if entry.binds != [BindField::CompanyId, BindField::Full]
        || entry.sql.matches('?').count() != 2
    {
        return Err(invalid());
    }
    Ok(entry.sql.replacen('?', "$1", 1).replacen('?', "$2", 1))
}

pub struct PgPlanningPackageObligations<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgPlanningPackageObligations<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    /// Read every obligation fact for one Company on the caller's
    /// transaction. The caller owns its locks and authority checks; this
    /// adapter only proves the serializable unit the TS read assumes.
    pub async fn facts(
        &mut self,
        company_id: &str,
        full: bool,
    ) -> Result<Vec<PackageObligationFact>, BusinessError> {
        serializable(&mut *self.connection).await?;
        let sql = obligations_query(company_id)?;
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql))
            .bind(company_id)
            .bind(full)
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| invalid())?;
        rows.into_iter()
            .map(|row| {
                Ok(PackageObligationFact {
                    kind: row.try_get("kind").map_err(|_| invalid())?,
                    id: row.try_get("id").map_err(|_| invalid())?,
                    fact: row.try_get("fact").map_err(|_| invalid())?,
                })
            })
            .collect()
    }
}

impl PackageObligationRepository for PgPlanningPackageObligations<'_> {
    fn facts<'a>(
        &'a mut self,
        company_id: &'a str,
        full: bool,
    ) -> PackageObligationFuture<'a, Vec<PackageObligationFact>> {
        Box::pin(async move { self.facts(company_id, full).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_rebinds_the_two_registry_placeholders() {
        let sql = obligations_query("company").expect("query");
        assert!(sql.contains("$1::text company_id"), "{sql:.80}");
        assert!(sql.contains("$2::boolean full"), "{sql:.80}");
        assert_eq!(sql.matches('?').count(), 0);
        let entry = plan(RD_PACKAGE_OBLIGATIONS).expect("plan");
        assert_eq!(entry.binds, [BindField::CompanyId, BindField::Full]);
        assert_eq!(entry.sql.matches('?').count(), 2);
    }

    #[test]
    fn query_fails_closed_on_empty_or_oversized_company() {
        assert_eq!(obligations_query("").unwrap_err().code, "PLANNING_PACKAGE_OBLIGATIONS_INVALID");
        assert!(obligations_query(&"x".repeat(201)).is_err());
        assert!(obligations_query("company").is_ok());
    }

    #[test]
    fn lock_sql_selects_the_closed_contract_statement() {
        let sources = planning_read_tail_sources();
        assert_eq!(
            planning_purchase_source_lock_sql(false),
            sources.table_lock_share.as_str()
        );
        assert_eq!(
            planning_purchase_source_lock_sql(true),
            sources.table_lock_share_row_exclusive.as_str()
        );
        assert!(planning_purchase_source_lock_sql(false).starts_with("LOCK TABLE planning_scenarios,"));
        assert!(planning_purchase_source_lock_sql(true).ends_with("IN SHARE ROW EXCLUSIVE MODE"));
    }

    #[test]
    fn invalid_uses_the_pinned_business_code() {
        let error = invalid();
        assert_eq!(
            error.kind,
            erpx_platform_shared_server::public::FailureKind::InvalidInput
        );
        assert_eq!(error.code, "PLANNING_PACKAGE_OBLIGATIONS_INVALID");
    }
}
