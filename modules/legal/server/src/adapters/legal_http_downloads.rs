//! Owner-local HTTP ingress for the native Legal binary GET downloads.
//!
//! Transport facts only: exact registered Holding target, bounded id/format,
//! binary response headers and owner error mapping. The current Account
//! session, selected Company/branch/department, the serializable owner unit
//! and the verified byte store stay with the composition backend, which
//! implements [`LegalDownloadHttpBackend`] over `download_document` /
//! `download_submission`. No backend, no bytes: unregistered targets and
//! unbound stores fail closed.
use crate::adapters::legal_downloads::{LegalDownloadBytes, LegalDownloadFuture};
use crate::adapters::native_r3_legal_portal::encode_uri_component;
use erpx_platform_runtime_server::public::http_support::body::Body;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Query, Request, Response, Router,
    State, StatusCode, get, header,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Deserialize;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type LegalDownloadHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<LegalDownloadBytes, BusinessError>> + Send + 'a>>;

pub struct LegalDownloadHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub id: &'a str,
    /// Document export format (`txt`/`pdf`/`docx`); submissions pass `None`.
    pub format: Option<&'a str>,
}

/// Composition implements this over the current Account session, one
/// serializable Holding transaction and the bound verified byte store.
pub trait LegalDownloadHttpBackend: Send + Sync {
    fn document<'a>(&'a self, request: LegalDownloadHttpRequest<'a>)
    -> LegalDownloadHttpFuture<'a>;
    fn submission<'a>(
        &'a self,
        request: LegalDownloadHttpRequest<'a>,
    ) -> LegalDownloadHttpFuture<'a>;
}

pub struct LegalDownloadHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn LegalDownloadHttpBackend>,
}

struct LegalDownloadHttpState {
    targets: BTreeMap<(String, String), LegalDownloadHttpTarget>,
}

#[derive(Debug, Default, Deserialize)]
pub struct LegalDocumentQueryWire {
    pub format: Option<String>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, "LEGAL_REQUEST_INVALID", message)
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@'))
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

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed("Use one unambiguous request header value."));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| malformed("Use a valid request header."))
        })
        .transpose()
}

/// Retained binary reply: attachment disposition with the UTF-8 filename,
/// private caching and sniffing protection, exactly as the TS route and
/// the portal download built it. `fallback` is the ASCII `filename` token
/// (`document` / `submission`).
fn binary_response(downloaded: LegalDownloadBytes, fallback: &str) -> Response {
    let disposition = format!(
        "attachment; filename=\"{fallback}\"; filename*=UTF-8''{}",
        encode_uri_component(&downloaded.name)
    );
    let mut response = (StatusCode::OK, Body::from(downloaded.bytes)).into_response();
    let headers = response.headers_mut();
    if let Ok(value) = HeaderValue::from_str(&downloaded.media_type) {
        headers.insert(header::CONTENT_TYPE, value);
    }
    if let Ok(value) = HeaderValue::from_str(&disposition) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

pub struct LegalDownloadHttpService {
    state: Arc<LegalDownloadHttpState>,
}

impl LegalDownloadHttpService {
    pub fn new(targets: Vec<LegalDownloadHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            let key = (target.host.clone(), target.holding_slug.clone());
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || !valid_origin(&target.origin)
                || configured.contains_key(&key)
            {
                return Err(BusinessError::invalid(
                    "LEGAL_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
            configured.insert(key, target);
        }
        Ok(Self {
            state: Arc::new(LegalDownloadHttpState {
                targets: configured,
            }),
        })
    }

    fn target<'a>(
        &'a self,
        headers: &HeaderMap,
        slug: &str,
    ) -> Result<&'a LegalDownloadHttpTarget, BusinessError> {
        let host = unique_header(headers, header::HOST)?.ok_or_else(missing)?;
        self.state
            .targets
            .get(&(host.to_owned(), slug.to_owned()))
            .ok_or_else(missing)
    }

    async fn serve(
        &self,
        headers: &HeaderMap,
        slug: &str,
        id: &str,
        format: Option<String>,
        submission: bool,
    ) -> Response {
        let target = match self.target(headers, slug) {
            Ok(target) => target,
            Err(error) => return error_response(error),
        };
        let host = target.host.clone();
        let request = LegalDownloadHttpRequest {
            host: &host,
            holding_slug: slug,
            headers,
            id,
            format: format.as_deref(),
        };
        let result = if submission {
            target.backend.submission(request).await
        } else {
            target.backend.document(request).await
        };
        match result {
            Ok(downloaded) => binary_response(
                downloaded,
                if submission { "submission" } else { "document" },
            ),
            Err(error) => error_response(error),
        }
    }

    pub fn router(self: Arc<Self>) -> Router {
        Router::new()
            .route(
                "/api/v1/holdings/{holding_slug}/legal/documents/{id}",
                get(read_document),
            )
            .route(
                "/api/v1/holdings/{holding_slug}/legal/submissions/{id}",
                get(read_submission),
            )
            .with_state(self)
    }
}

async fn read_document(
    State(service): State<Arc<LegalDownloadHttpService>>,
    Path((holding_slug, id)): Path<(String, String)>,
    Query(wire): Query<LegalDocumentQueryWire>,
    headers: HeaderMap,
) -> Response {
    service
        .serve(&headers, &holding_slug, &id, wire.format, false)
        .await
}

async fn read_submission(
    State(service): State<Arc<LegalDownloadHttpService>>,
    Path((holding_slug, id)): Path<(String, String)>,
    headers: HeaderMap,
    _request: Request,
) -> Response {
    service
        .serve(&headers, &holding_slug, &id, None, true)
        .await
}

/// Mount point for composition beside the auxiliary router. The two exact
/// binary GET routes win over the auxiliary catch-all detail fallback by
/// path specificity; composition merges this router once.
pub fn legal_download_router(
    targets: Vec<LegalDownloadHttpTarget>,
) -> Result<Router, BusinessError> {
    let service = Arc::new(LegalDownloadHttpService::new(targets)?);
    Ok(service.router())
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::to_bytes;
    use std::sync::Mutex;

    struct Backend {
        calls: Mutex<Vec<String>>,
        fail: Mutex<Option<BusinessError>>,
    }

    impl LegalDownloadHttpBackend for Backend {
        fn document<'a>(
            &'a self,
            request: LegalDownloadHttpRequest<'a>,
        ) -> LegalDownloadHttpFuture<'a> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("document:{}", request.id));
            let fail = self.fail.lock().unwrap().clone();
            Box::pin(async move {
                if let Some(error) = fail {
                    return Err(error);
                }
                Ok(LegalDownloadBytes {
                    bytes: b"hello".to_vec(),
                    media_type: "text/plain".into(),
                    name: "Agreemént final".into(),
                })
            })
        }
        fn submission<'a>(
            &'a self,
            request: LegalDownloadHttpRequest<'a>,
        ) -> LegalDownloadHttpFuture<'a> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("submission:{}", request.id));
            let fail = self.fail.lock().unwrap().clone();
            Box::pin(async move {
                if let Some(error) = fail {
                    return Err(error);
                }
                Ok(LegalDownloadBytes {
                    bytes: b"reply".to_vec(),
                    media_type: "application/pdf".into(),
                    name: "reply.pdf".into(),
                })
            })
        }
    }

    fn service() -> (Arc<LegalDownloadHttpService>, Arc<Backend>) {
        let backend = Arc::new(Backend {
            calls: Mutex::new(Vec::new()),
            fail: Mutex::new(None),
        });
        let service = LegalDownloadHttpService::new(vec![LegalDownloadHttpTarget {
            host: "acme.example".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example".into(),
            backend: backend.clone(),
        }])
        .unwrap();
        (Arc::new(service), backend)
    }

    fn headers(host: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_str(host).unwrap());
        headers
    }

    #[tokio::test]
    async fn document_download_serves_binary_with_retained_headers() {
        let (service, backend) = service();
        let response = service
            .serve(&headers("acme.example"), "acme", "document-1", None, false)
            .await;
        let (parts, body) = response.into_parts();
        assert_eq!(parts.status, StatusCode::OK);
        assert_eq!(
            parts.headers.get(header::CONTENT_TYPE).unwrap(),
            "text/plain"
        );
        assert_eq!(
            parts.headers.get(header::CONTENT_DISPOSITION).unwrap(),
            "attachment; filename=\"document\"; filename*=UTF-8''Agreem%C3%A9nt%20final"
        );
        assert_eq!(
            parts.headers.get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        assert_eq!(
            parts.headers.get(header::X_CONTENT_TYPE_OPTIONS).unwrap(),
            "nosniff"
        );
        assert_eq!(to_bytes(body, 1024).await.unwrap().as_ref(), b"hello");
        assert_eq!(
            backend.calls.lock().unwrap().as_slice(),
            ["document:document-1"]
        );
    }

    #[tokio::test]
    async fn submission_download_uses_the_submission_fallback_name() {
        let (service, backend) = service();
        let response = service
            .serve(&headers("acme.example"), "acme", "sub-1", None, true)
            .await;
        let (parts, body) = response.into_parts();
        assert_eq!(parts.status, StatusCode::OK);
        assert_eq!(
            parts.headers.get(header::CONTENT_DISPOSITION).unwrap(),
            "attachment; filename=\"submission\"; filename*=UTF-8''reply.pdf"
        );
        assert_eq!(to_bytes(body, 1024).await.unwrap().as_ref(), b"reply");
        assert_eq!(
            backend.calls.lock().unwrap().as_slice(),
            ["submission:sub-1"]
        );
    }

    #[tokio::test]
    async fn unregistered_target_fails_closed_before_the_backend() {
        let (service, backend) = service();
        let response = service
            .serve(&headers("other.example"), "acme", "document-1", None, false)
            .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert!(backend.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn backend_failures_map_to_owner_statuses() {
        let (service, backend) = service();
        *backend.fail.lock().unwrap() = Some(BusinessError::new(
            FailureKind::Unavailable,
            "LEGAL_STORAGE_UNAVAILABLE",
            "Document storage is unavailable.",
        ));
        let response = service
            .serve(&headers("acme.example"), "acme", "document-1", None, false)
            .await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }
}
