//! Composition port for the dedicated purchase-order receipt
//! attachment branch (`purchase_order` delivery/packing/damage
//! purposes and `commerce_order` `purchase_receipt`).
//!
//! Files owns the grant/scope decision in
//! `crate::domain::purchase_order_receipt_policy`; the Commerce
//! owner owns the fact read. The port is called on the caller's
//! already-open connection inside its Holding unit — it opens no
//! pool, commits nothing, and returns no SQL. Composition
//! (platform/composition) supplies the implementation, delegating
//! to the registered specialized Commerce policy read
//! (`read_statement("commerce_rd_policy_purchase_order")`, plan
//! `RD_POLICY_PURCHASE_ORDER`:
//! `SELECT company_id,branch_id,department_id,version FROM
//! commerce_orders WHERE id=? AND company_id=? AND kind='purchase'`)
//! so no Commerce statement is duplicated here. Note the kind
//! constant is not currently re-exported from the Commerce public
//! surface (`read_statement` is), so composition either adds that
//! re-export or passes the registered kind string verbatim. Do
//! **not** substitute the generic fallback's
//! `RD_POLICY_PURCHASE_ORDER_DESCRIPTOR` plan: it forces
//! `department_id` NULL, while this branch carries the real
//! department into the scope.
use crate::domain::purchase_order_receipt_policy::{
    PurchaseOrderReceiptActor, PurchaseOrderReceiptFacts, PurchaseOrderReceiptScope,
    purchase_order_receipt_scope, target_kind,
};
use crate::domain::quality_hold_policy::Operation;
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Purchase-order fact read (TypeScript `readPurchaseOrder`). The
/// implementation binds `(target_id, company_id)` and returns
/// `None` when no purchase order is found in that Company; a
/// returned row is data, not a grant.
pub type PurchaseOrderReceiptFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait PurchaseOrderReceiptFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_purchase_order<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PurchaseOrderReceiptFactsReadFuture<'a, Option<PurchaseOrderReceiptFacts>, E>;
}

/// Authorize one dedicated receipt-branch attachment target,
/// mirroring the purchase-order branch of the TypeScript
/// `authorizeAttachmentTarget`. Returns `Ok(None)` for any
/// `(target_type, purpose_key)` outside the receipt purposes so
/// the caller can fall through (remaining-operational claims and
/// the generic fallback keep their earlier/later positions). The
/// owner row is read first, exactly where the TypeScript branch
/// reads it; owner read errors propagate unchanged and domain
/// denials keep their exact codes/messages. Commerce
/// source/purchase hooks stay composition's responsibility.
pub async fn authorize_purchase_order_receipt_attachment_target<E, F>(
    facts: &mut F,
    actor: &PurchaseOrderReceiptActor,
    target_type: &str,
    purpose_key: &str,
    operation: Operation,
    target_id: &str,
) -> Result<Option<PurchaseOrderReceiptScope>, E>
where
    E: From<BusinessError>,
    F: PurchaseOrderReceiptFactsReadPort<E>,

{
    if target_kind(target_type, purpose_key).is_none() {
        return Ok(None);
    }
    let row = facts
        .read_purchase_order(target_id, &actor.company_id)
        .await?;
    Ok(Some(purchase_order_receipt_scope(
        actor,
        operation,
        row.as_ref(),
    )?))
}
