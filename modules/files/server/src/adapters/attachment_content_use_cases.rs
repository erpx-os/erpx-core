//! Application for the bounded Files attachment content read.
//!
//! The use case opens no transaction and reads no HTTP request. The owning
//! record's authority is checked through a composition port, the exact company
//! row is loaded by the SQL adapter, and the verified byte store is the only
//! source of response bytes. No TypeScript operation prepares or executes any
//! part of this read.
use crate::application::canonical_original::OriginalByteStore;
use crate::domain::attachment_content::{
    ContentFacts, ContentVariant, MAX_CONTENT_BYTES, select, validate_identifier,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sha2::{Digest, Sha256};

pub type Error = PgTransactionError<BusinessError>;

fn file_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILE_UNAVAILABLE",
        "The private file is temporarily unavailable.",
    )
}

/// Verified bytes plus the exact disposition facts the HTTP adapter returns.
#[derive(Clone, Debug)]
pub struct AttachmentContentRead {
    pub media_type: String,
    pub filename: String,
    pub inline: bool,
    pub body: Vec<u8>,
    pub checksum_sha256: String,
}

pub enum AttachmentContentAccess<'a> {
    Allowed,
    Denied(&'a str),
}

/// Composition-owned owner-unit port. `C` is a `PgConnection` in production;
/// tests use a harmless stand-in so no database is needed for the application.
pub trait AttachmentContentPorts<C>: Send + Sync {
    fn canonical_links<'a>(
        &'a self,
        c: &'a mut C,
        company_id: &'a str,
        attachment_id: &'a str,
    ) -> PgWorkFuture<'a, Vec<String>, BusinessError>;

    fn authorize<'a>(
        &'a self,
        c: &'a mut C,
        facts: &'a ContentFacts,
    ) -> PgWorkFuture<'a, (), BusinessError>;

    fn load<'a>(
        &'a self,
        c: &'a mut C,
        company_id: &'a str,
        link_id: &'a str,
    ) -> PgWorkFuture<'a, Option<ContentFacts>, BusinessError>;

    fn record_access<'a>(
        &'a self,
        c: &'a mut C,
        facts: &'a ContentFacts,
        user_id: &'a str,
        variant: &'static str,
        outcome: AttachmentContentAccess<'a>,
        now: i64,
    ) -> PgWorkFuture<'a, (), BusinessError>;
}

pub struct ReadContent<'a> {
    pub company_id: &'a str,
    pub user_id: &'a str,
    pub link_id: &'a str,
    pub variant: ContentVariant,
    pub now: i64,
}

pub struct ReadCanonical<'a> {
    pub company_id: &'a str,
    pub user_id: &'a str,
    pub attachment_id: &'a str,
    pub variant: ContentVariant,
    pub now: i64,
}

/// Read one link's exact content variant. Authority precedes every byte read;
/// the store result is re-hashed and its length rechecked before access is
/// recorded and the complete reply is returned.
pub async fn read_attachment_content<C, P, S>(
    c: &mut C,
    ports: &P,
    store: &S,
    call: ReadContent<'_>,
) -> Result<AttachmentContentRead, Error>
where
    P: AttachmentContentPorts<C>,
    S: OriginalByteStore,
{
    let ReadContent {
        company_id,
        user_id,
        link_id,
        variant,
        now,
    } = call;
    validate_identifier(link_id, "ATTACHMENT_LINK_NOT_FOUND")?;
    let facts = ports.load(c, company_id, link_id).await?.ok_or_else(|| {
        BusinessError::new(
            FailureKind::NotFound,
            "ATTACHMENT_LINK_NOT_FOUND",
            "File link not found.",
        )
    })?;
    if facts.company_id != company_id {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ATTACHMENT_CROSS_COMPANY",
            "Files cannot cross Companies.",
        )
        .into());
    }
    // Retained generic service order: a Project target is refused before
    // authorization and before any access audit is written; the native
    // Project reader owns those links.
    if facts.target_type == "project" {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "NATIVE_PROJECT_FILES_REQUIRED",
            "Project files are served by the native project file service.",
        )
        .into());
    }
    let result = read_authorized(c, ports, store, &facts, user_id, variant).await;
    let outcome = match &result {
        Ok(_) => AttachmentContentAccess::Allowed,
        Err(PgTransactionError::Business(error)) => AttachmentContentAccess::Denied(error.code),
        Err(PgTransactionError::Persistence(_)) => return result,
    };
    ports
        .record_access(c, &facts, user_id, variant.as_str(), outcome, now)
        .await?;
    result
}

async fn read_authorized<C, P, S>(
    c: &mut C,
    ports: &P,
    store: &S,
    facts: &ContentFacts,
    user_id: &str,
    variant: ContentVariant,
) -> Result<AttachmentContentRead, Error>
where
    P: AttachmentContentPorts<C>,
    S: OriginalByteStore,
{
    ports.authorize(c, facts).await?;
    let selection = select(facts, variant, user_id)?;
    // Retained generic service: a missing or unverifiable stored object is
    // the single 503 FILE_UNAVAILABLE denial, audited with that reason.
    let body = store
        .read_verified(
            &selection.object_key,
            selection.bytes,
            &selection.checksum_sha256,
            MAX_CONTENT_BYTES as usize,
        )
        .await
        .map_err(|_| PgTransactionError::Business(file_unavailable()))?;
    if body.len() != selection.bytes
        || hex::encode(Sha256::digest(&body)) != selection.checksum_sha256
    {
        return Err(file_unavailable().into());
    }
    Ok(AttachmentContentRead {
        media_type: selection.media_type,
        filename: selection.filename,
        inline: selection.inline,
        body,
        checksum_sha256: selection.checksum_sha256,
    })
}

/// Resolve a compatibility attachment identifier through its Company-scoped
/// canonical links. A denied or missing link can fall through; an unavailable
/// store or any other owner failure stops the read.
///
/// Access events remain in the caller's unit. If every candidate is denied,
/// composition must commit the audit within its unit before returning the
/// terminal business denial to the HTTP transport.
pub async fn read_canonical_attachment_content<C, P, S>(
    c: &mut C,
    ports: &P,
    store: &S,
    call: ReadCanonical<'_>,
) -> Result<AttachmentContentRead, Error>
where
    P: AttachmentContentPorts<C>,
    S: OriginalByteStore,
{
    let ReadCanonical {
        company_id,
        user_id,
        attachment_id,
        variant,
        now,
    } = call;
    validate_identifier(attachment_id, "NOT_FOUND")?;
    let links = ports.canonical_links(c, company_id, attachment_id).await?;
    let mut denial = None;
    for link_id in links {
        match read_attachment_content(
            c,
            ports,
            store,
            ReadContent {
                company_id,
                user_id,
                link_id: &link_id,
                variant,
                now,
            },
        )
            .await
        {
            // Treat the owner-local unavailable-source code as terminal: the
            // compatibility transport reports quarantine/rejection separately
            // from a missing link.
            Err(PgTransactionError::Business(error))
                if matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound)
                    && error.code != "ATTACHMENT_NOT_AVAILABLE" =>
            {
                denial = Some(error);
            }
            other => return other,
        }
    }
    Err(denial
        .unwrap_or_else(|| {
            BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Attachment not found through an authorized file link.",
            )
        })
        .into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::attachment_content::ContentVariant;
    use std::future::Future;
    use std::pin::Pin;

    const BODY: &[u8] = b"%PDF-1.4 native attachment";

    struct FakePorts {
        facts: ContentFacts,
        denied: bool,
        accesses: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    fn future<T: Send + 'static>(
        value: Result<T, BusinessError>,
    ) -> Pin<Box<dyn Future<Output = Result<T, PgTransactionError<BusinessError>>> + Send + 'static>>
    {
        Box::pin(async move { value.map_err(PgTransactionError::Business) })
    }

    impl AttachmentContentPorts<()> for FakePorts {
        fn canonical_links<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a str,
            _: &'a str,
        ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
            future(Ok(vec![self.facts.link_id.clone()]))
        }

        fn authorize<'a>(
            &'a self,
            _: &'a mut (),
            _: &'a ContentFacts,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            if self.denied {
                future(Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "DENIED",
                    "Denied.",
                )))
            } else {
                future(Ok(()))
            }
        }
        fn load<'a>(
            &'a self,
            _: &'a mut (),
            company_id: &'a str,
            link_id: &'a str,
        ) -> PgWorkFuture<'a, Option<ContentFacts>, BusinessError> {
            let mut facts = self.facts.clone();
            facts.company_id = company_id.into();
            facts.link_id = link_id.into();
            future(Ok(Some(facts)))
        }
        fn record_access<'a>(
            &'a self,
            _: &'a mut (),
            facts: &'a ContentFacts,
            user_id: &'a str,
            variant: &'static str,
            outcome: AttachmentContentAccess<'a>,
            now: i64,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            let outcome = match outcome {
                AttachmentContentAccess::Allowed => "allowed",
                AttachmentContentAccess::Denied(reason) => reason,
            };
            self.accesses.lock().unwrap().push(format!(
                "{}|{}|{user_id}|{variant}|{outcome}|{now}",
                facts.company_id, facts.link_id
            ));
            future(Ok(()))
        }
    }

    struct FakeStore {
        bytes: Vec<u8>,
    }
    impl OriginalByteStore for FakeStore {
        async fn read_verified(
            &self,
            key: &str,
            size: usize,
            checksum: &str,
            limit: usize,
        ) -> Result<Vec<u8>, BusinessError> {
            assert!(!key.is_empty());
            assert_eq!(size, self.bytes.len());
            assert_eq!(checksum, hex::encode(Sha256::digest(&self.bytes)));
            assert!(self.bytes.len() <= limit);
            Ok(self.bytes.clone())
        }
    }

    fn facts(checksum: String) -> ContentFacts {
        ContentFacts {
            link_id: "link-1".into(),
            set_id: "set-1".into(),
            company_id: "co-1".into(),
            target_type: "staff_task".into(),
            target_id: "task-1".into(),
            purpose_key: None,
            component_kind: None,
            created_by: "actor".into(),
            link_state: "bound".into(),
            source_id: Some("attachment-1".into()),
            source_state: Some("available".into()),
            scanned_at: Some(1),
            scanner_definition_at: Some(1),
            revoked_at: None,
            destroyed_at: None,
            original_name: Some("evidence.pdf".into()),
            media_type: Some("application/pdf".into()),
            bytes: Some(BODY.len() as i64),
            checksum_sha256: Some(checksum),
            object_key: Some("objects/original".into()),
            preview_object_key: None,
            preview_bytes: None,
            preview_checksum_sha256: None,
            preview_media_type: None,
        }
    }

    #[tokio::test]
    async fn reads_verified_bytes_and_records_the_exact_variant() {
        let accesses = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let ports = FakePorts {
            facts: facts(hex::encode(Sha256::digest(BODY))),
            denied: false,
            accesses: accesses.clone(),
        };
        let store = FakeStore {
            bytes: BODY.to_vec(),
        };
        let reply = read_attachment_content(
            &mut (),
            &ports,
            &store,
            ReadContent {
                company_id: "co-1",
                user_id: "reader",
                link_id: "link-1",
                variant: ContentVariant::Original,
                now: 7,
            },
        )
        .await
        .unwrap();
        assert_eq!(reply.media_type, "application/pdf");
        assert_eq!(reply.filename, "evidence.pdf");
        assert!(!reply.inline);
        assert_eq!(reply.body, BODY);
        assert_eq!(reply.checksum_sha256, hex::encode(Sha256::digest(BODY)));
        assert_eq!(
            *accesses.lock().unwrap(),
            vec!["co-1|link-1|reader|original|allowed|7"]
        );
    }

    struct FailingStore;
    impl OriginalByteStore for FailingStore {
        async fn read_verified(
            &self,
            _: &str,
            _: usize,
            _: &str,
            _: usize,
        ) -> Result<Vec<u8>, BusinessError> {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "FILE_ORIGINAL_STORAGE",
                "The verified private file is unavailable.",
            ))
        }
    }

    #[tokio::test]
    async fn project_target_is_refused_before_authority_and_audit() {
        let accesses = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut project = facts(hex::encode(Sha256::digest(BODY)));
        project.target_type = "project".into();
        let ports = FakePorts {
            facts: project,
            denied: false,
            accesses: accesses.clone(),
        };
        let store = FakeStore {
            bytes: BODY.to_vec(),
        };
        let error = read_attachment_content(
            &mut (),
            &ports,
            &store,
            ReadContent {
                company_id: "co-1",
                user_id: "reader",
                link_id: "link-1",
                variant: ContentVariant::Original,
                now: 7,
            },
        )
        .await
        .unwrap_err();
        match error {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "NATIVE_PROJECT_FILES_REQUIRED");
                assert_eq!(error.kind, FailureKind::Unavailable);
            }
            PgTransactionError::Persistence(_) => panic!("business refusal expected"),
        }
        assert!(accesses.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn quarantined_source_and_store_failure_use_retained_generic_codes() {
        let accesses = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut quarantined = facts(hex::encode(Sha256::digest(BODY)));
        quarantined.source_state = Some("quarantined".into());
        let ports = FakePorts {
            facts: quarantined,
            denied: false,
            accesses: accesses.clone(),
        };
        let store = FakeStore {
            bytes: BODY.to_vec(),
        };
        let error = read_attachment_content(
            &mut (),
            &ports,
            &store,
            ReadContent {
                company_id: "co-1",
                user_id: "reader",
                link_id: "link-1",
                variant: ContentVariant::Original,
                now: 7,
            },
        )
        .await
        .unwrap_err();
        match error {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "ATTACHMENT_NOT_AVAILABLE");
                assert_eq!(error.kind, FailureKind::Conflict);
            }
            PgTransactionError::Persistence(_) => panic!("business refusal expected"),
        }
        assert_eq!(
            *accesses.lock().unwrap(),
            vec!["co-1|link-1|reader|original|ATTACHMENT_NOT_AVAILABLE|7"]
        );

        let ports = FakePorts {
            facts: facts(hex::encode(Sha256::digest(BODY))),
            denied: false,
            accesses: accesses.clone(),
        };
        let error = read_attachment_content(
            &mut (),
            &ports,
            &FailingStore,
            ReadContent {
                company_id: "co-1",
                user_id: "reader",
                link_id: "link-1",
                variant: ContentVariant::Original,
                now: 8,
            },
        )
        .await
        .unwrap_err();
        match error {
            PgTransactionError::Business(error) => {
                assert_eq!(error.code, "FILE_UNAVAILABLE");
                assert_eq!(error.kind, FailureKind::Unavailable);
            }
            PgTransactionError::Persistence(_) => panic!("business refusal expected"),
        }
        assert_eq!(
            accesses.lock().unwrap().last().unwrap(),
            "co-1|link-1|reader|original|FILE_UNAVAILABLE|8"
        );
    }

    #[tokio::test]
    async fn authority_denial_precedes_the_byte_store() {
        let ports = FakePorts {
            facts: facts(hex::encode(Sha256::digest(BODY))),
            denied: true,
            accesses: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
        };
        let store = FakeStore {
            bytes: BODY.to_vec(),
        };
        assert!(
            read_attachment_content(
                &mut (),
                &ports,
                &store,
                ReadContent {
                    company_id: "co-1",
                    user_id: "actor",
                    link_id: "link-1",
                    variant: ContentVariant::Original,
                    now: 7,
                },
            )
            .await
            .is_err()
        );
    }
}
