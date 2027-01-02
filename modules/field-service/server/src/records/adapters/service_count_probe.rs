//! Service-owner probe for stock counts (`serviceCountWriterOwner`
//! equivalent), for the flow HTTP special branch.
//!
//! Thin owner-side wrapper over the Inventory-owned probe
//! (`classify_service_count_writer_pg` over the retained
//! marker/row/proof plans): unmarked id is `Other`; a marked id
//! without the scoped native row or source proof fails with the
//! retained workspace 404 (`COUNT_NOT_FOUND`) instead of falling
//! through, so corrupt/foreign markers are never treated as
//! ordinary counts. Runs on the caller's connection/transaction;
//! no transaction is opened here.

use erpx_inventory_server::public::native_service_count_dispatch::{
    ServiceCountScope, WriterOwner, classify_service_count_writer_pg,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;

/// Classify one count id by its writer for the flow special branch:
/// `Service` selects the service initial-count flow, `Other` keeps
/// the generic resolver. Plain scope args so composition binds it
/// in one call from the flow actor (company/branch).
pub async fn service_count_writer_owner_pg(
    c: &mut PgConnection,
    id: &str,
    company_id: &str,
    branch_id: Option<&str>,
) -> Result<WriterOwner, PgTransactionError<BusinessError>> {
    classify_service_count_writer_pg(
        c,
        &ServiceCountScope {
            id,
            company_id,
            branch_id,
        },
    )
    .await
}
