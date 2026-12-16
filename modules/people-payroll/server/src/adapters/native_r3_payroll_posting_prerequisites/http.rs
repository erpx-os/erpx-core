//! Owner-local axum ingress for `POST .../payroll/posting-prerequisites/
//! confirmations|charts|accounts|periods|rates`,
//! `POST .../payroll/runs/{id}/final-pay-cancellation` and
//! `POST .../payroll/runs/{id}/issue-payslips` (retained
//! confirmations/cancel answer 200, creates/issue answer 201,
//! `{data}` envelope). Dispatch mirrors the retained catch-all
//! POST order: Origin first, then work context, JSON body,
//! `Idempotency-Key`, DTO validation; writes run in the platform
//! serializable unit of work. No TypeScript fallback.

use super::application::{
    PostingPorts, cancel_final_pay, confirm_posting, create_posting, final_pay_view,
    issue_payslips, prerequisites,
};
use super::domain::{
    AccountInput, ChartInput, ConfirmationInput, FinalPayInput, IssueInput, PeriodInput,
    PostingActor, PostingRequest, RateInput, configuration_invalid, invalid, parse_account,
    parse_chart, parse_confirmation, parse_final_pay, parse_issue, parse_period,
    parse_prerequisite_selection, parse_rate, unavailable, valid_id, valid_slug,
};
use super::postgres::PgPostingStore;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{collections::BTreeMap, sync::Arc};

/// Retained body bound for these small JSON commands.
pub const MAX_BODY: usize = 1_048_576;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_HOLDING: HeaderName = HeaderName::from_static("x-erpx-context-holding");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const CONTEXT_PERMISSIONS: HeaderName = HeaderName::from_static("x-erpx-context-permissions");
const WORKSPACE_BRANCH: HeaderName = HeaderName::from_static("x-erpx-workspace-branch");
const WORKSPACE_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-workspace-department");
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// One exact registered browser origin/Holding pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PostingTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

#[derive(Clone)]
struct Pair {
    target: PostingTarget,
    pool: DatabasePool,
    ports: PostingPorts,
}

struct PostingState {
    targets: BTreeMap<(String, String), Pair>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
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

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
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

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique_header(headers, name)? {
        None => Ok(None),
        Some(value) if valid_id(value) => Ok(Some(value.to_owned())),
        Some(_) => Err(invalid("VALIDATION_FAILED", "Invalid context header.")),
    }
}

fn required_id(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique_header(headers, name)?
        .filter(|value| valid_id(value))
        .map(str::to_owned)
        .ok_or_else(|| invalid("VALIDATION_FAILED", "Missing context header."))
}

fn actor(headers: &HeaderMap) -> Result<PostingActor, BusinessError> {
    let permissions = unique_header(headers, CONTEXT_PERMISSIONS)?
        .map(|raw| {
            raw.split(',')
                .map(|part| part.trim().to_owned())
                .filter(|part| !part.is_empty())
                .collect()
        })
        .unwrap_or_default();
    let role = unique_header(headers, CONTEXT_ROLE)?
        .filter(|value| valid_id(value))
        .unwrap_or_default()
        .to_owned();
    Ok(PostingActor {
        company_id: required_id(headers, CONTEXT_COMPANY)?,
        holding_id: optional_id(headers, CONTEXT_HOLDING)?,
        user_id: required_id(headers, CONTEXT_USER)?,
        assignment_id: required_id(headers, CONTEXT_ASSIGNMENT)?,
        role,
        permissions,
        branch_id: optional_id(headers, WORKSPACE_BRANCH)?,
        department_id: optional_id(headers, WORKSPACE_DEPARTMENT)?,
    })
}

fn configure(
    entries: Vec<(PostingTarget, DatabasePool, PostingPorts)>,
) -> Result<BTreeMap<(String, String), Pair>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, pool, ports) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || target.origin.is_empty()
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    Pair {
                        target,
                        pool,
                        ports,
                    },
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

fn finish(configured: BTreeMap<(String, String), Pair>) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/posting-prerequisites",
            get(prerequisites_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/posting-prerequisites/confirmations",
            post(confirmation_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/posting-prerequisites/charts",
            post(chart_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/posting-prerequisites/accounts",
            post(account_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/posting-prerequisites/periods",
            post(period_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/posting-prerequisites/rates",
            post(rate_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{run_id}/final-pay-cancellation",
            get(final_pay_view_handler).post(final_pay_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{run_id}/issue-payslips",
            post(issue_handler),
        )
        .with_state(Arc::new(PostingState {
            targets: configured,
        }))
}

/// Native router with one owner pool + composition fences per
/// registered Holding target (purchase/module ports fail closed
/// until composition binds them).
pub fn router(
    targets: Vec<(PostingTarget, DatabasePool, PostingPorts)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

/// Port-injection form mirror for composition mounts that build
/// ports per target.
pub fn router_with_ports(
    targets: Vec<(PostingTarget, DatabasePool, PostingPorts)>,
) -> Result<Router, BusinessError> {
    router(targets)
}

fn pair(state: &PostingState, headers: &HeaderMap, slug: &str) -> Result<Pair, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .cloned()
        .ok_or_else(missing)
}

fn check_origin(pair: &Pair, headers: &HeaderMap) -> Result<(), BusinessError> {
    if let Some(origin) = unique_header(headers, ORIGIN_HEADER)? {
        if origin != pair.target.origin {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin for this action.",
            ));
        }
    }
    Ok(())
}

fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let key = unique_header(headers, KEY_HEADER)?
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::InvalidInput,
                "IDEMPOTENCY_KEY_REQUIRED",
                "Idempotency-Key is required.",
            )
        })?;
    Ok(key.to_owned())
}

async fn json_body(request: Request) -> Result<Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), MAX_BODY)
        .await
        .map_err(|_| invalid("VALIDATION_FAILED", "Request body too large."))?;
    serde_json::from_slice(&bytes).map_err(|_| {
        BusinessError::new(
            FailureKind::InvalidInput,
            "INVALID_JSON",
            "Request body must be valid JSON.",
        )
    })
}

fn ok(result: Value, status_code: StatusCode) -> Response {
    (status_code, Json(json!({"data": result}))).into_response()
}

fn map_unit_error(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Clone)]
enum Job {
    Confirmation {
        input: ConfirmationInput,
        key: String,
    },
    Chart {
        input: ChartInput,
        key: String,
    },
    Account {
        input: AccountInput,
        key: String,
    },
    Period {
        input: PeriodInput,
        key: String,
    },
    Rate {
        input: RateInput,
        key: String,
    },
    FinalPay {
        run_id: String,
        input: FinalPayInput,
        key: String,
    },
    Issue {
        run_id: String,
        input: IssueInput,
        key: String,
    },
    Prerequisites {
        pay_group_id: Option<String>,
    },
    FinalPayView {
        run_id: String,
    },
}

fn request_of(job: &Job) -> PostingRequest {
    match job {
        Job::Confirmation { input, .. } => input.request.clone(),
        Job::Chart { input, .. } => PostingRequest::Chart(input.clone()),
        Job::Account { input, .. } => PostingRequest::Account(input.clone()),
        Job::Period { input, .. } => PostingRequest::Period(input.clone()),
        Job::Rate { input, .. } => PostingRequest::Rate(input.clone()),
        Job::FinalPay { .. }
        | Job::Issue { .. }
        | Job::Prerequisites { .. }
        | Job::FinalPayView { .. } => unreachable!("posting request only"),
    }
}

async fn write_unit(pair: &Pair, actor: &PostingActor, job: Job) -> Result<Value, BusinessError> {
    let unit = PgUnitOfWork::new(pair.pool.clone());
    let ports = pair.ports.clone();
    let actor = actor.clone();
    unit.run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
        let ports = ports.clone();
        let actor = actor.clone();
        let job = job.clone();
        Box::pin(async move {
            let mut store = PgPostingStore::new(connection);
            let now = now_ms();
            let outcome = match &job {
                Job::Confirmation { input, key } => {
                    confirm_posting(&mut store, &ports, &actor, input, key)
                        .await
                        .map(|result| serde_json::to_value(result).unwrap_or(Value::Null))
                }
                Job::Chart { .. } | Job::Account { .. } | Job::Period { .. } | Job::Rate { .. } => {
                    let request = request_of(&job);
                    create_posting(&mut store, &ports, &actor, &request, key_of(&job), now).await
                }
                Job::FinalPay { run_id, input, key } => {
                    cancel_final_pay(&mut store, &ports, &actor, run_id, input, key, now)
                        .await
                        .map(|result| serde_json::to_value(result).unwrap_or(Value::Null))
                }
                Job::Issue { run_id, input, key } => {
                    issue_payslips(&mut store, &ports, &actor, run_id, input, key, now)
                        .await
                        .map(|result| serde_json::to_value(result).unwrap_or(Value::Null))
                }
                Job::Prerequisites { pay_group_id } => {
                    prerequisites(&mut store, &ports, &actor, pay_group_id.as_deref())
                        .await
                        .map(|result| serde_json::to_value(result).unwrap_or(Value::Null))
                }
                Job::FinalPayView { run_id } => final_pay_view(&mut store, &ports, &actor, run_id)
                    .await
                    .map(|result| serde_json::to_value(result).unwrap_or(Value::Null)),
            };
            outcome.map_err(PgTransactionError::Business)
        })
    })
    .await
    .map_err(map_unit_error)
}

fn key_of(job: &Job) -> &str {
    match job {
        Job::Confirmation { key, .. }
        | Job::Chart { key, .. }
        | Job::Account { key, .. }
        | Job::Period { key, .. }
        | Job::Rate { key, .. }
        | Job::FinalPay { key, .. }
        | Job::Issue { key, .. } => key,
        Job::Prerequisites { .. } | Job::FinalPayView { .. } => "",
    }
}

fn prelude(
    state: &PostingState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<(Pair, PostingActor), BusinessError> {
    let pair = pair(state, headers, slug)?;
    check_origin(&pair, headers)?;
    let actor = actor(headers)?;
    Ok((pair, actor))
}

async fn confirmation_handler(
    State(state): State<Arc<PostingState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (pair, actor) = prelude(&state, &headers, &slug)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let input = parse_confirmation(&body)?;
        write_unit(&pair, &actor, Job::Confirmation { input, key })
            .await
            .map(|value| (StatusCode::OK, value))
    }
    .await;
    match result {
        Ok((status_code, value)) => ok(value, status_code),
        Err(error) => error_response(error),
    }
}

async fn chart_handler(
    State(state): State<Arc<PostingState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (pair, actor) = prelude(&state, &headers, &slug)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let input = parse_chart(&body)?;
        write_unit(&pair, &actor, Job::Chart { input, key })
            .await
            .map(|value| (StatusCode::CREATED, value))
    }
    .await;
    match result {
        Ok((status_code, value)) => ok(value, status_code),
        Err(error) => error_response(error),
    }
}

async fn account_handler(
    State(state): State<Arc<PostingState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (pair, actor) = prelude(&state, &headers, &slug)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let input = parse_account(&body)?;
        write_unit(&pair, &actor, Job::Account { input, key })
            .await
            .map(|value| (StatusCode::CREATED, value))
    }
    .await;
    match result {
        Ok((status_code, value)) => ok(value, status_code),
        Err(error) => error_response(error),
    }
}

async fn period_handler(
    State(state): State<Arc<PostingState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (pair, actor) = prelude(&state, &headers, &slug)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let input = parse_period(&body)?;
        write_unit(&pair, &actor, Job::Period { input, key })
            .await
            .map(|value| (StatusCode::CREATED, value))
    }
    .await;
    match result {
        Ok((status_code, value)) => ok(value, status_code),
        Err(error) => error_response(error),
    }
}

async fn rate_handler(
    State(state): State<Arc<PostingState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (pair, actor) = prelude(&state, &headers, &slug)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let input = parse_rate(&body)?;
        write_unit(&pair, &actor, Job::Rate { input, key })
            .await
            .map(|value| (StatusCode::CREATED, value))
    }
    .await;
    match result {
        Ok((status_code, value)) => ok(value, status_code),
        Err(error) => error_response(error),
    }
}

async fn final_pay_handler(
    State(state): State<Arc<PostingState>>,
    Path((slug, run_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (pair, actor) = prelude(&state, &headers, &slug)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let input = parse_final_pay(&body)?;
        write_unit(&pair, &actor, Job::FinalPay { run_id, input, key })
            .await
            .map(|value| (StatusCode::OK, value))
    }
    .await;
    match result {
        Ok((status_code, value)) => ok(value, status_code),
        Err(error) => error_response(error),
    }
}

async fn issue_handler(
    State(state): State<Arc<PostingState>>,
    Path((slug, run_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (pair, actor) = prelude(&state, &headers, &slug)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let input = parse_issue(&body)?;
        write_unit(&pair, &actor, Job::Issue { run_id, input, key })
            .await
            .map(|value| (StatusCode::CREATED, value))
    }
    .await;
    match result {
        Ok((status_code, value)) => ok(value, status_code),
        Err(error) => error_response(error),
    }
}

fn get_prelude(
    state: &PostingState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<(Pair, PostingActor), BusinessError> {
    // Retained GET branches carry no Origin gate (the catch-all checks
    // Origin on POST only); target + work context still apply.
    let pair = pair(state, headers, slug)?;
    let actor = actor(headers)?;
    Ok((pair, actor))
}

fn ok_get(value: Value) -> Response {
    let mut response = Json(json!({"data": value})).into_response();
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    response
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'+' => {
                out.push(b' ');
                index += 1;
            }
            b'%' if index + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        out.push(byte);
                        index += 3;
                    }
                    Err(_) => {
                        out.push(bytes[index]);
                        index += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                index += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Retained selector query: duplicate keys are a validation failure,
/// then the strict selection schema applies.
fn selection_from_query(request: &Request) -> Result<Option<String>, BusinessError> {
    let mut object = serde_json::Map::new();
    if let Some(query) = request.uri().query() {
        if !query.is_empty() {
            let mut seen = std::collections::BTreeSet::new();
            for pair in query.split('&') {
                let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
                let key = percent_decode(raw_key);
                if !seen.insert(key.clone()) {
                    return Err(invalid("VALIDATION_FAILED", "Select one Payroll group."));
                }
                object.insert(key, Value::String(percent_decode(raw_value)));
            }
        }
    }
    parse_prerequisite_selection(&Value::Object(object))
}

async fn prerequisites_handler(
    State(state): State<Arc<PostingState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (pair, actor) = get_prelude(&state, &headers, &slug)?;
        let pay_group_id = selection_from_query(&request)?;
        write_unit(&pair, &actor, Job::Prerequisites { pay_group_id }).await
    }
    .await;
    match result {
        Ok(value) => ok_get(value),
        Err(error) => error_response(error),
    }
}

async fn final_pay_view_handler(
    State(state): State<Arc<PostingState>>,
    Path((slug, run_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (pair, actor) = get_prelude(&state, &headers, &slug)?;
        write_unit(&pair, &actor, Job::FinalPayView { run_id }).await
    }
    .await;
    match result {
        Ok(value) => ok_get(value),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{PoolLimits, connect_pool_lazy};
    use std::str::FromStr;

    fn test_router() -> Router {
        let options = sqlx::postgres::PgConnectOptions::from_str(
            "postgres://erpx_test_admin@127.0.0.1:1/unused",
        )
        .unwrap();
        let config =
            erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_options(options)
                .unwrap();
        let pool = connect_pool_lazy(&config, PoolLimits::default()).unwrap();
        router(vec![(
            PostingTarget {
                host: "acme.example".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example".into(),
            },
            pool,
            PostingPorts::default(),
        )])
        .unwrap()
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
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
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        )
    }

    fn post(
        route: &str,
        host: &str,
        origin: &str,
        key: Option<&str>,
        permissions: &str,
        body: &str,
    ) -> String {
        let key_line = key
            .map(|k| format!("idempotency-key: {k}\r\n"))
            .unwrap_or_default();
        format!(
            "POST {route} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\norigin: {origin}\r\n{key_line}x-erpx-context-company: acme-co\r\nx-erpx-context-holding: hold-1\r\nx-erpx-context-user: user-1\r\nx-erpx-context-assignment: assign-1\r\nx-erpx-context-role: payroll\r\nx-erpx-context-permissions: {permissions}\r\ncontent-type: application/json\r\ncontent-length: {}\r\n\r\n{body}",
            body.len()
        )
    }

    async fn serve(router: Router) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    const CHART_ROUTE: &str = "/api/v1/holdings/acme/people/payroll/posting-prerequisites/charts";
    const CHART_BODY: &str = "{\"payGroupId\":\"grp-1\",\"expectedVersion\":0,\"contextKey\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\",\"input\":{\"name\":\"Main chart\",\"baseCurrency\":\"THB\"}}";
    const ISSUE_ROUTE: &str = "/api/v1/holdings/acme/people/payroll/runs/run-1/issue-payslips";
    const ISSUE_BODY: &str = "{\"expectedVersion\":2,\"reason\":\"issue posted payslips now\"}";

    #[tokio::test]
    async fn fence_origin_key_json_and_validation_gates() {
        let (addr, server) = serve(test_router()).await;

        let (status, body) = http(
            addr,
            post(
                CHART_ROUTE,
                "other.example",
                "https://acme.example",
                Some("chart-key-1"),
                "finance.write,finance.read",
                CHART_BODY,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], json!("NOT_FOUND"));

        let (status, body) = http(
            addr,
            post(
                CHART_ROUTE,
                "acme.example",
                "https://evil.example",
                Some("chart-key-1"),
                "finance.write,finance.read",
                CHART_BODY,
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], json!("ORIGIN_FORBIDDEN"));

        let (status, body) = http(
            addr,
            post(
                CHART_ROUTE,
                "acme.example",
                "https://acme.example",
                None,
                "finance.write,finance.read",
                CHART_BODY,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], json!("IDEMPOTENCY_KEY_REQUIRED"));

        let (status, body) = http(
            addr,
            post(
                CHART_ROUTE,
                "acme.example",
                "https://acme.example",
                Some("chart-key-1"),
                "finance.write,finance.read",
                "{broken",
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], json!("INVALID_JSON"));

        let bad = "{\"payGroupId\":\"grp-1\",\"expectedVersion\":1,\"contextKey\":\"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\",\"input\":{\"name\":\"Main chart\",\"baseCurrency\":\"THB\"}}";
        let (status, body) = http(
            addr,
            post(
                CHART_ROUTE,
                "acme.example",
                "https://acme.example",
                Some("chart-key-1"),
                "finance.write,finance.read",
                bad,
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], json!("VALIDATION_FAILED"));

        let (status, body) = http(
            addr,
            post(
                ISSUE_ROUTE,
                "acme.example",
                "https://acme.example",
                Some("issue-key-1"),
                "finance.approve",
                ISSUE_BODY,
            ),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(
            body["error"]["code"],
            json!("PEOPLE_PAYROLL_POSTING_PREREQUISITES_UNAVAILABLE")
        );

        server.abort();
    }

    fn get(route: &str, host: &str, permissions: &str) -> String {
        format!(
            "GET {route} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nx-erpx-context-company: acme-co\r\nx-erpx-context-holding: hold-1\r\nx-erpx-context-user: user-1\r\nx-erpx-context-assignment: assign-1\r\nx-erpx-context-role: payroll\r\nx-erpx-context-permissions: {permissions}\r\n\r\n"
        )
    }

    #[tokio::test]
    async fn get_prerequisites_query_and_final_pay_view_gates() {
        let (addr, server) = serve(test_router()).await;
        let prerequisites =
            "/api/v1/holdings/acme/people/payroll/posting-prerequisites?payGroupId=grp-1";
        let final_pay = "/api/v1/holdings/acme/people/payroll/runs/run-1/final-pay-cancellation";

        // Duplicate selector keys fail before any store work.
        let (status, body) = http(
            addr,
            get(
                "/api/v1/holdings/acme/people/payroll/posting-prerequisites?payGroupId=grp-1&payGroupId=grp-2",
                "acme.example",
                "finance.approve",
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], json!("VALIDATION_FAILED"));

        // Unknown selector keys fail the strict selection schema.
        let (status, body) = http(
            addr,
            get(
                "/api/v1/holdings/acme/people/payroll/posting-prerequisites?other=grp-1",
                "acme.example",
                "finance.approve",
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], json!("VALIDATION_FAILED"));

        // Unknown Holding target is a plain 404 on both GET reads.
        let (status, body) =
            http(addr, get(prerequisites, "other.example", "finance.approve")).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], json!("NOT_FOUND"));
        let (status, body) = http(addr, get(final_pay, "other.example", "payroll.prepare")).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], json!("NOT_FOUND"));

        server.abort();
    }
}
