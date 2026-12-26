//! Owner-local router backend for `customer_portal_attachments_http_router`.
//!
//! Binding map for the lead (composition mounts one target per Holding):
//! - `session`: [`PgCustomerPortalAttachmentsBackend::new_with_header_session`]
//!   binds the owner-local [`HeaderPortalAttachmentSessionPort`], which
//!   resolves the verified [`PortalAttachmentActor`] from the gateway-set
//!   `x-erpx-context-user` / `x-erpx-context-email` /
//!   `x-erpx-context-holding` headers for the exact registered
//!   Host/Holding target (mirroring the Planning package-obligations
//!   header-session precedent). Missing, duplicated, malformed or
//!   foreign context fails closed with `CUSTOMER_PORTAL_SESSION_INVALID`
//!   (401), exactly like [`FailClosedPortalAttachmentSessionPort`], which
//!   stays the default for unbound targets and resolves nobody.
//! - `repository`: `PgPortalAttachmentRepository::from_database_pool` over
//!   that Holding's database pool. Wrap it with the portal purchase
//!   entitlement (`history`) before exposing rows, as the retired TS did.
//! - `files`: `ObjectReaderPortalAttachmentFiles` over the Holding
//!   FileStore read, or [`UnavailablePortalAttachmentFiles`] until bound.
//! - `commands`: the Files owner's [`PortalAttachmentCommands`] port
//!   (see `with_commands`). Trait-only: this crate holds no command SQL
//!   plans, so the real implementation stays with Files and composition
//!   binds it per Holding. Without it the command routes verify the
//!   session, then fail closed with
//!   `CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE` (503).
//!
//! `shared_preview` and the preview-only `evidence_content` run the
//! application shared-preview use case (preview row, then bytes, then the
//! access event). The set/link/upload command routes run the application
//! command use cases (target row, then binding scope, then the Files
//! command with the synthetic work actor) and forward the Files DTO.
//!
//! Missing-SQL census for the Files implementation this port awaits (no
//! statement below exists in this crate; the Pg adapter here carries only
//! binding-scope, 3 target reads, shared rows, preview row, access insert):
//! - `sets_metadata`: list sets for target/purpose/component + version guard.
//! - `link_status`: link/attachment state read under the work actor company.
//! - `create_set`: insert `attachment_sets` + idempotency receipt, guarded
//!   by `expectedTargetVersion` on the binding version.
//! - `reserve_file`: insert draft `attachments` + `upload_intents` + draft
//!   link + idempotency receipt under the set; reply carries `uploadIntentId`.
//! - `withdraw`: mark `attachment_links` withdrawn with trimmed reason/audit.
//! - `upload`: reservation read (declared bytes + media type by upload id,
//!   user, company), exact media-type/size checks, object put, completion.
use crate::adapters::portal_attachments_http::{
    CustomerPortalAttachmentsBackend, CustomerPortalAttachmentsFuture, PortalAttachmentContent,
};
use crate::application::portal_attachments::{
    PortalAttachmentActor, PortalAttachmentCommands, PortalAttachmentFiles,
    PortalAttachmentRepository, portal_attachment_create_set, portal_attachment_link_status,
    portal_attachment_reserve_file, portal_attachment_sets_metadata,
    portal_attachment_shared_preview, portal_attachment_upload, portal_attachment_withdraw,
};
use crate::domain::portal::session_invalid;
use crate::domain::portal_attachments::{PortalCreateSetBody, PortalReserveFileBody};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, HeaderName};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Stable error code for routes whose Files command port is not yet bound.
pub const CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE_CODE: &str =
    crate::application::portal_attachments::CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE_CODE;

fn backend_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE_CODE,
        "The customer file backend is unavailable.",
    )
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis().min(i64::MAX as u128) as i64)
        .unwrap_or(0)
}

/// Session port: composition verifies the external customer session from
/// the request headers for the exact registered Host/Holding target and
/// returns the verified actor. It must never accept caller-supplied
/// identity fields.
pub trait PortalAttachmentSessionPort: Send + Sync {
    fn actor<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> CustomerPortalAttachmentsFuture<'a, PortalAttachmentActor>;
}

/// Fail-closed session port used until composition binds session
/// verification: resolves nobody (`CUSTOMER_PORTAL_SESSION_INVALID`).
#[derive(Clone, Copy, Debug, Default)]
pub struct FailClosedPortalAttachmentSessionPort;

impl PortalAttachmentSessionPort for FailClosedPortalAttachmentSessionPort {
    fn actor<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        _headers: &'a HeaderMap,
    ) -> CustomerPortalAttachmentsFuture<'a, PortalAttachmentActor> {
        Box::pin(async move { Err(session_invalid()) })
    }
}

const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_EMAIL: HeaderName = HeaderName::from_static("x-erpx-context-email");
const CONTEXT_HOLDING: HeaderName = HeaderName::from_static("x-erpx-context-holding");

/// The one value of a header, or `None` when it is absent, duplicated or
/// not visible text, so callers fail closed on every drift shape.
fn unique_header(headers: &HeaderMap, name: HeaderName) -> Option<&str> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return None;
    }
    first.to_str().ok()
}

fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.chars().count() <= 253
        && !host
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '/' | '@'))
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn valid_email_header(email: &str) -> bool {
    if email.is_empty() || email.chars().count() > 320 || email.chars().any(char::is_control) {
        return false;
    }
    let mut parts = email.split('@');
    let local = parts.next().unwrap_or_default();
    let domain = parts.next().unwrap_or_default();
    !local.is_empty()
        && !domain.is_empty()
        && parts.next().is_none()
        && domain.contains('.')
        && !local
            .chars()
            .chain(domain.chars())
            .any(|c| c.is_whitespace())
}

/// The verified actor from the gateway-set context headers for the exact
/// registered Host/Holding target. Any missing, duplicated, empty,
/// overlong, malformed or foreign value is the same fail-closed
/// `CUSTOMER_PORTAL_SESSION_INVALID` (401) the unbound port answers.
pub(crate) fn actor_from_headers(
    host: &str,
    holding_slug: &str,
    headers: &HeaderMap,
) -> Result<PortalAttachmentActor, BusinessError> {
    if !valid_host(host) || !valid_slug(holding_slug) {
        return Err(session_invalid());
    }
    let user_id = unique_header(headers, CONTEXT_USER)
        .filter(|value| {
            !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
        })
        .ok_or_else(session_invalid)?
        .to_owned();
    let email = unique_header(headers, CONTEXT_EMAIL)
        .filter(|value| valid_email_header(value))
        .ok_or_else(session_invalid)?
        .to_lowercase();
    unique_header(headers, CONTEXT_HOLDING)
        .filter(|value| *value == holding_slug)
        .ok_or_else(session_invalid)?;
    Ok(PortalAttachmentActor { user_id, email })
}

/// Owner-local session port backed by the forwarded context headers the
/// composition gateway sets from the authenticated customer session,
/// mirroring the Planning package-obligations header-session precedent.
/// Exactly one bounded user, one verified-shaped email and the exact
/// registered Holding slug are required; nothing else mints an actor.
#[derive(Clone, Copy, Debug, Default)]
pub struct HeaderPortalAttachmentSessionPort;

impl PortalAttachmentSessionPort for HeaderPortalAttachmentSessionPort {
    fn actor<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> CustomerPortalAttachmentsFuture<'a, PortalAttachmentActor> {
        Box::pin(async move { actor_from_headers(host, holding_slug, headers) })
    }
}

/// Owner-local [`CustomerPortalAttachmentsBackend`] bound to the
/// repository, file store and session port composition supplies.
/// Construction opens no connection and verifies no session.
pub struct PgCustomerPortalAttachmentsBackend {
    repository: Option<Arc<dyn PortalAttachmentRepository>>,
    files: Option<Arc<dyn PortalAttachmentFiles>>,
    commands: Option<Arc<dyn PortalAttachmentCommands>>,
    session: Arc<dyn PortalAttachmentSessionPort>,
    clock: Arc<dyn Fn() -> i64 + Send + Sync>,
    sequence: AtomicU64,
}

impl PgCustomerPortalAttachmentsBackend {
    pub fn new<R, F>(
        repository: Arc<R>,
        files: Arc<F>,
        session: Arc<dyn PortalAttachmentSessionPort>,
    ) -> Self
    where
        R: PortalAttachmentRepository + 'static,
        F: PortalAttachmentFiles + 'static,
    {
        Self {
            repository: Some(repository),
            files: Some(files),
            commands: None,
            session,
            clock: Arc::new(now_millis),
            sequence: AtomicU64::new(0),
        }
    }

    /// Production wiring with the owner-local forwarded-header session
    /// resolver: the gateway-set context user/email/holding headers,
    /// checked against the exact registered Host/Holding target on
    /// every request. One line for composition:
    /// `PgCustomerPortalAttachmentsBackend::new_with_header_session(repository, files)`.
    pub fn new_with_header_session<R, F>(repository: Arc<R>, files: Arc<F>) -> Self
    where
        R: PortalAttachmentRepository + 'static,
        F: PortalAttachmentFiles + 'static,
    {
        Self::new(
            repository,
            files,
            Arc::new(HeaderPortalAttachmentSessionPort),
        )
    }

    /// Bind the Files owner's command port: the set/link/upload routes
    /// resolve the binding through the repository, then delegate to this
    /// port and forward its DTO. Without it they fail closed (503) after
    /// session verification, exactly as before this port existed.
    pub fn with_commands<C>(mut self, commands: Arc<C>) -> Self
    where
        C: PortalAttachmentCommands + 'static,
    {
        self.commands = Some(commands);
        self
    }

    /// Fail-closed backend: the default session resolves nobody, so every
    /// route answers 401 before any repository or file-store touch.
    pub fn fail_closed() -> Self {
        Self {
            repository: None,
            files: None,
            commands: None,
            session: Arc::new(FailClosedPortalAttachmentSessionPort),
            clock: Arc::new(now_millis),
            sequence: AtomicU64::new(0),
        }
    }

    fn next_identifier(&self, now: i64) -> String {
        format!("{now}-{}", self.sequence.fetch_add(1, Ordering::Relaxed))
    }

    async fn verified_actor(
        &self,
        host: &str,
        holding_slug: &str,
        headers: &HeaderMap,
    ) -> Result<PortalAttachmentActor, BusinessError> {
        let actor = self.session.actor(host, holding_slug, headers).await?;
        if actor.user_id.is_empty()
            || actor.user_id.chars().count() > 200
            || actor.user_id.chars().any(char::is_control)
            || actor.email.is_empty()
            || actor.email.chars().count() > 320
            || actor.email.chars().any(char::is_control)
        {
            return Err(session_invalid());
        }
        Ok(actor)
    }

    async fn preview(
        &self,
        host: &str,
        holding_slug: &str,
        headers: &HeaderMap,
        link_id: &str,
    ) -> Result<PortalAttachmentContent, BusinessError> {
        let actor = self.verified_actor(host, holding_slug, headers).await?;
        let (Some(repository), Some(files)) = (&self.repository, &self.files) else {
            return Err(backend_unavailable());
        };
        let now = (self.clock)();
        if now <= 0 {
            return Err(backend_unavailable());
        }
        let identifier = self.next_identifier(now);
        let preview = portal_attachment_shared_preview(
            repository.as_ref(),
            files.as_ref(),
            &actor,
            link_id,
            now,
            &identifier,
        )
        .await?;
        Ok(PortalAttachmentContent {
            bytes: preview.bytes,
            media_type: preview.media_type,
        })
    }

    /// Command context: verified actor, repository and bound Files port.
    /// Session first (401), then the 503 fail-closed branch when either
    /// the repository or the command port is unbound; nothing is
    /// resolved or written in that branch.
    async fn command_context(
        &self,
        host: &str,
        holding_slug: &str,
        headers: &HeaderMap,
    ) -> Result<
        (
            PortalAttachmentActor,
            Arc<dyn PortalAttachmentRepository>,
            Arc<dyn PortalAttachmentCommands>,
            i64,
        ),
        BusinessError,
    > {
        let actor = self.verified_actor(host, holding_slug, headers).await?;
        let (Some(repository), Some(commands)) = (&self.repository, &self.commands) else {
            return Err(backend_unavailable());
        };
        let now = (self.clock)();
        if now <= 0 {
            return Err(backend_unavailable());
        }
        Ok((actor, repository.clone(), commands.clone(), now))
    }
}

impl CustomerPortalAttachmentsBackend for PgCustomerPortalAttachmentsBackend {
    fn shared_preview<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        link_id: &'a str,
    ) -> CustomerPortalAttachmentsFuture<'a, PortalAttachmentContent> {
        Box::pin(async move { self.preview(host, holding_slug, headers, link_id).await })
    }

    fn evidence_content<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        link_id: &'a str,
    ) -> CustomerPortalAttachmentsFuture<'a, PortalAttachmentContent> {
        // The router enforces the preview-only variant; the content itself
        // is the same sanitized preview read as the shared route.
        Box::pin(async move { self.preview(host, holding_slug, headers, link_id).await })
    }

    fn sets_metadata<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        target_id: &'a str,
        expected_target_version: Option<i64>,
    ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let (actor, repository, commands, now) =
                self.command_context(host, holding_slug, headers).await?;
            portal_attachment_sets_metadata(
                repository.as_ref(),
                commands.as_ref(),
                &actor,
                target_id,
                expected_target_version,
                now,
            )
            .await
        })
    }

    fn link_status<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        link_id: &'a str,
    ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let (actor, repository, commands, now) =
                self.command_context(host, holding_slug, headers).await?;
            portal_attachment_link_status(
                repository.as_ref(),
                commands.as_ref(),
                &actor,
                link_id,
                now,
            )
            .await
        })
    }

    fn create_set<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        body: &'a PortalCreateSetBody,
        key: &'a str,
    ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let (actor, repository, commands, now) =
                self.command_context(host, holding_slug, headers).await?;
            portal_attachment_create_set(
                repository.as_ref(),
                commands.as_ref(),
                &actor,
                body,
                key,
                now,
            )
            .await
        })
    }

    fn reserve_file<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        set_id: &'a str,
        body: &'a PortalReserveFileBody,
        key: &'a str,
    ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let (actor, repository, commands, now) =
                self.command_context(host, holding_slug, headers).await?;
            portal_attachment_reserve_file(
                repository.as_ref(),
                commands.as_ref(),
                &actor,
                set_id,
                body,
                key,
                now,
            )
            .await
        })
    }

    fn withdraw<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        link_id: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let (actor, repository, commands, now) =
                self.command_context(host, holding_slug, headers).await?;
            portal_attachment_withdraw(
                repository.as_ref(),
                commands.as_ref(),
                &actor,
                link_id,
                reason,
                key,
                now,
            )
            .await
        })
    }

    fn upload<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        upload_id: &'a str,
        content_type: Option<&'a str>,
        bytes: &'a [u8],
    ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let (actor, repository, commands, now) =
                self.command_context(host, holding_slug, headers).await?;
            portal_attachment_upload(
                repository.as_ref(),
                commands.as_ref(),
                &actor,
                upload_id,
                content_type,
                bytes,
                now,
            )
            .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::portal_attachments::{
        PortalAttachmentAccessEvent, PortalAttachmentCommands, PortalAttachmentTargetKind,
        PortalAttachmentWorkActor, PortalAttachmentsFuture, PortalBindingScope, PortalPreviewRow,
        PortalSharedFileRow,
    };
    use crate::domain::portal_attachments::PortalWithdrawBody;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.test";
    const SLUG: &str = "acme";

    fn actor() -> PortalAttachmentActor {
        PortalAttachmentActor {
            user_id: "customer".into(),
            email: "customer@example.test".into(),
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

    #[derive(Default)]
    struct FakeRepository {
        calls: Mutex<Vec<String>>,
        preview: Option<PortalPreviewRow>,
        binding: Option<PortalBindingScope>,
        target: Option<String>,
        access_error: Option<BusinessError>,
        access_events: Mutex<Vec<PortalAttachmentAccessEvent>>,
    }

    impl FakeRepository {
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl PortalAttachmentRepository for FakeRepository {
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
            _: &'a [String],
            _: i64,
        ) -> PortalAttachmentsFuture<'a, Vec<PortalSharedFileRow>> {
            Box::pin(async move { Ok(Vec::new()) })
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
                if let Some(error) = &self.access_error {
                    return Err(error.clone());
                }
                self.access_events.lock().unwrap().push(event.clone());
                Ok(())
            })
        }
    }

    #[derive(Default)]
    struct FakeFiles {
        calls: Mutex<Vec<String>>,
        object: Option<Vec<u8>>,
        error: Option<BusinessError>,
    }

    impl PortalAttachmentFiles for FakeFiles {
        fn get<'a>(&'a self, key: &'a str) -> PortalAttachmentsFuture<'a, Option<Vec<u8>>> {
            Box::pin(async move {
                self.calls.lock().unwrap().push(key.to_owned());
                if let Some(error) = &self.error {
                    return Err(error.clone());
                }
                Ok(self.object.clone())
            })
        }
    }

    struct FakeSession {
        result: Result<PortalAttachmentActor, BusinessError>,
    }

    impl PortalAttachmentSessionPort for FakeSession {
        fn actor<'a>(
            &'a self,
            host: &'a str,
            holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> CustomerPortalAttachmentsFuture<'a, PortalAttachmentActor> {
            Box::pin(async move {
                assert_eq!(host, HOST);
                assert_eq!(holding_slug, SLUG);
                match &self.result {
                    Ok(actor) => Ok(actor.clone()),
                    Err(error) => Err(error.clone()),
                }
            })
        }
    }

    fn backend(
        repository: Arc<FakeRepository>,
        files: Arc<FakeFiles>,
        session: Arc<dyn PortalAttachmentSessionPort>,
    ) -> PgCustomerPortalAttachmentsBackend {
        let mut backend = PgCustomerPortalAttachmentsBackend::new(repository, files, session);
        backend.clock = Arc::new(|| 100);
        backend
    }

    fn bound_backend(
        repository: Arc<FakeRepository>,
        files: Arc<FakeFiles>,
    ) -> PgCustomerPortalAttachmentsBackend {
        backend(
            repository,
            files,
            Arc::new(FakeSession {
                result: Ok(actor()),
            }),
        )
    }

    #[tokio::test]
    async fn fail_closed_session_rejects_preview_and_commands() {
        let backend = PgCustomerPortalAttachmentsBackend::fail_closed();
        let headers = HeaderMap::new();
        let preview = backend
            .shared_preview(HOST, SLUG, &headers, "link-1")
            .await
            .unwrap_err();
        assert_eq!(preview.kind, FailureKind::Unauthenticated);
        assert_eq!(preview.code, "CUSTOMER_PORTAL_SESSION_INVALID");
        let sets = backend
            .sets_metadata(HOST, SLUG, &headers, "b-1", Some(2))
            .await
            .unwrap_err();
        assert_eq!(sets.code, "CUSTOMER_PORTAL_SESSION_INVALID");
        let standalone = FailClosedPortalAttachmentSessionPort;
        let error = standalone.actor(HOST, SLUG, &headers).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
    }

    fn header_map(pairs: &[(&'static str, &str)]) -> HeaderMap {
        use erpx_platform_runtime_server::public::http_support::HeaderValue;
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(
                HeaderName::from_static(name),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        map
    }

    fn good_headers() -> HeaderMap {
        header_map(&[
            ("x-erpx-context-user", "customer"),
            ("x-erpx-context-email", "Customer@Example.Test"),
            ("x-erpx-context-holding", SLUG),
        ])
    }

    #[tokio::test]
    async fn header_session_resolves_the_forwarded_actor_for_the_exact_target() {
        let resolved = HeaderPortalAttachmentSessionPort
            .actor(HOST, SLUG, &good_headers())
            .await
            .unwrap();
        assert_eq!(
            resolved,
            PortalAttachmentActor {
                user_id: "customer".into(),
                email: "customer@example.test".into(),
            }
        );
    }

    #[tokio::test]
    async fn header_session_rejects_missing_blank_duplicate_foreign_and_malformed_context() {
        use erpx_platform_runtime_server::public::http_support::HeaderValue;
        let port = HeaderPortalAttachmentSessionPort;
        let overlong_user = "u".repeat(201);
        let overlong_email = format!("{}@example.test", "e".repeat(320));
        let mut duplicate_user = good_headers();
        duplicate_user.append(CONTEXT_USER, HeaderValue::from_static("other"));
        let mut duplicate_email = good_headers();
        duplicate_email.append(
            CONTEXT_EMAIL,
            HeaderValue::from_static("other@example.test"),
        );
        let mut duplicate_holding = good_headers();
        duplicate_holding.append(CONTEXT_HOLDING, HeaderValue::from_static("foreign"));
        let bad_maps = [
            header_map(&[]),
            header_map(&[
                ("x-erpx-context-email", "customer@example.test"),
                ("x-erpx-context-holding", SLUG),
            ]),
            header_map(&[
                ("x-erpx-context-user", "customer"),
                ("x-erpx-context-holding", SLUG),
            ]),
            header_map(&[
                ("x-erpx-context-user", "customer"),
                ("x-erpx-context-email", "customer@example.test"),
            ]),
            header_map(&[
                ("x-erpx-context-user", ""),
                ("x-erpx-context-email", "customer@example.test"),
                ("x-erpx-context-holding", SLUG),
            ]),
            header_map(&[
                ("x-erpx-context-user", "customer"),
                ("x-erpx-context-email", ""),
                ("x-erpx-context-holding", SLUG),
            ]),
            header_map(&[
                ("x-erpx-context-user", "customer"),
                ("x-erpx-context-email", "customer@example.test"),
                ("x-erpx-context-holding", ""),
            ]),
            header_map(&[
                ("x-erpx-context-user", overlong_user.as_str()),
                ("x-erpx-context-email", "customer@example.test"),
                ("x-erpx-context-holding", SLUG),
            ]),
            header_map(&[
                ("x-erpx-context-user", "customer"),
                ("x-erpx-context-email", overlong_email.as_str()),
                ("x-erpx-context-holding", SLUG),
            ]),
            header_map(&[
                ("x-erpx-context-user", "customer"),
                ("x-erpx-context-email", "not-an-email"),
                ("x-erpx-context-holding", SLUG),
            ]),
            header_map(&[
                ("x-erpx-context-user", "customer"),
                ("x-erpx-context-email", "customer@example"),
                ("x-erpx-context-holding", SLUG),
            ]),
            header_map(&[
                ("x-erpx-context-user", "customer"),
                ("x-erpx-context-email", "customer@@example.test"),
                ("x-erpx-context-holding", SLUG),
            ]),
            header_map(&[
                ("x-erpx-context-user", "customer"),
                ("x-erpx-context-email", "customer@example.test"),
                ("x-erpx-context-holding", "foreign"),
            ]),
            duplicate_user,
            duplicate_email,
            duplicate_holding,
        ];
        for map in &bad_maps {
            let error = port.actor(HOST, SLUG, map).await.unwrap_err();
            assert_eq!(error.kind, FailureKind::Unauthenticated);
            assert_eq!(error.code, "CUSTOMER_PORTAL_SESSION_INVALID");
        }
        for (host, slug) in [
            ("", SLUG),
            (HOST, ""),
            (HOST, "Bad Slug"),
            (HOST, "foreign"),
        ] {
            // The last case: good headers name SLUG, not the foreign slug.
            let error = port.actor(host, slug, &good_headers()).await.unwrap_err();
            assert_eq!(
                error.code, "CUSTOMER_PORTAL_SESSION_INVALID",
                "{host} {slug}"
            );
        }
    }

    #[tokio::test]
    async fn header_session_backend_touches_the_repository_only_for_a_valid_actor() {
        let repository = Arc::new(FakeRepository {
            preview: Some(preview_row()),
            ..Default::default()
        });
        let files = Arc::new(FakeFiles {
            object: Some(b"preview-bytes".to_vec()),
            ..Default::default()
        });
        let mut backend = PgCustomerPortalAttachmentsBackend::new_with_header_session(
            repository.clone(),
            files.clone(),
        );
        backend.clock = Arc::new(|| 100);
        let missing = backend
            .shared_preview(HOST, SLUG, &HeaderMap::new(), "link-1")
            .await
            .unwrap_err();
        assert_eq!(missing.code, "CUSTOMER_PORTAL_SESSION_INVALID");
        assert!(repository.calls().is_empty());
        let foreign = header_map(&[
            ("x-erpx-context-user", "customer"),
            ("x-erpx-context-email", "customer@example.test"),
            ("x-erpx-context-holding", "foreign"),
        ]);
        let error = backend
            .shared_preview(HOST, SLUG, &foreign, "link-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_PORTAL_SESSION_INVALID");
        assert!(repository.calls().is_empty());
        assert!(files.calls.lock().unwrap().is_empty());
        let content = backend
            .shared_preview(HOST, SLUG, &good_headers(), "link-1")
            .await
            .unwrap();
        assert_eq!(content.bytes, b"preview-bytes");
        assert_eq!(repository.calls(), vec!["preview:link-1:100"]);
    }

    #[tokio::test]
    async fn shared_preview_returns_bytes_and_records_access_once() {
        let repository = Arc::new(FakeRepository {
            preview: Some(preview_row()),
            ..Default::default()
        });
        let files = Arc::new(FakeFiles {
            object: Some(b"preview-bytes".to_vec()),
            ..Default::default()
        });
        let backend = bound_backend(repository.clone(), files.clone());
        let headers = HeaderMap::new();
        let content = backend
            .shared_preview(HOST, SLUG, &headers, "link-1")
            .await
            .unwrap();
        assert_eq!(content.bytes, b"preview-bytes");
        assert_eq!(content.media_type, "image/webp");
        assert_eq!(repository.calls(), vec!["preview:link-1:100"]);
        assert_eq!(
            files.calls.lock().unwrap().clone(),
            vec!["previews/link-1.webp"]
        );
        let events = repository.access_events.lock().unwrap().clone();
        assert_eq!(events.len(), 1);
        assert!(events[0].id.starts_with("portal-attachment-access-100-"));
        assert_eq!(events[0].company_id, "company-1");
        assert_eq!(events[0].attachment_id, "attachment-1");
        assert_eq!(events[0].link_id, "link-1");
        assert_eq!(events[0].user_id, "customer");
        assert_eq!(events[0].now, 100);
    }

    #[tokio::test]
    async fn evidence_content_uses_the_same_sanitized_preview() {
        let repository = Arc::new(FakeRepository {
            preview: Some(preview_row()),
            ..Default::default()
        });
        let files = Arc::new(FakeFiles {
            object: Some(b"evidence-bytes".to_vec()),
            ..Default::default()
        });
        let backend = bound_backend(repository.clone(), files);
        let headers = HeaderMap::new();
        let content = backend
            .evidence_content(HOST, SLUG, &headers, "link-1")
            .await
            .unwrap();
        assert_eq!(content.bytes, b"evidence-bytes");
        assert_eq!(repository.access_events.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn missing_preview_never_reads_files_or_records_access() {
        let repository = Arc::new(FakeRepository::default());
        let files = Arc::new(FakeFiles {
            object: Some(b"preview-bytes".to_vec()),
            ..Default::default()
        });
        let backend = bound_backend(repository.clone(), files.clone());
        let headers = HeaderMap::new();
        let error = backend
            .shared_preview(HOST, SLUG, &headers, "link-1")
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "CUSTOMER_SHARED_FILE_NOT_FOUND");
        assert!(files.calls.lock().unwrap().is_empty());
        assert!(repository.access_events.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn missing_bytes_and_access_failure_never_return_content() {
        let headers = HeaderMap::new();
        let repository = Arc::new(FakeRepository {
            preview: Some(preview_row()),
            ..Default::default()
        });
        let files = Arc::new(FakeFiles::default());
        let backend = bound_backend(repository.clone(), files);
        let error = backend
            .shared_preview(HOST, SLUG, &headers, "link-1")
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "FILE_UNAVAILABLE");
        assert!(repository.access_events.lock().unwrap().is_empty());

        let failing = Arc::new(FakeRepository {
            preview: Some(preview_row()),
            access_error: Some(BusinessError::new(
                FailureKind::Unavailable,
                "CUSTOMER_PORTAL_ATTACHMENT_REPOSITORY_UNAVAILABLE",
                "The customer file area is temporarily unavailable.",
            )),
            ..Default::default()
        });
        let files = Arc::new(FakeFiles {
            object: Some(b"preview-bytes".to_vec()),
            ..Default::default()
        });
        let backend = bound_backend(failing, files);
        let error = backend
            .shared_preview(HOST, SLUG, &headers, "link-1")
            .await
            .unwrap_err();
        assert_eq!(
            error.code,
            "CUSTOMER_PORTAL_ATTACHMENT_REPOSITORY_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn empty_session_actor_and_session_errors_fail_before_the_repository() {
        let headers = HeaderMap::new();
        let repository = Arc::new(FakeRepository {
            preview: Some(preview_row()),
            ..Default::default()
        });
        let files = Arc::new(FakeFiles {
            object: Some(b"preview-bytes".to_vec()),
            ..Default::default()
        });
        let empty = backend(
            repository.clone(),
            files.clone(),
            Arc::new(FakeSession {
                result: Ok(PortalAttachmentActor {
                    user_id: String::new(),
                    email: "customer@example.test".into(),
                }),
            }),
        );
        let error = empty
            .shared_preview(HOST, SLUG, &headers, "link-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_PORTAL_SESSION_INVALID");
        assert!(repository.calls().is_empty());

        let rejected = backend(
            repository.clone(),
            files,
            Arc::new(FakeSession {
                result: Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "CUSTOMER_EMAIL_UNVERIFIED",
                    "Verify your account email before opening customer documents.",
                )),
            }),
        );
        let error = rejected
            .evidence_content(HOST, SLUG, &headers, "link-1")
            .await
            .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_EMAIL_UNVERIFIED");
        assert!(repository.calls().is_empty());
    }

    #[tokio::test]
    async fn command_routes_require_a_session_then_fail_closed_unavailable() {
        let repository = Arc::new(FakeRepository::default());
        let files = Arc::new(FakeFiles::default());
        let backend = bound_backend(repository, files);
        let headers = HeaderMap::new();
        let create_body = PortalCreateSetBody {
            target_type: "customer_access_binding".into(),
            target_id: "b-1".into(),
            component_kind: "action".into(),
            component_ref: None,
            purpose_key: "customer_support_evidence".into(),
            expected_target_version: 2,
        };
        let reserve_body = PortalReserveFileBody {
            filename: "a.txt".into(),
            media_type: "text/plain".into(),
            bytes: 4,
            caption: None,
        };
        let results = [
            backend
                .sets_metadata(HOST, SLUG, &headers, "b-1", Some(2))
                .await,
            backend.link_status(HOST, SLUG, &headers, "link-1").await,
            backend
                .create_set(HOST, SLUG, &headers, &create_body, "cmd-0001")
                .await,
            backend
                .reserve_file(HOST, SLUG, &headers, "set-1", &reserve_body, "cmd-0001")
                .await,
            backend
                .withdraw(HOST, SLUG, &headers, "link-1", "duplicate", "cmd-0001")
                .await,
            backend
                .upload(HOST, SLUG, &headers, "up-1", Some("text/plain"), b"data")
                .await,
        ];
        for result in results {
            let error = result.unwrap_err();
            assert_eq!(error.kind, FailureKind::Unavailable);
            assert_eq!(
                error.code,
                CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE_CODE
            );
        }
        // The withdraw body type stays part of the router contract surface.
        let _ = PortalWithdrawBody {
            reason: "duplicate".into(),
        };
    }

    #[derive(Default)]
    struct FakeCommands {
        calls: Mutex<Vec<String>>,
        works: Mutex<Vec<PortalAttachmentWorkActor>>,
        error: Option<BusinessError>,
    }

    impl FakeCommands {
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
            Ok(serde_json::json!({"ok": true, "uploadIntentId": "up-1"}))
        }
    }

    impl PortalAttachmentCommands for FakeCommands {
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

    fn binding_scope() -> PortalBindingScope {
        PortalBindingScope {
            id: "b-1".into(),
            company_id: "company-1".into(),
            branch_id: None,
            department_id: None,
            version: 2,
        }
    }

    fn commands_backend(
        repository: Arc<FakeRepository>,
        commands: Arc<FakeCommands>,
    ) -> PgCustomerPortalAttachmentsBackend {
        bound_backend(repository, Arc::new(FakeFiles::default())).with_commands(commands)
    }

    fn create_body() -> PortalCreateSetBody {
        PortalCreateSetBody {
            target_type: "customer_access_binding".into(),
            target_id: "b-1".into(),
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
    async fn bound_commands_delegate_all_six_routes_after_binding_resolution() {
        let repository = Arc::new(FakeRepository {
            binding: Some(binding_scope()),
            target: Some("b-1".into()),
            ..Default::default()
        });
        let commands = Arc::new(FakeCommands::default());
        let backend = commands_backend(repository.clone(), commands.clone());
        let headers = HeaderMap::new();
        for reply in [
            backend
                .sets_metadata(HOST, SLUG, &headers, "b-1", Some(2))
                .await,
            backend.link_status(HOST, SLUG, &headers, "link-1").await,
            backend
                .create_set(HOST, SLUG, &headers, &create_body(), "cmd-0001")
                .await,
            backend
                .reserve_file(HOST, SLUG, &headers, "set-1", &reserve_body(), "cmd-0002")
                .await,
            backend
                .withdraw(HOST, SLUG, &headers, "link-1", "duplicate", "cmd-0003")
                .await,
            backend
                .upload(HOST, SLUG, &headers, "up-1", Some("text/plain"), b"data")
                .await,
        ] {
            assert_eq!(
                reply.unwrap(),
                serde_json::json!({"ok": true, "uploadIntentId": "up-1"})
            );
        }
        assert_eq!(
            commands.calls(),
            vec![
                "sets:b-1:2",
                "status:link-1",
                "create:b-1:cmd-0001",
                "reserve:set-1:a.txt:cmd-0002",
                "withdraw:link-1:duplicate:cmd-0003",
                "upload:up-1:text/plain:data",
            ]
        );
        let works = commands.works.lock().unwrap().clone();
        assert_eq!(works.len(), 6);
        assert!(works.iter().all(|work| work.binding_id == "b-1"
            && work.company_id == "company-1"
            && work.assignment_id == "customer-portal:b-1"
            && work.role == "external_customer"));
        assert_eq!(
            repository.calls(),
            vec![
                "binding:b-1:100",
                "target:link:link-1",
                "binding:b-1:100",
                "binding:b-1:100",
                "target:set:set-1",
                "binding:b-1:100",
                "target:link:link-1",
                "binding:b-1:100",
                "target:upload:up-1",
                "binding:b-1:100",
            ]
        );
    }

    #[tokio::test]
    async fn bound_commands_never_run_without_session_target_or_binding() {
        let headers = HeaderMap::new();
        // Session rejects everything before repository or commands.
        let repository = Arc::new(FakeRepository {
            binding: Some(binding_scope()),
            target: Some("b-1".into()),
            ..Default::default()
        });
        let commands = Arc::new(FakeCommands::default());
        let rejected = backend(
            repository.clone(),
            Arc::new(FakeFiles::default()),
            Arc::new(FailClosedPortalAttachmentSessionPort),
        )
        .with_commands(commands.clone());
        let error = rejected
            .upload(HOST, SLUG, &headers, "up-1", None, b"data")
            .await
            .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_PORTAL_SESSION_INVALID");
        assert!(repository.calls().is_empty());
        assert!(commands.calls().is_empty());

        // Unknown link: target 404, binding and command never run.
        let no_target = Arc::new(FakeRepository {
            binding: Some(binding_scope()),
            ..Default::default()
        });
        let backend = commands_backend(no_target.clone(), commands.clone());
        let error = backend
            .link_status(HOST, SLUG, &headers, "link-9")
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.message, "This customer file is unavailable.");
        assert_eq!(no_target.calls(), vec!["target:link:link-9"]);
        assert!(commands.calls().is_empty());

        // Unknown binding area: target resolves, scope 404s, no command.
        let no_binding = Arc::new(FakeRepository {
            target: Some("b-1".into()),
            ..Default::default()
        });
        let backend = commands_backend(no_binding, commands.clone());
        let error = backend
            .withdraw(HOST, SLUG, &headers, "link-1", "duplicate", "cmd-0001")
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.message, "This customer file area is unavailable.");
        assert!(commands.calls().is_empty());
    }

    #[tokio::test]
    async fn bound_command_errors_propagate_to_the_router_reply() {
        let repository = Arc::new(FakeRepository {
            binding: Some(binding_scope()),
            target: Some("b-1".into()),
            ..Default::default()
        });
        let commands = Arc::new(FakeCommands {
            error: Some(BusinessError::new(
                FailureKind::InvalidInput,
                "UPLOAD_TYPE",
                "Content-Type must match the reserved file type.",
            )),
            ..Default::default()
        });
        let backend = commands_backend(repository, commands.clone());
        let headers = HeaderMap::new();
        let error = backend
            .upload(HOST, SLUG, &headers, "up-1", Some("image/png"), b"data")
            .await
            .unwrap_err();
        assert_eq!(error.code, "UPLOAD_TYPE");
        assert_eq!(commands.calls(), vec!["upload:up-1:image/png:data"]);
    }

    #[tokio::test]
    async fn unbound_commands_port_stays_fail_closed_without_touching_the_repository() {
        let repository = Arc::new(FakeRepository {
            binding: Some(binding_scope()),
            target: Some("b-1".into()),
            ..Default::default()
        });
        let backend = bound_backend(repository.clone(), Arc::new(FakeFiles::default()));
        let headers = HeaderMap::new();
        let error = backend
            .create_set(HOST, SLUG, &headers, &create_body(), "cmd-0001")
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(
            error.code,
            CUSTOMER_PORTAL_ATTACHMENT_BACKEND_UNAVAILABLE_CODE
        );
        assert!(repository.calls().is_empty());
    }
}
