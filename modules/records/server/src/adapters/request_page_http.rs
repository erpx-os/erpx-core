//! Native Records request-page options HTTP ingress.
//!
//! Records slice of the retained work-intake read: transport facts only —
//! a registered Host/Holding target and one bounded `kind` query. Session
//! resolution, intake capability admission and the organization/commerce
//! node and currency reads remain composition responsibilities behind
//! [`RequestPageHttpBackend`]; the router never mints an actor or scope.
use crate::adapters::request_page::{PgRequestPageRepository, PgStaffScope};
use crate::domain::record_search::valid_slug;
use crate::domain::request_page::{
    RequestPageActor, RequestPageFacts, configuration_invalid, intake_kind_invalid, options_wire,
    request_invalid, validate_kind,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type RequestPageApplication =
    crate::application::request_page::RequestPageApplication<HeaderMap>;

pub trait ActorPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> crate::application::request_page::RequestPageFuture<'a, RequestPageActor>;
}

struct ActorBridge(Arc<dyn ActorPort>);

impl ActorPort for ActorBridge {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> crate::application::request_page::RequestPageFuture<'a, RequestPageActor> {
        self.0.resolve(host, holding_slug, headers)
    }
}

impl<T: ActorPort + ?Sized> crate::application::request_page::ActorPort<HeaderMap> for T {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> crate::application::request_page::RequestPageFuture<'a, RequestPageActor> {
        <T as ActorPort>::resolve(self, host, holding_slug, headers)
    }
}

pub type RequestPageHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct RequestPageHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
}

/// Composition-owned session, capability and owner-facts adapter. It
/// resolves the current actor and returns the organization nodes, the
/// Commerce currency and any service-workspace scope for shaping here.
pub trait RequestPageHttpBackend: Send + Sync {
    fn facts<'a>(
        &'a self,
        request: RequestPageHttpRequest<'a>,
    ) -> RequestPageHttpFuture<'a, RequestPageFacts>;
}

pub struct RequestPageHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn RequestPageHttpBackend>,
}

struct RequestPageHttpState {
    targets: BTreeMap<(String, String), RequestPageHttpTarget>,
}

const QUERY_LIMIT: usize = 1_024;

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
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
    state: &'a RequestPageHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a RequestPageHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' => {
                let high = bytes
                    .get(index + 1)
                    .and_then(|value| (*value as char).to_digit(16))
                    .ok_or_else(request_invalid)?;
                let low = bytes
                    .get(index + 2)
                    .and_then(|value| (*value as char).to_digit(16))
                    .ok_or_else(request_invalid)?;
                out.push((high * 16 + low) as u8);
                index += 3;
            }
            value => {
                out.push(value);
                index += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| request_invalid())
}

/// Accept only `?kind=` with one value, and only kinds this slice serves.
fn intake_kind(query: Option<&str>) -> Result<String, BusinessError> {
    let raw = query.unwrap_or_default();
    if raw.chars().count() > QUERY_LIMIT {
        return Err(intake_kind_invalid());
    }
    let mut kind = None;
    for pair in raw.split('&').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').ok_or_else(intake_kind_invalid)?;
        if percent_decode(key)? != "kind" || kind.is_some() {
            return Err(intake_kind_invalid());
        }
        kind = Some(percent_decode(value)?);
    }
    let kind = kind.ok_or_else(intake_kind_invalid)?;
    validate_kind(&kind)?;
    Ok(kind)
}
async fn ensure_empty_body(request: Request) -> Result<(), BusinessError> {
    let bytes = to_bytes(request.into_body(), 0)
        .await
        .map_err(|_| request_invalid())?;
    if bytes.is_empty() {
        Ok(())
    } else {
        Err(request_invalid())
    }
}

/// Pure target check, exercised without a live pool.
pub fn validate_targets(targets: &[RequestPageHttpTarget]) -> Result<(), BusinessError> {
    let mut seen = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || seen
                .insert((&target.host, &target.holding_slug), ())
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if targets.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(())
}

pub struct RequestPageHoldingTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

pub fn router_for_holdings(
    targets: Vec<(RequestPageHoldingTarget, DatabasePool, Arc<dyn ActorPort>)>,
) -> Result<Router, BusinessError> {
    request_page_http_router(
        targets
            .into_iter()
            .map(|(target, pool, actor)| RequestPageHttpTarget {
                host: target.host,
                holding_slug: target.holding_slug,
                origin: target.origin,
                backend: Arc::new(RequestPageApplication::new(
                    Arc::new(ActorBridge(actor)),
                    Arc::new(PgStaffScope::new(pool.clone())),
                    Arc::new(PgRequestPageRepository::new(pool)),
                )),
            })
            .collect(),
    )
}

pub fn request_page_http_router(
    targets: Vec<RequestPageHttpTarget>,
) -> Result<Router, BusinessError> {
    validate_targets(&targets)?;
    let configured = targets
        .into_iter()
        .map(|target| ((target.host.clone(), target.holding_slug.clone()), target))
        .collect();
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/work/intake",
            get(read_options),
        )
        .with_state(Arc::new(RequestPageHttpState {
            targets: configured,
        })))
}

async fn read_options(
    State(state): State<Arc<RequestPageHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let target = target(&state, &headers, &slug)?;
        let kind = intake_kind(request.uri().query())?;
        ensure_empty_body(request).await?;
        let facts = target
            .backend
            .facts(RequestPageHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind: &kind,
            })
            .await?;
        Ok::<_, BusinessError>(serde_json::json!({
            "data": options_wire(&kind, &facts)?,
        }))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct NoopBackend;

    impl RequestPageHttpBackend for NoopBackend {
        fn facts<'a>(
            &'a self,
            _request: RequestPageHttpRequest<'a>,
        ) -> RequestPageHttpFuture<'a, RequestPageFacts> {
            Box::pin(async { Err(crate::domain::request_page::request_invalid()) })
        }
    }

    fn target(host: &str, slug: &str) -> RequestPageHttpTarget {
        RequestPageHttpTarget {
            host: host.into(),
            holding_slug: slug.into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend: Arc::new(NoopBackend),
        }
    }

    #[test]
    fn intake_query_accepts_only_served_kinds() {
        assert_eq!(
            intake_kind(Some("kind=purchase_request")).unwrap(),
            "purchase_request"
        );
        assert_eq!(
            intake_kind(Some("kind=service%5Frequest")).unwrap(),
            "service_request"
        );
        for bad in [
            None,
            Some(""),
            Some("kind=expense"),
            Some("kind=leave"),
            Some("kind=purchase_request&kind=service_request"),
            Some("kind=purchase_request&extra=1"),
            Some("other=purchase_request"),
        ] {
            assert_eq!(intake_kind(bad).unwrap_err().code, "INTAKE_KIND", "{bad:?}");
        }
    }

    #[test]
    fn target_configuration_requires_exact_distinct_hosts() {
        assert!(validate_targets(&[target("acme.jesadakorn.com", "acme")]).is_ok());
        assert_eq!(
            validate_targets(&[target("acme.jesadakorn.com", "BAD SLUG")])
                .unwrap_err()
                .code,
            "NATIVE_RECORDS_REQUEST_PAGE_CONFIG_INVALID"
        );
        assert!(validate_targets(&[]).is_err());
    }

    use crate::domain::request_page::RequestPageActor;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    #[derive(Clone)]
    enum Outcome {
        Ok(RequestPageFacts),
        Err(BusinessError),
    }

    struct FakeBackend {
        seen: Arc<Mutex<Vec<String>>>,
        outcome: Outcome,
    }

    impl RequestPageHttpBackend for FakeBackend {
        fn facts<'a>(
            &'a self,
            request: RequestPageHttpRequest<'a>,
        ) -> RequestPageHttpFuture<'a, RequestPageFacts> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}|{}|{}",
                    request.host, request.holding_slug, request.kind
                ));
                match &self.outcome {
                    Outcome::Ok(facts) => Ok(facts.clone()),
                    Outcome::Err(error) => {
                        Err(BusinessError::new(error.kind, error.code, error.message))
                    }
                }
            })
        }
    }

    fn facts() -> RequestPageFacts {
        RequestPageFacts {
            actor: RequestPageActor {
                company_id: "c1".into(),
                user_id: "u1".into(),
                assignment_id: "a1".into(),
                branch_id: Some("b-selected".into()),
                department_id: Some("d-selected".into()),
            },
            nodes: vec![
                serde_json::json!({"id": "n1", "kind": "branch", "display_name": "HQ", "branch_id": null}),
            ],
            currency: Some("THB".into()),
            service_scope: None,
        }
    }

    fn fake_target(
        host: &str,
        slug: &str,
        seen: Arc<Mutex<Vec<String>>>,
        outcome: Outcome,
    ) -> RequestPageHttpTarget {
        RequestPageHttpTarget {
            host: host.into(),
            holding_slug: slug.into(),
            origin: format!("https://{host}"),
            backend: Arc::new(FakeBackend { seen, outcome }),
        }
    }

    async fn start(router: Router) -> std::net::SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).into_owned();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, body, text)
    }

    fn get(path: &str, host: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
    }

    const NODES: &str =
        r#"[{"branch_id":null,"display_name":"HQ","id":"n1","kind":"branch"}]"#;

    #[tokio::test]
    async fn success_exact_bytes_purchase_and_service_scope() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let mut service = facts();
        service.currency = None;
        service.service_scope = Some((Some("b-staff".into()), None));
        let router = request_page_http_router(vec![
            fake_target(
                "acme.example.test",
                "acme",
                seen.clone(),
                Outcome::Ok(facts()),
            ),
            fake_target(
                "svc.example.test",
                "acme",
                seen.clone(),
                Outcome::Ok(service),
            ),
        ])
        .unwrap();
        let addr = start(router).await;

        let (status, body, text) = http(
            addr,
            &get(
                "/api/v1/holdings/acme/work/intake?kind=purchase_request",
                "acme.example.test",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            format!(
                r#"{{"data":{{"kind":"purchase_request","options":{{"assignmentId":"a1","branchId":"b-selected","companyId":"c1","currency":"THB","departmentId":"d-selected","nodes":{NODES},"userId":"u1"}}}}}}"#
            )
        );
        assert!(text.contains("cache-control: private, no-store"));

        let (status, body, _) = http(
            addr,
            &get(
                "/api/v1/holdings/acme/work/intake?kind=service%5Frequest",
                "svc.example.test",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            body,
            format!(
                r#"{{"data":{{"kind":"service_request","options":{{"assignmentId":"a1","branchId":"b-staff","companyId":"c1","currency":"","departmentId":null,"nodes":{NODES},"userId":"u1"}}}}}}"#
            )
        );
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "acme.example.test|acme|purchase_request".to_owned(),
                "svc.example.test|acme|service_request".to_owned(),
            ]
        );
    }

    #[tokio::test]
    async fn backend_errors_map_to_exact_status_and_bytes() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let cases = [
            (
                "unauth.example.test",
                BusinessError::new(
                    FailureKind::Unauthenticated,
                    "UNAUTHENTICATED",
                    "Sign in to continue.",
                ),
                401,
                r#"{"error":{"code":"UNAUTHENTICATED","message":"Sign in to continue."}}"#,
            ),
            (
                "forbid.example.test",
                BusinessError::new(
                    FailureKind::Forbidden,
                    "INTAKE_FORBIDDEN",
                    "This action is unavailable in your current role.",
                ),
                403,
                r#"{"error":{"code":"INTAKE_FORBIDDEN","message":"This action is unavailable in your current role."}}"#,
            ),
            (
                "conflict.example.test",
                BusinessError::new(
                    FailureKind::Conflict,
                    "COMPANY_REQUIRED",
                    "Select an active Company to continue.",
                ),
                409,
                r#"{"error":{"code":"COMPANY_REQUIRED","message":"Select an active Company to continue."}}"#,
            ),
            (
                "down.example.test",
                BusinessError::new(
                    FailureKind::Unavailable,
                    "REQUEST_PAGE_UNAVAILABLE",
                    "The request page is unavailable.",
                ),
                503,
                r#"{"error":{"code":"REQUEST_PAGE_UNAVAILABLE","message":"The request page is unavailable."}}"#,
            ),
        ];
        let router = request_page_http_router(
            cases
                .iter()
                .map(|(host, error, _, _)| {
                    fake_target(
                        host,
                        "acme",
                        seen.clone(),
                        Outcome::Err(BusinessError::new(
                            error.kind,
                            error.code,
                            error.message,
                        )),
                    )
                })
                .collect(),
        )
        .unwrap();
        let addr = start(router).await;
        for (host, _, expected_status, expected_body) in &cases {
            let (status, body, _) = http(
                addr,
                &get(
                    "/api/v1/holdings/acme/work/intake?kind=purchase_request",
                    host,
                ),
            )
            .await;
            assert_eq!(status, *expected_status, "{host}");
            assert_eq!(body, *expected_body, "{host}");
        }
        assert_eq!(seen.lock().unwrap().len(), cases.len());
    }

    #[tokio::test]
    async fn transport_rejections_exact_bytes_and_skip_backend() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = request_page_http_router(vec![fake_target(
            "acme.example.test",
            "acme",
            seen.clone(),
            Outcome::Ok(facts()),
        )])
        .unwrap();
        let addr = start(router).await;
        let not_found = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
        let kind_invalid =
            r#"{"error":{"code":"INTAKE_KIND","message":"Choose a supported request type."}}"#;
        for (raw, expected_status, expected_body) in [
            (
                get(
                    "/api/v1/holdings/acme/work/intake?kind=purchase_request",
                    "unknown.example.test",
                ),
                404,
                not_found,
            ),
            (
                get(
                    "/api/v1/holdings/other/work/intake?kind=purchase_request",
                    "acme.example.test",
                ),
                404,
                not_found,
            ),
            (
                get(
                    "/api/v1/holdings/acme/work/intake?kind=expense",
                    "acme.example.test",
                ),
                422,
                kind_invalid,
            ),
            (
                get("/api/v1/holdings/acme/work/intake", "acme.example.test"),
                422,
                kind_invalid,
            ),
            (
                get(
                    "/api/v1/holdings/acme/work/intake?kind=purchase_request&kind=service_request",
                    "acme.example.test",
                ),
                422,
                kind_invalid,
            ),
            (
                "GET /api/v1/holdings/acme/work/intake?kind=purchase_request HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}"
                    .to_owned(),
                422,
                r#"{"error":{"code":"RECORDS_REQUEST_PAGE_REQUEST_INVALID","message":"Choose a valid request scope."}}"#,
            ),
        ] {
            let (status, body, _) = http(addr, &raw).await;
            assert_eq!(status, expected_status, "{raw}");
            assert_eq!(body, expected_body, "{raw}");
        }
        assert!(seen.lock().unwrap().is_empty());
    }
    struct FailingActor;

    impl ActorPort for FailingActor {
        fn resolve<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> crate::application::request_page::RequestPageFuture<'a, RequestPageActor> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Unauthenticated,
                    "RECORDS_REQUEST_PAGE_REQUEST_INVALID",
                    "Choose a valid request scope.",
                ))
            })
        }
    }

    struct NoopStaff;

    impl crate::application::request_page::StaffScopePort for NoopStaff {
        fn service_scope<'a>(
            &'a self,
            _actor: &'a RequestPageActor,
        ) -> crate::application::request_page::RequestPageFuture<'a, Option<(Option<String>, Option<String>)>>
        {
            Box::pin(async { Ok(None) })
        }
    }

    struct NoopRepo(Arc<Mutex<Vec<String>>>);

    impl crate::application::request_page::RequestPageRepository for NoopRepo {
        fn nodes<'a>(
            &'a self,
            company_id: &'a str,
            _branch_id: Option<&'a str>,
            _department_id: Option<&'a str>,
        ) -> crate::application::request_page::RequestPageFuture<'a, Vec<Value>> {
            self.0.lock().unwrap().push(format!("nodes:{company_id}"));
            Box::pin(async { Ok(Vec::new()) })
        }

        fn currency<'a>(
            &'a self,
            company_id: &'a str,
        ) -> crate::application::request_page::RequestPageFuture<'a, Option<String>> {
            self.0.lock().unwrap().push(format!("currency:{company_id}"));
            Box::pin(async { Ok(None) })
        }
    }

    #[tokio::test]
    async fn actor_failure_propagates_without_reads() {
        let calls = Arc::new(Mutex::new(Vec::new()));
        let application = RequestPageApplication::new(
            Arc::new(FailingActor),
            Arc::new(NoopStaff),
            Arc::new(NoopRepo(calls.clone())),
        );
        let headers = HeaderMap::new();
        let error = application
            .facts(RequestPageHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                kind: "purchase_request",
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "RECORDS_REQUEST_PAGE_REQUEST_INVALID");
        assert!(calls.lock().unwrap().is_empty());
    }
}

impl RequestPageHttpBackend for RequestPageApplication {
    fn facts<'a>(
        &'a self,
        request: RequestPageHttpRequest<'a>,
    ) -> RequestPageHttpFuture<'a, RequestPageFacts> {
        Box::pin(async move {
            let actor = self
                .actor
                .resolve(request.host, request.holding_slug, request.headers)
                .await?;
            self.facts_for(actor).await
        })
    }
}
