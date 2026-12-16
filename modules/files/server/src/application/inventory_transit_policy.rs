//! Composition port for inventory-transit attachment authorization.
//!
//! Files owns the permission/operation/purpose/scope decision in
//! `crate::domain::inventory_transit_policy`; the Inventory owner owns
//! the fact read. The port is called on the caller's already-open
//! connection inside its transaction — it opens no pool, commits
//! nothing, and returns no SQL. Composition (platform/composition)
//! supplies the implementation, delegating to the registered Inventory
//! descriptor read (`read_statement(RD_TRANSIT_ATTACHMENT_DESCRIPTOR)`,
//! plan `inventory_rd_transit_attachment_descriptor`:
//! `SELECT company_id,source_branch_id,target_branch_id,version FROM
//! inventory_transit WHERE id=? AND company_id=?`) so no Inventory
//! statement is duplicated here; this module never depends on
//! composition types.
use crate::domain::inventory_transit_policy::{
    InventoryTransitActor, InventoryTransitFacts, InventoryTransitScope, Operation,
    inventory_transit_scope, target_kind,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;

/// Inventory-transit fact read (TypeScript `readTransit`). The
/// implementation binds `(target_id, company_id)` and returns `None`
/// when the transit is not found in that Company; a returned row is
/// data, not a grant.
pub trait InventoryTransitFactsPort: Sync {
    fn read_inventory_transit<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<InventoryTransitFacts>, BusinessError>;
}

/// Authorize one inventory-transit attachment target, mirroring the
/// inventory-transit branch of the TypeScript
/// `authorizeAttachmentTarget`. Returns `Ok(None)` for any target type
/// other than `inventory_transit` so the caller can fall through to
/// the next branch. The owner row is read first, exactly where the
/// TypeScript branch reads it; owner read errors propagate unchanged
/// and domain denials keep their exact codes/messages.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_inventory_transit_attachment_target<F>(
    c: &mut PgConnection,
    facts: &F,
    actor: &InventoryTransitActor,
    target_type: &str,
    purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<InventoryTransitScope>, PgTransactionError<BusinessError>>
where
    F: InventoryTransitFactsPort,
{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    let row = facts
        .read_inventory_transit(c, target_id, &actor.company_id)
        .await?;
    Ok(Some(inventory_transit_scope(
        actor,
        purpose_key,
        operation,
        row.as_ref(),
    )?))
}
