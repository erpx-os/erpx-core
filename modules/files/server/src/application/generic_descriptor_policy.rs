//! Composition port for generic descriptor fallback authorization.
//!
//! Files owns the permission/operation/scope decision in
//! `crate::domain::generic_descriptor_policy`; each owner module owns
//! its descriptor fact read. The port is called on the caller's
//! already-open connection inside its transaction — it opens no pool,
//! commits nothing, and returns no SQL. Composition
//! (platform/composition) supplies the implementation and dispatches
//! by `target_type` to the registered owner descriptor read
//! (`procurement_rd_attachment_policy_rfq_descriptor`,
//! `finance_rd_policy_supplier_bill_descriptor`,
//! `commerce_rd_policy_purchase_order_descriptor`,
//! `commerce_rd_policy_commerce_order`,
//! `commerce_rd_policy_commerce_return`,
//! `inventory_rd_attachment_descriptor_landed_cost` /
//! `_stock_count` / `_transfer` / `_lot`), each binding
//! `(target_id, company_id)` on the caller's unit, so no owner
//! statement is duplicated here; this module never depends on
//! composition types. Composition must reject any target type the
//! selected owner does not own instead of widening the read, and must
//! call this port only after the specialized TypeScript branches
//! have declined (this is the dispatcher's last fallback).
use crate::domain::generic_descriptor_policy::{
    GenericDescriptorActor, GenericDescriptorFacts, GenericDescriptorScope,
    generic_descriptor_precheck, generic_descriptor_scope, target_kind,
};
use crate::domain::quality_hold_policy::Operation;
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Generic descriptor fact read (TypeScript `readDescriptor`). The
/// implementation binds `(target_id, company_id)` for the owner
/// selected by `target_type` and returns `None` when the target is
/// not found in that Company; a returned row is data, not a grant.
pub type GenericDescriptorFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait GenericDescriptorFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_generic_descriptor<'a>(
        &'a mut self,
        target_type: &'a str,
        target_id: &'a str,
        company_id: &'a str,
    ) -> GenericDescriptorFactsReadFuture<'a, Option<GenericDescriptorFacts>, E>;
}

/// Authorize one generic-fallback attachment target, mirroring the
/// final `descriptorScope` return of the TypeScript
/// `authorizeAttachmentTarget`. Returns `Ok(None)` for any
/// `(target_type, purpose_key)` outside the fallback's reachable
/// residual set so the caller can fall through to the claimed
/// specialized branch or terminal refusal. The permission pre-check
/// runs before the owner read exactly where the TypeScript fallback
/// checks it; owner read errors propagate unchanged and domain
/// denials keep their exact codes/messages. Owner source/purchase
/// witnesses stay composition's responsibility.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_generic_descriptor_attachment_target<E, F>(
    facts: &mut F,
    actor: &GenericDescriptorActor,
    target_type: &str,
    purpose_key: &str,
    operation: Operation,
    target_id: &str,
) -> Result<Option<GenericDescriptorScope>, E>
where
    E: From<BusinessError>,
    F: GenericDescriptorFactsReadPort<E>,

{
    let Some(kind) = target_kind(target_type, purpose_key) else {
        return Ok(None);
    };
    generic_descriptor_precheck(actor, kind, operation)?;
    let row = facts
        .read_generic_descriptor(target_type, target_id, &actor.company_id)
        .await?;
    Ok(Some(generic_descriptor_scope(
        actor,
        kind,
        operation,
        row.as_ref(),
    )?))
}
