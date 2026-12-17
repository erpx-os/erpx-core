//! Owner-local axum router for the native initial-physical
//! stock-count command tail (Flow assignment + transitions).
//!
//! Transport facts only: exact registered Holding `(host, slug)`
//! targets, the retained TS POST gates in order (Origin, then the
//! Idempotency-Key, bounded JSON, route action segment, strict
//! schema) and the `{data}` envelope with
//! `Cache-Control: private, no-store`. Account-proof verification,
//! Holding scope resolution, the actor projection, the command
//! commit unit, the Finance posting-source guard and the Workflow
//! flow machinery stay composition-side behind
//! [`InventoryInitialPhysicalCommandHttpBackend`] — this router
//! never authorizes by itself and never accepts a predicate, a
//! reader or SQL from the request.

use crate::adapters::native_initial_physical_commands::domain::{
    ACTION_PATH, CountActionInput, FLOW_ASSIGN_PATH, FlowAssignInput, action_not_found,
    parse_count_action_input, parse_flow_assign_input, unavailable,
};
use crate::adapters::native_initial_physical_reads::domain::{valid_id, valid_slug};
use crate::domain::counts::count_action;
use crate::domain::service_initial_physical_count::CountAction;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;
use std::{future::Future, pin::Pin};

const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// Bounded command body (retained native command ingress limit).
const BODY_LIMIT: usize = 256 * 1024;

pub type InitialActionHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;

/// One Flow-assignment request as transported (validated input + key).
pub struct InitialFlowAssignHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a str,
    pub id: &'a str,
    pub input: &'a FlowAssignInput,
}

/// One record-transition request as transported (parsed action,
/// validated input + key).
pub struct InitialActionHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a str,
    pub id: &'a str,
    pub action: CountAction,
    pub input: &'a CountActionInput,
}

/// Composition backend behind this router. Implementations verify
/// the account proof, project the authorized actor and run the
/// retained command unit (replay/audit, Finance guard for `post`,
/// flow access + assign) on their own connection; an unbound
/// composition must fail closed instead of admitting.
pub trait InventoryInitialPhysicalCommandHttpBackend: Send + Sync {
    fn assign_flow<'a>(
        &'a self,
        request: &'a InitialFlowAssignHttpRequest<'a>,
    ) -> InitialActionHttpFuture<'a>;
    fn transition<'a>(
        &'a self,
        request: &'a InitialActionHttpRequest<'a>,
    ) -> InitialActionHttpFuture<'a>;
}

/// Fail-closed backend used while composition has bound nothing.
#[derive(Clone, Copy, Debug, Default)]
pub struct UnavailableInitialPhysicalCommandHttpBackend;

impl InventoryInitialPhysicalCommandHttpBackend for UnavailableInitialPhysicalCommandHttpBackend {
    fn assign_flow<'a>(
        &'a self,
        _request: &'a InitialFlowAssignHttpRequest<'a>,
    ) -> InitialActionHttpFuture<'a> {
        Box::pin(async { Err(unavailable()) })
    }
    fn transition<'a>(
        &'a self,
        _request: &'a InitialActionHttpRequest<'a>,
    ) -> InitialActionHttpFuture<'a> {
        Box::pin(async { Err(unavailable()) })
    }
}

/// Exact registered Holding target injected by composition.
#[derive(Clone)]
pub struct InitialPhysicalCommandTarget {
    pub host: String,
    pub holding_slug: String,
    pub backend: Arc<dyn InventoryInitialPhysicalCommandHttpBackend>,
}

struct CommandState {
    targets: BTreeMap<(String, String), InitialPhysicalCommandTarget>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "INVENTORY_INITIAL_PHYSICAL_COMMAND_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn invalid_request() -> BusinessError {
    BusinessError::invalid(
        "INVENTORY_INITIAL_PHYSICAL_COMMAND_REQUEST_INVALID",
        "Use one bounded native Inventory initial physical stock command.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn command_key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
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

/// Build the owner-local router. Composition mounts it; this module
/// never edits composition and never mounts itself.
pub fn router(targets: Vec<InitialPhysicalCommandTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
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
        .route(FLOW_ASSIGN_PATH, post(assign_flow))
        .route(ACTION_PATH, post(transition))
        .with_state(Arc::new(CommandState {
            targets: configured,
        })))
}

fn target_for(
    state: &CommandState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<InitialPhysicalCommandTarget, BusinessError> {
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .cloned()
        .ok_or_else(missing)
}

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Option<Result<&str, BusinessError>> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?;
    if values.next().is_some() {
        return Some(Err(invalid_request()));
    }
    Some(first.to_str().map_err(|_| invalid_request()))
}

/// Retained transport gates in TS order: Origin first, then the
/// registered target and the command key; the caller parses the
/// bounded JSON body next (invalid JSON before schema/segment).
fn command_facts(
    state: &CommandState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<(InitialPhysicalCommandTarget, String), BusinessError> {
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    if let Some(origin) = unique_header(headers, header::ORIGIN) {
        let origin = origin?;
        if origin != format!("https://{host}") {
            return Err(origin_forbidden());
        }
    }
    let target = target_for(state, headers, slug)?;
    let key = match unique_header(headers, KEY_HEADER) {
        Some(Ok(key)) if !key.is_empty() && key.chars().count() <= 256 => key.to_owned(),
        _ => return Err(command_key_required()),
    };
    Ok((target, key))
}

async fn json_body(request: Request) -> Result<serde_json::Value, BusinessError> {
    let body = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| BusinessError::invalid("INVALID_JSON", "Use valid JSON."))?;
    let text = std::str::from_utf8(&body)
        .map_err(|_| BusinessError::invalid("INVALID_JSON", "Use valid JSON."))?;
    serde_json::from_str(text)
        .map_err(|_| BusinessError::invalid("INVALID_JSON", "Use valid JSON."))
}

async fn assign_flow(
    State(state): State<Arc<CommandState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !valid_slug(&slug) || !valid_id(&id) {
            return Err(invalid_request());
        }
        let (target, key) = command_facts(&state, &headers, &slug)?;
        let value = json_body(request).await?;
        let input = parse_flow_assign_input(&value)?;
        let assigned = target
            .backend
            .assign_flow(&InitialFlowAssignHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key: &key,
                id: &id,
                input: &input,
            })
            .await?;
        Ok(serde_json::json!({"data": assigned}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn transition(
    State(state): State<Arc<CommandState>>,
    Path((slug, id, segment)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        if !valid_slug(&slug) || !valid_id(&id) {
            return Err(invalid_request());
        }
        let (target, key) = command_facts(&state, &headers, &slug)?;
        let value = json_body(request).await?;
        // Retained TS order: JSON parses before the route decides
        // the action segment; the strict schema runs only on a
        // known action.
        let action = count_action(&segment).ok_or_else(action_not_found)?;
        let input = parse_count_action_input(&value)?;
        let transitioned = target
            .backend
            .transition(&InitialActionHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key: &key,
                id: &id,
                action,
                input: &input,
            })
            .await?;
        Ok(serde_json::json!({"data": transitioned}))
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
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::net::SocketAddr;
    use std::sync::Mutex as StdMutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    const HOST: &str = "acme.example.test";

    fn action_name(action: CountAction) -> &'static str {
        match action {
            CountAction::Submit => "submit",
            CountAction::Approve => "approve",
            CountAction::Post => "post",
            CountAction::Reject => "reject",
            CountAction::Cancel => "cancel",
        }
    }

    struct FakeBackend {
        seen: Arc<StdMutex<Vec<String>>>,
    }

    impl InventoryInitialPhysicalCommandHttpBackend for FakeBackend {
        fn assign_flow<'a>(
            &'a self,
            request: &'a InitialFlowAssignHttpRequest<'a>,
        ) -> InitialActionHttpFuture<'a> {
            self.seen.lock().unwrap().push(format!(
                "flow:{}:{}:{}:{}:{}:{}",
                request.key,
                request.id,
                request.input.step_key,
                request.input.user_id,
                request.input.expected_version,
                request.input.record_version,
            ));
            Box::pin(async move {
                Ok(serde_json::json!({"id": request.id, "stepKey": request.input.step_key}))
            })
        }

        fn transition<'a>(
            &'a self,
            request: &'a InitialActionHttpRequest<'a>,
        ) -> InitialActionHttpFuture<'a> {
            self.seen.lock().unwrap().push(format!(
                "action:{}:{}:{}:{}:{}",
                request.key,
                request.id,
                action_name(request.action),
                request.input.expected_version,
                request.input.attachment_set_ids.len(),
            ));
            Box::pin(async move {
                Ok(serde_json::json!({"id": request.id, "action": action_name(request.action)}))
            })
        }
    }

    fn target(
        backend: Arc<dyn InventoryInitialPhysicalCommandHttpBackend>,
    ) -> InitialPhysicalCommandTarget {
        InitialPhysicalCommandTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            backend,
        }
    }

    fn fake_target() -> (InitialPhysicalCommandTarget, Arc<StdMutex<Vec<String>>>) {
        let seen = Arc::new(StdMutex::new(Vec::new()));
        (target(Arc::new(FakeBackend { seen: seen.clone() })), seen)
    }

    async fn start(router: Router) -> SocketAddr {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("listener");
        let addr = listener.local_addr().expect("address");
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    struct Reply {
        status: u16,
        json: serde_json::Value,
        head: String,
    }

    async fn call(
        addr: SocketAddr,
        path: &str,
        host: &str,
        extra: &str,
        body: Option<&str>,
    ) -> Reply {
        let mut raw = format!("POST {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n");
        if !extra.is_empty() {
            raw.push_str(extra);
            if !extra.ends_with("\r\n") {
                raw.push_str("\r\n");
            }
        }
        if let Some(body) = body {
            raw.push_str(&format!(
                "Content-Type: application/json\r\nContent-Length: {}\r\n",
                body.len()
            ));
        }
        raw.push_str("\r\n");
        if let Some(body) = body {
            raw.push_str(body);
        }
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        stream.write_all(raw.as_bytes()).await.expect("write");
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.expect("read");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let (raw_head, raw_body) = text.split_once("\r\n\r\n").unwrap_or((text.as_str(), ""));
        Reply {
            status: raw_head
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .and_then(|value| value.parse().ok())
                .expect("status line"),
            json: serde_json::from_str(raw_body).unwrap_or(serde_json::Value::Null),
            head: raw_head.to_ascii_lowercase(),
        }
    }

    const KEY: &str = "Idempotency-Key: cmd-1\r\n";
    const FLOW_BODY: &str = r#"{"stepKey":"approve","userId":"user-1","expectedVersion":0,"recordVersion":2,"reason":"hand to approver"}"#;
    const ACTION_BODY: &str = r#"{"expectedVersion":2,"attachmentSetIds":["set-1"]}"#;

    #[test]
    fn router_requires_exact_distinct_targets() {
        assert!(router(Vec::new()).is_err());
        let (first, _) = fake_target();
        let (second, _) = fake_target();
        assert!(router(vec![first, second]).is_err());
    }

    #[tokio::test]
    async fn flow_assign_reaches_backend_with_validated_input_and_key() {
        let (target, seen) = fake_target();
        let addr = start(router(vec![target]).expect("router")).await;

        let reply = call(
            addr,
            "/api/v1/holdings/acme/stock-counts/initial-physical/count-1/flow",
            HOST,
            KEY,
            Some(FLOW_BODY),
        )
        .await;
        assert_eq!(reply.status, 200, "{}", reply.head);
        assert_eq!(
            reply.json,
            serde_json::json!({"data": {"id": "count-1", "stepKey": "approve"}})
        );
        assert!(reply.head.contains("cache-control: private, no-store"));
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["flow:cmd-1:count-1:approve:user-1:0:2"]
        );
    }

    #[tokio::test]
    async fn transition_reaches_backend_with_parsed_action() {
        let (target, seen) = fake_target();
        let addr = start(router(vec![target]).expect("router")).await;

        let reply = call(
            addr,
            "/api/v1/holdings/acme/stock-counts/initial-physical/count-1/post",
            HOST,
            KEY,
            Some(ACTION_BODY),
        )
        .await;
        assert_eq!(reply.status, 200, "{}", reply.head);
        assert_eq!(
            reply.json,
            serde_json::json!({"data": {"id": "count-1", "action": "post"}})
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["action:cmd-1:count-1:post:2:1"]
        );
    }

    #[tokio::test]
    async fn retained_gates_run_in_ts_order() {
        let (target, seen) = fake_target();
        let addr = start(router(vec![target]).expect("router")).await;
        let base = "/api/v1/holdings/acme/stock-counts/initial-physical/count-1";

        // Origin before key/schema: wrong origin wins over a bad body.
        let foreign = call(
            addr,
            &format!("{base}/submit"),
            HOST,
            "Origin: https://evil.example.test\r\n",
            Some("not json"),
        )
        .await;
        assert_eq!(foreign.status, 403);
        assert_eq!(foreign.json["error"]["code"], "ORIGIN_FORBIDDEN");

        // Missing key wins over JSON/schema.
        let keyless = call(addr, &format!("{base}/submit"), HOST, "", Some("not json")).await;
        assert_eq!(keyless.status, 422);
        assert_eq!(keyless.json["error"]["code"], "COMMAND_KEY_REQUIRED");

        // Invalid JSON wins over the unknown-action 404.
        let bad_json = call(addr, &format!("{base}/bogus"), HOST, KEY, Some("not json")).await;
        assert_eq!(bad_json.status, 422);
        assert_eq!(bad_json.json["error"]["code"], "INVALID_JSON");

        // Unknown action segment: retained route 404, before schema.
        let unknown = call(
            addr,
            &format!("{base}/bogus"),
            HOST,
            KEY,
            Some(r#"{"expectedVersion":0}"#),
        )
        .await;
        assert_eq!(unknown.status, 404);
        assert_eq!(
            unknown.json,
            serde_json::json!({"error": {"code": "NOT_FOUND", "message": "Initial physical stock count action not found."}})
        );

        // Schema violations stay 422 on both command branches.
        let bad_action = call(
            addr,
            &format!("{base}/submit"),
            HOST,
            KEY,
            Some(r#"{"expectedVersion":0,"surprise":true}"#),
        )
        .await;
        assert_eq!(bad_action.status, 422);
        assert_eq!(bad_action.json["error"]["code"], "VALIDATION_FAILED");

        let bad_flow = call(
            addr,
            &format!("{base}/flow"),
            HOST,
            KEY,
            Some(r#"{"stepKey":"approve","userId":"user-1","expectedVersion":0,"recordVersion":2,"reason":"hand to approver","saveDefault":true}"#),
        )
        .await;
        assert_eq!(bad_flow.status, 422);
        assert_eq!(bad_flow.json["error"]["code"], "VALIDATION_FAILED");

        // Unregistered host never reaches a backend.
        let stranger = call(
            addr,
            &format!("{base}/submit"),
            "northstar.example.test",
            KEY,
            Some(ACTION_BODY),
        )
        .await;
        assert_eq!(stranger.status, 404);
        assert_eq!(stranger.json["error"]["code"], "NOT_FOUND");

        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn unbound_backend_fails_closed_unavailable() {
        let target = target(Arc::new(UnavailableInitialPhysicalCommandHttpBackend));
        let addr = start(router(vec![target]).expect("router")).await;

        let reply = call(
            addr,
            "/api/v1/holdings/acme/stock-counts/initial-physical/count-1/submit",
            HOST,
            KEY,
            Some(ACTION_BODY),
        )
        .await;
        assert_eq!(reply.status, 503);
        assert_eq!(
            reply.json["error"]["code"],
            "INVENTORY_INITIAL_PHYSICAL_COMMAND_UNAVAILABLE"
        );
    }
}
