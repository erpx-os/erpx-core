//! customer_authority owner Portal source fence only; no authority or data read.
use crate::adapters::native_lock_plan::{CA_LOCK_PORTAL_SOURCES, ca_lock_plan_sql};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{Connection, PgConnection};
/// Acquire in the enclosing global order before the first source snapshot.
pub async fn lock_portal_customer_authority_sources(
    c: &mut PgConnection,
) -> Result<(), PgTransactionError<BusinessError>> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("PORTAL_OWNER_TRANSACTION_REQUIRED").into());
    }
    let Some(sql) = ca_lock_plan_sql(CA_LOCK_PORTAL_SOURCES) else {
        return Err(BusinessError::invalid(
            "CUSTOMER_AUTHORITY_LOCK_PLAN_INVALID",
            "Review the Customer Authority lock plan.",
        )
        .into());
    };
    sqlx::query(sql).execute(&mut *c).await?;
    Ok(())
}
