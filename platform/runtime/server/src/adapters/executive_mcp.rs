//! Owner-local HTTP ingress for the Executive MCP endpoint
//! (`/api/mcp/executive`, GET/POST/DELETE in the retained route file).
//!
//! Mirrors `adapters/executive/mcp.ts` (`handleExecutiveMcp`): origin pin,
//! bearer-token principal resolution, the shared per-minute rate budget,
//! POST-only JSON-RPC (stateless Streamable HTTP, no sessions), principal
//! rechecks around tool execution, last-used touch and the final Control
//! audit. Session/Work resolution and the Executive reads stay composition
//! responsibilities behind [`ExecutiveMcpBackend`]; the Control writes the
//! Runtime schema owns live in [`PgExecutiveMcpControl`] with the exact
//! retained `runtime_stmt_16` / `runtime_stmt_17` statements.
use crate::application::executive_mcp::{ExecutiveMcpTools, McpActor, execute_tool};
use crate::domain::executive_connections::TokenRow;
use crate::domain::executive_mcp::{
    TOOL_NAMES, ToolArguments, annotations, negotiate_protocol_version, parse_tool_arguments,
    tool_description, tool_input_schema,
};
use crate::public::http_support::{
    HeaderValue, IntoResponse, Json, Request, Response, Router, State, StatusCode, body::Body,
    body::to_bytes, header, json, routing, serde_json,
};
use crate::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const BODY_LIMIT: usize = 32 * 1024;
const RESPONSE_LIMIT: usize = 2 * 128 * 1024 + 8192;
const SERVER_NAME: &str = "erpx-executive";
const SERVER_VERSION: &str = "1.0.0";

pub type ExecutiveMcpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// The resolved token principal: the live persisted token plus the actor the
/// composition backend built from current assignment/IAM/eligibility facts.
pub struct ExecutiveMcpPrincipal {
    pub token: TokenRow,
    pub actor: McpActor,
}

/// One final Control audit row (`runtime_stmt_17` binds). The row id is
/// minted by the store (`gen_random_uuid()`), as in connection creation.
pub struct ExecutiveMcpAudit {
    pub token_id: Option<String>,
    pub user_id: Option<String>,
    pub company_id: Option<String>,
    pub assignment_id: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub action: String,
    pub outcome: &'static str,
    pub code: String,
    pub started_at: i64,
    pub duration_ms: i64,
}

/// Composition-owned bearer authentication and Executive reads. The router
/// mints no session, resolves no identity and executes no business SQL.
pub trait ExecutiveMcpBackend: ExecutiveMcpTools + Send + Sync {
    /// Find the persisted token for an `Authorization` header (the hash
    /// lookup stays with the Control store composition supplies).
    fn find_token<'a>(
        &'a self,
        authorization: Option<&'a str>,
        now: i64,
    ) -> ExecutiveMcpFuture<'a, TokenRow>;
    /// Resolve the live token's current principal (assignment version,
    /// organization scope, IAM and executive eligibility re-read).
    fn resolve_principal<'a>(
        &'a self,
        token: &'a TokenRow,
        now: i64,
    ) -> ExecutiveMcpFuture<'a, ExecutiveMcpPrincipal>;
    /// Re-resolve and fail when authority changed during the request.
    fn recheck_principal<'a>(
        &'a self,
        principal: &'a ExecutiveMcpPrincipal,
        now: i64,
    ) -> ExecutiveMcpFuture<'a, ()>;
    /// Consume one shared MCP request from the per-user/company minute
    /// budget (the native `consume_rate` over the Control pool).
    fn consume_rate_limit<'a>(
        &'a self,
        authorization: Option<&'a str>,
        now: i64,
    ) -> ExecutiveMcpFuture<'a, ()>;
    /// Touch `last_used_at` (`runtime_stmt_16`, Control).
    fn touch_token<'a>(&'a self, token_id: &'a str, now: i64) -> ExecutiveMcpFuture<'a, ()>;
    /// Persist the final audit row (`runtime_stmt_17`, Control). Failure
    /// fails the whole request closed, as the retained handler does.
    fn audit<'a>(&'a self, entry: &'a ExecutiveMcpAudit) -> ExecutiveMcpFuture<'a, ()>;
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EXECUTIVE_UNAVAILABLE",
        "Executive MCP is temporarily unavailable. Retry later.",
    )
}

/// Control-pool writes the Runtime schema owns, byte-identical to the
/// retained native statements. Composition backends call these directly.
pub struct PgExecutiveMcpControl {
    control: DatabasePool,
}

impl PgExecutiveMcpControl {
    pub fn new(control: DatabasePool) -> Self {
        Self { control }
    }

    /// `runtime_stmt_16`: UPDATE executive_external_tokens SET last_used_at.
    pub async fn touch_token(&self, token_id: &str, now: i64) -> Result<(), BusinessError> {
        sqlx::query("UPDATE executive_external_tokens SET last_used_at=$1 WHERE id=$2 AND revoked_at IS NULL")
            .bind(now)
            .bind(token_id)
            .execute(self.control.raw())
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }

    /// `runtime_stmt_17`: INSERT INTO executive_mcp_audit(...).
    pub async fn audit(&self, entry: &ExecutiveMcpAudit) -> Result<(), BusinessError> {
        sqlx::query(
            "INSERT INTO executive_mcp_audit(id,token_id,user_id,company_id,assignment_id,branch_id,department_id,action,outcome,code,started_at,duration_ms) VALUES(gen_random_uuid()::text,$1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11)",
        )
        .bind(&entry.token_id)
        .bind(&entry.user_id)
        .bind(&entry.company_id)
        .bind(&entry.assignment_id)
        .bind(&entry.branch_id)
        .bind(&entry.department_id)
        .bind(&entry.action)
        .bind(entry.outcome)
        .bind(&entry.code)
        .bind(entry.started_at)
        .bind(entry.duration_ms)
        .execute(self.control.raw())
        .await
        .map_err(|_| unavailable())?;
        Ok(())
    }
}

/// One HTTP-layer failure (`httpFailure` in the retained handler): a JSON-RPC
/// error envelope at the matching HTTP status.
#[derive(Clone, Copy)]
struct HttpFailure {
    status: u16,
    code: &'static str,
    message: &'static str,
}

impl HttpFailure {
    fn new(status: u16, code: &'static str, message: &'static str) -> Self {
        Self {
            status,
            code,
            message,
        }
    }

    fn from_business(error: &BusinessError) -> Self {
        let status = match error.code {
            "BODY_TOO_LARGE" => 413,
            "CONTENT_TYPE_REQUIRED" => 415,
            "METHOD_NOT_ALLOWED" => 405,
            "RATE_LIMITED" => 429,
            _ => match error.kind {
                FailureKind::InvalidInput => 422,
                FailureKind::Unauthenticated => 401,
                FailureKind::Forbidden => 403,
                FailureKind::NotFound => 404,
                FailureKind::Conflict => 409,
                FailureKind::Unavailable => 503,
            },
        };
        Self {
            status,
            code: error.code,
            message: error.message,
        }
    }

    fn unavailable() -> Self {
        Self::new(
            503,
            "EXECUTIVE_UNAVAILABLE",
            "Executive MCP is temporarily unavailable. Retry later.",
        )
    }
}

type McpResult<T> = Result<T, HttpFailure>;

impl From<BusinessError> for HttpFailure {
    fn from(error: BusinessError) -> Self {
        HttpFailure::from_business(&error)
    }
}

fn business_status(kind: FailureKind) -> u16 {
    match kind {
        FailureKind::InvalidInput => 422,
        FailureKind::Unauthenticated => 401,
        FailureKind::Forbidden => 403,
        FailureKind::NotFound => 404,
        FailureKind::Conflict => 409,
        FailureKind::Unavailable => 503,
    }
}

struct ExecutiveMcpState {
    backend: Arc<dyn ExecutiveMcpBackend>,
    public_origin: String,
    /// Host -> public origin pins (multi-host mount). Empty keeps the
    /// single-origin pin above.
    origins: BTreeMap<String, String>,
}

/// Build the owner router for `/api/mcp/executive`. The lead mounts it
/// beside the Executive connections and rate-limit routers.
pub fn executive_mcp_router(
    backend: Arc<dyn ExecutiveMcpBackend>,
    public_origin: String,
) -> Result<Router, BusinessError> {
    if !public_origin.starts_with("https://") || public_origin.len() <= 8 {
        return Err(BusinessError::invalid(
            "EXECUTIVE_MCP_CONFIGURATION_INVALID",
            "Use the registered public origin.",
        ));
    }
    Ok(Router::new()
        .route("/api/mcp/executive", routing::any(handle))
        .with_state(Arc::new(ExecutiveMcpState {
            backend,
            public_origin,
            origins: BTreeMap::new(),
        })))
}

/// Multi-host variant: one router serving every registered Holding host,
/// each pinned to its own `https://{host}` origin (selected by the `Host`
/// header, as the sibling target routers select their target). Requests
/// carrying an `Origin` must match the pin for their host; requests
/// without one (typical MCP clients) pass on any host, as before.
pub fn executive_mcp_router_with_origins(
    backend: Arc<dyn ExecutiveMcpBackend>,
    origins: BTreeMap<String, String>,
) -> Result<Router, BusinessError> {
    let invalid = || {
        BusinessError::invalid(
            "EXECUTIVE_MCP_CONFIGURATION_INVALID",
            "Use the registered public origins.",
        )
    };
    if origins.is_empty()
        || origins.iter().any(|(host, origin)| {
            host.is_empty() || !origin.starts_with("https://") || origin.len() <= 8
        })
    {
        return Err(invalid());
    }
    Ok(Router::new()
        .route("/api/mcp/executive", routing::any(handle))
        .with_state(Arc::new(ExecutiveMcpState {
            backend,
            public_origin: String::new(),
            origins,
        })))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis().min(i64::MAX as u128) as i64)
}

fn http_failure_response(failure: HttpFailure, now: i64) -> Response {
    let mut response = (
        StatusCode::from_u16(failure.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        Json(json!({
            "jsonrpc": "2.0",
            "id": null,
            "error": {
                "code": -32000,
                "message": failure.message,
                "data": {"code": failure.code}
            }
        })),
    )
        .into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    if failure.status == 401 {
        response.headers_mut().insert(
            header::WWW_AUTHENTICATE,
            HeaderValue::from_static("Bearer realm=\"ERPX Executive\""),
        );
    }
    if failure.status == 429 {
        let retry_after = (60 - (now.div_euclid(1000) % 60)).to_string();
        if let Ok(value) = HeaderValue::from_str(&retry_after) {
            response.headers_mut().insert(header::RETRY_AFTER, value);
        }
    }
    response
}

fn rpc_error(id: &Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn tool_error_result(code: &str, message: &str) -> Value {
    json!({
        "content": [{"type": "text", "text": json!({"error": {"code": code, "message": message}}).to_string()}],
        "isError": true
    })
}

fn server_info() -> Value {
    json!({"name": SERVER_NAME, "version": SERVER_VERSION})
}

fn tools_list() -> Value {
    let tools: Vec<Value> = TOOL_NAMES
        .iter()
        .map(|name| {
            json!({
                "name": name,
                "description": tool_description(name),
                "inputSchema": tool_input_schema(name),
                "annotations": annotations(),
            })
        })
        .collect();
    json!({"tools": tools})
}

fn rpc_result(id: &Value, result: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
}

/// The retained `handleExecutiveMcp` request lifecycle, in order: origin,
/// token, principal, rate budget, POST gate, one bounded JSON-RPC message,
/// principal rechecks around execution, size bound, last-used touch, and
/// the final audit row (whose failure replaces the response with 503).
async fn handle(State(state): State<Arc<ExecutiveMcpState>>, request: Request) -> Response {
    let started = now_ms();
    let method = request.method().as_str().to_owned();
    let headers = request.headers().clone();
    let wants_sse = headers
        .get(header::ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.contains("text/event-stream"));
    let backend = state.backend.clone();

    let mut token: Option<TokenRow> = None;
    let mut principal: Option<ExecutiveMcpPrincipal> = None;
    let mut action = "request".to_owned();
    let mut outcome: &'static str = "success";
    let mut code = "OK".to_owned();

    let result: McpResult<(u16, Option<String>)> = async {
        if let Some(origin) = headers
            .get(header::ORIGIN)
            .and_then(|v| v.to_str().ok())
        {
            let allowed = if state.origins.is_empty() {
                origin == state.public_origin
            } else {
                headers
                    .get(header::HOST)
                    .and_then(|value| value.to_str().ok())
                    .and_then(|host| state.origins.get(host))
                    .is_some_and(|pinned| pinned == origin)
            };
            if !allowed {
                return Err(HttpFailure::new(
                    403,
                    "ORIGIN_FORBIDDEN",
                    "This MCP origin is not allowed.",
                ));
            }
        }
        let authorization = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let found = backend.find_token(authorization.as_deref(), now_ms()).await?;
        token = Some(found.clone());
        let resolved = backend.resolve_principal(&found, now_ms()).await?;
        principal = Some(resolved);
        backend
            .consume_rate_limit(authorization.as_deref(), now_ms())
            .await?;
        if method != "POST" {
            return Err(HttpFailure::new(
                405,
                "METHOD_NOT_ALLOWED",
                "Use Streamable HTTP POST. This endpoint holds no sessions or subscription streams.",
            ));
        }
        let content_type = headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !content_type.to_ascii_lowercase().starts_with("application/json") {
            return Err(HttpFailure::new(
                415,
                "CONTENT_TYPE_REQUIRED",
                "Use application/json.",
            ));
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT + 1)
            .await
            .map_err(|_| HttpFailure::new(413, "BODY_TOO_LARGE", "MCP requests are limited to 32 KiB."))?;
        if bytes.len() > BODY_LIMIT {
            return Err(HttpFailure::new(
                413,
                "BODY_TOO_LARGE",
                "MCP requests are limited to 32 KiB.",
            ));
        }
        let raw: Value = serde_json::from_slice(&bytes).map_err(|_| {
            HttpFailure::new(400, "INVALID_JSON", "Use a valid JSON-RPC request.")
        })?;
        if raw.as_object().is_none() {
            return Err(HttpFailure::new(
                400,
                "INVALID_REQUEST",
                "Send one JSON-RPC request at a time.",
            ));
        }
        let id = raw.get("id").cloned().unwrap_or(Value::Null);
        let has_id = raw.get("id").is_some();
        let id_valid = matches!(id, Value::String(_) | Value::Number(_));
        let rpc_method = raw.get("method").and_then(Value::as_str);
        let params = raw.get("params").cloned().unwrap_or(Value::Null);
        let tool_name: Option<String> = if rpc_method == Some("tools/call") {
            params
                .get("name")
                .and_then(Value::as_str)
                .filter(|name| TOOL_NAMES.contains(name))
                .map(str::to_owned)
        } else {
            None
        };
        action = match &tool_name {
            Some(name) => name.clone(),
            None => match rpc_method {
                Some(
                    m @ ("initialize" | "server/discover" | "tools/list" | "ping"
                    | "notifications/initialized"),
                ) => m.to_owned(),
                _ => "unknown".to_owned(),
            },
        };
        let dispatch: (u16, Option<String>) = if rpc_method.is_none() || (has_id && !id_valid) {
            outcome = "denied";
            code = "PROTOCOL_REJECTED".to_owned();
            (
                400,
                Some(serde_json::to_string(&rpc_error(&id, -32600, "Invalid Request")).unwrap()),
            )
        } else if !has_id {
            // Notifications (incl. notifications/initialized) hold no stream.
            (202, None)
        } else {
            match rpc_method.unwrap_or_default() {
                "initialize" => {
                    let requested = params.get("protocolVersion").and_then(Value::as_str);
                    (
                        200,
                        Some(rpc_result(
                            &id,
                            json!({
                                "protocolVersion": negotiate_protocol_version(requested),
                                "capabilities": {"tools": {}},
                                "serverInfo": server_info(),
                            }),
                        )),
                    )
                }
                "server/discover" => {
                    let requested = params.get("protocolVersion").and_then(Value::as_str);
                    let version = if requested == Some(crate::domain::executive_mcp::MODERN_PROTOCOL_VERSION) {
                        crate::domain::executive_mcp::MODERN_PROTOCOL_VERSION
                    } else {
                        crate::domain::executive_mcp::LATEST_PROTOCOL_VERSION
                    };
                    (
                        200,
                        Some(rpc_result(
                            &id,
                            json!({
                                "protocolVersion": version,
                                "capabilities": {"tools": {}},
                                "serverInfo": server_info(),
                            }),
                        )),
                    )
                }
                "ping" => (200, Some(rpc_result(&id, json!({})))),
                "tools/list" => (200, Some(rpc_result(&id, tools_list()))),
                "tools/call" => {
                    let arguments: Value = params
                        .get("arguments")
                        .cloned()
                        .unwrap_or_else(|| json!({}));
                    let parsed: Option<ToolArguments> = tool_name
                        .as_deref()
                        .and_then(|name| parse_tool_arguments(name, &arguments).ok());
                    let tool_result: Value = match parsed {
                        None => {
                            outcome = "denied";
                            code = "INVALID_TOOL_ARGUMENTS".to_owned();
                            tool_error_result(
                                "INVALID_TOOL_ARGUMENTS",
                                "The tool arguments do not match the declared schema.",
                            )
                        }
                        Some(arguments) => {
                            let current = principal.as_ref().expect("principal resolved");
                            let executed = async {
                                backend.recheck_principal(current, now_ms()).await?;
                                let value = execute_tool(
                                    backend.as_ref(),
                                    &current.actor,
                                    &arguments,
                                    now_ms(),
                                )
                                .await?;
                                backend.recheck_principal(current, now_ms()).await?;
                                Ok::<Value, BusinessError>(value)
                            }
                            .await;
                            match executed {
                                Ok(value) => json!({
                                    "content": [{"type": "text", "text": value.to_string()}],
                                    "structuredContent": value,
                                }),
                                Err(error) => {
                                    let status = business_status(error.kind);
                                    outcome = if status >= 500 { "failed" } else { "denied" };
                                    code = error.code.to_owned();
                                    tool_error_result(error.code, error.message)
                                }
                            }
                        }
                    };
                    (200, Some(rpc_result(&id, tool_result)))
                }
                _ => {
                    outcome = "denied";
                    code = "PROTOCOL_REJECTED".to_owned();
                    (
                        200,
                        Some(
                            serde_json::to_string(&rpc_error(&id, -32601, "Method not found"))
                                .unwrap(),
                        ),
                    )
                }
            }
        };
        if let Some(body) = &dispatch.1
            && body.len() > RESPONSE_LIMIT
        {
            return Err(HttpFailure::new(
                413,
                "RESULT_TOO_LARGE",
                "The MCP response exceeds its size limit.",
            ));
        }
        let current = principal.as_ref().expect("principal resolved");
        backend.recheck_principal(current, now_ms()).await?;
        if dispatch.0 >= 400 {
            outcome = "denied";
            code = "PROTOCOL_REJECTED".to_owned();
        }
        backend.touch_token(&current.token.id, now_ms()).await?;
        Ok(dispatch)
    }
    .await;

    let response = match result {
        Ok((status, body)) => {
            let mut response = match body {
                None => Response::new(Body::empty()),
                Some(text) => {
                    let payload = if wants_sse {
                        format!("event: message\ndata: {text}\n\n")
                    } else {
                        text
                    };
                    let content_type = if wants_sse {
                        "text/event-stream"
                    } else {
                        "application/json"
                    };
                    let mut res = Response::new(Body::from(payload));
                    res.headers_mut().insert(
                        header::CONTENT_TYPE,
                        HeaderValue::from_static(if content_type == "text/event-stream" {
                            "text/event-stream"
                        } else {
                            "application/json"
                        }),
                    );
                    res
                }
            };
            *response.status_mut() =
                StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
            response.headers_mut().insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, no-store"),
            );
            response
        }
        Err(failure) => {
            outcome = if failure.status >= 500 {
                "failed"
            } else {
                "denied"
            };
            code = failure.code.to_owned();
            http_failure_response(failure, now_ms())
        }
    };

    let entry = ExecutiveMcpAudit {
        token_id: token.as_ref().map(|t| t.id.clone()),
        user_id: token.as_ref().map(|t| t.user_id.clone()),
        company_id: token.as_ref().map(|t| t.company_id.clone()),
        assignment_id: token.as_ref().map(|t| t.assignment_id.clone()),
        branch_id: token.as_ref().and_then(|t| t.branch_id.clone()),
        department_id: token.as_ref().and_then(|t| t.department_id.clone()),
        action,
        outcome,
        code,
        started_at: started,
        duration_ms: now_ms() - started,
    };
    match backend.audit(&entry).await {
        Ok(()) => response,
        Err(_) => http_failure_response(HttpFailure::unavailable(), now_ms()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::executive_mcp::{McpAccessView, McpActor, McpToolFuture};
    use crate::domain::executive_connections::rate_limited;
    use crate::domain::executive_mcp::Filters;
    use std::sync::Mutex;

    fn token_row(id: &str) -> TokenRow {
        TokenRow {
            id: id.to_owned(),
            name: "agent".to_owned(),
            user_id: "user-1".to_owned(),
            holding_id: "h001".to_owned(),
            company_id: "company-1".to_owned(),
            assignment_id: "assignment-1".to_owned(),
            assignment_version: 1,
            role: "executive_author".to_owned(),
            assignment_scope_kind: "holding".to_owned(),
            assignment_scope_node_id: None,
            branch_id: None,
            department_id: None,
            scope_label: "Acme · Company-wide".to_owned(),
            created_at: 1,
            expires_at: i64::MAX,
            revoked_at: None,
            last_used_at: None,
        }
    }

    fn invalid_token() -> BusinessError {
        BusinessError::new(
            FailureKind::Unauthenticated,
            "INVALID_TOKEN",
            "This Executive token is invalid, expired or revoked.",
        )
    }

    type AuditLog = Vec<(String, &'static str, String, Option<String>)>;

    #[derive(Default)]
    struct Fake {
        audits: Mutex<AuditLog>,
        rechecks: Mutex<u32>,
        fail_recheck: bool,
        fail_audit: bool,
    }

    impl Fake {
        fn actor() -> McpActor {
            McpActor {
                user_id: "user-1".to_owned(),
                company_id: "company-1".to_owned(),
                branch_id: None,
                department_id: None,
                work: json!({}),
            }
        }
        fn metric_data() -> Value {
            json!({
                "schemaVersion": 2, "metric": "headcount", "total": "3", "status": "ready",
                "unit": "count", "valueScale": 0, "currency": "THB",
                "rows": [{"label": "a", "value": "1"}, {"label": "b", "value": "1"}, {"label": "c", "value": "1"}]
            })
        }
    }

    impl ExecutiveMcpTools for Fake {
        fn dashboard_ids<'a>(
            &'a self,
            _actor: &'a McpActor,
            _cursor: &'a str,
            _now: i64,
            _limit: i64,
        ) -> McpToolFuture<'a, Vec<String>> {
            Box::pin(async { Ok(vec!["report-1".to_owned(), "report-2".to_owned()]) })
        }
        fn access<'a>(
            &'a self,
            _actor: &'a McpActor,
            dashboard_id: &'a str,
        ) -> McpToolFuture<'a, McpAccessView> {
            Box::pin(async move {
                if dashboard_id == "report-1" || dashboard_id == "report-2" {
                    Ok(McpAccessView {
                        title: "Overview".to_owned(),
                        description: String::new(),
                        widgets: json!([{"id": "w1", "title": "People", "description": "", "metric": "headcount", "kind": "kpi"}]),
                        filters: Filters {
                            from: "2026-01-01".to_owned(),
                            to: "2026-12-31".to_owned(),
                            currency: "THB".to_owned(),
                        },
                        version: 2,
                        updated_at: 123,
                        share_version: None,
                        share_mode: None,
                        owner: true,
                    })
                } else {
                    Err(BusinessError::new(
                        FailureKind::NotFound,
                        "REPORT_NOT_FOUND",
                        "This report is unavailable or has not been shared with you.",
                    ))
                }
            })
        }
        fn data<'a>(
            &'a self,
            _actor: &'a McpActor,
            _dashboard_id: &'a str,
            _filters: Option<&'a Filters>,
        ) -> McpToolFuture<'a, Value> {
            Box::pin(async {
                Ok(json!({
                    "metrics": {"headcount": Self::metric_data()},
                    "comparisons": {},
                    "updatedAt": 123, "version": 2, "shareVersion": 0, "mode": "owner"
                }))
            })
        }
        fn catalog<'a>(&'a self, _actor: &'a McpActor) -> McpToolFuture<'a, Value> {
            Box::pin(async { Ok(json!([{"id": "headcount", "available": true}])) })
        }
        fn metric<'a>(
            &'a self,
            _actor: &'a McpActor,
            _metric: &'a str,
            _filters: &'a Filters,
            _breakdown: &'a str,
        ) -> McpToolFuture<'a, Value> {
            Box::pin(async { Ok(Self::metric_data()) })
        }
    }

    impl ExecutiveMcpBackend for Fake {
        fn find_token<'a>(
            &'a self,
            authorization: Option<&'a str>,
            _now: i64,
        ) -> ExecutiveMcpFuture<'a, TokenRow> {
            Box::pin(async move {
                match authorization {
                    Some("Bearer good") => Ok(token_row("token-1")),
                    Some("Bearer limited") => Ok(token_row("token-1")),
                    _ => Err(invalid_token()),
                }
            })
        }
        fn resolve_principal<'a>(
            &'a self,
            token: &'a TokenRow,
            _now: i64,
        ) -> ExecutiveMcpFuture<'a, ExecutiveMcpPrincipal> {
            Box::pin(async move {
                Ok(ExecutiveMcpPrincipal {
                    token: token.clone(),
                    actor: Self::actor(),
                })
            })
        }
        fn recheck_principal<'a>(
            &'a self,
            _principal: &'a ExecutiveMcpPrincipal,
            _now: i64,
        ) -> ExecutiveMcpFuture<'a, ()> {
            Box::pin(async move {
                *self.rechecks.lock().unwrap() += 1;
                if self.fail_recheck {
                    Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "EXECUTIVE_ACCESS_CHANGED",
                        "Executive access changed during this request. Retry with current access.",
                    ))
                } else {
                    Ok(())
                }
            })
        }
        fn consume_rate_limit<'a>(
            &'a self,
            authorization: Option<&'a str>,
            _now: i64,
        ) -> ExecutiveMcpFuture<'a, ()> {
            Box::pin(async move {
                if authorization == Some("Bearer limited") {
                    Err(rate_limited())
                } else {
                    Ok(())
                }
            })
        }
        fn touch_token<'a>(&'a self, _token_id: &'a str, _now: i64) -> ExecutiveMcpFuture<'a, ()> {
            Box::pin(async { Ok(()) })
        }
        fn audit<'a>(&'a self, entry: &'a ExecutiveMcpAudit) -> ExecutiveMcpFuture<'a, ()> {
            Box::pin(async move {
                self.audits.lock().unwrap().push((
                    entry.action.clone(),
                    entry.outcome,
                    entry.code.clone(),
                    entry.token_id.clone(),
                ));
                if self.fail_audit {
                    Err(unavailable())
                } else {
                    Ok(())
                }
            })
        }
    }

    #[tokio::test]
    async fn multi_origin_router_matches_origin_per_host() {
        // Configuration boundary: empty map and non-https pins fail closed.
        let fake = Arc::new(Fake::default());
        assert!(executive_mcp_router_with_origins(fake.clone(), BTreeMap::new()).is_err());
        assert!(
            executive_mcp_router_with_origins(
                fake.clone(),
                BTreeMap::from([(
                    "acme.example.test".to_owned(),
                    "http://acme.example.test".to_owned()
                )]),
            )
            .is_err()
        );
        let origins = BTreeMap::from([
            ("127.0.0.1".to_owned(), "https://127.0.0.1".to_owned()),
            (
                "acme.example.test".to_owned(),
                "https://acme.example.test".to_owned(),
            ),
        ]);
        let router = executive_mcp_router_with_origins(fake, origins).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = crate::public::http_support::serve(listener, router).await;
        });
        let ping = |host: &str, origin: Option<&str>| {
            let origin_line = origin.map_or(String::new(), |value| format!("Origin: {value}\r\n"));
            let body = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
            format!(
                "POST /api/mcp/executive HTTP/1.1\r\nHost: {host}\r\n{origin_line}Authorization: Bearer [REDACTED]\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        // Origin matching the request host's pin passes the origin gate.
        let (status, _, _) = raw_http(
            addr,
            ping("acme.example.test", Some("https://acme.example.test")),
        )
        .await;
        assert_ne!(status, 403);
        // Another registered host's origin does not pass on this host.
        let (status, _, _) =
            raw_http(addr, ping("acme.example.test", Some("https://127.0.0.1"))).await;
        assert_eq!(status, 403);
        // Unregistered host with an Origin never passes.
        let (status, _, _) = raw_http(
            addr,
            ping("foreign.example.test", Some("https://foreign.example.test")),
        )
        .await;
        assert_eq!(status, 403);
        // No Origin (typical MCP client) passes on any host.
        let (status, _, _) = raw_http(addr, ping("acme.example.test", None)).await;
        assert_ne!(status, 403);
        server.abort();
    }

    async fn start(fake: Arc<Fake>) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let router = executive_mcp_router(fake, "https://acme.example.test".to_owned()).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = crate::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    async fn raw_http(addr: std::net::SocketAddr, raw: String) -> (u16, String, Value) {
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
            .and_then(|v| v.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        let parsed = serde_json::from_str(&body).unwrap_or(Value::Null);
        (status, text, parsed)
    }

    fn post(addr: std::net::SocketAddr, path: &str, auth: &str, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: {auth}\r\nContent-Type: application/json\r\nAccept: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .replace("{addr}", &addr.to_string())
    }

    #[tokio::test]
    async fn protocol_discovery_tools_and_audit() {
        let fake = Arc::new(Fake::default());
        let (addr, server) = start(fake.clone()).await;
        let req = |body: &str| post(addr, "/api/mcp/executive", "Bearer good", body);

        let (status, _, body) = raw_http(addr, req(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"t","version":"1"}}}"#)).await;
        assert_eq!(status, 200);
        assert_eq!(body["result"]["protocolVersion"], json!("2025-06-18"));
        assert_eq!(
            body["result"]["serverInfo"]["name"],
            json!("erpx-executive")
        );

        let (status, _, _) = raw_http(
            addr,
            req(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#),
        )
        .await;
        assert_eq!(status, 202);

        let (status, _, body) =
            raw_http(addr, req(r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#)).await;
        assert_eq!(status, 200);
        assert_eq!(body["result"], json!({}));

        let (status, _, body) = raw_http(
            addr,
            req(r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#),
        )
        .await;
        assert_eq!(status, 200);
        let tools = body["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 5);
        assert!(
            tools
                .iter()
                .all(|t| t["annotations"]["readOnlyHint"] == json!(true))
        );

        let (status, _, body) = raw_http(addr, req(r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"query_metric","arguments":{"metric":"headcount","filters":{},"limit":1}}}"#)).await;
        assert_eq!(status, 200);
        let data = &body["result"]["structuredContent"]["data"];
        assert_eq!(data["total"], json!("3"));
        assert_eq!(data["rows"].as_array().unwrap().len(), 1);
        assert_eq!(data["pagination"]["totalRows"], json!(3));
        assert_eq!(data["pagination"]["nextCursor"], json!("1"));

        // Strict schemas: extra SQL/company arguments are tool errors.
        let (_, _, body) = raw_http(addr, req(r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"query_metric","arguments":{"metric":"headcount","filters":{},"sql":"SELECT 1"}}}"#)).await;
        assert_eq!(body["result"]["isError"], json!(true));
        assert!(body["result"].get("structuredContent").is_none());

        let (_, _, body) = raw_http(
            addr,
            req(r#"{"jsonrpc":"2.0","id":6,"method":"bogus/method"}"#),
        )
        .await;
        assert_eq!(body["error"]["code"], json!(-32601));

        let audits = fake.audits.lock().unwrap().clone();
        assert!(
            audits.iter().any(|a| a.0 == "initialize"
                && a.1 == "success"
                && a.3.as_deref() == Some("token-1"))
        );
        assert!(
            audits
                .iter()
                .any(|a| a.0 == "query_metric" && a.1 == "success")
        );
        assert!(
            audits.iter().any(|a| a.0 == "query_metric"
                && a.1 == "denied"
                && a.2 == "INVALID_TOOL_ARGUMENTS")
        );
        assert!(
            audits
                .iter()
                .any(|a| a.0 == "unknown" && a.1 == "denied" && a.2 == "PROTOCOL_REJECTED")
        );
        server.abort();
    }

    #[tokio::test]
    async fn auth_origin_method_rate_and_audit_failures() {
        let fake = Arc::new(Fake::default());
        let (addr, server) = start(fake.clone()).await;

        // No credential: 401 challenge, audit without token attribution.
        let raw =
            "POST /api/mcp/executive HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}"
                .to_string();
        let (status, text, body) = raw_http(addr, raw).await;
        assert_eq!(status, 401);
        assert!(
            text.to_ascii_lowercase()
                .contains("www-authenticate: bearer realm=\"erpx executive\"")
        );
        assert_eq!(body["error"]["data"]["code"], json!("INVALID_TOKEN"));

        // Cross-origin is rejected before the token is read.
        let body = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
        let raw = format!(
            "POST /api/mcp/executive HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://foreign.invalid\r\nAuthorization: Bearer good\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let (status, _, _) = raw_http(addr, raw).await;
        assert_eq!(status, 403);

        // GET holds no subscription stream.
        let raw = "GET /api/mcp/executive HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer good\r\nConnection: close\r\n\r\n".to_owned();
        let (status, _, body) = raw_http(addr, raw).await;
        assert_eq!(status, 405);
        assert_eq!(body["error"]["data"]["code"], json!("METHOD_NOT_ALLOWED"));

        // Oversized JSON-RPC body.
        let big = " ".repeat(33_000);
        let (status, _, _) =
            raw_http(addr, post(addr, "/api/mcp/executive", "Bearer good", &big)).await;
        assert_eq!(status, 413);

        // Rate budget: 429 with Retry-After, attributed to the token.
        let (status, text, _) = raw_http(
            addr,
            post(
                addr,
                "/api/mcp/executive",
                "Bearer limited",
                r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#,
            ),
        )
        .await;
        assert_eq!(status, 429);
        assert!(text.to_ascii_lowercase().contains("retry-after:"));

        let audits = fake.audits.lock().unwrap().clone();
        assert!(
            audits
                .iter()
                .any(|a| a.2 == "INVALID_TOKEN" && a.3.is_none())
        );
        assert!(
            audits
                .iter()
                .any(|a| a.2 == "ORIGIN_FORBIDDEN" && a.3.is_none())
        );
        assert!(audits.iter().any(|a| a.2 == "METHOD_NOT_ALLOWED"));
        assert!(audits.iter().any(|a| a.2 == "BODY_TOO_LARGE"));
        assert!(
            audits
                .iter()
                .any(|a| a.2 == "RATE_LIMITED" && a.3.as_deref() == Some("token-1"))
        );
        server.abort();
    }

    #[tokio::test]
    async fn recheck_and_audit_failures_fail_closed() {
        let fake = Arc::new(Fake {
            fail_recheck: true,
            ..Fake::default()
        });
        let (addr, server) = start(fake.clone()).await;
        // The pre-execution recheck fails the tool call; the post-dispatch
        // recheck then replaces the response with an HTTP failure (TS parity).
        let (status, _, body) = raw_http(
            addr,
            post(addr, "/api/mcp/executive", "Bearer good", r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"list_metrics","arguments":{}}}"#),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(
            body["error"]["data"]["code"],
            json!("EXECUTIVE_ACCESS_CHANGED")
        );
        server.abort();

        let fake = Arc::new(Fake {
            fail_audit: true,
            ..Fake::default()
        });
        let (addr, server) = start(fake).await;
        let (status, _, body) = raw_http(
            addr,
            post(
                addr,
                "/api/mcp/executive",
                "Bearer good",
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
            ),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(
            body["error"]["data"]["code"],
            json!("EXECUTIVE_UNAVAILABLE")
        );
        server.abort();
    }
}
