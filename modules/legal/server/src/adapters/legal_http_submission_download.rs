//! Owner-local HTTP ingress for the Legal external-submission download.
//!
//! Transport facts only: exact registered Holding target, verified bytes
//! with the retained attachment headers, and owner error mapping.
//! Composition resolves the Account session and runs the download use case
//! on one Holding transaction; this router reads no SQL and returns no
//! JSON envelope — the reply is the submission bytes themselves.
use crate::domain::legal_submission_download::{
    LegalSubmissionDownload, submission_content_disposition,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Response, Router, State,
    StatusCode, get, header,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type LegalSubmissionDownloadHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<LegalSubmissionDownload, BusinessError>> + Send + 'a>>;

pub struct LegalSubmissionDownloadHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub id: &'a str,
}

/// Composition implements this over the current Account session and one
/// Holding transaction. It never returns a JSON reply.
pub trait LegalSubmissionDownloadHttpBackend: Send + Sync {
    fn download<'a>(
        &'a self,
        request: LegalSubmissionDownloadHttpRequest<'a>,
    ) -> LegalSubmissionDownloadHttpFuture<'a>;
}

pub struct LegalSubmissionDownloadHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn LegalSubmissionDownloadHttpBackend>,
}

pub struct LegalSubmissionDownloadHttpService {
    targets: BTreeMap<(String, String), LegalSubmissionDownloadHttpTarget>,
}

fn malformed(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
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
        Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response()
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed(
            "LEGAL_REQUEST_INVALID",
            "Use one unambiguous request header value.",
        ));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| malformed("LEGAL_REQUEST_INVALID", "Use a valid request header."))
        })
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@'))
    })
}

fn download_response(download: LegalSubmissionDownload) -> Result<Response, BusinessError> {
    let media_type = HeaderValue::from_str(&download.media_type).map_err(|_| {
        BusinessError::new(
            FailureKind::Unavailable,
            "LEGAL_REPLY_INVALID",
            "The Legal download reply was invalid.",
        )
    })?;
    let disposition =
        HeaderValue::from_str(&submission_content_disposition(&download.name)).map_err(|_| {
            BusinessError::new(
                FailureKind::Unavailable,
                "LEGAL_REPLY_INVALID",
                "The Legal download reply was invalid.",
            )
        })?;
    let length = HeaderValue::from_str(&download.bytes.len().to_string()).map_err(|_| {
        BusinessError::new(
            FailureKind::Unavailable,
            "LEGAL_REPLY_INVALID",
            "The Legal download reply was invalid.",
        )
    })?;
    let mut response = (StatusCode::OK, download.bytes).into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, media_type);
    headers.insert(header::CONTENT_DISPOSITION, disposition);
    headers.insert(header::CONTENT_LENGTH, length);
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    Ok(response)
}

impl LegalSubmissionDownloadHttpService {
    pub fn new(targets: Vec<LegalSubmissionDownloadHttpTarget>) -> Result<Self, BusinessError> {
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
            targets: configured,
        })
    }

    pub async fn download(
        &self,
        host: &str,
        holding_slug: &str,
        headers: &HeaderMap,
        id: &str,
    ) -> Response {
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .or_else(|| {
                unique_header(headers, header::HOST)
                    .ok()
                    .flatten()
                    .and_then(|registered| {
                        self.targets
                            .get(&(registered.to_owned(), holding_slug.to_owned()))
                    })
            });
        let Some(target) = target else {
            return error_response(BusinessError::new(
                FailureKind::NotFound,
                "NOT_FOUND",
                "Not found.",
            ));
        };
        let host = target.host.clone();
        match target
            .backend
            .download(LegalSubmissionDownloadHttpRequest {
                host: &host,
                holding_slug,
                headers,
                id,
            })
            .await
        {
            Ok(download) => match download_response(download) {
                Ok(response) => response,
                Err(error) => error_response(error),
            },
            Err(error) => error_response(error),
        }
    }
}

struct LegalSubmissionDownloadHttpState {
    service: Arc<LegalSubmissionDownloadHttpService>,
}

async fn download(
    State(state): State<Arc<LegalSubmissionDownloadHttpState>>,
    Path((holding_slug, id)): Path<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let host = unique_header(&headers, header::HOST)
        .ok()
        .flatten()
        .unwrap_or_default();
    state
        .service
        .download(&host, &holding_slug, &headers, &id)
        .await
}

/// Mount point for composition, on the exact submissions template.
pub fn legal_submission_download_router(
    targets: Vec<LegalSubmissionDownloadHttpTarget>,
) -> Result<Router, BusinessError> {
    let service = Arc::new(LegalSubmissionDownloadHttpService::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/legal/submissions/{id}",
            get(download),
        )
        .with_state(Arc::new(LegalSubmissionDownloadHttpState { service })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body;

    struct Backend;

    impl LegalSubmissionDownloadHttpBackend for Backend {
        fn download<'a>(
            &'a self,
            _request: LegalSubmissionDownloadHttpRequest<'a>,
        ) -> LegalSubmissionDownloadHttpFuture<'a> {
            Box::pin(async move {
                Ok(LegalSubmissionDownload {
                    bytes: b"submission-body".to_vec(),
                    media_type: "application/pdf".to_owned(),
                    name: "Evidence.pdf".to_owned(),
                })
            })
        }
    }

    fn service() -> LegalSubmissionDownloadHttpService {
        LegalSubmissionDownloadHttpService::new(vec![LegalSubmissionDownloadHttpTarget {
            host: "acme.example".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example".to_owned(),
            backend: Arc::new(Backend),
        }])
        .unwrap()
    }

    fn headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("acme.example"));
        headers
    }

    #[tokio::test]
    async fn download_serves_bytes_with_the_retained_headers() {
        let response = service()
            .download("acme.example", "acme", &headers(), "submission-1")
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CONTENT_DISPOSITION],
            "attachment; filename=\"submission\"; filename*=UTF-8''Evidence.pdf"
        );
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let bytes = body::to_bytes(response.into_body(), 4096).await.unwrap();
        assert_eq!(&bytes[..], b"submission-body");
    }
}
