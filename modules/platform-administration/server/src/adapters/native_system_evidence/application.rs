//! Owner transaction ports and use case for the native system-evidence bind.
//! No SQL and no transport here. Attachment preparation and its commit belong
//! to the files owner (composition supplies them); lock/advance execute the
//! owner SQL in the Postgres adapter. The orchestration mirrors the retained
//! `createSystemEvidenceApplication` under the retained `iamCommand`
//! receipt ledger: strict input, Company scope with fresh MFA, target
//! permission, command replay, locked owner row, version CAS,
//! prepare/commit, the owner version advance, then the receipt store.

use crate::adapters::native_system_evidence::domain::{
    SystemEvidenceActor, SystemEvidenceInput, SystemEvidenceTarget, idempotency_conflict,
    owner_not_found, require_company_with_fresh_mfa, require_permission, stale_version,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{future::Future, pin::Pin};

pub type SystemEvidenceFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct EvidencePrepare<'a> {
    pub actor: &'a SystemEvidenceActor,
    pub target: SystemEvidenceTarget,
    pub id: &'a str,
    pub input: &'a SystemEvidenceInput,
    pub version: i64,
    pub purpose: &'a str,
    pub binding_id: &'a str,
    pub key: &'a str,
    pub now: i64,
}

/// One owner transaction's ports. `&mut self` keeps lock, prepare/commit and
/// advance on the same connection/unit, as in the retained transaction.
pub trait SystemEvidencePorts {
    fn authorize_company_with_mfa<'a>(
        &'a mut self,
        actor: &'a SystemEvidenceActor,
        now: i64,
    ) -> SystemEvidenceFuture<'a, ()>;
    fn authorize_permission<'a>(
        &'a mut self,
        actor: &'a SystemEvidenceActor,
        target: SystemEvidenceTarget,
    ) -> SystemEvidenceFuture<'a, ()>;
    /// Retained `iamCommand` receipt lookup: a stored result whose
    /// fingerprint differs is `IDEMPOTENCY_CONFLICT`; a match replays
    /// without locking, preparing or advancing again.
    fn replay<'a>(
        &'a mut self,
        actor: &'a SystemEvidenceActor,
        key: &'a str,
        operation: &str,
        record_id: &str,
        payload: &'a Value,
    ) -> SystemEvidenceFuture<'a, Option<Value>>;
    fn lock_target<'a>(
        &'a mut self,
        actor: &'a SystemEvidenceActor,
        target: SystemEvidenceTarget,
        id: &'a str,
    ) -> SystemEvidenceFuture<'a, Option<(i64, String)>>;
    fn prepare<'a>(
        &'a mut self,
        request: EvidencePrepare<'a>,
    ) -> SystemEvidenceFuture<'a, Value>;
    fn commit_prepared<'a>(&'a mut self, binding_id: &'a str) -> SystemEvidenceFuture<'a, ()>;
    fn advance_target<'a>(
        &'a mut self,
        actor: &'a SystemEvidenceActor,
        target: SystemEvidenceTarget,
        id: &'a str,
        now: Option<i64>,
    ) -> SystemEvidenceFuture<'a, ()>;
    /// Store the command receipt the retained `iamCommand` ledger wrote,
    /// so a retry with the same key replays the durable result.
    #[allow(clippy::too_many_arguments)]
    fn store_receipt<'a>(
        &'a mut self,
        actor: &'a SystemEvidenceActor,
        key: &'a str,
        operation: &str,
        record_id: &str,
        payload: &'a Value,
        result: &'a Value,
        now: i64,
    ) -> SystemEvidenceFuture<'a, ()>;
}

/// Default authorize ports for adapters that hold only the actor facts:
/// Company scope with fresh MFA, then the target permission.
pub fn authorize_company_with_mfa(
    actor: &SystemEvidenceActor,
    now: i64,
) -> Result<(), BusinessError> {
    require_company_with_fresh_mfa(actor, now)
}

pub fn authorize_permission(
    actor: &SystemEvidenceActor,
    target: SystemEvidenceTarget,
) -> Result<(), BusinessError> {
    require_permission(actor, target)
}

/// The retained receipt fingerprint over the actor facts this owner holds,
/// the operation, the record and the parsed payload (`{id, ...input}`).
/// A stored receipt whose fingerprint differs is `IDEMPOTENCY_CONFLICT`,
/// as in `replayCommand`.
pub fn fingerprint(
    actor: &SystemEvidenceActor,
    operation: &str,
    record_id: &str,
    payload: &Value,
) -> String {
    let canonical = json!({
        "userId": actor.user_id,
        "assignmentId": actor.assignment_id,
        "companyId": actor.company_id,
        "operation": operation,
        "recordId": record_id,
        "input": payload,
    })
    .to_string();
    hex::encode(Sha256::digest(canonical.as_bytes()))
}

pub fn conflict_error() -> BusinessError {
    idempotency_conflict()
}

/// Retained bind flow. Returns `{id, version, status, manifest}`.
pub async fn bind_system_evidence<P: SystemEvidencePorts + ?Sized>(
    ports: &mut P,
    actor: &SystemEvidenceActor,
    target: SystemEvidenceTarget,
    id: &str,
    raw: &Value,
    key: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    let input = SystemEvidenceInput::parse(raw)?;
    ports.authorize_company_with_mfa(actor, now).await?;
    ports.authorize_permission(actor, target).await?;
    let payload = json!({
        "id": id,
        "expectedVersion": input.expected_version,
        "attachmentSetIds": input.attachment_set_ids,
        "reason": input.reason,
    });
    if let Some(prior) = ports
        .replay(actor, key, target.operation(), id, &payload)
        .await?
    {
        return Ok(prior);
    }
    let Some((version, status)) = ports.lock_target(actor, target, id).await? else {
        return Err(owner_not_found());
    };
    if version != input.expected_version {
        return Err(stale_version());
    }
    let next = input.expected_version + 1;
    let binding_id = format!("{id}:evidence:{next}");
    let manifest = ports
        .prepare(EvidencePrepare {
            actor,
            target,
            id,
            input: &input,
            version: next,
            purpose: target.purpose(),
            binding_id: &binding_id,
            key,
            now,
        })
        .await?;
    ports.commit_prepared(&binding_id).await?;
    let advance_now = target.advance_takes_now().then_some(now);
    ports.advance_target(actor, target, id, advance_now).await?;
    let result = json!({
        "id": id,
        "version": next,
        "status": status,
        "manifest": manifest,
    });
    ports
        .store_receipt(actor, key, target.operation(), id, &payload, &result, now)
        .await?;
    Ok(result)
}
