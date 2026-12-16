//! Owner-local axum ingress for `POST|PATCH .../overtime-requests[...]`
//! (the GET reads live in `native_r3_overtime_requests`). Dispatch mirrors
//! the retired route exactly: Origin first, then `preview` without a key,
//! everything else behind `Idempotency-Key: COMMAND_KEY_REQUIRED`;
//! `preview` / `eligibility` / create / command fan out to composition
//! ports, and the eight write statements execute in `postgres`.

use super::application::{
    OvertimeCommandPort, OvertimeFuture, OvertimePreviewPort, OvertimeWritePort,
};
use super::domain::{
    MAX_BODY, MAX_KEY, OvertimeActor, OvertimeTarget, configuration_invalid, invalid, not_found,
    origin_forbidden, overtime_not_found, unavailable, valid_command, valid_details,
    valid_eligibility, valid_id, valid_origin, valid_slug,
};
use super::postgres::PgOvertimeWriteStore;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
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

/// Everything the owner needs to serve overtime commands. Composition
/// injects the preview/computation port, the command orchestration port
/// and the Pg write store used inside that orchestration.
pub struct OvertimeCommandPorts {
    pub preview: Arc<dyn OvertimePreviewPort>,
    pub command: Arc<dyn OvertimeCommandPort>,
    pub writes: Arc<dyn OvertimeWritePort>,
}

impl OvertimeCommandPorts {
    pub fn with_pg(
        pool: DatabasePool,
        preview: Arc<dyn OvertimePreviewPort>,
        command: Arc<dyn OvertimeCommandPort>,
    ) -> Arc<Self> {
        Arc::new(Self {
            preview,
            command,
            writes: Arc::new(PgOvertimeWriteStore::new(pool)),
        })
    }
}

struct AppState {
    targets: BTreeMap<(String, String), (OvertimeTarget, Arc<OvertimeCommandPorts>)>,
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

fn actor(headers: &HeaderMap) -> Result<OvertimeActor, BusinessError> {
    let permissions = unique(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();
    Ok(OvertimeActor {
        company_id: required(headers, CONTEXT_COMPANY)?,
        user_id: required(headers, CONTEXT_USER)?,
        assignment_id: required(headers, CONTEXT_ASSIGNMENT)?,
        permissions,
    })
}

fn configure(
    entries: impl IntoIterator<Item = (OvertimeTarget, Arc<OvertimeCommandPorts>)>,
) -> Result<BTreeMap<(String, String), (OvertimeTarget, Arc<OvertimeCommandPorts>)>, BusinessError>
{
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
    targets: BTreeMap<(String, String), (OvertimeTarget, Arc<OvertimeCommandPorts>)>,
) -> Router {
    // `PATCH=POST` aliases every subpath in the retired route, root
    // create included. The wildcard mirrors the retired `[...path]`
    // catch-all: dispatch uses only the first segment (`path[0]`).
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/overtime-requests",
            post(create).patch(create),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/overtime-requests/{*path}",
            post(command).patch(command),
        )
        .with_state(Arc::new(AppState { targets }))
}

/// Router for the lead to mount on the private native People Payroll axum
/// service. Each target carries its preview/command ports and write store.
pub fn router(
    targets: Vec<(OvertimeTarget, Arc<OvertimeCommandPorts>)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

/// Reader-injection path used by owner-local contract tests.
pub fn router_with_ports(
    targets: Vec<(OvertimeTarget, Arc<OvertimeCommandPorts>)>,
) -> Result<Router, BusinessError> {
    router(targets)
}

fn ports_for<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a (OvertimeTarget, Arc<OvertimeCommandPorts>), BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|host| !host.is_empty() && host.len() <= 253)
        .ok_or_else(not_found)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(not_found)
}

fn ok(data: Value) -> Response {
    let mut response = (StatusCode::OK, Json(json!({"data": data}))).into_response();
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

async fn body_value(request: Request) -> Result<Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), MAX_BODY)
        .await
        .map_err(|_| invalid("VALIDATION_FAILED", "Invalid overtime request body."))?;
    serde_json::from_slice(&bytes)
        .map_err(|_| invalid("VALIDATION_FAILED", "Invalid overtime request body."))
}

async fn create(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let (target, ports) = ports_for(&state, &headers, &slug)?;
        check_origin(&headers, &target.origin)?;
        let who = actor(&headers)?;
        let body = body_value(request).await?;
        // Retired route order: the key gate precedes the details schema
        // parse inside create; `preview`/`eligibility` literals arrive
        // on the wildcard path below.
        let key = command_key(&headers)?;
        if !valid_details(&body) {
            return Err(invalid("VALIDATION_FAILED", "Invalid overtime details."));
        }
        ports.command.create(&who, &body, &key).await
    }
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

async fn command(
    State(state): State<Arc<AppState>>,
    Path((slug, rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    // Retired catch-all: only `path[0]` dispatches; deeper segments are
    // ignored exactly as the Next route ignored them.
    let id = rest.split('/').next().unwrap_or_default().to_owned();
    let headers = request.headers().clone();
    let result = async {
        let (target, ports) = ports_for(&state, &headers, &slug)?;
        check_origin(&headers, &target.origin)?;
        let who = actor(&headers)?;
        let body = body_value(request).await?;
        if id == "preview" {
            if !valid_details(&body) {
                return Err(invalid("VALIDATION_FAILED", "Invalid overtime details."));
            }
            let actual = body.get("actual").and_then(Value::as_bool).unwrap_or(false);
            // Retired route passes any string `raw.id` through a visible
            // `getOvertime` resolution (404 when absent); the preview
            // port owns that resolution. Non-strings exclude nothing.
            let exclude = body.get("id").and_then(Value::as_str).map(str::to_owned);
            return ports
                .preview
                .preview(&who, &body, actual, exclude.as_deref())
                .await;
        }
        let key = command_key(&headers)?;
        if id == "eligibility" {
            if !valid_eligibility(&body) {
                return Err(invalid(
                    "VALIDATION_FAILED",
                    "Invalid overtime eligibility.",
                ));
            }
            return ports.command.eligibility(&who, &body, &key).await;
        }
        // Retired route parses the command schema before the service
        // resolves the row; an unresolvable id then surfaces the
        // retained `getOvertime` 404 wording.
        if !valid_command(&body) {
            return Err(invalid("VALIDATION_FAILED", "Invalid overtime command."));
        }
        if !valid_id(&id) {
            return Err(overtime_not_found());
        }
        ports.command.command(&who, &id, &body, &key).await
    }
    .await;
    match result {
        Ok(value) => ok(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakePreview;
    impl OvertimePreviewPort for FakePreview {
        fn preview<'a>(
            &'a self,
            _: &'a OvertimeActor,
            _: &'a Value,
            actual: bool,
            exclude_id: Option<&'a str>,
        ) -> OvertimeFuture<'a, Value> {
            let exclude = exclude_id.map(str::to_owned);
            Box::pin(async move {
                Ok(
                    json!({"minutes": 120, "canSubmit": true, "actual": actual, "excludeId": exclude}),
                )
            })
        }
    }

    struct FakeCommand;
    impl OvertimeCommandPort for FakeCommand {
        fn create<'a>(
            &'a self,
            _: &'a OvertimeActor,
            _: &'a Value,
            key: &'a str,
        ) -> OvertimeFuture<'a, Value> {
            let key = key.to_owned();
            Box::pin(async move {
                Ok(json!({"id": format!("ot-{key}"), "state": "draft", "version": 1}))
            })
        }
        fn command<'a>(
            &'a self,
            _: &'a OvertimeActor,
            id: &'a str,
            body: &'a Value,
            _: &'a str,
        ) -> OvertimeFuture<'a, Value> {
            let (id, action) = (
                id.to_owned(),
                body.get("action").cloned().unwrap_or(Value::Null),
            );
            Box::pin(async move { Ok(json!({"id": id, "action": action, "state": "withdrawn"})) })
        }
        fn eligibility<'a>(
            &'a self,
            _: &'a OvertimeActor,
            body: &'a Value,
            _: &'a str,
        ) -> OvertimeFuture<'a, Value> {
            let engagement = body.get("engagementId").cloned().unwrap_or(Value::Null);
            Box::pin(async move { Ok(json!({"id": engagement, "version": 1})) })
        }
    }

    struct DownCommand;
    impl OvertimePreviewPort for DownCommand {
        fn preview<'a>(
            &'a self,
            _: &'a OvertimeActor,
            _: &'a Value,
            _: bool,
            _: Option<&'a str>,
        ) -> OvertimeFuture<'a, Value> {
            Box::pin(async move { Err(unavailable()) })
        }
    }
    impl OvertimeCommandPort for DownCommand {
        fn create<'a>(
            &'a self,
            _: &'a OvertimeActor,
            _: &'a Value,
            _: &'a str,
        ) -> OvertimeFuture<'a, Value> {
            Box::pin(async move { Err(unavailable()) })
        }
        fn command<'a>(
            &'a self,
            _: &'a OvertimeActor,
            _: &'a str,
            _: &'a Value,
            _: &'a str,
        ) -> OvertimeFuture<'a, Value> {
            Box::pin(async move { Err(unavailable()) })
        }
        fn eligibility<'a>(
            &'a self,
            _: &'a OvertimeActor,
            _: &'a Value,
            _: &'a str,
        ) -> OvertimeFuture<'a, Value> {
            Box::pin(async move { Err(unavailable()) })
        }
    }

    struct FakeWrites;
    impl OvertimeWritePort for FakeWrites {
        fn execute<'a>(&'a self, _: &'a str, _: &'a [Value]) -> OvertimeFuture<'a, u64> {
            Box::pin(async move { Ok(1) })
        }
    }

    fn ports(down: bool) -> Arc<OvertimeCommandPorts> {
        if down {
            Arc::new(OvertimeCommandPorts {
                preview: Arc::new(DownCommand),
                command: Arc::new(DownCommand),
                writes: Arc::new(FakeWrites),
            })
        } else {
            Arc::new(OvertimeCommandPorts {
                preview: Arc::new(FakePreview),
                command: Arc::new(FakeCommand),
                writes: Arc::new(FakeWrites),
            })
        }
    }

    fn target() -> OvertimeTarget {
        OvertimeTarget {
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

    async fn serve(ports: Arc<OvertimeCommandPorts>, raw: String) -> (u16, Value) {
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

    fn post(path: &str, body: &str, extra: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\n{}Content-Length: {}\r\nConnection: close\r\n{}\r\n{}",
            headers(),
            body.len(),
            extra,
            body
        )
    }

    const DETAILS: &str = r#"{"mode":"advance","startLocal":"2026-11-28T08:00","endLocal":"2026-11-28T10:00","timezone":"Asia/Bangkok","reason":"Release work"}"#;

    #[test]
    fn targets_must_be_exact_and_distinct() {
        assert!(router_with_ports(vec![(target(), ports(false))]).is_ok());
        assert!(
            router_with_ports(vec![(target(), ports(false)), (target(), ports(false))]).is_err()
        );
    }

    #[tokio::test]
    async fn dispatch_matches_the_retired_route() {
        let base = "/api/v1/holdings/acme/overtime-requests";
        // Create needs a key.
        let (code, body) = serve(ports(false), post(base, DETAILS, "")).await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("COMMAND_KEY_REQUIRED"));

        let (code, body) =
            serve(ports(false), post(base, DETAILS, "Idempotency-Key: k1\r\n")).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["id"], json!("ot-k1"));

        // Preview needs no key.
        let (code, body) = serve(ports(false), post(&format!("{base}/preview"), DETAILS, "")).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["canSubmit"], json!(true));

        // Command on POST and PATCH alike.
        let cmd_body = r#"{"action":"withdraw","expectedVersion":1}"#;
        let (code, body) = serve(
            ports(false),
            post(&format!("{base}/ot-1"), cmd_body, "Idempotency-Key: k2\r\n"),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["action"], json!("withdraw"));

        let patch = format!(
            "PATCH {base}/ot-1 HTTP/1.1\r\n{}Idempotency-Key: k2\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            headers(),
            cmd_body.len(),
            cmd_body
        );
        let (code, _) = serve(ports(false), patch).await;
        assert_eq!(code, 200);

        // Eligibility.
        let elig = r#"{"engagementId":"e-1","expectedVersion":0,"eligible":true,"reason":"Promoted staff"}"#;
        let (code, body) = serve(
            ports(false),
            post(
                &format!("{base}/eligibility"),
                elig,
                "Idempotency-Key: k3\r\n",
            ),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["id"], json!("e-1"));

        // Bad body and wrong origin fail before the ports.
        let (code, _) = serve(ports(false), post(base, "{}", "Idempotency-Key: k1\r\n")).await;
        assert_eq!(code, 422);
        let (code, body) = serve(
            ports(false),
            post(
                base,
                DETAILS,
                "Origin: https://evil.test\r\nIdempotency-Key: k1\r\n",
            ),
        )
        .await;
        assert_eq!(code, 403);
        assert_eq!(body["error"]["code"], json!("ORIGIN_FORBIDDEN"));

        let (code, _) = serve(ports(true), post(base, DETAILS, "Idempotency-Key: k1\r\n")).await;
        assert_eq!(code, 503);
    }

    #[tokio::test]
    async fn patch_alias_catchall_and_key_order_match_the_retired_route() {
        let base = "/api/v1/holdings/acme/overtime-requests";
        // PATCH aliases POST at the root create subpath too.
        let patch_create = format!(
            "PATCH {base} HTTP/1.1\r\n{}Idempotency-Key: k1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            headers(),
            DETAILS.len(),
            DETAILS
        );
        let (code, body) = serve(ports(false), patch_create).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["id"], json!("ot-k1"));

        // Catch-all: only the first segment dispatches.
        let cmd_body = r#"{"action":"withdraw","expectedVersion":1}"#;
        let (code, body) = serve(
            ports(false),
            post(
                &format!("{base}/ot-1/extra/deep"),
                cmd_body,
                "Idempotency-Key: k2\r\n",
            ),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["id"], json!("ot-1"));

        // Create: missing key wins over an invalid details body.
        let (code, body) = serve(ports(false), post(base, "{}", "")).await;
        assert_eq!(code, 422);
        assert_eq!(body["error"]["code"], json!("COMMAND_KEY_REQUIRED"));

        // Preview: any string `id` is the exclusion candidate; a
        // non-string `id` excludes nothing. No key is required.
        let with_id = r#"{"id":"ot-9","mode":"advance","startLocal":"2026-11-28T08:00","endLocal":"2026-11-28T10:00","timezone":"Asia/Bangkok","reason":"Release work"}"#;
        let (code, body) = serve(ports(false), post(&format!("{base}/preview"), with_id, "")).await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["excludeId"], json!("ot-9"));

        let numeric_id = r#"{"id":9,"mode":"advance","startLocal":"2026-11-28T08:00","endLocal":"2026-11-28T10:00","timezone":"Asia/Bangkok","reason":"Release work"}"#;
        let (code, body) = serve(
            ports(false),
            post(&format!("{base}/preview/extra"), numeric_id, ""),
        )
        .await;
        assert_eq!(code, 200);
        assert_eq!(body["data"]["excludeId"], Value::Null);

        // Command schema failure precedes id resolution; a well-formed
        // command on an unresolvable id surfaces the retained 404.
        let (code, _) = serve(
            ports(false),
            post(
                &format!("{base}/bad%20id"),
                r#"{"action":"delete","expectedVersion":1}"#,
                "Idempotency-Key: k2\r\n",
            ),
        )
        .await;
        assert_eq!(code, 422);
        let (code, body) = serve(
            ports(false),
            post(
                &format!("{base}/bad%20id"),
                cmd_body,
                "Idempotency-Key: k2\r\n",
            ),
        )
        .await;
        assert_eq!(code, 404);
        assert_eq!(
            body["error"]["message"],
            json!("Overtime request not found.")
        );
    }
}
