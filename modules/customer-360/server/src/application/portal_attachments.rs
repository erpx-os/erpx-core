//! SQL-free ports and use cases for the native customer-portal attachment
//! list/preview reads (the retired `application/portal-attachments.ts`).
//!
//! The verified customer actor, the Holding binding scope, the files-owned
//! rows and the stored preview bytes are composition facts behind these
//! ports; composition runs them on the Holding transaction and rechecks
//! request authority around the calls. This module never verifies a
//! session, reads files SQL or records anything except through the port.
use crate::domain::portal::CustomerSharedFile;
use crate::domain::portal_attachments::{PortalCreateSetBody, PortalReserveFileBody};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;

pub type PortalAttachmentsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// The verified external customer actor (`Pick<..., "userId" | "email">`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalAttachmentActor {
    pub user_id: String,
    pub email: String,
}

/// The retired `CustomerPortalBindingScope` row shape.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalBindingScope {
    pub id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub version: i64,
}

/// The retired target kinds: `"set"`, `"link"` and `"upload"`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PortalAttachmentTargetKind {
    Set,
    Link,
    Upload,
}

impl PortalAttachmentTargetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Set => "set",
            Self::Link => "link",
            Self::Upload => "upload",
        }
    }
}

/// One files-owned shared-file row, grouped by binding below.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalSharedFileRow {
    pub binding_id: String,
    pub link_id: String,
    pub label: String,
}

/// The retired private preview row: the object key and media type are
/// files-owned facts; the key itself never leaves this owner boundary.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalPreviewRow {
    pub company_id: String,
    pub link_id: String,
    pub attachment_id: String,
    pub preview_object_key: String,
    pub preview_media_type: String,
}

/// The access audit event recorded only after the preview bytes exist.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalAttachmentAccessEvent {
    pub id: String,
    pub company_id: String,
    pub attachment_id: String,
    pub link_id: String,
    pub user_id: String,
    pub now: i64,
}

/// One sanitized shared preview, ready for the adapter to frame.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalSharedPreview {
    pub bytes: Vec<u8>,
    pub media_type: String,
}

/// The customer-authority binding read and the files-owned reads/writes.
/// Composition supplies the Holding-scoped implementations; every method
/// must be able to run on the one locked unit the caller opens.
pub trait PortalAttachmentRepository: Send + Sync {
    fn binding_scope<'a>(
        &'a self,
        actor: &'a PortalAttachmentActor,
        binding_id: &'a str,
        now: i64,
    ) -> PortalAttachmentsFuture<'a, Option<PortalBindingScope>>;

    fn attachment_target<'a>(
        &'a self,
        kind: PortalAttachmentTargetKind,
        id: &'a str,
    ) -> PortalAttachmentsFuture<'a, Option<String>>;

    fn shared_file_rows<'a>(
        &'a self,
        actor: &'a PortalAttachmentActor,
        binding_ids: &'a [String],
        now: i64,
    ) -> PortalAttachmentsFuture<'a, Vec<PortalSharedFileRow>>;

    fn preview_row<'a>(
        &'a self,
        actor: &'a PortalAttachmentActor,
        link_id: &'a str,
        now: i64,
    ) -> PortalAttachmentsFuture<'a, Option<PortalPreviewRow>>;

    fn record_access<'a>(
        &'a self,
        event: &'a PortalAttachmentAccessEvent,
    ) -> PortalAttachmentsFuture<'a, ()>;
}

/// The Holding file store read, by preview object key only.
pub trait PortalAttachmentFiles: Send + Sync {
    fn get<'a>(&'a self, key: &'a str) -> PortalAttachmentsFuture<'a, Option<Vec<u8>>>;
}

/// Stable error code for command routes whose Files port is not bound.
pub const CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE_CODE: &str =
    "CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE";

fn backend_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE_CODE,
        "The customer file backend is unavailable.",
    )
}

/// The synthetic external-customer work actor for one verified binding
/// (the retired `customerPortalWorkContext` subset the Files commands
/// authorize against): the session user, the lowercased email, the
/// binding company, and assignment `customer-portal:{binding_id}`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalAttachmentWorkActor {
    pub user_id: String,
    pub email: String,
    pub company_id: String,
    pub binding_id: String,
    pub assignment_id: String,
    pub role: String,
}

fn work_actor(
    actor: &PortalAttachmentActor,
    binding: &PortalBindingScope,
) -> PortalAttachmentWorkActor {
    PortalAttachmentWorkActor {
        user_id: actor.user_id.clone(),
        email: actor.email.to_lowercase(),
        company_id: binding.company_id.clone(),
        binding_id: binding.id.clone(),
        assignment_id: format!("customer-portal:{}", binding.id),
        role: "external_customer".to_owned(),
    }
}

/// Files-owned command port for the set/link/upload routes.
///
/// Trait-only by design: this crate holds no command SQL plans (its Pg
/// adapter carries only the six read statements: binding scope, three
/// target reads, shared rows, preview row, access insert), so composition
/// binds the Files owner's real implementation of these commands. Each
/// method receives the already-resolved work actor (binding authority was
/// rechecked by the use cases below) and returns the Files DTO as JSON,
/// exactly like the retired routes forwarded the Files service result.
/// The real implementation must preserve the retired contracts:
/// `reserve_file` replies carry `uploadIntentId`; `upload` resolves the
/// reservation first (`UPLOAD_NOT_FOUND`), requires the exact reserved
/// media type (`UPLOAD_TYPE`) and exact declared size (`UPLOAD_SIZE`);
/// create/reserve/withdraw honor the idempotency key; withdraw records
/// the trimmed reason. Until bound, [`UnavailablePortalAttachmentCommands`]
/// answers every method with the 503 backend-unavailable error.
pub trait PortalAttachmentCommands: Send + Sync {
    fn sets_metadata<'a>(
        &'a self,
        work: &'a PortalAttachmentWorkActor,
        target_id: &'a str,
        expected_target_version: Option<i64>,
    ) -> PortalAttachmentsFuture<'a, serde_json::Value>;

    fn link_status<'a>(
        &'a self,
        work: &'a PortalAttachmentWorkActor,
        link_id: &'a str,
    ) -> PortalAttachmentsFuture<'a, serde_json::Value>;

    fn create_set<'a>(
        &'a self,
        work: &'a PortalAttachmentWorkActor,
        body: &'a PortalCreateSetBody,
        key: &'a str,
    ) -> PortalAttachmentsFuture<'a, serde_json::Value>;

    fn reserve_file<'a>(
        &'a self,
        work: &'a PortalAttachmentWorkActor,
        set_id: &'a str,
        body: &'a PortalReserveFileBody,
        key: &'a str,
    ) -> PortalAttachmentsFuture<'a, serde_json::Value>;

    fn withdraw<'a>(
        &'a self,
        work: &'a PortalAttachmentWorkActor,
        link_id: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> PortalAttachmentsFuture<'a, serde_json::Value>;

    fn upload<'a>(
        &'a self,
        work: &'a PortalAttachmentWorkActor,
        upload_id: &'a str,
        content_type: Option<&'a str>,
        bytes: &'a [u8],
    ) -> PortalAttachmentsFuture<'a, serde_json::Value>;
}

/// Fail-closed [`PortalAttachmentCommands`] used until composition binds
/// the Files owner's implementation: every command is the 503
/// backend-unavailable error and nothing is written.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailablePortalAttachmentCommands;

impl PortalAttachmentCommands for UnavailablePortalAttachmentCommands {
    fn sets_metadata<'a>(
        &'a self,
        _work: &'a PortalAttachmentWorkActor,
        _target_id: &'a str,
        _expected_target_version: Option<i64>,
    ) -> PortalAttachmentsFuture<'a, serde_json::Value> {
        Box::pin(async move { Err(backend_unavailable()) })
    }
    fn link_status<'a>(
        &'a self,
        _work: &'a PortalAttachmentWorkActor,
        _link_id: &'a str,
    ) -> PortalAttachmentsFuture<'a, serde_json::Value> {
        Box::pin(async move { Err(backend_unavailable()) })
    }
    fn create_set<'a>(
        &'a self,
        _work: &'a PortalAttachmentWorkActor,
        _body: &'a PortalCreateSetBody,
        _key: &'a str,
    ) -> PortalAttachmentsFuture<'a, serde_json::Value> {
        Box::pin(async move { Err(backend_unavailable()) })
    }
    fn reserve_file<'a>(
        &'a self,
        _work: &'a PortalAttachmentWorkActor,
        _set_id: &'a str,
        _body: &'a PortalReserveFileBody,
        _key: &'a str,
    ) -> PortalAttachmentsFuture<'a, serde_json::Value> {
        Box::pin(async move { Err(backend_unavailable()) })
    }
    fn withdraw<'a>(
        &'a self,
        _work: &'a PortalAttachmentWorkActor,
        _link_id: &'a str,
        _reason: &'a str,
        _key: &'a str,
    ) -> PortalAttachmentsFuture<'a, serde_json::Value> {
        Box::pin(async move { Err(backend_unavailable()) })
    }
    fn upload<'a>(
        &'a self,
        _work: &'a PortalAttachmentWorkActor,
        _upload_id: &'a str,
        _content_type: Option<&'a str>,
        _bytes: &'a [u8],
    ) -> PortalAttachmentsFuture<'a, serde_json::Value> {
        Box::pin(async move { Err(backend_unavailable()) })
    }
}

fn binding_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "CUSTOMER_PORTAL_ATTACHMENT_UNAVAILABLE",
        "This customer file area is unavailable.",
    )
}
fn file_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "CUSTOMER_PORTAL_ATTACHMENT_UNAVAILABLE",
        "This customer file is unavailable.",
    )
}
fn shared_file_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "CUSTOMER_SHARED_FILE_NOT_FOUND",
        "Shared file not found.",
    )
}
fn preview_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILE_UNAVAILABLE",
        "The shared preview is temporarily unavailable.",
    )
}

/// The binding scope for one verified actor; anything but an exact row
/// is the retired 404, never an empty or guessed scope.
pub async fn portal_attachment_binding_scope<R: PortalAttachmentRepository + ?Sized>(
    repository: &R,
    actor: &PortalAttachmentActor,
    binding_id: &str,
    now: i64,
) -> Result<PortalBindingScope, BusinessError> {
    repository
        .binding_scope(actor, binding_id, now)
        .await?
        .ok_or_else(binding_unavailable)
}

/// The binding id owning one set, link or upload; absent is the retired
/// 404 file error, so callers cannot probe other bindings' files.
pub async fn portal_attachment_target<R: PortalAttachmentRepository + ?Sized>(
    repository: &R,
    kind: PortalAttachmentTargetKind,
    id: &str,
) -> Result<String, BusinessError> {
    repository
        .attachment_target(kind, id)
        .await?
        .ok_or_else(file_unavailable)
}

/// The approved shared files for these bindings, grouped by binding in
/// row order. An empty id set queries nothing, exactly like the retired
/// application.
pub async fn portal_attachment_shared_files<R: PortalAttachmentRepository + ?Sized>(
    repository: &R,
    actor: &PortalAttachmentActor,
    binding_ids: &[String],
    now: i64,
) -> Result<BTreeMap<String, Vec<CustomerSharedFile>>, BusinessError> {
    let mut grouped: BTreeMap<String, Vec<CustomerSharedFile>> = BTreeMap::new();
    if binding_ids.is_empty() {
        return Ok(grouped);
    }
    for row in repository.shared_file_rows(actor, binding_ids, now).await? {
        grouped
            .entry(row.binding_id)
            .or_default()
            .push(CustomerSharedFile {
                link_id: row.link_id,
                label: row.label,
                preview_available: true,
            });
    }
    Ok(grouped)
}

/// The sanitized shared preview for one link. Order is the contract: an
/// absent row never reads a file and never records access; absent bytes
/// never record access; the access event is recorded only once the bytes
/// exist, and its failure replaces the reply.
pub async fn portal_attachment_shared_preview<
    R: PortalAttachmentRepository + ?Sized,
    F: PortalAttachmentFiles + ?Sized,
>(
    repository: &R,
    files: &F,
    actor: &PortalAttachmentActor,
    link_id: &str,
    now: i64,
    next_identifier: &str,
) -> Result<PortalSharedPreview, BusinessError> {
    let row = repository
        .preview_row(actor, link_id, now)
        .await?
        .ok_or_else(shared_file_not_found)?;
    let bytes = files
        .get(&row.preview_object_key)
        .await?
        .ok_or_else(preview_unavailable)?;
    repository
        .record_access(&PortalAttachmentAccessEvent {
            id: format!("portal-attachment-access-{next_identifier}"),
            company_id: row.company_id.clone(),
            attachment_id: row.attachment_id.clone(),
            link_id: row.link_id.clone(),
            user_id: actor.user_id.clone(),
            now,
        })
        .await?;
    Ok(PortalSharedPreview {
        bytes,
        media_type: row.preview_media_type,
    })
}

/// Resolve the work actor for one binding id; absent binding is the
/// retired 404 area error and the Files command is never reached.
async fn resolve_work_actor<R: PortalAttachmentRepository + ?Sized>(
    repository: &R,
    actor: &PortalAttachmentActor,
    binding_id: &str,
    now: i64,
) -> Result<PortalAttachmentWorkActor, BusinessError> {
    let binding = portal_attachment_binding_scope(repository, actor, binding_id, now).await?;
    Ok(work_actor(actor, &binding))
}

/// Sets metadata for the binding named directly by `target_id` (the
/// retired metadata read never resolves a target row for sets).
pub async fn portal_attachment_sets_metadata<
    R: PortalAttachmentRepository + ?Sized,
    C: PortalAttachmentCommands + ?Sized,
>(
    repository: &R,
    commands: &C,
    actor: &PortalAttachmentActor,
    target_id: &str,
    expected_target_version: Option<i64>,
    now: i64,
) -> Result<serde_json::Value, BusinessError> {
    let work = resolve_work_actor(repository, actor, target_id, now).await?;
    commands
        .sets_metadata(&work, target_id, expected_target_version)
        .await
}

/// Link status via the link's owning binding (target row first, then the
/// binding scope; either absence is its retired 404 and no command runs).
pub async fn portal_attachment_link_status<
    R: PortalAttachmentRepository + ?Sized,
    C: PortalAttachmentCommands + ?Sized,
>(
    repository: &R,
    commands: &C,
    actor: &PortalAttachmentActor,
    link_id: &str,
    now: i64,
) -> Result<serde_json::Value, BusinessError> {
    let binding_id =
        portal_attachment_target(repository, PortalAttachmentTargetKind::Link, link_id).await?;
    let work = resolve_work_actor(repository, actor, &binding_id, now).await?;
    commands.link_status(&work, link_id).await
}

/// Create-set for the binding named directly by the body's target id.
pub async fn portal_attachment_create_set<
    R: PortalAttachmentRepository + ?Sized,
    C: PortalAttachmentCommands + ?Sized,
>(
    repository: &R,
    commands: &C,
    actor: &PortalAttachmentActor,
    body: &PortalCreateSetBody,
    key: &str,
    now: i64,
) -> Result<serde_json::Value, BusinessError> {
    let work = resolve_work_actor(repository, actor, &body.target_id, now).await?;
    commands.create_set(&work, body, key).await
}

/// Reserve-file via the set's owning binding.
pub async fn portal_attachment_reserve_file<
    R: PortalAttachmentRepository + ?Sized,
    C: PortalAttachmentCommands + ?Sized,
>(
    repository: &R,
    commands: &C,
    actor: &PortalAttachmentActor,
    set_id: &str,
    body: &PortalReserveFileBody,
    key: &str,
    now: i64,
) -> Result<serde_json::Value, BusinessError> {
    let binding_id =
        portal_attachment_target(repository, PortalAttachmentTargetKind::Set, set_id).await?;
    let work = resolve_work_actor(repository, actor, &binding_id, now).await?;
    commands.reserve_file(&work, set_id, body, key).await
}

/// Withdraw via the link's owning binding; the reason arrives already
/// trimmed and bounded by the router.
pub async fn portal_attachment_withdraw<
    R: PortalAttachmentRepository + ?Sized,
    C: PortalAttachmentCommands + ?Sized,
>(
    repository: &R,
    commands: &C,
    actor: &PortalAttachmentActor,
    link_id: &str,
    reason: &str,
    key: &str,
    now: i64,
) -> Result<serde_json::Value, BusinessError> {
    let binding_id =
        portal_attachment_target(repository, PortalAttachmentTargetKind::Link, link_id).await?;
    let work = resolve_work_actor(repository, actor, &binding_id, now).await?;
    commands.withdraw(&work, link_id, reason, key).await
}

/// Upload completion via the upload intent's owning binding. Reservation
/// facts (media type, declared size) are resolved inside the Files
/// command, exactly as the retired request re-read the intent there.
pub async fn portal_attachment_upload<
    R: PortalAttachmentRepository + ?Sized,
    C: PortalAttachmentCommands + ?Sized,
>(
    repository: &R,
    commands: &C,
    actor: &PortalAttachmentActor,
    upload_id: &str,
    content_type: Option<&str>,
    bytes: &[u8],
    now: i64,
) -> Result<serde_json::Value, BusinessError> {
    let binding_id =
        portal_attachment_target(repository, PortalAttachmentTargetKind::Upload, upload_id).await?;
    let work = resolve_work_actor(repository, actor, &binding_id, now).await?;
    commands.upload(&work, upload_id, content_type, bytes).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn actor() -> PortalAttachmentActor {
        PortalAttachmentActor {
            user_id: "customer".into(),
            email: "customer@example.test".into(),
        }
    }

    fn scope() -> PortalBindingScope {
        PortalBindingScope {
            id: "binding-1".into(),
            company_id: "company-1".into(),
            branch_id: None,
            department_id: Some("dept-1".into()),
            version: 2,
        }
    }

    #[derive(Default)]
    struct Repository {
        calls: Mutex<Vec<String>>,
        binding: Option<PortalBindingScope>,
        target: Option<String>,
        rows: Vec<PortalSharedFileRow>,
        preview: Option<PortalPreviewRow>,
        access_error: Option<BusinessError>,
        access_events: Mutex<Vec<PortalAttachmentAccessEvent>>,
    }

    impl Repository {
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl PortalAttachmentRepository for Repository {
        fn binding_scope<'a>(
            &'a self,
            _: &'a PortalAttachmentActor,
            id: &'a str,
            now: i64,
        ) -> PortalAttachmentsFuture<'a, Option<PortalBindingScope>> {
            Box::pin(async move {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("binding:{id}:{now}"));
                Ok(self.binding.clone())
            })
        }
        fn attachment_target<'a>(
            &'a self,
            kind: PortalAttachmentTargetKind,
            id: &'a str,
        ) -> PortalAttachmentsFuture<'a, Option<String>> {
            Box::pin(async move {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("target:{}:{id}", kind.as_str()));
                Ok(self.target.clone())
            })
        }
        fn shared_file_rows<'a>(
            &'a self,
            _: &'a PortalAttachmentActor,
            ids: &'a [String],
            now: i64,
        ) -> PortalAttachmentsFuture<'a, Vec<PortalSharedFileRow>> {
            Box::pin(async move {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("shared:{}:{now}", ids.join(",")));
                Ok(self.rows.clone())
            })
        }
        fn preview_row<'a>(
            &'a self,
            _: &'a PortalAttachmentActor,
            link_id: &'a str,
            now: i64,
        ) -> PortalAttachmentsFuture<'a, Option<PortalPreviewRow>> {
            Box::pin(async move {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("preview:{link_id}:{now}"));
                Ok(self.preview.clone())
            })
        }
        fn record_access<'a>(
            &'a self,
            event: &'a PortalAttachmentAccessEvent,
        ) -> PortalAttachmentsFuture<'a, ()> {
            Box::pin(async move {
                self.calls
                    .lock()
                    .unwrap()
                    .push(format!("access:{}", event.id));
                if let Some(error) = &self.access_error {
                    return Err(error.clone());
                }
                self.access_events.lock().unwrap().push(event.clone());
                Ok(())
            })
        }
    }

    #[derive(Default)]
    struct Files {
        calls: Mutex<Vec<String>>,
        object: Option<Vec<u8>>,
    }

    impl PortalAttachmentFiles for Files {
        fn get<'a>(&'a self, key: &'a str) -> PortalAttachmentsFuture<'a, Option<Vec<u8>>> {
            Box::pin(async move {
                self.calls.lock().unwrap().push(key.to_owned());
                Ok(self.object.clone())
            })
        }
    }

    fn preview_row() -> PortalPreviewRow {
        PortalPreviewRow {
            company_id: "company-1".into(),
            link_id: "link-1".into(),
            attachment_id: "attachment-1".into(),
            preview_object_key: "previews/link-1.webp".into(),
            preview_media_type: "image/webp".into(),
        }
    }

    #[tokio::test]
    async fn binding_scope_returns_the_row_or_the_retired_404() {
        let found = Repository {
            binding: Some(scope()),
            ..Default::default()
        };
        assert_eq!(
            portal_attachment_binding_scope(&found, &actor(), "binding-1", 100)
                .await
                .unwrap(),
            scope()
        );
        let missing = Repository::default();
        let error = portal_attachment_binding_scope(&missing, &actor(), "binding-1", 100)
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "CUSTOMER_PORTAL_ATTACHMENT_UNAVAILABLE");
        assert_eq!(error.message, "This customer file area is unavailable.");
    }

    #[tokio::test]
    async fn attachment_target_maps_each_kind_and_404s_when_absent() {
        assert_eq!(PortalAttachmentTargetKind::Set.as_str(), "set");
        assert_eq!(PortalAttachmentTargetKind::Link.as_str(), "link");
        assert_eq!(PortalAttachmentTargetKind::Upload.as_str(), "upload");
        let found = Repository {
            target: Some("binding-1".into()),
            ..Default::default()
        };
        assert_eq!(
            portal_attachment_target(&found, PortalAttachmentTargetKind::Upload, "up-1")
                .await
                .unwrap(),
            "binding-1"
        );
        assert_eq!(found.calls(), vec!["target:upload:up-1"]);
        let missing = Repository::default();
        let error = portal_attachment_target(&missing, PortalAttachmentTargetKind::Link, "link-1")
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "CUSTOMER_PORTAL_ATTACHMENT_UNAVAILABLE");
        assert_eq!(error.message, "This customer file is unavailable.");
    }

    #[tokio::test]
    async fn shared_files_with_no_ids_queries_nothing() {
        let repository = Repository::default();
        let grouped = portal_attachment_shared_files(&repository, &actor(), &[], 100)
            .await
            .unwrap();
        assert!(grouped.is_empty());
        assert!(repository.calls().is_empty());
    }

    #[tokio::test]
    async fn shared_files_groups_rows_by_binding_in_row_order() {
        let repository = Repository {
            rows: vec![
                PortalSharedFileRow {
                    binding_id: "b-1".into(),
                    link_id: "link-1".into(),
                    label: "First".into(),
                },
                PortalSharedFileRow {
                    binding_id: "b-2".into(),
                    link_id: "link-2".into(),
                    label: "Second".into(),
                },
                PortalSharedFileRow {
                    binding_id: "b-1".into(),
                    link_id: "link-3".into(),
                    label: "Third".into(),
                },
            ],
            ..Default::default()
        };
        let grouped = portal_attachment_shared_files(
            &repository,
            &actor(),
            &["b-1".to_owned(), "b-2".to_owned()],
            100,
        )
        .await
        .unwrap();
        assert_eq!(repository.calls(), vec!["shared:b-1,b-2:100"]);
        assert_eq!(
            grouped["b-1"],
            vec![
                CustomerSharedFile {
                    link_id: "link-1".into(),
                    label: "First".into(),
                    preview_available: true,
                },
                CustomerSharedFile {
                    link_id: "link-3".into(),
                    label: "Third".into(),
                    preview_available: true,
                },
            ]
        );
        assert_eq!(grouped["b-2"].len(), 1);
        assert!(grouped["b-2"][0].preview_available);
    }

    #[tokio::test]
    async fn inaccessible_preview_never_reads_a_file_or_records_access() {
        let repository = Repository::default();
        let files = Files {
            object: Some(b"bytes".to_vec()),
            ..Default::default()
        };
        let error =
            portal_attachment_shared_preview(&repository, &files, &actor(), "link-1", 100, "id-1")
                .await
                .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "CUSTOMER_SHARED_FILE_NOT_FOUND");
        assert!(files.calls.lock().unwrap().is_empty());
        assert!(repository.access_events.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn missing_preview_bytes_fail_503_without_recording_access() {
        let repository = Repository {
            preview: Some(preview_row()),
            ..Default::default()
        };
        let files = Files::default();
        let error =
            portal_attachment_shared_preview(&repository, &files, &actor(), "link-1", 100, "id-1")
                .await
                .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "FILE_UNAVAILABLE");
        assert_eq!(*files.calls.lock().unwrap(), vec!["previews/link-1.webp"]);
        assert!(repository.access_events.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn preview_records_access_only_after_bytes_exist_then_returns_them() {
        let repository = Repository {
            preview: Some(preview_row()),
            ..Default::default()
        };
        let files = Files {
            object: Some(b"preview-bytes".to_vec()),
            ..Default::default()
        };
        let preview =
            portal_attachment_shared_preview(&repository, &files, &actor(), "link-1", 100, "id-9")
                .await
                .unwrap();
        assert_eq!(preview.bytes, b"preview-bytes");
        assert_eq!(preview.media_type, "image/webp");
        assert_eq!(
            *repository.access_events.lock().unwrap(),
            vec![PortalAttachmentAccessEvent {
                id: "portal-attachment-access-id-9".into(),
                company_id: "company-1".into(),
                attachment_id: "attachment-1".into(),
                link_id: "link-1".into(),
                user_id: "customer".into(),
                now: 100,
            }]
        );
    }

    #[tokio::test]
    async fn access_failure_replaces_the_preview_reply() {
        let repository = Repository {
            preview: Some(preview_row()),
            access_error: Some(BusinessError::new(
                FailureKind::Conflict,
                "CUSTOMER_PORTAL_ATTACHMENT_CHANGED",
                "The original customer document or file authority changed.",
            )),
            ..Default::default()
        };
        let files = Files {
            object: Some(b"preview-bytes".to_vec()),
            ..Default::default()
        };
        let error =
            portal_attachment_shared_preview(&repository, &files, &actor(), "link-1", 100, "id-1")
                .await
                .unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "CUSTOMER_PORTAL_ATTACHMENT_CHANGED");
        assert!(repository.access_events.lock().unwrap().is_empty());
    }

    #[derive(Default)]
    struct Commands {
        calls: Mutex<Vec<String>>,
        works: Mutex<Vec<PortalAttachmentWorkActor>>,
        error: Option<BusinessError>,
    }

    impl Commands {
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
        fn record(
            &self,
            work: &PortalAttachmentWorkActor,
            call: String,
        ) -> Result<serde_json::Value, BusinessError> {
            self.calls.lock().unwrap().push(call);
            self.works.lock().unwrap().push(work.clone());
            if let Some(error) = &self.error {
                return Err(error.clone());
            }
            Ok(serde_json::json!({"ok": true}))
        }
    }

    impl PortalAttachmentCommands for Commands {
        fn sets_metadata<'a>(
            &'a self,
            work: &'a PortalAttachmentWorkActor,
            target_id: &'a str,
            expected: Option<i64>,
        ) -> PortalAttachmentsFuture<'a, serde_json::Value> {
            Box::pin(async move {
                self.record(work, format!("sets:{target_id}:{}", expected.unwrap_or(-1)))
            })
        }
        fn link_status<'a>(
            &'a self,
            work: &'a PortalAttachmentWorkActor,
            link_id: &'a str,
        ) -> PortalAttachmentsFuture<'a, serde_json::Value> {
            Box::pin(async move { self.record(work, format!("status:{link_id}")) })
        }
        fn create_set<'a>(
            &'a self,
            work: &'a PortalAttachmentWorkActor,
            body: &'a PortalCreateSetBody,
            key: &'a str,
        ) -> PortalAttachmentsFuture<'a, serde_json::Value> {
            Box::pin(async move { self.record(work, format!("create:{}:{key}", body.target_id)) })
        }
        fn reserve_file<'a>(
            &'a self,
            work: &'a PortalAttachmentWorkActor,
            set_id: &'a str,
            body: &'a PortalReserveFileBody,
            key: &'a str,
        ) -> PortalAttachmentsFuture<'a, serde_json::Value> {
            Box::pin(async move {
                self.record(work, format!("reserve:{set_id}:{}:{key}", body.filename))
            })
        }
        fn withdraw<'a>(
            &'a self,
            work: &'a PortalAttachmentWorkActor,
            link_id: &'a str,
            reason: &'a str,
            key: &'a str,
        ) -> PortalAttachmentsFuture<'a, serde_json::Value> {
            Box::pin(async move { self.record(work, format!("withdraw:{link_id}:{reason}:{key}")) })
        }
        fn upload<'a>(
            &'a self,
            work: &'a PortalAttachmentWorkActor,
            upload_id: &'a str,
            content_type: Option<&'a str>,
            bytes: &'a [u8],
        ) -> PortalAttachmentsFuture<'a, serde_json::Value> {
            Box::pin(async move {
                self.record(
                    work,
                    format!(
                        "upload:{upload_id}:{}:{}",
                        content_type.unwrap_or_default(),
                        String::from_utf8_lossy(bytes)
                    ),
                )
            })
        }
    }

    fn create_body() -> PortalCreateSetBody {
        PortalCreateSetBody {
            target_type: "customer_access_binding".into(),
            target_id: "binding-1".into(),
            component_kind: "action".into(),
            component_ref: None,
            purpose_key: "customer_support_evidence".into(),
            expected_target_version: 2,
        }
    }

    fn reserve_body() -> PortalReserveFileBody {
        PortalReserveFileBody {
            filename: "a.txt".into(),
            media_type: "text/plain".into(),
            bytes: 4,
            caption: None,
        }
    }

    #[tokio::test]
    async fn commands_resolve_binding_then_delegate_with_the_work_actor() {
        let repository = Repository {
            binding: Some(scope()),
            target: Some("binding-1".into()),
            ..Default::default()
        };
        let commands = Commands::default();
        let upper = PortalAttachmentActor {
            user_id: "customer".into(),
            email: "Customer@Example.Test".into(),
        };
        assert_eq!(
            portal_attachment_sets_metadata(
                &repository,
                &commands,
                &upper,
                "binding-1",
                Some(2),
                100
            )
            .await
            .unwrap(),
            serde_json::json!({"ok": true})
        );
        portal_attachment_link_status(&repository, &commands, &upper, "link-1", 100)
            .await
            .unwrap();
        portal_attachment_create_set(
            &repository,
            &commands,
            &upper,
            &create_body(),
            "cmd-0001",
            100,
        )
        .await
        .unwrap();
        portal_attachment_reserve_file(
            &repository,
            &commands,
            &upper,
            "set-1",
            &reserve_body(),
            "cmd-0002",
            100,
        )
        .await
        .unwrap();
        portal_attachment_withdraw(
            &repository,
            &commands,
            &upper,
            "link-1",
            "duplicate",
            "cmd-0003",
            100,
        )
        .await
        .unwrap();
        portal_attachment_upload(
            &repository,
            &commands,
            &upper,
            "up-1",
            Some("text/plain"),
            b"data",
            100,
        )
        .await
        .unwrap();
        assert_eq!(
            commands.calls(),
            vec![
                "sets:binding-1:2",
                "status:link-1",
                "create:binding-1:cmd-0001",
                "reserve:set-1:a.txt:cmd-0002",
                "withdraw:link-1:duplicate:cmd-0003",
                "upload:up-1:text/plain:data",
            ]
        );
        let works = commands.works.lock().unwrap().clone();
        assert_eq!(works.len(), 6);
        for work in &works {
            assert_eq!(work.user_id, "customer");
            assert_eq!(work.email, "customer@example.test");
            assert_eq!(work.company_id, "company-1");
            assert_eq!(work.binding_id, "binding-1");
            assert_eq!(work.assignment_id, "customer-portal:binding-1");
            assert_eq!(work.role, "external_customer");
        }
        // Sets/create never resolve a target row; the other four do.
        assert_eq!(
            repository.calls(),
            vec![
                "binding:binding-1:100",
                "target:link:link-1",
                "binding:binding-1:100",
                "binding:binding-1:100",
                "target:set:set-1",
                "binding:binding-1:100",
                "target:link:link-1",
                "binding:binding-1:100",
                "target:upload:up-1",
                "binding:binding-1:100",
            ]
        );
    }

    #[tokio::test]
    async fn missing_target_or_binding_never_reaches_the_commands() {
        let commands = Commands::default();
        let no_target = Repository {
            binding: Some(scope()),
            ..Default::default()
        };
        let error = portal_attachment_link_status(&no_target, &commands, &actor(), "link-9", 100)
            .await
            .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_PORTAL_ATTACHMENT_UNAVAILABLE");
        assert_eq!(error.message, "This customer file is unavailable.");
        assert!(commands.calls().is_empty());

        let no_binding = Repository {
            target: Some("binding-1".into()),
            ..Default::default()
        };
        let error =
            portal_attachment_upload(&no_binding, &commands, &actor(), "up-9", None, b"x", 100)
                .await
                .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_PORTAL_ATTACHMENT_UNAVAILABLE");
        assert_eq!(error.message, "This customer file area is unavailable.");
        assert!(commands.calls().is_empty());

        let error = portal_attachment_create_set(
            &no_binding,
            &commands,
            &actor(),
            &create_body(),
            "cmd-0001",
            100,
        )
        .await
        .unwrap_err();
        assert_eq!(error.message, "This customer file area is unavailable.");
        assert!(commands.calls().is_empty());
    }

    #[tokio::test]
    async fn command_errors_propagate_from_the_files_port() {
        let repository = Repository {
            binding: Some(scope()),
            target: Some("binding-1".into()),
            ..Default::default()
        };
        let commands = Commands {
            error: Some(BusinessError::new(
                FailureKind::InvalidInput,
                "UPLOAD_SIZE",
                "The uploaded bytes must exactly match the reserved size.",
            )),
            ..Default::default()
        };
        let error = portal_attachment_upload(
            &repository,
            &commands,
            &actor(),
            "up-1",
            Some("text/plain"),
            b"data",
            100,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "UPLOAD_SIZE");
        assert_eq!(commands.calls(), vec!["upload:up-1:text/plain:data"]);
    }

    #[tokio::test]
    async fn unavailable_commands_fail_closed_with_the_backend_code() {
        let work = PortalAttachmentWorkActor {
            user_id: "customer".into(),
            email: "customer@example.test".into(),
            company_id: "company-1".into(),
            binding_id: "binding-1".into(),
            assignment_id: "customer-portal:binding-1".into(),
            role: "external_customer".into(),
        };
        let commands = UnavailablePortalAttachmentCommands;
        for error in [
            commands
                .sets_metadata(&work, "binding-1", None)
                .await
                .unwrap_err(),
            commands.link_status(&work, "link-1").await.unwrap_err(),
            commands
                .create_set(&work, &create_body(), "cmd-0001")
                .await
                .unwrap_err(),
            commands
                .reserve_file(&work, "set-1", &reserve_body(), "cmd-0001")
                .await
                .unwrap_err(),
            commands
                .withdraw(&work, "link-1", "duplicate", "cmd-0001")
                .await
                .unwrap_err(),
            commands
                .upload(&work, "up-1", None, b"data")
                .await
                .unwrap_err(),
        ] {
            assert_eq!(error.kind, FailureKind::Unavailable);
            assert_eq!(
                error.code,
                CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE_CODE
            );
        }
    }
}
