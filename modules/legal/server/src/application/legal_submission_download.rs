//! Native Legal external-submission download: canonical bytes with the
//! retained disposition, integrity and access-event semantics.
//!
//! This is the holding-surface download for one portal submission
//! (`legal_external_uploads` joined to its share's item), not a document
//! version. Linked originals come from the Files owner through
//! [`LegalSubmissionDownloadOriginalPort`]; there is no stored-text or
//! object-key fallback (the TS fallback is unreachable: a missing link
//! already refused, and `attachmentContent` throws on a missing link).
//! Source, enabled check, original and event commit in the caller's
//! transaction.
use crate::domain::legal_records::{LegalRecordsActor, authorize_export, parse_detail_id, sha256_hex};
use crate::domain::legal_submission_download::{
    LegalSubmissionDownload, LegalSubmissionDownloadSource, submission_attachment_link_required,
    submission_integrity, submission_not_found,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, Clock};
use std::{future::Future, pin::Pin};

pub type LegalSubmissionDownloadError = PgTransactionError<BusinessError>;
pub type LegalSubmissionDownloadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, LegalSubmissionDownloadError>> + Send + 'a>>;
pub type LegalSubmissionDownloadBytesFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<u8>, BusinessError>> + Send + 'a>>;

/// Owner reads on the caller's transaction. `source` applies the retained
/// Company/branch/department/membership visibility to the share's item in
/// the same snapshot; `require_enabled` re-checks `legal_settings.enabled`
/// for the Company (the TS `access(..., "legal.export")` disabled refusal);
/// `record_submission_read` writes the immutable access event (document_id
/// NULL, action `external-submission.download`) before the reply returns.
pub trait LegalSubmissionDownloadPorts {
    fn source<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        id: &'a str,
    ) -> LegalSubmissionDownloadFuture<'a, Option<LegalSubmissionDownloadSource>>;
    fn require_enabled<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
    ) -> LegalSubmissionDownloadFuture<'a, ()>;
    fn record_submission_read<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        source: &'a LegalSubmissionDownloadSource,
        now: i64,
    ) -> LegalSubmissionDownloadFuture<'a, ()>;
}

/// Canonical-original bytes for one linked submission. Composition
/// implements this with the Files owner reader under the
/// `legal_portal_submission` binding (see the canonical-original
/// generalization hunk), revalidating link, source, checksum and media.
pub trait LegalSubmissionDownloadOriginalPort {
    fn original<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        source: &'a LegalSubmissionDownloadSource,
    ) -> LegalSubmissionDownloadBytesFuture<'a>;
}

/// Retained `externalSubmission`: `legal.read` + `legal.export`, visible
/// source, enabled Company, link required, verified bytes, one download
/// access event. One transaction object implements both port traits, so
/// source, original and event commit together on the caller's connection.
pub async fn download_legal_submission<P: LegalSubmissionDownloadPorts + LegalSubmissionDownloadOriginalPort>(
    ports: &mut P,
    actor: &LegalRecordsActor,
    id: &str,
    clock: &impl Clock,
) -> Result<LegalSubmissionDownload, LegalSubmissionDownloadError> {
    authorize_export(actor)?;
    parse_detail_id(id)?;
    let source = ports
        .source(actor, id)
        .await?
        .ok_or_else(|| LegalSubmissionDownloadError::Business(submission_not_found()))?;
    ports.require_enabled(actor).await?;
    if source.attachment_link_id.is_none() {
        return Err(submission_attachment_link_required().into());
    }
    let bytes = ports.original(actor, &source).await?;
    if sha256_hex(&bytes) != source.checksum {
        return Err(submission_integrity().into());
    }
    ports
        .record_submission_read(actor, &source, clock.now().get())
        .await?;
    Ok(LegalSubmissionDownload {
        bytes,
        media_type: source.media_type.clone(),
        name: source.name.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, HoldingId, TimestampMillis, UserId,
    };
    use std::collections::BTreeSet;

    struct FakePorts {
        source: Option<LegalSubmissionDownloadSource>,
        enabled: bool,
        recorded: Vec<String>,
    }

    impl LegalSubmissionDownloadPorts for FakePorts {
        fn source<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            _: &'a str,
        ) -> LegalSubmissionDownloadFuture<'a, Option<LegalSubmissionDownloadSource>> {
            Box::pin(async move { Ok(self.source.clone()) })
        }
        fn require_enabled<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
        ) -> LegalSubmissionDownloadFuture<'a, ()> {
            Box::pin(async move {
                if self.enabled {
                    Ok(())
                } else {
                    Err(crate::domain::legal_submission_download::submission_disabled().into())
                }
            })
        }
        fn record_submission_read<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            source: &'a LegalSubmissionDownloadSource,
            _: i64,
        ) -> LegalSubmissionDownloadFuture<'a, ()> {
            self.recorded.push(source.id.clone());
            Box::pin(async move { Ok(()) })
        }
    }

    impl LegalSubmissionDownloadOriginalPort for FakePorts {
        fn original<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            _: &'a LegalSubmissionDownloadSource,
        ) -> LegalSubmissionDownloadBytesFuture<'a> {
            Box::pin(async move { Ok(b"submission-bytes".to_vec()) })
        }
    }

    struct FixedClock;
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(7)
        }
    }

    fn actor() -> LegalRecordsActor {
        LegalRecordsActor {
            holding_id: HoldingId::new("holding").unwrap(),
            holding_slug: "acme".to_owned(),
            company_id: CompanyId::new("company").unwrap(),
            user_id: UserId::new("user").unwrap(),
            assignment_id: AssignmentId::new("assignment").unwrap(),
            branch_id: None,
            department_id: None,
            role: "legal_manager".to_owned(),
            permissions: BTreeSet::from(["legal.read".to_owned(), "legal.export".to_owned()]),
            actor_json: "{}".to_owned(),
        }
    }

    fn source() -> LegalSubmissionDownloadSource {
        LegalSubmissionDownloadSource {
            id: "submission-1".to_owned(),
            item_id: "item-1".to_owned(),
            name: "Evidence.pdf".to_owned(),
            media_type: "application/pdf".to_owned(),
            checksum: sha256_hex(b"submission-bytes"),
            bytes: 16,
            attachment_link_id: Some("link-1".to_owned()),
            attachment_source_id: Some("source-1".to_owned()),
        }
    }

    #[tokio::test]
    async fn linked_submission_downloads_and_records_the_read() {
        let mut ports = FakePorts {
            source: Some(source()),
            enabled: true,
            recorded: Vec::new(),
        };
        let download = download_legal_submission(&mut ports, &actor(), "submission-1", &FixedClock)
            .await
            .unwrap();
        assert_eq!(download.bytes, b"submission-bytes");
        assert_eq!(download.name, "Evidence.pdf");
        assert_eq!(ports.recorded, ["submission-1"]);
    }

    #[tokio::test]
    async fn unlinked_submission_refuses_before_any_bytes() {
        let mut unlinked = source();
        unlinked.attachment_link_id = None;
        let mut ports = FakePorts {
            source: Some(unlinked),
            enabled: true,
            recorded: Vec::new(),
        };
        let error = download_legal_submission(&mut ports, &actor(), "submission-1", &FixedClock)
            .await
            .unwrap_err();
        assert!(ports.recorded.is_empty());
        let LegalSubmissionDownloadError::Business(error) = error else {
            panic!("business error expected");
        };
        assert_eq!(error.code, "LEGAL_ATTACHMENT_LINK_REQUIRED");
    }
}
