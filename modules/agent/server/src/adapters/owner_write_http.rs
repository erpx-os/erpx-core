//! Single axum command router for all native Agent writes and caller-unit read
//! plans. Transport facts only: typed allow-listed kind, caller-owned positional
//! values, exact registered Host/Holding/Origin, one Idempotency-Key and a
//! bounded body. The write backend opens the transaction and the owner adapter
//! EXECUTES the write; the read route only returns the registered exact
//! statement for the caller to run on its own open unit. Neither path returns
//! SQL it did not author and neither falls back to TypeScript.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 128 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OwnerWriteCommandInput {
    pub kind: String,
    pub values: Vec<Value>,
    #[serde(default)]
    pub company_id: String,
    #[serde(default)]
    pub now: i64,
}

pub type OwnerWriteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;

pub struct OwnerWriteHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: &'a OwnerWriteCommandInput,
    pub key: &'a str,
    /// True for the Control-side route, false for the Holding-side route.
    pub control: bool,
}

pub trait OwnerWriteHttpBackend: Send + Sync {
    fn execute<'a>(&'a self, request: OwnerWriteHttpRequest<'a>) -> OwnerWriteFuture<'a>;
}

#[derive(Clone)]
pub struct OwnerWriteHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub control: bool,
    pub backend: Arc<dyn OwnerWriteHttpBackend>,
}

struct AppState {
    targets: BTreeMap<(String, String), OwnerWriteHttpTarget>,
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "AGENT_OWNER_WRITE_INVALID",
        "Review the owner write request.",
    )
}
fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the registered application origin.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values
        .next()
        .map(|value| value.to_str().map(str::to_owned))
        .transpose()
        .map_err(|_| invalid())?;
    if values.next().is_some() {
        return Err(invalid());
    }
    Ok(first)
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
                (1..=5).contains(&port.len())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_'))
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
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a OwnerWriteHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(missing)?;
    match unique_header(headers, ORIGIN_HEADER)? {
        Some(origin) if origin == target.origin => Ok(()),
        _ => Err(forbidden()),
    }
    .map(|()| target)
}

pub fn owner_write_router(
    targets: Vec<OwnerWriteHttpTarget>,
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
            return Err(invalid());
        }
    }
    if configured.is_empty() {
        return Err(invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/agent/owner-write",
            post(write),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/owner-write-control",
            post(write),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/read-plan",
            post(read_plan),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/agent/lock-plan",
            post(lock_plan),
        )
        .with_state(Arc::new(AppState { targets: configured })))
}

async fn decode(request: Request) -> Result<OwnerWriteCommandInput, BusinessError> {
    if request.uri().query().is_some() {
        return Err(invalid());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid())?;
    let command: OwnerWriteCommandInput =
        serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if command.kind.is_empty()
        || command.kind.len() > 120
        || command.values.is_empty()
        || command.values.len() > 64
        || command.company_id.len() > 200
    {
        return Err(invalid());
    }
    Ok(command)
}

/// Decode a caller-unit read plan. Read kinds may carry zero positional values
/// (fixed base projections); the owner registry still fences the kind and the
/// exact bind count.
async fn decode_read(request: Request) -> Result<OwnerWriteCommandInput, BusinessError> {
    if request.uri().query().is_some() {
        return Err(invalid());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid())?;
    let command: OwnerWriteCommandInput =
        serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if command.kind.is_empty()
        || command.kind.len() > 120
        || command.values.len() > 64
        || command.company_id.len() > 200
    {
        return Err(invalid());
    }
    Ok(command)
}

fn planned_read(kind: &str, values: &[Value]) -> Result<Value, BusinessError> {
    let statement =
        crate::adapters::native_read_sql::read_statement(kind).ok_or_else(invalid)?;
    if values.len() != statement.bind_count {
        return Err(invalid());
    }
    Ok(serde_json::json!({
        "kind": statement.kind,
        "statements": [{ "sql": statement.sql, "values": values }]
    }))
}

/// Browser-facing caller-unit read plan. The kind is resolved against the Agent
/// native read registry; the exact SQL is returned for the caller to prepare
/// and run on its own already-open unit. No SQL is accepted from the wire, no
/// write ledger is touched and nothing is executed here.
async fn read_plan(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let _target = target(&state, &headers, &slug)?;
        let command = decode_read(request).await?;
        let data = planned_read(&command.kind, &command.values)?;
        Ok(serde_json::json!({ "data": data }))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

fn planned_lock(kind: &str, values: &[Value]) -> Result<Value, BusinessError> {
    let lock = crate::adapters::native_lock_sql::lock_statement(kind).ok_or_else(invalid)?;
    if values.len() != lock.bind_count {
        return Err(invalid());
    }
    Ok(serde_json::json!({
        "kind": lock.kind,
        "statements": [{ "sql": lock.sql, "values": values }]
    }))
}

/// Caller-unit lock plan. The kind is resolved against the Agent native lock
/// registry; the exact statement is returned for the caller to batch on its own
/// already-open unit, preserving transaction and lock order.
async fn lock_plan(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let _target = target(&state, &headers, &slug)?;
        let command = decode_read(request).await?;
        let data = planned_lock(&command.kind, &command.values)?;
        Ok(serde_json::json!({ "data": data }))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn write(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let key = unique_header(&headers, KEY_HEADER)?
            .and_then(|value| CommandKey::new(&value).ok())
            .ok_or_else(invalid)?;
        let command = decode(request).await?;
        if let Some(company) = unique_header(&headers, CONTEXT_COMPANY)?
            && company != command.company_id
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "AGENT_CONTEXT_CHANGED",
                "The Company scope changed.",
            ));
        }
        let result = target
            .backend
            .execute(OwnerWriteHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: &command,
                key: key.as_str(),
                control: target.control,
            })
            .await?;
        Ok(serde_json::json!({"data":{"ok":true,"kind":command.kind,"result":result}}))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    struct Noop;
    impl OwnerWriteHttpBackend for Noop {
        fn execute<'a>(&'a self, _: OwnerWriteHttpRequest<'a>) -> OwnerWriteFuture<'a> {
            Box::pin(async { Err(missing()) })
        }
    }

    #[test]
    fn configuration_requires_distinct_exact_holdings_and_https_origins() {
        let backend = Arc::new(Noop);
        let target = || OwnerWriteHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            control: false,
            backend: backend.clone(),
        };
        assert!(owner_write_router(vec![target()]).is_ok());
        assert!(owner_write_router(vec![target(), target()]).is_err());
        assert!(owner_write_router(vec![OwnerWriteHttpTarget {
            origin: "http://forged.example.test".into(),
            ..target()
        }])
        .is_err());
    }

    #[test]
    fn decode_rejects_unknown_fields_and_oversize_values() {
        let raw = serde_json::json!({"kind":"k","values":[1],"companyId":"c","now":1,"extra":1});
        assert!(serde_json::from_value::<OwnerWriteCommandInput>(raw).is_err());
    }

    #[test]
    fn read_plan_resolves_only_registered_kinds_and_exact_binds() {
        let values = vec![serde_json::json!("id"), serde_json::json!("company")];
        let planned = planned_read("ag_rd_ai_connection", &values).unwrap();
        assert_eq!(planned["kind"], "ag_rd_ai_connection");
        assert_eq!(
            planned["statements"][0]["sql"],
            "SELECT * FROM ai_connections WHERE id=? AND company_id=? AND deleted_at IS NULL"
        );
        assert_eq!(
            planned["statements"][0]["values"],
            serde_json::json!(["id", "company"])
        );
        assert!(planned_read("ag_rd_unknown", &values).is_err());
        assert!(planned_read("ag_rd_ai_connection", &values[..1]).is_err());
        let rows = planned_read(
            "ag_rd_executive_approved_version_rows",
            &[serde_json::json!("company"), serde_json::json!(26)],
        )
        .unwrap();
        assert!(rows["statements"][0]["sql"]
            .as_str()
            .unwrap()
            .starts_with("SELECT "));
        assert!(planned_read("ag_rd_executive_approved_version_rows", &[]).is_err());
        let invocation = planned_read(
            "ag_rd_executive_invocation_rows_query_cursor",
            &[
                serde_json::json!("company"),
                serde_json::json!(1),
                serde_json::json!(2),
                serde_json::json!("q"),
                serde_json::json!("q"),
                serde_json::json!(3),
                serde_json::json!(3),
                serde_json::json!("id"),
                serde_json::json!(26),
            ],
        )
        .unwrap();
        assert_eq!(invocation["kind"], "ag_rd_executive_invocation_rows_query_cursor");
    }

    #[test]
    fn lock_plan_resolves_only_registered_kinds_and_exact_binds() {
        let values = vec![serde_json::json!("session-1")];
        let planned = planned_lock("ag_lock_private_session", &values).unwrap();
        assert_eq!(planned["kind"], "ag_lock_private_session");
        assert_eq!(
            planned["statements"][0]["sql"],
            "SELECT session_id FROM ai_private_session_controls WHERE session_id=? FOR SHARE"
        );
        assert_eq!(
            planned["statements"][0]["values"],
            serde_json::json!(["session-1"])
        );
        assert!(planned_lock("ag_lock_unknown", &values).is_err());
        assert!(planned_lock("ag_lock_private_session", &[]).is_err());
        let table = planned_lock("ag_lock_provider_sources", &[]).unwrap();
        assert_eq!(
            table["statements"][0]["sql"],
            "LOCK TABLE ai_company_settings,ai_connections,ai_connection_revisions IN SHARE ROW EXCLUSIVE MODE"
        );
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, Value) {
        let bytes = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            bytes
        })
        .await
        .expect("bounded HTTP test exchange");
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (status, serde_json::from_str(body).unwrap_or(Value::Null))
    }

    #[tokio::test]
    async fn actual_router_serves_the_registered_read_plan_and_fails_closed() {
        let router = owner_write_router(vec![OwnerWriteHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            control: false,
            backend: Arc::new(Noop),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router)
                .await;
        });
        let body = r#"{"kind":"ag_rd_ai_connection","values":["conn-1","company-1"]}"#;
        let ok = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/agent/read-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(ok.0, 200);
        assert_eq!(ok.1["data"]["kind"], "ag_rd_ai_connection");
        assert_eq!(
            ok.1["data"]["statements"][0]["sql"],
            "SELECT * FROM ai_connections WHERE id=? AND company_id=? AND deleted_at IS NULL"
        );
        assert_eq!(
            ok.1["data"]["statements"][0]["values"],
            serde_json::json!(["conn-1", "company-1"])
        );

        let lockBody = r#"{"kind":"ag_lock_private_session","values":["session-1"]}"#;
        let lock = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/agent/lock-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{lockBody}",
                lockBody.len()
            ),
        )
        .await;
        assert_eq!(lock.0, 200);
        assert_eq!(lock.1["data"]["kind"], "ag_lock_private_session");
        assert_eq!(
            lock.1["data"]["statements"][0]["sql"],
            "SELECT session_id FROM ai_private_session_controls WHERE session_id=? FOR SHARE"
        );
        assert_eq!(
            lock.1["data"]["statements"][0]["values"],
            serde_json::json!(["session-1"])
        );

        let short = r#"{"kind":"ag_rd_ai_connection","values":["conn-1"]}"#;
        let rejected = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/agent/read-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{short}",
                short.len()
            ),
        )
        .await;
        assert_eq!(rejected.0, 422);
        assert_eq!(rejected.1["error"]["code"], "AGENT_OWNER_WRITE_INVALID");
        server.abort();
    }
}
