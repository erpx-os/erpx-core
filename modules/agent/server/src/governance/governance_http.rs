//! Native Agent governance HTTP ingress.
//!
//! Transport facts only: a registered Host/Holding target, one bounded GET/POST
//! and the idempotency/origin contract. Current Account authority, Agent
//! policy, snapshots, receipts, audit and outbox remain composition
//! responsibilities behind the backend trait. This router does not serve the
//! platform-owned Agent evidence audit read.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;
const KEY_LIMIT: usize = 180;

pub type AgentGovernanceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct AgentGovernanceHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct AgentGovernanceHttpCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a str,
    pub body: serde_json::Value,
}

pub trait AgentGovernanceHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: AgentGovernanceHttpReadRequest<'a>,
    ) -> AgentGovernanceHttpFuture<'a, serde_json::Value>;
    fn command<'a>(
        &'a self,
        request: AgentGovernanceHttpCommandRequest<'a>,
    ) -> AgentGovernanceHttpFuture<'a, serde_json::Value>;
}

pub struct AgentGovernanceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn AgentGovernanceHttpBackend>,
}

struct AgentGovernanceHttpState {
    targets: BTreeMap<(String, String), AgentGovernanceHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "AGENT_REQUEST_INVALID",
        "Use one bounded Agent governance request.",
    )
}
fn key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}
/// Retained TS route rule: a body without an entity (including a non-object
/// JSON body) is an `AGENT_ENTITY_REQUIRED` command error, not malformed.
fn entity_required() -> BusinessError {
    BusinessError::invalid(
        "AGENT_ENTITY_REQUIRED",
        "Choose an Agent governance command.",
    )
}
fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "AGENT_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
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
fn bounded(body: serde_json::Value) -> Response {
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
fn respond(result: Result<serde_json::Value, BusinessError>) -> Response {
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}
fn target<'a>(
    state: &'a AgentGovernanceHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a AgentGovernanceHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn require_origin(
    target: &AgentGovernanceHttpTarget,
    headers: &HeaderMap,
    mutation: bool,
) -> Result<(), BusinessError> {
    let origin = unique_header(headers, header::ORIGIN)?;
    if mutation && origin != Some(target.origin.as_str())
        || origin.is_some_and(|value| value != target.origin)
    {
        return Err(origin_forbidden());
    }
    Ok(())
}

async fn read(
    State(state): State<Arc<AgentGovernanceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result: Result<serde_json::Value, BusinessError> = async move {
        let target = target(&state, &headers, &slug)?;
        require_origin(target, &headers, false)?;
        target
            .backend
            .read(AgentGovernanceHttpReadRequest {
                host: unique_header(&headers, header::HOST)?.ok_or_else(missing)?,
                holding_slug: &slug,
                headers: &headers,
            })
            .await
    }
    .await;
    respond(result)
}

async fn command(
    State(state): State<Arc<AgentGovernanceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return error_response(malformed()),
    };
    let result: Result<serde_json::Value, BusinessError> = async move {
        let target = target(&state, &headers, &slug)?;
        require_origin(target, &headers, true)?;
        let key = unique_header(&headers, HeaderName::from_static("idempotency-key"))?
            .ok_or_else(key_required)?;
        if key.chars().count() < 8 || key.chars().count() > KEY_LIMIT || key.chars().any(char::is_control) {
            return Err(key_required());
        }
        let value: serde_json::Value = serde_json::from_slice(&body).map_err(|_| malformed())?;
        if !value.is_object() {
            return Err(entity_required());
        }
        target
            .backend
            .command(AgentGovernanceHttpCommandRequest {
                host: unique_header(&headers, header::HOST)?.ok_or_else(missing)?,
                holding_slug: &slug,
                headers: &headers,
                key,
                body: value,
            })
            .await
    }
    .await;
    respond(result)
}

pub fn agent_governance_http_router(
    targets: Vec<AgentGovernanceHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(governance_state(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/agents",
            get(read).post(command),
        )
        .with_state(state))
}

pub fn agent_governance_command_http_router(
    targets: Vec<AgentGovernanceHttpTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(governance_state(targets)?);
    Ok(Router::new()
        .route("/api/v1/holdings/{holding_slug}/agents", post(command))
        .with_state(state))
}

fn governance_state(
    targets: Vec<AgentGovernanceHttpTarget>,
) -> Result<AgentGovernanceHttpState, BusinessError> {
    let mut map = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || map
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if map.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(AgentGovernanceHttpState { targets: map })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    struct Probe {
        fail: Option<BusinessError>,
        commands: Arc<Mutex<Vec<(String, String)>>>,
    }

    impl AgentGovernanceHttpBackend for Probe {
        fn read<'a>(
            &'a self,
            _request: AgentGovernanceHttpReadRequest<'a>,
        ) -> AgentGovernanceHttpFuture<'a, serde_json::Value> {
            Box::pin(async move {
                if let Some(error) = self.fail.clone() {
                    return Err(error);
                }
                Ok(serde_json::json!({
                    "agents": [{"id": "agent-1", "status": "approved"}],
                    "pools": [],
                    "assignments": [],
                }))
            })
        }

        fn command<'a>(
            &'a self,
            request: AgentGovernanceHttpCommandRequest<'a>,
        ) -> AgentGovernanceHttpFuture<'a, serde_json::Value> {
            Box::pin(async move {
                self.commands.lock().unwrap().push((
                    request.key.to_owned(),
                    request
                        .body
                        .get("entity")
                        .and_then(serde_json::Value::as_str)
                        .unwrap_or_default()
                        .to_owned(),
                ));
                if let Some(error) = self.fail.clone() {
                    return Err(error);
                }
                Ok(serde_json::json!({"id": "agent-agent-key-1", "status": "draft", "version": 1}))
            })
        }
    }

    fn target(
        host: &str,
        slug: &str,
        fail: Option<BusinessError>,
        commands: Arc<Mutex<Vec<(String, String)>>>,
    ) -> AgentGovernanceHttpTarget {
        AgentGovernanceHttpTarget {
            host: host.into(),
            holding_slug: slug.into(),
            origin: format!("https://{host}"),
            backend: Arc::new(Probe {
                fail,
                commands,
            }),
        }
    }

    fn exact_error(code: &str, message: &str) -> serde_json::Value {
        serde_json::json!({"error": {"code": code, "message": message}})
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
        let bytes = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw.as_bytes()).await.unwrap();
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
        let headers = text
            .split("\r\n\r\n")
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, headers, body)
    }

    async fn serve(router: Router) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    fn post(path: &str, host: &str, origin: Option<&str>, key: Option<&str>, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\n{}Content-Type: application/json\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            origin.map(|value| format!("Origin: {value}\r\n")).unwrap_or_default(),
            key.map(|value| format!("Idempotency-Key: {value}\r\n")).unwrap_or_default(),
            body.len()
        )
    }

    #[test]
    fn configuration_requires_exact_distinct_targets() {
        let commands = Arc::new(Mutex::new(Vec::new()));
        let ok = target("acme.example.test", "acme", None, commands.clone());
        assert!(agent_governance_http_router(vec![AgentGovernanceHttpTarget {
            host: ok.host.clone(),
            holding_slug: ok.holding_slug.clone(),
            origin: ok.origin.clone(),
            backend: ok.backend.clone(),
        }])
        .is_ok());
        let duplicate = agent_governance_http_router(vec![
            target("acme.example.test", "acme", None, commands.clone()),
            target("acme.example.test", "acme", None, commands.clone()),
        ])
        .unwrap_err();
        assert_eq!(duplicate.code, "AGENT_CONFIGURATION_INVALID");
        assert_eq!(duplicate.message, "Use exact distinct registered Holding targets.");
        let bad_origin = agent_governance_http_router(vec![AgentGovernanceHttpTarget {
            origin: "http://acme.example.test".into(),
            ..target("acme.example.test", "acme", None, commands)
        }])
        .unwrap_err();
        assert_eq!(bad_origin.code, "AGENT_CONFIGURATION_INVALID");
        let empty = agent_governance_http_router(vec![]).unwrap_err();
        assert_eq!(empty.code, "AGENT_CONFIGURATION_INVALID");
        assert_eq!(empty.message, "Use exact distinct registered Holding targets.");
        let empty_command = agent_governance_command_http_router(vec![]).unwrap_err();
        assert_eq!(empty_command.code, "AGENT_CONFIGURATION_INVALID");
    }

    #[tokio::test]
    async fn actual_router_pins_exact_success_and_error_bodies() {
        let commands = Arc::new(Mutex::new(Vec::new()));
        let router = agent_governance_http_router(vec![
            target("acme.example.test", "acme", None, commands.clone()),
            target(
                "fail.example.test",
                "fail",
                Some(BusinessError::new(
                    FailureKind::Conflict,
                    "CONFLICT",
                    "Synthetic changed source.",
                )),
                commands.clone(),
            ),
        ])
        .unwrap();
        let (addr, server) = serve(router).await;
        let path = "/api/v1/holdings/acme/agents";

        let (status, headers, body) = http(
            addr,
            format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"),
        )
        .await;
        let expected = serde_json::json!({"data": {"agents": [{"id": "agent-1", "status": "approved"}], "pools": [], "assignments": []}});
        assert_eq!(status, 200);
        assert_eq!(body, serde_json::to_string(&expected).unwrap());
        assert!(headers.contains("cache-control: private, no-store"));
        assert!(headers.contains("referrer-policy: no-referrer"));
        assert!(headers.contains("x-content-type-options: nosniff"));

        let (status, _, body) = http(
            addr,
            "GET /api/v1/holdings/acme/agents HTTP/1.1\r\nHost: other.example.test\r\nConnection: close\r\n\r\n".to_owned(),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body, serde_json::to_string(&exact_error("NOT_FOUND", "Not found.")).unwrap());

        let (status, _, body) = http(
            addr,
            "GET /api/v1/holdings/fail/agents HTTP/1.1\r\nHost: fail.example.test\r\nConnection: close\r\n\r\n".to_owned(),
        )
        .await;
        assert_eq!(status, 409);
        assert_eq!(
            body,
            serde_json::to_string(&exact_error("CONFLICT", "Synthetic changed source.")).unwrap()
        );

        let payload = r#"{"entity":"agent","name":"Support agent"}"#;
        let (status, headers, body) = http(
            addr,
            post(path, "acme.example.test", Some("https://acme.example.test"), Some("agent-key-1"), payload),
        )
        .await;
        let expected = serde_json::json!({"data": {"id": "agent-agent-key-1", "status": "draft", "version": 1}});
        assert_eq!(status, 200);
        assert_eq!(body, serde_json::to_string(&expected).unwrap());
        assert!(headers.contains("cache-control: private, no-store"));
        assert_eq!(
            commands.lock().unwrap().as_slice(),
            &[("agent-key-1".to_owned(), "agent".to_owned())]
        );

        for (origin, key, want_status, want) in [
            (
                Some("https://other.example.test"),
                Some("agent-key-1"),
                403,
                exact_error("ORIGIN_FORBIDDEN", "Use the application origin."),
            ),
            (
                Some("https://acme.example.test"),
                None,
                422,
                exact_error("COMMAND_KEY_REQUIRED", "Idempotency-Key is required."),
            ),
            (
                Some("https://acme.example.test"),
                Some("short"),
                422,
                exact_error("COMMAND_KEY_REQUIRED", "Idempotency-Key is required."),
            ),
        ] {
            let (status, _, body) = http(addr, post(path, "acme.example.test", origin, key, payload)).await;
            assert_eq!(status, want_status);
            assert_eq!(body, serde_json::to_string(&want).unwrap());
        }

        for invalid in [r#"[]"#, r#"null"#, r#""string""#, r#"42"#] {
            let (status, _, body) = http(
                addr,
                post(path, "acme.example.test", Some("https://acme.example.test"), Some("agent-key-2"), invalid),
            )
            .await;
            assert_eq!(status, 422, "body: {invalid}");
            assert_eq!(
                body,
                serde_json::to_string(&exact_error(
                    "AGENT_ENTITY_REQUIRED",
                    "Choose an Agent governance command."
                ))
                .unwrap()
            );
        }

        let (status, _, body) = http(
            addr,
            post(path, "acme.example.test", Some("https://acme.example.test"), Some("agent-key-2"), "not-json"),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            serde_json::to_string(&exact_error(
                "AGENT_REQUEST_INVALID",
                "Use one bounded Agent governance request."
            ))
            .unwrap()
        );

        let oversized = format!(r#"{{"entity":"agent","pad":"{}"}}"#, "a".repeat(70_000));
        let (status, _, body) = http(
            addr,
            post(path, "acme.example.test", Some("https://acme.example.test"), Some("agent-key-2"), &oversized),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            serde_json::to_string(&exact_error(
                "AGENT_REQUEST_INVALID",
                "Use one bounded Agent governance request."
            ))
            .unwrap()
        );

        let long_key = "k".repeat(181);
        let (status, _, body) = http(
            addr,
            post(path, "acme.example.test", Some("https://acme.example.test"), Some(&long_key), payload),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            serde_json::to_string(&exact_error("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")).unwrap()
        );

        let (status, _, body) = http(
            addr,
            post(path, "other.example.test", Some("https://other.example.test"), Some("agent-key-1"), payload),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body, serde_json::to_string(&exact_error("NOT_FOUND", "Not found.")).unwrap());

        let (status, _, body) = http(
            addr,
            format!(
                "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: agent-key-2\r\nIdempotency-Key: agent-key-2\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            serde_json::to_string(&exact_error(
                "AGENT_REQUEST_INVALID",
                "Use one bounded Agent governance request."
            ))
            .unwrap()
        );

        let (status, _, body) = http(
            addr,
            "GET /api/v1/holdings/acme/agents HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://other.example.test\r\nConnection: close\r\n\r\n".to_owned(),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(
            body,
            serde_json::to_string(&exact_error("ORIGIN_FORBIDDEN", "Use the application origin.")).unwrap()
        );

        let expected = serde_json::json!({"data": {"id": "agent-agent-key-1", "status": "draft", "version": 1}});
        let (status, _, body) = http(
            addr,
            post(path, "acme.example.test", None, Some("agent-key-3"), payload),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(
            body,
            serde_json::to_string(&exact_error("ORIGIN_FORBIDDEN", "Use the application origin.")).unwrap()
        );

        let bare_body = r#"{"entity":"agent"}"#;
        let (status, _, body) = http(
            addr,
            format!(
                "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: agent-key-4\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{bare_body}",
                bare_body.len()
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body, serde_json::to_string(&expected).unwrap());

        assert_eq!(
            commands.lock().unwrap().as_slice(),
            &[
                ("agent-key-1".to_owned(), "agent".to_owned()),
                ("agent-key-4".to_owned(), "agent".to_owned()),
            ]
        );
        server.abort();
    }

    #[tokio::test]
    async fn command_router_serves_post_only_on_the_exact_path() {
        let commands = Arc::new(Mutex::new(Vec::new()));
        let router =
            agent_governance_command_http_router(vec![target("acme.example.test", "acme", None, commands)])
                .unwrap();
        let (addr, server) = serve(router).await;
        let path = "/api/v1/holdings/acme/agents";

        let (status, _, _) = http(
            addr,
            format!("GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"),
        )
        .await;
        assert_eq!(status, 405);

        let payload = r#"{"entity":"agent"}"#;
        let (status, _, body) = http(
            addr,
            post(path, "acme.example.test", Some("https://acme.example.test"), Some("agent-key-1"), payload),
        )
        .await;
        let expected = serde_json::json!({"data": {"id": "agent-agent-key-1", "status": "draft", "version": 1}});
        assert_eq!(status, 200);
        assert_eq!(body, serde_json::to_string(&expected).unwrap());
        server.abort();
    }
}
