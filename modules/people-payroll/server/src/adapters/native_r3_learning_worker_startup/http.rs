//! Owner-local axum ingress for the Learning worker-startup subpaths
//! (the `people` options read lives in
//! `native_r3_worker_people_options`). Dispatch mirrors the retired
//! Learning route exactly: GET workspace/accounts behind the strict
//! selection/query keys, POST Origin first, then the literal route
//! guard, preview without a key, everything else behind
//! `Idempotency-Key: COMMAND_KEY_REQUIRED`, any POST query string is
//! `NOT_FOUND`, prepare/submit answer 201. Company-HR authority,
//! purchase admission and command replay/commit stay with the retained
//! engine behind composition ports; the four People-owned statements
//! execute in `postgres`. There is no TypeScript SQL or fallback here.

use super::application::{LearningWorkerStartupEnginePort, LearningWorkerStartupStorePort};
use super::domain::{
    LearningWorkerStartupActor, LearningWorkerStartupSelection, LearningWorkerStartupTarget,
    MAX_BODY, MAX_KEY, configuration_invalid, invalid, not_found, origin_forbidden, valid_cancel,
    valid_id, valid_origin, valid_placement, valid_prepare, valid_slug,
};
use super::postgres::PgLearningWorkerStartupStore;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// Everything the owner needs to serve Learning worker startup.
/// Composition injects the retained engine port and the Pg store used
/// inside it.
pub struct LearningWorkerStartupPorts {
    pub engine: Arc<dyn LearningWorkerStartupEnginePort>,
    pub writes: Arc<dyn LearningWorkerStartupStorePort>,
}

impl LearningWorkerStartupPorts {
    pub fn with_pg(
        pool: DatabasePool,
        engine: Arc<dyn LearningWorkerStartupEnginePort>,
    ) -> Arc<Self> {
        Arc::new(Self {
            engine,
            writes: Arc::new(PgLearningWorkerStartupStore::new(pool)),
        })
    }
}

struct AppState {
    targets:
        BTreeMap<(String, String), (LearningWorkerStartupTarget, Arc<LearningWorkerStartupPorts>)>,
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
        Json(json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn unique(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid("VALIDATION_FAILED", "Duplicate header."));
    }
    first
        .map(|value| {
            value
                .to_str()
                .map_err(|_| invalid("VALIDATION_FAILED", "Invalid header."))
        })
        .transpose()
}

fn required(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    let value = unique(headers, name)?
        .filter(|v| valid_id(v))
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Missing context header."))?;
    Ok(value.to_owned())
}

fn actor(headers: &HeaderMap) -> Result<LearningWorkerStartupActor, BusinessError> {
    let permissions = unique(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(LearningWorkerStartupActor {
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: required(headers, CONTEXT_ASSIGNMENT)?,
        permissions,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (LearningWorkerStartupTarget, Arc<LearningWorkerStartupPorts>)>,
) -> Result<
    BTreeMap<(String, String), (LearningWorkerStartupTarget, Arc<LearningWorkerStartupPorts>)>,
    BusinessError,
> {
    let mut configured = BTreeMap::new();
    for (target, ports) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    (target, ports),
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(configured)
}

fn finish(
    targets: BTreeMap<
        (String, String),
        (LearningWorkerStartupTarget, Arc<LearningWorkerStartupPorts>),
    >,
) -> Router {
    let base = "/api/v1/holdings/{holding_slug}/people/learning-worker-startup";
    Router::new()
        .route(base, get(workspace_get))
        .route(base, post(post_missing))
        .route(&format!("{base}/accounts"), get(accounts_get))
        .route(&format!("{base}/prepare"), post(prepare))
        .route(
            &format!("{base}/{{person_id}}/placement/preview"),
            post(preview),
        )
        .route(
            &format!("{base}/{{person_id}}/placement/submit"),
            post(submit),
        )
        .route(
            &format!("{base}/{{person_id}}/placements/{{case_id}}/cancel"),
            post(cancel),
        )
        .with_state(Arc::new(AppState { targets }))
}

/// Router for the lead to mount on the private native People Payroll
/// axum service. Each target carries its engine port and write store.
pub fn router(
    targets: Vec<(LearningWorkerStartupTarget, Arc<LearningWorkerStartupPorts>)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

/// Reader-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(LearningWorkerStartupTarget, Arc<LearningWorkerStartupPorts>)>,
) -> Result<Router, BusinessError> {
    router(targets)
}

fn ports_for<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a (LearningWorkerStartupTarget, Arc<LearningWorkerStartupPorts>), BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|host| !host.is_empty() && host.len() <= 253)
        .ok_or_else(not_found)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(not_found)
}

fn respond(code: StatusCode, data: Value) -> Response {
    let mut response = (code, Json(json!({"data": data}))).into_response();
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

fn check_origin(headers: &HeaderMap, expected: &str) -> Result<(), BusinessError> {
    if let Some(origin) = unique(headers, ORIGIN_HEADER)? {
        if origin != expected {
            return Err(origin_forbidden());
        }
    }
    Ok(())
}

fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    unique(headers, KEY_HEADER)?
        .filter(|key| !key.is_empty() && key.len() <= MAX_KEY)
        .map(str::to_owned)
        .ok_or_else(|| invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required."))
}

fn hex(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

/// `URLSearchParams` decoding (`+` and `%XX`), as in the sibling slice.
fn decode(value: &str) -> Result<String, BusinessError> {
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
                    .copied()
                    .and_then(hex)
                    .ok_or_else(|| invalid("VALIDATION_FAILED", "Invalid query encoding."))?;
                let low = bytes
                    .get(index + 2)
                    .copied()
                    .and_then(hex)
                    .ok_or_else(|| invalid("VALIDATION_FAILED", "Invalid query encoding."))?;
                out.push(high * 16 + low);
                index += 3;
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8(out).map_err(|_| invalid("VALIDATION_FAILED", "Invalid query encoding."))
}

/// Strict decoded query pairs: unknown or duplicate keys fail closed,
/// matching the retired route's `getAll(key).length!==1` guard.
fn query_pairs(
    query: Option<&str>,
    allowed: &[&str],
) -> Result<Vec<(String, String)>, BusinessError> {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for part in query
        .unwrap_or("")
        .split('&')
        .filter(|part| !part.is_empty())
    {
        let (name, value) = part.split_once('=').unwrap_or((part, ""));
        let name = decode(name)?;
        if !allowed.contains(&name.as_str()) || pairs.iter().any(|(seen, _)| *seen == name) {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Use one exact Account or Person selection.",
            ));
        }
        pairs.push((name, decode(value)?));
    }
    Ok(pairs)
}

fn selection_from(query: Option<&str>) -> Result<LearningWorkerStartupSelection, BusinessError> {
    let mut selection = LearningWorkerStartupSelection::default();
    for (name, value) in query_pairs(query, &["accountId", "personId"])? {
        if !valid_id(&value) {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Use one exact Account or Person selection.",
            ));
        }
        if name == "accountId" {
            selection.account_id = Some(value);
        } else {
            selection.person_id = Some(value);
        }
    }
    Ok(selection)
}

fn accounts_query(query: Option<&str>) -> Result<String, BusinessError> {
    let pairs = query_pairs(query, &["query"])?;
    let trimmed = pairs
        .into_iter()
        .next()
        .map(|(_, value)| value.trim().to_owned())
        .unwrap_or_default();
    if trimmed.len() > 120 {
        return Err(invalid("VALIDATION_FAILED", "Use one bounded query."));
    }
    Ok(trimmed)
}

async fn body_value(request: Request) -> Result<Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), MAX_BODY)
        .await
        .map_err(|_| invalid("VALIDATION_FAILED", "Invalid worker-startup request body."))?;
    serde_json::from_slice(&bytes).map_err(|_| invalid("INVALID_JSON", "Use valid JSON."))
}

fn no_post_query(request: &Request) -> Result<(), BusinessError> {
    match request.uri().query() {
        Some(query) if !query.is_empty() => Err(not_found()),
        _ => Ok(()),
    }
}

/// Retired route literal guard: a person segment naming a sibling
/// subpath (`accounts`/`people`/`prepare`) is route-not-found, never a
/// person id.
fn person_allowed(person_id: &str) -> Result<(), BusinessError> {
    if ["accounts", "people", "prepare"].contains(&person_id) {
        Err(not_found())
    } else {
        Ok(())
    }
}

async fn workspace_get(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (_target, ports) = ports_for(&state, &headers, &slug)?;
        let selection = selection_from(request.uri().query())?;
        let who = actor(&headers)?;
        ports.engine.workspace(&who, &selection).await
    }
    .await;
    match result {
        Ok(value) => respond(StatusCode::OK, value),
        Err(error) => error_response(error),
    }
}

async fn accounts_get(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (_target, ports) = ports_for(&state, &headers, &slug)?;
        let query = accounts_query(request.uri().query())?;
        let who = actor(&headers)?;
        ports.engine.accounts(&who, &query).await
    }
    .await;
    match result {
        Ok(value) => respond(StatusCode::OK, value),
        Err(error) => error_response(error),
    }
}

async fn prepare(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (target, ports) = ports_for(&state, &headers, &slug)?;
        check_origin(&headers, &target.origin)?;
        no_post_query(&request)?;
        let who = actor(&headers)?;
        let key = command_key(&headers)?;
        let body = body_value(request).await?;
        if !valid_prepare(&body) {
            return Err(invalid("VALIDATION_FAILED", "Invalid worker preparation."));
        }
        ports.engine.prepare(&who, &body, &key).await
    }
    .await;
    match result {
        Ok(value) => respond(StatusCode::CREATED, value),
        Err(error) => error_response(error),
    }
}

async fn preview(
    State(state): State<Arc<AppState>>,
    Path((slug, person_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (target, ports) = ports_for(&state, &headers, &slug)?;
        check_origin(&headers, &target.origin)?;
        no_post_query(&request)?;
        person_allowed(&person_id)?;
        let who = actor(&headers)?;
        let body = body_value(request).await?;
        if !valid_id(&person_id) || !valid_placement(&body, false) {
            return Err(invalid("VALIDATION_FAILED", "Invalid placement preview."));
        }
        ports.engine.preview(&who, &person_id, &body).await
    }
    .await;
    match result {
        Ok(value) => respond(StatusCode::OK, value),
        Err(error) => error_response(error),
    }
}

async fn submit(
    State(state): State<Arc<AppState>>,
    Path((slug, person_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (target, ports) = ports_for(&state, &headers, &slug)?;
        check_origin(&headers, &target.origin)?;
        no_post_query(&request)?;
        person_allowed(&person_id)?;
        let who = actor(&headers)?;
        let key = command_key(&headers)?;
        let body = body_value(request).await?;
        if !valid_id(&person_id) || !valid_placement(&body, true) {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Invalid placement submission.",
            ));
        }
        ports.engine.submit(&who, &person_id, &body, &key).await
    }
    .await;
    match result {
        Ok(value) => respond(StatusCode::CREATED, value),
        Err(error) => error_response(error),
    }
}

async fn cancel(
    State(state): State<Arc<AppState>>,
    Path((slug, person_id, case_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (target, ports) = ports_for(&state, &headers, &slug)?;
        check_origin(&headers, &target.origin)?;
        no_post_query(&request)?;
        person_allowed(&person_id)?;
        let who = actor(&headers)?;
        let key = command_key(&headers)?;
        let body = body_value(request).await?;
        if !valid_id(&person_id) || !valid_id(&case_id) || !valid_cancel(&body) {
            return Err(invalid(
                "VALIDATION_FAILED",
                "Invalid placement cancellation.",
            ));
        }
        ports
            .engine
            .cancel(&who, &person_id, &case_id, &body, &key)
            .await
    }
    .await;
    match result {
        Ok(value) => respond(StatusCode::OK, value),
        Err(error) => error_response(error),
    }
}

// The retired route answers POST on the bare collection with NOT_FOUND;
// an explicit POST arm keeps that (instead of axum 405) before
// composition mounts any sibling POST.
async fn post_missing() -> Response {
    error_response(not_found())
}

#[cfg(test)]
mod tests {
    use super::super::application::LearningWorkerStartupFuture;
    use super::super::domain::{unavailable, valid_context_key};
    use super::*;

    struct FakeEngine {
        down: bool,
        seen: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl LearningWorkerStartupEnginePort for FakeEngine {
        fn workspace<'a>(
            &'a self,
            actor: &'a LearningWorkerStartupActor,
            selection: &'a LearningWorkerStartupSelection,
        ) -> LearningWorkerStartupFuture<'a, Value> {
            let down = self.down;
            let seen = self.seen.clone();
            let selection = selection.clone();
            Box::pin(async move {
                seen.lock().unwrap().push(format!(
                    "workspace:{}:{}:{}",
                    actor.company_id,
                    selection.account_id.as_deref().unwrap_or("-"),
                    selection.person_id.as_deref().unwrap_or("-")
                ));
                if down {
                    return Err(unavailable());
                }
                Ok(
                    json!({"companyId": "acme-co", "readiness": "selection-required", "available": true}),
                )
            })
        }

        fn accounts<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            query: &'a str,
        ) -> LearningWorkerStartupFuture<'a, Value> {
            let down = self.down;
            let query = query.to_owned();
            Box::pin(async move {
                if down {
                    return Err(unavailable());
                }
                Ok(
                    json!({"companyId": "acme-co", "accounts": [{"id": "acct-1", "name": "Ada", "email": "ada@example.com"}], "query": query}),
                )
            })
        }

        fn prepare<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            body: &'a Value,
            key: &'a str,
        ) -> LearningWorkerStartupFuture<'a, Value> {
            let down = self.down;
            let mode = body.get("mode").cloned().unwrap_or(Value::Null);
            let id = if mode == json!("create") {
                json!(format!("person-{key}"))
            } else {
                body.get("personId").cloned().unwrap_or(Value::Null)
            };
            Box::pin(async move {
                if down {
                    return Err(unavailable());
                }
                Ok(json!({"id": id, "version": 1}))
            })
        }

        fn preview<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a str,
            _: &'a Value,
        ) -> LearningWorkerStartupFuture<'a, Value> {
            let down = self.down;
            Box::pin(async move {
                if down {
                    return Err(unavailable());
                }
                Ok(json!({"token": "a".repeat(64), "ready": true, "blockers": []}))
            })
        }

        fn submit<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            person_id: &'a str,
            _: &'a Value,
            key: &'a str,
        ) -> LearningWorkerStartupFuture<'a, Value> {
            let down = self.down;
            let person_id = person_id.to_owned();
            let key = key.to_owned();
            Box::pin(async move {
                if down {
                    return Err(unavailable());
                }
                Ok(
                    json!({"id": format!("lifecycle-{key}"), "version": 1, "status": "scheduled", "personId": person_id}),
                )
            })
        }

        fn cancel<'a>(
            &'a self,
            _: &'a LearningWorkerStartupActor,
            _: &'a str,
            case_id: &'a str,
            _: &'a Value,
            _: &'a str,
        ) -> LearningWorkerStartupFuture<'a, Value> {
            let down = self.down;
            let case_id = case_id.to_owned();
            Box::pin(async move {
                if down {
                    return Err(unavailable());
                }
                Ok(json!({"id": case_id, "status": "cancelled"}))
            })
        }
    }

    struct FakeWrites;
    impl LearningWorkerStartupStorePort for FakeWrites {
        fn execute<'a>(
            &'a self,
            _: &'a str,
            _: &'a [Value],
        ) -> LearningWorkerStartupFuture<'a, u64> {
            Box::pin(async move { Ok(1) })
        }
    }

    fn ports(down: bool) -> Arc<LearningWorkerStartupPorts> {
        Arc::new(LearningWorkerStartupPorts {
            engine: Arc::new(FakeEngine {
                down,
                seen: Arc::new(std::sync::Mutex::new(Vec::new())),
            }),
            writes: Arc::new(FakeWrites),
        })
    }

    fn target() -> LearningWorkerStartupTarget {
        LearningWorkerStartupTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.test".into(),
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let code = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (code, serde_json::from_str(&body).unwrap_or(Value::Null))
    }

    async fn serve(ports: Arc<LearningWorkerStartupPorts>, raw: String) -> (u16, Value) {
        let router = router_with_ports(vec![(target(), ports)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let result = http(addr, raw).await;
        server.abort();
        result
    }

    fn headers() -> String {
        "Host: acme.test\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-user: u-1\r\nx-erpx-context-assignment: a-1\r\n".to_owned()
    }

    fn get(path: &str) -> String {
        format!(
            "GET {path} HTTP/1.1\r\n{}Connection: close\r\n\r\n",
            headers()
        )
    }

    fn post(path: &str, body: &str, extra: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\n{}Content-Length: {}\r\nConnection: close\r\n{}\r\n{}",
            headers(),
            body.len(),
            extra,
            body
        )
    }

    fn context() -> String {
        "a".repeat(64)
    }

    fn profile() -> String {
        r#"{"legalName":"Ada Lovelace","email":"ada@example.com","countryCode":"TH","branchId":"br-1","jobTitle":"Engineer","workerType":"employee","employmentType":"salaried","startDate":"2026-01-05","currency":"THB"}"#.to_owned()
    }

    fn prepare_body() -> String {
        format!(
            r#"{{"mode":"create","accountId":"acct-1","expectedVersion":0,"contextKey":"{}","input":{}}}"#,
            context(),
            profile()
        )
    }

    fn placement_body(token: bool) -> String {
        let mut body = json!({
            "positionId": "pos-1",
            "managerPersonId": null,
            "effectiveAt": 1798761600000_i64,
            "timezone": "Asia/Bangkok",
            "reason": "Learning placement",
            "expectedVersion": 0,
            "contextKey": context()
        });
        if token {
            body["token"] = json!(context());
        }
        body.to_string()
    }

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_ports(vec![(target(), ports(false))]).is_ok());
        assert!(
            router_with_ports(vec![(target(), ports(false)), (target(), ports(false))]).is_err()
        );
    }

    #[test]
    fn selection_and_query_gates_match_the_route() {
        assert_eq!(
            selection_from(Some("accountId=acct-1&personId=p-1")).unwrap(),
            LearningWorkerStartupSelection {
                account_id: Some("acct-1".into()),
                person_id: Some("p-1".into()),
            }
        );
        assert!(selection_from(None).is_ok());
        assert!(selection_from(Some("accountId=a&accountId=b")).is_err());
        assert!(selection_from(Some("query=x")).is_err());
        assert!(selection_from(Some("personId=bad%20id")).is_err());
        assert_eq!(accounts_query(Some("query=%20Ada%20")).unwrap(), "Ada");
        assert!(accounts_query(Some("accountId=x")).is_err());
        assert!(accounts_query(Some(&format!("query={}", "x".repeat(121)))).is_err());
        assert!(valid_context_key(&context()));
    }

    #[tokio::test]
    async fn dispatch_matches_the_retired_route() {
        let base = "/api/v1/holdings/acme/people/learning-worker-startup";

        // Workspace: bare, selected, and strict-key failures.
        let (code, body) = serve(ports(false), get(base)).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["readiness"], json!("selection-required"));
        let (code, body) = serve(ports(false), get(&format!("{base}?accountId=acct-1"))).await;
        assert_eq!(code, 200);
        let (code, _) = serve(
            ports(false),
            get(&format!("{base}?accountId=a&accountId=b")),
        )
        .await;
        assert_eq!(code, 422);
        let (code, _) = serve(ports(false), get(&format!("{base}?query=x"))).await;
        assert_eq!(code, 422);

        // Accounts.
        let (code, body) = serve(
            ports(false),
            get(&format!("{base}/accounts?query=%20Ada%20")),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(
            body["data"]["accounts"][0]["email"],
            json!("ada@example.com")
        );
        assert_eq!(body["data"]["query"], json!("Ada"));

        // POST on the bare collection is NOT_FOUND, as retired.
        let (code, body) = serve(ports(false), post(base, "{}", "Idempotency-Key: k0\r\n")).await;
        assert_eq!(code, 404);
        assert_eq!(
            body["error"]["message"],
            json!("Learning worker setup route not found.")
        );

        // Prepare needs a key and answers 201.
        let (code, body) = serve(
            ports(false),
            post(&format!("{base}/prepare"), &prepare_body(), ""),
        )
        .await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("COMMAND_KEY_REQUIRED"));
        let (code, body) = serve(
            ports(false),
            post(
                &format!("{base}/prepare"),
                &prepare_body(),
                "Idempotency-Key: k1\r\n",
            ),
        )
        .await;
        assert_eq!(code, 201);
        assert_eq!(body["data"]["id"], json!("person-k1"));

        // POST query string is NOT_FOUND.
        let (code, _) = serve(
            ports(false),
            post(
                &format!("{base}/prepare?x=1"),
                &prepare_body(),
                "Idempotency-Key: k1\r\n",
            ),
        )
        .await;
        assert_eq!(code, 404);

        // Bad Origin is forbidden before the key/body.
        let (code, body) = serve(
            ports(false),
            post(
                &format!("{base}/prepare"),
                &prepare_body(),
                "Origin: https://evil.test\r\nIdempotency-Key: k1\r\n",
            ),
        )
        .await;
        assert_eq!(code, 403);
        assert_eq!(body["error"]["code"], json!("ORIGIN_FORBIDDEN"));

        // Preview needs no key; submit needs one and answers 201.
        let (code, body) = serve(
            ports(false),
            post(
                &format!("{base}/p-1/placement/preview"),
                &placement_body(false),
                "",
            ),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["ready"], json!(true));
        let (code, _) = serve(
            ports(false),
            post(
                &format!("{base}/p-1/placement/submit"),
                &placement_body(true),
                "",
            ),
        )
        .await;
        assert_eq!(code, 422);
        let (code, body) = serve(
            ports(false),
            post(
                &format!("{base}/p-1/placement/submit"),
                &placement_body(true),
                "Idempotency-Key: k2\r\n",
            ),
        )
        .await;
        assert_eq!(code, 201);
        assert_eq!(body["data"]["id"], json!("lifecycle-k2"));

        // Literal person segments are route-not-found.
        let (code, _) = serve(
            ports(false),
            post(
                &format!("{base}/prepare/placement/preview"),
                &placement_body(false),
                "",
            ),
        )
        .await;
        assert_eq!(code, 404);

        // Cancel answers 200 with the retired {id,status} shape.
        let (code, body) = serve(
            ports(false),
            post(
                &format!("{base}/p-1/placements/lifecycle-k2/cancel"),
                r#"{"expectedVersion":1}"#,
                "Idempotency-Key: k3\r\n",
            ),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["status"], json!("cancelled"));

        // Invalid JSON maps to INVALID_JSON; engine down maps to 503.
        let (code, body) = serve(
            ports(false),
            post(
                &format!("{base}/prepare"),
                "not-json",
                "Idempotency-Key: k1\r\n",
            ),
        )
        .await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("INVALID_JSON"));
        let (code, body) = serve(ports(true), get(base)).await;
        assert_eq!(code, 503);
        assert_eq!(
            body["error"]["code"],
            json!("PEOPLE_PAYROLL_LEARNING_WORKER_STARTUP_UNAVAILABLE")
        );
    }
}
