//! Binary Legal downloads: document originals and external submissions.
//!
//! Owner facts (visibility, export/submission audit, permission) stay in
//! `PgLegalRecords`; the object bytes stay in the composition-supplied
//! verified byte store behind [`LegalByteStore`] (the Files verified
//! original store, same port shape as the portal `PortalByteStore`).
//! Provider conversion (`pdf`/`docx` from an inline body) stays with the
//! document-provider owner and fails closed here. No runtime without a
//! bound store ever fabricates bytes; [`UnavailableLegalByteStore`] is the
//! fail-closed default composition replaces.
use crate::adapters::legal_records_use_cases::{
    LegalRecordsError, LegalRecordsPorts, legal_export,
};
use crate::domain::legal_records::{
    LegalRecordsActor, LegalSubmissionDownload, authorize_export, parse_detail_id, sha256_hex,
};
use erpx_files_server::public::canonical_original::ORIGINAL_LIMIT;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{future::Future, pin::Pin};

pub type LegalDownloadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, LegalRecordsError>> + Send + 'a>>;

/// Verified original-byte read supplied by composition: bytes come back
/// only when size and SHA-256 match the owner row, exactly like the TS
/// `FileStore.get` plus checksum check. This crate owns no object storage.
pub trait LegalByteStore: Send + Sync {
    fn read_verified<'a>(
        &'a self,
        key: &'a str,
        size: usize,
        checksum: &'a str,
        limit: usize,
    ) -> LegalDownloadFuture<'a, Vec<u8>>;
}

/// The unbound byte store: every read fails closed, never a fallback.
pub struct UnavailableLegalByteStore;

impl LegalByteStore for UnavailableLegalByteStore {
    fn read_verified<'a>(
        &'a self,
        _key: &'a str,
        _size: usize,
        _checksum: &'a str,
        _limit: usize,
    ) -> LegalDownloadFuture<'a, Vec<u8>> {
        Box::pin(async move { Err(storage_unavailable().into()) })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LegalDownloadBytes {
    pub bytes: Vec<u8>,
    pub media_type: String,
    pub name: String,
}

pub(crate) fn storage_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_STORAGE_UNAVAILABLE",
        "Document storage is unavailable.",
    )
}

fn integrity() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "LEGAL_DOCUMENT_INTEGRITY",
        "The original document failed its integrity check.",
    )
}

fn checked_size(bytes: i64) -> Result<usize, LegalRecordsError> {
    let size = usize::try_from(bytes).map_err(|_| LegalRecordsError::from(integrity()))?;
    if size == 0 || size > ORIGINAL_LIMIT {
        return Err(integrity().into());
    }
    Ok(size)
}

async fn verified_bytes(
    store: &dyn LegalByteStore,
    key: &str,
    bytes: i64,
    checksum: &str,
) -> Result<Vec<u8>, LegalRecordsError> {
    let size = checked_size(bytes)?;
    let data = store
        .read_verified(key, size, checksum, ORIGINAL_LIMIT)
        .await?;
    if data.len() != size || sha256_hex(&data) != checksum {
        return Err(integrity().into());
    }
    Ok(data)
}

/// `GET /legal/documents/{id}` binary form. Export facts and the
/// `document.export.*` audit run in the owner port (skipped there while
/// `requires_provider`); bytes are the inline body or the verified store
/// read, checksum-checked either way.
pub async fn download_document<P: LegalRecordsPorts>(
    ports: &mut P,
    actor: &LegalRecordsActor,
    id: &str,
    format: Option<&str>,
    store: &dyn LegalByteStore,
) -> Result<LegalDownloadBytes, LegalRecordsError> {
    let export = legal_export(ports, actor, id, format).await?;
    if export.requires_provider {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "LEGAL_PROVIDER_UNAVAILABLE",
            "This Legal export needs a configured provider and stays unavailable.",
        )
        .into());
    }
    let bytes = match &export.object_key {
        Some(key) => verified_bytes(store, key, export.bytes, &export.checksum).await?,
        None => {
            let data = export.body.into_bytes();
            if sha256_hex(&data) != export.checksum {
                return Err(integrity().into());
            }
            data
        }
    };
    Ok(LegalDownloadBytes {
        bytes,
        media_type: export.media_type,
        name: export.name,
    })
}

/// `GET /legal/submissions/{id}` binary form, mirroring TS
/// `externalSubmission`: export permission, submission facts port,
/// attachment-link gate, verified bytes, then the download audit.
pub async fn download_submission<P: LegalRecordsPorts>(
    ports: &mut P,
    actor: &LegalRecordsActor,
    id: &str,
    store: &dyn LegalByteStore,
) -> Result<LegalDownloadBytes, LegalRecordsError> {
    authorize_export(actor)?;
    parse_detail_id(id)?;
    let facts: LegalSubmissionDownload = ports.submission(actor, id).await?;
    if facts.attachment_link_id.is_none() {
        return Err(BusinessError::new(
            FailureKind::NotFound,
            "LEGAL_ATTACHMENT_LINK_REQUIRED",
            "This submission has not been migrated to the current attachment lifecycle.",
        )
        .into());
    }
    let bytes = verified_bytes(store, &facts.object_key, facts.bytes, &facts.checksum).await?;
    ports.record_submission_read(actor, &facts).await?;
    Ok(LegalDownloadBytes {
        bytes,
        media_type: facts.media_type,
        name: facts.name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::legal_records_use_cases::LegalRecordsFuture;
    use crate::domain::legal_records::{
        LegalCommandEnvelope, LegalCommandPlan, LegalCommandSource, LegalDetail, LegalExport,
        LegalRegister, LegalRegisterQuery,
    };
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};
    use serde_json::Value;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Fake {
        export: Option<LegalExport>,
        submission: Option<LegalSubmissionDownload>,
        audited: Mutex<Vec<String>>,
    }

    impl LegalRecordsPorts for Fake {
        fn register<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            _: &'a LegalRegisterQuery,
        ) -> LegalRecordsFuture<'a, LegalRegister> {
            Box::pin(async move { Err(storage_unavailable().into()) })
        }
        fn detail<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            _: &'a str,
        ) -> LegalRecordsFuture<'a, LegalDetail> {
            Box::pin(async move { Err(storage_unavailable().into()) })
        }
        fn export<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            _: &'a str,
            _: Option<&'a str>,
        ) -> LegalRecordsFuture<'a, LegalExport> {
            let value = self.export.take();
            Box::pin(async move { value.ok_or_else(|| storage_unavailable().into()) })
        }
        fn replay<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            _: &'a LegalCommandEnvelope,
            _: &'a str,
            _: &'a str,
        ) -> LegalRecordsFuture<'a, Option<Value>> {
            Box::pin(async move { Ok(None) })
        }
        fn source<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            _: &'a str,
        ) -> LegalRecordsFuture<'a, LegalCommandSource> {
            Box::pin(async move { Err(storage_unavailable().into()) })
        }
        fn commit<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            _: &'a str,
            _: &'a str,
            _: &'a LegalCommandPlan,
        ) -> LegalRecordsFuture<'a, Value> {
            Box::pin(async move { Err(storage_unavailable().into()) })
        }
        fn submission<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            _: &'a str,
        ) -> LegalRecordsFuture<'a, LegalSubmissionDownload> {
            let value = self.submission.take();
            Box::pin(async move { value.ok_or_else(|| storage_unavailable().into()) })
        }
        fn record_submission_read<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            facts: &'a LegalSubmissionDownload,
        ) -> LegalRecordsFuture<'a, ()> {
            self.audited.lock().unwrap().push(facts.id.clone());
            Box::pin(async move { Ok(()) })
        }
    }

    struct Store(Vec<u8>);

    impl LegalByteStore for Store {
        fn read_verified<'a>(
            &'a self,
            _key: &'a str,
            _size: usize,
            _checksum: &'a str,
            _limit: usize,
        ) -> LegalDownloadFuture<'a, Vec<u8>> {
            Box::pin(async move { Ok(self.0.clone()) })
        }
    }

    fn actor() -> LegalRecordsActor {
        LegalRecordsActor {
            holding_id: HoldingId::new("holding").unwrap(),
            holding_slug: "acme".into(),
            company_id: CompanyId::new("company").unwrap(),
            user_id: UserId::new("user").unwrap(),
            assignment_id: AssignmentId::new("assignment").unwrap(),
            branch_id: None,
            department_id: None,
            role: "legal_manager".into(),
            permissions: ["legal.read", "legal.export"]
                .iter()
                .map(|value| (*value).to_owned())
                .collect(),
            actor_json: "{}".into(),
        }
    }

    fn export_facts(object_key: Option<&str>, body: &str) -> LegalExport {
        LegalExport {
            id: "document".into(),
            item_id: "item".into(),
            name: "Agreement".into(),
            media_type: "text/plain".into(),
            checksum: sha256_hex(body.as_bytes()),
            bytes: body.len() as i64,
            body: body.to_owned(),
            object_key: object_key.map(str::to_owned),
            requires_provider: false,
        }
    }

    #[tokio::test]
    async fn inline_document_download_verifies_the_body_checksum() {
        let mut ports = Fake {
            export: Some(export_facts(None, "hello")),
            ..Default::default()
        };
        let out = download_document(
            &mut ports,
            &actor(),
            "document",
            None,
            &UnavailableLegalByteStore,
        )
        .await
        .unwrap();
        assert_eq!(out.bytes, b"hello");
        assert_eq!(out.name, "Agreement");
    }

    #[tokio::test]
    async fn stored_document_download_reads_verified_bytes() {
        let mut ports = Fake {
            export: Some(export_facts(Some("legal/object"), "hello")),
            ..Default::default()
        };
        let out = download_document(
            &mut ports,
            &actor(),
            "document",
            None,
            &Store(b"hello".to_vec()),
        )
        .await
        .unwrap();
        assert_eq!(out.bytes, b"hello");
    }

    #[tokio::test]
    async fn stored_document_download_rejects_bad_bytes() {
        let mut ports = Fake {
            export: Some(export_facts(Some("legal/object"), "hello")),
            ..Default::default()
        };
        let error = download_document(
            &mut ports,
            &actor(),
            "document",
            None,
            &Store(b"evil!".to_vec()),
        )
        .await
        .unwrap_err();
        match error {
            LegalRecordsError::Business(error) => {
                assert_eq!(error.code, "LEGAL_DOCUMENT_INTEGRITY")
            }
            LegalRecordsError::Persistence(_) => panic!("expected integrity failure"),
        }
    }

    #[tokio::test]
    async fn provider_exports_fail_closed_without_the_provider_owner() {
        let mut facts = export_facts(None, "hello");
        facts.requires_provider = true;
        let mut ports = Fake {
            export: Some(facts),
            ..Default::default()
        };
        let error = download_document(
            &mut ports,
            &actor(),
            "document",
            Some("pdf"),
            &Store(b"hello".to_vec()),
        )
        .await
        .unwrap_err();
        match error {
            LegalRecordsError::Business(error) => {
                assert_eq!(error.code, "LEGAL_PROVIDER_UNAVAILABLE")
            }
            LegalRecordsError::Persistence(_) => panic!("expected provider failure"),
        }
    }

    #[tokio::test]
    async fn submission_download_audits_only_after_verified_bytes() {
        let facts = LegalSubmissionDownload {
            id: "submission".into(),
            item_id: "item".into(),
            object_key: "legal/submission".into(),
            checksum: sha256_hex(b"hello"),
            name: "Reply".into(),
            media_type: "text/plain".into(),
            bytes: 5,
            attachment_link_id: Some("link".into()),
        };
        let mut ports = Fake {
            submission: Some(facts.clone()),
            ..Default::default()
        };
        let out = download_submission(
            &mut ports,
            &actor(),
            "submission",
            &Store(b"hello".to_vec()),
        )
        .await
        .unwrap();
        assert_eq!(out.bytes, b"hello");
        assert_eq!(ports.audited.lock().unwrap().as_slice(), ["submission"]);

        let mut unlinked = facts.clone();
        unlinked.attachment_link_id = None;
        let mut ports = Fake {
            submission: Some(unlinked),
            ..Default::default()
        };
        let error = download_submission(
            &mut ports,
            &actor(),
            "submission",
            &Store(b"hello".to_vec()),
        )
        .await
        .unwrap_err();
        match error {
            LegalRecordsError::Business(error) => {
                assert_eq!(error.code, "LEGAL_ATTACHMENT_LINK_REQUIRED")
            }
            LegalRecordsError::Persistence(_) => panic!("expected link failure"),
        }
        assert!(ports.audited.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn unbound_store_fails_closed() {
        let mut ports = Fake {
            export: Some(export_facts(Some("legal/object"), "hello")),
            ..Default::default()
        };
        assert!(
            download_document(
                &mut ports,
                &actor(),
                "document",
                None,
                &UnavailableLegalByteStore,
            )
            .await
            .is_err()
        );
    }
}
