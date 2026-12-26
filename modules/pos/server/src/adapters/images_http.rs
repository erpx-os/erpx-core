//! Owner-local HTTP ingress for POS product images: the TS catch-all
//! `POST images/upload` content-stream and `GET images/{imageId}` byte serve
//! (pos `[...path]/route.ts:19,32`), replacing the TS special cases with
//! exact Rust routes.
//!
//! Transport fences mirror the TS handlers: POST requires the exact
//! registered Origin and an `Idempotency-Key` before any owner I/O; GET has
//! neither fence. The bounded body collect (10 MB reservation + 1) feeds the
//! application `UPLOAD_SIZE` checks; session/actor minting, purchase fences
//! and the files store remain composition/backend duties behind
//! [`PosImagesHttpBackend`] and `PosImageStorePort`.
use crate::application::images::ServedPosImage;
use crate::domain::images::{MAX_IMAGE_BYTES, UploadFacts, original_from_query, upload_size};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type PosImagesHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct PosImagesUploadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub key: &'a str,
    pub facts: &'a UploadFacts,
    pub content_length: Option<&'a str>,
    pub body: &'a [u8],
    pub headers: &'a HeaderMap,
}

pub struct PosImagesServeRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub image_id: &'a str,
    pub original: bool,
    pub headers: &'a HeaderMap,
}

/// Composition-owned Account session, actor minting and owner-unit adapter.
/// The router never mints a session or actor and never reads file bytes.
pub trait PosImagesHttpBackend: Send + Sync {
    fn company_id(&self) -> &str;
    /// Returns the `catalog.image` receipt data `{"id":..,"imageId":..}`.
    fn upload<'a>(
        &'a self,
        request: PosImagesUploadRequest<'a>,
    ) -> PosImagesHttpFuture<'a, serde_json::Value>;
    fn serve<'a>(
        &'a self,
        request: PosImagesServeRequest<'a>,
    ) -> PosImagesHttpFuture<'a, ServedPosImage>;
}

pub struct PosImagesHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn PosImagesHttpBackend>,
}

pub struct PosImagesHttpState {
    targets: BTreeMap<(String, String, String), PosImagesHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a PosImagesHttpTarget,
    host: &'a str,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid("POS_COMMAND_INVALID", "Review the POS command fields.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn command_key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_IMAGE_SOURCE_INVALID",
        "The POS image could not be read back.",
    )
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
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count()) && port.bytes().all(|byte| byte.is_ascii_digit())
            })
    })
}

impl PosImagesHttpState {
    pub fn new(targets: Vec<PosImagesHttpTarget>) -> Result<Self, BusinessError> {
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
                || CompanyId::new(target.backend.company_id()).is_err()
                || configured
                    .insert(
                        (
                            target.host.clone(),
                            target.holding_slug.clone(),
                            target.backend.company_id().to_owned(),
                        ),
                        target,
                    )
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "POS_IMAGE_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
        require_origin: bool,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let company = unique_header(headers, "x-erpx-context-company")?
            .filter(|value| CompanyId::new(*value).is_ok())
            .ok_or_else(request_invalid)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned(), company.to_owned()))
            .ok_or_else(missing)?;
        let origin = unique_header(headers, "origin")?;
        if require_origin {
            if origin != Some(target.origin.as_str()) {
                return Err(origin_forbidden());
            }
        } else if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    /// Exact POST handler used by both the Router and owner tests.
    pub async fn upload(&self, headers: &HeaderMap, holding_slug: &str, body: &[u8]) -> Response {
        match self.upload_inner(headers, holding_slug, body).await {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn upload_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        body: &[u8],
    ) -> Result<serde_json::Value, BusinessError> {
        let target = self.target(headers, holding_slug, true)?;
        let key = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(command_key_required)?;
        let facts = UploadFacts::from_headers(
            unique_header(headers, "x-pos-product")?,
            unique_header(headers, "content-type")?,
            Some(key),
            unique_header(headers, "x-pos-catalog-version")?,
        );
        let data = target
            .target
            .backend
            .upload(PosImagesUploadRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                key,
                facts: &facts,
                content_length: unique_header(headers, "content-length")?,
                body,
                headers,
            })
            .await?;
        if !valid_receipt(&data) {
            return Err(source_invalid());
        }
        Ok(serde_json::json!({"data": data}))
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn serve(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        image_id: &str,
    ) -> Response {
        match self
            .serve_inner(headers, holding_slug, query, image_id)
            .await
        {
            Ok(served) => served_response(served),
            Err(error) => error_response(error),
        }
    }

    async fn serve_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
        image_id: &str,
    ) -> Result<ServedPosImage, BusinessError> {
        let target = self.target(headers, holding_slug, false)?;
        let served = target
            .target
            .backend
            .serve(PosImagesServeRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                image_id,
                original: original_from_query(query),
                headers,
            })
            .await?;
        if served.size != served.bytes.len() || HeaderValue::from_str(&served.media_type).is_err() {
            return Err(source_invalid());
        }
        Ok(served)
    }
}

fn valid_receipt(value: &serde_json::Value) -> bool {
    value.as_object().is_some_and(|object| {
        object.len() == 2
            && object
                .get("id")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|value| !value.is_empty())
            && object
                .get("imageId")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|value| !value.is_empty())
    })
}

fn status_code(kind: FailureKind) -> StatusCode {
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
        status_code(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(value: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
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

/// TS `posProductImage` adapter response headers (adapters/pos-images.ts):
/// content type/length, private no-store, nosniff and the sandboxed CSP.
fn served_response(served: ServedPosImage) -> Response {
    let mut response =
        erpx_platform_runtime_server::public::http_support::body::Body::from(served.bytes)
            .into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&served.media_type)
            .unwrap_or_else(|_| HeaderValue::from_static("application/octet-stream")),
    );
    response.headers_mut().insert(
        header::CONTENT_LENGTH,
        HeaderValue::from_str(&served.size.to_string())
            .unwrap_or_else(|_| HeaderValue::from_static("0")),
    );
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::CONTENT_SECURITY_POLICY, "default-src 'none'"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

pub fn pos_images_router(targets: Vec<PosImagesHttpTarget>) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/pos/images/upload",
            post(upload_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/pos/images/{image_id}",
            get(serve_handler),
        )
        .with_state(Arc::new(PosImagesHttpState::new(targets)?)))
}

async fn upload_handler(
    State(state): State<Arc<PosImagesHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let body = match to_bytes(body, MAX_IMAGE_BYTES + 1).await {
        Ok(body) => body,
        Err(_) => {
            return error_response(upload_size(
                "The uploaded bytes exceed the file reservation.",
            ));
        }
    };
    state.upload(&parts.headers, &slug, &body).await
}

async fn serve_handler(
    State(state): State<Arc<PosImagesHttpState>>,
    Path((slug, image_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    state
        .serve(request.headers(), &slug, request.uri().query(), &image_id)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::to_bytes as collect;
    use std::sync::Mutex;

    type UploadSeen = (String, String, Option<i64>, usize, Option<String>);

    #[derive(Default)]
    struct Probe {
        uploads: Arc<Mutex<Vec<UploadSeen>>>,
        serves: Arc<Mutex<Vec<(String, bool)>>>,
        fail_upload: Option<BusinessError>,
        bad_receipt: bool,
        served: Option<ServedPosImage>,
    }

    impl Probe {
        fn new() -> Self {
            Self {
                served: Some(ServedPosImage {
                    bytes: b"preview".to_vec(),
                    media_type: "image/webp".to_owned(),
                    size: 7,
                }),
                ..Self::default()
            }
        }
    }

    impl PosImagesHttpBackend for Probe {
        fn company_id(&self) -> &str {
            "company-1"
        }
        fn upload<'a>(
            &'a self,
            request: PosImagesUploadRequest<'a>,
        ) -> PosImagesHttpFuture<'a, serde_json::Value> {
            self.uploads.lock().unwrap().push((
                request.facts.product_id.clone(),
                request.facts.content_type.clone(),
                request.facts.catalog_version,
                request.body.len(),
                request.content_length.map(str::to_owned),
            ));
            let fail = self.fail_upload.clone();
            let bad = self.bad_receipt;
            Box::pin(async move {
                if let Some(error) = fail {
                    return Err(error);
                }
                if bad {
                    return Ok(serde_json::json!({"id":"product-1"}));
                }
                Ok(serde_json::json!({"id":"product-1","imageId":"pos-image-x"}))
            })
        }
        fn serve<'a>(
            &'a self,
            request: PosImagesServeRequest<'a>,
        ) -> PosImagesHttpFuture<'a, ServedPosImage> {
            self.serves
                .lock()
                .unwrap()
                .push((request.image_id.to_owned(), request.original));
            let served = self.served.clone().ok_or_else(source_invalid);
            Box::pin(async move { served })
        }
    }

    fn headers(pairs: &'static [(&'static str, &'static str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(*name, HeaderValue::from_str(value).unwrap());
        }
        map
    }

    fn target(backend: Arc<Probe>) -> PosImagesHttpState {
        PosImagesHttpState::new(vec![PosImagesHttpTarget {
            host: "acme.test".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.test".to_owned(),
            backend,
        }])
        .unwrap()
    }

    fn base_headers() -> HeaderMap {
        headers(&[
            ("host", "acme.test"),
            ("x-erpx-context-company", "company-1"),
            ("origin", "https://acme.test"),
        ])
    }

    #[tokio::test]
    async fn upload_happy_and_fences() {
        let probe = Arc::new(Probe::new());
        let state = target(probe.clone());
        let mut map = base_headers();
        map.insert(
            "idempotency-key",
            HeaderValue::from_static("command-key-0001"),
        );
        map.insert("x-pos-product", HeaderValue::from_static("product-1"));
        map.insert("content-type", HeaderValue::from_static("image/png"));
        map.insert("x-pos-catalog-version", HeaderValue::from_static("3"));
        map.insert("content-length", HeaderValue::from_static("4"));
        let response = state.upload(&map, "acme", b"data").await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let body = collect(response.into_body(), 4096).await.unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"data":{"id":"product-1","imageId":"pos-image-x"}})
        );
        {
            let seen = probe.uploads.lock().unwrap();
            assert_eq!(seen.len(), 1);
            assert_eq!(seen[0].0, "product-1");
            assert_eq!(seen[0].2, Some(3));
            assert_eq!(seen[0].3, 4);
        }

        // Missing origin -> TS route 403 before owner I/O.
        let mut map = base_headers();
        map.remove("origin");
        map.insert(
            "idempotency-key",
            HeaderValue::from_static("command-key-0001"),
        );
        let response = state.upload(&map, "acme", b"data").await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        // Missing idempotency key -> 422 COMMAND_KEY_REQUIRED.
        let response = state.upload(&base_headers(), "acme", b"data").await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let body = collect(response.into_body(), 4096).await.unwrap();
        assert!(String::from_utf8_lossy(&body).contains("COMMAND_KEY_REQUIRED"));
        // Unknown holding -> 404.
        let mut map = base_headers();
        map.insert(
            "idempotency-key",
            HeaderValue::from_static("command-key-0001"),
        );
        let response = state.upload(&map, "other", b"data").await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(probe.uploads.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn upload_backend_errors_and_bad_receipt() {
        let probe = Arc::new(Probe {
            fail_upload: Some(BusinessError::invalid("POS_IMAGE_FORMAT", "bad")),
            ..Probe::new()
        });
        let state = target(probe);
        let mut map = base_headers();
        map.insert(
            "idempotency-key",
            HeaderValue::from_static("command-key-0001"),
        );
        let response = state.upload(&map, "acme", b"data").await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let probe = Arc::new(Probe {
            bad_receipt: true,
            ..Probe::new()
        });
        let state = target(probe);
        let response = state.upload(&map, "acme", b"data").await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn serve_happy_headers_and_original_flag() {
        let probe = Arc::new(Probe::new());
        let state = target(probe.clone());
        let response = state
            .serve(&base_headers(), "acme", Some("original=1"), "pos-image-x")
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CONTENT_TYPE], "image/webp");
        assert_eq!(response.headers()[header::CONTENT_LENGTH], "7");
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
        assert_eq!(
            response.headers()[header::CONTENT_SECURITY_POLICY],
            "default-src 'none'"
        );
        let body = collect(response.into_body(), 4096).await.unwrap();
        assert_eq!(&body[..], b"preview");
        assert_eq!(
            *probe.serves.lock().unwrap(),
            [("pos-image-x".to_owned(), true)]
        );

        let response = state
            .serve(&base_headers(), "acme", Some("original=0"), "pos-image-x")
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert!(!probe.serves.lock().unwrap()[1].1);
    }

    #[tokio::test]
    async fn serve_size_mismatch_fails_closed() {
        let probe = Arc::new(Probe {
            served: Some(ServedPosImage {
                bytes: b"preview".to_vec(),
                media_type: "image/webp".to_owned(),
                size: 99,
            }),
            ..Probe::default()
        });
        let state = target(probe);
        let response = state
            .serve(&base_headers(), "acme", None, "pos-image-x")
            .await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[test]
    fn router_builds_with_no_targets() {
        assert!(pos_images_router(Vec::new()).is_ok());
    }
}
