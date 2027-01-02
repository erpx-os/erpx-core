//! Owner-local HTTP ingress for native Projects time and cost actuals.
//!
//! The router validates the exact Host/Holding target, Origin,
//! Idempotency-Key, media type, query and body bounds, parses camel-case
//! command input, then forwards only transport facts and normalized owner
//! input. Cost source reads use the same exact target and Origin checks.
//! Account/session, Company scope, purchase admission and the
//! serializable owner unit remain composition responsibilities supplied through
//! the backend trait.
use crate::actuals::domain_project_actuals::{
    CreateCostAllocationCommand, DecideCostAllocationCommand, DecideWorkLogCommand,
    SaveWorkLogCommand,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type ProjectActualsHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct ProjectWorkLogHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub project_id: &'a str,
    pub key: &'a str,
    pub headers: &'a HeaderMap,
    pub input: &'a SaveWorkLogCommand,
}

pub struct ProjectWorkLogDecisionHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub project_id: &'a str,
    pub log_id: &'a str,
    pub key: &'a str,
    pub headers: &'a HeaderMap,
    pub input: &'a DecideWorkLogCommand,
}

pub struct ProjectCostAllocationHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub project_id: &'a str,
    pub key: &'a str,
    pub headers: &'a HeaderMap,
    pub input: &'a CreateCostAllocationCommand,
}

pub struct ProjectCostAllocationDecisionHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub allocation_id: &'a str,
    pub key: &'a str,
    pub headers: &'a HeaderMap,
    pub input: &'a DecideCostAllocationCommand,
}

#[derive(Clone, Debug)]
pub struct ProjectActualsHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl ProjectActualsHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub trait ProjectActualsHttpBackend: Send + Sync {
    fn list_actual_rows<'a>(
        &'a self,
        _host: &'a str,
        _project_id: &'a str,
        _headers: &'a HeaderMap,
        _costs: bool,
    ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PROJECTS_ACTUALS_UNAVAILABLE",
                "The native Projects actuals service is unavailable.",
            ))
        })
    }

    fn list_cost_sources<'a>(
        &'a self,
        host: &'a str,
        project_id: &'a str,
        headers: &'a HeaderMap,
    ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse>;

    fn list_finance_cost_sources<'a>(
        &'a self,
        host: &'a str,
        origin: &'a str,
        query: Option<&'a str>,
        headers: &'a HeaderMap,
    ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse>;

    fn save_work_log<'a>(
        &'a self,
        request: ProjectWorkLogHttpRequest<'a>,
    ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse>;
    fn decide_work_log<'a>(
        &'a self,
        request: ProjectWorkLogDecisionHttpRequest<'a>,
    ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse>;
    fn create_cost<'a>(
        &'a self,
        request: ProjectCostAllocationHttpRequest<'a>,
    ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse>;
    fn decide_cost<'a>(
        &'a self,
        request: ProjectCostAllocationDecisionHttpRequest<'a>,
    ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse>;
}

pub struct ProjectActualsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn ProjectActualsHttpBackend>,
}

struct ProjectActualsHttpState {
    targets: BTreeMap<(String, String), ProjectActualsHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn request_invalid() -> BusinessError {
    BusinessError::invalid(
        "PROJECTS_REQUEST_INVALID",
        "Use one unambiguous Projects command request.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn command_key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(request_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| request_invalid()))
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
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

pub fn project_actuals_router(
    targets: Vec<ProjectActualsHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "PROJECTS_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/projects/{project_id}/work-logs",
            get(list_work_logs).post(save_work_log),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/{project_id}/work-logs/{log_id}/decision",
            post(decide_work_log),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/{project_id}/work-logs/{log_id}/review",
            post(decide_work_log),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/{project_id}/cost-allocations",
            get(list_cost_allocations).post(create_cost),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/{project_id}/cost-sources",
            get(list_cost_sources),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/project-cost-sources/browser-ingress",
            get(list_finance_cost_sources),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/project-cost-allocations",
            post(create_cost_finance),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/project-cost-allocations/{allocation_id}/review",
            post(decide_cost_finance_review),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/{project_id}/cost-allocations/{allocation_id}/decision",
            post(decide_cost),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/projects/cost-allocations/{allocation_id}/decision",
            post(decide_cost_by_id),
        )
        .with_state(Arc::new(ProjectActualsHttpState {
            targets: configured,
        })))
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

fn bounded(value: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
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
    state: &'a ProjectActualsHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a ProjectActualsHttpTarget, BusinessError> {
    let host = unique_header(headers, "host")?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn command_facts<'a>(
    target: &'a ProjectActualsHttpTarget,
    headers: &'a HeaderMap,
    key: Option<&'a str>,
) -> Result<&'a str, BusinessError> {
    let key = key.ok_or_else(command_key_required)?;
    let origin = unique_header(headers, "origin")?.ok_or_else(origin_forbidden)?;
    if origin != target.origin {
        return Err(origin_forbidden());
    }
    let content_type = unique_header(headers, "content-type")?
        .ok_or_else(request_invalid)?
        .split(';')
        .next()
        .unwrap_or_default()
        .trim();
    if content_type != "application/json" {
        return Err(request_invalid());
    }
    Ok(key)
}

async fn body<T: for<'de> serde::Deserialize<'de>>(request: Request) -> Result<T, BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| request_invalid())?;
    serde_json::from_slice(&bytes).map_err(|_| request_invalid())
}

async fn list_work_logs(
    State(state): State<Arc<ProjectActualsHttpState>>,
    Path((slug, project_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    list_actual_rows(&state, &slug, project_id, request, false).await
}

async fn list_cost_allocations(
    State(state): State<Arc<ProjectActualsHttpState>>,
    Path((slug, project_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    list_actual_rows(&state, &slug, project_id, request, true).await
}

async fn list_actual_rows(
    state: &ProjectActualsHttpState,
    slug: &str,
    project_id: String,
    request: Request,
    costs: bool,
) -> Response {
    let (parts, _) = request.into_parts();
    let result = async {
        if parts.uri.query().is_some() {
            return Err(request_invalid());
        }
        let headers = &parts.headers;
        let target = target(state, headers, slug)?;
        if unique_header(headers, "origin")?.is_some_and(|origin| origin != target.origin) {
            return Err(origin_forbidden());
        }
        let project_id = RecordId::new(project_id).map_err(|_| request_invalid())?;
        target
            .backend
            .list_actual_rows(&target.host, project_id.as_str(), headers, costs)
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn list_cost_sources(
    State(state): State<Arc<ProjectActualsHttpState>>,
    Path((slug, project_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    let result = async move {
        if parts.uri.query().is_some() {
            return Err(request_invalid());
        }
        let headers = &parts.headers;
        let target = target(&state, headers, &slug)?;
        if unique_header(headers, "origin")? != Some(target.origin.as_str()) {
            return Err(origin_forbidden());
        }
        let project_id = RecordId::new(project_id).map_err(|_| request_invalid())?;
        target
            .backend
            .list_cost_sources(&target.host, project_id.as_str(), headers)
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn list_finance_cost_sources(
    State(state): State<Arc<ProjectActualsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    let result = async {
        let headers = &parts.headers;
        if unique_header(headers, "x-erpx-api-transport")? != Some("public") {
            return Err(missing());
        }
        let target = target(&state, headers, &slug)?;
        target
            .backend
            .list_finance_cost_sources(&target.host, &target.origin, parts.uri.query(), headers)
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({ "data": reply.data })),
        Err(error) => error_response(error),
    }
}

async fn save_work_log(
    State(state): State<Arc<ProjectActualsHttpState>>,
    Path((slug, project_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(request_invalid());
        }
        let target = target(&state, request.headers(), &slug)?;
        let key = unique_header(request.headers(), "idempotency-key")?;
        let key = command_facts(target, request.headers(), key)?.to_owned();
        let headers = request.headers().clone();
        let project_id = RecordId::new(project_id).map_err(|_| request_invalid())?;
        let input: SaveWorkLogCommand = body(request).await?;
        let input = input.normalize();
        input.validate()?;
        target
            .backend
            .save_work_log(ProjectWorkLogHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                project_id: project_id.as_str(),
                key: &key,
                headers: &headers,
                input: &input,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn decide_work_log(
    State(state): State<Arc<ProjectActualsHttpState>>,
    Path((slug, project_id, log_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(request_invalid());
        }
        let target = target(&state, request.headers(), &slug)?;
        let key = unique_header(request.headers(), "idempotency-key")?;
        let key = command_facts(target, request.headers(), key)?.to_owned();
        let headers = request.headers().clone();
        let project_id = RecordId::new(project_id).map_err(|_| request_invalid())?;
        let log_id = RecordId::new(log_id).map_err(|_| request_invalid())?;
        let input: DecideWorkLogCommand = body(request).await?;
        let input = input.normalize();
        input.validate()?;
        target
            .backend
            .decide_work_log(ProjectWorkLogDecisionHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                project_id: project_id.as_str(),
                log_id: log_id.as_str(),
                key: &key,
                headers: &headers,
                input: &input,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn create_cost(
    State(state): State<Arc<ProjectActualsHttpState>>,
    Path((slug, project_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(request_invalid());
        }
        let target = target(&state, request.headers(), &slug)?;
        let key = unique_header(request.headers(), "idempotency-key")?;
        let key = command_facts(target, request.headers(), key)?.to_owned();
        let headers = request.headers().clone();
        let project_id = RecordId::new(project_id).map_err(|_| request_invalid())?;
        let input: CreateCostAllocationCommand = body(request).await?;
        let input = input.normalize();
        input.validate()?;
        if input.project_id != project_id.as_str() {
            return Err(request_invalid());
        }
        target
            .backend
            .create_cost(ProjectCostAllocationHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                project_id: project_id.as_str(),
                key: &key,
                headers: &headers,
                input: &input,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn decide_cost(
    State(state): State<Arc<ProjectActualsHttpState>>,
    Path((slug, project_id, allocation_id)): Path<(String, String, String)>,
    request: Request,
) -> Response {
    decide_cost_request(state, slug, Some(project_id), allocation_id, request).await
}

async fn decide_cost_by_id(
    State(state): State<Arc<ProjectActualsHttpState>>,
    Path((slug, allocation_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    decide_cost_request(state, slug, None, allocation_id, request).await
}

async fn create_cost_finance(
    State(state): State<Arc<ProjectActualsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(request_invalid());
        }
        let target = target(&state, request.headers(), &slug)?;
        let key = unique_header(request.headers(), "idempotency-key")?;
        let key = command_facts(target, request.headers(), key)?.to_owned();
        let headers = request.headers().clone();
        let input: CreateCostAllocationCommand = body(request).await?;
        let input = input.normalize();
        input.validate()?;
        RecordId::new(input.project_id.clone()).map_err(|_| request_invalid())?;
        target
            .backend
            .create_cost(ProjectCostAllocationHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                project_id: &input.project_id,
                key: &key,
                headers: &headers,
                input: &input,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn decide_cost_finance_review(
    State(state): State<Arc<ProjectActualsHttpState>>,
    Path((slug, allocation_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    decide_cost_request(state, slug, None, allocation_id, request).await
}

async fn decide_cost_request(
    state: Arc<ProjectActualsHttpState>,
    slug: String,
    project_id: Option<String>,
    allocation_id: String,
    request: Request,
) -> Response {
    let result = async move {
        if request.uri().query().is_some() {
            return Err(request_invalid());
        }
        let target = target(&state, request.headers(), &slug)?;
        let key = unique_header(request.headers(), "idempotency-key")?;
        let key = command_facts(target, request.headers(), key)?.to_owned();
        let headers = request.headers().clone();
        if let Some(project_id) = project_id {
            RecordId::new(project_id).map_err(|_| request_invalid())?;
        }
        // Company and project authority come from the allocation in the native unit.
        let allocation_id = RecordId::new(allocation_id).map_err(|_| request_invalid())?;
        let input: DecideCostAllocationCommand = body(request).await?;
        let input = input.normalize();
        input.validate()?;
        target
            .backend
            .decide_cost(ProjectCostAllocationDecisionHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                allocation_id: allocation_id.as_str(),
                key: &key,
                headers: &headers,
                input: &input,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::Mutex;

    const HOST: &str = "acme.example.test";
    const ORIGIN: &str = "https://acme.example.test";
    const KEY: &str = "command-key-1";
    const NOT_FOUND_BODY: &[u8] = br#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
    const REQUEST_INVALID_BODY: &[u8] = br#"{"error":{"code":"PROJECTS_REQUEST_INVALID","message":"Use one unambiguous Projects command request."}}"#;
    const ORIGIN_BODY: &[u8] =
        br#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#;
    const KEY_REQUIRED_BODY: &[u8] =
        br#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Idempotency-Key is required."}}"#;

    #[derive(Default)]
    struct Fake {
        seen: Arc<Mutex<Vec<String>>>,
    }

    fn reply(
        data: serde_json::Value,
    ) -> ProjectActualsHttpFuture<'static, ProjectActualsHttpResponse> {
        Box::pin(async move {
            Ok(ProjectActualsHttpResponse {
                data,
                context: serde_json::json!({"userId": "user-1"}),
            })
        })
    }

    impl ProjectActualsHttpBackend for Fake {
        fn list_actual_rows<'a>(
            &'a self,
            host: &'a str,
            project_id: &'a str,
            _headers: &'a HeaderMap,
            costs: bool,
        ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("list-rows:{host}:{project_id}:{costs}"));
            reply(serde_json::json!([{"id": if costs { "allocation-1" } else { "work-log-1" } }]))
        }

        fn list_cost_sources<'a>(
            &'a self,
            host: &'a str,
            project_id: &'a str,
            _headers: &'a HeaderMap,
        ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("cost-sources:{host}:{project_id}"));
            reply(serde_json::json!([{"source_line_id": "line-1"}]))
        }

        fn list_finance_cost_sources<'a>(
            &'a self,
            host: &'a str,
            origin: &'a str,
            query: Option<&'a str>,
            _headers: &'a HeaderMap,
        ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
            self.seen.lock().unwrap().push(format!(
                "finance-sources:{host}:{origin}:{}",
                query.unwrap_or("<none>")
            ));
            match query {
                None => Box::pin(async {
                    Err(BusinessError::invalid(
                        "PROJECT_ID_REQUIRED",
                        "Select a project for posted cost sources.",
                    ))
                }),
                Some(_) => reply(serde_json::json!([{"debit_minor": "9223372036854775807"}])),
            }
        }

        fn save_work_log<'a>(
            &'a self,
            request: ProjectWorkLogHttpRequest<'a>,
        ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
            self.seen.lock().unwrap().push(format!(
                "save-work-log:{}:{}:{}",
                request.project_id, request.key, request.input.work_date
            ));
            reply(
                serde_json::json!({"id": "project-time-test", "version": 1, "state": "submitted"}),
            )
        }

        fn decide_work_log<'a>(
            &'a self,
            request: ProjectWorkLogDecisionHttpRequest<'a>,
        ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
            self.seen.lock().unwrap().push(format!(
                "decide-work-log:{}:{}:{}",
                request.project_id, request.log_id, request.key
            ));
            reply(serde_json::json!({"id": "work-log-1", "version": 2, "state": "approved"}))
        }

        fn create_cost<'a>(
            &'a self,
            request: ProjectCostAllocationHttpRequest<'a>,
        ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
            self.seen.lock().unwrap().push(format!(
                "create-cost:{}:{}:{}",
                request.project_id, request.key, request.input.amount
            ));
            reply(serde_json::json!({"id": "project-cost-test", "version": 1, "state": "draft"}))
        }

        fn decide_cost<'a>(
            &'a self,
            request: ProjectCostAllocationDecisionHttpRequest<'a>,
        ) -> ProjectActualsHttpFuture<'a, ProjectActualsHttpResponse> {
            self.seen.lock().unwrap().push(format!(
                "decide-cost:{}:{}",
                request.allocation_id, request.key
            ));
            reply(serde_json::json!({"id": "allocation-1", "version": 2, "state": "approved"}))
        }
    }

    fn target(backend: Arc<Fake>) -> ProjectActualsHttpTarget {
        ProjectActualsHttpTarget {
            host: HOST.into(),
            holding_slug: "acme".into(),
            origin: ORIGIN.into(),
            backend,
        }
    }

    fn fake_state() -> (Arc<Mutex<Vec<String>>>, Arc<ProjectActualsHttpState>) {
        let fake = Arc::new(Fake::default());
        let seen = fake.seen.clone();
        let mut targets = BTreeMap::new();
        let registered = target(fake);
        targets.insert(
            (registered.host.clone(), registered.holding_slug.clone()),
            registered,
        );
        (seen, Arc::new(ProjectActualsHttpState { targets }))
    }

    fn get_request(uri: &str, headers: &[(&str, &str)]) -> Request {
        let mut builder = Request::builder().method("GET").uri(uri);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder.body(Body::empty()).unwrap()
    }

    fn post_request(uri: &str, headers: &[(&str, &str)], body: &str) -> Request {
        let mut builder = Request::builder().method("POST").uri(uri);
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    const GOOD_GET: [(&str, &str); 2] = [("host", HOST), ("origin", ORIGIN)];
    const GOOD_POST: [(&str, &str); 4] = [
        ("host", HOST),
        ("origin", ORIGIN),
        ("content-type", "application/json"),
        ("idempotency-key", KEY),
    ];

    async fn call(response: Response) -> (StatusCode, Vec<u8>) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, bytes.to_vec())
    }

    fn assert_bounded_headers(response: &Response) {
        for (name, expected) in [
            (header::CACHE_CONTROL, "private, no-store"),
            (header::REFERRER_POLICY, "no-referrer"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            (header::CONTENT_TYPE, "application/json"),
        ] {
            assert_eq!(
                response.headers().get(name).unwrap().to_str().unwrap(),
                expected
            );
        }
    }

    #[test]
    fn actuals_router_configuration_pins_exact_error() {
        let expected = BusinessError::invalid(
            "PROJECTS_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        );
        let fake = || Arc::new(Fake::default());
        assert_eq!(
            project_actuals_router(vec![target(fake()), target(fake())])
                .err()
                .unwrap(),
            expected
        );
        assert_eq!(
            project_actuals_router(vec![ProjectActualsHttpTarget {
                host: String::new(),
                ..target(fake())
            }])
            .err()
            .unwrap(),
            expected
        );
        assert_eq!(
            project_actuals_router(vec![ProjectActualsHttpTarget {
                holding_slug: String::new(),
                ..target(fake())
            }])
            .err()
            .unwrap(),
            expected
        );
        assert_eq!(
            project_actuals_router(vec![ProjectActualsHttpTarget {
                origin: "http://acme.example.test".into(),
                ..target(fake())
            }])
            .err()
            .unwrap(),
            expected
        );
    }

    #[test]
    fn actuals_router_origin_matrix_pins_exact() {
        assert!(valid_origin("https://acme.example.test"));
        assert!(valid_origin("https://acme.example.test:8443"));
        assert!(!valid_origin("http://acme.example.test"));
        assert!(!valid_origin("https://acme.example.test/path"));
        assert!(!valid_origin("https://acme.example.test?view=all"));
        assert!(!valid_origin("https://acme.example.test#frag"));
        assert!(!valid_origin("https://acme.example.test:0"));
        assert!(!valid_origin("https://acme.example.test:"));
        assert!(!valid_origin("https://acme.example.test:99999"));
        assert!(!valid_origin("https://user@acme.example.test"));
        assert!(!valid_origin("https://"));
        assert!(!valid_origin("HTTPS://acme.example.test"));
    }

    #[tokio::test]
    async fn actuals_router_error_bodies_are_byte_exact() {
        let (status, bytes) = call(error_response(missing())).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(bytes.as_slice(), NOT_FOUND_BODY);

        let (status, bytes) = call(error_response(request_invalid())).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let (status, bytes) = call(error_response(origin_forbidden())).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(bytes.as_slice(), ORIGIN_BODY);

        let (status, bytes) = call(error_response(command_key_required())).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), KEY_REQUIRED_BODY);
    }

    #[test]
    fn actuals_router_every_failure_kind_has_its_retained_status() {
        assert_eq!(
            status(FailureKind::InvalidInput),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            status(FailureKind::Unauthenticated),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(status(FailureKind::Forbidden), StatusCode::FORBIDDEN);
        assert_eq!(status(FailureKind::NotFound), StatusCode::NOT_FOUND);
        assert_eq!(status(FailureKind::Conflict), StatusCode::CONFLICT);
        assert_eq!(
            status(FailureKind::Unavailable),
            StatusCode::SERVICE_UNAVAILABLE
        );
    }

    #[tokio::test]
    async fn actuals_router_success_body_is_byte_exact() {
        let response = bounded(
            ProjectActualsHttpResponse {
                data: serde_json::json!({"id": "project-time-test", "version": 1, "state": "submitted"}),
                context: serde_json::json!({"userId": "user-1"}),
            }
            .value(),
        );
        assert_eq!(response.status(), StatusCode::OK);
        assert_bounded_headers(&response);
        let (status, bytes) = call(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            bytes.as_slice(),
            br#"{"context":{"userId":"user-1"},"data":{"id":"project-time-test","state":"submitted","version":1}}"#
                as &[u8]
        );
    }

    const WORK_LOGS_URI: &str = "/api/v1/holdings/acme/projects/project-1/work-logs";
    const COSTS_URI: &str = "/api/v1/holdings/acme/projects/project-1/cost-allocations";
    const SOURCES_URI: &str = "/api/v1/holdings/acme/projects/project-1/cost-sources";
    const FINANCE_URI: &str = "/api/v1/holdings/acme/finance/project-cost-sources/browser-ingress";

    #[tokio::test]
    async fn actuals_router_list_reads_pin_exact_bodies() {
        let (seen, state) = fake_state();
        let response = list_work_logs(
            State(state.clone()),
            Path(("acme".into(), "project-1".into())),
            get_request(WORK_LOGS_URI, &GOOD_GET),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_bounded_headers(&response);
        let (_, bytes) = call(response).await;
        assert_eq!(
            bytes.as_slice(),
            br#"{"context":{"userId":"user-1"},"data":[{"id":"work-log-1"}]}"# as &[u8]
        );

        let response = list_cost_allocations(
            State(state.clone()),
            Path(("acme".into(), "project-1".into())),
            get_request(COSTS_URI, &[("host", HOST)]),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let (_, bytes) = call(response).await;
        assert_eq!(
            bytes.as_slice(),
            br#"{"context":{"userId":"user-1"},"data":[{"id":"allocation-1"}]}"# as &[u8]
        );

        let response = list_cost_sources(
            State(state.clone()),
            Path(("acme".into(), "project-1".into())),
            get_request(SOURCES_URI, &GOOD_GET),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let (_, bytes) = call(response).await;
        assert_eq!(
            bytes.as_slice(),
            br#"{"context":{"userId":"user-1"},"data":[{"source_line_id":"line-1"}]}"# as &[u8]
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                format!("list-rows:{HOST}:project-1:false"),
                format!("list-rows:{HOST}:project-1:true"),
                format!("cost-sources:{HOST}:project-1"),
            ]
        );
    }

    #[tokio::test]
    async fn actuals_router_list_rejections_pin_exact_bodies() {
        let (seen, state) = fake_state();
        let work_logs = async |uri: &str, headers: &[(&str, &str)]| {
            list_work_logs(
                State(state.clone()),
                Path(("acme".into(), "project-1".into())),
                get_request(uri, headers),
            )
            .await
        };

        let (status, bytes) = call(
            work_logs(
                WORK_LOGS_URI,
                &[("host", "other.example.test"), ("origin", ORIGIN)],
            )
            .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(bytes.as_slice(), NOT_FOUND_BODY);

        let other_slug = list_work_logs(
            State(state.clone()),
            Path(("other".into(), "project-1".into())),
            get_request(
                "/api/v1/holdings/other/projects/project-1/work-logs",
                &GOOD_GET,
            ),
        )
        .await;
        let (status, bytes) = call(other_slug).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(bytes.as_slice(), NOT_FOUND_BODY);

        let (status, bytes) = call(work_logs(WORK_LOGS_URI, &[]).await).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(bytes.as_slice(), NOT_FOUND_BODY);

        let dup_host: [(&str, &str); 3] = [
            ("host", HOST),
            ("host", "other.example.test"),
            ("origin", ORIGIN),
        ];
        let (status, bytes) = call(work_logs(WORK_LOGS_URI, &dup_host).await).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let query_uri = format!("{WORK_LOGS_URI}?view=all");
        let (status, bytes) = call(work_logs(&query_uri, &GOOD_GET).await).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let wrong_origin: [(&str, &str); 2] =
            [("host", HOST), ("origin", "https://other.example.test")];
        let (status, bytes) = call(work_logs(WORK_LOGS_URI, &wrong_origin).await).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(bytes.as_slice(), ORIGIN_BODY);

        let bad_id = list_work_logs(
            State(state.clone()),
            Path(("acme".into(), "bad\u{1}id".into())),
            get_request(WORK_LOGS_URI, &GOOD_GET),
        )
        .await;
        let (status, bytes) = call(bad_id).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let long_id = "a".repeat(201);
        let long = list_cost_sources(
            State(state.clone()),
            Path(("acme".into(), long_id)),
            get_request(SOURCES_URI, &GOOD_GET),
        )
        .await;
        let (status, bytes) = call(long).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        // Cost sources require the exact Origin; absent Origin is forbidden.
        let no_origin = list_cost_sources(
            State(state.clone()),
            Path(("acme".into(), "project-1".into())),
            get_request(SOURCES_URI, &[("host", HOST)]),
        )
        .await;
        let (status, bytes) = call(no_origin).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(bytes.as_slice(), ORIGIN_BODY);

        let wrong_origin_sources = list_cost_sources(
            State(state.clone()),
            Path(("acme".into(), "project-1".into())),
            get_request(SOURCES_URI, &wrong_origin),
        )
        .await;
        let (status, bytes) = call(wrong_origin_sources).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(bytes.as_slice(), ORIGIN_BODY);

        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn actuals_router_finance_alias_pins_data_only_body() {
        let (seen, state) = fake_state();
        let public: [(&str, &str); 2] = [("host", HOST), ("x-erpx-api-transport", "public")];

        let missing_transport = list_finance_cost_sources(
            State(state.clone()),
            Path("acme".into()),
            get_request(FINANCE_URI, &[("host", HOST)]),
        )
        .await;
        let (status, bytes) = call(missing_transport).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(bytes.as_slice(), NOT_FOUND_BODY);

        let private = list_finance_cost_sources(
            State(state.clone()),
            Path("acme".into()),
            get_request(
                FINANCE_URI,
                &[("host", HOST), ("x-erpx-api-transport", "private")],
            ),
        )
        .await;
        let (status, bytes) = call(private).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(bytes.as_slice(), NOT_FOUND_BODY);

        let no_query = list_finance_cost_sources(
            State(state.clone()),
            Path("acme".into()),
            get_request(FINANCE_URI, &public),
        )
        .await;
        let (status, bytes) = call(no_query).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            bytes.as_slice(),
            br#"{"error":{"code":"PROJECT_ID_REQUIRED","message":"Select a project for posted cost sources."}}"#
                as &[u8]
        );

        let finance_query = format!("{FINANCE_URI}?projectId=project-1");
        let response = list_finance_cost_sources(
            State(state.clone()),
            Path("acme".into()),
            get_request(&finance_query, &public),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_bounded_headers(&response);
        let (_, bytes) = call(response).await;
        assert_eq!(
            bytes.as_slice(),
            br#"{"data":[{"debit_minor":"9223372036854775807"}]}"# as &[u8]
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                format!("finance-sources:{HOST}:{ORIGIN}:<none>"),
                format!("finance-sources:{HOST}:{ORIGIN}:projectId=project-1"),
            ]
        );
    }

    const SAVE_BODY: &str = r#"{"workDate":"2026-11-04","minutes":60}"#;
    const DECISION_BODY: &str =
        r#"{"action":"approve","expectedVersion":1,"reason":"Reviewed the entry."}"#;
    const CREATE_BODY: &str =
        r#"{"projectId":"project-1","sourceLineId":"line-1","amount":"12.34"}"#;

    #[tokio::test]
    async fn actuals_router_command_facts_pin_exact_bodies() {
        let (seen, state) = fake_state();
        let save = async |uri: &str, headers: &[(&str, &str)], body: &str| {
            save_work_log(
                State(state.clone()),
                Path(("acme".into(), "project-1".into())),
                post_request(uri, headers, body),
            )
            .await
        };

        let no_key: [(&str, &str); 3] = [
            ("host", HOST),
            ("origin", ORIGIN),
            ("content-type", "application/json"),
        ];
        let (status, bytes) = call(save(WORK_LOGS_URI, &no_key, SAVE_BODY).await).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), KEY_REQUIRED_BODY);

        let no_origin: [(&str, &str); 3] = [
            ("host", HOST),
            ("content-type", "application/json"),
            ("idempotency-key", KEY),
        ];
        let (status, bytes) = call(save(WORK_LOGS_URI, &no_origin, SAVE_BODY).await).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(bytes.as_slice(), ORIGIN_BODY);

        let wrong_origin: [(&str, &str); 4] = [
            ("host", HOST),
            ("origin", "https://other.example.test"),
            ("content-type", "application/json"),
            ("idempotency-key", KEY),
        ];
        let (status, bytes) = call(save(WORK_LOGS_URI, &wrong_origin, SAVE_BODY).await).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(bytes.as_slice(), ORIGIN_BODY);

        let no_type: [(&str, &str); 3] =
            [("host", HOST), ("origin", ORIGIN), ("idempotency-key", KEY)];
        let (status, bytes) = call(save(WORK_LOGS_URI, &no_type, SAVE_BODY).await).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let wrong_type: [(&str, &str); 4] = [
            ("host", HOST),
            ("origin", ORIGIN),
            ("content-type", "text/plain"),
            ("idempotency-key", KEY),
        ];
        let (status, bytes) = call(save(WORK_LOGS_URI, &wrong_type, SAVE_BODY).await).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let dup_key: [(&str, &str); 5] = [
            ("host", HOST),
            ("origin", ORIGIN),
            ("content-type", "application/json"),
            ("idempotency-key", KEY),
            ("idempotency-key", "command-key-2"),
        ];
        let (status, bytes) = call(save(WORK_LOGS_URI, &dup_key, SAVE_BODY).await).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let query_uri = format!("{WORK_LOGS_URI}?view=all");
        let (status, bytes) = call(save(&query_uri, &GOOD_POST, SAVE_BODY).await).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let (status, bytes) = call(save(WORK_LOGS_URI, &GOOD_POST, "not-json").await).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let unknown_field = r#"{"workDate":"2026-11-04","minutes":60,"extra":1}"#;
        let (status, bytes) = call(save(WORK_LOGS_URI, &GOOD_POST, unknown_field).await).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let invalid_minutes = r#"{"workDate":"2026-11-04","minutes":0}"#;
        let (status, bytes) = call(save(WORK_LOGS_URI, &GOOD_POST, invalid_minutes).await).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            bytes.as_slice(),
            br#"{"error":{"code":"PROJECT_WORK_LOG_INVALID","message":"Review the work date, minutes and current version."}}"#
                as &[u8]
        );
        assert!(seen.lock().unwrap().is_empty());

        let charset_type: [(&str, &str); 4] = [
            ("host", HOST),
            ("origin", ORIGIN),
            ("content-type", "application/json; charset=utf-8"),
            ("idempotency-key", KEY),
        ];
        let response = save(WORK_LOGS_URI, &charset_type, SAVE_BODY).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_bounded_headers(&response);
        let (_, bytes) = call(response).await;
        assert_eq!(
            bytes.as_slice(),
            br#"{"context":{"userId":"user-1"},"data":{"id":"project-time-test","state":"submitted","version":1}}"#
                as &[u8]
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [format!("save-work-log:project-1:{KEY}:2026-11-04")]
        );
    }

    #[tokio::test]
    async fn actuals_router_cost_and_decision_paths_pin_exact_bodies() {
        let (seen, state) = fake_state();

        let mismatch = r#"{"projectId":"other-project","sourceLineId":"line-1","amount":"12.34"}"#;
        let rejected = create_cost(
            State(state.clone()),
            Path(("acme".into(), "project-1".into())),
            post_request(COSTS_URI, &GOOD_POST, mismatch),
        )
        .await;
        let (status, bytes) = call(rejected).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let created = create_cost(
            State(state.clone()),
            Path(("acme".into(), "project-1".into())),
            post_request(COSTS_URI, &GOOD_POST, CREATE_BODY),
        )
        .await;
        assert_eq!(created.status(), StatusCode::OK);
        let (_, bytes) = call(created).await;
        assert_eq!(
            bytes.as_slice(),
            br#"{"context":{"userId":"user-1"},"data":{"id":"project-cost-test","state":"draft","version":1}}"#
                as &[u8]
        );

        let decided_work = decide_work_log(
            State(state.clone()),
            Path(("acme".into(), "project-1".into(), "work-log-1".into())),
            post_request(
                "/api/v1/holdings/acme/projects/project-1/work-logs/work-log-1/decision",
                &GOOD_POST,
                DECISION_BODY,
            ),
        )
        .await;
        assert_eq!(decided_work.status(), StatusCode::OK);
        let (_, bytes) = call(decided_work).await;
        assert_eq!(
            bytes.as_slice(),
            br#"{"context":{"userId":"user-1"},"data":{"id":"work-log-1","state":"approved","version":2}}"#
                as &[u8]
        );

        for (response, uri) in [
            (
                decide_cost(
                    State(state.clone()),
                    Path(("acme".into(), "project-1".into(), "allocation-1".into())),
                    post_request(
                        "/api/v1/holdings/acme/projects/project-1/cost-allocations/allocation-1/decision",
                        &GOOD_POST,
                        DECISION_BODY,
                    ),
                )
                .await,
                "project-scoped",
            ),
            (
                decide_cost_by_id(
                    State(state.clone()),
                    Path(("acme".into(), "allocation-1".into())),
                    post_request(
                        "/api/v1/holdings/acme/projects/cost-allocations/allocation-1/decision",
                        &GOOD_POST,
                        DECISION_BODY,
                    ),
                )
                .await,
                "allocation-only",
            ),
        ] {
            assert_eq!(response.status(), StatusCode::OK, "{uri}");
            let (_, bytes) = call(response).await;
            assert_eq!(
                bytes.as_slice(),
                br#"{"context":{"userId":"user-1"},"data":{"id":"allocation-1","state":"approved","version":2}}"#
                    as &[u8],
                "{uri}"
            );
        }
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                format!("create-cost:project-1:{KEY}:12.34"),
                format!("decide-work-log:project-1:work-log-1:{KEY}"),
                format!("decide-cost:allocation-1:{KEY}"),
                format!("decide-cost:allocation-1:{KEY}"),
            ]
        );
    }

    #[tokio::test]
    async fn work_log_review_alias_routes_to_decide_work_log() {
        use erpx_platform_runtime_server::public::http_support::serve;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let fake = Arc::new(Fake::default());
        let seen = fake.seen.clone();
        let router = project_actuals_router(vec![target(fake)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { serve(listener, router).await });
        let path = "/api/v1/holdings/acme/projects/project-1/work-logs/work-log-1/review";
        let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
        let request = format!(
            "POST {path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nContent-Type: application/json\r\nIdempotency-Key: {KEY}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            DECISION_BODY.len(),
            DECISION_BODY,
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).await.unwrap();
        assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
        let (_, body) = reply.split_once("\r\n\r\n").unwrap();
        let response: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(
            response["data"],
            serde_json::json!({"id": "work-log-1", "version": 2, "state": "approved"})
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [format!("decide-work-log:project-1:work-log-1:{KEY}")]
        );
        server.abort();
    }

    #[tokio::test]
    async fn actuals_router_finance_cost_paths_pin_exact_bodies() {
        let (seen, state) = fake_state();
        const FINANCE_COSTS_URI: &str = "/api/v1/holdings/acme/finance/project-cost-allocations";

        let created = create_cost_finance(
            State(state.clone()),
            Path("acme".into()),
            post_request(FINANCE_COSTS_URI, &GOOD_POST, CREATE_BODY),
        )
        .await;
        assert_eq!(created.status(), StatusCode::OK);
        assert_bounded_headers(&created);
        let (_, bytes) = call(created).await;
        assert_eq!(
            bytes.as_slice(),
            br#"{"context":{"userId":"user-1"},"data":{"id":"project-cost-test","state":"draft","version":1}}"#
                as &[u8]
        );

        let no_key: [(&str, &str); 3] = [
            ("host", HOST),
            ("origin", ORIGIN),
            ("content-type", "application/json"),
        ];
        let rejected = create_cost_finance(
            State(state.clone()),
            Path("acme".into()),
            post_request(FINANCE_COSTS_URI, &no_key, CREATE_BODY),
        )
        .await;
        let (status, bytes) = call(rejected).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), KEY_REQUIRED_BODY);

        let bad_body = r#"{"sourceLineId":"line-1","amount":"12.34"}"#;
        let rejected = create_cost_finance(
            State(state.clone()),
            Path("acme".into()),
            post_request(FINANCE_COSTS_URI, &GOOD_POST, bad_body),
        )
        .await;
        let (status, bytes) = call(rejected).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(bytes.as_slice(), REQUEST_INVALID_BODY);

        let wrong_origin: [(&str, &str); 4] = [
            ("host", HOST),
            ("origin", "https://other.example.test"),
            ("content-type", "application/json"),
            ("idempotency-key", KEY),
        ];
        let decided = decide_cost_finance_review(
            State(state.clone()),
            Path(("acme".into(), "allocation-1".into())),
            post_request(
                "/api/v1/holdings/acme/finance/project-cost-allocations/allocation-1/review",
                &GOOD_POST,
                DECISION_BODY,
            ),
        )
        .await;
        assert_eq!(decided.status(), StatusCode::OK);
        let (_, bytes) = call(decided).await;
        assert_eq!(
            bytes.as_slice(),
            br#"{"context":{"userId":"user-1"},"data":{"id":"allocation-1","state":"approved","version":2}}"#
                as &[u8]
        );

        let rejected = decide_cost_finance_review(
            State(state.clone()),
            Path(("acme".into(), "allocation-1".into())),
            post_request(
                "/api/v1/holdings/acme/finance/project-cost-allocations/allocation-1/review",
                &wrong_origin,
                DECISION_BODY,
            ),
        )
        .await;
        let (status, bytes) = call(rejected).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(bytes.as_slice(), ORIGIN_BODY);

        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                format!("create-cost:project-1:{KEY}:12.34"),
                format!("decide-cost:allocation-1:{KEY}"),
            ]
        );
    }

    #[tokio::test]
    async fn finance_cost_alias_routes_to_typed_handlers() {
        use erpx_platform_runtime_server::public::http_support::serve;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};

        let fake = Arc::new(Fake::default());
        let seen = fake.seen.clone();
        let router = project_actuals_router(vec![target(fake)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move { serve(listener, router).await });

        async fn post(address: std::net::SocketAddr, path: &str, body: &str) -> String {
            let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
            let request = format!(
                "POST {path} HTTP/1.1\r\nHost: {HOST}\r\nOrigin: {ORIGIN}\r\nContent-Type: application/json\r\nIdempotency-Key: {KEY}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len(),
            );
            stream.write_all(request.as_bytes()).await.unwrap();
            let mut reply = String::new();
            stream.read_to_string(&mut reply).await.unwrap();
            reply
        }

        let created = post(
            address,
            "/api/v1/holdings/acme/finance/project-cost-allocations",
            CREATE_BODY,
        )
        .await;
        assert!(created.starts_with("HTTP/1.1 200"), "{created}");
        let decided = post(
            address,
            "/api/v1/holdings/acme/finance/project-cost-allocations/allocation-1/review",
            DECISION_BODY,
        )
        .await;
        assert!(decided.starts_with("HTTP/1.1 200"), "{decided}");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                format!("create-cost:project-1:{KEY}:12.34"),
                format!("decide-cost:allocation-1:{KEY}"),
            ]
        );
        server.abort();
    }
}
