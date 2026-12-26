//! Owner-local axum ingress for the seven payroll-run writes. Dispatch
//! mirrors the retained catch-all POST order: Origin first, then work
//! context, JSON body, `Idempotency-Key`, DTO validation; writes run in
//! the platform serializable unit of work, accounting-preview in a

use super::application::{
    accounting_preview, create_adjustment, decide_correction, edit_adjustment, export_review,
    request_correction, submit_review, RunWritePorts,
};
use super::domain::{
    AdjustmentCreateInput, AdjustmentEditInput, CorrectionDecisionInput, CorrectionRequestInput,
    PostInput, RunWritesActor, RunWritesTarget, SubmitReviewInput, configuration_invalid, invalid,
    origin_forbidden, unavailable, valid_id, valid_slug,
};
use super::postgres::PgRunWriteStore;
use crate::adapters::native_r3_payroll_deferred::PgPayrollDeferredRead;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, IntoResponse, Json, Path, Request, Response, Router,
    State, StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::Connection;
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

#[derive(Clone)]
struct Pair {
    target: RunWritesTarget,
    pool: DatabasePool,
    ports: Arc<RunWritePorts>,
}

struct WritesState {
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
        return Err(invalid("Duplicate header."));
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid("Invalid header.")))
        .transpose()
}

fn optional_id(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    match unique_header(headers, name)? {
        None => Ok(None),
        Some(value) if valid_id(value) => Ok(Some(value.to_owned())),
        Some(_) => Err(invalid("Invalid context header.")),
    }
}

fn required_id(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique_header(headers, name)?
        .filter(|value| valid_id(value))
        .map(str::to_owned)
        .ok_or_else(|| invalid("Missing context header."))
}

fn actor(headers: &HeaderMap) -> Result<RunWritesActor, BusinessError> {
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
    Ok(RunWritesActor {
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
    entries: impl IntoIterator<Item = (RunWritesTarget, DatabasePool, RunWritePorts)>,
) -> Result<BTreeMap<(String, String), Pair>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, pool, mut ports) in entries {
        if ports.read.is_none() {
            ports.read = Some(
                Arc::new(PgPayrollDeferredRead::new(pool.clone()))
                    as Arc<dyn crate::adapters::native_r3_payroll_deferred::PayrollDeferredRead>,
            );
        }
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
                        ports: Arc::new(ports),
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
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{run_id}/adjustments",
            post(create_adjustment_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{run_id}/adjustment-edit",
            post(edit_adjustment_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{run_id}/corrections",
            post(request_correction_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/corrections/{correction_id}/decide",
            post(decide_correction_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{run_id}/submit-review",
            post(submit_review_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{run_id}/export-review",
            post(export_review_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/payroll/runs/{run_id}/accounting-preview",
            post(accounting_preview_handler),
        )
        .with_state(Arc::new(WritesState { targets: configured }))
}

/// Native router: one owner pool + cross-owner ports per Holding target.
pub fn router(
    targets: Vec<(RunWritesTarget, DatabasePool, RunWritePorts)>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets)?))
}

fn pair<'a>(
    state: &'a WritesState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a Pair, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn check_origin(pair: &Pair, headers: &HeaderMap) -> Result<(), BusinessError> {
    if let Some(origin) = unique_header(headers, ORIGIN_HEADER)? && origin != pair.target.origin {
        return Err(origin_forbidden());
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
        .map_err(|_| invalid("Request body too large."))?;
    serde_json::from_slice(&bytes).map_err(|_| {
        BusinessError::new(
            FailureKind::InvalidInput,
            "INVALID_JSON",
            "Request body must be valid JSON.",
        )
    })
}

fn parse_dto<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T, BusinessError> {
    serde_json::from_value(value.clone())
        .map_err(|_| BusinessError::invalid("VALIDATION_FAILED", "Invalid request body."))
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

/// One owned write job (the unit callback may replay on serialization
/// failure, so the job borrows nothing from the handler frame).
#[derive(Clone)]
enum Job {
    CreateAdjustment { run_id: String, input: AdjustmentCreateInput, key: String },
    EditAdjustment { run_id: String, input: AdjustmentEditInput, key: String },
    RequestCorrection { run_id: String, input: CorrectionRequestInput, key: String },
    DecideCorrection { correction_id: String, input: CorrectionDecisionInput, key: String },
    SubmitReview { run_id: String, input: SubmitReviewInput, key: String },
    ExportReview { run_id: String, key: String },
    AccountingPreview { run_id: String, input: PostInput },
}

fn dispatch<'a>(
    store: &'a mut PgRunWriteStore<'a>,
    ports: &'a RunWritePorts,
    actor: &'a RunWritesActor,
    job: &'a Job,
) -> super::application::RunWriteFuture<'a, Value> {
    match job {
        Job::CreateAdjustment { run_id, input, key } => {
            Box::pin(create_adjustment(store, ports, actor, run_id, input, key))
        }
        Job::EditAdjustment { run_id, input, key } => {
            Box::pin(edit_adjustment(store, ports, actor, run_id, input, key))
        }
        Job::RequestCorrection { run_id, input, key } => {
            Box::pin(request_correction(store, ports, actor, run_id, input, key))
        }
        Job::DecideCorrection { correction_id, input, key } => {
            Box::pin(decide_correction(store, ports, actor, correction_id, input, key))
        }
        Job::SubmitReview { run_id, input, key } => {
            Box::pin(submit_review(store, ports, actor, run_id, input, key))
        }
        Job::ExportReview { run_id, key } => {
            Box::pin(export_review(store, ports, actor, run_id, key))
        }
        Job::AccountingPreview { run_id, input } => {
            Box::pin(accounting_preview(store, ports, actor, run_id, input))
        }
    }
}

async fn write_unit(pair: &Pair, actor: &RunWritesActor, job: Job) -> Result<Value, BusinessError> {
    let unit = PgUnitOfWork::new(pair.pool.clone());
    let ports = pair.ports.clone();
    let actor = actor.clone();
    unit.run::<Value, BusinessError, _>(TransactionOptions::default(), move |connection| {
        let ports = ports.clone();
        let actor = actor.clone();
        let job = job.clone();
        Box::pin(async move {
            let mut store = PgRunWriteStore::new(connection);
            dispatch(&mut store, &ports, &actor, &job)
                .await
                .map_err(PgTransactionError::Business)
        })
    })
    .await
    .map_err(map_unit_error)
}

fn prelude(
    state: &WritesState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<(Pair, RunWritesActor), BusinessError> {
    let pair = pair(state, headers, slug)?.clone();
    check_origin(&pair, headers)?;
    let actor = actor(headers)?;
    Ok((pair, actor))
}

async fn create_adjustment_handler(
    State(state): State<Arc<WritesState>>,
    Path((slug, run_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (pair, actor) = prelude(&state, &headers, &slug)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let input: AdjustmentCreateInput = parse_dto(&body)?;
        let input = input.validate()?;
        write_unit(
            &pair,
            &actor,
            Job::CreateAdjustment { run_id, input, key },
        )
        .await
        .map(|value| (StatusCode::CREATED, value))
    }
    .await;
    match result {
        Ok((status_code, value)) => ok(value, status_code),
        Err(error) => error_response(error),
    }
}

async fn edit_adjustment_handler(
    State(state): State<Arc<WritesState>>,
    Path((slug, run_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (pair, actor) = prelude(&state, &headers, &slug)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let input: AdjustmentEditInput = parse_dto(&body)?;
        let input = input.validate()?;
        write_unit(
            &pair,
            &actor,
            Job::EditAdjustment { run_id, input, key },
        )
        .await
    }
    .await;
    match result {
        Ok(value) => ok(value, StatusCode::OK),
        Err(error) => error_response(error),
    }
}

async fn request_correction_handler(
    State(state): State<Arc<WritesState>>,
    Path((slug, run_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (pair, actor) = prelude(&state, &headers, &slug)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let input: CorrectionRequestInput = parse_dto(&body)?;
        let input = input.validate()?;
        write_unit(
            &pair,
            &actor,
            Job::RequestCorrection { run_id, input, key },
        )
        .await
    }
    .await;
    match result {
        Ok(value) => ok(value, StatusCode::OK),
        Err(error) => error_response(error),
    }
}

async fn decide_correction_handler(
    State(state): State<Arc<WritesState>>,
    Path((slug, correction_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (pair, actor) = prelude(&state, &headers, &slug)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let input: CorrectionDecisionInput = parse_dto(&body)?;
        let input = input.validate()?;
        write_unit(
            &pair,
            &actor,
            Job::DecideCorrection { correction_id, input, key },
        )
        .await
    }
    .await;
    match result {
        Ok(value) => ok(value, StatusCode::OK),
        Err(error) => error_response(error),
    }
}

async fn submit_review_handler(
    State(state): State<Arc<WritesState>>,
    Path((slug, run_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (pair, actor) = prelude(&state, &headers, &slug)?;
        let body = json_body(request).await?;
        let key = command_key(&headers)?;
        let input: SubmitReviewInput = parse_dto(&body)?;
        let input = input.validate()?;
        write_unit(
            &pair,
            &actor,
            Job::SubmitReview { run_id, input, key },
        )
        .await
    }
    .await;
    match result {
        Ok(value) => ok(value, StatusCode::OK),
        Err(error) => error_response(error),
    }
}

async fn export_review_handler(
    State(state): State<Arc<WritesState>>,
    Path((slug, run_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (pair, actor) = prelude(&state, &headers, &slug)?;
        let _body = json_body(request).await?;
        let key = command_key(&headers)?;
        write_unit(
            &pair,
            &actor,
            Job::ExportReview { run_id, key },
        )
        .await
    }
    .await;
    match result {
        Ok(value) => ok(value, StatusCode::OK),
        Err(error) => error_response(error),
    }
}

async fn accounting_preview_handler(
    State(state): State<Arc<WritesState>>,
    Path((slug, run_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (pair, actor) = prelude(&state, &headers, &slug)?;
        let body = json_body(request).await?;
        let _key = command_key(&headers)?;
        let input: PostInput = parse_dto(&body)?;
        let input = input.validate()?;
        let mut connection = pair
            .pool
            .raw()
            .acquire()
            .await
            .map_err(|_| unavailable())?;
        let mut tx = connection
            .begin_with("BEGIN ISOLATION LEVEL SERIALIZABLE")
            .await
            .map_err(|_| unavailable())?;
        let outcome = {
            let mut store = PgRunWriteStore::new(&mut tx);
            let job = Job::AccountingPreview { run_id: run_id.clone(), input };
            dispatch(&mut store, &pair.ports, &actor, &job).await
        };
        match outcome {
            Ok(value) => {
                tx.rollback().await.map_err(|_| unavailable())?;
                Ok(value)
            }
            Err(error) => {
                let _ = tx.rollback().await;
                Err(error)
            }
        }
    }
    .await;
    match result {
        Ok(value) => ok(value, StatusCode::OK),
        Err(error) => error_response(error),
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_r3_payroll_deferred::{
        DeferredPorts, PgPayrollAdjustmentPort, PgThaiEvidencePort,
    };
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
        let thai = Arc::new(PgThaiEvidencePort::new(pool.clone()));
        let ports = RunWritePorts {
            deferred: DeferredPorts {
                thai: thai.clone(),
                adjustment: Arc::new(PgPayrollAdjustmentPort::new(pool.clone(), thai)),
                benefits: None,
                finance: None,
                purchase: None,
                enforcement: None,
                workforce_purchase: None,
                now_ms: None,
            },
            read: None,
            money: None,
            journal: None,
            files: None,
            attachments: None,
            notifications: None,
            modules: None,
            benefit_guards: None,
            now_ms: None,
        };
        router(vec![(
            RunWritesTarget {
                host: "acme.example".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example".into(),
            },
            pool,
            ports,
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

    const ROUTE: &str = "/api/v1/holdings/acme/people/payroll/runs/run-1/adjustments";
    const ADJUST_BODY: &str = "{\"expectedVersion\":2,\"originalItemId\":\"item-1\",\"countryPackId\":\"pack-1\",\"payDate\":\"2026-03-15\",\"sourceRef\":\"source-ref-1\",\"values\":{\"taxableArrearsMinor\":1000,\"reason\":\"late approved overtime\",\"evidenceRef\":\"evidence-ref-1\"}}";

    #[tokio::test]
    async fn fence_origin_key_json_and_validation_gates() {
        let (addr, server) = serve(test_router()).await;

        let (status, body) = http(
            addr,
            post(ROUTE, "other.example", "https://acme.example", Some("adjust-key-1"), "payroll.prepare", ADJUST_BODY),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], json!("NOT_FOUND"));

        let (status, body) = http(
            addr,
            post(ROUTE, "acme.example", "https://evil.example", Some("adjust-key-1"), "payroll.prepare", ADJUST_BODY),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(body["error"]["code"], json!("ORIGIN_FORBIDDEN"));

        let (status, body) = http(
            addr,
            post(ROUTE, "acme.example", "https://acme.example", None, "payroll.prepare", ADJUST_BODY),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], json!("IDEMPOTENCY_KEY_REQUIRED"));

        let (status, body) = http(
            addr,
            post(ROUTE, "acme.example", "https://acme.example", Some("adjust-key-1"), "payroll.prepare", "{broken"),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], json!("INVALID_JSON"));

        let bad = "{\"expectedVersion\":2,\"originalItemId\":\"item-1\",\"countryPackId\":\"pack-1\",\"payDate\":\"2026-03-15\",\"sourceRef\":\"source-ref-1\",\"values\":{\"taxableArrearsMinor\":5,\"socialSecurityWageMinor\":9,\"reason\":\"late approved overtime\",\"evidenceRef\":\"evidence-ref-1\"}}";
        let (status, body) = http(
            addr,
            post(ROUTE, "acme.example", "https://acme.example", Some("adjust-key-1"), "payroll.prepare", bad),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], json!("VALIDATION_FAILED"));

        let (status, body) = http(
            addr,
            post(ROUTE, "acme.example", "https://acme.example", Some("adjust-key-1"), "payroll.prepare", ADJUST_BODY),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(
            body["error"]["code"],
            json!("PEOPLE_PAYROLL_RUN_WRITES_UNAVAILABLE")
        );

        server.abort();
    }

    #[tokio::test]
    async fn accounting_preview_requires_key_and_maps_pool_failure_to_unavailable() {
        let (addr, server) = serve(test_router()).await;
        let route = "/api/v1/holdings/acme/people/payroll/runs/run-1/accounting-preview";

        let (status, body) = http(
            addr,
            post(route, "acme.example", "https://acme.example", None, "finance.approve", "{\"expectedVersion\":2}"),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], json!("IDEMPOTENCY_KEY_REQUIRED"));

        let (status, body) = http(
            addr,
            post(route, "acme.example", "https://acme.example", Some("preview-key-1"), "finance.approve", "{\"expectedVersion\":2}"),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(
            body["error"]["code"],
            json!("PEOPLE_PAYROLL_RUN_WRITES_UNAVAILABLE")
        );

        server.abort();
    }
}
