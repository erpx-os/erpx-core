//! Native CRM pipeline HTTP ingress.
//!
//! Transport facts only: a registered Host/Holding target, one bounded pipeline
//! query and business-error mapping. Normal Account session resolution, the
//! selected Company/branch/department scope, current package admission and the
//! serializable owner unit remain composition responsibilities behind
//! [`CrmPipelineHttpBackend`].
use crate::adapters::commands_http::parse_command;
use crate::domain::accounts::js_trim;
use crate::domain::leads_native::OpportunityChangeInput;
use crate::domain::pipeline::{CrmPipelineQuery, request_invalid};
use serde::Deserialize;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const QUERY_LIMIT: usize = 4 * 1024;
const CLOSE_REASON_MAX: usize = 2_000;

pub type CrmPipelineHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct CrmPipelineHttpReadRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub query: CrmPipelineQuery,
    pub lead_id: Option<&'a str>,
    pub include_support: bool,
}

#[derive(Clone, Debug)]
pub struct CrmPipelineHttpResponse {
    /// Owner read data. The backend adds the validated current context.
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl CrmPipelineHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub struct CrmPipelineHttpCloseRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub lead_id: &'a str,
    pub command: &'a OpportunityChangeInput,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CloseWire {
    action: Option<String>,
    outcome: Option<String>,
    #[serde(rename = "expectedVersion")]
    expected_version: Option<i64>,
    version: Option<i64>,
    #[serde(rename = "leadVersion")]
    lead_version: Option<i64>,
    #[serde(rename = "salesId")]
    sales_id: Option<String>,
    #[serde(rename = "salesVersion")]
    sales_version: Option<i64>,
    #[serde(rename = "lossReason")]
    loss_reason: Option<String>,
    reason: String,
}

fn parse_close(body: &serde_json::Value) -> Result<OpportunityChangeInput, BusinessError> {
    let wire: CloseWire = serde_json::from_value(body.clone()).map_err(|_| malformed())?;
    let action = match (&wire.action, &wire.outcome) {
        (Some(action), None) => action.as_str(),
        (None, Some(outcome)) => match outcome.as_str() {
            "won" => "win",
            "lost" => "lose",
            _ => return Err(malformed()),
        },
        _ => return Err(malformed()),
    };
    if !matches!(action, "win" | "lose") {
        return Err(malformed());
    }
    let expected_version = match (wire.expected_version, wire.version) {
        (Some(value), None) | (None, Some(value)) => value,
        _ => return Err(malformed()),
    };
    let lead_version = match wire.lead_version {
        Some(value) if value >= 1 => value,
        _ => return Err(malformed()),
    };
    if expected_version < 1
        || !(3..=CLOSE_REASON_MAX).contains(&js_trim(&wire.reason).encode_utf16().count())
    {
        return Err(malformed());
    }
    match action {
        "win" => {
            let sales_id = wire.sales_id.as_deref().filter(|value| {
                !value.is_empty()
                    && value.chars().count() <= 200
                    && !value.chars().any(char::is_control)
            });
            if wire.loss_reason.is_some()
                || sales_id.is_none()
                || wire.sales_version.is_none_or(|value| value < 1)
            {
                return Err(malformed());
            }
        }
        "lose" => {
            if wire.sales_id.is_some()
                || wire.sales_version.is_some()
                || !wire.loss_reason.as_deref().is_some_and(|value| {
                    matches!(
                        value,
                        "price" | "availability" | "competitor" | "timing" | "no_response" | "other"
                    )
                })
            {
                return Err(malformed());
            }
        }
        _ => return Err(malformed()),
    }
    Ok(OpportunityChangeInput {
        action: action.to_owned(),
        expected_version,
        lead_version,
        quote_id: None,
        quote_version: None,
        loss_reason: wire.loss_reason,
        sales_id: wire.sales_id,
        sales_version: wire.sales_version,
        reservation_id: None,
        property_id: None,
        reason: wire.reason,
    })
}

/// Composition-owned Account session, scope and owner-unit adapter. The router
/// never mints a session, actor, Company, permission or cross-owner label.
pub trait CrmPipelineHttpBackend: Send + Sync {
    fn read<'a>(
        &'a self,
        request: CrmPipelineHttpReadRequest<'a>,
    ) -> CrmPipelineHttpFuture<'a, CrmPipelineHttpResponse>;
    fn close<'a>(
        &'a self,
        _request: CrmPipelineHttpCloseRequest<'a>,
    ) -> CrmPipelineHttpFuture<'a, CrmPipelineHttpResponse> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "CRM_PIPELINE_CLOSE_UNAVAILABLE",
                "Close requests are unavailable.",
            ))
        })
    }
}

pub struct CrmPipelineHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn CrmPipelineHttpBackend>,
}

struct CrmPipelineHttpState {
    targets: BTreeMap<(String, String), CrmPipelineHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    request_invalid()
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "CRM_PIPELINE_CONFIGURATION_INVALID",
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
fn valid_lead_id(value: &str) -> bool {
    !value.is_empty() && value.encode_utf16().count() <= 200 && !value.chars().any(char::is_control)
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
fn target<'a>(
    state: &'a CrmPipelineHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a CrmPipelineHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn hex(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}
fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex);
            let low = bytes.get(index + 2).copied().and_then(hex);
            let (Some(high), Some(low)) = (high, low) else {
                return Err(malformed());
            };
            out.push(high * 16 + low);
            index += 3;
        } else if bytes[index] == b'+' {
            out.push(b' ');
            index += 1;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| malformed())
}

fn query(request: &Request) -> Result<CrmPipelineQuery, BusinessError> {
    let Some(raw) = request.uri().query() else {
        return Ok(CrmPipelineQuery::default());
    };
    if raw.chars().count() > QUERY_LIMIT {
        return Err(malformed());
    }
    let mut parsed = CrmPipelineQuery::default();
    let mut seen = std::collections::BTreeSet::new();
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name)?;
        let value = percent_decode(value)?;
        if !seen.insert(name.clone()) {
            return Err(malformed());
        }
        match name.as_str() {
            "q" => parsed.search = value,
            "stage" => {
                parsed.stage = if value.is_empty() { None } else { Some(value) };
            }
            "cursor" => parsed.cursor = Some(value),
            _ => return Err(malformed()),
        }
    }
    parsed.validate()?;
    Ok(parsed)
}

fn include_support(request: &Request) -> Result<bool, BusinessError> {
    let Some(raw) = request.uri().query() else {
        return Ok(true);
    };
    if raw.chars().count() > QUERY_LIMIT {
        return Err(malformed());
    }
    let mut include = true;
    let mut seen = std::collections::BTreeSet::new();
    for pair in raw.split('&') {
        if pair.is_empty() {
            continue;
        }
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        let name = percent_decode(name)?;
        let value = percent_decode(value)?;
        if !seen.insert(name.clone()) || name != "support" {
            return Err(malformed());
        }
        include = match value.as_str() {
            "1" => true,
            "0" => false,
            _ => return Err(malformed()),
        };
    }
    Ok(include)
}

pub fn crm_pipeline_http_router(
    targets: Vec<CrmPipelineHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/crm/leads",
            get(read_pipeline),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/crm/leads/{lead_id}",
            get(read_detail),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/crm/leads/{lead_id}/close",
            post(close_lead),
        )
        .with_state(Arc::new(CrmPipelineHttpState {
            targets: configured,
        })))
}

async fn read_pipeline(
    State(state): State<Arc<CrmPipelineHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let query = query(&request)?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        target
            .backend
            .read(CrmPipelineHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                query,
                lead_id: None,
                include_support: true,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn read_detail(
    State(state): State<Arc<CrmPipelineHttpState>>,
    Path((slug, lead_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        if !valid_lead_id(&lead_id) {
            return Err(malformed());
        }
        let include_support = include_support(&request)?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        target
            .backend
            .read(CrmPipelineHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                query: CrmPipelineQuery::default(),
                lead_id: Some(&lead_id),
                include_support,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn close_lead(
    State(state): State<Arc<CrmPipelineHttpState>>,
    Path((slug, lead_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        if !valid_lead_id(&lead_id) {
            return Err(malformed());
        }
        let parsed = parse_command(request, &target.origin, malformed).await?;
        let command = parse_close(&parsed.body)?;
        let reply = target
            .backend
            .close(CrmPipelineHttpCloseRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &parsed.headers,
                key: &parsed.key,
                lead_id: &lead_id,
                command: &command,
            })
            .await?;
        Ok(bounded(reply.value()))
    }
    .await;
    match result {
        Ok(reply) => reply,
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{Body, serve};
    use std::sync::Mutex;

    type Seen = Vec<(Option<String>, bool, String)>;

    type Closed = Vec<(
        String,
        String,
        String,
        String,
        String,
        i64,
        i64,
        Option<String>,
        Option<i64>,
        Option<String>,
    )>;

    type Completed = BTreeMap<
        (String, String, String, String, String),
        (serde_json::Value, CrmPipelineHttpResponse),
    >;

    struct Recording {
        seen: Arc<Mutex<Seen>>,
        closed: Arc<Mutex<Closed>>,
        sessions: Arc<Mutex<BTreeMap<String, String>>>,
        calls: Arc<Mutex<Vec<Option<String>>>>,
        completed: Arc<Mutex<Completed>>,
    }

    fn test_sessions() -> Arc<Mutex<BTreeMap<String, String>>> {
        Arc::new(Mutex::new(BTreeMap::from([(
            "alice-token".to_owned(),
            "alice".to_owned(),
        )])))
    }

    impl CrmPipelineHttpBackend for Recording {
        fn read<'a>(
            &'a self,
            request: CrmPipelineHttpReadRequest<'a>,
        ) -> CrmPipelineHttpFuture<'a, CrmPipelineHttpResponse> {
            Box::pin(async move {
                self.seen.lock().expect("seen").push((
                    request.lead_id.map(str::to_owned),
                    request.include_support,
                    request.query.search.clone(),
                ));
                match request.lead_id {
                    Some("lead-1") => Ok(CrmPipelineHttpResponse {
                        data: serde_json::json!({"row": {"id": "lead-1"}}),
                        context: serde_json::json!({"companyId": "company"}),
                    }),
                    Some(_) => Err(BusinessError::new(
                        FailureKind::NotFound,
                        "CRM_LEAD_NOT_FOUND",
                        "Lead not found in this scope.",
                    )),
                    None => Ok(CrmPipelineHttpResponse {
                        data: serde_json::json!({"items": [], "hasMore": false}),
                        context: serde_json::json!({"companyId": "company"}),
                    }),
                }
            })
        }

        fn close<'a>(
            &'a self,
            request: CrmPipelineHttpCloseRequest<'a>,
        ) -> CrmPipelineHttpFuture<'a, CrmPipelineHttpResponse> {
            Box::pin(async move {
                let presented = request
                    .headers
                    .get("authorization")
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_owned);
                self.calls
                    .lock()
                    .expect("calls")
                    .push(presented.clone());
                let actor = presented
                    .as_deref()
                    .and_then(|value| value.strip_prefix("Bearer "))
                    .and_then(|token| {
                        self.sessions
                            .lock()
                            .expect("sessions")
                            .get(token)
                            .cloned()
                    });
                let Some(actor) = actor else {
                    return Err(BusinessError::new(
                        FailureKind::Unauthenticated,
                        "UNAUTHENTICATED",
                        "Sign in to continue.",
                    ));
                };
                let fingerprint =
                    serde_json::to_value(request.command).expect("command");
                let dedup = (
                    request.host.to_owned(),
                    request.holding_slug.to_owned(),
                    request.lead_id.to_owned(),
                    request.key.as_str().to_owned(),
                    actor,
                );
                {
                    let completed = self.completed.lock().expect("completed");
                    if let Some((done_fingerprint, done_reply)) = completed.get(&dedup) {
                        if *done_fingerprint != fingerprint {
                            return Err(BusinessError::new(
                                FailureKind::Conflict,
                                "CRM_PIPELINE_CLOSE_CONFLICT",
                                "The close request changed. Reload and review before submitting.",
                            ));
                        }
                        return Ok(done_reply.clone());
                    }
                }
                self.closed.lock().expect("closed").push((
                    request.host.to_owned(),
                    request.holding_slug.to_owned(),
                    request.lead_id.to_owned(),
                    request.key.as_str().to_owned(),
                    request.command.action.clone(),
                    request.command.expected_version,
                    request.command.lead_version,
                    request.command.sales_id.clone(),
                    request.command.sales_version,
                    request.command.loss_reason.clone(),
                ));
                let reply = CrmPipelineHttpResponse {
                    data: serde_json::json!({
                        "row": {"id": request.lead_id, "closed": true, "command": serde_json::to_value(request.command).expect("command")}
                    }),
                    context: serde_json::json!({"companyId": "company"}),
                };
                let _ = self
                    .completed
                    .lock()
                    .expect("completed")
                    .insert(dedup, (fingerprint, reply.clone()));
                Ok(reply)
            })
        }
    }

    fn target(backend: Arc<dyn CrmPipelineHttpBackend>) -> CrmPipelineHttpTarget {
        CrmPipelineHttpTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
            backend,
        }
    }

    #[test]
    fn router_accepts_exact_distinct_targets_only() {
        let backend: Arc<dyn CrmPipelineHttpBackend> = Arc::new(Recording {
            seen: Arc::new(Mutex::new(Vec::new())),
            closed: Arc::new(Mutex::new(Vec::new())),
            sessions: test_sessions(),
            calls: Arc::new(Mutex::new(Vec::new())),
            completed: Arc::new(Mutex::new(BTreeMap::new())),
        });
        assert!(crm_pipeline_http_router(vec![target(backend.clone())]).is_ok());
        assert!(crm_pipeline_http_router(vec![target(backend.clone()), target(backend)]).is_err());
    }

    #[test]
    fn lead_ids_are_bounded() {
        assert!(valid_lead_id("lead-1"));
        assert!(!valid_lead_id(""));
        assert!(!valid_lead_id("a\u{0}b"));
        assert!(!valid_lead_id(&"a".repeat(201)));
    }

    #[test]
    fn detail_support_rules_keep_query_bounded() {
        let request = |uri: &str| {
            Request::builder()
                .uri(uri)
                .body(Body::empty())
                .expect("request")
        };
        assert_eq!(
            include_support(&request("/leads/lead-1")).expect("default"),
            true
        );
        assert_eq!(
            include_support(&request("/leads/lead-1?support=0")).expect("off"),
            false
        );
        assert!(include_support(&request("/leads/lead-1?support=2")).is_err());
        assert!(include_support(&request("/leads/lead-1?support=1&support=0")).is_err());
        assert!(include_support(&request("/leads/lead-1?q=x")).is_err());
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        stream.write_all(raw.as_bytes()).await.expect("write");
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.expect("read");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .expect("status");
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
            text,
        )
    }

    fn get(path: &str, host: &str) -> String {
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n")
    }

    fn post(path: &str, host: &str, key: Option<&str>, body: &str) -> String {
        post_auth(path, host, key, body, Some("Bearer alice-token"))
    }

    fn post_auth(
        path: &str,
        host: &str,
        key: Option<&str>,
        body: &str,
        auth: Option<&str>,
    ) -> String {
        let mut raw = format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        if let Some(key) = key {
            raw.push_str(&format!("Idempotency-Key: {key}\r\n"));
        }
        if let Some(auth) = auth {
            raw.push_str(&format!("Authorization: {auth}\r\n"));
        }
        raw.push_str("\r\n");
        raw.push_str(body);
        raw
    }

    #[tokio::test]
    async fn detail_route_forwards_lead_and_list_route_is_unchanged() {
        let seen: Arc<Mutex<Seen>> = Arc::new(Mutex::new(Vec::new()));
        let router =
            crm_pipeline_http_router(vec![target(Arc::new(Recording {
                seen: seen.clone(),
                closed: Arc::new(Mutex::new(Vec::new())),
                sessions: test_sessions(),
                calls: Arc::new(Mutex::new(Vec::new())),
                completed: Arc::new(Mutex::new(BTreeMap::new())),
            }))])
            .expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let host = "acme.example.test";
        let root = "/api/v1/holdings/acme/crm/leads";

        let (status, body, raw) = http(addr, get(&format!("{root}/lead-1"), host)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["row"]["id"], "lead-1");
        assert_eq!(body["context"]["companyId"], "company");
        assert!(raw.contains("cache-control: private, no-store"));

        let (status, body, _) = http(addr, get(&format!("{root}/bogus-9"), host)).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "CRM_LEAD_NOT_FOUND");

        let (status, _, _) = http(addr, get(&format!("{root}/lead-1?support=0"), host)).await;
        assert_eq!(status, 200);

        for path in [
            format!("{root}/lead-1?q=x"),
            format!("{root}/lead-1?support=2"),
            format!("{root}/lead-1?support=1&support=0"),
            format!("{root}?support=0"),
        ] {
            let (status, body, _) = http(addr, get(&path, host)).await;
            assert_eq!(status, 422, "path: {path}");
            assert_eq!(
                body["error"]["code"], "CRM_PIPELINE_REQUEST_INVALID",
                "path: {path}"
            );
        }

        let (status, body, _) =
            http(addr, get(&format!("{root}/lead-1"), "other.example.test")).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");

        let (status, body, _) = http(addr, get(&format!("{root}?q=Acme"), host)).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["items"], serde_json::json!([]));

        assert_eq!(
            seen.lock().expect("seen").clone(),
            vec![
                (Some("lead-1".to_owned()), true, String::new()),
                (Some("bogus-9".to_owned()), true, String::new()),
                (Some("lead-1".to_owned()), false, String::new()),
                (None, true, "Acme".to_owned()),
            ]
        );
        server.abort();
    }

    #[tokio::test]
    async fn duplicate_detail_reads_are_idempotent_and_tenant_scoped() {
        let seen: Arc<Mutex<Seen>> = Arc::new(Mutex::new(Vec::new()));
        let router =
            crm_pipeline_http_router(vec![target(Arc::new(Recording {
                seen: seen.clone(),
                closed: Arc::new(Mutex::new(Vec::new())),
                sessions: test_sessions(),
                calls: Arc::new(Mutex::new(Vec::new())),
                completed: Arc::new(Mutex::new(BTreeMap::new())),
            }))])
            .expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let host = "acme.example.test";
        let root = "/api/v1/holdings/acme/crm/leads";

        let (first_status, first_body, _) = http(addr, get(&format!("{root}/lead-1"), host)).await;
        let (again_status, again_body, _) = http(addr, get(&format!("{root}/lead-1"), host)).await;
        assert_eq!(first_status, 200);
        assert_eq!((again_status, &again_body), (first_status, &first_body));

        for _ in 0..2 {
            let (status, body, _) = http(addr, get(&format!("{root}/bogus-9"), host)).await;
            assert_eq!(status, 404);
            assert_eq!(body["error"]["code"], "CRM_LEAD_NOT_FOUND");
        }

        let long_id = "a".repeat(201);
        let (status, body, _) = http(addr, get(&format!("{root}/{long_id}"), host)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "CRM_PIPELINE_REQUEST_INVALID");

        let (status, body, _) =
            http(addr, get(&format!("{root}/{long_id}"), "other.example.test")).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");

        let (status, body, _) =
            http(addr, get("/api/v1/holdings/other/crm/leads/lead-1", host)).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");

        assert_eq!(
            seen.lock().expect("seen").clone(),
            vec![
                (Some("lead-1".to_owned()), true, String::new()),
                (Some("lead-1".to_owned()), true, String::new()),
                (Some("bogus-9".to_owned()), true, String::new()),
                (Some("bogus-9".to_owned()), true, String::new()),
            ]
        );
        server.abort();
    }

    #[tokio::test]
    async fn duplicate_close_is_idempotent_per_tenant() {
        let closed: Arc<Mutex<Closed>> = Arc::new(Mutex::new(Vec::new()));
        let backend: Arc<dyn CrmPipelineHttpBackend> = Arc::new(Recording {
            seen: Arc::new(Mutex::new(Vec::new())),
            closed: closed.clone(),
            sessions: test_sessions(),
            calls: Arc::new(Mutex::new(Vec::new())),
            completed: Arc::new(Mutex::new(BTreeMap::new())),
        });
        let other = CrmPipelineHttpTarget {
            host: "other.example.test".to_owned(),
            holding_slug: "other".to_owned(),
            origin: "https://other.example.test".to_owned(),
            backend: backend.clone(),
        };
        let router = crm_pipeline_http_router(vec![target(backend), other]).expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let host = "acme.example.test";
        let root = "/api/v1/holdings/acme/crm/leads/lead-1/close";
        let won = r#"{"action":"win","expectedVersion":3,"leadVersion":2,"salesId":"sale-1","salesVersion":7,"reason":"Contract signed"}"#;

        let (status, first_body, _) = http(addr, post(root, host, Some("close-key-0001"), won)).await;
        assert_eq!(status, 200);
        assert_eq!(first_body["data"]["row"]["closed"], true);
        assert_eq!(first_body["data"]["row"]["command"]["action"], "win");
        assert_eq!(first_body["data"]["row"]["command"]["expectedVersion"], 3);
        assert_eq!(first_body["data"]["row"]["command"]["leadVersion"], 2);
        assert_eq!(first_body["data"]["row"]["command"]["salesId"], "sale-1");
        assert_eq!(first_body["data"]["row"]["command"]["salesVersion"], 7);
        assert_eq!(first_body["data"]["row"]["command"]["reason"], "Contract signed");

        let (status, again_body, _) = http(addr, post(root, host, Some("close-key-0001"), won)).await;
        assert_eq!(status, 200);
        assert_eq!(again_body, first_body);
        assert_eq!(closed.lock().expect("closed").len(), 1);

        let legacy = r#"{"outcome":"won","version":3,"leadVersion":2,"salesId":"sale-1","salesVersion":7,"reason":"Contract signed"}"#;
        let (status, legacy_body, _) = http(addr, post(root, host, Some("close-key-0001"), legacy)).await;
        assert_eq!(status, 200);
        assert_eq!(legacy_body, first_body);
        assert_eq!(closed.lock().expect("closed").len(), 1);

        let lost = r#"{"action":"lose","expectedVersion":3,"leadVersion":2,"lossReason":"price","reason":"Budget withdrawn"}"#;
        let (status, body, _) = http(addr, post(root, host, Some("close-key-0001"), lost)).await;
        assert_eq!(status, 409);
        assert_eq!(body["error"]["code"], "CRM_PIPELINE_CLOSE_CONFLICT");
        assert_eq!(closed.lock().expect("closed").len(), 1);

        let (status, _, _) = http(addr, post(root, host, Some("close-key-0002"), won)).await;
        assert_eq!(status, 200);
        assert_eq!(closed.lock().expect("closed").len(), 2);

        let (status, _, _) = http(
            addr,
            post(
                "/api/v1/holdings/other/crm/leads/lead-1/close",
                "other.example.test",
                Some("close-key-0001"),
                won,
            ),
        )
        .await;
        assert_eq!(status, 200);

        let (status, body, _) = http(addr, post(root, host, None, won)).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");

        let (status, body, _) = http(
            addr,
            post("/api/v1/holdings/bogus/crm/leads/lead-1/close", host, Some("close-key-0001"), won),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");

        let long_id = "a".repeat(201);
        let (status, body, _) = http(
            addr,
            post(&format!("/api/v1/holdings/acme/crm/leads/{long_id}/close"), host, Some("close-key-0001"), won),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "CRM_PIPELINE_REQUEST_INVALID");

        let (status, body, _) = http(
            addr,
            post(&format!("/api/v1/holdings/acme/crm/leads/{long_id}/close"), "other.example.test", Some("close-key-0001"), won),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");

        for body in [
            r#"{"action":"win","expectedVersion":3,"leadVersion":2,"salesId":"sale-1","reason":"Contract signed"}"#,
            r#"{"action":"win","expectedVersion":3,"salesId":"sale-1","salesVersion":7,"reason":"Contract signed"}"#,
            r#"{"action":"win","expectedVersion":3,"leadVersion":2,"salesId":"sale-1","salesVersion":7}"#,
            r#"{"action":"win","expectedVersion":0,"leadVersion":2,"salesId":"sale-1","salesVersion":7,"reason":"Contract signed"}"#,
            r#"{"action":"win","expectedVersion":3,"leadVersion":2,"salesId":"sale-1","salesVersion":7,"reason":"no"}"#,
            r#"{"action":"win","expectedVersion":3,"leadVersion":2,"salesId":"sale-1","salesVersion":7,"lossReason":"price","reason":"Contract signed"}"#,
            r#"{"action":"lose","expectedVersion":3,"leadVersion":2,"reason":"Budget withdrawn"}"#,
            r#"{"action":"lose","expectedVersion":3,"leadVersion":2,"lossReason":"price","salesId":"sale-1","salesVersion":7,"reason":"Budget withdrawn"}"#,
            r#"{"action":"win","outcome":"won","expectedVersion":3,"leadVersion":2,"salesId":"sale-1","salesVersion":7,"reason":"Contract signed"}"#,
            r#"{"action":"win","expectedVersion":3,"version":3,"leadVersion":2,"salesId":"sale-1","salesVersion":7,"reason":"Contract signed"}"#,
            r#"{"action":"win","expectedVersion":3,"leadVersion":2,"salesId":"sale-1","salesVersion":7,"companyId":"other","reason":"Contract signed"}"#,
            r#"{"outcome":"maybe","version":3,"leadVersion":2,"salesId":"sale-1","salesVersion":7,"reason":"Contract signed"}"#,
            r#"{"outcome":"won","salesId":"sale-1","version":3}"#,
        ] {
            let (status, body_reply, _) =
                http(addr, post(root, host, Some("close-key-0099"), body)).await;
            assert_eq!(status, 422, "body: {body}");
            assert_eq!(
                body_reply["error"]["code"], "CRM_PIPELINE_REQUEST_INVALID",
                "body: {body}"
            );
            assert_eq!(closed.lock().expect("closed").len(), 3, "body: {body}");
        }

        assert_eq!(
            closed.lock().expect("closed").clone(),
            vec![
                ("acme.example.test".to_owned(), "acme".to_owned(), "lead-1".to_owned(), "close-key-0001".to_owned(), "win".to_owned(), 3, 2, Some("sale-1".to_owned()), Some(7), None),
                ("acme.example.test".to_owned(), "acme".to_owned(), "lead-1".to_owned(), "close-key-0002".to_owned(), "win".to_owned(), 3, 2, Some("sale-1".to_owned()), Some(7), None),
                ("other.example.test".to_owned(), "other".to_owned(), "lead-1".to_owned(), "close-key-0001".to_owned(), "win".to_owned(), 3, 2, Some("sale-1".to_owned()), Some(7), None),
            ]
        );
        server.abort();
    }

    #[tokio::test]
    async fn invalidated_close_replay_cannot_read_prior_result() {
        let closed: Arc<Mutex<Closed>> = Arc::new(Mutex::new(Vec::new()));
        let sessions = test_sessions();
        let calls: Arc<Mutex<Vec<Option<String>>>> = Arc::new(Mutex::new(Vec::new()));
        let router = crm_pipeline_http_router(vec![target(Arc::new(Recording {
            seen: Arc::new(Mutex::new(Vec::new())),
            closed: closed.clone(),
            sessions: sessions.clone(),
            calls: calls.clone(),
            completed: Arc::new(Mutex::new(BTreeMap::new())),
        }))])
        .expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let host = "acme.example.test";
        let root = "/api/v1/holdings/acme/crm/leads/lead-1/close";
        let won = r#"{"action":"win","expectedVersion":3,"leadVersion":2,"salesId":"sale-1","salesVersion":7,"reason":"Contract signed"}"#;

        let (status, first_body, _) = http(addr, post(root, host, Some("close-key-0001"), won)).await;
        assert_eq!(status, 200);
        assert_eq!(first_body["data"]["row"]["closed"], true);
        assert_eq!(closed.lock().expect("closed").len(), 1);

        let (status, again_body, _) = http(addr, post(root, host, Some("close-key-0001"), won)).await;
        assert_eq!(status, 200);
        assert_eq!(again_body, first_body);
        assert_eq!(closed.lock().expect("closed").len(), 1);
        assert_eq!(calls.lock().expect("calls").len(), 2);

        let _ = sessions.lock().expect("sessions").remove("alice-token");
        let (status, body, _) = http(addr, post(root, host, Some("close-key-0001"), won)).await;
        assert_eq!(status, 401);
        assert_eq!(body["error"]["code"], "UNAUTHENTICATED");
        assert_ne!(body, first_body);
        assert!(body.get("data").is_none());
        assert_eq!(closed.lock().expect("closed").len(), 1);
        assert_eq!(calls.lock().expect("calls").len(), 3);
        server.abort();
    }
}
