//! Owner-local HTTP ingress for native Billing evidence upload/download.
//!
//! Transport facts only: registered Host/Holding target, exact origin,
//! Idempotency-Key (upload), bounded raw body, `x-filename`, content type.
//! Session/authority/serializable Control unit and the byte store are
//! composition backend responsibilities (nearest pattern:
//! `admin_command_http.rs` / `access_event_http.rs`).
use crate::domain::command::request_invalid;
use crate::domain::evidence_transfer::{
    ALLOWED_MIMES, DownloadEvidence, MAX_EVIDENCE_BYTES, UploadEvidence, file_too_large,
    invalid_file,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::Body, body::to_bytes, header, get, post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type BillingEvidenceTransferHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct BillingEvidenceUploadHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub command: UploadEvidence,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct BillingEvidenceUploadHttpResponse {
    pub id: String,
    pub state: String,
    pub http_status: u16,
    pub context: Value,
}

pub struct BillingEvidenceDownloadHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub command: DownloadEvidence,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct BillingEvidenceDownloadHttpResponse {
    pub bytes: Vec<u8>,
    pub mime: String,
    pub filename: String,
}

pub trait BillingEvidenceTransferHttpBackend: Send + Sync {
    fn upload<'a>(
        &'a self,
        request: BillingEvidenceUploadHttpRequest<'a>,
    ) -> BillingEvidenceTransferHttpFuture<'a, BillingEvidenceUploadHttpResponse>;
    fn download<'a>(
        &'a self,
        request: BillingEvidenceDownloadHttpRequest<'a>,
    ) -> BillingEvidenceTransferHttpFuture<'a, BillingEvidenceDownloadHttpResponse>;
}

pub struct BillingEvidenceTransferHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn BillingEvidenceTransferHttpBackend>,
}

pub struct BillingEvidenceTransferHttpState {
    targets: BTreeMap<(String, String), BillingEvidenceTransferHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a BillingEvidenceTransferHttpTarget,
    host: &'a str,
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
    BusinessError::invalid("KEY_REQUIRED", "Upload command key required.")
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    }) || origin
        .strip_prefix("http://127.0.0.1:")
        .is_some_and(|port| {
            !port.is_empty() && port.chars().count() <= 5 && port.bytes().all(|byte| byte.is_ascii_digit())
        })
}

fn secured(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn json_response(status: StatusCode, value: Value) -> Response {
    let mut response = (status, Json(value)).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    secured(response)
}

fn error_response(error: BusinessError) -> Response {
    let status = match error.code {
        "EVIDENCE_NOT_AVAILABLE" => StatusCode::LOCKED,
        "FILE_TOO_LARGE" => StatusCode::PAYLOAD_TOO_LARGE,
        _ => match error.kind {
            FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
            FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
            FailureKind::Forbidden => StatusCode::FORBIDDEN,
            FailureKind::NotFound => StatusCode::NOT_FOUND,
            FailureKind::Conflict => StatusCode::CONFLICT,
            FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
        },
    };
    json_response(
        status,
        json!({"error": {"code": error.code, "message": error.message}}),
    )
}

/// Percent-decode the retained `x-filename` header (`decodeURIComponent`).
fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(request_invalid());
            }
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).map_err(|_| request_invalid())?;
            let byte = u8::from_str_radix(hex, 16).map_err(|_| request_invalid())?;
            out.push(byte);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| request_invalid())
}

fn content_disposition(filename: &str) -> String {
    // Retained TS uses `encodeURIComponent`, whose unescaped set also
    // leaves `! ~ * ' ( )` intact.
    let mut encoded = String::with_capacity(filename.len());
    for byte in filename.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(byte, b'.' | b'-' | b'_' | b'~' | b'!' | b'*' | b'\'' | b'(' | b')')
        {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    format!("attachment; filename*=UTF-8''{encoded}")
}

impl BillingEvidenceTransferHttpState {
    pub fn new(targets: Vec<BillingEvidenceTransferHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "BILLING_EVIDENCE_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self { targets: configured })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?.ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        Ok(ParsedTarget { target, host })
    }

    pub async fn upload(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Response {
        match self.upload_inner(headers, holding_slug, query, body).await {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn upload_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        body: &[u8],
    ) -> Result<Response, BusinessError> {
        if query.is_some() {
            return Err(request_invalid());
        }
        let target = self.target(headers, holding_slug)?;
        // Retained TS checks Origin on upload only, never on download.
        if unique_header(headers, "origin")?
            .is_none_or(|value| value != target.target.origin)
        {
            return Err(origin_forbidden());
        }
        let key = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(key_required)?;
        if !(8..=180).contains(&key.chars().count())
            || !key.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'.' | b'-')
            })
        {
            return Err(key_required());
        }
        // Retained TS matches the raw Content-Type exactly (no casing or
        // parameter folding) and bounds `filename.length` in UTF-16 units.
        let mime = unique_header(headers, "content-type")?
            .unwrap_or_default()
            .trim()
            .to_owned();
        let filename_raw = unique_header(headers, "x-filename")?.unwrap_or("evidence");
        let filename = percent_decode(filename_raw)?;
        let filename_units: usize = filename.chars().map(|c| c.len_utf16()).sum();
        if !ALLOWED_MIMES.contains(&mime.as_str()) || filename_units > 200 {
            return Err(invalid_file("Use a PDF, PNG or JPEG up to 10 MiB."));
        }
        if body.len() > MAX_EVIDENCE_BYTES {
            return Err(file_too_large());
        }
        let command = UploadEvidence {
            key: CommandKey::new(key)?,
            mime,
            filename,
            bytes: body.to_vec(),
        };
        command.validate()?;
        let response = target
            .target
            .backend
            .upload(BillingEvidenceUploadHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                command,
                headers,
            })
            .await?;
        let status = StatusCode::from_u16(response.http_status)
            .map_err(|_| request_invalid())?;
        Ok(json_response(
            status,
            json!({
                "data": {"id": response.id, "state": response.state},
                "context": response.context,
            }),
        ))
    }

    pub async fn download(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        evidence_id: &str,
        query: Option<&str>,
    ) -> Response {
        match self.download_inner(headers, holding_slug, evidence_id, query).await {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn download_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        evidence_id: &str,
        query: Option<&str>,
    ) -> Result<Response, BusinessError> {
        if query.is_some() {
            return Err(request_invalid());
        }
        let target = self.target(headers, holding_slug)?;
        let command = DownloadEvidence {
            evidence_id: evidence_id.to_owned(),
        };
        command.validate()?;
        let response = target
            .target
            .backend
            .download(BillingEvidenceDownloadHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                command,
                headers,
            })
            .await?;
        let mut http = Response::new(Body::from(response.bytes));
        *http.status_mut() = StatusCode::OK;
        if let Ok(value) = HeaderValue::from_str(&response.mime) {
            http.headers_mut().insert(header::CONTENT_TYPE, value);
        }
        if let Ok(value) = HeaderValue::from_str(&content_disposition(&response.filename)) {
            http.headers_mut()
                .insert(header::CONTENT_DISPOSITION, value);
        }
        Ok(secured(http))
    }
}

async fn upload_handler(
    State(state): State<Arc<BillingEvidenceTransferHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), MAX_EVIDENCE_BYTES + 1).await {
        Ok(body) => body,
        Err(_) => {
            // Retained TS validates origin/key/mime before the size bound,
            // so an oversize body goes through the same transport checks
            // (only its length is consulted) instead of answering 413 first.
            let oversize = vec![0u8; MAX_EVIDENCE_BYTES + 1];
            return state
                .upload(&headers, &holding_slug, query.as_deref(), &oversize)
                .await;
        }
    };
    state.upload(&headers, &holding_slug, query.as_deref(), &body).await
}

async fn download_handler(
    State(state): State<Arc<BillingEvidenceTransferHttpState>>,
    Path((holding_slug, evidence_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    let headers = request.headers().clone();
    state
        .download(&headers, &holding_slug, &evidence_id, query.as_deref())
        .await
}

pub fn billing_evidence_transfer_router(
    targets: Vec<BillingEvidenceTransferHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(BillingEvidenceTransferHttpState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/billing/evidence",
            post(upload_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/billing/evidence/{evidence_id}",
            get(download_handler),
        )
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Fake {
        seen: Mutex<Vec<String>>,
        upload_error: Mutex<Option<BusinessError>>,
        download_error: Mutex<Option<BusinessError>>,
        download_mime: String,
        download_filename: String,
        upload_status: u16,
        upload_state: String,
    }

    impl Default for Fake {
        fn default() -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                upload_error: Mutex::new(None),
                download_error: Mutex::new(None),
                download_mime: "application/pdf".into(),
                download_filename: "my invoice.pdf".into(),
                upload_status: 202,
                upload_state: "quarantined".into(),
            }
        }
    }

    impl BillingEvidenceTransferHttpBackend for Fake {
        fn upload<'a>(
            &'a self,
            request: BillingEvidenceUploadHttpRequest<'a>,
        ) -> BillingEvidenceTransferHttpFuture<'a, BillingEvidenceUploadHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "upload:{}:{}:{}",
                    request.holding_slug,
                    request.command.mime,
                    request.command.filename
                ));
                if let Some(error) = self.upload_error.lock().unwrap().clone() {
                    return Err(error);
                }
                Ok(BillingEvidenceUploadHttpResponse {
                    id: "ev-1".into(),
                    state: self.upload_state.clone(),
                    http_status: self.upload_status,
                    context: json!({"companyId": "acme-co"}),
                })
            })
        }
        fn download<'a>(
            &'a self,
            request: BillingEvidenceDownloadHttpRequest<'a>,
        ) -> BillingEvidenceTransferHttpFuture<'a, BillingEvidenceDownloadHttpResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "download:{}:{}",
                    request.holding_slug, request.command.evidence_id
                ));
                if let Some(error) = self.download_error.lock().unwrap().clone() {
                    return Err(error);
                }
                Ok(BillingEvidenceDownloadHttpResponse {
                    bytes: vec![1, 2, 3],
                    mime: self.download_mime.clone(),
                    filename: self.download_filename.clone(),
                })
            })
        }
    }

    fn state() -> (BillingEvidenceTransferHttpState, Arc<Fake>) {
        state_with(Arc::new(Fake::default()))
    }

    fn state_with(fake: Arc<Fake>) -> (BillingEvidenceTransferHttpState, Arc<Fake>) {
        let state = BillingEvidenceTransferHttpState::new(vec![BillingEvidenceTransferHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: fake.clone(),
        }])
        .unwrap();
        (state, fake)
    }

    fn headers(origin: Option<&str>, key: Option<&str>, mime: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", "holding.erpxbrowser.test:3102".parse().unwrap());
        if let Some(origin) = origin {
            headers.insert("origin", origin.parse().unwrap());
        }
        if let Some(key) = key {
            headers.insert("idempotency-key", key.parse().unwrap());
        }
        headers.insert("content-type", mime.parse().unwrap());
        headers
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    #[test]
    fn upload_forwards_decoded_filename_and_returns_202() {
        let (state, fake) = state();
        let mut h = headers(Some("http://127.0.0.1:3102"), Some("billing:evidence:1"), "application/pdf");
        h.insert("x-filename", "my%20invoice.pdf".parse().unwrap());
        let response = block_on(state.upload(&h, "acme", None, &[1, 2, 3]));
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["upload:acme:application/pdf:my invoice.pdf"]
        );
    }

    #[test]
    fn upload_rejects_bad_key_mime_and_origin() {
        let (state, fake) = state();
        let no_key = headers(Some("http://127.0.0.1:3102"), None, "application/pdf");
        assert_eq!(
            block_on(state.upload(&no_key, "acme", None, &[1])).status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        let bad_mime = headers(Some("http://127.0.0.1:3102"), Some("billing:evidence:1"), "image/gif");
        assert_eq!(
            block_on(state.upload(&bad_mime, "acme", None, &[1])).status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        let bad_origin = headers(Some("https://evil.example"), Some("billing:evidence:1"), "application/pdf");
        assert_eq!(
            block_on(state.upload(&bad_origin, "acme", None, &[1])).status(),
            StatusCode::FORBIDDEN
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn download_sets_attachment_headers() {
        let (state, fake) = state();
        let h = headers(Some("http://127.0.0.1:3102"), None, "application/pdf");
        let response = block_on(state.download(&h, "acme", "ev-1", None));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get("content-disposition").unwrap(),
            "attachment; filename*=UTF-8''my%20invoice.pdf"
        );
        assert_eq!(
            response.headers().get("cache-control").unwrap(),
            "private, no-store"
        );
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["download:acme:ev-1"]
        );
    }

    #[test]
    fn unknown_target_is_404_and_oversize_is_413() {
        let (state, _fake) = state();
        let h = headers(Some("http://127.0.0.1:3102"), Some("billing:evidence:1"), "application/pdf");
        assert_eq!(
            block_on(state.upload(&h, "other", None, &[1])).status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            block_on(state.download(&h, "other", "ev-1", None)).status(),
            StatusCode::NOT_FOUND
        );
        let big = vec![0u8; MAX_EVIDENCE_BYTES + 1];
        assert_eq!(
            block_on(state.upload(&h, "acme", None, &big)).status(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
    }

    // --- TS contract parity (application/api.ts evidence branch) ---

    fn body_json(response: Response) -> Value {
        let bytes = block_on(to_bytes(response.into_body(), 16 * 1024)).unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    fn assert_error(response: Response, status: StatusCode, code: &str, message: &str) {
        assert_eq!(response.status(), status, "{code}");
        assert_eq!(
            response.headers().get("cache-control").unwrap(),
            "private, no-store"
        );
        let body = body_json(response);
        assert_eq!(
            body,
            json!({"error": {"code": code, "message": message}}),
            "{code}"
        );
    }

    #[test]
    fn upload_success_pins_ts_envelope_and_headers() {
        let (state, _fake) = state();
        let h = headers(Some("http://127.0.0.1:3102"), Some("billing:evidence:1"), "application/pdf");
        let response = block_on(state.upload(&h, "acme", None, &[1, 2, 3]));
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        assert_eq!(
            response.headers().get("content-type").unwrap(),
            "application/json"
        );
        assert_eq!(
            response.headers().get("x-content-type-options").unwrap(),
            "nosniff"
        );
        assert_eq!(
            response.headers().get("referrer-policy").unwrap(),
            "no-referrer"
        );
        // TS success body is exactly `{data:{id,state}}`; native adds the
        // composition `context` alongside it.
        assert_eq!(
            body_json(response),
            json!({
                "data": {"id": "ev-1", "state": "quarantined"},
                "context": {"companyId": "acme-co"},
            })
        );
    }

    #[test]
    fn upload_replay_status_200_passthrough() {
        let fake = Arc::new(Fake { upload_status: 200, upload_state: "available".into(), ..Fake::default() });
        let (state, _fake) = state_with(fake);
        let h = headers(Some("http://127.0.0.1:3102"), Some("billing:evidence:1"), "image/png");
        let response = block_on(state.upload(&h, "acme", None, &[1]));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(body_json(response)["data"]["state"], json!("available"));
    }

    #[test]
    fn upload_transport_errors_pin_ts_codes_and_messages() {
        let (state, fake) = state();
        let ok = headers(Some("http://127.0.0.1:3102"), Some("billing:evidence:1"), "application/pdf");

        assert_error(
            block_on(state.upload(&headers(Some("http://127.0.0.1:3102"), None, "application/pdf"), "acme", None, &[1])),
            StatusCode::UNPROCESSABLE_ENTITY, "KEY_REQUIRED", "Upload command key required.",
        );
        // TS matches Content-Type exactly: casing is not folded.
        assert_error(
            block_on(state.upload(&headers(Some("http://127.0.0.1:3102"), Some("billing:evidence:1"), "Application/PDF"), "acme", None, &[1])),
            StatusCode::UNPROCESSABLE_ENTITY, "INVALID_FILE", "Use a PDF, PNG or JPEG up to 10 MiB.",
        );
        assert_error(
            block_on(state.upload(&headers(Some("https://evil.example"), Some("billing:evidence:1"), "application/pdf"), "acme", None, &[1])),
            StatusCode::FORBIDDEN, "ORIGIN_FORBIDDEN", "Use the application origin.",
        );
        assert_error(
            block_on(state.upload(&ok, "other", None, &[1])),
            StatusCode::NOT_FOUND, "NOT_FOUND", "Not found.",
        );
        assert_error(
            block_on(state.upload(&ok, "acme", Some("holdingId=h001"), &[1])),
            StatusCode::UNPROCESSABLE_ENTITY, "BILLING_REQUEST_INVALID", "Use one bounded Billing request.",
        );
        let big = vec![0u8; MAX_EVIDENCE_BYTES + 1];
        assert_error(
            block_on(state.upload(&ok, "acme", None, &big)),
            StatusCode::PAYLOAD_TOO_LARGE, "FILE_TOO_LARGE", "Maximum 10 MiB.",
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn upload_filename_parity_percent_utf16_and_duplicates() {
        let (state, fake) = state();
        let mut h = headers(Some("http://127.0.0.1:3102"), Some("billing:evidence:1"), "application/pdf");

        // Malformed percent-encoding: TS decodeURIComponent throws; native 422.
        h.insert("x-filename", "%ZZ".parse().unwrap());
        assert_error(
            block_on(state.upload(&h, "acme", None, &[1])),
            StatusCode::UNPROCESSABLE_ENTITY, "BILLING_REQUEST_INVALID", "Use one bounded Billing request.",
        );
        // 101 astral chars = 202 UTF-16 units > TS `length` bound of 200
        // (sent percent-encoded, as clients send `x-filename`).
        let astral = "%F0%9F%98%80".repeat(101);
        h.insert("x-filename", astral.parse().unwrap());
        assert_error(
            block_on(state.upload(&h, "acme", None, &[1])),
            StatusCode::UNPROCESSABLE_ENTITY, "INVALID_FILE", "Use a PDF, PNG or JPEG up to 10 MiB.",
        );
        // Duplicate Idempotency-Key headers are rejected before the backend.
        let mut dup = headers(Some("http://127.0.0.1:3102"), Some("billing:evidence:1"), "application/pdf");
        dup.append("idempotency-key", "billing:evidence:2".parse().unwrap());
        assert_error(
            block_on(state.upload(&dup, "acme", None, &[1])),
            StatusCode::UNPROCESSABLE_ENTITY, "BILLING_REQUEST_INVALID", "Use one bounded Billing request.",
        );
        assert!(fake.seen.lock().unwrap().is_empty());

        // Absent x-filename defaults to the retained TS name `evidence`.
        let bare = headers(Some("http://127.0.0.1:3102"), Some("billing:evidence:1"), "image/jpeg");
        let response = block_on(state.upload(&bare, "acme", None, &[1]));
        assert_eq!(response.status(), StatusCode::ACCEPTED);
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["upload:acme:image/jpeg:evidence"]
        );
    }

    #[test]
    fn download_ignores_origin_and_rejects_query_like_ts() {
        let (state, fake) = state();
        // TS checks Origin on upload only; a foreign Origin still downloads.
        let foreign = headers(Some("https://evil.example"), None, "application/pdf");
        let response = block_on(state.download(&foreign, "acme", "ev-1", None));
        assert_eq!(response.status(), StatusCode::OK);
        assert_error(
            block_on(state.download(&foreign, "acme", "ev-1", Some("holdingId=h001"))),
            StatusCode::UNPROCESSABLE_ENTITY, "BILLING_REQUEST_INVALID", "Use one bounded Billing request.",
        );
        assert_eq!(fake.seen.lock().unwrap().as_slice(), ["download:acme:ev-1"]);
    }

    #[test]
    fn download_headers_pin_encode_uri_component_set() {
        let fake = Arc::new(Fake {
            download_filename: "a'b(1)!*.pdf".into(),
            ..Fake::default()
        });
        let (state, _fake) = state_with(fake);
        let h = headers(None, None, "application/pdf");
        let response = block_on(state.download(&h, "acme", "ev-1", None));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get("content-disposition").unwrap(),
            "attachment; filename*=UTF-8''a'b(1)!*.pdf"
        );
        assert_eq!(
            response.headers().get("content-type").unwrap(),
            "application/pdf"
        );
        assert_eq!(
            response.headers().get("x-content-type-options").unwrap(),
            "nosniff"
        );
        let bytes = block_on(to_bytes(response.into_body(), 16)).unwrap();
        assert_eq!(&bytes[..], &[1, 2, 3]);
    }

    #[test]
    fn backend_errors_pin_ts_status_mapping() {
        use crate::domain::evidence_transfer::{
            attachments_read_only, evidence_account_required, evidence_key_conflict,
            evidence_not_available, evidence_not_found, invalid_file, scanner_unavailable,
        };
        let cases: [(BusinessError, StatusCode); 7] = [
            (evidence_not_available(), StatusCode::LOCKED),
            (evidence_not_found(), StatusCode::NOT_FOUND),
            (evidence_key_conflict(), StatusCode::CONFLICT),
            (evidence_account_required(), StatusCode::CONFLICT),
            (invalid_file("The file contents do not match its type."), StatusCode::UNPROCESSABLE_ENTITY),
            (attachments_read_only(), StatusCode::SERVICE_UNAVAILABLE),
            (scanner_unavailable(), StatusCode::SERVICE_UNAVAILABLE),
        ];
        for (error, status) in cases {
            let fake = Arc::new(Fake {
                download_error: Mutex::new(Some(error.clone())),
                ..Fake::default()
            });
            let (state, _fake) = state_with(fake);
            let h = headers(None, None, "application/pdf");
            let response = block_on(state.download(&h, "acme", "ev-1", None));
            assert_eq!(response.status(), status, "{}", error.code);
            let body = body_json(response);
            assert_eq!(body["error"]["code"], json!(error.code));
            assert_eq!(body["error"]["message"], json!(error.message));
        }
        // Platform-private download denial keeps the retained TS message.
        let (state, _fake) = state_with(Arc::new(Fake {
            download_error: Mutex::new(Some(BusinessError::new(
                FailureKind::Forbidden, "FORBIDDEN", "Evidence is private to Platform billing.",
            ))),
            ..Fake::default()
        }));
        let h = headers(None, None, "application/pdf");
        assert_error(
            block_on(state.download(&h, "acme", "ev-1", None)),
            StatusCode::FORBIDDEN, "FORBIDDEN", "Evidence is private to Platform billing.",
        );
    }

    // --- Router wire parity (raw HTTP against the composed router) ---

    const HOST: &str = "holding.erpxbrowser.test:3102";
    const ORIGIN: &str = "http://127.0.0.1:3102";
    const UPLOAD_ROUTE: &str = "/api/v1/holdings/acme/billing/evidence";
    const DOWNLOAD_ROUTE: &str = "/api/v1/holdings/acme/billing/evidence/ev-1";

    fn exact_error(code: &str, message: &str) -> String {
        format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
    }

    async fn serve_router(fake: Arc<Fake>) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let router = billing_evidence_transfer_router(vec![BillingEvidenceTransferHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend: fake,
        }])
        .unwrap();
        tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        addr
    }

    async fn http_raw(addr: std::net::SocketAddr, raw: &[u8]) -> (u16, String, Vec<u8>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let bytes = tokio::time::timeout(std::time::Duration::from_secs(10), async {
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            bytes
        })
        .await
        .expect("bounded HTTP test exchange");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let head = text.split("\r\n\r\n").next().unwrap_or("").to_lowercase();
        let body = bytes
            .windows(4)
            .position(|window| window == b"\r\n\r\n")
            .map_or_else(Vec::new, |at| bytes[at + 4..].to_vec());
        (status, head, body)
    }

    fn assert_secured(head: &str) {
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert!(head.contains("referrer-policy: no-referrer"), "{head}");
        assert!(head.contains("x-content-type-options: nosniff"), "{head}");
    }

    fn upload_request(
        route: &str,
        origin: Option<&str>,
        key: Option<&str>,
        mime: &str,
        body: &[u8],
    ) -> Vec<u8> {
        let origin = origin.map_or_else(String::new, |value| format!("Origin: {value}\r\n"));
        let key = key.map_or_else(String::new, |value| format!("Idempotency-Key: {value}\r\n"));
        let mut raw = format!(
            "POST {route} HTTP/1.1\r\nHost: {HOST}\r\n{origin}{key}Content-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .into_bytes();
        raw.extend_from_slice(body);
        raw
    }

    #[tokio::test]
    async fn router_upload_and_download_pin_exact_wire_contract() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let raw = upload_request(
            UPLOAD_ROUTE,
            Some(ORIGIN),
            Some("billing:evidence:1"),
            "application/pdf",
            &[1, 2, 3],
        );
        let (status, head, body) = http_raw(addr, &raw).await;
        assert_eq!(status, 202);
        assert!(head.contains("content-type: application/json"), "{head}");
        assert_secured(&head);
        assert_eq!(
            body,
            br#"{"context":{"companyId":"acme-co"},"data":{"id":"ev-1","state":"quarantined"}}"#
        );

        let raw = format!(
            "GET {DOWNLOAD_ROUTE} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: https://evil.example\r\nConnection: close\r\n\r\n"
        );
        let (status, head, body) = http_raw(addr, raw.as_bytes()).await;
        assert_eq!(status, 200);
        assert!(head.contains("content-type: application/pdf"), "{head}");
        assert!(
            head.contains("content-disposition: attachment; filename*=utf-8''my%20invoice.pdf"),
            "{head}"
        );
        assert_secured(&head);
        assert_eq!(body, vec![1, 2, 3]);
        assert_eq!(
            fake.seen.lock().unwrap().as_slice(),
            ["upload:acme:application/pdf:evidence", "download:acme:ev-1"]
        );
    }

    #[tokio::test]
    async fn router_transport_errors_pin_exact_bytes_codes_and_order() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;

        let cases: Vec<(Vec<u8>, u16, String)> = vec![
            (
                upload_request(UPLOAD_ROUTE, Some(ORIGIN), None, "application/pdf", &[1]),
                422,
                exact_error("KEY_REQUIRED", "Upload command key required."),
            ),
            (
                upload_request(
                    UPLOAD_ROUTE,
                    Some("https://evil.example"),
                    Some("billing:evidence:1"),
                    "application/pdf",
                    &[1],
                ),
                403,
                exact_error("ORIGIN_FORBIDDEN", "Use the application origin."),
            ),
            (
                upload_request(
                    "/api/v1/holdings/other/billing/evidence",
                    Some(ORIGIN),
                    Some("billing:evidence:1"),
                    "application/pdf",
                    &[1],
                ),
                404,
                exact_error("NOT_FOUND", "Not found."),
            ),
            (
                upload_request(
                    &format!("{UPLOAD_ROUTE}?holdingId=h001"),
                    Some(ORIGIN),
                    Some("billing:evidence:1"),
                    "application/pdf",
                    &[1],
                ),
                422,
                exact_error("BILLING_REQUEST_INVALID", "Use one bounded Billing request."),
            ),
        ];
        for (raw, status, expected) in cases {
            let (got, head, body) = http_raw(addr, &raw).await;
            assert_eq!(got, status, "{expected}");
            assert_secured(&head);
            assert_eq!(body, expected.as_bytes(), "{expected}");
        }

        // Duplicate Idempotency-Key headers are rejected before the backend.
        let dup = "POST /api/v1/holdings/acme/billing/evidence HTTP/1.1\r\nHost: holding.erpxbrowser.test:3102\r\nOrigin: http://127.0.0.1:3102\r\nIdempotency-Key: billing:evidence:1\r\nIdempotency-Key: billing:evidence:2\r\nContent-Type: application/pdf\r\nContent-Length: 1\r\nConnection: close\r\n\r\n1";
        let (status, _head, body) = http_raw(addr, dup.as_bytes()).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            exact_error("BILLING_REQUEST_INVALID", "Use one bounded Billing request.").as_bytes()
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn router_oversize_body_validates_transport_before_413() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake.clone()).await;
        let big = vec![0u8; MAX_EVIDENCE_BYTES + 2];

        // Retained TS order: key/mime precede the size bound.
        let raw = upload_request(UPLOAD_ROUTE, Some(ORIGIN), None, "application/pdf", &big);
        let (status, _head, body) = http_raw(addr, &raw).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            exact_error("KEY_REQUIRED", "Upload command key required.").as_bytes()
        );

        let raw = upload_request(
            UPLOAD_ROUTE,
            Some(ORIGIN),
            Some("billing:evidence:1"),
            "application/pdf",
            &big,
        );
        let (status, head, body) = http_raw(addr, &raw).await;
        assert_eq!(status, 413);
        assert_secured(&head);
        assert_eq!(
            body,
            exact_error("FILE_TOO_LARGE", "Maximum 10 MiB.").as_bytes()
        );
        assert!(fake.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn router_method_and_unknown_route_use_axum_defaults() {
        let fake = Arc::new(Fake::default());
        let addr = serve_router(fake).await;

        for raw in [
            format!("GET {UPLOAD_ROUTE} HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n"),
            format!("POST {DOWNLOAD_ROUTE} HTTP/1.1\r\nHost: {HOST}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
            format!("DELETE {UPLOAD_ROUTE} HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n"),
        ] {
            let (status, _head, body) = http_raw(addr, raw.as_bytes()).await;
            assert_eq!(status, 405, "{raw}");
            assert!(body.is_empty(), "{raw}");
        }

        let raw = format!(
            "GET /api/v1/holdings/acme/billing/unknown HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n"
        );
        let (status, _head, body) = http_raw(addr, raw.as_bytes()).await;
        assert_eq!(status, 404);
        assert!(body.is_empty());
    }
}
