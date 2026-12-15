//! Native Legal document download: original bytes with the retained
//! disposition, integrity and access-event semantics.
//!
//! This is the holding-surface download, not the private-development JSON
//! export template: the caller receives verified bytes and the exact
//! filename/media facts for an attachment reply. Linked originals come from
//! the Files owner through [`LegalDownloadOriginalPort`] (composition binds
//! the canonical-original reader on the same transaction); stored text
//! bodies are hash-checked here; `pdf`/`docx` generation for stored text
//! bodies stays behind [`LegalDownloadProviderPort`]. The source read and
//! the export access event commit in the caller's transaction.
use crate::domain::legal_download::{
    DOCX_MEDIA_TYPE, LegalDownload, LegalDownloadSource, PDF_MEDIA_TYPE, attachment_link_required,
    document_disposed, document_frozen, document_integrity, download_not_found,
    parse_download_format,
};
use crate::domain::legal_records::{
    LegalRecordsActor, authorize_export, parse_detail_id, sha256_hex,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, Clock};
use std::{future::Future, pin::Pin};

pub type LegalDownloadError = PgTransactionError<BusinessError>;
pub type LegalDownloadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, LegalDownloadError>> + Send + 'a>>;
pub type LegalDownloadBytesFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<u8>, BusinessError>> + Send + 'a>>;

/// Owner reads on the caller's transaction. `source` applies the retained
/// Company/branch/department/membership visibility and reads the destroyed
/// and retention-in-progress flags in the same snapshot; `record_export`
/// writes the immutable access event before the reply is returned.
pub trait LegalDownloadPorts {
    fn source<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        id: &'a str,
    ) -> LegalDownloadFuture<'a, Option<LegalDownloadSource>>;
    fn record_export<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        source: &'a LegalDownloadSource,
        format: Option<&'a str>,
        now: i64,
    ) -> LegalDownloadFuture<'a, ()>;
}

/// Canonical-original bytes for one linked document. Composition implements
/// this with the Files owner reader, which revalidates the link, source,
/// checksum and media type and reads only through the verified byte store.
pub trait LegalDownloadOriginalPort {
    fn original<'a>(
        &'a mut self,
        actor: &'a LegalRecordsActor,
        source: &'a LegalDownloadSource,
    ) -> LegalDownloadBytesFuture<'a>;
}

/// Stored-text rendering for the generated formats. Composition binds the
/// document provider; an unbound provider fails closed per format.
pub trait LegalDownloadProviderPort: Send + Sync {
    fn docx<'a>(&'a self, body: &'a str) -> LegalDownloadBytesFuture<'a>;
    fn pdf<'a>(&'a self, body: &'a str) -> LegalDownloadBytesFuture<'a>;
}

/// Retained `documentExport`: `legal.read` + `legal.export`, visible source,
/// destroyed/frozen refusals, verified bytes, one export access event.
/// Linked originals ignore `format`; stored bodies gain `.txt` unless a
/// generated `pdf`/`docx` rendering was selected. One transaction object
/// implements both port traits, so source, original and event commit
/// together on the caller's connection.
pub async fn download_legal_document<P: LegalDownloadPorts + LegalDownloadOriginalPort>(
    ports: &mut P,
    provider: &dyn LegalDownloadProviderPort,
    actor: &LegalRecordsActor,
    id: &str,
    format: Option<&str>,
    clock: &impl Clock,
) -> Result<LegalDownload, LegalDownloadError> {
    authorize_export(actor)?;
    parse_detail_id(id)?;
    let format = parse_download_format(format)?;
    let source = ports
        .source(actor, id)
        .await?
        .ok_or_else(|| LegalDownloadError::Business(download_not_found()))?;
    if source.disposed {
        return Err(document_disposed().into());
    }
    if source.destroying {
        return Err(document_frozen().into());
    }
    let (bytes, media_type, name) = if let Some(_link) = &source.attachment_link_id {
        let bytes = ports.original(actor, &source).await?;
        if sha256_hex(&bytes) != source.checksum {
            return Err(document_integrity().into());
        }
        (bytes, source.media_type.clone(), source.name.clone())
    } else if source.object_key.is_some() {
        return Err(attachment_link_required().into());
    } else {
        let body = source.body.as_bytes();
        if sha256_hex(body) != source.checksum {
            return Err(document_integrity().into());
        }
        match format {
            Some("docx") => (
                provider.docx(&source.body).await?,
                DOCX_MEDIA_TYPE.to_owned(),
                format!("{}.docx", source.name),
            ),
            Some("pdf") => (
                provider.pdf(&source.body).await?,
                PDF_MEDIA_TYPE.to_owned(),
                format!("{}.pdf", source.name),
            ),
            _ => (
                body.to_vec(),
                source.media_type.clone(),
                format!("{}.txt", source.name),
            ),
        }
    };
    ports
        .record_export(actor, &source, format, clock.now().get())
        .await?;
    Ok(LegalDownload {
        bytes,
        media_type,
        name,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::legal_download::LegalDownloadSource;
    use erpx_platform_shared_server::public::{
        AssignmentId, CompanyId, HoldingId, TimestampMillis, UserId,
    };
    use std::collections::BTreeSet;

    struct FakePorts {
        source: Option<LegalDownloadSource>,
        recorded: Vec<String>,
    }

    impl LegalDownloadPorts for FakePorts {
        fn source<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            _: &'a str,
        ) -> LegalDownloadFuture<'a, Option<LegalDownloadSource>> {
            Box::pin(async move { Ok(self.source.clone()) })
        }
        fn record_export<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            source: &'a LegalDownloadSource,
            format: Option<&'a str>,
            _: i64,
        ) -> LegalDownloadFuture<'a, ()> {
            self.recorded
                .push(format!("{}:{}", source.id, format.unwrap_or("original")));
            Box::pin(async move { Ok(()) })
        }
    }

    impl LegalDownloadOriginalPort for FakePorts {
        fn original<'a>(
            &'a mut self,
            _: &'a LegalRecordsActor,
            source: &'a LegalDownloadSource,
        ) -> LegalDownloadBytesFuture<'a> {
            let _ = source;
            Box::pin(async move { Ok(b"original-bytes".to_vec()) })
        }
    }

    struct FakeProvider;
    impl LegalDownloadProviderPort for FakeProvider {
        fn docx<'a>(&'a self, body: &'a str) -> LegalDownloadBytesFuture<'a> {
            Box::pin(async move { Ok(format!("docx:{body}").into_bytes()) })
        }
        fn pdf<'a>(&'a self, body: &'a str) -> LegalDownloadBytesFuture<'a> {
            Box::pin(async move { Ok(format!("pdf:{body}").into_bytes()) })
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

    fn source() -> LegalDownloadSource {
        const BODY: &str = "Stored text body";
        LegalDownloadSource {
            id: "document-1".to_owned(),
            item_id: "item-1".to_owned(),
            name: "Contract".to_owned(),
            media_type: "text/plain".to_owned(),
            checksum: sha256_hex(BODY.as_bytes()),
            bytes: BODY.len() as i64,
            body: BODY.to_owned(),
            object_key: None,
            attachment_link_id: None,
            attachment_source_id: None,
            disposed: false,
            destroying: false,
        }
    }

    #[tokio::test]
    async fn stored_body_downloads_as_text_and_records_the_export() {
        let mut ports = FakePorts {
            source: Some(source()),
            recorded: Vec::new(),
        };
        let download = download_legal_document(
            &mut ports,
            &FakeProvider,
            &actor(),
            "document-1",
            None,
            &FixedClock,
        )
        .await
        .unwrap();
        assert_eq!(download.bytes, b"Stored text body");
        assert_eq!(download.name, "Contract.txt");
        assert_eq!(ports.recorded, ["document-1:original"]);
    }

    #[tokio::test]
    async fn disposed_source_refuses_before_any_bytes() {
        let mut disposed = source();
        disposed.disposed = true;
        let mut ports = FakePorts {
            source: Some(disposed),
            recorded: Vec::new(),
        };
        let error = download_legal_document(
            &mut ports,
            &FakeProvider,
            &actor(),
            "document-1",
            None,
            &FixedClock,
        )
        .await
        .unwrap_err();
        assert!(ports.recorded.is_empty());
        let LegalDownloadError::Business(error) = error else {
            panic!("business error expected");
        };
        assert_eq!(error.code, "LEGAL_DOCUMENT_DISPOSED");
    }
}
