//! Owner-local concrete bridge for retained Legal destruction.
//!
//! [`PgLegalDestruction`] composes the parts this crate already owns: the
//! queued-authority re-read (exact source hash/version, approver and
//! requester), the `iam_same_person` independent-review check, the Files
//! owner's transaction-bound attachment destruction port
//! (`PgAttachmentDestruction`), and the Files byte store
//! (`OriginalDestructionStore`). Live IAM assignment and Commercial
//! purchase/history rights are not decidable inside this crate, so they stay
//! behind [`PgLegalDestructionExternalFence`]; the owner-local
//! `PgLegalDestructionFence` (see `postgres_destruction_fence`) runs the
//! Legal-owned re-reads and delegates cross-owner facts to nested ports with
//! fail-closed defaults. There is no successful fallback for a missing fence. Composition callers that
//! cannot supply the real fence and store yet must use
//! [`FailClosedLegalDestructionBridge`], which refuses every operation.
use erpx_files_server::public::attachment_destruction::{
    AttachmentDestructionLedgerEntry, AttachmentDestructionSource, PgAttachmentDestruction,
    PgAttachmentDestructionPort, RecordRetirement,
};
use erpx_files_server::public::canonical_original::{
    OriginalDestructionStore, lock_canonical_original_sources,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::PgConnection;

use crate::adapters::destruction_queued_authority::read_legal_queued_authority;
use crate::adapters::postgres_destruction::{
    PgLegalDestructionBridge, PgLegalDestructionManifestBridge, RetirementRecord,
};
use crate::adapters::retention_execution::{PgIndependentReview, require_independent_review};
use crate::application::destruction_sources::{
    CurrentDestructionSource, DestructionLedgerEntry, LegalDestructionManifest,
    LockedDestructionSource,
};

type Error = PgTransactionError<BusinessError>;

/// Composition-supplied fence for the facts this crate cannot decide: the
/// queued actor's current IAM assignment/visibility and the current
/// Commercial purchase/history rights. Both methods run on the caller's
/// serializable unit and must fail closed when the right is absent.
pub trait PgLegalDestructionExternalFence: Send {
    fn assert_destruction(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        destruction: &str,
    ) -> impl Future<Output = Result<(), Error>> + Send;
    fn assert_manifest(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        item: &str,
    ) -> impl Future<Output = Result<(), Error>> + Send;
}

/// Concrete owner-local bridge. Generic only over the two composition-owned
/// capabilities (byte store, external fence); every database fact comes from
/// the Legal and Files owner ports above.
pub struct PgLegalDestruction<S, F> {
    store: S,
    files: PgAttachmentDestruction,
    fence: F,
}

impl<S, F> PgLegalDestruction<S, F> {
    pub fn new(store: S, fence: F) -> Self {
        Self {
            store,
            files: PgAttachmentDestruction,
            fence,
        }
    }
}

fn locked(source: AttachmentDestructionSource) -> LockedDestructionSource {
    LockedDestructionSource {
        object_key: source.object_key,
        checksum: source.checksum,
        state: source.state,
        legal_hold: source.legal_hold,
    }
}

fn current(source: AttachmentDestructionSource) -> CurrentDestructionSource {
    CurrentDestructionSource {
        object_key: source.object_key,
        checksum: source.checksum,
        state: source.state,
        legal_hold: source.legal_hold,
    }
}

fn ledger_entry(entry: AttachmentDestructionLedgerEntry) -> DestructionLedgerEntry {
    DestructionLedgerEntry {
        id: entry.id,
        object_key: entry.object_key,
        bytes: entry.bytes,
        variant: entry.variant,
    }
}

/// Byte deletion for one validated manifest. Replay-safe by the store
/// contract; a store failure propagates unchanged and the caller retains the
/// committed journal for review.
async fn destroy_manifest_bytes<S: OriginalDestructionStore>(
    store: &S,
    manifest: &LegalDestructionManifest,
) -> Result<(), Error> {
    store
        .destroy_preserved(&manifest.keys)
        .await
        .map_err(Error::from)
}

impl<S: OriginalDestructionStore, F: PgLegalDestructionExternalFence> PgLegalDestructionBridge
    for PgLegalDestruction<S, F>
{
    async fn prepare(
        &mut self,
        c: &mut PgConnection,
        _company: &str,
        _destruction: &str,
    ) -> Result<(), Error> {
        // Participating Files owner locks before any source read; the Legal
        // advisory/row locks are taken by the journal/execution phases.
        lock_canonical_original_sources(c).await
    }

    async fn assert_current(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        destruction: &str,
    ) -> Result<(), Error> {
        let authority = read_legal_queued_authority(c, company, destruction).await?;
        require_independent_review(
            &mut PgIndependentReview::new(c),
            authority.actor_id(),
            authority.requested_by(),
            company,
        )
        .await?;
        self.fence.assert_destruction(c, company, destruction).await
    }

    async fn locked_source(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        item: &str,
        source: &str,
    ) -> Result<Option<LockedDestructionSource>, Error> {
        Ok(self
            .files
            .locked_source(c, company, item, source)
            .await?
            .map(locked))
    }

    async fn link_current(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        item: &str,
        source: &str,
        link: &str,
    ) -> Result<bool, Error> {
        self.files
            .link_current(c, company, item, source, link)
            .await
    }

    async fn source_shared(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        item: &str,
        source: &str,
    ) -> Result<bool, Error> {
        self.files.source_shared(c, company, item, source).await
    }

    async fn retained_ledger(
        &mut self,
        c: &mut PgConnection,
        source: &str,
    ) -> Result<Vec<DestructionLedgerEntry>, Error> {
        Ok(self
            .files
            .retained_ledger(c, source)
            .await?
            .into_iter()
            .map(ledger_entry)
            .collect())
    }

    async fn object_shared(
        &mut self,
        c: &mut PgConnection,
        source: &str,
        key: &str,
    ) -> Result<bool, Error> {
        self.files.object_shared(c, source, key).await
    }

    async fn destroy(
        &mut self,
        _c: &mut PgConnection,
        _company: &str,
        _destruction: &str,
        manifest: &LegalDestructionManifest,
    ) -> Result<(), Error> {
        // Immediately-before-deletion authorization is the caller's
        // `assert_current` plus the same-unit deletion gate in
        // `AuthorizedLegalDestructionBridge`; this bridge never re-derives
        // authority from a key.
        destroy_manifest_bytes(&self.store, manifest).await
    }

    async fn retire_source(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        source: &str,
        now: i64,
    ) -> Result<(), Error> {
        self.files.retire_source(c, company, source, now).await
    }

    async fn retire_ledger(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        source: &str,
        now: i64,
    ) -> Result<(), Error> {
        self.files.retire_ledger(c, company, source, now).await
    }

    async fn record_retirement(
        &mut self,
        c: &mut PgConnection,
        req: RetirementRecord<'_>,
    ) -> Result<(), Error> {
        self.files
            .record_retirement(
                c,
                req.company,
                req.source,
                RecordRetirement {
                    action: req.action,
                    event_id: req.event_id,
                    details: req.details,
                    now: req.now,
                },
            )
            .await
    }
    // No `seal` override: the trait default drives the application seal over
    // the delegated Files primitives, preserving exact sequencing.
}

impl<S: OriginalDestructionStore, F: PgLegalDestructionExternalFence>
    PgLegalDestructionManifestBridge for PgLegalDestruction<S, F>
{
    async fn prepare_manifest(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        item: &str,
    ) -> Result<(), Error> {
        if company.is_empty() || item.is_empty() {
            return Err(BusinessError::invalid(
                "LEGAL_DESTRUCTION_MANIFEST_INVALID",
                "The destruction manifest fence requires a company and an item.",
            )
            .into());
        }
        lock_canonical_original_sources(c).await?;
        self.fence.assert_manifest(c, company, item).await?;
        let exists: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM legal_items WHERE id=$1 AND company_id=$2)",
        )
        .bind(item)
        .bind(company)
        .fetch_one(&mut *c)
        .await?;
        if !exists {
            return Err(BusinessError::new(
                FailureKind::NotFound,
                "LEGAL_SOURCE_UNAVAILABLE",
                "The Legal source is unavailable.",
            )
            .into());
        }
        Ok(())
    }

    async fn canonical_source(
        &mut self,
        c: &mut PgConnection,
        company: &str,
        item: &str,
        source: &str,
    ) -> Result<Option<CurrentDestructionSource>, Error> {
        Ok(self
            .files
            .canonical_source(c, company, item, source)
            .await?
            .map(current))
    }

    async fn stored_ledger(
        &mut self,
        c: &mut PgConnection,
        source: &str,
    ) -> Result<Vec<DestructionLedgerEntry>, Error> {
        Ok(self
            .files
            .stored_ledger(c, source)
            .await?
            .into_iter()
            .map(ledger_entry)
            .collect())
    }
}

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_DESTRUCTION_BRIDGE_UNAVAILABLE",
        "The retained Legal destruction bridge is unavailable.",
    )
    .into()
}

/// Fail-closed default bridge for composition mounts that do not yet supply
/// the real byte store and external fence. Every operation, including
/// `seal`, refuses; an empty manifest can never seal vacuously through it.
#[derive(Debug, Default, Clone, Copy)]
pub struct FailClosedLegalDestructionBridge;

impl PgLegalDestructionBridge for FailClosedLegalDestructionBridge {
    async fn prepare(
        &mut self,
        _c: &mut PgConnection,
        _company: &str,
        _destruction: &str,
    ) -> Result<(), Error> {
        Err(unavailable())
    }
    async fn assert_current(
        &mut self,
        _c: &mut PgConnection,
        _company: &str,
        _destruction: &str,
    ) -> Result<(), Error> {
        Err(unavailable())
    }
    async fn locked_source(
        &mut self,
        _c: &mut PgConnection,
        _company: &str,
        _item: &str,
        _source: &str,
    ) -> Result<Option<LockedDestructionSource>, Error> {
        Err(unavailable())
    }
    async fn link_current(
        &mut self,
        _c: &mut PgConnection,
        _company: &str,
        _item: &str,
        _source: &str,
        _link: &str,
    ) -> Result<bool, Error> {
        Err(unavailable())
    }
    async fn source_shared(
        &mut self,
        _c: &mut PgConnection,
        _company: &str,
        _item: &str,
        _source: &str,
    ) -> Result<bool, Error> {
        Err(unavailable())
    }
    async fn retained_ledger(
        &mut self,
        _c: &mut PgConnection,
        _source: &str,
    ) -> Result<Vec<DestructionLedgerEntry>, Error> {
        Err(unavailable())
    }
    async fn object_shared(
        &mut self,
        _c: &mut PgConnection,
        _source: &str,
        _key: &str,
    ) -> Result<bool, Error> {
        Err(unavailable())
    }
    async fn destroy(
        &mut self,
        _c: &mut PgConnection,
        _company: &str,
        _destruction: &str,
        _manifest: &LegalDestructionManifest,
    ) -> Result<(), Error> {
        Err(unavailable())
    }
    async fn retire_source(
        &mut self,
        _c: &mut PgConnection,
        _company: &str,
        _source: &str,
        _now: i64,
    ) -> Result<(), Error> {
        Err(unavailable())
    }
    async fn retire_ledger(
        &mut self,
        _c: &mut PgConnection,
        _company: &str,
        _source: &str,
        _now: i64,
    ) -> Result<(), Error> {
        Err(unavailable())
    }
    async fn record_retirement(
        &mut self,
        _c: &mut PgConnection,
        _req: RetirementRecord<'_>,
    ) -> Result<(), Error> {
        Err(unavailable())
    }
    async fn seal(
        &mut self,
        _c: &mut PgConnection,
        _company: &str,
        _destruction: &str,
        _manifest: &LegalDestructionManifest,
        _now: i64,
    ) -> Result<(), Error> {
        Err(unavailable())
    }
}

impl PgLegalDestructionManifestBridge for FailClosedLegalDestructionBridge {
    async fn prepare_manifest(
        &mut self,
        _c: &mut PgConnection,
        _company: &str,
        _item: &str,
    ) -> Result<(), Error> {
        Err(unavailable())
    }
    async fn canonical_source(
        &mut self,
        _c: &mut PgConnection,
        _company: &str,
        _item: &str,
        _source: &str,
    ) -> Result<Option<CurrentDestructionSource>, Error> {
        Err(unavailable())
    }
    async fn stored_ledger(
        &mut self,
        _c: &mut PgConnection,
        _source: &str,
    ) -> Result<Vec<DestructionLedgerEntry>, Error> {
        Err(unavailable())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn test_source() -> AttachmentDestructionSource {
        AttachmentDestructionSource {
            object_key: "legal/co1/item1/doc.pdf".into(),
            checksum: "sha-1".into(),
            state: "available".into(),
            legal_hold: true,
        }
    }

    fn test_manifest() -> LegalDestructionManifest {
        LegalDestructionManifest {
            documents: vec![],
            uploads: vec![],
            keys: vec!["legal/co1/item1/doc.pdf".into(), "private/original".into()],
            canonical_sources: vec![],
        }
    }

    fn business_code(error: &Error) -> (&str, FailureKind) {
        match error {
            Error::Business(business) => (business.code, business.kind),
            Error::Persistence(_) => panic!("expected a business error"),
        }
    }

    #[test]
    fn source_and_ledger_mappings_preserve_every_field() {
        let locked = locked(test_source());
        assert_eq!(locked.object_key, "legal/co1/item1/doc.pdf");
        assert_eq!(locked.checksum, "sha-1");
        assert_eq!(locked.state, "available");
        assert!(locked.legal_hold);
        let current = current(test_source());
        assert_eq!(
            current,
            CurrentDestructionSource {
                object_key: "legal/co1/item1/doc.pdf".into(),
                checksum: "sha-1".into(),
                state: "available".into(),
                legal_hold: true,
            }
        );
        let entry = ledger_entry(AttachmentDestructionLedgerEntry {
            id: "led-1".into(),
            object_key: "private/original".into(),
            bytes: 42,
            variant: "original".into(),
        });
        assert_eq!(entry.id, "led-1");
        assert_eq!(entry.object_key, "private/original");
        assert_eq!(entry.bytes, 42);
        assert_eq!(entry.variant, "original");
    }

    #[test]
    fn fail_closed_default_refuses_with_unavailable() {
        assert_eq!(
            business_code(&unavailable()),
            (
                "LEGAL_DESTRUCTION_BRIDGE_UNAVAILABLE",
                FailureKind::Unavailable
            )
        );
    }

    struct RecordingStore {
        destroyed: Mutex<Vec<String>>,
        fail: Option<BusinessError>,
    }
    impl OriginalDestructionStore for RecordingStore {
        async fn destroy_preserved(&self, keys: &[String]) -> Result<(), BusinessError> {
            if let Some(error) = &self.fail {
                return Err(BusinessError::new(error.kind, error.code, error.message));
            }
            self.destroyed.lock().unwrap().extend(keys.iter().cloned());
            Ok(())
        }
    }

    #[tokio::test]
    async fn destroy_deletes_exactly_the_manifest_keys() {
        let store = RecordingStore {
            destroyed: Mutex::new(vec![]),
            fail: None,
        };
        destroy_manifest_bytes(&store, &test_manifest())
            .await
            .unwrap();
        assert_eq!(
            store.destroyed.into_inner().unwrap(),
            vec!["legal/co1/item1/doc.pdf", "private/original"]
        );
    }

    #[tokio::test]
    async fn destroy_store_failure_propagates_its_business_code() {
        let store = RecordingStore {
            destroyed: Mutex::new(vec![]),
            fail: Some(BusinessError::new(
                FailureKind::Unavailable,
                "STORE_DOWN",
                "The byte store is unavailable.",
            )),
        };
        let error = destroy_manifest_bytes(&store, &test_manifest())
            .await
            .unwrap_err();
        assert_eq!(
            business_code(&error),
            ("STORE_DOWN", FailureKind::Unavailable)
        );
        assert!(store.destroyed.into_inner().unwrap().is_empty());
    }
}
