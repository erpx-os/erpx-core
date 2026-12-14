//! Owner-local axum ingress for the bounded Legal portal slice.
//!
//! The list read and the quick-access read/write are mounted by `router`;
//! `router_with_detail` additionally mounts the detail read and
//! `router_with_actions` mounts download, command and upload when their
//! complete port sets are supplied (Files bytes/staging, transactional
//! stores and identifiers stay composition-supplied). The verified actor
//! and Holding binding arrive from composition; this router never resolves
//! a cookie, mints a session or falls back to TypeScript.

use std::{collections::BTreeMap, sync::Arc};

use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, get, header, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

use erpx_platform_runtime_server::public::http_support::body::Body;

use super::application::{
    PortalAuthority, PortalCommandRequest, PortalCommandStore, PortalDetailAudit,
    PortalDetailRequest, PortalDetailSource, PortalDownloadAudit, PortalDownloadRequest,
    PortalDownloadSource, PortalFileBytes, PortalIdentifiers, PortalPreferences,
    PortalPurchasePorts, PortalReadRequest, PortalSaveRequest, PortalSnapshotRequest,
    PortalSnapshotSource, PortalSource, PortalUploadRecoverySource, PortalUploadRequest,
    PortalUploadStage, PortalUploadStore, UnavailablePortalPurchasePorts, portal_command,
    portal_detail, portal_download, portal_list, portal_quick_access_get, portal_quick_access_post,
    portal_snapshot, portal_upload, portal_upload_recovery,
};
use super::domain::{
    BODY_LIMIT, COMMAND_BODY_LIMIT, PortalDetailWire, PortalShareWire, PortalSnapshotWire,
    QuickAccessPreferenceWire, UPLOAD_BODY_LIMIT, UPLOAD_RECOVERY_HEADER, UPLOAD_RECOVERY_VALUE,
    valid_predicate, valid_slug,
};

const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// One registered portal target. `origin` is the exact public origin checked on
/// POST; `context_key` is the Holding binding id used by the preference owner.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalTarget {
    pub host: String,
    pub origin: String,
    pub holding_slug: String,
    pub context_key: String,
}

struct Entry {
    origin: String,
}

struct StateData {
    targets: BTreeMap<(String, String), Entry>,
    predicate: Arc<str>,
    authority: Arc<dyn PortalAuthority>,
    source: Arc<dyn PortalSource>,
    preferences: Arc<dyn PortalPreferences>,
    detail_source: Option<Arc<dyn PortalDetailSource>>,
    detail_audit: Option<Arc<dyn PortalDetailAudit>>,
    download_source: Option<Arc<dyn PortalDownloadSource>>,
    file_bytes: Option<Arc<dyn PortalFileBytes>>,
    download_audit: Option<Arc<dyn PortalDownloadAudit>>,
    command_store: Option<Arc<dyn PortalCommandStore>>,
    upload_stage: Option<Arc<dyn PortalUploadStage>>,
    upload_store: Option<Arc<dyn PortalUploadStore>>,
    upload_recovery: Option<Arc<dyn PortalUploadRecoverySource>>,
    identifiers: Option<Arc<dyn PortalIdentifiers>>,
    snapshot_source: Option<Arc<dyn PortalSnapshotSource>>,
    purchase_ports: Arc<dyn PortalPurchasePorts>,
}

fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn key_required() -> BusinessError {
    invalid("COMMAND_KEY_REQUIRED", "A command key is required.")
}

fn too_large() -> BusinessError {
    invalid("INPUT_TOO_LARGE", "Shorten the content before saving.")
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

fn private_json(value: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(missing());
    }
    first
        .map(|value| value.to_str().map_err(|_| missing()))
        .transpose()
}

fn target<'a>(
    state: &'a StateData,
    headers: &HeaderMap,
    slug: &str,
) -> Result<(String, &'a Entry), BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let entry = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    Ok((host.to_owned(), entry))
}

async fn list(
    State(state): State<Arc<StateData>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result: Result<Vec<PortalShareWire>, BusinessError> = async {
        let (host, _) = target(&state, &headers, &slug)?;
        portal_list(
            state.authority.as_ref(),
            state.source.as_ref(),
            state.predicate.as_ref(),
            PortalReadRequest {
                host: &host,
                holding_slug: &slug,
                headers: &headers,
            },
        )
        .await
    }
    .await;
    match result {
        Ok(rows) => private_json(serde_json::json!({"data": rows})),
        Err(error) => error_response(error),
    }
}

async fn quick_get(
    State(state): State<Arc<StateData>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result: Result<QuickAccessPreferenceWire, BusinessError> = async {
        let (host, _) = target(&state, &headers, &slug)?;
        portal_quick_access_get(
            state.authority.as_ref(),
            state.preferences.as_ref(),
            PortalReadRequest {
                host: &host,
                holding_slug: &slug,
                headers: &headers,
            },
        )
        .await
    }
    .await;
    match result {
        Ok(preference) => private_json(serde_json::json!({"data": preference})),
        Err(error) => error_response(error),
    }
}

async fn quick_post(
    State(state): State<Arc<StateData>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result: Result<QuickAccessPreferenceWire, BusinessError> = async {
        let (host, entry) = target(&state, &headers, &slug)?;
        if unique_header(&headers, header::ORIGIN)? != Some(entry.origin.as_str()) {
            return Err(origin_forbidden());
        }
        let key = unique_header(&headers, KEY_HEADER.clone())?
            .filter(|value| !value.is_empty())
            .ok_or_else(key_required)?;
        let bytes = to_bytes(request.into_body(), BODY_LIMIT + 1)
            .await
            .map_err(|_| too_large())?;
        portal_quick_access_post(
            state.authority.as_ref(),
            state.source.as_ref(),
            state.preferences.as_ref(),
            state.predicate.as_ref(),
            PortalSaveRequest {
                host: &host,
                holding_slug: &slug,
                headers: &headers,
                body: &bytes,
                key,
            },
        )
        .await
    }
    .await;
    match result {
        Ok(preference) => private_json(serde_json::json!({"data": preference})),
        Err(error) => error_response(error),
    }
}

async fn detail(
    State(state): State<Arc<StateData>>,
    Path((slug, share_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result: Result<PortalDetailWire, BusinessError> = async {
        let (host, _) = target(&state, &headers, &slug)?;
        let (Some(source), Some(audit)) = (&state.detail_source, &state.detail_audit) else {
            return Err(BusinessError::new(
                FailureKind::Unavailable,
                "LEGAL_PORTAL_UNAVAILABLE",
                "The native Legal portal is unavailable.",
            ));
        };
        portal_detail(
            state.authority.as_ref(),
            source.as_ref(),
            audit.as_ref(),
            state.predicate.as_ref(),
            PortalDetailRequest {
                host: &host,
                holding_slug: &slug,
                headers: &headers,
                share_id: &share_id,
            },
        )
        .await
    }
    .await;
    match result {
        Ok(detail) => private_json(serde_json::json!({"data": detail})),
        Err(error) => error_response(error),
    }
}

/// The page's optional `?share=` selection. Absent is `None`; a
/// duplicate `share` key is malformed, never first-wins.
fn selected_share(query: Option<&str>) -> Result<Option<String>, BusinessError> {
    let Some(query) = query else {
        return Ok(None);
    };
    let mut selected = None;
    for pair in query.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        if decode_name(key) == "share" {
            if selected.is_some() {
                return Err(missing());
            }
            selected = Some(decode_name(value));
        }
    }
    Ok(selected)
}

async fn snapshot(
    State(state): State<Arc<StateData>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(ToOwned::to_owned);
    let result: Result<PortalSnapshotWire, BusinessError> = async {
        let (host, _) = target(&state, &headers, &slug)?;
        let Some(source) = &state.snapshot_source else {
            return Err(portal_unavailable());
        };
        let selected = selected_share(query.as_deref())?;
        portal_snapshot(
            state.authority.as_ref(),
            state.preferences.as_ref(),
            source.as_ref(),
            state.purchase_ports.as_ref(),
            state.predicate.as_ref(),
            PortalSnapshotRequest {
                host: &host,
                holding_slug: &slug,
                headers: &headers,
                selected_share_id: selected.as_deref(),
            },
        )
        .await
    }
    .await;
    match result {
        Ok(wire) => private_json(serde_json::json!({"data": wire})),
        Err(error) => error_response(error),
    }
}

fn portal_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_PORTAL_UNAVAILABLE",
        "The native Legal portal is unavailable.",
    )
}

/// JS `encodeURIComponent` equivalent for the download filename.
fn encode_filename(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.bytes() {
        let plain = byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            );
        if plain {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// `decodeURIComponent` equivalent for the upload name header; malformed
/// escapes keep the raw header instead of failing the request.
fn decode_name(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(
                std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or(""),
                16,
            )
        {
            decoded.push(byte);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).unwrap_or_else(|_| value.to_owned())
}

async fn download(
    State(state): State<Arc<StateData>>,
    Path((slug, share_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result: Result<super::application::PortalDownloadResult, BusinessError> = async {
        let (host, _) = target(&state, &headers, &slug)?;
        let (Some(source), Some(files), Some(audit)) = (
            &state.download_source,
            &state.file_bytes,
            &state.download_audit,
        ) else {
            return Err(portal_unavailable());
        };
        portal_download(
            state.authority.as_ref(),
            source.as_ref(),
            files.as_ref(),
            audit.as_ref(),
            state.predicate.as_ref(),
            PortalDownloadRequest {
                host: &host,
                holding_slug: &slug,
                headers: &headers,
                share_id: &share_id,
            },
        )
        .await
    }
    .await;
    match result {
        Ok(downloaded) => {
            let disposition = format!(
                "attachment; filename=\"document\"; filename*=UTF-8''{}",
                encode_filename(&downloaded.filename)
            );
            let mut response = (StatusCode::OK, Body::from(downloaded.bytes)).into_response();
            let headers = response.headers_mut();
            if let Ok(value) = HeaderValue::from_str(&downloaded.media_type) {
                headers.insert(header::CONTENT_TYPE, value);
            }
            if let Ok(value) = HeaderValue::from_str(&disposition) {
                headers.insert(header::CONTENT_DISPOSITION, value);
            }
            headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, no-store"),
            );
            headers.insert(
                HeaderName::from_static("x-content-type-options"),
                HeaderValue::from_static("nosniff"),
            );
            response
        }
        Err(error) => error_response(error),
    }
}

async fn command(
    State(state): State<Arc<StateData>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result: Result<serde_json::Value, BusinessError> = async {
        let (host, entry) = target(&state, &headers, &slug)?;
        if unique_header(&headers, header::ORIGIN)? != Some(entry.origin.as_str()) {
            return Err(origin_forbidden());
        }
        let key = unique_header(&headers, KEY_HEADER.clone())?
            .filter(|value| !value.is_empty())
            .ok_or_else(key_required)?;
        let (Some(store), Some(identifiers)) = (&state.command_store, &state.identifiers) else {
            return Err(portal_unavailable());
        };
        let bytes = to_bytes(request.into_body(), COMMAND_BODY_LIMIT + 1)
            .await
            .map_err(|_| too_large())?;
        portal_command(
            state.authority.as_ref(),
            store.as_ref(),
            identifiers.as_ref(),
            state.predicate.as_ref(),
            PortalCommandRequest {
                host: &host,
                holding_slug: &slug,
                headers: &headers,
                body: &bytes,
                key,
            },
        )
        .await
    }
    .await;
    match result {
        Ok(value) => private_json(serde_json::json!({"data": value})),
        Err(error) => error_response(error),
    }
}

async fn upload(
    State(state): State<Arc<StateData>>,
    Path((slug, share_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result: Result<serde_json::Value, BusinessError> = async {
        let (host, entry) = target(&state, &headers, &slug)?;
        if unique_header(&headers, header::ORIGIN)? != Some(entry.origin.as_str()) {
            return Err(origin_forbidden());
        }
        let key = unique_header(&headers, KEY_HEADER.clone())?
            .filter(|value| !value.is_empty())
            .ok_or_else(key_required)?;
        let (Some(source), Some(stage), Some(store), Some(identifiers)) = (
            &state.download_source,
            &state.upload_stage,
            &state.upload_store,
            &state.identifiers,
        ) else {
            return Err(portal_unavailable());
        };
        let name = unique_header(&headers, HeaderName::from_static("x-file-name"))?
            .map(decode_name)
            .unwrap_or_else(|| "Document".to_owned());
        let media_type = unique_header(&headers, header::CONTENT_TYPE)?.unwrap_or("");
        let recovery_requested =
            unique_header(&headers, HeaderName::from_static(UPLOAD_RECOVERY_HEADER))?
                == Some(UPLOAD_RECOVERY_VALUE);
        let bytes = to_bytes(request.into_body(), UPLOAD_BODY_LIMIT + 1)
            .await
            .map_err(|_| too_large())?;
        let outcome = portal_upload(
            state.authority.as_ref(),
            source.as_ref(),
            stage.as_ref(),
            store.as_ref(),
            identifiers.as_ref(),
            state.predicate.as_ref(),
            PortalUploadRequest {
                host: &host,
                holding_slug: &slug,
                headers: &headers,
                share_id: &share_id,
                name: &name,
                media_type,
                body: &bytes,
                key,
            },
        )
        .await;
        // The recovery continuation runs only on its header plus the exact
        // version-conflict failure, exactly like the retired request layer:
        // a proven outcome replaces the error, no proof rethrows it, and a
        // recovery failure propagates. Without the port it fails closed.
        match outcome {
            Err(error) if error.code == "LEGAL_VERSION_CONFLICT" && recovery_requested => {
                let Some(recovery) = &state.upload_recovery else {
                    return Err(error);
                };
                match portal_upload_recovery(
                    state.authority.as_ref(),
                    source.as_ref(),
                    recovery.as_ref(),
                    state.predicate.as_ref(),
                    PortalUploadRequest {
                        host: &host,
                        holding_slug: &slug,
                        headers: &headers,
                        share_id: &share_id,
                        name: &name,
                        media_type,
                        body: &bytes,
                        key,
                    },
                )
                .await
                {
                    Ok(Some(wire)) => serde_json::to_value(&wire).map_err(|_| portal_unavailable()),
                    Ok(None) => Err(error),
                    Err(recovery_error) => Err(recovery_error),
                }
            }
            other => other,
        }
    }
    .await;
    match result {
        Ok(value) => private_json(serde_json::json!({"data": value})),
        Err(error) => error_response(error),
    }
}

/// Ports for the download/command/upload continuations. Each route is
/// installed only when its full port set is present; a partial set never
/// serves a half-owned continuation. The upload-recovery port does not gate
/// the upload route (W73): it only enables the `status-v1` continuation on
/// a version conflict, and without it that conflict is rethrown unchanged.
#[derive(Default)]
pub struct PortalActionPorts {
    pub download_source: Option<Arc<dyn PortalDownloadSource>>,
    pub file_bytes: Option<Arc<dyn PortalFileBytes>>,
    pub download_audit: Option<Arc<dyn PortalDownloadAudit>>,
    pub command_store: Option<Arc<dyn PortalCommandStore>>,
    pub upload_stage: Option<Arc<dyn PortalUploadStage>>,
    pub upload_store: Option<Arc<dyn PortalUploadStore>>,
    pub upload_recovery: Option<Arc<dyn PortalUploadRecoverySource>>,
    pub identifiers: Option<Arc<dyn PortalIdentifiers>>,
}

/// Build the bounded native router. Composition supplies verified authority,
/// the share reader and the existing preference owner; duplicate or malformed
/// targets are rejected before any route is installed.
pub fn router(
    targets: Vec<PortalTarget>,
    predicate: impl AsRef<str>,
    authority: Arc<dyn PortalAuthority>,
    source: Arc<dyn PortalSource>,
    preferences: Arc<dyn PortalPreferences>,
) -> Result<Router, BusinessError> {
    if !valid_predicate(predicate.as_ref()) {
        return Err(invalid(
            "LEGAL_PORTAL_CONFIG_INVALID",
            "Use the verified unenforced purchase predicate.",
        ));
    }
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.origin.is_empty()
            || target.context_key.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host, target.holding_slug),
                    Entry {
                        origin: target.origin,
                    },
                )
                .is_some()
        {
            return Err(invalid(
                "LEGAL_PORTAL_CONFIG_INVALID",
                "Use exact distinct registered portal targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(invalid(
            "LEGAL_PORTAL_CONFIG_INVALID",
            "Use exact distinct registered portal targets.",
        ));
    }
    Ok(build(
        configured,
        predicate.as_ref(),
        authority,
        source,
        preferences,
        None,
        None,
        PortalActionPorts::default(),
        None,
        Arc::new(UnavailablePortalPurchasePorts),
    ))
}

/// The bounded router plus the one-segment detail read. Composition supplies
/// the detail reader and the `portal.view` audit write; without them the
/// detail route is not installed at all, never silently unaudited.
#[allow(clippy::too_many_arguments)]
pub fn router_with_detail(
    targets: Vec<PortalTarget>,
    predicate: impl AsRef<str>,
    authority: Arc<dyn PortalAuthority>,
    source: Arc<dyn PortalSource>,
    preferences: Arc<dyn PortalPreferences>,
    detail_source: Arc<dyn PortalDetailSource>,
    detail_audit: Arc<dyn PortalDetailAudit>,
) -> Result<Router, BusinessError> {
    if !valid_predicate(predicate.as_ref()) {
        return Err(invalid(
            "LEGAL_PORTAL_CONFIG_INVALID",
            "Use the verified unenforced purchase predicate.",
        ));
    }
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.origin.is_empty()
            || target.context_key.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host, target.holding_slug),
                    Entry {
                        origin: target.origin,
                    },
                )
                .is_some()
        {
            return Err(invalid(
                "LEGAL_PORTAL_CONFIG_INVALID",
                "Use exact distinct registered portal targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(invalid(
            "LEGAL_PORTAL_CONFIG_INVALID",
            "Use exact distinct registered portal targets.",
        ));
    }
    Ok(build(
        configured,
        predicate.as_ref(),
        authority,
        source,
        preferences,
        Some(detail_source),
        Some(detail_audit),
        PortalActionPorts::default(),
        None,
        Arc::new(UnavailablePortalPurchasePorts),
    ))
}

/// The bounded router plus detail and whichever action continuations carry
/// their full port set: download (source + Files bytes + audit), command
/// (store + identifiers) and upload (source + stage + store + identifiers).
/// A route without its complete set is not installed, never half-served.
#[allow(clippy::too_many_arguments)]
pub fn router_with_actions(
    targets: Vec<PortalTarget>,
    predicate: impl AsRef<str>,
    authority: Arc<dyn PortalAuthority>,
    source: Arc<dyn PortalSource>,
    preferences: Arc<dyn PortalPreferences>,
    detail_source: Arc<dyn PortalDetailSource>,
    detail_audit: Arc<dyn PortalDetailAudit>,
    actions: PortalActionPorts,
) -> Result<Router, BusinessError> {
    if !valid_predicate(predicate.as_ref()) {
        return Err(invalid(
            "LEGAL_PORTAL_CONFIG_INVALID",
            "Use the verified unenforced purchase predicate.",
        ));
    }
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.origin.is_empty()
            || target.context_key.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host, target.holding_slug),
                    Entry {
                        origin: target.origin,
                    },
                )
                .is_some()
        {
            return Err(invalid(
                "LEGAL_PORTAL_CONFIG_INVALID",
                "Use exact distinct registered portal targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(invalid(
            "LEGAL_PORTAL_CONFIG_INVALID",
            "Use exact distinct registered portal targets.",
        ));
    }
    Ok(build(
        configured,
        predicate.as_ref(),
        authority,
        source,
        preferences,
        Some(detail_source),
        Some(detail_audit),
        actions,
        None,
        Arc::new(UnavailablePortalPurchasePorts),
    ))
}

/// The bounded router plus detail and the atomic presentation
/// snapshot (`GET .../{holdingSlug}/presentation-snapshot?share=`).
/// Composition supplies the snapshot transaction source and the
/// purchase ports resolving its enforcement mode; without them the
/// snapshot route is not installed, never half-served.
#[allow(clippy::too_many_arguments)]
pub fn router_with_snapshot(
    targets: Vec<PortalTarget>,
    predicate: impl AsRef<str>,
    authority: Arc<dyn PortalAuthority>,
    source: Arc<dyn PortalSource>,
    preferences: Arc<dyn PortalPreferences>,
    detail_source: Arc<dyn PortalDetailSource>,
    detail_audit: Arc<dyn PortalDetailAudit>,
    snapshot_source: Arc<dyn PortalSnapshotSource>,
    purchase_ports: Arc<dyn PortalPurchasePorts>,
    actions: PortalActionPorts,
) -> Result<Router, BusinessError> {
    if !valid_predicate(predicate.as_ref()) {
        return Err(invalid(
            "LEGAL_PORTAL_CONFIG_INVALID",
            "Use the verified unenforced purchase predicate.",
        ));
    }
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.origin.is_empty()
            || target.context_key.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host, target.holding_slug),
                    Entry {
                        origin: target.origin,
                    },
                )
                .is_some()
        {
            return Err(invalid(
                "LEGAL_PORTAL_CONFIG_INVALID",
                "Use exact distinct registered portal targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(invalid(
            "LEGAL_PORTAL_CONFIG_INVALID",
            "Use exact distinct registered portal targets.",
        ));
    }
    Ok(build(
        configured,
        predicate.as_ref(),
        authority,
        source,
        preferences,
        Some(detail_source),
        Some(detail_audit),
        actions,
        Some(snapshot_source),
        purchase_ports,
    ))
}

#[allow(clippy::too_many_arguments)]
fn build(
    configured: BTreeMap<(String, String), Entry>,
    predicate: &str,
    authority: Arc<dyn PortalAuthority>,
    source: Arc<dyn PortalSource>,
    preferences: Arc<dyn PortalPreferences>,
    detail_source: Option<Arc<dyn PortalDetailSource>>,
    detail_audit: Option<Arc<dyn PortalDetailAudit>>,
    actions: PortalActionPorts,
    snapshot_source: Option<Arc<dyn PortalSnapshotSource>>,
    purchase_ports: Arc<dyn PortalPurchasePorts>,
) -> Router {
    let download_ready = actions.download_source.is_some()
        && actions.file_bytes.is_some()
        && actions.download_audit.is_some();
    let command_ready = actions.command_store.is_some() && actions.identifiers.is_some();
    let upload_ready = actions.download_source.is_some()
        && actions.upload_stage.is_some()
        && actions.upload_store.is_some()
        && actions.identifiers.is_some();
    let mut router = Router::new()
        .route("/api/legal-portal/{holding_slug}", get(list))
        .route(
            "/api/legal-portal/{holding_slug}/quick-access",
            get(quick_get).post(quick_post),
        );
    if detail_source.is_some() {
        router = router.route("/api/legal-portal/{holding_slug}/{share_id}", get(detail));
    }
    if snapshot_source.is_some() {
        router = router.route(
            "/api/legal-portal/{holding_slug}/presentation-snapshot",
            get(snapshot),
        );
    }
    if download_ready {
        router = router.route(
            "/api/legal-portal/{holding_slug}/{share_id}/download",
            get(download),
        );
    }
    if command_ready {
        router = router.route("/api/legal-portal/{holding_slug}", post(command));
    }
    if upload_ready {
        router = router.route(
            "/api/legal-portal/{holding_slug}/{share_id}/upload",
            post(upload),
        );
    }
    router.with_state(Arc::new(StateData {
        targets: configured,
        predicate: Arc::from(predicate),
        authority,
        source,
        preferences,
        detail_source,
        detail_audit,
        download_source: actions.download_source,
        file_bytes: actions.file_bytes,
        download_audit: actions.download_audit,
        command_store: actions.command_store,
        upload_stage: actions.upload_stage,
        upload_store: actions.upload_store,
        upload_recovery: actions.upload_recovery,
        identifiers: actions.identifiers,
        snapshot_source,
        purchase_ports,
    }))
}

#[cfg(test)]
mod tests {
    use super::super::application::{
        PortalActor, PortalFuture, PortalSaveInput, PortalVerified, PortalVerifyRequest,
    };
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::Mutex;

    struct Authority;
    impl PortalAuthority for Authority {
        fn verify<'a>(&'a self, _: PortalVerifyRequest<'a>) -> PortalFuture<'a, PortalVerified> {
            Box::pin(async move {
                Ok(PortalVerified {
                    actor: PortalActor {
                        user_id: "u1".into(),
                        email: "reader@example.test".into(),
                        session_id: "s1".into(),
                    },
                    context_key: "holding-1".into(),
                    audience: None,
                    environment: None,
                })
            })
        }
    }

    struct Source;
    impl PortalSource for Source {
        fn shares<'a>(
            &'a self,
            _: &'a PortalActor,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Vec<PortalShareWire>> {
            Box::pin(async move {
                Ok(vec![PortalShareWire {
                    id: "s1".into(),
                    document_id: "d1".into(),
                    expires_at: 9,
                    user_id: None,
                    name: "Name".into(),
                    version: 1,
                    checksum: "sum".into(),
                }])
            })
        }
    }

    #[derive(Default)]
    struct Preferences {
        saved: Mutex<Vec<PortalSaveInput>>,
    }
    impl PortalPreferences for Preferences {
        fn read<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, QuickAccessPreferenceWire> {
            Box::pin(async move {
                Ok(QuickAccessPreferenceWire {
                    pinned_ids: None,
                    version: 2,
                })
            })
        }
        fn save<'a>(
            &'a self,
            input: &'a PortalSaveInput,
        ) -> PortalFuture<'a, QuickAccessPreferenceWire> {
            self.saved.lock().unwrap().push(input.clone());
            let version = input.expected_version + 1;
            Box::pin(async move {
                Ok(QuickAccessPreferenceWire {
                    pinned_ids: input.pinned_ids.clone(),
                    version,
                })
            })
        }
    }

    fn state(preferences: Arc<dyn PortalPreferences>) -> Arc<StateData> {
        Arc::new(StateData {
            targets: BTreeMap::from([(
                ("legal.example.test".to_owned(), "acme".to_owned()),
                Entry {
                    origin: "https://legal.example.test".to_owned(),
                },
            )]),
            predicate: Arc::from("TRUE"),
            authority: Arc::new(Authority),
            source: Arc::new(Source),
            preferences,
            detail_source: None,
            detail_audit: None,
            download_source: None,
            file_bytes: None,
            download_audit: None,
            command_store: None,
            upload_stage: None,
            upload_store: None,
            upload_recovery: None,
            identifiers: None,
            snapshot_source: None,
            purchase_ports: Arc::new(UnavailablePortalPurchasePorts),
        })
    }

    struct DetailSource;
    impl PortalDetailSource for DetailSource {
        fn share<'a>(
            &'a self,
            _: &'a super::super::application::PortalActor,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Option<super::super::domain::PortalShareFactsWire>> {
            Box::pin(async move {
                Ok(Some(super::super::domain::PortalShareFactsWire {
                    id: "s1".into(),
                    item_id: "i1".into(),
                    document_id: "d1".into(),
                    company_id: "c1".into(),
                    kind: "standard".into(),
                }))
            })
        }
        fn retention_frozen<'a>(&'a self, _: &'a str, _: &'a str) -> PortalFuture<'a, bool> {
            Box::pin(async move { Ok(false) })
        }
        fn document_summary<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Option<serde_json::Value>> {
            Box::pin(async move { Ok(Some(serde_json::json!({"id":"d1"}))) })
        }
        fn comments<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Vec<serde_json::Value>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn envelopes<'a>(
            &'a self,
            _: &'a super::super::application::PortalActor,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Vec<serde_json::Value>> {
            Box::pin(async move { Ok(vec![]) })
        }
        fn billing<'a>(
            &'a self,
            _: &'a super::super::application::PortalActor,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Vec<serde_json::Value>> {
            Box::pin(async move { Ok(vec![]) })
        }
    }

    #[derive(Default)]
    struct Audit {
        seen: Mutex<Vec<super::super::application::PortalViewFacts>>,
    }
    impl PortalDetailAudit for Audit {
        fn record_view<'a>(
            &'a self,
            facts: &'a super::super::application::PortalViewFacts,
        ) -> PortalFuture<'a, ()> {
            self.seen.lock().unwrap().push(facts.clone());
            Box::pin(async move { Ok(()) })
        }
    }

    fn detail_state() -> (Arc<StateData>, Arc<Audit>) {
        let audit = Arc::new(Audit::default());
        let dynamic_audit: Arc<dyn PortalDetailAudit> = audit.clone();
        (
            Arc::new(StateData {
                targets: BTreeMap::from([(
                    ("legal.example.test".to_owned(), "acme".to_owned()),
                    Entry {
                        origin: "https://legal.example.test".to_owned(),
                    },
                )]),
                predicate: Arc::from("TRUE"),
                authority: Arc::new(Authority),
                source: Arc::new(Source),
                preferences: Arc::new(Preferences::default()),
                detail_source: Some(Arc::new(DetailSource)),
                detail_audit: Some(dynamic_audit),
                download_source: None,
                file_bytes: None,
                download_audit: None,
                command_store: None,
                upload_stage: None,
                upload_store: None,
                upload_recovery: None,
                identifiers: None,
                snapshot_source: None,
                purchase_ports: Arc::new(UnavailablePortalPurchasePorts),
            }),
            audit,
        )
    }

    fn request(
        method: &str,
        origin: Option<&str>,
        key: Option<&str>,
        body: &'static [u8],
    ) -> Request {
        let mut builder = Request::builder()
            .method(method)
            .header(header::HOST, "legal.example.test");
        if let Some(origin) = origin {
            builder = builder.header(header::ORIGIN, origin);
        }
        if let Some(key) = key {
            builder = builder.header(KEY_HEADER.clone(), key);
        }
        builder.body(Body::from(body.to_vec())).expect("request")
    }

    #[test]
    fn router_configuration_is_fail_closed() {
        let pref: Arc<dyn PortalPreferences> = Arc::new(Preferences::default());
        let target = PortalTarget {
            host: "legal.example.test".into(),
            origin: "https://legal.example.test".into(),
            holding_slug: "acme".into(),
            context_key: "holding-1".into(),
        };
        assert!(
            router(
                vec![target.clone()],
                "TRUE",
                Arc::new(Authority),
                Arc::new(Source),
                pref.clone()
            )
            .is_ok()
        );
        for (targets, predicate) in [
            (vec![], "TRUE"),
            (vec![target.clone()], "TRUE OR 1=1"),
            (vec![target.clone(), target.clone()], "TRUE"),
            (
                vec![PortalTarget {
                    holding_slug: "Acme".into(),
                    ..target
                }],
                "TRUE",
            ),
        ] {
            assert_eq!(
                router(
                    targets,
                    predicate,
                    Arc::new(Authority),
                    Arc::new(Source),
                    pref.clone()
                )
                .unwrap_err()
                .code,
                "LEGAL_PORTAL_CONFIG_INVALID"
            );
        }
    }

    #[tokio::test]
    async fn list_emits_the_exact_envelope_and_private_headers() {
        let response = list(
            State(state(Arc::new(Preferences::default()))),
            Path("acme".to_owned()),
            request("GET", None, None, b""),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        let body = to_bytes(response.into_body(), 4096).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"data":[{"id":"s1","document_id":"d1","expires_at":9,"user_id":null,"name":"Name","version":1,"checksum":"sum"}]})
        );
    }

    #[tokio::test]
    async fn quick_access_read_and_write_use_the_retired_shape_and_guards() {
        let preferences = Arc::new(Preferences::default());
        let dynamic: Arc<dyn PortalPreferences> = preferences.clone();
        let shared = state(dynamic);
        let read = quick_get(
            State(shared.clone()),
            Path("acme".to_owned()),
            request("GET", None, None, b""),
        )
        .await;
        assert_eq!(read.status(), StatusCode::OK);
        let body = to_bytes(read.into_body(), 4096).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"data":{"pinnedIds":null,"version":2}})
        );

        let saved = quick_post(
            State(shared.clone()),
            Path("acme".to_owned()),
            request(
                "POST",
                Some("https://legal.example.test"),
                Some("key-1"),
                br#"{"pinnedIds":["share:s1"],"expectedVersion":3}"#,
            ),
        )
        .await;
        assert_eq!(saved.status(), StatusCode::OK);
        let body = to_bytes(saved.into_body(), 4096).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"data":{"pinnedIds":["share:s1"],"version":4}})
        );
        assert_eq!(preferences.saved.lock().unwrap().len(), 1);

        for (origin, key, expected) in [
            (
                Some("https://evil.example.test"),
                Some("key-1"),
                StatusCode::FORBIDDEN,
            ),
            (
                Some("https://legal.example.test"),
                None,
                StatusCode::UNPROCESSABLE_ENTITY,
            ),
        ] {
            let response = quick_post(
                State(shared.clone()),
                Path("acme".to_owned()),
                request(
                    "POST",
                    origin,
                    key,
                    br#"{"pinnedIds":null,"expectedVersion":0}"#,
                ),
            )
            .await;
            assert_eq!(response.status(), expected);
        }
        let unregistered = quick_get(
            State(shared),
            Path("other".to_owned()),
            request("GET", None, None, b""),
        )
        .await;
        assert_eq!(unregistered.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn detail_router_installs_beside_quick_access() {
        let pref: Arc<dyn PortalPreferences> = Arc::new(Preferences::default());
        let target = PortalTarget {
            host: "legal.example.test".into(),
            origin: "https://legal.example.test".into(),
            holding_slug: "acme".into(),
            context_key: "holding-1".into(),
        };
        assert!(
            router_with_detail(
                vec![target.clone()],
                "TRUE",
                Arc::new(Authority),
                Arc::new(Source),
                pref.clone(),
                Arc::new(DetailSource),
                Arc::new(Audit::default()),
            )
            .is_ok()
        );
        assert!(
            router_with_detail(
                vec![target],
                "TRUE OR 1=1",
                Arc::new(Authority),
                Arc::new(Source),
                pref,
                Arc::new(DetailSource),
                Arc::new(Audit::default()),
            )
            .is_err()
        );
    }

    #[tokio::test]
    async fn detail_emits_the_aggregate_envelope_and_audits_the_view() {
        let (shared, audit) = detail_state();
        let response = detail(
            State(shared.clone()),
            Path(("acme".to_owned(), "s1".to_owned())),
            request("GET", None, None, b""),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        let body = to_bytes(response.into_body(), 4096).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"data":{"shareId":"s1","doc":{"id":"d1"},"comments":[],"envelopes":[],"kind":"standard","billing":[]}})
        );
        assert_eq!(audit.seen.lock().unwrap().len(), 1);
        // Unmounted detail fails closed; unregistered targets stay 404.
        let unmounted = detail(
            State(state(Arc::new(Preferences::default()))),
            Path(("acme".to_owned(), "s1".to_owned())),
            request("GET", None, None, b""),
        )
        .await;
        assert_eq!(unmounted.status(), StatusCode::SERVICE_UNAVAILABLE);
        let unregistered = detail(
            State(shared),
            Path(("other".to_owned(), "s1".to_owned())),
            request("GET", None, None, b""),
        )
        .await;
        assert_eq!(unregistered.status(), StatusCode::NOT_FOUND);
    }

    struct SnapshotPortsHttp {
        mode: Option<super::super::domain::PortalEnforcementMode>,
    }

    impl PortalPurchasePorts for SnapshotPortsHttp {
        fn enforcement_mode(&self) -> Option<super::super::domain::PortalEnforcementMode> {
            self.mode
        }
        fn capability_fragment(&self, _: &str, _: &str, _: &str, _: &str) -> Option<String> {
            None
        }
        fn scheduled_fragment(&self, _: &str) -> Option<String> {
            None
        }
    }

    struct SnapshotSourceHttp {
        seen: Mutex<Vec<(Option<String>, bool)>>,
    }

    impl PortalSnapshotSource for SnapshotSourceHttp {
        fn snapshot<'a>(
            &'a self,
            input: &'a super::super::application::PortalSnapshotInput<'a>,
        ) -> PortalFuture<'a, super::super::domain::PortalSnapshotUnitWire> {
            self.seen.lock().unwrap().push((
                input.selected.map(ToOwned::to_owned),
                input.purchase_mode.is_some(),
            ));
            let selected = input.selected.map(ToOwned::to_owned);
            let purchase_mode = input.purchase_mode;
            Box::pin(async move {
                Ok(super::super::domain::PortalSnapshotUnitWire {
                    initial: vec![PortalShareWire {
                        id: "s1".into(),
                        document_id: "d1".into(),
                        expires_at: 9,
                        user_id: None,
                        name: "Name".into(),
                        version: 1,
                        checksum: "sum".into(),
                    }],
                    initial_detail: selected.map(|share_id| {
                        super::super::domain::PortalSnapshotDetailWire {
                            share_id,
                            doc: Some(serde_json::json!({"id":"d1"})),
                            comments: vec![],
                            envelopes: vec![],
                            kind: "contract".into(),
                            billing: vec![],
                            signing_enabled: false,
                            purchase: purchase_mode.map(|_| {
                                super::super::domain::PortalPurchaseWire {
                                    settle_existing: true,
                                    history: true,
                                    revision: "rev-1".into(),
                                }
                            }),
                        }
                    }),
                })
            })
        }
    }

    fn snapshot_state(mode: Option<super::super::domain::PortalEnforcementMode>) -> Arc<StateData> {
        Arc::new(StateData {
            targets: BTreeMap::from([(
                ("legal.example.test".to_owned(), "acme".to_owned()),
                Entry {
                    origin: "https://legal.example.test".to_owned(),
                },
            )]),
            predicate: Arc::from("TRUE"),
            authority: Arc::new(Authority),
            source: Arc::new(Source),
            preferences: Arc::new(Preferences::default()),
            detail_source: None,
            detail_audit: None,
            download_source: None,
            file_bytes: None,
            download_audit: None,
            command_store: None,
            upload_stage: None,
            upload_store: None,
            upload_recovery: None,
            identifiers: None,
            snapshot_source: Some(Arc::new(SnapshotSourceHttp {
                seen: Mutex::new(Vec::new()),
            })),
            purchase_ports: Arc::new(SnapshotPortsHttp { mode }),
        })
    }

    fn snapshot_request(uri: &str) -> Request {
        Request::builder()
            .method("GET")
            .uri(uri)
            .header(header::HOST, "legal.example.test")
            .body(Body::empty())
            .expect("request")
    }

    #[tokio::test]
    async fn snapshot_emits_the_page_unit_with_scope_and_purchase() {
        use sha2::{Digest, Sha256};
        let shared = snapshot_state(Some(super::super::domain::PortalEnforcementMode::Enforced));
        let response = snapshot(
            State(shared.clone()),
            Path("acme".to_owned()),
            snapshot_request("/api/legal-portal/acme/presentation-snapshot?share=s1"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        let body = to_bytes(response.into_body(), 8192).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        let expected_scope = {
            let digest = Sha256::digest(br#"["holding-1","u1","s1"]"#);
            digest
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        };
        assert_eq!(value["data"]["commandScope"], expected_scope);
        assert_eq!(value["data"]["initial"][0]["id"], "s1");
        assert_eq!(value["data"]["initialDetail"]["shareId"], "s1");
        assert_eq!(value["data"]["initialDetail"]["signingEnabled"], false);
        assert_eq!(
            value["data"]["initialDetail"]["purchase"],
            serde_json::json!({"settleExisting":true,"history":true,"revision":"rev-1"})
        );
        assert_eq!(
            value["data"]["preferences"],
            serde_json::json!({"pinnedIds":null,"version":2})
        );
        // No selection omits the detail key entirely.
        let listed = snapshot(
            State(shared),
            Path("acme".to_owned()),
            snapshot_request("/api/legal-portal/acme/presentation-snapshot"),
        )
        .await;
        assert_eq!(listed.status(), StatusCode::OK);
        let body = to_bytes(listed.into_body(), 8192).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert!(value["data"].get("initialDetail").is_none(), "{value}");
    }

    #[tokio::test]
    async fn snapshot_rejects_duplicates_and_unmounted_sources() {
        let shared = snapshot_state(Some(super::super::domain::PortalEnforcementMode::Shadow));
        let duplicate = snapshot(
            State(shared.clone()),
            Path("acme".to_owned()),
            snapshot_request("/api/legal-portal/acme/presentation-snapshot?share=a&share=b"),
        )
        .await;
        assert_eq!(duplicate.status(), StatusCode::NOT_FOUND);
        let unmounted = snapshot(
            State(state(Arc::new(Preferences::default()))),
            Path("acme".to_owned()),
            snapshot_request("/api/legal-portal/acme/presentation-snapshot?share=s1"),
        )
        .await;
        assert_eq!(unmounted.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[test]
    fn snapshot_router_installs_beside_detail() {
        let pref: Arc<dyn PortalPreferences> = Arc::new(Preferences::default());
        let target = PortalTarget {
            host: "legal.example.test".into(),
            origin: "https://legal.example.test".into(),
            holding_slug: "acme".into(),
            context_key: "holding-1".into(),
        };
        let ports: Arc<dyn PortalPurchasePorts> = Arc::new(SnapshotPortsHttp {
            mode: Some(super::super::domain::PortalEnforcementMode::Disabled),
        });
        assert!(
            router_with_snapshot(
                vec![target.clone()],
                "TRUE",
                Arc::new(Authority),
                Arc::new(Source),
                pref.clone(),
                Arc::new(DetailSource),
                Arc::new(Audit::default()),
                Arc::new(SnapshotSourceHttp {
                    seen: Mutex::new(Vec::new()),
                }),
                ports.clone(),
                PortalActionPorts::default(),
            )
            .is_ok()
        );
        assert!(
            router_with_snapshot(
                vec![target],
                "TRUE OR 1=1",
                Arc::new(Authority),
                Arc::new(Source),
                pref,
                Arc::new(DetailSource),
                Arc::new(Audit::default()),
                Arc::new(SnapshotSourceHttp {
                    seen: Mutex::new(Vec::new()),
                }),
                ports,
                PortalActionPorts::default(),
            )
            .is_err()
        );
    }

    struct ActionDownloadSource;
    impl PortalDownloadSource for ActionDownloadSource {
        fn share_full<'a>(
            &'a self,
            _: &'a super::super::application::PortalActor,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Option<super::super::domain::PortalShareFullWire>> {
            Box::pin(async move {
                Ok(Some(super::super::domain::PortalShareFullWire {
                    id: "s1".into(),
                    item_id: "i1".into(),
                    document_id: "d1".into(),
                    company_id: "c1".into(),
                    branch_id: None,
                    department_id: None,
                    item_version: 3,
                    kind: "standard".into(),
                }))
            })
        }
        fn retention_frozen<'a>(&'a self, _: &'a str, _: &'a str) -> PortalFuture<'a, bool> {
            Box::pin(async move { Ok(false) })
        }
        fn document<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Option<super::super::domain::PortalDocumentWire>> {
            Box::pin(async move {
                Ok(Some(super::super::domain::PortalDocumentWire {
                    id: "d1".into(),
                    name: "Draft v1.pdf".into(),
                    object_key: None,
                    attachment_link_id: Some("link-1".into()),
                }))
            })
        }
    }

    struct ActionFiles;
    impl PortalFileBytes for ActionFiles {
        fn read_canonical<'a>(
            &'a self,
            _: &'a super::super::application::PortalFileReadFacts,
        ) -> PortalFuture<'a, super::super::application::PortalFileBytesWire> {
            Box::pin(async move {
                Ok(super::super::application::PortalFileBytesWire {
                    bytes: b"%PDF-bytes".to_vec(),
                    media_type: "application/pdf".into(),
                })
            })
        }
    }

    struct ActionDownloadAudit;
    impl PortalDownloadAudit for ActionDownloadAudit {
        fn record_download<'a>(
            &'a self,
            _: &'a super::super::application::PortalViewFacts,
        ) -> PortalFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
        fn record_denied<'a>(
            &'a self,
            _: &'a super::super::application::PortalDownloadDeniedFacts,
        ) -> PortalFuture<'a, ()> {
            Box::pin(async move { Ok(()) })
        }
    }

    struct ActionCommandStore;
    impl PortalCommandStore for ActionCommandStore {
        fn execute<'a>(
            &'a self,
            input: &'a super::super::application::PortalCommandInput,
        ) -> PortalFuture<'a, serde_json::Value> {
            let id = input.share_id.clone();
            Box::pin(async move { Ok(serde_json::json!({"id": id})) })
        }
    }

    struct ActionStage;
    impl PortalUploadStage for ActionStage {
        fn stage<'a>(
            &'a self,
            input: &'a super::super::application::PortalStageInput<'a>,
        ) -> PortalFuture<'a, super::super::application::StagedPortalAttachment> {
            Box::pin(async move {
                Ok(super::super::application::StagedPortalAttachment {
                    set_id: "set-1".into(),
                    link_id: "link-1".into(),
                    source_id: "source-1".into(),
                    object_key: "k".into(),
                    checksum: "sum".into(),
                    media_type: input.media_type.to_owned(),
                    bytes: 9,
                    expected_target_version: input.item_version,
                })
            })
        }
    }

    struct ConflictUploadStore;
    impl PortalUploadStore for ConflictUploadStore {
        fn receipt<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Option<super::super::application::PortalReceipt>> {
            Box::pin(async move { Ok(None) })
        }
        fn execute<'a>(
            &'a self,
            _: &'a super::super::application::PortalUploadInput,
        ) -> PortalFuture<'a, serde_json::Value> {
            Box::pin(async move {
                Err(BusinessError::new(
                    FailureKind::Conflict,
                    "LEGAL_VERSION_CONFLICT",
                    "The legal record changed while the upload was being scanned. Upload it again.",
                ))
            })
        }
    }

    fn sha256_hex(bytes: &[u8]) -> String {
        use sha2::{Digest, Sha256};
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    struct ActionRecovery {
        expected_target_version: i64,
    }
    impl PortalUploadRecoverySource for ActionRecovery {
        fn receipt_by_key<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Option<super::super::application::PortalRecoveryReceipt>> {
            Box::pin(async move { Ok(None) })
        }
        fn stage_source<'a>(
            &'a self,
            _: &'a super::super::application::PortalRecoveryStageFacts,
        ) -> PortalFuture<'a, Option<super::super::domain::PortalRecoveryStageWire>> {
            let expected = self.expected_target_version;
            Box::pin(async move {
                Ok(Some(super::super::domain::PortalRecoveryStageWire {
                    scope_matches: 1,
                    recovery_draft: 1,
                    checksum_sha256: sha256_hex(b"%PDF-1.7"),
                    media_type: "application/pdf".into(),
                    bytes: 8,
                    expected_target_version: Some(expected),
                    image: Some("img".into()),
                }))
            })
        }
    }

    struct ActionUploadStore;
    impl PortalUploadStore for ActionUploadStore {
        fn receipt<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> PortalFuture<'a, Option<super::super::application::PortalReceipt>> {
            Box::pin(async move { Ok(None) })
        }
        fn execute<'a>(
            &'a self,
            input: &'a super::super::application::PortalUploadInput,
        ) -> PortalFuture<'a, serde_json::Value> {
            let id = input.key.clone();
            Box::pin(async move { Ok(serde_json::json!({"id": id})) })
        }
    }

    struct ActionIds;
    impl PortalIdentifiers for ActionIds {
        fn next(&self) -> String {
            "id-1".into()
        }
    }

    fn action_ports() -> PortalActionPorts {
        PortalActionPorts {
            download_source: Some(Arc::new(ActionDownloadSource)),
            file_bytes: Some(Arc::new(ActionFiles)),
            download_audit: Some(Arc::new(ActionDownloadAudit)),
            command_store: Some(Arc::new(ActionCommandStore)),
            upload_stage: Some(Arc::new(ActionStage)),
            upload_store: Some(Arc::new(ActionUploadStore)),
            upload_recovery: None,
            identifiers: Some(Arc::new(ActionIds)),
        }
    }

    fn action_state() -> Arc<StateData> {
        Arc::new(StateData {
            targets: BTreeMap::from([(
                ("legal.example.test".to_owned(), "acme".to_owned()),
                Entry {
                    origin: "https://legal.example.test".to_owned(),
                },
            )]),
            predicate: Arc::from("TRUE"),
            authority: Arc::new(Authority),
            source: Arc::new(Source),
            preferences: Arc::new(Preferences::default()),
            detail_source: None,
            detail_audit: None,
            download_source: Some(Arc::new(ActionDownloadSource)),
            file_bytes: Some(Arc::new(ActionFiles)),
            download_audit: Some(Arc::new(ActionDownloadAudit)),
            command_store: Some(Arc::new(ActionCommandStore)),
            upload_stage: Some(Arc::new(ActionStage)),
            upload_store: Some(Arc::new(ActionUploadStore)),
            upload_recovery: None,
            identifiers: Some(Arc::new(ActionIds)),
            snapshot_source: None,
            purchase_ports: Arc::new(UnavailablePortalPurchasePorts),
        })
    }

    fn conflict_state(
        upload_recovery: Option<Arc<dyn PortalUploadRecoverySource>>,
    ) -> Arc<StateData> {
        Arc::new(StateData {
            targets: BTreeMap::from([(
                ("legal.example.test".to_owned(), "acme".to_owned()),
                Entry {
                    origin: "https://legal.example.test".to_owned(),
                },
            )]),
            predicate: Arc::from("TRUE"),
            authority: Arc::new(Authority),
            source: Arc::new(Source),
            preferences: Arc::new(Preferences::default()),
            detail_source: None,
            detail_audit: None,
            download_source: Some(Arc::new(ActionDownloadSource)),
            file_bytes: None,
            download_audit: None,
            command_store: None,
            upload_stage: Some(Arc::new(ActionStage)),
            upload_store: Some(Arc::new(ConflictUploadStore)),
            upload_recovery,
            identifiers: Some(Arc::new(ActionIds)),
            snapshot_source: None,
            purchase_ports: Arc::new(UnavailablePortalPurchasePorts),
        })
    }

    const ACTION_KEY: &str = "123e4567-e89b-12d3-a456-426614174000";

    fn action_request(method: &str, content_type: Option<&str>, body: &'static [u8]) -> Request {
        let mut builder = Request::builder()
            .method(method)
            .header(header::HOST, "legal.example.test")
            .header(header::ORIGIN, "https://legal.example.test")
            .header(KEY_HEADER.clone(), ACTION_KEY)
            .header("x-file-name", "Reply%20v2.pdf");
        if let Some(content_type) = content_type {
            builder = builder.header(header::CONTENT_TYPE, content_type);
        }
        builder.body(Body::from(body.to_vec())).expect("request")
    }

    #[tokio::test]
    async fn download_emits_bytes_with_attachment_headers() {
        let response = download(
            State(action_state()),
            Path(("acme".to_owned(), "s1".to_owned())),
            request("GET", None, None, b""),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let headers = response.headers().clone();
        assert_eq!(
            headers.get(header::CONTENT_TYPE).unwrap(),
            "application/pdf"
        );
        assert_eq!(
            headers.get(header::CONTENT_DISPOSITION).unwrap(),
            "attachment; filename=\"document\"; filename*=UTF-8''Draft%20v1.pdf"
        );
        assert_eq!(
            headers.get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        assert_eq!(headers.get("x-content-type-options").unwrap(), "nosniff");
        let body = to_bytes(response.into_body(), 4096).await.unwrap();
        assert_eq!(body.as_ref(), b"%PDF-bytes");
        // Unmounted actions state (plain router state) fails closed.
        let unmounted = download(
            State(state(Arc::new(Preferences::default()))),
            Path(("acme".to_owned(), "s1".to_owned())),
            request("GET", None, None, b""),
        )
        .await;
        assert_eq!(unmounted.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn command_and_upload_use_origin_key_and_exact_shapes() {
        let shared = action_state();
        let accepted = command(
            State(shared.clone()),
            Path("acme".to_owned()),
            action_request("POST", None, br#"{"shareId":"s1","action":"accept"}"#),
        )
        .await;
        assert_eq!(accepted.status(), StatusCode::OK);
        let body = to_bytes(accepted.into_body(), 4096).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"data":{"id":"s1"}})
        );
        // Signing refusal surfaces from the application layer unchanged.
        let signing = command(
            State(shared.clone()),
            Path("acme".to_owned()),
            action_request("POST", None, br#"{"shareId":"s1","action":"sign"}"#),
        )
        .await;
        assert_eq!(signing.status(), StatusCode::CONFLICT);
        let uploaded = upload(
            State(shared.clone()),
            Path(("acme".to_owned(), "s1".to_owned())),
            action_request("POST", Some("application/pdf"), b"%PDF-1.7"),
        )
        .await;
        assert_eq!(uploaded.status(), StatusCode::OK);
        let body = to_bytes(uploaded.into_body(), 4096).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"data":{"id":ACTION_KEY}})
        );
        // Wrong origin is forbidden before any port runs.
        let mut evil = action_request("POST", None, br#"{"shareId":"s1","action":"accept"}"#);
        evil.headers_mut().insert(
            header::ORIGIN,
            HeaderValue::from_static("https://evil.example.test"),
        );
        let forbidden = command(State(shared.clone()), Path("acme".to_owned()), evil).await;
        assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);
        // Missing key is the retired 422 before the store runs.
        let no_key = Request::builder()
            .method("POST")
            .header(header::HOST, "legal.example.test")
            .header(header::ORIGIN, "https://legal.example.test")
            .body(Body::from(
                br#"{"shareId":"s1","action":"accept"}"#.to_vec(),
            ))
            .expect("request");
        let refused = command(State(shared), Path("acme".to_owned()), no_key).await;
        assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[tokio::test]
    async fn upload_recovery_runs_only_on_header_and_version_conflict() {
        let proven = conflict_state(Some(Arc::new(ActionRecovery {
            expected_target_version: 2,
        })));
        let mut with_header = action_request("POST", Some("application/pdf"), b"%PDF-1.7");
        with_header.headers_mut().insert(
            HeaderName::from_static("x-legal-upload-recovery"),
            HeaderValue::from_static("status-v1"),
        );
        let recovered = upload(
            State(proven.clone()),
            Path(("acme".to_owned(), "s1".to_owned())),
            with_header,
        )
        .await;
        assert_eq!(recovered.status(), StatusCode::OK);
        let body = to_bytes(recovered.into_body(), 4096).await.unwrap();
        let fingerprint = sha256_hex(
            super::super::domain::upload_fingerprint_input(
                "s1",
                "Reply v2.pdf",
                "application/pdf",
                8,
                &sha256_hex(b"%PDF-1.7"),
            )
            .as_bytes(),
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"data":{"uploadOutcome":{"id":ACTION_KEY,"outcome":"not-applied","requestFingerprint":fingerprint}}})
        );
        // Without the header the exact conflict surfaces unchanged.
        let plain = upload(
            State(proven.clone()),
            Path(("acme".to_owned(), "s1".to_owned())),
            action_request("POST", Some("application/pdf"), b"%PDF-1.7"),
        )
        .await;
        assert_eq!(plain.status(), StatusCode::CONFLICT);
        let body = to_bytes(plain.into_body(), 4096).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap()["error"]["code"],
            serde_json::json!("LEGAL_VERSION_CONFLICT")
        );
        // Unproven (draft still bindable) and absent ports both rethrow it.
        for state in [
            conflict_state(Some(Arc::new(ActionRecovery {
                expected_target_version: 3,
            }))),
            conflict_state(None),
        ] {
            let mut request = action_request("POST", Some("application/pdf"), b"%PDF-1.7");
            request.headers_mut().insert(
                HeaderName::from_static("x-legal-upload-recovery"),
                HeaderValue::from_static("status-v1"),
            );
            let refused = upload(
                State(state),
                Path(("acme".to_owned(), "s1".to_owned())),
                request,
            )
            .await;
            assert_eq!(refused.status(), StatusCode::CONFLICT);
            let body = to_bytes(refused.into_body(), 4096).await.unwrap();
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&body).unwrap()["error"]["code"],
                serde_json::json!("LEGAL_VERSION_CONFLICT")
            );
        }
    }

    #[test]
    fn actions_router_installs_only_complete_port_sets() {
        let pref: Arc<dyn PortalPreferences> = Arc::new(Preferences::default());
        let target = PortalTarget {
            host: "legal.example.test".into(),
            origin: "https://legal.example.test".into(),
            holding_slug: "acme".into(),
            context_key: "holding-1".into(),
        };
        assert!(
            router_with_actions(
                vec![target.clone()],
                "TRUE",
                Arc::new(Authority),
                Arc::new(Source),
                pref.clone(),
                Arc::new(DetailSource),
                Arc::new(Audit::default()),
                action_ports(),
            )
            .is_ok()
        );
        assert!(
            router_with_actions(
                vec![target],
                "TRUE",
                Arc::new(Authority),
                Arc::new(Source),
                pref,
                Arc::new(DetailSource),
                Arc::new(Audit::default()),
                PortalActionPorts::default(),
            )
            .is_ok()
        );
    }
}
