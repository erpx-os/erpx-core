//! Composition port for purchase-receipt attachment authorization.
//!
//! Files owns the permission/operation/scope decision in
//! `crate::domain::purchase_receipt_policy`; the Commerce owner owns
//! the fact read. The port is called on the caller's already-open
//! connection inside its transaction — it opens no pool, commits
//! nothing, and returns no SQL. Composition (platform/composition)
//! supplies the implementation, delegating to the registered Commerce
//! policy read (`read_statement("commerce_rd_policy_purchase_receipt")`,
//! plan `RD_POLICY_PURCHASE_RECEIPT`:
//! `SELECT o.company_id,o.branch_id,o.department_id,o.version FROM
//! commerce_orders o WHERE o.id=? AND o.company_id=? AND
//! o.kind='purchase'`) so no Commerce statement is duplicated here;
//! this module never depends on composition types. Note the kind
//! constant is not currently re-exported from the Commerce public
//! surface (`read_statement` is), so composition either adds that
//! re-export or passes the registered kind string verbatim.
use crate::domain::purchase_receipt_policy::{
    Operation, PurchaseReceiptActor, PurchaseReceiptFacts, PurchaseReceiptScope,
    purchase_receipt_scope, target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Purchase-receipt fact read (TypeScript `readPurchaseReceipt`). The
/// implementation binds `(target_id, company_id)` and returns `None`
/// when no purchase order is found in that Company; a returned row is
/// data, not a grant.
pub type PurchaseReceiptFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait PurchaseReceiptFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_purchase_receipt<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PurchaseReceiptFactsReadFuture<'a, Option<PurchaseReceiptFacts>, E>;
}

/// Authorize one purchase-receipt attachment target, mirroring the
/// purchase-receipt branch of the TypeScript
/// `authorizeAttachmentTarget`. Returns `Ok(None)` for any target type
/// other than `purchase_receipt` so the caller can fall through to
/// the next branch. The owner row is read first, exactly where the
/// TypeScript branch reads it; owner read errors propagate unchanged
/// and domain denials keep their exact codes/messages. The branch is
/// purpose-independent, so `purpose_key` is accepted only to keep the
/// dispatcher call shape uniform across families.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_purchase_receipt_attachment_target<E, F>(
    facts: &mut F,
    actor: &PurchaseReceiptActor,
    target_type: &str,
    _purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<PurchaseReceiptScope>, E>
where
    E: From<BusinessError>,
    F: PurchaseReceiptFactsReadPort<E>,

{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    let row = facts
        .read_purchase_receipt(target_id, &actor.company_id)
        .await?;
    Ok(Some(purchase_receipt_scope(
        actor,
        operation,
        row.as_ref(),
    )?))
}
