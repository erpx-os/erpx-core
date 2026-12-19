//! Composition binds for the native customer-portal attachments router.
//!
//! The customer-360 owner router resolves the verified session and the
//! Holding binding scope, then delegates set/link/upload commands to its
//! `PortalAttachmentCommands` port. That port is filed 1:1 by
//! [`PortalCommandsAdapter`] over the Files owner's
//! `PgPortalAttachmentCommands` (authority is the Files dispatcher
//! authority from W347). Preview bytes are read from the Holding local
//! object root with the same sha256-directory/current.json layout the
//! TS `LocalFileStore` and the Rust `LocalPreviewStore` publish into.
#![cfg(feature = "private-field-api")]
use erpx_customer_360_server::public::customer_portal_attachments_http::{
    PortalAttachmentCommands as Cust360Commands, PortalAttachmentObjectReader,
    PortalAttachmentWorkActor as CustWorkActor, PortalAttachmentsFuture,
    PortalCreateSetBody as CustCreateSetBody, PortalReserveFileBody as CustReserveFileBody,
    CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE_CODE,
};
use erpx_files_server::public::attachment_create_set::{
    AttachmentCreateSetEnvironment, AttachmentIntakeReadiness,
};
use erpx_files_server::public::field_visit_upload::LocalFieldQuarantineWriter;
use erpx_files_server::public::portal_attachment_commands::{
    AttachmentIntakeProbe, LocalPortalAttachmentQuarantineWriter, PgPortalAttachmentAuthority,
    PgPortalAttachmentCommands, PortalAttachmentCommands as FilesCommands,
    PortalAttachmentWorkActor as FilesWorkActor,
    PortalCreateSetBody as FilesCreateSetBody, PortalPurchaseMode,
    PortalReserveFileBody as FilesReserveFileBody,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use std::sync::Arc;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE_CODE,
        "The customer file backend is unavailable.",
    )
}

fn work_actor(work: &CustWorkActor) -> FilesWorkActor {
    FilesWorkActor {
        user_id: work.user_id.clone(),
        email: work.email.clone(),
        company_id: work.company_id.clone(),
        binding_id: work.binding_id.clone(),
        assignment_id: work.assignment_id.clone(),
        role: work.role.clone(),
    }
}

/// Field-copy adapter from the customer-360 command port to the Files
/// owner's PostgreSQL implementation. The reviewed store root only exists
/// when the Field Files providers (ClamAV/preview) are configured, so the
/// intake probe reports ready exactly when a root was supplied; the
/// native scan receipt still gates bind and content downstream.
pub(crate) struct PortalCommandsAdapter {
    inner: PgPortalAttachmentCommands<PgPortalAttachmentAuthority, LocalPortalAttachmentQuarantineWriter>,
}

pub(crate) fn portal_commands(
    pool: sqlx::PgPool,
    root: &std::path::Path,
    holding_id: &str,
    environment: AttachmentCreateSetEnvironment,
) -> Result<PortalCommandsAdapter, BusinessError> {
    let writer = LocalPortalAttachmentQuarantineWriter::new(LocalFieldQuarantineWriter::open(
        root, 2,
    )?);
    let probe: AttachmentIntakeProbe = Arc::new(|enabled| AttachmentIntakeReadiness {
        enabled,
        ready: true,
        preview_ready: true,
    });
    let authority = PgPortalAttachmentAuthority::new(PortalPurchaseMode::Enforced, probe);
    Ok(PortalCommandsAdapter {
        inner: PgPortalAttachmentCommands::new(pool, authority, writer, holding_id, environment),
    })
}

impl Cust360Commands for PortalCommandsAdapter {
    fn sets_metadata<'a>(
        &'a self,
        work: &'a CustWorkActor,
        target_id: &'a str,
        expected_target_version: Option<i64>,
    ) -> PortalAttachmentsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let work = work_actor(work);
            self.inner
                .sets_metadata(&work, target_id, expected_target_version)
                .await
        })
    }

    fn link_status<'a>(
        &'a self,
        work: &'a CustWorkActor,
        link_id: &'a str,
    ) -> PortalAttachmentsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let work = work_actor(work);
            self.inner.link_status(&work, link_id).await
        })
    }

    fn create_set<'a>(
        &'a self,
        work: &'a CustWorkActor,
        body: &'a CustCreateSetBody,
        key: &'a str,
    ) -> PortalAttachmentsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let work = work_actor(work);
            let body = FilesCreateSetBody {
                target_type: body.target_type.clone(),
                target_id: body.target_id.clone(),
                component_kind: body.component_kind.clone(),
                component_ref: body.component_ref.clone(),
                purpose_key: body.purpose_key.clone(),
                expected_target_version: body.expected_target_version,
            };
            self.inner.create_set(&work, &body, key).await
        })
    }

    fn reserve_file<'a>(
        &'a self,
        work: &'a CustWorkActor,
        set_id: &'a str,
        body: &'a CustReserveFileBody,
        key: &'a str,
    ) -> PortalAttachmentsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let work = work_actor(work);
            let body = FilesReserveFileBody {
                filename: body.filename.clone(),
                media_type: body.media_type.clone(),
                bytes: body.bytes,
                caption: body.caption.clone(),
            };
            self.inner.reserve_file(&work, set_id, &body, key).await
        })
    }

    fn withdraw<'a>(
        &'a self,
        work: &'a CustWorkActor,
        link_id: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> PortalAttachmentsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let work = work_actor(work);
            self.inner.withdraw(&work, link_id, reason, key).await
        })
    }

    fn upload<'a>(
        &'a self,
        work: &'a CustWorkActor,
        upload_id: &'a str,
        content_type: Option<&'a str>,
        bytes: &'a [u8],
    ) -> PortalAttachmentsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let work = work_actor(work);
            self.inner.upload(&work, upload_id, content_type, bytes).await
        })
    }
}

/// Local object reader over one Holding store root: the directory is the
/// hex sha256 of the key, `current.json` names the immutable version and
/// the version file holds the bytes — the layout both the TS
/// `LocalFileStore` and the Rust `LocalPreviewStore` publish.
pub(crate) struct LocalPortalObjectReader {
    root: PathBuf,
}

impl LocalPortalObjectReader {
    pub(crate) fn new(root: PathBuf) -> Self {
        Self { root }
    }
}

impl PortalAttachmentObjectReader for LocalPortalObjectReader {
    fn read_object<'a>(&'a self, key: &'a str) -> PortalAttachmentsFuture<'a, Option<Vec<u8>>> {
        Box::pin(async move {
            let directory = self.root.join(hex::encode(Sha256::digest(key.as_bytes())));
            let manifest = match tokio::fs::read(directory.join("current.json")).await {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return Ok(None);
                }
                Err(_) => return Err(unavailable()),
            };
            let manifest: serde_json::Value =
                serde_json::from_slice(&manifest).map_err(|_| unavailable())?;
            let version = manifest
                .get("version")
                .and_then(serde_json::Value::as_str)
                .filter(|version| {
                    !version.is_empty()
                        && !version.contains('/')
                        && !version.contains('\\')
                        && *version != ".."
                        && !version.chars().any(char::is_control)
                })
                .ok_or_else(unavailable)?;
            match tokio::fs::read(directory.join(version)).await {
                Ok(bytes) => Ok(Some(bytes)),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
                Err(_) => Err(unavailable()),
            }
        })
    }
}
