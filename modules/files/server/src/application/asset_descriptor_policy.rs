//! Composition port for Asset attachment descriptor authorization.
//!
//! Files owns the permission/operation/scope decision in
//! `crate::domain::asset_descriptor_policy`; the Assets owner owns
//! the fact read. The port is called on the caller's already-open
//! connection inside its Holding unit — it opens no pool, commits
//! nothing, and returns no SQL. Composition (platform/composition)
//! supplies the implementation, delegating to the registered Assets
//! descriptor read (`observe_asset_attachment_descriptor` over
//! `operational_assets`, which also proves source freshness) so no
//! Assets statement is duplicated here; this module never depends
//! on composition types.
use crate::domain::asset_descriptor_policy::{
    AssetActor, AssetDescriptorFacts, AssetDescriptorScope, asset_descriptor_scope, target_kind,
};
use crate::domain::quality_hold_policy::Operation;
use std::{future::Future, pin::Pin};
use erpx_platform_shared_server::public::BusinessError;

/// Asset descriptor fact read (TypeScript `readDescriptor` for
/// `asset`). The implementation binds `(target_id, company_id)` and
/// returns `None` when the asset is not found in that Company; a
/// returned row is data, not a grant.
pub type AssetDescriptorFactsReadFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

pub trait AssetDescriptorFactsReadPort<E>: Send where E: From<BusinessError> {
    fn read_asset_descriptor<'a>(
        &'a mut self,
        target_id: &'a str,
        company_id: &'a str,
    ) -> AssetDescriptorFactsReadFuture<'a, Option<AssetDescriptorFacts>, E>;
}

/// Authorize one Asset attachment target, mirroring the descriptor
/// fallback branch of the TypeScript `authorizeAttachmentTarget`.
/// Returns `Ok(None)` for any target type outside `asset` so the
/// caller can fall through to the next branch. The owner row is
/// read first, exactly where the TypeScript fallback reads it;
/// owner read errors propagate unchanged and domain denials keep
/// their exact codes/messages. Asset source/purchase hooks stay
/// composition's responsibility.
pub async fn authorize_asset_descriptor_attachment_target<E, F>(
    facts: &mut F,
    actor: &AssetActor,
    target_type: &str,
    operation: Operation,
    target_id: &str,
) -> Result<Option<AssetDescriptorScope>, E>
where
    E: From<BusinessError>,
    F: AssetDescriptorFactsReadPort<E>,

{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    let row = facts
        .read_asset_descriptor(target_id, &actor.company_id)
        .await?;
    Ok(Some(asset_descriptor_scope(
        actor,
        operation,
        row.as_ref(),
    )?))
}
