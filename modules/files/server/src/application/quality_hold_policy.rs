//! Composition port for Quality-hold attachment authorization.
//!
//! Files owns the permission/operation/purpose/scope decision in
//! `crate::domain::quality_hold_policy`; the Quality owner owns the
//! fact read. The port is called on the caller's already-open
//! connection inside its transaction — it opens no pool, commits
//! nothing, and returns no SQL. Composition (platform/composition)
//! supplies the implementation, delegating to the registered Quality
//! descriptor read (`read_quality_attachment_descriptor`, plan
//! `RD_ATTACHMENT_DESCRIPTOR`) so no Quality statement is duplicated
//! here; this module never depends on composition types.
use crate::domain::quality_hold_policy::{
    Operation, QualityHoldActor, QualityHoldFacts, QualityHoldScope, quality_hold_scope,
    target_kind,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;

/// Quality-hold fact read (TypeScript `readQualityHold`). The
/// implementation binds `(target_id, company_id)` and returns `None`
/// when the hold is not found in that Company; a returned row is
/// data, not a grant.
pub trait QualityHoldFactsPort: Sync {
    fn read_quality_hold<'a>(
        &'a self,
        c: &'a mut PgConnection,
        target_id: &'a str,
        company_id: &'a str,
    ) -> PgWorkFuture<'a, Option<QualityHoldFacts>, BusinessError>;

    /// Acquire the Quality owner source fence on the caller's unit
    /// before the descriptor row is read. The default is a no-op so
    /// existing facts ports keep their current behavior; the staff
    /// composition port overrides it with the Quality owner's SHARE
    /// table lock. Errors propagate fail-closed.
    fn lock_quality_hold_sources<'a>(
        &'a self,
        _c: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        Box::pin(async move { Ok(()) })
    }
}

/// Authorize one Quality-hold attachment target, mirroring the
/// Quality branch of the TypeScript `authorizeAttachmentTarget`.
/// Returns `Ok(None)` for any target type outside `quality_hold` /
/// `inventory_quality_hold` so the caller can fall through to the
/// next branch. The owner row is read first, exactly where the
/// TypeScript branch reads it; owner read errors propagate unchanged
/// and domain denials keep their exact codes/messages. The Quality
/// purchase witness (`authorizeQualityAttachmentPurchase` in the
/// TypeScript adapter) stays composition's responsibility.
#[allow(clippy::too_many_arguments)]
pub async fn authorize_quality_hold_attachment_target<F>(
    c: &mut PgConnection,
    facts: &F,
    actor: &QualityHoldActor,
    target_type: &str,
    purpose_key: &str,
    target_id: &str,
    operation: Operation,
) -> Result<Option<QualityHoldScope>, PgTransactionError<BusinessError>>
where
    F: QualityHoldFactsPort,
{
    if target_kind(target_type).is_none() {
        return Ok(None);
    }
    facts.lock_quality_hold_sources(c).await?;
    let row = facts
        .read_quality_hold(c, target_id, &actor.company_id)
        .await?;
    Ok(Some(quality_hold_scope(
        actor,
        purpose_key,
        operation,
        row.as_ref(),
    )?))
}
