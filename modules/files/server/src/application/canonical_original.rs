use crate::domain::canonical_original::{CanonicalOriginalFacts, LegalOriginalQuery, changed};
use erpx_platform_shared_server::public::BusinessError;
use sha2::{Digest, Sha256};
use std::future::Future;

/// Storage capability is injected only at composition. A database object key
/// never authorizes a read; the Files application obtains current owner policy
/// before invoking this port.
pub trait OriginalByteStore: Send + Sync {
    fn read_verified(
        &self,
        key: &str,
        size: usize,
        checksum: &str,
        limit: usize,
    ) -> impl Future<Output = Result<Vec<u8>, BusinessError>> + Send;
}

/// Byte-only counterpart to the TS `FileStore::destroyPreserved` port
/// (`platform/runtime/server/src/adapters/runtime/types.ts:57`). The caller
/// (legal destruction bridge) asserts destruction authority and manifest
/// scope inside its transaction before invoking this port; stores never
/// re-derive authority from a key. Replay-safe by contract: deleting an
/// already-deleted key succeeds, matching TS `rm(..., {force:true})` on the
/// local store and idempotent S3 `DeleteObject` on MinIO.
pub trait OriginalDestructionStore: Send + Sync {
    fn destroy_preserved(
        &self,
        keys: &[String],
    ) -> impl Future<Output = Result<(), BusinessError>> + Send;
}

/// Called by the transaction adapter only after the current owning record
/// policy succeeds. Keep byte integrity independent of a particular disk or
/// object-store adapter, including injected adapters used by other runtimes.
pub(crate) async fn read_original_bytes(
    store: &impl OriginalByteStore,
    facts: &CanonicalOriginalFacts,
    query: &LegalOriginalQuery,
) -> Result<Vec<u8>, BusinessError> {
    facts.validate(query)?;
    let bytes = store
        .read_verified(
            &facts.object_key,
            facts.bytes as usize,
            &facts.checksum_sha256,
            query.max_bytes,
        )
        .await?;
    if bytes.len() != facts.bytes as usize
        || bytes.len() > query.max_bytes
        || hex::encode(Sha256::digest(&bytes)) != query.expected_checksum_sha256
    {
        return Err(changed());
    }
    Ok(bytes)
}
