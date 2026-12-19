//! Native customer-portal attachments HTTP ingress.
//!
//! Transport facts only: exact registered Host/Holding targets and the
//! retired portal-product attachment paths (shared preview, attachment
//! sets/files, link status/content/withdraw, bounded upload). Strict
//! JSON bodies, command keys, origin, preview-only variant and byte
//! bounds mirror the retired Next route; the verified customer session,
//! the Holding binding scope, the source locks and every files-owned
//! read/write (the `RD_FILES_*` SQL) remain composition responsibilities
//! behind [`CustomerPortalAttachmentsBackend`]. This router never
//! resolves a cookie, mints a session or falls back to TypeScript.
use crate::domain::portal_attachments::{
    COMPONENT_KIND, JSON_BODY_LIMIT, MAX_SAFE_INTEGER, PURPOSE_KEY, PortalCreateSetBody,
    PortalReserveFileBody, PortalWithdrawBody, TARGET_TYPE, UPLOAD_MAX_BYTES, encode_uri_component,
    valid_command_key, valid_create_set, valid_portal_attachment_id, valid_reserve_file,
    valid_withdraw_reason,
};
use crate::domain::portal_quick_access::valid_slug;
use erpx_platform_runtime_server::public::http_support::{
    Body, HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, body::to_bytes, header, routing, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type CustomerPortalAttachmentsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// One sanitized preview payload (shared preview or evidence content).
/// The bytes were already read inside the owner's locked unit; this
/// router only frames them.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PortalAttachmentContent {
    pub bytes: Vec<u8>,
    pub media_type: String,
}

pub trait CustomerPortalAttachmentsBackend: Send + Sync {
    fn shared_preview<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        link_id: &'a str,
    ) -> CustomerPortalAttachmentsFuture<'a, PortalAttachmentContent>;

    fn evidence_content<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        link_id: &'a str,
    ) -> CustomerPortalAttachmentsFuture<'a, PortalAttachmentContent>;

    fn sets_metadata<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        target_id: &'a str,
        expected_target_version: Option<i64>,
    ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value>;

    fn link_status<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        link_id: &'a str,
    ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value>;

    fn create_set<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        body: &'a PortalCreateSetBody,
        key: &'a str,
    ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value>;

    /// The reply must carry `uploadIntentId`; the router derives the
    /// upload URL from it exactly like the retired route.
    fn reserve_file<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        set_id: &'a str,
        body: &'a PortalReserveFileBody,
        key: &'a str,
    ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value>;

    fn withdraw<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        link_id: &'a str,
        reason: &'a str,
        key: &'a str,
    ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value>;

    fn upload<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
        upload_id: &'a str,
        content_type: Option<&'a str>,
        bytes: &'a [u8],
    ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value>;
}

pub struct CustomerPortalAttachmentsTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn CustomerPortalAttachmentsBackend>,
}

struct CustomerPortalAttachmentsState {
    targets: BTreeMap<(String, String), CustomerPortalAttachmentsTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_PORTAL_ATTACHMENT_REQUEST_INVALID",
        "Review the customer file request.",
    )
}
fn invalid_json() -> BusinessError {
    BusinessError::invalid("INVALID_JSON", "Invalid JSON.")
}
fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}
fn key_required() -> BusinessError {
    BusinessError::invalid(
        "COMMAND_KEY_REQUIRED",
        "A valid Idempotency-Key is required.",
    )
}
fn purpose_invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_PORTAL_ATTACHMENT_PURPOSE",
        "Choose the customer support evidence area.",
    )
}
fn preview_only() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "CUSTOMER_PORTAL_PREVIEW_ONLY",
        "Customer access is limited to sanitized previews.",
    )
}
fn validation_failed(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}
fn reservation_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PORTAL_RESERVATION_RESULT_REQUIRED",
        "The file reservation result is unavailable.",
    )
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_PORTAL_ATTACHMENT_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn too_large() -> BusinessError {
    BusinessError::invalid(
        "UPLOAD_SIZE",
        "The uploaded bytes exceed the file reservation.",
    )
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
fn body_too_large_response() -> Response {
    (
        StatusCode::PAYLOAD_TOO_LARGE,
        Json(serde_json::json!({"error":{"code":"BODY_TOO_LARGE","message":"Request exceeds 32 KB."}})),
    )
        .into_response()
}
fn json_response(status: StatusCode, value: serde_json::Value) -> Response {
    let mut response = (status, Json(value)).into_response();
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
fn respond(status: StatusCode, result: Result<serde_json::Value, BusinessError>) -> Response {
    match result {
        Ok(data) => json_response(status, serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}
fn content_response(result: Result<PortalAttachmentContent, BusinessError>) -> Response {
    match result {
        Err(error) => error_response(error),
        Ok(content) => {
            let media_type = HeaderValue::try_from(content.media_type.as_str())
                .map_err(|_| reservation_unavailable());
            let media_type = match media_type {
                Ok(value) if !content.media_type.is_empty() => value,
                _ => return error_response(reservation_unavailable()),
            };
            let mut response = (StatusCode::OK, Body::from(content.bytes)).into_response();
            let headers = response.headers_mut();
            headers.insert(header::CONTENT_TYPE, media_type);
            for (name, value) in [
                ("content-disposition", "inline"),
                ("cache-control", "private, no-store"),
                ("x-content-type-options", "nosniff"),
                ("content-security-policy", "sandbox; default-src 'none'"),
                ("accept-ranges", "none"),
            ] {
                headers.insert(
                    HeaderName::from_static(name),
                    HeaderValue::from_static(value),
                );
            }
            response
        }
    }
}
fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
        .transpose()
}
fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}
fn target<'a>(
    state: &'a CustomerPortalAttachmentsState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a CustomerPortalAttachmentsTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
/// The retired route's `sameOrigin`: an absent Origin passes, a present
/// one must be the registered application origin.
fn require_origin_if_present(
    target: &CustomerPortalAttachmentsTarget,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
    if let Some(origin) = unique_header(headers, header::ORIGIN)?
        && origin != target.origin
    {
        return Err(origin_forbidden());
    }
    Ok(())
}
fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let key = unique_header(headers, KEY_HEADER.clone())?
        .filter(|value| valid_command_key(value))
        .ok_or_else(key_required)?;
    Ok(key.to_owned())
}
async fn bounded_json(
    request: Request,
) -> Result<Result<serde_json::Value, BusinessError>, Box<Response>> {
    let bytes = match to_bytes(request.into_body(), JSON_BODY_LIMIT + 1).await {
        Ok(bytes) => bytes,
        Err(_) => return Err(Box::new(body_too_large_response())),
    };
    if bytes.len() > JSON_BODY_LIMIT {
        return Err(Box::new(body_too_large_response()));
    }
    Ok(serde_json::from_slice::<serde_json::Value>(&bytes).map_err(|_| invalid_json()))
}
fn checked_id(id: &str) -> Result<(), BusinessError> {
    if valid_portal_attachment_id(id) {
        Ok(())
    } else {
        Err(missing())
    }
}
fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                decoded.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = |byte: u8| -> Option<u8> {
                    match byte {
                        b'0'..=b'9' => Some(byte - b'0'),
                        b'a'..=b'f' => Some(byte - b'a' + 10),
                        b'A'..=b'F' => Some(byte - b'A' + 10),
                        _ => None,
                    }
                };
                match (hex(bytes[index + 1]), hex(bytes[index + 2])) {
                    (Some(high), Some(low)) => {
                        decoded.push(high * 16 + low);
                        index += 3;
                    }
                    _ => {
                        decoded.push(b'%');
                        index += 1;
                    }
                }
            }
            byte => {
                decoded.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&decoded).into_owned()
}
fn query_param(query: Option<&str>, key: &str) -> Option<String> {
    query?
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(name, _)| percent_decode(name) == key)
        .map(|(_, value)| percent_decode(value))
}

async fn shared_preview(
    State(state): State<Arc<CustomerPortalAttachmentsState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        checked_id(&link_id)?;
        target
            .backend
            .shared_preview(&target.host, &target.holding_slug, &headers, &link_id)
            .await
    }
    .await;
    content_response(result)
}

async fn evidence_content(
    State(state): State<Arc<CustomerPortalAttachmentsState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        checked_id(&link_id)?;
        let variant = query_param(query.as_deref(), "variant").unwrap_or_else(|| "preview".into());
        if variant != "preview" {
            return Err(preview_only());
        }
        target
            .backend
            .evidence_content(&target.host, &target.holding_slug, &headers, &link_id)
            .await
    }
    .await;
    content_response(result)
}

async fn sets_metadata(
    State(state): State<Arc<CustomerPortalAttachmentsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        let query = query.as_deref();
        if query_param(query, "targetType").as_deref() != Some(TARGET_TYPE)
            || query_param(query, "purposeKey").as_deref() != Some(PURPOSE_KEY)
            || query_param(query, "componentKind").as_deref() != Some(COMPONENT_KIND)
        {
            return Err(purpose_invalid());
        }
        let target_id = query_param(query, "targetId").unwrap_or_default();
        let expected = match query_param(query, "expectedTargetVersion") {
            None => None,
            Some(raw) => {
                let version: i64 = raw
                    .parse()
                    .map_err(|_| validation_failed("Invalid customer file set."))?;
                if !(1..=MAX_SAFE_INTEGER).contains(&version) {
                    return Err(validation_failed("Invalid customer file set."));
                }
                Some(version)
            }
        };
        target
            .backend
            .sets_metadata(
                &target.host,
                &target.holding_slug,
                &headers,
                &target_id,
                expected,
            )
            .await
    }
    .await;
    respond(StatusCode::OK, result)
}

async fn link_status(
    State(state): State<Arc<CustomerPortalAttachmentsState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        checked_id(&link_id)?;
        target
            .backend
            .link_status(&target.host, &target.holding_slug, &headers, &link_id)
            .await
    }
    .await;
    respond(StatusCode::OK, result)
}

async fn create_set(
    State(state): State<Arc<CustomerPortalAttachmentsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let target = match target(&state, &headers, &slug).and_then(|found| {
        require_origin_if_present(found, &headers)?;
        Ok(found)
    }) {
        Ok(found) => found,
        Err(error) => return error_response(error),
    };
    let key = match command_key(&headers) {
        Ok(key) => key,
        Err(error) => return error_response(error),
    };
    let value = match bounded_json(request).await {
        Ok(Ok(value)) => value,
        Ok(Err(error)) => return error_response(error),
        Err(response) => return *response,
    };
    let result = async move {
        let body: PortalCreateSetBody = serde_json::from_value(value)
            .map_err(|_| validation_failed("Invalid customer file set."))?;
        if !valid_create_set(&body) {
            return Err(validation_failed("Invalid customer file set."));
        }
        target
            .backend
            .create_set(&target.host, &target.holding_slug, &headers, &body, &key)
            .await
    }
    .await;
    respond(StatusCode::CREATED, result)
}

async fn reserve_file(
    State(state): State<Arc<CustomerPortalAttachmentsState>>,
    Path((slug, set_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let (host, holding_slug, backend) = {
        let found = match target(&state, &headers, &slug).and_then(|found| {
            require_origin_if_present(found, &headers)?;
            Ok(found)
        }) {
            Ok(found) => found,
            Err(error) => return error_response(error),
        };
        (
            found.host.clone(),
            found.holding_slug.clone(),
            found.backend.clone(),
        )
    };
    let key = match command_key(&headers) {
        Ok(key) => key,
        Err(error) => return error_response(error),
    };
    if let Err(error) = checked_id(&set_id) {
        return error_response(error);
    }
    let value = match bounded_json(request).await {
        Ok(Ok(value)) => value,
        Ok(Err(error)) => return error_response(error),
        Err(response) => return *response,
    };
    let result = async move {
        let body: PortalReserveFileBody = serde_json::from_value(value)
            .map_err(|_| validation_failed("Invalid customer file reservation."))?;
        if !valid_reserve_file(&body) {
            return Err(validation_failed("Invalid customer file reservation."));
        }
        let mut reply = backend
            .reserve_file(&host, &holding_slug, &headers, &set_id, &body, &key)
            .await?;
        let object = reply.as_object_mut().ok_or_else(reservation_unavailable)?;
        let upload_intent_id = object
            .get("uploadIntentId")
            .and_then(serde_json::Value::as_str)
            .filter(|value| !value.is_empty())
            .ok_or_else(reservation_unavailable)?
            .to_owned();
        object.insert(
            "uploadUrl".into(),
            serde_json::Value::String(format!(
                "/api/customer-portal/{}/attachments/uploads/{}/content",
                encode_uri_component(&holding_slug),
                encode_uri_component(&upload_intent_id)
            )),
        );
        Ok(reply)
    }
    .await;
    respond(StatusCode::CREATED, result)
}

async fn withdraw(
    State(state): State<Arc<CustomerPortalAttachmentsState>>,
    Path((slug, link_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let (host, holding_slug, backend) = {
        let found = match target(&state, &headers, &slug).and_then(|found| {
            require_origin_if_present(found, &headers)?;
            Ok(found)
        }) {
            Ok(found) => found,
            Err(error) => return error_response(error),
        };
        (
            found.host.clone(),
            found.holding_slug.clone(),
            found.backend.clone(),
        )
    };
    let key = match command_key(&headers) {
        Ok(key) => key,
        Err(error) => return error_response(error),
    };
    if let Err(error) = checked_id(&link_id) {
        return error_response(error);
    }
    let value = match bounded_json(request).await {
        Ok(Ok(value)) => value,
        Ok(Err(error)) => return error_response(error),
        Err(response) => return *response,
    };
    let result = async move {
        let body: PortalWithdrawBody = serde_json::from_value(value)
            .map_err(|_| validation_failed("A withdrawal reason is required."))?;
        let reason = valid_withdraw_reason(&body.reason)
            .ok_or_else(|| validation_failed("A withdrawal reason is required."))?;
        backend
            .withdraw(&host, &holding_slug, &headers, &link_id, &reason, &key)
            .await
    }
    .await;
    respond(StatusCode::OK, result)
}

async fn upload(
    State(state): State<Arc<CustomerPortalAttachmentsState>>,
    Path((slug, upload_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let (host, holding_slug, backend) = {
        let found = match target(&state, &headers, &slug).and_then(|found| {
            require_origin_if_present(found, &headers)?;
            Ok(found)
        }) {
            Ok(found) => found,
            Err(error) => return error_response(error),
        };
        (
            found.host.clone(),
            found.holding_slug.clone(),
            found.backend.clone(),
        )
    };
    if let Err(error) = checked_id(&upload_id) {
        return error_response(error);
    }
    let content_type = match unique_header(&headers, header::CONTENT_TYPE) {
        Ok(value) => value.map(str::to_owned),
        Err(error) => return error_response(error),
    };
    let bytes = match to_bytes(request.into_body(), UPLOAD_MAX_BYTES + 1).await {
        Ok(bytes) if bytes.len() <= UPLOAD_MAX_BYTES => bytes,
        _ => return error_response(too_large()),
    };
    let result = backend
        .upload(
            &host,
            &holding_slug,
            &headers,
            &upload_id,
            content_type.as_deref(),
            &bytes,
        )
        .await;
    respond(StatusCode::ACCEPTED, result)
}

/// Build the owner router for the exact retired portal-product attachment
/// paths. Composition supplies the verified-session/files backend;
/// duplicate or malformed targets are rejected before any route installs.
pub fn customer_portal_attachments_http_router(
    targets: Vec<CustomerPortalAttachmentsTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/customer-portal/{holding_slug}/attachments/shared/{link_id}/content",
            get(shared_preview),
        )
        .route(
            "/api/customer-portal/{holding_slug}/attachments/attachment-sets",
            get(sets_metadata).post(create_set),
        )
        .route(
            "/api/customer-portal/{holding_slug}/attachments/attachment-sets/{set_id}/files",
            routing::post(reserve_file),
        )
        .route(
            "/api/customer-portal/{holding_slug}/attachments/attachment-links/{link_id}/status",
            get(link_status),
        )
        .route(
            "/api/customer-portal/{holding_slug}/attachments/attachment-links/{link_id}/content",
            get(evidence_content),
        )
        .route(
            "/api/customer-portal/{holding_slug}/attachments/attachment-links/{link_id}/withdraw",
            routing::post(withdraw),
        )
        .route(
            "/api/customer-portal/{holding_slug}/attachments/uploads/{upload_id}/content",
            routing::put(upload),
        )
        .with_state(Arc::new(CustomerPortalAttachmentsState {
            targets: configured,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const HOST: &str = "acme.example.test";
    const ORIGIN: &str = "https://acme.example.test";
    const SLUG: &str = "acme";

    #[derive(Default)]
    struct Backend {
        calls: std::sync::Mutex<Vec<String>>,
    }

    impl Backend {
        fn record(&self, call: String) {
            self.calls.lock().unwrap().push(call);
        }
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl CustomerPortalAttachmentsBackend for Backend {
        fn shared_preview<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a HeaderMap,
            link_id: &'a str,
        ) -> CustomerPortalAttachmentsFuture<'a, PortalAttachmentContent> {
            Box::pin(async move {
                self.record(format!("shared:{link_id}"));
                Ok(PortalAttachmentContent {
                    bytes: b"preview-bytes".to_vec(),
                    media_type: "text/plain".into(),
                })
            })
        }
        fn evidence_content<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a HeaderMap,
            link_id: &'a str,
        ) -> CustomerPortalAttachmentsFuture<'a, PortalAttachmentContent> {
            Box::pin(async move {
                self.record(format!("evidence:{link_id}"));
                Ok(PortalAttachmentContent {
                    bytes: b"evidence-bytes".to_vec(),
                    media_type: "application/pdf".into(),
                })
            })
        }
        fn sets_metadata<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a HeaderMap,
            target_id: &'a str,
            expected: Option<i64>,
        ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value> {
            Box::pin(async move {
                self.record(format!("sets:{target_id}:{}", expected.unwrap_or(-1)));
                Ok(serde_json::json!({"sets": []}))
            })
        }
        fn link_status<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a HeaderMap,
            link_id: &'a str,
        ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value> {
            Box::pin(async move {
                self.record(format!("status:{link_id}"));
                Ok(serde_json::json!({"state": "ready"}))
            })
        }
        fn create_set<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a HeaderMap,
            body: &'a PortalCreateSetBody,
            key: &'a str,
        ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value> {
            Box::pin(async move {
                self.record(format!("create:{}:{key}", body.target_id));
                Ok(serde_json::json!({"setId": "set-1"}))
            })
        }
        fn reserve_file<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a HeaderMap,
            set_id: &'a str,
            body: &'a PortalReserveFileBody,
            key: &'a str,
        ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value> {
            Box::pin(async move {
                self.record(format!("reserve:{set_id}:{}:{key}", body.filename));
                Ok(serde_json::json!({"uploadIntentId": "up/1 x"}))
            })
        }
        fn withdraw<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a HeaderMap,
            link_id: &'a str,
            reason: &'a str,
            key: &'a str,
        ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value> {
            Box::pin(async move {
                self.record(format!("withdraw:{link_id}:{reason}:{key}"));
                Ok(serde_json::json!({"withdrawn": true}))
            })
        }
        fn upload<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a HeaderMap,
            upload_id: &'a str,
            content_type: Option<&'a str>,
            bytes: &'a [u8],
        ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value> {
            Box::pin(async move {
                self.record(format!(
                    "upload:{upload_id}:{}:{}",
                    content_type.unwrap_or_default(),
                    String::from_utf8_lossy(bytes)
                ));
                Ok(serde_json::json!({"accepted": true}))
            })
        }
    }

    #[derive(Default)]
    struct FailBackend {
        calls: std::sync::Mutex<Vec<String>>,
        empty_media: bool,
    }

    impl FailBackend {
        fn record(&self, call: String) {
            self.calls.lock().unwrap().push(call);
        }
        fn calls(&self) -> Vec<String> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl CustomerPortalAttachmentsBackend for FailBackend {
        fn shared_preview<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a HeaderMap,
            link_id: &'a str,
        ) -> CustomerPortalAttachmentsFuture<'a, PortalAttachmentContent> {
            Box::pin(async move {
                self.record(format!("shared:{link_id}"));
                if self.empty_media {
                    return Ok(PortalAttachmentContent {
                        bytes: b"preview-bytes".to_vec(),
                        media_type: String::new(),
                    });
                }
                Err(BusinessError::new(
                    FailureKind::NotFound,
                    "CUSTOMER_SHARED_FILE_NOT_FOUND",
                    "Shared file not found.",
                ))
            })
        }
        fn evidence_content<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a HeaderMap,
            link_id: &'a str,
        ) -> CustomerPortalAttachmentsFuture<'a, PortalAttachmentContent> {
            Box::pin(async move {
                self.record(format!("evidence:{link_id}"));
                Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "FILE_UNAVAILABLE",
                    "The shared preview is temporarily unavailable.",
                ))
            })
        }
        fn sets_metadata<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a HeaderMap,
            target_id: &'a str,
            _: Option<i64>,
        ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value> {
            Box::pin(async move {
                self.record(format!("sets:{target_id}"));
                Ok(serde_json::json!({"sets": []}))
            })
        }
        fn link_status<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a HeaderMap,
            link_id: &'a str,
        ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value> {
            Box::pin(async move {
                self.record(format!("status:{link_id}"));
                Ok(serde_json::json!({"state": "ready"}))
            })
        }
        fn create_set<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a HeaderMap,
            _: &'a PortalCreateSetBody,
            _: &'a str,
        ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value> {
            Box::pin(async move {
                self.record("create".into());
                Ok(serde_json::json!({"setId": "set-1"}))
            })
        }
        fn reserve_file<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a HeaderMap,
            _: &'a str,
            _: &'a PortalReserveFileBody,
            _: &'a str,
        ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value> {
            Box::pin(async move {
                self.record("reserve".into());
                Ok(serde_json::json!({"uploadIntentId": "up-1"}))
            })
        }
        fn withdraw<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a HeaderMap,
            _: &'a str,
            _: &'a str,
            _: &'a str,
        ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value> {
            Box::pin(async move {
                self.record("withdraw".into());
                Ok(serde_json::json!({"withdrawn": true}))
            })
        }
        fn upload<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a HeaderMap,
            _: &'a str,
            _: Option<&'a str>,
            _: &'a [u8],
        ) -> CustomerPortalAttachmentsFuture<'a, serde_json::Value> {
            Box::pin(async move {
                self.record("upload".into());
                Ok(serde_json::json!({"accepted": true}))
            })
        }
    }

    fn fail_target(backend: Arc<FailBackend>) -> CustomerPortalAttachmentsTarget {
        CustomerPortalAttachmentsTarget {
            host: HOST.into(),
            holding_slug: SLUG.into(),
            origin: ORIGIN.into(),
            backend,
        }
    }

    fn target(backend: Arc<Backend>) -> CustomerPortalAttachmentsTarget {
        CustomerPortalAttachmentsTarget {
            host: HOST.into(),
            holding_slug: SLUG.into(),
            origin: ORIGIN.into(),
            backend,
        }
    }

    #[test]
    fn router_configuration_fails_closed_on_duplicates_and_bad_targets() {
        let backend = Arc::new(Backend::default());
        let make = |targets: Vec<CustomerPortalAttachmentsTarget>| {
            customer_portal_attachments_http_router(targets)
        };
        assert!(make(vec![target(backend.clone())]).is_ok());
        assert!(make(vec![target(backend.clone()), target(backend.clone())]).is_err());
        assert!(make(vec![]).is_err());
        assert!(
            make(vec![CustomerPortalAttachmentsTarget {
                origin: "http://acme.example.test".into(),
                ..target(backend.clone())
            }])
            .is_err()
        );
        assert!(
            make(vec![CustomerPortalAttachmentsTarget {
                holding_slug: "Bad".into(),
                ..target(backend)
            }])
            .is_err()
        );
    }

    async fn raw(addr: std::net::SocketAddr, request: String) -> String {
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        stream.write_all(request.as_bytes()).await.expect("write");
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.expect("read");
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn request(method: &str, path: &str, extra_headers: &str, body: &str) -> String {
        format!(
            "{method} {path} HTTP/1.1\r\nHost: {HOST}\r\n{extra_headers}content-length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn actual_router_serves_attachments_with_retired_guards() {
        let backend = Arc::new(Backend::default());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let addr = listener.local_addr().expect("addr");
        let router =
            customer_portal_attachments_http_router(vec![target(backend.clone())]).expect("router");
        let _server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let base = format!("/api/customer-portal/{SLUG}/attachments");

        let shared = raw(
            addr,
            request("GET", &format!("{base}/shared/link-1/content"), "", ""),
        )
        .await;
        assert!(shared.starts_with("HTTP/1.1 200"), "{shared}");
        assert!(shared.contains("content-type: text/plain"), "{shared}");
        assert!(shared.contains("content-disposition: inline"), "{shared}");
        assert!(
            shared.contains("content-security-policy: sandbox; default-src 'none'"),
            "{shared}"
        );
        assert!(shared.contains("accept-ranges: none"), "{shared}");
        assert!(shared.contains("preview-bytes"), "{shared}");

        let bad_variant = raw(
            addr,
            request(
                "GET",
                &format!("{base}/attachment-links/link-1/content?variant=original"),
                "",
                "",
            ),
        )
        .await;
        assert!(bad_variant.starts_with("HTTP/1.1 403"), "{bad_variant}");
        assert!(
            bad_variant.contains("CUSTOMER_PORTAL_PREVIEW_ONLY"),
            "{bad_variant}"
        );

        let bad_purpose = raw(
            addr,
            request(
                "GET",
                &format!("{base}/attachment-sets?targetType=x&targetId=b-1&purposeKey=customer_support_evidence&componentKind=action"),
                "",
                "",
            ),
        )
        .await;
        assert!(bad_purpose.starts_with("HTTP/1.1 422"), "{bad_purpose}");
        assert!(
            bad_purpose.contains("CUSTOMER_PORTAL_ATTACHMENT_PURPOSE"),
            "{bad_purpose}"
        );

        let sets = raw(
            addr,
            request(
                "GET",
                &format!("{base}/attachment-sets?targetType=customer_access_binding&targetId=b-1&purposeKey=customer_support_evidence&componentKind=action&expectedTargetVersion=3"),
                "",
                "",
            ),
        )
        .await;
        assert!(sets.starts_with("HTTP/1.1 200"), "{sets}");
        assert!(sets.contains(r#""sets":[]"#), "{sets}");

        let status = raw(
            addr,
            request(
                "GET",
                &format!("{base}/attachment-links/link-9/status"),
                "",
                "",
            ),
        )
        .await;
        assert!(status.starts_with("HTTP/1.1 200"), "{status}");
        assert!(status.contains(r#""state":"ready""#), "{status}");

        let create_body = r#"{"targetType":"customer_access_binding","targetId":"b-1","componentKind":"action","purposeKey":"customer_support_evidence","expectedTargetVersion":2}"#;
        let no_key = raw(
            addr,
            request("POST", &format!("{base}/attachment-sets"), "", create_body),
        )
        .await;
        assert!(no_key.starts_with("HTTP/1.1 422"), "{no_key}");
        assert!(no_key.contains("COMMAND_KEY_REQUIRED"), "{no_key}");

        let bad_origin = raw(
            addr,
            request(
                "POST",
                &format!("{base}/attachment-sets"),
                "Origin: https://evil.example.test\r\nIdempotency-Key: cmd-0001\r\n",
                create_body,
            ),
        )
        .await;
        assert!(bad_origin.starts_with("HTTP/1.1 403"), "{bad_origin}");
        assert!(bad_origin.contains("ORIGIN_FORBIDDEN"), "{bad_origin}");

        let bad_json = raw(
            addr,
            request(
                "POST",
                &format!("{base}/attachment-sets"),
                "Idempotency-Key: cmd-0001\r\n",
                "{nope",
            ),
        )
        .await;
        assert!(bad_json.starts_with("HTTP/1.1 422"), "{bad_json}");
        assert!(bad_json.contains("INVALID_JSON"), "{bad_json}");

        let unknown_field = raw(
            addr,
            request(
                "POST",
                &format!("{base}/attachment-sets"),
                "Idempotency-Key: cmd-0001\r\n",
                r#"{"targetType":"customer_access_binding","targetId":"b-1","componentKind":"action","purposeKey":"customer_support_evidence","expectedTargetVersion":2,"extra":1}"#,
            ),
        )
        .await;
        assert!(unknown_field.starts_with("HTTP/1.1 422"), "{unknown_field}");
        assert!(
            unknown_field.contains("VALIDATION_FAILED"),
            "{unknown_field}"
        );

        let created = raw(
            addr,
            request(
                "POST",
                &format!("{base}/attachment-sets"),
                &format!("Origin: {ORIGIN}\r\nIdempotency-Key: cmd-0001\r\n"),
                create_body,
            ),
        )
        .await;
        assert!(created.starts_with("HTTP/1.1 201"), "{created}");
        assert!(created.contains(r#""setId":"set-1""#), "{created}");

        let reserve_body = r#"{"filename":"note.txt","mediaType":"text/plain","bytes":4}"#;
        let reserved = raw(
            addr,
            request(
                "POST",
                &format!("{base}/attachment-sets/set-1/files"),
                "Idempotency-Key: cmd-0002\r\n",
                reserve_body,
            ),
        )
        .await;
        assert!(reserved.starts_with("HTTP/1.1 201"), "{reserved}");
        assert!(
            reserved.contains("/api/customer-portal/acme/attachments/uploads/up%2F1%20x/content"),
            "{reserved}"
        );

        let short_reason = raw(
            addr,
            request(
                "POST",
                &format!("{base}/attachment-links/link-1/withdraw"),
                "Idempotency-Key: cmd-0003\r\n",
                r#"{"reason":"  ab "}"#,
            ),
        )
        .await;
        assert!(short_reason.starts_with("HTTP/1.1 422"), "{short_reason}");
        assert!(short_reason.contains("VALIDATION_FAILED"), "{short_reason}");

        let withdrawn = raw(
            addr,
            request(
                "POST",
                &format!("{base}/attachment-links/link-1/withdraw"),
                "Idempotency-Key: cmd-0003\r\n",
                r#"{"reason":"  duplicate upload "}"#,
            ),
        )
        .await;
        assert!(withdrawn.starts_with("HTTP/1.1 200"), "{withdrawn}");
        assert!(withdrawn.contains(r#""withdrawn":true"#), "{withdrawn}");

        let uploaded = raw(
            addr,
            request(
                "PUT",
                &format!("{base}/uploads/up-1/content"),
                "Content-Type: text/plain\r\n",
                "data",
            ),
        )
        .await;
        assert!(uploaded.starts_with("HTTP/1.1 202"), "{uploaded}");
        assert!(uploaded.contains(r#""accepted":true"#), "{uploaded}");

        let unknown_host = raw(
            addr,
            format!(
                "GET {base}/attachment-links/link-1/status HTTP/1.1\r\nHost: other.example.test\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert!(unknown_host.starts_with("HTTP/1.1 404"), "{unknown_host}");

        assert_eq!(
            backend.calls(),
            vec![
                "shared:link-1".to_owned(),
                "sets:b-1:3".to_owned(),
                "status:link-9".to_owned(),
                "create:b-1:cmd-0001".to_owned(),
                "reserve:set-1:note.txt:cmd-0002".to_owned(),
                "withdraw:link-1:duplicate upload:cmd-0003".to_owned(),
                "upload:up-1:text/plain:data".to_owned(),
            ]
        );
    }

    #[tokio::test]
    async fn list_and_download_error_paths_fail_closed() {
        let backend = Arc::new(FailBackend::default());
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let addr = listener.local_addr().expect("addr");
        let router = customer_portal_attachments_http_router(vec![fail_target(backend.clone())])
            .expect("router");
        let _server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let base = format!("/api/customer-portal/{SLUG}/attachments");

        let shared_missing = raw(
            addr,
            request("GET", &format!("{base}/shared/link-1/content"), "", ""),
        )
        .await;
        assert!(
            shared_missing.starts_with("HTTP/1.1 404"),
            "{shared_missing}"
        );
        assert!(
            shared_missing.contains("CUSTOMER_SHARED_FILE_NOT_FOUND"),
            "{shared_missing}"
        );

        let evidence_down = raw(
            addr,
            request(
                "GET",
                &format!("{base}/attachment-links/link-1/content"),
                "",
                "",
            ),
        )
        .await;
        assert!(evidence_down.starts_with("HTTP/1.1 503"), "{evidence_down}");
        assert!(
            evidence_down.contains("FILE_UNAVAILABLE"),
            "{evidence_down}"
        );

        let calls_before = backend.calls().len();
        let bad_version = raw(
            addr,
            request(
                "GET",
                &format!("{base}/attachment-sets?targetType=customer_access_binding&targetId=b-1&purposeKey=customer_support_evidence&componentKind=action&expectedTargetVersion=0"),
                "",
                "",
            ),
        )
        .await;
        assert!(bad_version.starts_with("HTTP/1.1 422"), "{bad_version}");
        assert!(bad_version.contains("VALIDATION_FAILED"), "{bad_version}");
        assert_eq!(backend.calls().len(), calls_before);

        let overlong_link = "x".repeat(181);
        let overlong = raw(
            addr,
            request(
                "GET",
                &format!("{base}/attachment-links/{overlong_link}/status"),
                "",
                "",
            ),
        )
        .await;
        assert!(overlong.starts_with("HTTP/1.1 404"), "{overlong}");
        assert!(overlong.contains("NOT_FOUND"), "{overlong}");
        assert_eq!(backend.calls().len(), calls_before);

        let oversized = raw(
            addr,
            request(
                "POST",
                &format!("{base}/attachment-sets"),
                "Idempotency-Key: cmd-0001\r\n",
                &"x".repeat(33 * 1024),
            ),
        )
        .await;
        assert!(oversized.starts_with("HTTP/1.1 413"), "{oversized}");
        assert!(oversized.contains("BODY_TOO_LARGE"), "{oversized}");
        assert_eq!(backend.calls().len(), calls_before);

        assert_eq!(backend.calls(), vec!["shared:link-1", "evidence:link-1"]);

        let empty_backend = Arc::new(FailBackend {
            empty_media: true,
            ..Default::default()
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let addr = listener.local_addr().expect("addr");
        let router = customer_portal_attachments_http_router(vec![fail_target(empty_backend)])
            .expect("router");
        let _server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let empty_media = raw(
            addr,
            request("GET", &format!("{base}/shared/link-1/content"), "", ""),
        )
        .await;
        assert!(empty_media.starts_with("HTTP/1.1 503"), "{empty_media}");
        assert!(
            empty_media.contains("PORTAL_RESERVATION_RESULT_REQUIRED"),
            "{empty_media}"
        );
    }
}
