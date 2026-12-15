//! Owner-local axum router for the native media-publication read/create.
//!
//! A registered Holding host + slug pair is the only target. Company, user and
//! Holding identity arrive as unique bounded headers; the POST additionally
//! proves the browser Origin and one Idempotency-Key. The router transports the
//! owner payload and never plans SQL or accepts a caller-supplied statement.

use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};

use crate::domain::attachment_features::{
    attachments_v2_read_only, require_attachment_uploads_not_frozen_publication,
    require_attachments_v2, require_attachments_v2_read,
};

use super::application::{
    CreateRequest, PublicationActor, PublicationEnvironment, PublicationFileStore,
    PublicationManagePort, PublicationStore, create_publication, resolve_can_manage,
    resolve_can_read,
};
use serde::Serialize;

use super::domain::{CreatePublicationInput, is_publishable_target};
use super::postgres::PgPublicationStore;

const BODY_LIMIT: usize = 64 * 1024;
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_HOLDING: HeaderName = HeaderName::from_static("x-erpx-context-holding");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_MODULES: HeaderName = HeaderName::from_static("x-erpx-context-modules");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");

/// Exact registered Holding target. No wildcard or fallback host is accepted.
pub struct MediaPublicationsTarget {
    pub host: String,
    pub holding_slug: String,
    /// Expected browser origin, normally `https://<host>`.
    pub origin: String,
}

struct TargetState {
    origin: String,
    store: Arc<dyn PublicationStore>,
    files: Arc<dyn PublicationFileStore>,
    manage: Arc<dyn PublicationManagePort>,
    environment: PublicationEnvironment,
}

struct AppState {
    targets: BTreeMap<(String, String), TargetState>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

/// Publish denial on the claimed target. The manage port collapses every
/// dispatcher Forbidden (any family code) to `false`; the retained TS
/// generic denial for this collapse is `ATTACHMENT_FORBIDDEN`.
fn publish_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ATTACHMENT_FORBIDDEN",
        "Your current assignment cannot access files for this record.",
    )
}

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "MEDIA_PUBLICATIONS_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn valid_origin(origin: &str) -> bool {
    let rest = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"));
    rest.is_some_and(|host| {
        !host.is_empty()
            && !host
                .bytes()
                .any(|b| b.is_ascii_whitespace() || matches!(b, b'/' | b'?' | b'#' | b'@' | b'\\'))
    })
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid(
            "MEDIA_PUBLICATIONS_INVALID",
            "Use one bounded request.",
        ));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| invalid("MEDIA_PUBLICATIONS_INVALID", "Use one bounded request."))
        })
        .transpose()
}

fn identity(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let value = unique_header(headers, name)?
        .filter(|value| RecordId::new(*value).is_ok())
        .ok_or_else(|| invalid("MEDIA_PUBLICATIONS_INVALID", "Use one bounded request."))?;
    Ok(value.to_owned())
}

/// Bounded non-empty identity without the `RecordId` alphabet (assignment ids).
fn bounded_identity(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let value = unique_header(headers, name)?
        .filter(|value| !value.is_empty() && value.len() <= 200)
        .ok_or_else(|| invalid("MEDIA_PUBLICATIONS_INVALID", "Use one bounded request."))?;
    Ok(value.to_owned())
}

fn optional_slug(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique_header(headers, name)? {
        None => Ok(None),
        Some(value) if !value.is_empty() && value.len() <= 128 => Ok(Some(value.to_owned())),
        Some(_) => Err(invalid(
            "MEDIA_PUBLICATIONS_INVALID",
            "Use one bounded request.",
        )),
    }
}

fn modules(headers: &HeaderMap) -> Result<Vec<String>, BusinessError> {
    let Some(value) = unique_header(headers, CONTEXT_MODULES)? else {
        return Ok(Vec::new());
    };
    if value.len() > 4096 {
        return Err(invalid(
            "MEDIA_PUBLICATIONS_INVALID",
            "Use one bounded request.",
        ));
    }
    let parsed: Vec<String> = value
        .split(',')
        .map(str::trim)
        .filter(|item| !item.is_empty())
        .map(ToOwned::to_owned)
        .collect();
    if parsed.len() > 128 || parsed.iter().any(|item| item.len() > 128) {
        return Err(invalid(
            "MEDIA_PUBLICATIONS_INVALID",
            "Use one bounded request.",
        ));
    }
    Ok(parsed)
}

fn actor(headers: &HeaderMap) -> Result<PublicationActor, BusinessError> {
    Ok(PublicationActor {
        company_id: identity(headers, CONTEXT_COMPANY)?,
        user_id: identity(headers, CONTEXT_USER)?,
        holding_id: identity(headers, CONTEXT_HOLDING)?,
        assignment_id: bounded_identity(headers, CONTEXT_ASSIGNMENT)?,
        branch_slug: optional_slug(headers, WORKSPACE_BRANCH)?,
        department_slug: optional_slug(headers, WORKSPACE_DEPARTMENT)?,
        modules: modules(headers)?,
    })
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        out.push(byte);
                        index += 3;
                    }
                    Err(_) => {
                        out.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_value(request: &Request, key: &str) -> Option<String> {
    request.uri().query().and_then(|raw| {
        for part in raw.split('&') {
            let mut pair = part.splitn(2, '=');
            if pair.next() == Some(key) {
                return pair.next().map(percent_decode);
            }
        }
        None
    })
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

/// Success envelope serialized through the payload structs themselves so key
/// order stays the TS column order instead of `serde_json::Value` sorting.
#[derive(Serialize)]
struct DataEnvelope<T: Serialize> {
    data: T,
}

fn bounded(body: DataEnvelope<impl Serialize>) -> Response {
    let mut response = (StatusCode::OK, Json(body)).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn target_for<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a TargetState, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn from_state(
    entries: impl IntoIterator<
        Item = (
            MediaPublicationsTarget,
            Arc<dyn PublicationStore>,
            Arc<dyn PublicationFileStore>,
            Arc<dyn PublicationManagePort>,
            PublicationEnvironment,
        ),
    >,
) -> Result<Arc<AppState>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, store, files, manage, environment) in entries {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    TargetState {
                        origin: target.origin,
                        store,
                        files,
                        manage,
                        environment,
                    },
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Arc::new(AppState {
        targets: configured,
    }))
}

fn now_millis() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis(),
    )
    .unwrap_or(0)
}

/// Build the native router from pre-built owner ports. The lead mounts it in
/// the Holding gateway alongside the other Files owner routers.
pub fn media_publications_router(
    store: Arc<dyn PublicationStore>,
    files: Arc<dyn PublicationFileStore>,
    manage: Arc<dyn PublicationManagePort>,
    environment: PublicationEnvironment,
    targets: Vec<MediaPublicationsTarget>,
) -> Result<Router, BusinessError> {
    media_publications_router_bundle(
        targets
            .into_iter()
            .map(|target| {
                (
                    target,
                    store.clone(),
                    files.clone(),
                    manage.clone(),
                    environment.clone(),
                )
            })
            .collect(),
    )
}

/// Per-Holding bundle constructor: each target owns its own store, files,
/// manage port and environment while the single route serves every Holding
/// slug. Composition must use this (never merge per-Holding
/// `media_publications_router` copies: identical method+path registrations
/// panic in Axum).
pub fn media_publications_router_bundle(
    entries: Vec<(
        MediaPublicationsTarget,
        Arc<dyn PublicationStore>,
        Arc<dyn PublicationFileStore>,
        Arc<dyn PublicationManagePort>,
        PublicationEnvironment,
    )>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/media-publications",
            get(list).post(create),
        )
        .with_state(from_state(entries.into_iter())?))
}

/// Per-holding constructor: each `(target, pool)` pair owns its own store while
/// the byte store is shared at composition. Two Holdings never share a pool.
/// The shared byte store must accept every target's keys; per-Holding scoped
/// stores (such as `MinioPublicationFileStore`) must use
/// `media_publications_router_bundle` instead, one store per Holding.
pub fn media_publications_router_for_holdings(
    targets: Vec<(
        MediaPublicationsTarget,
        DatabasePool,
        Arc<dyn PublicationManagePort>,
    )>,
    files: Arc<dyn PublicationFileStore>,
    environment: PublicationEnvironment,
) -> Result<Router, BusinessError> {
    media_publications_router_bundle(
        targets
            .into_iter()
            .map(|(target, pool, manage)| {
                let store: Arc<dyn PublicationStore> = Arc::new(PgPublicationStore::new(pool));
                (target, store, files.clone(), manage, environment.clone())
            })
            .collect(),
    )
}

async fn list(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target_for(&state, request.headers(), &slug)?;
        let actor = actor(request.headers())?;
        let target_type = query_value(&request, "targetType")
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                invalid(
                    "PUBLICATION_TARGET_REQUIRED",
                    "Choose a public media owner.",
                )
            })?;
        let target_id = query_value(&request, "targetId")
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                invalid(
                    "PUBLICATION_TARGET_REQUIRED",
                    "Choose a public media owner.",
                )
            })?;
        require_attachments_v2_read(&*target.environment)?;
        if !is_publishable_target(&target_type) {
            return Err(invalid(
                "PUBLICATION_TARGET_UNSUPPORTED",
                "This target does not publish media.",
            ));
        }
        let read_only = attachments_v2_read_only(&*target.environment);
        // Read gate (TS `publicationTargetPolicy(..., "read")`): an
        // unauthorized reader is refused before any row is listed; the
        // publish probe below only widens the row set to manageable rows.
        let can_read = resolve_can_read(
            target.manage.as_ref(),
            &actor,
            &target_type,
            &target_id,
            now_millis(),
        )
        .await?;
        if !can_read {
            return Err(publish_forbidden());
        }
        let can_manage = resolve_can_manage(
            target.manage.as_ref(),
            &actor,
            &target_type,
            &target_id,
            read_only,
            now_millis(),
        )
        .await?;
        let payload = target
            .store
            .list(&actor.company_id, &target_type, &target_id, can_manage)
            .await?;
        Ok(payload)
    }
    .await;
    match result {
        Ok(payload) => bounded(DataEnvelope { data: payload }),
        Err(error) => error_response(error),
    }
}

async fn create(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target_for(&state, request.headers(), &slug)?;
        let headers = request.headers().clone();
        if let Some(origin) = unique_header(&headers, header::ORIGIN)? {
            if origin != target.origin {
                return Err(forbidden());
            }
        }
        let key = unique_header(&headers, KEY_HEADER)?
            .ok_or_else(|| {
                invalid(
                    "COMMAND_KEY_REQUIRED",
                    "A valid Idempotency-Key is required.",
                )
            })
            .and_then(|value| {
                CommandKey::new(value).map_err(|_| {
                    invalid(
                        "COMMAND_KEY_REQUIRED",
                        "A valid Idempotency-Key is required.",
                    )
                })
            })?;
        let company = identity(&headers, CONTEXT_COMPANY)?;
        let user = identity(&headers, CONTEXT_USER)?;
        let holding_id = identity(&headers, CONTEXT_HOLDING)?;
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid("VALIDATION_FAILED", "Invalid publication."))?;
        let parsed: serde_json::Value = serde_json::from_slice(&bytes)
            .map_err(|_| invalid("VALIDATION_FAILED", "Invalid publication."))?;
        let input = CreatePublicationInput::parse(&parsed)?;
        require_attachments_v2(&*target.environment)?;
        require_attachment_uploads_not_frozen_publication(&*target.environment)?;
        // Publish authorization runs inside `create_publication` on the
        // SOURCE target after source read + policy, before mismatch
        // (TS `authorizeTarget(..., "publish")` order). Write posture
        // is already enforced by `require_attachments_v2`
        // (enabled-only), so the probe's `false` posture there is right.
        let actor = actor(&headers)?;
        let row = create_publication(
            target.store.as_ref(),
            target.files.clone(),
            target.manage.as_ref(),
            &actor,
            CreateRequest {
                company,
                user,
                holding_id,
                input,
                key: key.as_str().to_owned(),
                now: now_millis(),
            },
        )
        .await?;
        Ok(row)
    }
    .await;
    match result {
        Ok(row) => (StatusCode::CREATED, Json(DataEnvelope { data: row })).into_response(),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_media_publications::application::{
        PreparedCreate, PublicationActor, PublicationFuture, PublicationManagePort,
        PublicationObject, SourceLink,
    };
    use crate::adapters::native_media_publications::domain::{
        PublicationList, PublicationRow, stable_id,
    };
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    fn row() -> PublicationRow {
        PublicationRow {
            id: stable_id("company-1", "user-1", "key-00000001"),
            company_id: Some("company-1".into()),
            source_link_id: "link-1".into(),
            target_type: "holding_brand".into(),
            target_id: "acme".into(),
            derivative_object_key: "holding-1/published/pub-1/r1".into(),
            derivative_media_type: "image/webp".into(),
            derivative_checksum_sha256: "abc123".into(),
            derivative_bytes: 8,
            alt_text: "Acme mark".into(),
            ordinal: 0,
            revision: 1,
            state: "draft".into(),
            created_by: "user-1".into(),
            created_at: 1_760_000_000_000,
            approved_by: None,
            approved_at: None,
            revoked_by: None,
            revoked_at: None,
            revocation_reason: None,
        }
    }

    fn source() -> SourceLink {
        SourceLink {
            id: "link-1".into(),
            attachment_id: "attachment-1".into(),
            preview_object_key: "holding-1/quarantine/upload-1/original".into(),
            media_type: "image/webp".into(),
            target_type: "holding_brand".into(),
            target_id: "acme".into(),
            purpose_key: "primary".into(),
            component_kind: "publication".into(),
            source_state: "available".into(),
        }
    }

    #[derive(Clone)]
    struct Probe {
        writes: Arc<Mutex<u32>>,
        stored: Arc<Mutex<Vec<String>>>,
        lists: Arc<Mutex<Vec<bool>>>,
        link: SourceLink,
    }

    impl Probe {
        fn new(writes: Arc<Mutex<u32>>, stored: Arc<Mutex<Vec<String>>>) -> Self {
            Self {
                writes,
                stored,
                lists: Arc::new(Mutex::new(Vec::new())),
                link: source(),
            }
        }
    }

    struct ManageProbe {
        result: Result<bool, BusinessError>,
        read_result: Result<bool, BusinessError>,
        calls: Arc<Mutex<u32>>,
        actors: Arc<Mutex<Vec<PublicationActor>>>,
    }

    impl ManageProbe {
        fn new(result: Result<bool, BusinessError>) -> Self {
            // Read-authorized by default so publish-probe tests keep their
            // approved-only listing semantics; read-denial tests override.
            Self::with_read(Ok(true), result)
        }

        fn with_read(
            read_result: Result<bool, BusinessError>,
            result: Result<bool, BusinessError>,
        ) -> Self {
            Self {
                result,
                read_result,
                calls: Arc::new(Mutex::new(0)),
                actors: Arc::new(Mutex::new(Vec::new())),
            }
        }
    }

    impl PublicationManagePort for ManageProbe {
        fn can_manage<'a>(
            &'a self,
            actor: &'a PublicationActor,
            _: &'a str,
            _: &'a str,
            _: i64,
        ) -> PublicationFuture<'a, bool> {
            *self.calls.lock().unwrap() += 1;
            self.actors.lock().unwrap().push(actor.clone());
            let result = self.result.clone();
            Box::pin(async move { result })
        }

        fn can_read<'a>(
            &'a self,
            _: &'a PublicationActor,
            _: &'a str,
            _: &'a str,
            _: i64,
        ) -> PublicationFuture<'a, bool> {
            let result = self.read_result.clone();
            Box::pin(async move { result })
        }
    }

    fn env(pairs: &[(&str, &str)]) -> PublicationEnvironment {
        let map: BTreeMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect();
        Arc::new(move |key| map.get(key).cloned())
    }

    fn v2_env() -> PublicationEnvironment {
        env(&[("ERPX_ATTACHMENTS_V2", "true")])
    }

    impl PublicationStore for Probe {
        fn list(
            &self,
            _: &str,
            target_type: &str,
            target_id: &str,
            can_manage: bool,
        ) -> PublicationFuture<'_, PublicationList> {
            self.lists.lock().unwrap().push(can_manage);
            let (target_type, target_id) = (target_type.to_owned(), target_id.to_owned());
            Box::pin(async move {
                let mut item = row();
                item.company_id = None;
                item.derivative_object_key.clear();
                Ok(PublicationList {
                    target_type,
                    target_id,
                    order_version: 1,
                    items: vec![item],
                })
            })
        }
        fn source(&self, _: &str, _: &str) -> PublicationFuture<'_, Option<SourceLink>> {
            let link = self.link.clone();
            Box::pin(async move { Ok(Some(link)) })
        }
        fn publication(&self, _: &str, _: &str) -> PublicationFuture<'_, Option<PublicationRow>> {
            Box::pin(async { Ok(None) })
        }
        fn create(
            &self,
            files: Arc<dyn PublicationFileStore>,
            request: &PreparedCreate,
        ) -> PublicationFuture<'_, PublicationRow> {
            *self.writes.lock().unwrap() += 1;
            let mut result = row();
            result.id = request.id.clone();
            let object_key = format!("{}/published/{}/r1", request.holding_id, request.id);
            Box::pin(async move {
                files
                    .put_once(
                        &object_key,
                        &[1, 2, 3, 4, 5, 6, 7, 8],
                        "image/webp",
                        "abc123",
                    )
                    .await?;
                Ok(result)
            })
        }
    }

    struct Files(Arc<Mutex<Vec<String>>>);

    impl PublicationFileStore for Files {
        fn get(&self, _: &str) -> PublicationFuture<'_, Option<PublicationObject>> {
            Box::pin(async {
                Ok(Some(PublicationObject {
                    bytes: vec![1, 2, 3, 4, 5, 6, 7, 8],
                    media_type: "image/webp".into(),
                    etag: "\"abc123\"".into(),
                }))
            })
        }
        fn put_once(&self, key: &str, _: &[u8], _: &str, _: &str) -> PublicationFuture<'_, ()> {
            self.0.lock().unwrap().push(key.to_owned());
            Box::pin(async { Ok(()) })
        }
    }

    fn target() -> MediaPublicationsTarget {
        MediaPublicationsTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
        }
    }

    async fn serve_probe(probe: Probe, files: Files) -> (u16, tokio::task::JoinHandle<()>) {
        serve_probe_with(
            probe,
            files,
            Arc::new(ManageProbe::new(Ok(false))),
            v2_env(),
        )
        .await
    }

    async fn serve_probe_with(
        probe: Probe,
        files: Files,
        manage: Arc<dyn PublicationManagePort>,
        environment: PublicationEnvironment,
    ) -> (u16, tokio::task::JoinHandle<()>) {
        let router = media_publications_router(
            Arc::new(probe),
            Arc::new(files),
            manage,
            environment,
            vec![target()],
        )
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (addr.port(), server)
    }

    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, String, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        let parsed = serde_json::from_str(body).unwrap_or(serde_json::Value::Null);
        (status, text, parsed)
    }

    fn body_text(raw: &str) -> &str {
        raw.split("\r\n\r\n").nth(1).unwrap_or("")
    }

    fn headers(host: &str) -> String {
        format!(
            "Host: {host}\r\n\
             x-erpx-context-company: company-1\r\n\
             x-erpx-context-user: user-1\r\n\
             x-erpx-context-holding: holding-1\r\n\
             x-erpx-context-assignment: assignment-1\r\n\
             x-erpx-context-modules: marketing\r\n"
        )
    }

    fn get_with(host: &str, query: &str, block: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/media-publications?{query} HTTP/1.1\r\nHost: {host}\r\n{block}\
             Accept: application/json\r\nConnection: close\r\n\r\n"
        )
    }

    fn get(host: &str, query: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/media-publications?{query} HTTP/1.1\r\n{}\
             Accept: application/json\r\nConnection: close\r\n\r\n",
            headers(host)
        )
    }

    fn post(host: &str, origin: &str, key: &str, body: &str) -> String {
        format!(
            "POST /api/v1/holdings/acme/media-publications HTTP/1.1\r\n{}\
             Origin: {origin}\r\nIdempotency-Key: {key}\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            headers(host),
            body.len()
        )
    }

    fn body() -> String {
        serde_json::json!({
            "sourceLinkId": "link-1",
            "targetType": "holding_brand",
            "targetId": "acme",
            "altText": "Acme mark",
            "ordinal": 0,
        })
        .to_string()
    }

    #[tokio::test]
    async fn get_returns_data_envelope_and_private_cache() {
        let writes = Arc::new(Mutex::new(0));
        let stored = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(
            Probe::new(writes, stored.clone()),
            Files(stored),
        )
        .await;
        let (status, raw, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &get(
                "acme.jesadakorn.com",
                "targetType=holding_brand&targetId=acme",
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body["data"]["targetType"], "holding_brand");
        assert_eq!(body["data"]["orderVersion"], 1);
        assert_eq!(body["data"]["items"][0]["source_link_id"], "link-1");
        assert_eq!(
            body_text(&raw),
            format!(
                "{{\"data\":{{\"targetType\":\"holding_brand\",\"targetId\":\"acme\",\"orderVersion\":1,\"items\":[{{\"id\":\"{}\",\"source_link_id\":\"link-1\",\"target_type\":\"holding_brand\",\"target_id\":\"acme\",\"derivative_media_type\":\"image/webp\",\"derivative_checksum_sha256\":\"abc123\",\"derivative_bytes\":8,\"alt_text\":\"Acme mark\",\"ordinal\":0,\"revision\":1,\"state\":\"draft\",\"created_by\":\"user-1\",\"created_at\":1760000000000,\"approved_by\":null,\"approved_at\":null,\"revoked_by\":null,\"revoked_at\":null,\"revocation_reason\":null}}]}}}}",
                stable_id("company-1", "user-1", "key-00000001")
            )
        );
        assert!(
            raw.to_ascii_lowercase()
                .contains("cache-control: private, no-store")
        );
    }

    #[tokio::test]
    async fn get_requires_target() {
        let stored = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(
            Probe::new(Arc::new(Mutex::new(0)), stored.clone()),
            Files(stored),
        )
        .await;
        let (status, raw, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &get("acme.jesadakorn.com", "targetId=acme"),
        )
        .await;
        server.abort();
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "PUBLICATION_TARGET_REQUIRED");
        assert_eq!(
            body_text(&raw),
            "{\"error\":{\"code\":\"PUBLICATION_TARGET_REQUIRED\",\"message\":\"Choose a public media owner.\"}}"
        );
    }

    #[tokio::test]
    async fn post_returns_201_and_stores_one_object() {
        let writes = Arc::new(Mutex::new(0));
        let stored = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe_with(
            Probe::new(writes.clone(), stored.clone()),
            Files(stored.clone()),
            Arc::new(ManageProbe::new(Ok(true))),
            v2_env(),
        )
        .await;
        let (status, raw, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &post(
                "acme.jesadakorn.com",
                "https://acme.jesadakorn.com",
                "key-00000001",
                &body(),
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 201);
        assert_eq!(
            body_text(&raw),
            format!(
                "{{\"data\":{{\"id\":\"{}\",\"company_id\":\"company-1\",\"source_link_id\":\"link-1\",\"target_type\":\"holding_brand\",\"target_id\":\"acme\",\"derivative_object_key\":\"holding-1/published/pub-1/r1\",\"derivative_media_type\":\"image/webp\",\"derivative_checksum_sha256\":\"abc123\",\"derivative_bytes\":8,\"alt_text\":\"Acme mark\",\"ordinal\":0,\"revision\":1,\"state\":\"draft\",\"created_by\":\"user-1\",\"created_at\":1760000000000,\"approved_by\":null,\"approved_at\":null,\"revoked_by\":null,\"revoked_at\":null,\"revocation_reason\":null}}}}",
                stable_id("company-1", "user-1", "key-00000001")
            )
        );
        assert_eq!(
            body["data"]["id"],
            stable_id("company-1", "user-1", "key-00000001")
        );
        assert_eq!(*writes.lock().unwrap(), 1);
        let expected = format!(
            "holding-1/published/{}/r1",
            body["data"]["id"].as_str().unwrap()
        );
        assert_eq!(stored.lock().unwrap().as_slice(), [expected]);
    }

    #[tokio::test]
    async fn post_rejects_origin_and_key_before_writing() {
        let writes = Arc::new(Mutex::new(0));
        let stored = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(
            Probe::new(writes.clone(), stored.clone()),
            Files(stored),
        )
        .await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let (status, raw, response) = http(
            addr,
            &post(
                "acme.jesadakorn.com",
                "https://attacker.example.test",
                "key-00000001",
                &body(),
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(response["error"]["code"], "ORIGIN_FORBIDDEN");
        assert_eq!(
            body_text(&raw),
            "{\"error\":{\"code\":\"ORIGIN_FORBIDDEN\",\"message\":\"Use the application origin.\"}}"
        );
        let (status, raw, response) = http(
            addr,
            &post(
                "acme.jesadakorn.com",
                "https://acme.jesadakorn.com",
                "bad",
                &body(),
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 422);
        assert_eq!(response["error"]["code"], "COMMAND_KEY_REQUIRED");
        assert_eq!(
            body_text(&raw),
            "{\"error\":{\"code\":\"COMMAND_KEY_REQUIRED\",\"message\":\"A valid Idempotency-Key is required.\"}}"
        );
        assert_eq!(*writes.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn unknown_host_fails_closed() {
        let stored = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(
            Probe::new(Arc::new(Mutex::new(0)), stored.clone()),
            Files(stored),
        )
        .await;
        let (status, raw, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &get(
                "attacker.example.test",
                "targetType=holding_brand&targetId=acme",
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert_eq!(
            body_text(&raw),
            "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}"
        );
    }

    #[tokio::test]
    async fn get_rejects_unsupported_target_type_exactly() {
        let stored = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(
            Probe::new(Arc::new(Mutex::new(0)), stored.clone()),
            Files(stored),
        )
        .await;
        let (status, raw, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &get(
                "acme.jesadakorn.com",
                "targetType=leave_request&targetId=acme",
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "PUBLICATION_TARGET_UNSUPPORTED");
        assert_eq!(
            body_text(&raw),
            "{\"error\":{\"code\":\"PUBLICATION_TARGET_UNSUPPORTED\",\"message\":\"This target does not publish media.\"}}"
        );
    }

    #[tokio::test]
    async fn get_decodes_percent_encoded_target_type() {
        let stored = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(
            Probe::new(Arc::new(Mutex::new(0)), stored.clone()),
            Files(stored),
        )
        .await;
        let (status, _, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &get(
                "acme.jesadakorn.com",
                "targetType=holding%5Fbrand&targetId=acme",
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body["data"]["targetType"], "holding_brand");
    }

    #[tokio::test]
    async fn post_rejects_null_ordinal_and_malformed_json_exactly() {
        let writes = Arc::new(Mutex::new(0));
        let stored = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(
            Probe::new(writes.clone(), stored.clone()),
            Files(stored),
        )
        .await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let null_ordinal = serde_json::json!({
            "sourceLinkId": "link-1",
            "targetType": "holding_brand",
            "targetId": "acme",
            "altText": "Acme mark",
            "ordinal": null,
        })
        .to_string();
        let (status, raw, _) = http(
            addr,
            &post(
                "acme.jesadakorn.com",
                "https://acme.jesadakorn.com",
                "key-00000001",
                &null_ordinal,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body_text(&raw),
            "{\"error\":{\"code\":\"VALIDATION_FAILED\",\"message\":\"Provide a valid display order.\"}}"
        );
        let (status, raw, _) = http(
            addr,
            &post(
                "acme.jesadakorn.com",
                "https://acme.jesadakorn.com",
                "key-00000001",
                "{not json",
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 422);
        assert_eq!(
            body_text(&raw),
            "{\"error\":{\"code\":\"VALIDATION_FAILED\",\"message\":\"Invalid publication.\"}}"
        );
        assert_eq!(*writes.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn post_rejects_cross_pair_source_before_writing() {
        let writes = Arc::new(Mutex::new(0));
        let stored = Arc::new(Mutex::new(Vec::new()));
        let mut probe = Probe::new(writes.clone(), stored.clone());
        probe.link.purpose_key = "product_image".into();
        let (port, server) = serve_probe_with(
            probe,
            Files(stored),
            Arc::new(ManageProbe::new(Ok(true))),
            v2_env(),
        )
        .await;
        let (status, raw, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &post(
                "acme.jesadakorn.com",
                "https://acme.jesadakorn.com",
                "key-00000001",
                &body(),
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "ATTACHMENT_POLICY_UNKNOWN");
        assert_eq!(
            body_text(&raw),
            "{\"error\":{\"code\":\"ATTACHMENT_POLICY_UNKNOWN\",\"message\":\"This file purpose is not registered for the selected record and context.\"}}"
        );
        assert_eq!(*writes.lock().unwrap(), 0);
    }

    #[test]
    fn configuration_requires_exact_distinct_holdings() {
        let stored = Arc::new(Mutex::new(Vec::new()));
        let store: Arc<dyn PublicationStore> =
            Arc::new(Probe::new(Arc::new(Mutex::new(0)), stored.clone()));
        let files: Arc<dyn PublicationFileStore> = Arc::new(Files(stored));
        let manage: Arc<dyn PublicationManagePort> = Arc::new(ManageProbe::new(Ok(false)));
        let environment = env(&[]);
        assert!(
            media_publications_router(
                store.clone(),
                files.clone(),
                manage.clone(),
                environment.clone(),
                vec![target()]
            )
            .is_ok()
        );
        assert!(
            media_publications_router(
                store.clone(),
                files.clone(),
                manage.clone(),
                environment.clone(),
                vec![target(), target()]
            )
            .is_err()
        );
        assert!(media_publications_router(store, files, manage, environment, vec![]).is_err());
    }

    #[tokio::test]
    async fn bundle_router_serves_two_holdings_from_one_registration() {
        let stored_a = Arc::new(Mutex::new(Vec::new()));
        let probe_a = Probe::new(Arc::new(Mutex::new(0)), stored_a.clone());
        let lists_a = probe_a.lists.clone();
        let store_a: Arc<dyn PublicationStore> = Arc::new(probe_a);
        let files_a: Arc<dyn PublicationFileStore> = Arc::new(Files(stored_a));
        let manage_a: Arc<dyn PublicationManagePort> = Arc::new(ManageProbe::new(Ok(false)));
        let stored_b = Arc::new(Mutex::new(Vec::new()));
        let probe_b = Probe::new(Arc::new(Mutex::new(0)), stored_b.clone());
        let lists_b = probe_b.lists.clone();
        let store_b: Arc<dyn PublicationStore> = Arc::new(probe_b);
        let files_b: Arc<dyn PublicationFileStore> = Arc::new(Files(stored_b));
        let manage_b: Arc<dyn PublicationManagePort> = Arc::new(ManageProbe::new(Ok(false)));
        let target_b = MediaPublicationsTarget {
            host: "northstar.jesadakorn.com".into(),
            holding_slug: "northstar".into(),
            origin: "https://northstar.jesadakorn.com".into(),
        };
        let router = media_publications_router_bundle(vec![
            (target(), store_a, files_a, manage_a, v2_env()),
            (target_b, store_b, files_b, manage_b, v2_env()),
        ])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], addr.port()));
        let raw_get = |slug: &str, host: &str, query: &str| {
            format!(
                "GET /api/v1/holdings/{slug}/media-publications?{query} HTTP/1.1\r\n{}\
                 Accept: application/json\r\nConnection: close\r\n\r\n",
                headers(host)
            )
        };
        let (status, _, body) = http(
            addr,
            &raw_get(
                "acme",
                "acme.jesadakorn.com",
                "targetType=holding_brand&targetId=acme",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["targetId"], "acme");
        assert_eq!(lists_a.lock().unwrap().as_slice(), [false]);
        assert!(lists_b.lock().unwrap().is_empty());
        let (status, _, body) = http(
            addr,
            &raw_get(
                "northstar",
                "northstar.jesadakorn.com",
                "targetType=holding_brand&targetId=northstar",
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body["data"]["targetId"], "northstar");
        assert_eq!(lists_b.lock().unwrap().as_slice(), [false]);
        assert_eq!(lists_a.lock().unwrap().as_slice(), [false]);
    }

    #[tokio::test]
    async fn bundle_router_rejects_cross_host_slug_pair_without_listing() {
        let stored = Arc::new(Mutex::new(Vec::new()));
        let probe = Probe::new(Arc::new(Mutex::new(0)), stored.clone());
        let lists = probe.lists.clone();
        let store: Arc<dyn PublicationStore> = Arc::new(probe);
        let files: Arc<dyn PublicationFileStore> = Arc::new(Files(stored));
        let manage: Arc<dyn PublicationManagePort> = Arc::new(ManageProbe::new(Ok(false)));
        let router =
            media_publications_router_bundle(vec![(target(), store, files, manage, v2_env())])
                .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], addr.port()));
        let raw = format!(
            "GET /api/v1/holdings/acme/media-publications?targetType=holding_brand&targetId=acme HTTP/1.1\r\n{}\
             Accept: application/json\r\nConnection: close\r\n\r\n",
            headers("northstar.jesadakorn.com")
        );
        let (status, _, body) = http(addr, &raw).await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert!(lists.lock().unwrap().is_empty());
    }

    const QUERY: &str = "targetType=holding_brand&targetId=acme";
    const ACTOR_HEADERS: &str = "x-erpx-context-company: company-1\r\n\
         x-erpx-context-user: user-1\r\n\
         x-erpx-context-holding: holding-1\r\n\
         x-erpx-context-assignment: assignment-1\r\n\
         x-erpx-context-modules: marketing\r\n";

    async fn serve_manage(
        result: Result<bool, BusinessError>,
        environment: PublicationEnvironment,
    ) -> (
        u16,
        tokio::task::JoinHandle<()>,
        Arc<Mutex<Vec<bool>>>,
        Arc<Mutex<u32>>,
        Arc<Mutex<Vec<PublicationActor>>>,
    ) {
        let stored = Arc::new(Mutex::new(Vec::new()));
        let probe = Probe::new(Arc::new(Mutex::new(0)), stored.clone());
        let lists = probe.lists.clone();
        let manage = ManageProbe::new(result);
        let (calls, actors) = (manage.calls.clone(), manage.actors.clone());
        let (port, server) =
            serve_probe_with(probe, Files(stored), Arc::new(manage), environment).await;
        (port, server, lists, calls, actors)
    }

    #[tokio::test]
    async fn get_read_denied_returns_403_before_listing() {
        let stored = Arc::new(Mutex::new(Vec::new()));
        let probe = Probe::new(Arc::new(Mutex::new(0)), stored.clone());
        let lists = probe.lists.clone();
        let (port, server) = serve_probe_with(
            probe,
            Files(stored),
            Arc::new(ManageProbe::with_read(Ok(false), Ok(true))),
            v2_env(),
        )
        .await;
        let (status, _, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &get("acme.jesadakorn.com", QUERY),
        )
        .await;
        server.abort();
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], "ATTACHMENT_FORBIDDEN");
        assert!(lists.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn get_derives_can_manage_from_probe_without_manage_header() {
        let (port, server, lists, calls, actors) = serve_manage(Ok(true), v2_env()).await;
        let (status, _, _) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &get("acme.jesadakorn.com", QUERY),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(lists.lock().unwrap().as_slice(), [true]);
        assert_eq!(*calls.lock().unwrap(), 1);
        let seen = actors.lock().unwrap();
        assert_eq!(seen[0].assignment_id, "assignment-1");
        assert_eq!(seen[0].modules, ["marketing"]);
        assert_eq!(seen[0].branch_slug, None);
    }

    #[tokio::test]
    async fn get_ignores_spoofed_manage_header_even_when_duplicated() {
        let (port, server, lists, _, _) = serve_manage(Ok(false), v2_env()).await;
        let raw = get_with(
            "acme.jesadakorn.com",
            QUERY,
            &format!(
                "{ACTOR_HEADERS}x-erpx-files-publications-manage: true\r\n\
                 x-erpx-files-publications-manage: true\r\n"
            ),
        );
        let (status, _, _) = http(std::net::SocketAddr::from(([127, 0, 0, 1], port)), &raw).await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(lists.lock().unwrap().as_slice(), [false]);
    }

    #[tokio::test]
    async fn get_read_only_env_skips_probe_and_v2_wins_over_read_only() {
        let (port, server, lists, calls, _) =
            serve_manage(Ok(true), env(&[("ERPX_ATTACHMENTS_READ_ONLY", "true")])).await;
        let (status, _, _) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &get("acme.jesadakorn.com", QUERY),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(lists.lock().unwrap().as_slice(), [false]);
        assert_eq!(*calls.lock().unwrap(), 0);

        let (port, server, lists, calls, _) = serve_manage(
            Ok(true),
            env(&[
                ("ERPX_ATTACHMENTS_V2", "true"),
                ("ERPX_ATTACHMENTS_READ_ONLY", "true"),
            ]),
        )
        .await;
        let (status, _, _) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &get("acme.jesadakorn.com", QUERY),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(lists.lock().unwrap().as_slice(), [true]);
        assert_eq!(*calls.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn get_manage_probe_error_aborts_without_listing() {
        let failure = BusinessError::new(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The selected record was not found.",
        );
        let (port, server, lists, _, _) = serve_manage(Err(failure), v2_env()).await;
        let (status, raw, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &get("acme.jesadakorn.com", QUERY),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(
            body_text(&raw),
            "{\"error\":{\"code\":\"ATTACHMENT_TARGET_NOT_FOUND\",\"message\":\"The selected record was not found.\"}}"
        );
        assert!(lists.lock().unwrap().is_empty());

        let failure = BusinessError::new(
            FailureKind::Unavailable,
            "MEDIA_PUBLICATIONS_UNAVAILABLE",
            "The native media publication service is unavailable.",
        );
        let (port, server, lists, _, _) = serve_manage(Err(failure), v2_env()).await;
        let (status, _, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &get("acme.jesadakorn.com", QUERY),
        )
        .await;
        server.abort();
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "MEDIA_PUBLICATIONS_UNAVAILABLE");
        assert!(lists.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn get_requires_bounded_actor_headers() {
        let no_assignment = "x-erpx-context-company: company-1\r\n\
             x-erpx-context-user: user-1\r\n\
             x-erpx-context-holding: holding-1\r\n";
        let duplicate_assignment =
            format!("{ACTOR_HEADERS}x-erpx-context-assignment: assignment-2\r\n");
        let oversized_modules = format!(
            "x-erpx-context-company: company-1\r\n\
             x-erpx-context-user: user-1\r\n\
             x-erpx-context-holding: holding-1\r\n\
             x-erpx-context-assignment: assignment-1\r\n\
             x-erpx-context-modules: {}\r\n",
            "a".repeat(4097)
        );
        let (port, server, lists, calls, _) = serve_manage(Ok(true), env(&[])).await;
        let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        for block in [
            no_assignment,
            duplicate_assignment.as_str(),
            oversized_modules.as_str(),
        ] {
            let raw = get_with("acme.jesadakorn.com", QUERY, block);
            let (status, raw_body, body) = http(addr, &raw).await;
            assert_eq!(status, 422, "{raw_body}");
            assert_eq!(body["error"]["code"], "MEDIA_PUBLICATIONS_INVALID");
        }
        server.abort();
        assert_eq!(*calls.lock().unwrap(), 0);
        assert!(lists.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn get_absent_modules_yields_empty_actor_modules() {
        let (port, server, _, _, actors) = serve_manage(Ok(false), v2_env()).await;
        let block = "x-erpx-context-company: company-1\r\n\
             x-erpx-context-user: user-1\r\n\
             x-erpx-context-holding: holding-1\r\n\
             x-erpx-context-assignment: assignment-1\r\n";
        let raw = get_with("acme.jesadakorn.com", QUERY, block);
        let (status, _, _) = http(std::net::SocketAddr::from(([127, 0, 0, 1], port)), &raw).await;
        server.abort();
        assert_eq!(status, 200);
        assert!(actors.lock().unwrap()[0].modules.is_empty());
    }

    async fn serve_create(
        environment: PublicationEnvironment,
    ) -> (
        u16,
        tokio::task::JoinHandle<()>,
        Arc<Mutex<u32>>,
        Arc<Mutex<Vec<String>>>,
    ) {
        let writes = Arc::new(Mutex::new(0));
        let stored = Arc::new(Mutex::new(Vec::new()));
        let probe = Probe::new(writes.clone(), stored.clone());
        let (port, server) = serve_probe_with(
            probe,
            Files(stored.clone()),
            Arc::new(ManageProbe::new(Ok(true))),
            environment,
        )
        .await;
        (port, server, writes, stored)
    }

    const DISABLED_BODY: &str =
        "{\"error\":{\"code\":\"ATTACHMENTS_DISABLED\",\"message\":\"The attachment platform is not enabled for this release.\"}}";

    #[tokio::test]
    async fn get_v2_disabled_returns_404_before_probe_and_list() {
        let (port, server, lists, calls, _) = serve_manage(Ok(true), env(&[])).await;
        let (status, raw, _) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &get("acme.jesadakorn.com", QUERY),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(body_text(&raw), DISABLED_BODY);
        assert_eq!(*calls.lock().unwrap(), 0);
        assert!(lists.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn post_v2_disabled_returns_404_without_writing() {
        let (port, server, writes, stored) = serve_create(env(&[])).await;
        let (status, raw, _) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &post(
                "acme.jesadakorn.com",
                "https://acme.jesadakorn.com",
                "key-00000001",
                &body(),
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(body_text(&raw), DISABLED_BODY);
        assert_eq!(*writes.lock().unwrap(), 0);
        assert!(stored.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn post_freeze_returns_503_publication_literal_before_source_read() {
        let (port, server, writes, stored) = serve_create(env(&[
            ("ERPX_ATTACHMENTS_V2", "true"),
            ("ERPX_ATTACHMENT_UPLOAD_FREEZE", "true"),
        ]))
        .await;
        let missing = serde_json::json!({
            "sourceLinkId": "link-missing",
            "targetType": "holding_brand",
            "targetId": "acme",
            "altText": "Acme mark",
            "ordinal": 0,
        })
        .to_string();
        let (status, raw, _) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &post(
                "acme.jesadakorn.com",
                "https://acme.jesadakorn.com",
                "key-00000001",
                &missing,
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 503);
        assert_eq!(
            body_text(&raw),
            "{\"error\":{\"code\":\"ATTACHMENT_UPLOAD_FREEZE\",\"message\":\"File intake and publication are briefly paused for storage reconciliation.\"}}"
        );
        assert_eq!(*writes.lock().unwrap(), 0);
        assert!(stored.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn post_publish_denied_returns_403_and_never_writes() {
        let writes = Arc::new(Mutex::new(0));
        let stored = Arc::new(Mutex::new(Vec::new()));
        let manage = ManageProbe::new(Ok(false));
        let calls = manage.calls.clone();
        let (port, server) = serve_probe_with(
            Probe::new(writes.clone(), stored.clone()),
            Files(stored.clone()),
            Arc::new(manage),
            v2_env(),
        )
        .await;
        let (status, raw, response) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &post(
                "acme.jesadakorn.com",
                "https://acme.jesadakorn.com",
                "key-00000001",
                &body(),
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 403);
        assert_eq!(response["error"]["code"], "ATTACHMENT_FORBIDDEN");
        assert_eq!(
            body_text(&raw),
            "{\"error\":{\"code\":\"ATTACHMENT_FORBIDDEN\",\"message\":\"Your current assignment cannot access files for this record.\"}}"
        );
        assert_eq!(*calls.lock().unwrap(), 1);
        assert_eq!(*writes.lock().unwrap(), 0);
        assert!(stored.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn post_source_denial_precedes_target_mismatch() {
        let writes = Arc::new(Mutex::new(0));
        let stored = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe_with(
            Probe::new(writes.clone(), stored.clone()),
            Files(stored.clone()),
            Arc::new(ManageProbe::new(Ok(false))),
            v2_env(),
        )
        .await;
        let mismatched = serde_json::json!({
            "sourceLinkId": "link-1",
            "targetType": "holding_brand",
            "targetId": "other-target",
            "altText": "Acme mark",
            "ordinal": 0,
        })
        .to_string();
        let (status, _, response) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &post(
                "acme.jesadakorn.com",
                "https://acme.jesadakorn.com",
                "key-00000001",
                &mismatched,
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 403);
        assert_eq!(response["error"]["code"], "ATTACHMENT_FORBIDDEN");
        assert_eq!(*writes.lock().unwrap(), 0);
        assert!(stored.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn post_allowed_then_mismatch_returns_422_and_never_writes() {
        let (port, server, writes, stored) = serve_create(v2_env()).await;
        let mismatched = serde_json::json!({
            "sourceLinkId": "link-1",
            "targetType": "holding_brand",
            "targetId": "other-target",
            "altText": "Acme mark",
            "ordinal": 0,
        })
        .to_string();
        let (status, _, response) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &post(
                "acme.jesadakorn.com",
                "https://acme.jesadakorn.com",
                "key-00000001",
                &mismatched,
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 422);
        assert_eq!(response["error"]["code"], "PUBLICATION_TARGET_MISMATCH");
        assert_eq!(*writes.lock().unwrap(), 0);
        assert!(stored.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn post_manage_error_propagates_and_never_writes() {
        let writes = Arc::new(Mutex::new(0));
        let stored = Arc::new(Mutex::new(Vec::new()));
        let failure = BusinessError::new(
            FailureKind::NotFound,
            "ATTACHMENT_TARGET_NOT_FOUND",
            "The selected record was not found.",
        );
        let (port, server) = serve_probe_with(
            Probe::new(writes.clone(), stored.clone()),
            Files(stored.clone()),
            Arc::new(ManageProbe::new(Err(failure))),
            v2_env(),
        )
        .await;
        let (status, raw, response) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &post(
                "acme.jesadakorn.com",
                "https://acme.jesadakorn.com",
                "key-00000001",
                &body(),
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(response["error"]["code"], "ATTACHMENT_TARGET_NOT_FOUND");
        assert_eq!(
            body_text(&raw),
            "{\"error\":{\"code\":\"ATTACHMENT_TARGET_NOT_FOUND\",\"message\":\"The selected record was not found.\"}}"
        );
        assert_eq!(*writes.lock().unwrap(), 0);
        assert!(stored.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn post_v2_off_beats_freeze() {
        let (port, server, writes, stored) =
            serve_create(env(&[("ERPX_ATTACHMENT_UPLOAD_FREEZE", "true")])).await;
        let (status, raw, _) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            &post(
                "acme.jesadakorn.com",
                "https://acme.jesadakorn.com",
                "key-00000001",
                &body(),
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(body_text(&raw), DISABLED_BODY);
        assert_eq!(*writes.lock().unwrap(), 0);
        assert!(stored.lock().unwrap().is_empty());
    }
}
