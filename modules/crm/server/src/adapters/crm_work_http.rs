//! Native combined CRM work-queue GET ingress.
//!
//! Owner-local successor of the retained TypeScript `crmWork`
//! composition (`adapters/leads.ts` over `application/leads.ts`
//! `work()`): `GET /api/v1/holdings/{slug}/crm/work` returns the
//! WorkItem array combining `crm_lead` items (the
//! [`crate::domain::crm_work`] presenter over the scoped lead-records
//! read) and `crm_activity` items (the landed activity-workspace
//! work-rows read), in the retained concatenation order, with the
//! retained purchase stages (history gate, settle-existing drain,
//! per-record filter) applied owner-side behind the application
//! ports.
//!
//! Transport facts only: a registered Host/Holding target, no query
//! parameters, an empty body and business-error mapping. Current
//! Account session resolution, selected Company/branch/department
//! scope, current IAM authority, `sales.crm` purchase resolution and
//! the serializable owner unit remain composition responsibilities
//! behind [`CrmWorkHttpBackend`]; SQL stays in `PgCrmWork`,
//! `PgActivityWorkspace` and `PgCrmWorkFilter`. The router never
//! mints a session, actor, Company, permission or entitlement and
//! has no TypeScript fallback: an unregistered target, a malformed
//! request or an invalid reply fails closed. Mounting
//! [`DenyingCrmWorkHttpBackend`] is safe but leaks no work.
use crate::domain::crm_work::{CrmWorkEntry, source_invalid};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const QUERY_LIMIT: usize = 2 * 1024;

pub type CrmWorkHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct CrmWorkHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition-owned Account session, scope, authority, purchase and
/// serializable owner-unit adapter returning the combined, already
/// purchase-filtered CRM work queue. The router never reads a
/// database.
pub trait CrmWorkHttpBackend: Send + Sync {
    fn work<'a>(
        &'a self,
        request: CrmWorkHttpRequest<'a>,
    ) -> CrmWorkHttpFuture<'a, Vec<CrmWorkEntry>>;
}

/// Fail-closed backend: every read is unavailable. Composition must
/// supply a real backend to serve work.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct DenyingCrmWorkHttpBackend;

impl CrmWorkHttpBackend for DenyingCrmWorkHttpBackend {
    fn work<'a>(
        &'a self,
        _request: CrmWorkHttpRequest<'a>,
    ) -> CrmWorkHttpFuture<'a, Vec<CrmWorkEntry>> {
        Box::pin(async { Err(source_invalid()) })
    }
}

pub struct CrmWorkHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn CrmWorkHttpBackend>,
}

struct CrmWorkHttpState {
    targets: BTreeMap<(String, String), CrmWorkHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid("CRM_WORK_REQUEST_INVALID", "Use one bounded CRM work read.")
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CRM_WORK_CONFIGURATION_INVALID",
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

fn bounded(body: impl Serialize) -> Response {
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
    state: &'a CrmWorkHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a CrmWorkHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

/// The combined work read takes no query parameters, exactly like
/// the retained activity work read.
fn work_query(request: &Request) -> Result<(), BusinessError> {
    if request
        .uri()
        .query()
        .is_some_and(|raw| raw.chars().count() > QUERY_LIMIT || !raw.is_empty())
    {
        return Err(malformed());
    }
    Ok(())
}

pub fn crm_work_http_router(targets: Vec<CrmWorkHttpTarget>) -> Result<Router, BusinessError> {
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
        .route("/api/v1/holdings/{holding_slug}/crm/work", get(read_work))
        .with_state(Arc::new(CrmWorkHttpState {
            targets: configured,
        })))
}

async fn read_work(
    State(state): State<Arc<CrmWorkHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let found = target(&state, request.headers(), &slug)?;
        work_query(&request)?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        let host = found.host.clone();
        let holding_slug = found.holding_slug.clone();
        let entries = found
            .backend
            .work(CrmWorkHttpRequest {
                host: &host,
                holding_slug: &holding_slug,
                headers: &headers,
            })
            .await?;
        // Serialise the typed entries directly: routing them through
        // `serde_json::Value` would sort keys alphabetically and lose
        // the retained WorkItem field order on the wire.
        Ok(entries)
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
    use erpx_platform_runtime_server::public::http_support::{Body, serve};
    use std::sync::Mutex;

    fn target(host: &str, slug: &str, origin: &str) -> CrmWorkHttpTarget {
        CrmWorkHttpTarget {
            host: host.to_owned(),
            holding_slug: slug.to_owned(),
            origin: origin.to_owned(),
            backend: Arc::new(DenyingCrmWorkHttpBackend),
        }
    }

    #[test]
    fn router_accepts_exact_distinct_targets_only() {
        assert!(
            crm_work_http_router(vec![target(
                "acme.jesadakorn.com",
                "acme",
                "https://acme.jesadakorn.com"
            )])
            .is_ok()
        );
        assert!(crm_work_http_router(vec![]).is_err());
        assert_eq!(
            crm_work_http_router(vec![]).unwrap_err(),
            configuration_invalid()
        );
        assert!(
            crm_work_http_router(vec![
                target("acme.jesadakorn.com", "acme", "https://acme.jesadakorn.com"),
                target("acme.jesadakorn.com", "acme", "https://acme.jesadakorn.com"),
            ])
            .is_err()
        );
        assert!(
            crm_work_http_router(vec![target(
                "acme.jesadakorn.com",
                "acme",
                "http://acme.jesadakorn.com"
            )])
            .is_err()
        );
        assert!(
            crm_work_http_router(vec![target(
                "acme.jesadakorn.com",
                "Acme",
                "https://acme.jesadakorn.com"
            )])
            .is_err()
        );
    }

    #[test]
    fn work_read_rejects_any_query() {
        let request = |uri: &str| {
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("request")
        };
        assert!(work_query(&request("/crm/work")).is_ok());
        assert!(work_query(&request("/crm/work?")).is_ok());
        assert_eq!(
            work_query(&request("/crm/work?view=all")).unwrap_err().code,
            "CRM_WORK_REQUEST_INVALID"
        );
        assert_eq!(
            work_query(&request("/crm/work?leadId=lead-1"))
                .unwrap_err()
                .code,
            "CRM_WORK_REQUEST_INVALID"
        );
    }

    #[test]
    fn denying_backend_fails_closed() {
        let backend = DenyingCrmWorkHttpBackend;
        let headers = HeaderMap::new();
        let request = CrmWorkHttpRequest {
            host: "acme.jesadakorn.com",
            holding_slug: "acme",
            headers: &headers,
        };
        let mut future = Box::pin(backend.work(request));
        use std::task::{Context, Poll, Waker};
        let mut cx = Context::from_waker(Waker::noop());
        match future.as_mut().poll(&mut cx) {
            Poll::Ready(Err(error)) => assert_eq!(error, source_invalid()),
            other => panic!("denying backend must fail closed, got {other:?}"),
        }
    }

    #[derive(Clone, Debug, Eq, PartialEq)]
    struct Seen {
        host: String,
        holding_slug: String,
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Mode {
        Success,
        Empty,
        Fail,
    }

    struct Probe {
        seen: Arc<Mutex<Vec<Seen>>>,
        mode: Mode,
    }

    fn lead_entry() -> CrmWorkEntry {
        CrmWorkEntry {
            id: "lead-1".into(),
            kind: "crm_lead",
            title: "Lead · Deal".into(),
            detail: "Brief".into(),
            href: "/crm/lead-1".into(),
            status: "open".into(),
            updated_at: 100,
            queue: "todo",
            can_act: Some(true),
            action_kind: None,
            responsible_queue: "Owner Name".into(),
            next_action: "Qualify customer needs or record disqualification".into(),
            due_at: 42,
            blocker: None,
            relationships: vec!["assigned"],
        }
    }

    fn activity_entry() -> CrmWorkEntry {
        CrmWorkEntry {
            id: "act-1".into(),
            kind: "crm_activity",
            title: "CRM activity · Call".into(),
            detail: "Discuss".into(),
            href: "/crm/lead-1#crm-activities".into(),
            status: "open".into(),
            updated_at: 2,
            queue: "todo",
            can_act: None,
            action_kind: None,
            responsible_queue: "Owner Name".into(),
            next_action: "Call".into(),
            due_at: 7,
            blocker: None,
            relationships: vec!["assigned"],
        }
    }

    impl CrmWorkHttpBackend for Probe {
        fn work<'a>(
            &'a self,
            request: CrmWorkHttpRequest<'a>,
        ) -> CrmWorkHttpFuture<'a, Vec<CrmWorkEntry>> {
            self.seen.lock().unwrap().push(Seen {
                host: request.host.to_owned(),
                holding_slug: request.holding_slug.to_owned(),
            });
            Box::pin(async move {
                match self.mode {
                    Mode::Success => Ok(vec![lead_entry(), activity_entry()]),
                    Mode::Empty => Ok(Vec::new()),
                    Mode::Fail => Err(source_invalid()),
                }
            })
        }
    }

    const HOST: &str = "acme.example.test";
    const PATH: &str = "/api/v1/holdings/acme/crm/work";
    const EXPECTED: &str = r##"[{"id":"lead-1","type":"crm_lead","title":"Lead · Deal","detail":"Brief","href":"/crm/lead-1","status":"open","updatedAt":100,"queue":"todo","canAct":true,"responsibleQueue":"Owner Name","nextAction":"Qualify customer needs or record disqualification","dueAt":42,"blocker":null,"relationships":["assigned"]},{"id":"act-1","type":"crm_activity","title":"CRM activity · Call","detail":"Discuss","href":"/crm/lead-1#crm-activities","status":"open","updatedAt":2,"queue":"todo","responsibleQueue":"Owner Name","nextAction":"Call","dueAt":7,"blocker":null,"relationships":["assigned"]}]"##;
    const ERR_MALFORMED: &str = r#"{"error":{"code":"CRM_WORK_REQUEST_INVALID","message":"Use one bounded CRM work read."}}"#;
    const ERR_NOT_FOUND: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const ERR_SOURCE: &str = r#"{"error":{"code":"CRM_WORK_SOURCE_INVALID","message":"The CRM work source is not available."}}"#;

    async fn serve_backend(
        backend: Arc<dyn CrmWorkHttpBackend>,
    ) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let router = crm_work_http_router(vec![CrmWorkHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (addr, server)
    }

    async fn roundtrip(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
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
        let head = text.split("\r\n\r\n").next().unwrap_or("").to_lowercase();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, head, body)
    }

    fn get(path: &str, host: &str, body: Option<&str>) -> String {
        let mut request = format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n");
        if let Some(body) = body {
            request.push_str(&format!("Content-Length: {}\r\n", body.len()));
        }
        request.push_str("Connection: close\r\n\r\n");
        if let Some(body) = body {
            request.push_str(body);
        }
        request
    }

    #[tokio::test]
    async fn success_body_is_exact_bare_work_item_array() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = serve_backend(Arc::new(Probe {
            seen: seen.clone(),
            mode: Mode::Success,
        }))
        .await;
        let (status, head, body) = roundtrip(addr, get(PATH, HOST, None)).await;
        assert_eq!(status, 200);
        assert_eq!(body, EXPECTED);
        assert!(head.contains("content-type: application/json"), "{head}");
        assert!(head.contains("cache-control: private, no-store"), "{head}");
        assert!(head.contains("referrer-policy: no-referrer"), "{head}");
        assert!(head.contains("x-content-type-options: nosniff"), "{head}");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [Seen {
                host: HOST.into(),
                holding_slug: "acme".into()
            }]
        );
        // An empty query (`?`) is no query; the body is identical.
        let (status, _, body) = roundtrip(addr, get(&format!("{PATH}?"), HOST, None)).await;
        assert_eq!(status, 200);
        assert_eq!(body, EXPECTED);
        server.abort();
    }

    #[tokio::test]
    async fn error_bodies_are_exact_for_every_router_branch() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (addr, server) = serve_backend(Arc::new(Probe {
            seen: seen.clone(),
            mode: Mode::Success,
        }))
        .await;
        for (label, raw, status, expected) in [
            (
                "any query",
                get(&format!("{PATH}?view=all"), HOST, None),
                422,
                ERR_MALFORMED,
            ),
            (
                "non-empty body",
                get(PATH, HOST, Some("x")),
                422,
                ERR_MALFORMED,
            ),
            (
                "unknown host",
                get(PATH, "unknown.example.test", None),
                404,
                ERR_NOT_FOUND,
            ),
            (
                "unknown holding",
                get("/api/v1/holdings/other/crm/work", HOST, None),
                404,
                ERR_NOT_FOUND,
            ),
        ] {
            let (got, _, body) = roundtrip(addr, raw).await;
            assert_eq!(got, status, "{label}");
            assert_eq!(body, expected, "{label}");
        }
        assert!(seen.lock().unwrap().is_empty());
        server.abort();

        for backend in [
            Arc::new(Probe {
                seen: Arc::new(Mutex::new(Vec::new())),
                mode: Mode::Fail,
            }) as Arc<dyn CrmWorkHttpBackend>,
            Arc::new(DenyingCrmWorkHttpBackend),
        ] {
            let (addr, server) = serve_backend(backend).await;
            let (status, _, body) = roundtrip(addr, get(PATH, HOST, None)).await;
            assert_eq!(status, 503);
            assert_eq!(body, ERR_SOURCE);
            server.abort();
        }
    }

    #[tokio::test]
    async fn wrong_method_is_405_and_empty_queue_is_exact() {
        let (addr, server) = serve_backend(Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            mode: Mode::Empty,
        }))
        .await;
        let post = format!(
            "POST {PATH} HTTP/1.1\r\nHost: {HOST}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let (status, _, body) = roundtrip(addr, post).await;
        assert_eq!(status, 405);
        assert_eq!(body, "");
        let (status, _, body) = roundtrip(addr, get(PATH, HOST, None)).await;
        assert_eq!(status, 200);
        assert_eq!(body, "[]");
        server.abort();
    }

    #[tokio::test]
    async fn error_response_maps_every_kind_to_exact_status_and_body() {
        for (kind, status) in [
            (FailureKind::InvalidInput, StatusCode::UNPROCESSABLE_ENTITY),
            (FailureKind::Unauthenticated, StatusCode::UNAUTHORIZED),
            (FailureKind::Forbidden, StatusCode::FORBIDDEN),
            (FailureKind::NotFound, StatusCode::NOT_FOUND),
            (FailureKind::Conflict, StatusCode::CONFLICT),
            (FailureKind::Unavailable, StatusCode::SERVICE_UNAVAILABLE),
        ] {
            let response = error_response(BusinessError::new(kind, "X_CODE", "X message."));
            assert_eq!(response.status(), status);
            let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            assert_eq!(
                bytes.as_ref(),
                &br#"{"error":{"code":"X_CODE","message":"X message."}}"#[..]
            );
        }
    }

    #[test]
    fn unique_header_rejects_duplicate_and_non_text_host() {
        let mut duplicate = HeaderMap::new();
        duplicate.append(header::HOST, HeaderValue::from_static(HOST));
        duplicate.append(header::HOST, HeaderValue::from_static(HOST));
        assert_eq!(
            unique_header(&duplicate, header::HOST).unwrap_err().code,
            "CRM_WORK_REQUEST_INVALID"
        );
        let mut non_text = HeaderMap::new();
        non_text.append(header::HOST, HeaderValue::from_bytes(&[0xff]).unwrap());
        assert_eq!(
            unique_header(&non_text, header::HOST).unwrap_err().code,
            "CRM_WORK_REQUEST_INVALID"
        );
        let mut single = HeaderMap::new();
        single.append(header::HOST, HeaderValue::from_static(HOST));
        assert_eq!(unique_header(&single, header::HOST).unwrap(), Some(HOST));
    }
}
