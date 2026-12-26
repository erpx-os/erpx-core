//! Organization-owned Company display-name read for POS receipts.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

pub async fn lock_pos_issuer_source(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("POS_ORGANIZATION_TRANSACTION_REQUIRED").into());
    }
    sqlx::query("LOCK TABLE organization_nodes IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}

pub async fn read_company_display_name(
    c: &mut PgConnection,
    company: &str,
) -> Result<String, Error> {
    if !c.is_in_transaction() || company.is_empty() || company.chars().count() > 200 {
        return Err(PersistenceError::new("POS_ORGANIZATION_SOURCE_INVALID").into());
    }
    let name = sqlx::query_scalar(
        "SELECT display_name FROM organization_nodes WHERE id=$1 AND company_id=$1 AND kind='company' AND status='active' LIMIT 1",
    )
    .bind(company)
    .fetch_optional(c)
    .await?
    .ok_or_else(|| PersistenceError::new("POS_ORGANIZATION_COMPANY_REQUIRED"))?;
    Ok(name)
}

/// Branch choices for scoped native POS daily reconciliation.
pub async fn read_pos_branches(
    c: &mut PgConnection,
    company: &str,
    branch: Option<&str>,
) -> Result<Vec<serde_json::Value>, Error> {
    if !c.is_in_transaction() || company.is_empty() {
        return Err(PersistenceError::new("POS_ORGANIZATION_SOURCE_INVALID").into());
    }
    Ok(sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT id,display_name FROM organization_nodes WHERE company_id=$1 AND kind='branch' AND status='active' AND ($2::text IS NULL OR id=$2) ORDER BY display_name,id LIMIT 1001) r").bind(company).bind(branch).fetch_all(c).await?)
}

pub async fn pos_branch_exists(
    c: &mut PgConnection,
    company: &str,
    branch: &str,
) -> Result<bool, Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("POS_ORGANIZATION_TRANSACTION_REQUIRED").into());
    }
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM organization_nodes WHERE id=$1 AND company_id=$2 AND kind='branch')").bind(branch).bind(company).fetch_one(c).await?)
}
