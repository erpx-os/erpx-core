//! Native axum command ingress for the Workflow wf3a13 command-ledger slice.
//! Typed kind, bounded positional values, one Idempotency-Key and exact
//! registered Holding Host/Origin for browser writes. Company-keyed variant is
//! a private-API route for callers without a browser WorkContext.
use crate::domain::workflow_wave3::{
    WF_NATIVE_LOCK_WORK_SETTLEMENT_SOURCES, WF_NATIVE_LOCK_WORK_TASK_SOURCES,
    WorkflowWave3Statement, supported,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;
const KEY_HEADER: header::HeaderName = header::HeaderName::from_static("idempotency-key");
const MAX_VALUES: usize = 64;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WorkflowWave3CommandBody {
    pub kind: String,
    pub values: Vec<Value>,
    #[serde(default)]
    pub now: i64,
}

pub type WorkflowWave3Future<'a> =
    Pin<Box<dyn Future<Output = Result<WorkflowWave3Statement, BusinessError>> + Send + 'a>>;

pub struct WorkflowWave3Request<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub values: &'a [Value],
    pub now: i64,
    pub key: &'a str,
}

pub type WorkflowWave3ExecutePlanFuture<'a> = Pin<
    Box<dyn Future<Output = Result<Option<Value>, BusinessError>> + Send + 'a>,
>;

pub trait WorkflowWave3Backend: Send + Sync {
    fn statement<'a>(&'a self, request: WorkflowWave3Request<'a>) -> WorkflowWave3Future<'a>;
    fn execute_plan<'a>(
        &'a self,
        _request: WorkflowWave3Request<'a>,
    ) -> WorkflowWave3ExecutePlanFuture<'a> {
        Box::pin(async { Ok(None) })
    }
}

/// Composition-owned executor that runs the owner statement in Rust on the
/// caller's serializable unit. Used by native-write descriptors that execute
/// outside a TypeScript-owned batch.
pub type WorkflowWave3ExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;

pub trait WorkflowWave3ExecuteBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        kind: &'a str,
        values: &'a [serde_json::Value],
        now: i64,
        key: &'a str,
    ) -> WorkflowWave3ExecuteFuture<'a>;
}

#[derive(Clone)]
pub struct WorkflowWave3Target {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn WorkflowWave3Backend>,
}

struct AppState {
    targets: BTreeMap<(String, String), WorkflowWave3Target>,
    holding_targets: BTreeMap<String, Arc<dyn WorkflowWave3Backend>>,
    company_targets: BTreeMap<String, Arc<dyn WorkflowWave3Backend>>,
    execute_targets: BTreeMap<String, Arc<dyn WorkflowWave3ExecuteBackend>>,
    /// A single-target deployment can serve any dynamic Company id: the
    /// backend resolves the real scope from the signed context header, so the
    /// static key is only a routing name. Multiple targets stay fail-closed.
    default_company: Option<Arc<dyn WorkflowWave3Backend>>,
    default_execute: Option<Arc<dyn WorkflowWave3ExecuteBackend>>,
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "WORKFLOW_WAVE3_REQUEST_INVALID",
        "Use one bounded Customer Authority write request.",
    )
}
fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKFLOW_WAVE3_UNAVAILABLE",
        "The native Workflow store is unavailable.",
    )
}
fn configuration_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "WORKFLOW_WAVE3_CONFIG_INVALID",
        "Use exact distinct registered targets.",
    )
}
fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "WORKFLOW_WAVE3_UNAUTHENTICATED",
        "Sign in with a current work context.",
    )
}
fn tenant_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKFLOW_WAVE3_TENANT_MISMATCH",
        "The command belongs to another Company.",
    )
}
fn required_context_header(
    headers: &HeaderMap,
    name: header::HeaderName,
) -> Result<String, BusinessError> {
    let value = unique_header(headers, name)?.ok_or_else(unauthenticated)?;
    if value.is_empty() || value.chars().count() > 200 {
        return Err(unauthenticated());
    }
    Ok(value.to_owned())
}
fn actor_context(headers: &HeaderMap) -> Result<(), BusinessError> {
    required_context_header(
        headers,
        header::HeaderName::from_static("x-erpx-context-user"),
    )?;
    required_context_header(
        headers,
        header::HeaderName::from_static("x-erpx-context-assignment"),
    )?;
    Ok(())
}
fn require_scope_equals(
    headers: &HeaderMap,
    name: header::HeaderName,
    expected: &str,
) -> Result<(), BusinessError> {
    if required_context_header(headers, name)? == expected {
        Ok(())
    } else {
        Err(tenant_mismatch())
    }
}
fn unique_header(
    headers: &HeaderMap,
    name: header::HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}
fn valid_origin(value: &str) -> bool {
    value.starts_with("https://")
        && value.chars().count() <= 512
        && !value
            .bytes()
            .any(|byte| matches!(byte, b' ' | b'<' | b'>' | b'\r' | b'\n'))
}
fn decode(bytes: &[u8]) -> Result<WorkflowWave3CommandBody, BusinessError> {
    let body: WorkflowWave3CommandBody = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    // Zero-bind held kinds plan with an empty value list; every other kind
    // still requires at least one bind at the wire boundary.
    let held = matches!(
        body.kind.as_str(),
        WF_NATIVE_LOCK_WORK_SETTLEMENT_SOURCES | WF_NATIVE_LOCK_WORK_TASK_SOURCES
    );
    if !supported(&body.kind) || body.values.len() > MAX_VALUES || (body.values.is_empty() && !held)
    {
        return Err(invalid());
    }
    Ok(body)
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
fn success_value(value: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(serde_json::json!({"data": value}))).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, header::HeaderValue::from_static(value));
    }
    response
}

fn browser_target<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a WorkflowWave3Target, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?
        .split(':')
        .next()
        .unwrap_or_default()
        .to_owned();
    let target = state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(missing)?;
    match unique_header(headers, header::ORIGIN)? {
        Some(origin) if origin == target.origin => Ok(()),
        _ => Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the registered application origin.",
        )),
    }
    .map(|()| target)
}

async fn execute_write(
    State(state): State<Arc<AppState>>,
    Path(holding_id): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let backend = state
            .execute_targets
            .get(&holding_id)
            .or(state.default_execute.as_ref())
            .ok_or_else(missing)?;
        actor_context(&headers)?;
        require_scope_equals(
            &headers,
            header::HeaderName::from_static("x-erpx-context-holding"),
            &holding_id,
        )?;
        let key = unique_header(&headers, KEY_HEADER.clone())?
            .filter(|value| !value.is_empty() && value.chars().count() <= 200)
            .ok_or_else(invalid)?;
        let command = decode(
            &to_bytes(request.into_body(), BODY_LIMIT)
                .await
                .map_err(|_| invalid())?,
        )?;
        backend
            .execute(&command.kind, &command.values, command.now, key)
            .await
    }
    .await;
    match result {
        Ok(value) => success_value(value),
        Err(error) => error_response(error),
    }
}

async fn browser_write(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = browser_target(&state, &headers, &slug)?;
        actor_context(&headers)?;
        require_scope_equals(
            &headers,
            header::HeaderName::from_static("x-erpx-context-holding"),
            &target.holding_slug,
        )?;
        let key = unique_header(&headers, KEY_HEADER.clone())?
            .filter(|value| !value.is_empty() && value.chars().count() <= 200)
            .ok_or_else(invalid)?;
        let command = decode(
            &to_bytes(request.into_body(), BODY_LIMIT)
                .await
                .map_err(|_| invalid())?,
        )?;
        let request = WorkflowWave3Request {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: &headers,
            kind: &command.kind,
            values: &command.values,
            now: command.now,
            key,
        };
        let value = target
            .backend
            .execute_plan(request)
            .await?
            .ok_or_else(unavailable)?;
        Ok(value)
    }
    .await;
    match result {
        Ok(value) => success_value(value),
        Err(error) => error_response(error),
    }
}

async fn holding_write(
    State(state): State<Arc<AppState>>,
    Path(holding_id): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let backend = state.holding_targets.get(&holding_id).ok_or_else(missing)?;
        actor_context(&headers)?;
        require_scope_equals(
            &headers,
            header::HeaderName::from_static("x-erpx-context-holding"),
            &holding_id,
        )?;
        let key = unique_header(&headers, KEY_HEADER.clone())?
            .filter(|value| !value.is_empty() && value.chars().count() <= 200)
            .ok_or_else(invalid)?;
        let command = decode(
            &to_bytes(request.into_body(), BODY_LIMIT)
                .await
                .map_err(|_| invalid())?,
        )?;
        let request = WorkflowWave3Request {
            host: "",
            holding_slug: &holding_id,
            headers: &headers,
            kind: &command.kind,
            values: &command.values,
            now: command.now,
            key,
        };
        let value = backend
            .execute_plan(request)
            .await?
            .ok_or_else(unavailable)?;
        Ok(value)
    }
    .await;
    match result {
        Ok(value) => success_value(value),
        Err(error) => error_response(error),
    }
}

async fn company_write(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let backend = state
            .company_targets
            .get(&company_id)
            .or(state.default_company.as_ref())
            .ok_or_else(missing)?;
        actor_context(&headers)?;
        require_scope_equals(
            &headers,
            header::HeaderName::from_static("x-erpx-context-company"),
            &company_id,
        )?;
        let key = unique_header(&headers, KEY_HEADER.clone())?
            .filter(|value| !value.is_empty() && value.chars().count() <= 200)
            .ok_or_else(invalid)?;
        let command = decode(
            &to_bytes(request.into_body(), BODY_LIMIT)
                .await
                .map_err(|_| invalid())?,
        )?;
        let request = WorkflowWave3Request {
            host: "",
            holding_slug: "",
            headers: &headers,
            kind: &command.kind,
            values: &command.values,
            now: command.now,
            key,
        };
        let value = backend
            .execute_plan(request)
            .await?
            .ok_or_else(unavailable)?;
        Ok(value)
    }
    .await;
    match result {
        Ok(value) => success_value(value),
        Err(error) => error_response(error),
    }
}

pub fn workflow_wave3_browser_router(
    targets: Vec<WorkflowWave3Target>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        let host = target.host.split(':').next().unwrap_or_default().to_owned();
        if host.is_empty()
            || target.holding_slug.is_empty()
            || !valid_origin(&target.origin)
            || configured
                .insert((host, target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/workflow/wave3-command",
            post(browser_write),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
            holding_targets: BTreeMap::new(),
            company_targets: BTreeMap::new(),
            execute_targets: BTreeMap::new(),
            default_company: None,
            default_execute: None,
        })))
}

pub fn workflow_wave3_company_router(
    pairs: Vec<(String, Arc<dyn WorkflowWave3Backend>)>,
) -> Result<Router, BusinessError> {
    let mut company_targets = BTreeMap::new();
    for (company, backend) in pairs {
        if company.is_empty() || company_targets.insert(company, backend).is_some() {
            return Err(configuration_invalid());
        }
    }
    let default_company = if company_targets.len() == 1 {
        company_targets.values().next().cloned()
    } else {
        None
    };
    workflow_wave3_company_router_with_state(company_targets, default_company)
}

/// Company-keyed router with an explicit default backend for unregistered
/// companies (Test-profile fixture companies; the backend resolves the
/// real scope from the signed context header).
pub fn workflow_wave3_company_router_with_default(
    pairs: Vec<(String, Arc<dyn WorkflowWave3Backend>)>,
    default_company: Option<Arc<dyn WorkflowWave3Backend>>,
) -> Result<Router, BusinessError> {
    let mut company_targets = BTreeMap::new();
    for (company, backend) in pairs {
        if company.is_empty() || company_targets.insert(company, backend).is_some() {
            return Err(configuration_invalid());
        }
    }
    workflow_wave3_company_router_with_state(company_targets, default_company)
}

fn workflow_wave3_company_router_with_state(
    company_targets: BTreeMap<String, Arc<dyn WorkflowWave3Backend>>,
    default_company: Option<Arc<dyn WorkflowWave3Backend>>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/companies/{company_id}/workflow/wave3-command",
            post(company_write),
        )
        .with_state(Arc::new(AppState {
            targets: BTreeMap::new(),
            holding_targets: BTreeMap::new(),
            company_targets,
            execute_targets: BTreeMap::new(),
            default_company,
            default_execute: None,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::Body;

    const UNAVAILABLE_BODY: &str =
        r#"{"error":{"code":"WORKFLOW_WAVE3_UNAVAILABLE","message":"The native Workflow store is unavailable."}}"#;
    const INVALID_BODY: &str = r#"{"error":{"code":"WORKFLOW_WAVE3_REQUEST_INVALID","message":"Use one bounded Customer Authority write request."}}"#;
    const NOT_FOUND_BODY: &str = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const ORIGIN_BODY: &str = r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the registered application origin."}}"#;
    const UNAUTHENTICATED_BODY: &str = r#"{"error":{"code":"WORKFLOW_WAVE3_UNAUTHENTICATED","message":"Sign in with a current work context."}}"#;
    const TENANT_MISMATCH_BODY: &str = r#"{"error":{"code":"WORKFLOW_WAVE3_TENANT_MISMATCH","message":"The command belongs to another Company."}}"#;
    const COMMAND: &str = r#"{"kind":"wf_command_receipt","values":[1],"now":1}"#;

    #[test]
    fn configuration_rejects_invalid_targets() {
        let backend: Arc<dyn WorkflowWave3Backend> = Arc::new(FakeBackend);
        let target = WorkflowWave3Target {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        };
        assert!(workflow_wave3_browser_router(vec![target.clone()]).is_ok());
        let mut bad = target.clone();
        bad.origin = "http://acme.example.test".into();
        assert!(workflow_wave3_browser_router(vec![bad]).is_err());
        assert!(workflow_wave3_browser_router(vec![target.clone(), target]).is_err());
        assert!(
            workflow_wave3_company_router(vec![(
                "company-1".into(),
                Arc::new(FakeBackend) as Arc<dyn WorkflowWave3Backend>,
            )])
            .is_ok()
        );
    }

    #[test]
    fn decode_admits_empty_values_only_for_zero_bind_held_kinds() {
        for kind in [
            WF_NATIVE_LOCK_WORK_SETTLEMENT_SOURCES,
            WF_NATIVE_LOCK_WORK_TASK_SOURCES,
        ] {
            let body = format!(r#"{{"kind":"{kind}","values":[],"now":1}}"#);
            assert!(decode(body.as_bytes()).is_ok(), "{kind}");
        }
        assert!(decode(br#"{"kind":"wf_command_receipt","values":[],"now":1}"#).is_err());
        assert!(decode(br#"{"kind":"not_a_kind","values":[],"now":1}"#).is_err());
    }

    struct ExecutingBackend {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
        statements: Arc<std::sync::Mutex<usize>>,
        fail: Arc<std::sync::Mutex<Option<BusinessError>>>,
    }
    impl ExecutingBackend {
        fn new() -> Self {
            Self {
                seen: Arc::new(std::sync::Mutex::new(Vec::new())),
                statements: Arc::new(std::sync::Mutex::new(0)),
                fail: Arc::new(std::sync::Mutex::new(None)),
            }
        }
    }
    impl WorkflowWave3Backend for ExecutingBackend {
        fn statement<'a>(
            &'a self,
            _request: WorkflowWave3Request<'a>,
        ) -> WorkflowWave3Future<'a> {
            *self.statements.lock().unwrap() += 1;
            Box::pin(async move {
                Ok(WorkflowWave3Statement {
                    sql: "UPDATE customer_access_bindings SET version=version+1".to_owned(),
                    values: vec![serde_json::json!(1)],
                })
            })
        }
        fn execute_plan<'a>(
            &'a self,
            request: WorkflowWave3Request<'a>,
        ) -> WorkflowWave3ExecutePlanFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.kind,
                    serde_json::to_string(request.values).unwrap(),
                    request.now,
                    request.key
                ));
                if let Some(error) = self.fail.lock().unwrap().clone() {
                    return Err(error);
                }
                Ok(Some(serde_json::json!({
                    "rows": [{"id": "record-1", "version": 2}],
                    "kind": request.kind,
                })))
            })
        }
    }

    fn executing_browser_state(backend: Arc<ExecutingBackend>) -> Arc<AppState> {
        Arc::new(AppState {
            targets: BTreeMap::from([(
                ("acme.example.test".to_owned(), "acme".to_owned()),
                WorkflowWave3Target {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    origin: "https://acme.example.test".into(),
                    backend: backend.clone() as Arc<dyn WorkflowWave3Backend>,
                },
            )]),
            holding_targets: BTreeMap::new(),
            company_targets: BTreeMap::new(),
            execute_targets: BTreeMap::new(),
            default_company: None,
            default_execute: None,
        })
    }

    struct FakeBackend;
    impl WorkflowWave3Backend for FakeBackend {
        fn statement<'a>(&'a self, request: WorkflowWave3Request<'a>) -> WorkflowWave3Future<'a> {
            assert_eq!(request.kind, "wf_command_receipt");
            assert_eq!(request.key, "workflow-key-0001");
            Box::pin(async {
                Ok(WorkflowWave3Statement {
                    sql: "UPDATE customer_access_bindings SET version=version+1".to_owned(),
                    values: vec![serde_json::json!(1)],
                })
            })
        }
    }

    fn request(origin: Option<&str>, key: Option<&str>, body: &str) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("content-type", "application/json")
            .header("x-erpx-context-user", "user-1")
            .header("x-erpx-context-assignment", "assignment-1")
            .header("x-erpx-context-company", "company-1")
            .header("x-erpx-context-holding", "holding-1");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    async fn body_text(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), BODY_LIMIT).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn browser_state() -> Arc<AppState> {
        Arc::new(AppState {
            targets: BTreeMap::from([(
                ("acme.example.test".to_owned(), "acme".to_owned()),
                WorkflowWave3Target {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    origin: "https://acme.example.test".into(),
                    backend: Arc::new(FakeBackend),
                },
            )]),
            holding_targets: BTreeMap::new(),
            company_targets: BTreeMap::new(),
            execute_targets: BTreeMap::new(),
            default_company: None,
            default_execute: None,
        })
    }

    fn company_state() -> Arc<AppState> {
        Arc::new(AppState {
            targets: BTreeMap::new(),
            holding_targets: BTreeMap::new(),
            company_targets: BTreeMap::from([(
                "company-1".to_owned(),
                Arc::new(FakeBackend) as Arc<dyn WorkflowWave3Backend>,
            )]),
            execute_targets: BTreeMap::new(),
            default_company: None,
            default_execute: None,
        })
    }

    #[tokio::test]
    async fn browser_write_plan_only_backend_fails_closed() {
        let response = browser_write(
            State(browser_state()),
            Path("acme".into()),
            browser_request(
                Some("https://acme.example.test"),
                Some("workflow-key-0001"),
                COMMAND,
            ),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::SERVICE_UNAVAILABLE, UNAVAILABLE_BODY.to_owned())
        );
    }

    #[tokio::test]
    async fn browser_write_error_branches_pin_exact_bodies() {
        let state = browser_state();
        let response = browser_write(
            State(state.clone()),
            Path("acme".into()),
            browser_request(
                Some("https://evil.test"),
                Some("workflow-key-0001"),
                COMMAND,
            ),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::FORBIDDEN, ORIGIN_BODY.to_owned())
        );
        let response = browser_write(
            State(state.clone()),
            Path("acme".into()),
            browser_request(Some("https://acme.example.test"), None, COMMAND),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::UNPROCESSABLE_ENTITY, INVALID_BODY.to_owned())
        );
        let response = browser_write(
            State(state.clone()),
            Path("unknown".into()),
            browser_request(
                Some("https://acme.example.test"),
                Some("workflow-key-0001"),
                COMMAND,
            ),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::NOT_FOUND, NOT_FOUND_BODY.to_owned())
        );
        let response = browser_write(
            State(state),
            Path("acme".into()),
            browser_request(
                Some("https://acme.example.test"),
                Some("workflow-key-0001"),
                r#"{"kind":"not_a_kind","values":[1]}"#,
            ),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::UNPROCESSABLE_ENTITY, INVALID_BODY.to_owned())
        );
    }

    #[tokio::test]
    async fn company_write_plan_only_backend_fails_closed_and_error_branches_pin_exact_bodies() {
        let state = company_state();
        let response = company_write(
            State(state.clone()),
            Path("company-1".into()),
            request(None, Some("workflow-key-0001"), COMMAND),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::SERVICE_UNAVAILABLE, UNAVAILABLE_BODY.to_owned())
        );
        let response = company_write(
            State(state.clone()),
            Path("unknown-company".into()),
            request(None, Some("workflow-key-0001"), COMMAND),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::NOT_FOUND, NOT_FOUND_BODY.to_owned())
        );
        let response = company_write(
            State(state),
            Path("company-1".into()),
            request(
                None,
                Some("workflow-key-0001"),
                r#"{"kind":"not_a_kind","values":[]}"#,
            ),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::UNPROCESSABLE_ENTITY, INVALID_BODY.to_owned())
        );
    }

    #[tokio::test]
    async fn holding_write_plan_only_backend_fails_closed() {
        let state = Arc::new(AppState {
            targets: BTreeMap::new(),
            holding_targets: BTreeMap::from([(
                "holding-1".to_owned(),
                Arc::new(FakeBackend) as Arc<dyn WorkflowWave3Backend>,
            )]),
            company_targets: BTreeMap::new(),
            execute_targets: BTreeMap::new(),
            default_company: None,
            default_execute: None,
        });
        let response = holding_write(
            State(state),
            Path("holding-1".into()),
            request(None, Some("workflow-key-0001"), COMMAND),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::SERVICE_UNAVAILABLE, UNAVAILABLE_BODY.to_owned())
        );
    }

    #[test]
    fn valid_origin_counts_unicode_scalars() {
        let at_limit = format!("https://{}", "é".repeat(504));
        assert_eq!(at_limit.chars().count(), 512);
        assert!(valid_origin(&at_limit));
        let over_limit = format!("https://{}", "é".repeat(505));
        assert!(!valid_origin(&over_limit));
    }

    #[tokio::test]
    async fn browser_write_executes_with_full_payload_before_planning() {
        let backend = Arc::new(ExecutingBackend::new());
        let state = executing_browser_state(backend.clone());
        let response = browser_write(
            State(state.clone()),
            Path("acme".into()),
            browser_request(
                Some("https://acme.example.test"),
                Some("workflow-key-0001"),
                COMMAND,
            ),
        )
        .await;
        let (status, body) = body_text(response).await;
        assert_eq!(status, StatusCode::OK);
        let value: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(value["data"]["rows"][0]["id"], "record-1");
        assert_eq!(value["data"]["rows"][0]["version"], 2);
        assert_eq!(value["data"]["kind"], "wf_command_receipt");
        assert_eq!(
            backend.seen.lock().unwrap().as_slice(),
            ["acme.example.test|acme|wf_command_receipt|[1]|1|workflow-key-0001"]
        );
        assert_eq!(*backend.statements.lock().unwrap(), 0);
        let response = browser_write(
            State(state.clone()),
            Path("unknown".into()),
            browser_request(
                Some("https://acme.example.test"),
                Some("workflow-key-0001"),
                COMMAND,
            ),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::NOT_FOUND, NOT_FOUND_BODY.to_owned())
        );
        let response = browser_write(
            State(state.clone()),
            Path("acme".into()),
            browser_request(Some("https://evil.test"), Some("workflow-key-0001"), COMMAND),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::FORBIDDEN, ORIGIN_BODY.to_owned())
        );
        let response = browser_write(
            State(state),
            Path("acme".into()),
            browser_request(
                Some("https://acme.example.test"),
                Some("workflow-key-0001"),
                r#"{"kind":"not_a_kind","values":[1]}"#,
            ),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::UNPROCESSABLE_ENTITY, INVALID_BODY.to_owned())
        );
        assert_eq!(backend.seen.lock().unwrap().len(), 1);
        assert_eq!(*backend.statements.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn company_and_holding_writes_execute_with_full_payload() {
        let backend = Arc::new(ExecutingBackend::new());
        let company = Arc::new(AppState {
            targets: BTreeMap::new(),
            holding_targets: BTreeMap::new(),
            company_targets: BTreeMap::from([(
                "company-1".to_owned(),
                backend.clone() as Arc<dyn WorkflowWave3Backend>,
            )]),
            execute_targets: BTreeMap::new(),
            default_company: None,
            default_execute: None,
        });
        let response = company_write(
            State(company),
            Path("company-1".into()),
            request(None, Some("workflow-key-0001"), COMMAND),
        )
        .await;
        let (status, body) = body_text(response).await;
        assert_eq!(status, StatusCode::OK);
        let value: Value = serde_json::from_str(&body).unwrap();
        assert_eq!(value["data"]["rows"][0]["id"], "record-1");
        let holding = Arc::new(AppState {
            targets: BTreeMap::new(),
            holding_targets: BTreeMap::from([(
                "holding-1".to_owned(),
                backend.clone() as Arc<dyn WorkflowWave3Backend>,
            )]),
            company_targets: BTreeMap::new(),
            execute_targets: BTreeMap::new(),
            default_company: None,
            default_execute: None,
        });
        let response = holding_write(
            State(holding.clone()),
            Path("holding-1".into()),
            request(None, Some("workflow-key-0001"), COMMAND),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let missing = holding_write(
            State(holding),
            Path("unknown-holding".into()),
            request(None, Some("workflow-key-0001"), COMMAND),
        )
        .await;
        assert_eq!(
            body_text(missing).await,
            (StatusCode::NOT_FOUND, NOT_FOUND_BODY.to_owned())
        );
        assert_eq!(
            backend.seen.lock().unwrap().as_slice(),
            [
                "||wf_command_receipt|[1]|1|workflow-key-0001",
                "|holding-1|wf_command_receipt|[1]|1|workflow-key-0001"
            ]
        );
        assert_eq!(*backend.statements.lock().unwrap(), 0);
    }

    fn browser_request(origin: Option<&str>, key: Option<&str>, body: &str) -> Request {
        let mut browser = request(origin, key, body);
        browser.headers_mut().insert(
            "x-erpx-context-holding",
            header::HeaderValue::from_static("acme"),
        );
        browser
    }

    fn bare_request(origin: Option<&str>, key: Option<&str>, body: &str) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("content-type", "application/json");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    #[tokio::test]
    async fn browser_and_company_writes_require_actor_context() {
        let backend = Arc::new(ExecutingBackend::new());
        let state = executing_browser_state(backend.clone());
        let response = browser_write(
            State(state),
            Path("acme".into()),
            bare_request(
                Some("https://acme.example.test"),
                Some("workflow-key-0001"),
                COMMAND,
            ),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::UNAUTHORIZED, UNAUTHENTICATED_BODY.to_owned())
        );
        assert!(backend.seen.lock().unwrap().is_empty());
        let company = Arc::new(AppState {
            targets: BTreeMap::new(),
            holding_targets: BTreeMap::new(),
            company_targets: BTreeMap::from([(
                "company-1".to_owned(),
                backend.clone() as Arc<dyn WorkflowWave3Backend>,
            )]),
            execute_targets: BTreeMap::new(),
            default_company: None,
            default_execute: None,
        });
        let mut mismatched = bare_request(None, Some("workflow-key-0001"), COMMAND);
        mismatched.headers_mut().insert(
            "x-erpx-context-user",
            header::HeaderValue::from_static("user-1"),
        );
        mismatched.headers_mut().insert(
            "x-erpx-context-assignment",
            header::HeaderValue::from_static("assignment-1"),
        );
        mismatched.headers_mut().insert(
            "x-erpx-context-company",
            header::HeaderValue::from_static("company-2"),
        );
        let response = company_write(State(company), Path("company-1".into()), mismatched).await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::FORBIDDEN, TENANT_MISMATCH_BODY.to_owned())
        );
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    struct ExecuteFake {
        seen: Arc<std::sync::Mutex<usize>>,
    }

    impl WorkflowWave3ExecuteBackend for ExecuteFake {
        fn execute<'a>(
            &'a self,
            _kind: &'a str,
            _values: &[Value],
            _now: i64,
            _key: &'a str,
        ) -> WorkflowWave3ExecuteFuture<'a> {
            *self.seen.lock().unwrap() += 1;
            Box::pin(async move { Ok(serde_json::json!({"ok": true})) })
        }
    }

    #[tokio::test]
    async fn execute_write_requires_actor_context_and_holding_scope() {
        let seen = Arc::new(std::sync::Mutex::new(0usize));
        let state = Arc::new(AppState {
            targets: BTreeMap::new(),
            holding_targets: BTreeMap::new(),
            company_targets: BTreeMap::new(),
            execute_targets: BTreeMap::from([(
                "holding-1".to_owned(),
                Arc::new(ExecuteFake { seen: seen.clone() }) as Arc<dyn WorkflowWave3ExecuteBackend>,
            )]),
            default_company: None,
            default_execute: None,
        });
        let response = execute_write(
            State(state.clone()),
            Path("holding-1".into()),
            bare_request(None, Some("workflow-key-0001"), COMMAND),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (StatusCode::UNAUTHORIZED, UNAUTHENTICATED_BODY.to_owned())
        );
        assert_eq!(*seen.lock().unwrap(), 0);
        let response = execute_write(
            State(state),
            Path("holding-1".into()),
            request(None, Some("workflow-key-0001"), COMMAND),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(*seen.lock().unwrap(), 1);
    }

    #[tokio::test]
    async fn execute_plan_failure_maps_without_planning_fallback() {
        let backend = Arc::new(ExecutingBackend::new());
        *backend.fail.lock().unwrap() = Some(BusinessError::new(
            FailureKind::Conflict,
            "WORKFLOW_WAVE3_CONFLICT",
            "Conflicting Workflow write.",
        ));
        let state = executing_browser_state(backend.clone());
        let response = browser_write(
            State(state),
            Path("acme".into()),
            browser_request(
                Some("https://acme.example.test"),
                Some("workflow-key-0001"),
                COMMAND,
            ),
        )
        .await;
        assert_eq!(
            body_text(response).await,
            (
                StatusCode::CONFLICT,
                r#"{"error":{"code":"WORKFLOW_WAVE3_CONFLICT","message":"Conflicting Workflow write."}}"#
                    .to_owned()
            )
        );
        assert_eq!(*backend.statements.lock().unwrap(), 0);
    }
}

/// Holding-keyed private-API system router for workers without a Company id.
pub fn workflow_wave3_holding_router(
    pairs: Vec<(String, Arc<dyn WorkflowWave3Backend>)>,
) -> Result<Router, BusinessError> {
    let mut holding_targets = BTreeMap::new();
    for (holding, backend) in pairs {
        if holding.is_empty() || holding_targets.insert(holding, backend).is_some() {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_id}/workflow/wave3-command-by-holding",
            post(holding_write),
        )
        .with_state(Arc::new(AppState {
            targets: BTreeMap::new(),
            holding_targets,
            company_targets: BTreeMap::new(),
            execute_targets: BTreeMap::new(),
            default_company: None,
            default_execute: None,
        })))
}

/// Holding-keyed private-API router that EXECUTES owner writes in Rust.
pub fn workflow_wave3_execute_router(
    pairs: Vec<(String, Arc<dyn WorkflowWave3ExecuteBackend>)>,
) -> Result<Router, BusinessError> {
    let mut execute_targets = BTreeMap::new();
    for (holding, backend) in pairs {
        if holding.is_empty() || execute_targets.insert(holding, backend).is_some() {
            return Err(configuration_invalid());
        }
    }
    let default_execute = if execute_targets.len() == 1 {
        execute_targets.values().next().cloned()
    } else {
        None
    };
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_id}/workflow/wave3-execute",
            post(execute_write),
        )
        .with_state(Arc::new(AppState {
            targets: BTreeMap::new(),
            holding_targets: BTreeMap::new(),
            company_targets: BTreeMap::new(),
            execute_targets,
            default_company: None,
            default_execute,
        })))
}
