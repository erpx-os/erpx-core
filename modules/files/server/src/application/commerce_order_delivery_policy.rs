//! Composition port for commerce-order-delivery authorization.
//!
//! Files owns the permission/module/operation/scope decision in
//! `crate::domain::commerce_order_delivery_policy`; the Commerce
//! owner owns the fact read. The port is called on the caller's
//! already-open connection inside its transaction — it opens no
//! pool, commits nothing, and returns no SQL. Composition
//! (platform/composition) supplies the implementation, executing the
//! registered Commerce `readSalesDelivery` plan verbatim on the
//! caller's unit (`RD_POLICY_SALES_DELIVERY`, plan
//! `commerce_rd_policy_sales_delivery`:
//! `SELECT company_id,branch_id,department_id,version FROM
//! commerce_orders WHERE id=? AND company_id=? AND kind='sales'`,
//! binds `[target_id, company_id]`) so no Commerce statement is
//! duplicated here; this module never depends on composition types.
use crate::domain::commerce_order_delivery_policy::{
    CommerceOrderDeliveryActor, CommerceOrderDeliveryFacts, CommerceOrderDeliveryScope, Operation,
    commerce_order_delivery_precheck, commerce_order_delivery_scope, target_kind,
};
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Sales-delivery fact read (TypeScript `readSalesDelivery`). The
/// implementation binds `(target_id, company_id)` against the
/// registered `RD_POLICY_SALES_DELIVERY` plan and returns `None`
/// when the sales order is not found in that Company; a returned
/// row is data, not a grant.
pub type CommerceOrderDeliveryFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait CommerceOrderDeliveryFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_sales_delivery<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> CommerceOrderDeliveryFactsReadFuture<'a, Option<CommerceOrderDeliveryFacts>, E>;
}

/// Authorize one commerce-order-delivery attachment target,
/// mirroring the delivery branch of the TypeScript
/// `authorizeAttachmentTarget`. Returns `Ok(None)` for any target
/// type outside `commerce_order_delivery` so the caller can fall
/// through to the next branch. The permission/module gate runs
/// before the owner read, exactly where the TypeScript branch
/// checks it; owner read errors propagate unchanged and domain
/// denials keep their exact codes/messages.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_commerce_order_delivery_attachment_target<E, F>(
    facts: &mut F,
    actor: &CommerceOrderDeliveryActor,
    target_type: &str,
    operation: Operation,
    target_id: &str,
) -> Result<Option<CommerceOrderDeliveryScope>, E>
where
    E: From<BusinessError>,
    F: CommerceOrderDeliveryFactsReadPort<E>,

{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    commerce_order_delivery_precheck(actor, operation)?;
    let row = facts
        .read_sales_delivery(target_id, &actor.company_id)
        .await?;
    Ok(Some(commerce_order_delivery_scope(
        actor,
        operation,
        row.as_ref(),
    )?))
}
