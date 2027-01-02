//! Owner-local Workflow approval oversight HTTP ingress.
//!
//! Transport facts only: exact registered Host/Holding targets, one queue read,
//! one record evidence read, bounded JSON/query/body rules and BusinessError
//! status mapping. Account session resolution, selected Company authority and
//! the serializable owner unit stay behind [`ApprovalOversightHttpBackend`].
use crate::domain::approval_oversight::{ApprovalEvidenceQuery, request_invalid};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 0;
const SELECTORS: [HeaderName; 6] = [
    HeaderName::from_static("x-erpx-context-company"),
    HeaderName::from_static("x-erpx-context-revision"),
    HeaderName::from_static("x-erpx-context-assignment"),
    HeaderName::from_static("x-erpx-context-assignment-version"),
    HeaderName::from_static("x-erpx-workspace-branch"),
    HeaderName::from_static("x-erpx-workspace-department"),
];

pub type ApprovalOversightHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum ApprovalOversightHttpCommand {
    Queue,
    Evidence { query: ApprovalEvidenceQuery },
}

pub struct ApprovalOversightHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: ApprovalOversightHttpCommand,
}

#[derive(Clone, Debug)]
pub struct ApprovalOversightHttpResponse {
    pub data: Value,
    pub context: Value,
}

impl ApprovalOversightHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, Company scope and owner-unit adapter. The
/// router never mints a session, actor, Company, permission or role.
pub trait ApprovalOversightHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: ApprovalOversightHttpRequest<'a>,
    ) -> ApprovalOversightHttpFuture<'a, ApprovalOversightHttpResponse>;
}

pub struct ApprovalOversightHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn ApprovalOversightHttpBackend>,
}

struct ApprovalOversightHttpState {
    targets: BTreeMap<(String, String), ApprovalOversightHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    request_invalid()
}
fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "This browser origin is not registered for the Holding.",
    )
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "APPROVAL_EVIDENCE_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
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
        if rest.is_empty()
            || rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@'))
        {
            return false;
        }
        // The keyed contributor workspace uses its exact local HTTPS port.
        // Production origins never carry a port here.
        match rest.rsplit_once(':') {
            None => true,
            Some((host, "3443")) => host.ends_with(".erpx.localhost"),
            Some(_) => false,
        }
    })
}
fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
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
fn bounded(body: Value) -> Response {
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
fn target<'a>(
    state: &'a ApprovalOversightHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ApprovalOversightHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let found = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    for name in SELECTORS {
        unique_header(headers, name)?;
    }
    Ok(found)
}
fn ensure_origin(
    target: &ApprovalOversightHttpTarget,
    headers: &HeaderMap,
) -> Result<(), BusinessError> {
    if let Some(origin) = unique_header(headers, header::ORIGIN)?
        && origin != target.origin
    {
        return Err(origin_forbidden());
    }
    Ok(())
}
fn ensure_no_query(request: &Request) -> Result<(), BusinessError> {
    match request.uri().query() {
        None | Some("") => Ok(()),
        Some(_) => Err(malformed()),
    }
}
async fn ensure_empty_body(request: Request) -> Result<(), BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| malformed())?;
    if bytes.is_empty() {
        Ok(())
    } else {
        Err(malformed())
    }
}

pub fn approval_oversight_http_router(
    targets: Vec<ApprovalOversightHttpTarget>,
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
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/workflow/approvals",
            get(read_queue),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/workflow/approvals/{kind}/{record_id}/evidence",
            get(read_evidence),
        )
        .with_state(Arc::new(ApprovalOversightHttpState {
            targets: configured,
        })))
}

async fn read_queue(
    State(state): State<Arc<ApprovalOversightHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_origin(target, request.headers())?;
        ensure_no_query(&request)?;
        let headers = request.headers().clone();
        ensure_empty_body(request).await?;
        target
            .backend
            .execute(ApprovalOversightHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: ApprovalOversightHttpCommand::Queue,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn read_evidence(
    State(state): State<Arc<ApprovalOversightHttpState>>,
    Path((slug, kind, record_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_origin(target, request.headers())?;
        ensure_no_query(&request)?;
        let query = ApprovalEvidenceQuery::new(&kind, &record_id)?;
        let headers = request.headers().clone();
        ensure_empty_body(request).await?;
        target
            .backend
            .execute(ApprovalOversightHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: ApprovalOversightHttpCommand::Evidence { query },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::Mutex;

    const NOT_FOUND_BODY: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const ORIGIN_BODY: &str = r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"This browser origin is not registered for the Holding."}}"#;
    const INVALID_BODY: &str = r#"{"error":{"code":"APPROVAL_EVIDENCE_REQUEST_INVALID","message":"Review the approval evidence request and try again."}}"#;
    const QUEUE_BODY: &str = r#"{"context":{"userId":"actor"},"data":{"approvals":[{"id":"approval-1","record_id":"expense-1","record_type":"expense","state":"pending","version":1}],"evaluatedAt":500}}"#;
    const EVIDENCE_BODY: &str = r#"{"context":{"userId":"actor"},"data":{"approval":{"history":[],"instance":{"id":"approval-1","record_id":"expense-1","record_type":"expense","state":"pending","version":2},"steps":[]},"evaluatedAt":500}}"#;

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        fail: Arc<Mutex<Option<BusinessError>>>,
    }
    impl ApprovalOversightHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            request: ApprovalOversightHttpRequest<'a>,
        ) -> ApprovalOversightHttpFuture<'a, ApprovalOversightHttpResponse> {
            Box::pin(async move {
                let command = match &request.command {
                    ApprovalOversightHttpCommand::Queue => "queue".to_owned(),
                    ApprovalOversightHttpCommand::Evidence { query } => {
                        format!("evidence:{}:{}", query.kind.as_str(), query.record_id)
                    }
                };
                self.seen.lock().unwrap().push(command);
                if let Some(error) = self.fail.lock().unwrap().clone() {
                    return Err(error);
                }
                Ok(ApprovalOversightHttpResponse {
                    data: match request.command {
                        ApprovalOversightHttpCommand::Queue => serde_json::json!({
                            "evaluatedAt": 500,
                            "approvals": [{
                                "id": "approval-1",
                                "record_type": "expense",
                                "record_id": "expense-1",
                                "state": "pending",
                                "version": 1
                            }]
                        }),
                        ApprovalOversightHttpCommand::Evidence { query } => serde_json::json!({
                            "evaluatedAt": 500,
                            "approval": {
                                "instance": {
                                    "id": "approval-1",
                                    "record_type": query.kind.as_str(),
                                    "record_id": query.record_id,
                                    "state": "pending",
                                    "version": 2
                                },
                                "steps": [],
                                "history": []
                            }
                        }),
                    },
                    context: serde_json::json!({"userId": "actor"}),
                })
            })
        }
    }

    fn state(
        seen: Arc<Mutex<Vec<String>>>,
        fail: Arc<Mutex<Option<BusinessError>>>,
    ) -> Arc<ApprovalOversightHttpState> {
        Arc::new(ApprovalOversightHttpState {
            targets: BTreeMap::from([(
                ("acme.example.test".to_owned(), "acme".to_owned()),
                ApprovalOversightHttpTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    origin: "https://acme.example.test".into(),
                    backend: Arc::new(Probe { seen, fail }),
                },
            )]),
        })
    }
    fn request(uri: &str, origin: Option<&str>, body: &str) -> Request {
        let mut builder = Request::builder()
            .method("GET")
            .uri(uri)
            .header("host", "acme.example.test");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }
    fn request_with(uri: &str, headers: &[(&str, &str)]) -> Request {
        let mut builder = Request::builder()
            .method("GET")
            .uri(uri)
            .header("host", "acme.example.test");
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder.body(Body::from("")).unwrap()
    }
    async fn body_text(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn oversight_exact_queue_and_evidence_bodies_and_headers() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let fail = Arc::new(Mutex::new(None));
        let shared = state(seen.clone(), fail);
        let response = read_queue(
            State(shared.clone()),
            Path("acme".into()),
            request(
                "/api/v1/holdings/acme/workflow/approvals",
                Some("https://acme.example.test"),
                "",
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/json"
        );
        for (name, value) in [
            (header::CACHE_CONTROL, "private, no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ] {
            assert_eq!(response.headers().get(name).unwrap(), value);
        }
        assert_eq!(
            body_text(response).await,
            (StatusCode::OK, QUEUE_BODY.to_owned())
        );

        let response = read_evidence(
            State(shared),
            Path(("acme".into(), "expense".into(), "expense-1".into())),
            request(
                "/api/v1/holdings/acme/workflow/approvals/expense/expense-1/evidence",
                None,
                "",
            ),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::OK, EVIDENCE_BODY.to_owned())
        );
        assert_eq!(
            *seen.lock().unwrap(),
            vec!["queue".to_owned(), "evidence:expense:expense-1".to_owned()]
        );
    }

    #[tokio::test]
    async fn oversight_exact_pre_backend_rejections() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let fail = Arc::new(Mutex::new(None));
        let shared = state(seen.clone(), fail);
        let response = read_queue(
            State(shared.clone()),
            Path("other".into()),
            request("/api/v1/holdings/other/workflow/approvals", None, ""),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::NOT_FOUND, NOT_FOUND_BODY.to_owned())
        );
        let response = read_queue(
            State(shared.clone()),
            Path("acme".into()),
            request(
                "/api/v1/holdings/acme/workflow/approvals",
                Some("https://evil.example.test"),
                "",
            ),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::FORBIDDEN, ORIGIN_BODY.to_owned())
        );
        let response = read_queue(
            State(shared.clone()),
            Path("acme".into()),
            request(
                "/api/v1/holdings/acme/workflow/approvals?kind=expense",
                None,
                "",
            ),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::UNPROCESSABLE_ENTITY, INVALID_BODY.to_owned())
        );
        let response = read_queue(
            State(shared.clone()),
            Path("acme".into()),
            request(
                "/api/v1/holdings/acme/workflow/approvals",
                None,
                "{\"id\":\"injected\"}",
            ),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::UNPROCESSABLE_ENTITY, INVALID_BODY.to_owned())
        );
        let response = read_evidence(
            State(shared),
            Path(("acme".into(), "legal".into(), "record-1".into())),
            request(
                "/api/v1/holdings/acme/workflow/approvals/legal/record-1/evidence",
                None,
                "",
            ),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::UNPROCESSABLE_ENTITY, INVALID_BODY.to_owned())
        );
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn oversight_duplicate_selector_headers_rejected_before_backend() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let fail = Arc::new(Mutex::new(None));
        let shared = state(seen.clone(), fail);
        for headers in [
            [
                ("x-erpx-context-company", "company-1"),
                ("x-erpx-context-company", "company-2"),
            ],
            [
                ("x-erpx-context-revision", "1"),
                ("x-erpx-context-revision", "2"),
            ],
            [
                ("x-erpx-workspace-branch", "main"),
                ("x-erpx-workspace-branch", "other"),
            ],
            [
                ("x-erpx-workspace-department", "eng"),
                ("x-erpx-workspace-department", "ops"),
            ],
        ] {
            let response = read_queue(
                State(shared.clone()),
                Path("acme".into()),
                request_with("/api/v1/holdings/acme/workflow/approvals", &headers),
            )
            .await;
            assert_eq!(
                body_text(response).await,
                (StatusCode::UNPROCESSABLE_ENTITY, INVALID_BODY.to_owned())
            );
        }
        let response = read_evidence(
            State(shared.clone()),
            Path(("acme".into(), "expense".into(), "expense-1".into())),
            request_with(
                "/api/v1/holdings/acme/workflow/approvals/expense/expense-1/evidence",
                &[
                    ("x-erpx-context-company", "company-1"),
                    ("x-erpx-context-company", "company-2"),
                ],
            ),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::UNPROCESSABLE_ENTITY, INVALID_BODY.to_owned())
        );
        assert!(seen.lock().unwrap().is_empty());
        let response = read_queue(
            State(shared),
            Path("acme".into()),
            request_with(
                "/api/v1/holdings/acme/workflow/approvals",
                &[
                    ("x-erpx-context-company", "company-1"),
                    ("x-erpx-context-assignment", "assignment-1"),
                    ("x-erpx-context-revision", "3"),
                    ("x-erpx-context-assignment-version", "2"),
                ],
            ),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::OK, QUEUE_BODY.to_owned())
        );
        assert_eq!(*seen.lock().unwrap(), vec!["queue".to_owned()]);
    }

    #[tokio::test]
    async fn oversight_exact_backend_error_status_mapping() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let fail = Arc::new(Mutex::new(None));
        let shared = state(seen, fail.clone());
        for (kind, status) in [
            (FailureKind::InvalidInput, StatusCode::UNPROCESSABLE_ENTITY),
            (FailureKind::Unauthenticated, StatusCode::UNAUTHORIZED),
            (FailureKind::Forbidden, StatusCode::FORBIDDEN),
            (FailureKind::NotFound, StatusCode::NOT_FOUND),
            (FailureKind::Conflict, StatusCode::CONFLICT),
            (FailureKind::Unavailable, StatusCode::SERVICE_UNAVAILABLE),
        ] {
            *fail.lock().unwrap() =
                Some(BusinessError::new(kind, "SYNTHETIC", "Synthetic failure."));
            let response = read_queue(
                State(shared.clone()),
                Path("acme".into()),
                request("/api/v1/holdings/acme/workflow/approvals", None, ""),
            )
            .await;
            assert_eq!(
                body_text(response).await,
                (
                    status,
                    r#"{"error":{"code":"SYNTHETIC","message":"Synthetic failure."}}"#.to_owned()
                )
            );
        }
        let backend: Arc<dyn ApprovalOversightHttpBackend> = Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            fail: Arc::new(Mutex::new(None)),
        });
        let target = || ApprovalOversightHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        let error = approval_oversight_http_router(vec![target(), target()]).unwrap_err();
        assert_eq!(error.code, "APPROVAL_EVIDENCE_CONFIGURATION_INVALID");
        assert_eq!(
            error.message,
            "Use exact distinct registered Holding targets."
        );
    }
}
