//! Owner-local axum ingress for the native Agent workspace/evidence read.
//!
//! Transport facts only: an exact registered Host/Holding target, one bounded
//! POST with an allow-listed body and the exact target Origin. The caller
//! (composition) owns authority resolution and the read-only Holding unit;
//! this router never opens SQL and never mints an identity.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 16 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");

pub type AgentWorkspaceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// The two read shapes accepted by the router. Unknown fields are rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentWorkspaceHttpKind<'a> {
    Workspace { include_evidence: bool },
    Record { record_kind: &'a str, id: &'a str },
}

fn bounded(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 200
        && !value.chars().any(char::is_control)
}

fn unesc(raw: &[u8]) -> Option<String> {
    let mut out = String::new();
    let mut i = 0;
    while i < raw.len() {
        if raw[i] != b'\\' {
            let ch = std::str::from_utf8(&raw[i..]).ok()?.chars().next()?;
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        let esc = *raw.get(i + 1)?;
        i += 2;
        match esc {
            b'"' => out.push('"'),
            b'\\' => out.push('\\'),
            b'/' => out.push('/'),
            b'b' => out.push('\u{8}'),
            b'f' => out.push('\u{c}'),
            b'n' => out.push('\n'),
            b'r' => out.push('\r'),
            b't' => out.push('\t'),
            b'u' => {
                let hex = |at: usize| -> Option<u32> {
                    let text = std::str::from_utf8(raw.get(at..at + 4)?).ok()?;
                    u32::from_str_radix(text, 16).ok()
                };
                let mut cp = hex(i)?;
                i += 4;
                if (0xd800..0xdc00).contains(&cp) {
                    if raw.get(i) != Some(&b'\\') || raw.get(i + 1) != Some(&b'u') {
                        return None;
                    }
                    let lo = hex(i + 2)?;
                    if !(0xdc00..0xe000).contains(&lo) {
                        return None;
                    }
                    cp = 0x10000 + ((cp - 0xd800) << 10) + (lo - 0xdc00);
                    i += 6;
                }
                out.push(char::from_u32(cp)?);
            }
            _ => return None,
        }
    }
    Some(out)
}

fn dup_key(body: &[u8]) -> bool {
    let mut seen = BTreeSet::new();
    let mut depth = 0i32;
    let mut i = 0;
    while i < body.len() {
        match body[i] {
            b'"' => {
                let start = i + 1;
                i += 1;
                while i < body.len() && body[i] != b'"' {
                    if body[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                if depth == 1 {
                    let mut j = i + 1;
                    while j < body.len() && matches!(body[j], b' ' | b'\t' | b'\n' | b'\r') {
                        j += 1;
                    }
                    if j < body.len() && body[j] == b':' {
                        match unesc(&body[start..i.min(body.len())]) {
                            Some(key) => {
                                if !seen.insert(key) {
                                    return true;
                                }
                            }
                            None => return true,
                        }
                    }
                }
                i += 1;
            }
            b'{' | b'[' => {
                depth += 1;
                i += 1;
            }
            b'}' | b']' => {
                depth -= 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    false
}

pub(crate) fn parse_kind(value: &Value) -> Result<AgentWorkspaceHttpKind<'_>, BusinessError> {
    let object = value.as_object().ok_or_else(invalid)?;
    let keys: BTreeSet<&str> = object.keys().map(String::as_str).collect();
    match object.get("kind").and_then(Value::as_str) {
        Some("workspace") => {
            if keys != BTreeSet::from(["kind", "includeEvidence"]) {
                return Err(invalid());
            }
            let include_evidence = object
                .get("includeEvidence")
                .and_then(Value::as_bool)
                .ok_or_else(invalid)?;
            Ok(AgentWorkspaceHttpKind::Workspace { include_evidence })
        }
        Some("record") => {
            if keys != BTreeSet::from(["kind", "recordKind", "id"]) {
                return Err(invalid());
            }
            let record_kind = object
                .get("recordKind")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?;
            if !matches!(record_kind, "agent_invocation" | "agent_session") {
                return Err(invalid());
            }
            let id = object.get("id").and_then(Value::as_str).ok_or_else(invalid)?;
            if !bounded(id) {
                return Err(invalid());
            }
            Ok(AgentWorkspaceHttpKind::Record { record_kind, id })
        }
        _ => Err(invalid()),
    }
}

pub struct AgentWorkspaceHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub holding_id: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: AgentWorkspaceHttpKind<'a>,
}

pub trait AgentWorkspaceHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: AgentWorkspaceHttpReadRequest<'a>,
    ) -> AgentWorkspaceHttpFuture<'a, Value>;
}

pub struct AgentWorkspaceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub holding_id: String,
    pub origin: String,
    pub backend: Arc<dyn AgentWorkspaceHttpBackend>,
}

struct StateData {
    targets: BTreeMap<(String, String), AgentWorkspaceHttpTarget>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "AGENT_WORKSPACE_REQUEST_INVALID",
        "Use one bounded Agent workspace read.",
    )
}
fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the registered Holding origin.",
    )
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "AGENT_WORKSPACE_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_')
}
fn valid_origin(value: &str) -> bool {
    origin_host(value).is_some()
}
fn origin_host(value: &str) -> Option<&str> {
    let host = value.strip_prefix("https://")?;
    let (host, port) = match host.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (host, None),
    };
    if host.is_empty()
        || host
            .bytes()
            .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    {
        return None;
    }
    if port.is_some_and(|port| {
        !(1..=5).contains(&port.chars().count())
            || !port.bytes().all(|byte| byte.is_ascii_digit())
            || port.parse::<u16>().is_err()
    }) {
        return None;
    }
    Some(host)
}
fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}
fn whole(value: &str, min: i64) -> bool {
    value.parse::<i64>().is_ok_and(|parsed| {
        (min..=9_007_199_254_740_991).contains(&parsed) && parsed.to_string() == value
    })
}
fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.encode_utf16().count() <= 200
        && !value.chars().any(char::is_control)
        && !value.contains(',')
}
fn scope_guard(headers: &HeaderMap, record: bool) -> Result<(), BusinessError> {
    let mut cookies = BTreeSet::new();
    for cookie in headers.get_all(header::COOKIE) {
        let value = cookie.to_str().map_err(|_| invalid())?;
        for item in value
            .split(';')
            .map(str::trim)
            .filter(|item| !item.is_empty())
        {
            let (name, _) = item.split_once('=').ok_or_else(invalid)?;
            if !cookies.insert(name) {
                return Err(invalid());
            }
        }
    }
    for name in headers.keys() {
        let name = name.as_str();
        if name.starts_with("x-erpx-actor")
            || name.starts_with("x-erpx-user")
            || name == "x-actor-id"
            || name == "x-user-id"
        {
            return Err(invalid());
        }
    }
    for name in [
        "if-none-match",
        "if-match",
        "if-modified-since",
        "if-unmodified-since",
        "if-range",
    ] {
        if headers.contains_key(HeaderName::from_static(name)) {
            return Err(invalid());
        }
    }
    let mut found = Vec::new();
    for name in [
        "x-erpx-context-company",
        "x-erpx-context-revision",
        "x-erpx-context-assignment",
        "x-erpx-context-assignment-version",
    ] {
        if let Some(value) = unique_header(headers, HeaderName::from_static(name))? {
            found.push(value);
        }
    }
    let complete = found.len() == 4;
    if (!complete && !found.is_empty()) || (record && !complete) {
        return Err(invalid());
    }
    if complete
        && (!identifier(found[0])
            || !whole(found[1], 0)
            || !identifier(found[2])
            || !whole(found[3], 1))
    {
        return Err(invalid());
    }
    for name in ["x-erpx-workspace-branch", "x-erpx-workspace-department"] {
        if let Some(value) = unique_header(headers, HeaderName::from_static(name))?
            && !valid_slug(value)
        {
            return Err(invalid());
        }
    }
    Ok(())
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
fn respond(result: Result<Value, BusinessError>) -> Response {
    let mut response = match result {
        Ok(data) => (StatusCode::OK, Json(serde_json::json!({ "data": data }))).into_response(),
        Err(error) => {
            let (code, message) = match error.kind {
                FailureKind::Forbidden if error.code == "ORIGIN_FORBIDDEN" => {
                    ("ORIGIN_FORBIDDEN", "Use the registered Holding origin.")
                }
                FailureKind::Forbidden => ("FORBIDDEN", "Forbidden."),
                FailureKind::NotFound => ("NOT_FOUND", "Not found."),
                FailureKind::Unauthenticated => ("UNAUTHENTICATED", "Sign in required."),
                FailureKind::InvalidInput => (
                    "AGENT_WORKSPACE_REQUEST_INVALID",
                    "Use one bounded Agent workspace read.",
                ),
                FailureKind::Conflict => ("CONFLICT", "Conflict."),
                FailureKind::Unavailable => (
                    "AGENT_WORKSPACE_READ_UNAVAILABLE",
                    "The Agent workspace read is unavailable.",
                ),
            };
            (
                status(error.kind),
                Json(serde_json::json!({"error":{"code":code,"message":message}})),
            )
                .into_response()
        }
    };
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

async fn read(
    State(state): State<Arc<StateData>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    if request.uri().query().is_some() {
        return respond(Err(invalid()));
    }
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return respond(Err(invalid())),
    };
    let result: Result<Value, BusinessError> = async {
        let host = unique_header(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let origin = unique_header(&headers, ORIGIN_HEADER.clone())?;
        if origin != Some(target.origin.as_str()) {
            return Err(origin_forbidden());
        }
        if unique_header(&headers, header::CONTENT_TYPE)?
            .is_none_or(|value| !value.starts_with("application/json"))
        {
            return Err(invalid());
        }
        let value: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        if dup_key(&body) {
            return Err(invalid());
        }
        let kind = parse_kind(&value)?;
        scope_guard(
            &headers,
            matches!(kind, AgentWorkspaceHttpKind::Record { .. }),
        )?;
        target
            .backend
            .read(AgentWorkspaceHttpReadRequest {
                host,
                holding_slug: &slug,
                holding_id: &target.holding_id,
                headers: &headers,
                kind,
            })
            .await
    }
    .await;
    respond(result)
}

/// Build the owner read router from exact, distinct Holding targets. Any
/// duplicate, malformed or ambiguous target fails closed at construction.
pub fn router_for_holdings(
    targets: Vec<AgentWorkspaceHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut map = BTreeMap::new();
    let mut holding_ids = BTreeSet::new();
    for target in targets {
        if target.host.is_empty()
            || target.host.chars().count() > 255
            || target.host != origin_host(&target.origin).unwrap_or("")
            || !valid_slug(&target.holding_slug)
            || !bounded(&target.holding_id)
            || !valid_origin(&target.origin)
            || !holding_ids.insert(target.holding_id.clone())
            || map
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/agent/workspace-read",
            post(read),
        )
        .with_state(Arc::new(StateData { targets: map })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    struct Noop;
    impl AgentWorkspaceHttpBackend for Noop {
        fn read<'a>(
            &'a self,
            _: AgentWorkspaceHttpReadRequest<'a>,
        ) -> AgentWorkspaceHttpFuture<'a, Value> {
            Box::pin(async { Ok(serde_json::json!({ "agents": [] })) })
        }
    }

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        fail: bool,
    }
    impl AgentWorkspaceHttpBackend for Probe {
        fn read<'a>(
            &'a self,
            request: AgentWorkspaceHttpReadRequest<'a>,
        ) -> AgentWorkspaceHttpFuture<'a, Value> {
            let label = match &request.kind {
                AgentWorkspaceHttpKind::Workspace { include_evidence } => {
                    format!("workspace:{}:{}", request.holding_id, include_evidence)
                }
                AgentWorkspaceHttpKind::Record { record_kind, id } => {
                    format!("record:{}:{}:{}", request.holding_id, record_kind, id)
                }
            };
            self.seen.lock().unwrap().push(label);
            let fail = self.fail;
            Box::pin(async move {
                if fail {
                    Err(BusinessError::new(
                        FailureKind::Unavailable,
                        "AGENT_WORKSPACE_READ_UNAVAILABLE",
                        "The Agent workspace read is unavailable.",
                    ))
                } else {
                    Ok(serde_json::json!({ "agents": [] }))
                }
            })
        }
    }

    struct Leak {
        kind: FailureKind,
        code: &'static str,
    }
    impl AgentWorkspaceHttpBackend for Leak {
        fn read<'a>(
            &'a self,
            _: AgentWorkspaceHttpReadRequest<'a>,
        ) -> AgentWorkspaceHttpFuture<'a, Value> {
            let kind = self.kind;
            let code = self.code;
            Box::pin(async move {
                Err(BusinessError::new(
                    kind,
                    code,
                    "holding-1 finance-private ai-evidence-1",
                ))
            })
        }
    }

    fn target(backend: Arc<dyn AgentWorkspaceHttpBackend>) -> AgentWorkspaceHttpTarget {
        AgentWorkspaceHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            holding_id: "holding-1".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    #[test]
    fn configuration_requires_exact_distinct_targets() {
        let backend: Arc<dyn AgentWorkspaceHttpBackend> = Arc::new(Noop);
        assert!(router_for_holdings(vec![target(backend.clone())]).is_ok());
        assert!(router_for_holdings(vec![target(backend.clone()), target(backend.clone())]).is_err());
        assert!(router_for_holdings(vec![AgentWorkspaceHttpTarget {
            origin: "http://acme.example.test".into(),
            ..target(backend.clone())
        }])
        .is_err());
        assert!(router_for_holdings(vec![AgentWorkspaceHttpTarget {
            host: "other.example.test".into(),
            ..target(backend.clone())
        }])
        .is_err());
        assert!(router_for_holdings(vec![AgentWorkspaceHttpTarget {
            holding_slug: "ACME".into(),
            ..target(backend)
        }])
        .is_err());
    }

    #[test]
    fn parses_only_the_exact_client_bodies() {
        let workspace = serde_json::json!({"kind":"workspace","includeEvidence":false});
        assert_eq!(
            parse_kind(&workspace).unwrap(),
            AgentWorkspaceHttpKind::Workspace {
                include_evidence: false
            }
        );
        let record = serde_json::json!({"kind":"record","recordKind":"agent_session","id":"s-1"});
        assert_eq!(
            parse_kind(&record).unwrap(),
            AgentWorkspaceHttpKind::Record {
                record_kind: "agent_session",
                id: "s-1"
            }
        );
        assert!(parse_kind(&serde_json::json!({"kind":"record","recordKind":"other","id":"s-1"})).is_err());
        assert!(parse_kind(&serde_json::json!({"kind":"workspace","includeEvidence":"false"})).is_err());
        assert!(parse_kind(&serde_json::json!({"kind":"workspace","includeEvidence":true,"extra":1})).is_err());
        for field in ["actor", "actorId", "Actor", "userId", "approved", "APPROVED", "approvedFields", "projection", "view"] {
            let mut body = serde_json::json!({"kind":"workspace","includeEvidence":true});
            body.as_object_mut().unwrap().insert(field.into(), serde_json::json!(true));
            assert!(parse_kind(&body).is_err(), "{field}");
            let mut body = serde_json::json!({"kind":"record","recordKind":"agent_session","id":"s-1"});
            body.as_object_mut().unwrap().insert(field.into(), serde_json::json!("x"));
            assert!(parse_kind(&body).is_err(), "{field}");
        }
        assert!(parse_kind(&serde_json::json!({"kind":"record","recordKind":"agent_session","id":"bad\nid"})).is_err());
        let wide_id = "é".repeat(150);
        assert!(parse_kind(&serde_json::json!({"kind":"record","recordKind":"agent_session","id":wide_id})).is_ok());
        let too_wide = "é".repeat(201);
        assert!(parse_kind(&serde_json::json!({"kind":"record","recordKind":"agent_session","id":too_wide})).is_err());
    }

    #[test]
    fn duplicate_top_level_keys_fail_closed() {
        assert!(dup_key(br#"{"kind":"workspace","kind":"record"}"#));
        assert!(dup_key(br#"{"kind":"workspace","\u006bind":"record"}"#));
        assert!(dup_key(br#"{"kind":"workspace","includeEvidence":true,"includeEvidence":false}"#));
        assert!(!dup_key(br#"{"kind":"workspace","includeEvidence":true}"#));
        assert!(!dup_key(br#"{"kind":{"kind":"x","kind":"y"}}"#));
        assert!(!dup_key(br#"{"kind":"record","id":"a\"kind:b"}"#));
    }

    async fn http_raw(addr: std::net::SocketAddr, raw: String) -> String {
        let bytes = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            bytes
        })
        .await
        .expect("bounded HTTP test exchange");
        String::from_utf8_lossy(&bytes).into_owned()
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, Value) {
        let text = http_raw(addr, raw).await;
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (status, serde_json::from_str(body).unwrap_or(Value::Null))
    }

    async fn serve(router: Router) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    #[tokio::test]
    async fn actual_router_matches_host_holding_and_fails_closed() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = router_for_holdings(vec![target(Arc::new(Probe {
            seen: seen.clone(),
            fail: false,
        }))])
        .unwrap();
        let (addr, server) = serve(router).await;

        let body = r#"{"kind":"record","recordKind":"agent_invocation","id":"ai-evidence-1"}"#;
        let ok = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/agent/workspace-read HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nx-erpx-context-company: company-1\r\nx-erpx-context-revision: 1\r\nx-erpx-context-assignment: assignment-1\r\nx-erpx-context-assignment-version: 1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(ok.0, 200);
        assert_eq!(ok.1["data"]["agents"], serde_json::json!([]));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["record:holding-1:agent_invocation:ai-evidence-1".to_owned()]
        );

        let wrong_host = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/agent/workspace-read HTTP/1.1\r\nHost: other.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(wrong_host.0, 404);

        let wrong_origin = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/agent/workspace-read HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://other.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(wrong_origin.0, 403);

        let bad_body = http(
            addr,
            "POST /api/v1/holdings/acme/agent/workspace-read HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nContent-Length: 20\r\nConnection: close\r\n\r\n{\"kind\":\"workspace\"}".to_owned(),
        )
        .await;
        assert_eq!(bad_body.0, 422);
        server.abort();
    }

    #[tokio::test]
    async fn caller_supplied_actor_approved_and_projection_never_reach_backend() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = router_for_holdings(vec![target(Arc::new(Probe {
            seen: seen.clone(),
            fail: false,
        }))])
        .unwrap();
        let (addr, server) = serve(router).await;
        let send = |path: &str, body: &str| {
            format!(
                "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };

        let smuggled = r#"{"kind":"workspace","includeEvidence":true,"actor":"a-1","approved":true,"approvedFields":["kind"],"projection":"evidence"}"#;
        let denied = http(addr, send("/api/v1/holdings/acme/agent/workspace-read", smuggled)).await;
        assert_eq!(denied.0, 422);
        assert_eq!(denied.1["error"]["code"], "AGENT_WORKSPACE_REQUEST_INVALID");

        let valid_body = r#"{"kind":"workspace","includeEvidence":true}"#;
        let denied = http(
            addr,
            send(
                "/api/v1/holdings/acme/agent/workspace-read?projection=evidence&actor=a-1&approved=true",
                valid_body,
            ),
        )
        .await;
        assert_eq!(denied.0, 422);

        let duplicated = r#"{"kind":"workspace","includeEvidence":true,"includeEvidence":false}"#;
        let denied = http(addr, send("/api/v1/holdings/acme/agent/workspace-read", duplicated)).await;
        assert_eq!(denied.0, 422);

        let escaped = r#"{"kind":"workspace","includeEvidence":true,"\u006bncludeEvidence":false}"#;
        let denied = http(addr, send("/api/v1/holdings/acme/agent/workspace-read", escaped)).await;
        assert_eq!(denied.0, 422);

        assert!(seen.lock().unwrap().is_empty());

        let ok = http(addr, send("/api/v1/holdings/acme/agent/workspace-read", valid_body)).await;
        assert_eq!(ok.0, 200);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["workspace:holding-1:true".to_owned()]
        );
        server.abort();
    }

    #[tokio::test]
    async fn duplicate_or_partial_scope_headers_never_reach_backend() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = router_for_holdings(vec![target(Arc::new(Probe {
            seen: seen.clone(),
            fail: false,
        }))])
        .unwrap();
        let (addr, server) = serve(router).await;
        let body = r#"{"kind":"workspace","includeEvidence":true}"#;
        let send = |extra: &str| {
            format!(
                "POST /api/v1/holdings/acme/agent/workspace-read HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        for extra in [
            "x-erpx-context-company: company-1\r\nx-erpx-context-company: company-2\r\nx-erpx-context-assignment: assignment-1\r\nx-erpx-context-revision: 1\r\nx-erpx-context-assignment-version: 1\r\n",
            "x-erpx-context-company: company-1\r\n",
            "x-erpx-context-assignment: assignment-1\r\n",
            "x-erpx-workspace-branch: branch-1\r\nx-erpx-workspace-branch: branch-2\r\n",
            "x-erpx-workspace-branch: Bad_Branch\r\n",
            "x-erpx-workspace-department: dept 1\r\n",
        ] {
            let denied = http(addr, send(extra)).await;
            assert_eq!(denied.0, 422, "{extra}");
            assert_eq!(denied.1["error"]["code"], "AGENT_WORKSPACE_REQUEST_INVALID");
        }
        assert!(seen.lock().unwrap().is_empty());
        let ok = http(
            addr,
            send(
                "x-erpx-context-company: company-1\r\nx-erpx-context-assignment: assignment-1\r\nx-erpx-context-revision: 1\r\nx-erpx-context-assignment-version: 1\r\nx-erpx-workspace-branch: branch-1\r\nx-erpx-workspace-department: department-1\r\n",
            ),
        )
        .await;
        assert_eq!(ok.0, 200);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["workspace:holding-1:true".to_owned()]
        );
        server.abort();
    }

    #[tokio::test]
    async fn record_read_requires_complete_canonical_context() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = router_for_holdings(vec![target(Arc::new(Probe {
            seen: seen.clone(),
            fail: false,
        }))])
        .unwrap();
        let (addr, server) = serve(router).await;
        let body = r#"{"kind":"record","recordKind":"agent_session","id":"s-1"}"#;
        let send = |extra: &str| {
            format!(
                "POST /api/v1/holdings/acme/agent/workspace-read HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        let ctx = |company: &str, revision: &str, assignment: &str, version: &str| {
            format!(
                "x-erpx-context-company: {company}\r\nx-erpx-context-revision: {revision}\r\nx-erpx-context-assignment: {assignment}\r\nx-erpx-context-assignment-version: {version}\r\n"
            )
        };
        for extra in [
            String::new(),
            "x-erpx-context-company: company-1\r\n".to_owned(),
            ctx("company-1", "007", "assignment-1", "1"),
            ctx("company-1", "abc", "assignment-1", "1"),
            ctx("company-1", "-1", "assignment-1", "1"),
            ctx("company-1", "1.0", "assignment-1", "1"),
            ctx("company-1", "9007199254740992", "assignment-1", "1"),
            ctx("company-1", "1", "assignment-1", "0"),
            ctx("company-1", "1", "assignment-1", "01"),
            ctx(&"a".repeat(201), "1", "assignment-1", "1"),
        ] {
            let denied = http(addr, send(&extra)).await;
            assert_eq!(denied.0, 422, "{extra}");
            assert_eq!(denied.1["error"]["code"], "AGENT_WORKSPACE_REQUEST_INVALID");
        }
        assert!(seen.lock().unwrap().is_empty());
        let ok = http(addr, send(&ctx("company-1", "0", "assignment-1", "1"))).await;
        assert_eq!(ok.0, 200);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["record:holding-1:agent_session:s-1".to_owned()]
        );
        server.abort();
    }

    #[tokio::test]
    async fn repeated_selector_and_actor_hint_headers_never_reach_backend() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = router_for_holdings(vec![target(Arc::new(Probe {
            seen: seen.clone(),
            fail: false,
        }))])
        .unwrap();
        let (addr, server) = serve(router).await;
        let send = |body: &str, extra: &str| {
            format!(
                "POST /api/v1/holdings/acme/agent/workspace-read HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        let ctx = "x-erpx-context-company: company-1\r\nx-erpx-context-revision: 1\r\nx-erpx-context-assignment: assignment-1\r\nx-erpx-context-assignment-version: 1\r\n";
        let record = r#"{"kind":"record","recordKind":"agent_session","id":"s-1"}"#;
        let workspace = r#"{"kind":"workspace","includeEvidence":true}"#;
        for (body, extra) in [
            (record, format!("{ctx}x-erpx-context-assignment-version: 2\r\n")),
            (record, format!("{ctx}x-erpx-context-company: company-2\r\n")),
            (record, format!("{ctx}x-erpx-actor-id: victim-1\r\n")),
            (workspace, "x-erpx-user-id: victim-1\r\n".to_owned()),
            (workspace, "x-actor-id: victim-1\r\n".to_owned()),
        ] {
            let denied = http(addr, send(body, &extra)).await;
            assert_eq!(denied.0, 422, "{extra}");
            assert_eq!(denied.1["error"]["code"], "AGENT_WORKSPACE_REQUEST_INVALID");
        }
        assert!(seen.lock().unwrap().is_empty());
        let ok = http(addr, send(record, ctx)).await;
        assert_eq!(ok.0, 200);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["record:holding-1:agent_session:s-1".to_owned()]
        );
        server.abort();
    }

    #[tokio::test]
    async fn comma_joined_duplicate_scope_selectors_never_reach_backend() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = router_for_holdings(vec![target(Arc::new(Probe {
            seen: seen.clone(),
            fail: false,
        }))])
        .unwrap();
        let (addr, server) = serve(router).await;
        let send = |body: &str, extra: &str| {
            format!(
                "POST /api/v1/holdings/acme/agent/workspace-read HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        let ctx = |company: &str, assignment: &str| {
            format!(
                "x-erpx-context-company: {company}\r\nx-erpx-context-revision: 1\r\nx-erpx-context-assignment: {assignment}\r\nx-erpx-context-assignment-version: 1\r\n"
            )
        };
        let record = r#"{"kind":"record","recordKind":"agent_session","id":"s-1"}"#;
        let workspace = r#"{"kind":"workspace","includeEvidence":true}"#;
        for (body, extra) in [
            (record, ctx("company-1, company-2", "assignment-1")),
            (record, ctx("company-1", "assignment-1, assignment-2")),
            (workspace, ctx("company-1,company-2", "assignment-1")),
            (workspace, ctx("company-1", "assignment-1,assignment-2")),
        ] {
            let denied = http(addr, send(body, &extra)).await;
            assert_eq!(denied.0, 422, "{extra}");
            assert_eq!(denied.1["error"]["code"], "AGENT_WORKSPACE_REQUEST_INVALID");
        }
        assert!(seen.lock().unwrap().is_empty());
        let ok = http(addr, send(record, &ctx("company-1", "assignment-1"))).await;
        assert_eq!(ok.0, 200);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["record:holding-1:agent_session:s-1".to_owned()]
        );
        server.abort();
    }

    #[tokio::test]
    async fn duplicated_cookie_binding_identifiers_never_reach_backend() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = router_for_holdings(vec![target(Arc::new(Probe {
            seen: seen.clone(),
            fail: false,
        }))])
        .unwrap();
        let (addr, server) = serve(router).await;
        let send = |body: &str, extra: &str| {
            format!(
                "POST /api/v1/holdings/acme/agent/workspace-read HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        let ctx = "x-erpx-context-company: company-1\r\nx-erpx-context-revision: 1\r\nx-erpx-context-assignment: assignment-1\r\nx-erpx-context-assignment-version: 1\r\n";
        let record = r#"{"kind":"record","recordKind":"agent_session","id":"s-1"}"#;
        let workspace = r#"{"kind":"workspace","includeEvidence":true}"#;
        for (body, extra) in [
            (workspace, "Cookie: session=one\r\nCookie: session=two\r\n".to_owned()),
            (workspace, "Cookie: session=one; session=one\r\n".to_owned()),
            (record, format!("{ctx}Cookie: device=one\r\nCookie: device=two\r\n")),
        ] {
            let denied = http(addr, send(body, &extra)).await;
            assert_eq!(denied.0, 422, "{extra}");
            assert_eq!(denied.1["error"]["code"], "AGENT_WORKSPACE_REQUEST_INVALID");
        }
        assert!(seen.lock().unwrap().is_empty());
        let ok = http(
            addr,
            send(workspace, "Cookie: session=one\r\nCookie: other=two\r\n"),
        )
        .await;
        assert_eq!(ok.0, 200);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["workspace:holding-1:true".to_owned()]
        );
        server.abort();
    }

    #[tokio::test]
    async fn backend_failure_maps_to_503_error_envelope() {
        let router = router_for_holdings(vec![target(Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            fail: true,
        }))])
        .unwrap();
        let (addr, server) = serve(router).await;
        let body = r#"{"kind":"workspace","includeEvidence":true}"#;
        let response = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/agent/workspace-read HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(response.0, 503);
        assert_eq!(response.1["error"]["code"], "AGENT_WORKSPACE_READ_UNAVAILABLE");
        server.abort();
    }

    #[tokio::test]
    async fn denied_and_unknown_bindings_never_leak_values_or_cache() {
        for (kind, code, want_status, want_code) in [
            (FailureKind::Forbidden, "LEAKED_BINDING_CODE", 403, "FORBIDDEN"),
            (
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                403,
                "ORIGIN_FORBIDDEN",
            ),
            (FailureKind::NotFound, "LEAKED_BINDING_CODE", 404, "NOT_FOUND"),
            (
                FailureKind::Unauthenticated,
                "LEAKED_BINDING_CODE",
                401,
                "UNAUTHENTICATED",
            ),
            (
                FailureKind::InvalidInput,
                "LEAKED_BINDING_CODE",
                422,
                "AGENT_WORKSPACE_REQUEST_INVALID",
            ),
            (FailureKind::Conflict, "LEAKED_BINDING_CODE", 409, "CONFLICT"),
            (
                FailureKind::Unavailable,
                "LEAKED_BINDING_CODE",
                503,
                "AGENT_WORKSPACE_READ_UNAVAILABLE",
            ),
        ] {
            let router =
                router_for_holdings(vec![target(Arc::new(Leak { kind, code }))]).unwrap();
            let (addr, server) = serve(router).await;
            let body = r#"{"kind":"record","recordKind":"agent_invocation","id":"ai-evidence-1"}"#;
            let raw = http_raw(
                addr,
                format!(
                    "POST /api/v1/holdings/acme/agent/workspace-read HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nx-erpx-context-company: company-1\r\nx-erpx-context-revision: 1\r\nx-erpx-context-assignment: assignment-1\r\nx-erpx-context-assignment-version: 1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                ),
            )
            .await;
            server.abort();
            assert!(raw.starts_with(&format!("HTTP/1.1 {want_status}")), "{raw}");
            assert!(
                raw.to_lowercase()
                    .contains("cache-control: private, no-store"),
                "{raw}"
            );
            assert!(raw.contains(want_code), "{raw}");
            for secret in [
                "LEAKED_BINDING_CODE",
                "holding-1",
                "finance-private",
                "ai-evidence-1",
            ] {
                assert!(!raw.contains(secret), "{raw}");
            }
        }
    }

    #[tokio::test]
    async fn duplicate_pagination_and_conflicting_cursor_never_reach_backend() {
        assert!(dup_key(br#"{"kind":"workspace","limit":10,"limit":20}"#));
        assert!(dup_key(br#"{"kind":"workspace","cursor":"aaa","cursor":"bbb"}"#));
        assert!(dup_key(br#"{"kind":"workspace","lim\u0069t":10,"limit":20}"#));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = router_for_holdings(vec![target(Arc::new(Probe {
            seen: seen.clone(),
            fail: false,
        }))])
        .unwrap();
        let (addr, server) = serve(router).await;
        let send = |path: &str, body: &str| {
            format!(
                "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        let valid = r#"{"kind":"workspace","includeEvidence":true}"#;
        let base = "/api/v1/holdings/acme/agent/workspace-read";
        for (path, body) in [
            (format!("{base}?limit=10&limit=20"), valid),
            (format!("{base}?cursor=aaa&cursor=bbb"), valid),
            (format!("{base}?cursor=aaa&%63ursor=bbb"), valid),
            (
                format!("{base}?cursor=aaa"),
                r#"{"kind":"workspace","includeEvidence":true,"cursor":"bbb"}"#,
            ),
            (
                base.to_owned(),
                r#"{"kind":"workspace","includeEvidence":true,"limit":10,"limit":20}"#,
            ),
            (
                base.to_owned(),
                r#"{"kind":"workspace","includeEvidence":true,"cursor":"aaa","cursor":"bbb"}"#,
            ),
            (
                base.to_owned(),
                r#"{"kind":"workspace","includeEvidence":true,"lim\u0069t":10,"limit":20}"#,
            ),
            (
                base.to_owned(),
                r#"{"kind":"workspace","includeEvidence":true,"limit":10,"cursor":"aaa"}"#,
            ),
            (
                base.to_owned(),
                r#"{"kind":"record","recordKind":"agent_session","id":"s-1","cursor":"aaa","cursor":"bbb"}"#,
            ),
        ] {
            let denied = http(addr, send(&path, body)).await;
            assert_eq!(denied.0, 422, "{path} {body}");
            assert_eq!(denied.1["error"]["code"], "AGENT_WORKSPACE_REQUEST_INVALID");
        }
        assert!(seen.lock().unwrap().is_empty());
        let ok = http(addr, send(base, valid)).await;
        assert_eq!(ok.0, 200);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["workspace:holding-1:true".to_owned()]
        );
        server.abort();
    }

    #[tokio::test]
    async fn conditional_cache_validators_never_reach_backend() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = router_for_holdings(vec![target(Arc::new(Probe {
            seen: seen.clone(),
            fail: false,
        }))])
        .unwrap();
        let (addr, server) = serve(router).await;
        let send = |body: &str, extra: &str| {
            format!(
                "POST /api/v1/holdings/acme/agent/workspace-read HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        let ctx = "x-erpx-context-company: company-1\r\nx-erpx-context-revision: 1\r\nx-erpx-context-assignment: assignment-1\r\nx-erpx-context-assignment-version: 1\r\n";
        let workspace = r#"{"kind":"workspace","includeEvidence":true}"#;
        let record = r#"{"kind":"record","recordKind":"agent_session","id":"s-1"}"#;
        for (body, extra) in [
            (workspace, "If-None-Match: \"stale-role-a-etag\"\r\n".to_owned()),
            (workspace, "If-None-Match: *\r\n".to_owned()),
            (
                workspace,
                "If-None-Match: \"a\"\r\nIf-None-Match: \"b\"\r\n".to_owned(),
            ),
            (workspace, "If-Match: \"stale-role-a-etag\"\r\n".to_owned()),
            (
                workspace,
                "If-Modified-Since: Wed, 21 Oct 2015 07:28:00 GMT\r\n".to_owned(),
            ),
            (
                workspace,
                "If-Unmodified-Since: Wed, 21 Oct 2015 07:28:00 GMT\r\n".to_owned(),
            ),
            (workspace, "If-Range: \"stale-role-a-etag\"\r\n".to_owned()),
            (
                record,
                format!("{ctx}If-None-Match: W/\"stale-role-a-etag\"\r\n"),
            ),
            (
                record,
                format!("{ctx}If-Modified-Since: Wed, 21 Oct 2015 07:28:00 GMT\r\n"),
            ),
        ] {
            let denied = http(addr, send(body, &extra)).await;
            assert_eq!(denied.0, 422, "{extra}");
            assert_eq!(denied.1["error"]["code"], "AGENT_WORKSPACE_REQUEST_INVALID");
        }
        assert!(seen.lock().unwrap().is_empty());
        let raw = http_raw(addr, send(workspace, "")).await;
        server.abort();
        assert!(raw.starts_with("HTTP/1.1 200"), "{raw}");
        let lowered = raw.to_lowercase();
        assert!(lowered.contains("cache-control: private, no-store"), "{raw}");
        assert!(!lowered.contains("etag:"), "{raw}");
        assert!(!lowered.contains("last-modified:"), "{raw}");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["workspace:holding-1:true".to_owned()]
        );
    }

    #[tokio::test]
    async fn mismatched_tenant_path_never_reaches_backend_for_record_or_workspace() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = router_for_holdings(vec![target(Arc::new(Probe {
            seen: seen.clone(),
            fail: false,
        }))])
        .unwrap();
        let (addr, server) = serve(router).await;
        let ctx = "x-erpx-context-company: company-1\r\nx-erpx-context-revision: 1\r\nx-erpx-context-assignment: assignment-1\r\nx-erpx-context-assignment-version: 1\r\n";
        let send = |slug: &str, body: &str| {
            format!(
                "POST /api/v1/holdings/{slug}/agent/workspace-read HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\n{ctx}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        for (slug, body) in [
            ("northstar", r#"{"kind":"workspace","includeEvidence":true}"#),
            ("northstar", r#"{"kind":"record","recordKind":"agent_session","id":"s-1"}"#),
            ("ACME", r#"{"kind":"workspace","includeEvidence":true}"#),
            ("ACME", r#"{"kind":"record","recordKind":"agent_invocation","id":"ai-1"}"#),
        ] {
            let denied = http(addr, send(slug, body)).await;
            assert_eq!(denied.0, 404, "{slug} {body}");
            assert_eq!(denied.1["error"]["code"], "NOT_FOUND");
        }
        assert!(seen.lock().unwrap().is_empty());
        let record = r#"{"kind":"record","recordKind":"agent_session","id":"s-1"}"#;
        let ok = http(addr, send("acme", record)).await;
        assert_eq!(ok.0, 200);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["record:holding-1:agent_session:s-1".to_owned()]
        );
        server.abort();
    }
}
