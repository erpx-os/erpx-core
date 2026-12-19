//! Owner-local axum router for the lane-28 Operations staff-level read family.
//!
//! Composition mounts this router; no TypeScript SQL or business rule is
//! introduced here. Target/host/company isolation and error mapping follow
//! `modules/commerce/server/src/adapters/quality_product_read.rs`.

use super::application::{ExceptionCandidateHandler, StaffLevelHandler, StaffLevelRead};
use super::domain::validate_company;
use super::exception_candidates::PgExceptionCandidateRead;
use super::postgres::PgStaffLevelRead;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::sync::Arc;

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_ENGAGEMENT: HeaderName = HeaderName::from_static("x-erpx-context-engagement");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-context-department");

/// Registered Holding target. The host and holding slug must be exact and
/// distinct; an unregistered pair fails closed before any database work.
#[derive(Clone)]
pub struct Lane28Target {
    pub host: String,
    pub holding_slug: String,
}

struct Lane28State {
    targets: BTreeMap<(String, String), StaffLevelHandler>,
}

struct CandidateState {
    targets: BTreeMap<(String, String), ExceptionCandidateHandler>,
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "OPERATIONS_LANE28_READ_UNAVAILABLE",
        "The native Operations staff-level read service is unavailable.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "OPERATIONS_LANE28_REQUEST_INVALID",
        "Use one bounded Operations staff-level read.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "OPERATIONS_LANE28_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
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

/// Build the native read router from the owner Postgres pool. The lead mounts
/// it; this crate never edits composition.
pub fn router(pool: DatabasePool, targets: Vec<Lane28Target>) -> Result<Router, BusinessError> {
    let reader = Arc::new(PgStaffLevelRead::new(pool.clone()));
    let base = router_with_reader(reader, targets.clone())?;
    let queue = queue_router_for_holdings(
        &targets
            .iter()
            .map(|target| (target.clone(), pool.clone()))
            .collect::<Vec<_>>(),
    )?;
    let candidates = candidate_router_for_holdings(
        targets.into_iter().map(|target| (target, pool.clone())).collect(),
    )?;
    Ok(base.merge(candidates).merge(queue))
}

/// The already-mounted lane-28 router also serves the owner-local exception
/// candidate read. Composition needs no change: it mounts `router_for_holdings`
/// and this merge adds the bounded sqlx route inside the owner crate.
fn candidate_router_for_holdings(
    targets: Vec<(Lane28Target, DatabasePool)>,
) -> Result<Router, BusinessError> {
    candidate_router(
        targets
            .into_iter()
            .map(|(target, pool)| {
                (
                    target,
                    ExceptionCandidateHandler::new(Arc::new(PgExceptionCandidateRead::new(pool))),
                )
            })
            .collect(),
    )
}

/// Reader-injected variant for owner unit tests. The read is still owned and
/// executed in Rust; the probe only replaces the pool for assertions.
pub fn candidate_router_with_reader(
    reader: Arc<dyn super::application::ExceptionCandidateRead>,
    targets: Vec<Lane28Target>,
) -> Result<Router, BusinessError> {
    candidate_router(
        targets
            .into_iter()
            .map(|target| (target, ExceptionCandidateHandler::new(reader.clone())))
            .collect(),
    )
}

fn candidate_router(
    targets: Vec<(Lane28Target, ExceptionCandidateHandler)>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, handler) in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), handler)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/operations/lane28/exception-candidates",
            get(exception_candidates),
        )
        .with_state(Arc::new(CandidateState { targets: configured })))
}

/// Build the native read router with one owner reader per Holding pool. Each
/// `(Lane28Target, DatabasePool)` pair is keyed by `(host, holding_slug)` so a
/// request can only reach the Postgres pool registered for that exact target.
///
/// The already-mounted router also serves the owner-local task projection
/// source read. Composition needs no change: it mounts `router_for_holdings`
/// and this merge adds the bounded sqlx route inside the owner crate.
pub fn router_for_holdings(
    targets: Vec<(Lane28Target, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, pool) in &targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    StaffLevelHandler::new(Arc::new(PgStaffLevelRead::new(pool.clone()))),
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    let base = Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/operations/lane28/staff-levels",
            get(staff_levels),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/operations/lane28/staff-level-history",
            get(staff_level_history),
        )
        .with_state(Arc::new(Lane28State { targets: configured }));
    let candidates = candidate_router_for_holdings(targets.clone())?;
    let projection = projection_router_for_holdings(&targets)?;
    let queue = queue_router_for_holdings(&targets)?;
    Ok(base.merge(candidates).merge(projection).merge(queue))
}

/// The owner-local task projection source router over the same registered
/// Holding pools. The route executes the owner statement and returns typed
/// rows; no SQL crosses the boundary.
fn projection_router_for_holdings(
    targets: &[(Lane28Target, DatabasePool)],
) -> Result<Router, BusinessError> {
    crate::adapters::native_task_projection_source::router_for_holdings(
        targets
            .iter()
            .map(|(target, pool)| {
                (
                    crate::adapters::native_task_projection_source::TaskProjectionSourceTarget {
                        host: target.host.clone(),
                        holding_slug: target.holding_slug.clone(),
                    },
                    pool.clone(),
                )
            })
            .collect(),
    )
}

fn queue_router_for_holdings(
    targets: &[(Lane28Target, DatabasePool)],
) -> Result<Router, BusinessError> {
    crate::adapters::native_operations_queue_read::router_for_holdings(
        targets
            .iter()
            .map(|(target, pool)| {
                (
                    crate::adapters::native_operations_queue_read::OperationsQueueReadTarget {
                        host: target.host.clone(),
                        holding_slug: target.holding_slug.clone(),
                    },
                    pool.clone(),
                )
            })
            .collect(),
    )
}

pub fn queue_router_with_reader(
    reader: Arc<dyn crate::adapters::native_operations_queue_read::OperationsQueueRead>,
    targets: Vec<Lane28Target>,
) -> Result<Router, BusinessError> {
    crate::adapters::native_operations_queue_read::router_with_reader(
        reader,
        targets
            .into_iter()
            .map(|target| {
                crate::adapters::native_operations_queue_read::OperationsQueueReadTarget {
                    host: target.host,
                    holding_slug: target.holding_slug,
                }
            })
            .collect(),
    )
}

/// Reader-injected variant used by unit tests and by composition when a shared
/// owner reader already exists.
pub fn router_with_reader(
    reader: Arc<dyn StaffLevelRead>,
    targets: Vec<Lane28Target>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    StaffLevelHandler::new(reader.clone()),
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/operations/lane28/staff-levels",
            get(staff_levels),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/operations/lane28/staff-level-history",
            get(staff_level_history),
        )
        .with_state(Arc::new(Lane28State { targets: configured })))
}

async fn staff_levels(
    State(state): State<Arc<Lane28State>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let handler = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let company = unique_header(request.headers(), CONTEXT_COMPANY)?
            .filter(|value| validate_company(value).is_ok())
            .ok_or_else(invalid)?;
        let facts = handler.facts(company).await?;
        let body = serde_json::to_value(&facts).map_err(|_| unavailable())?;
        Ok::<_, BusinessError>(serde_json::json!({"data": body}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn staff_level_history(
    State(state): State<Arc<Lane28State>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let handler = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let engagement = unique_header(request.headers(), CONTEXT_ENGAGEMENT)?
            .filter(|value| super::domain::validate_engagement(value).is_ok())
            .ok_or_else(invalid)?;
        let rows = handler.history(engagement).await?;
        let body = serde_json::to_value(rows).map_err(|_| unavailable())?;
        Ok::<_, BusinessError>(serde_json::json!({"data":{"history": body}}))
    }
    .await;
    match result {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

/// Owner-local exception candidates. The host/slug pair selects one registered
/// Holding pool; branch and department are optional bounded scope values. The
/// owner executes the statement and returns rows unchanged to the caller's
/// application port, which keeps its existing source-visibility checks.
async fn exception_candidates(
    State(state): State<Arc<CandidateState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let handler = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let company = unique_header(request.headers(), CONTEXT_COMPANY)?
            .filter(|value| !value.is_empty())
            .ok_or_else(invalid)?;
        let branch = unique_header(request.headers(), CONTEXT_BRANCH)?
            .filter(|value| !value.is_empty())
            .unwrap_or("");
        let department = unique_header(request.headers(), CONTEXT_DEPARTMENT)?
            .filter(|value| !value.is_empty())
            .unwrap_or("");
        let rows = handler.candidates(company, branch, department).await?;
        let body = serde_json::to_value(rows).map_err(|_| unavailable())?;
        Ok::<_, BusinessError>(serde_json::json!({"data":{"candidates":body}}))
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
    use crate::adapters::native_lane_28::application::StaffLevelReadFuture;
    use crate::adapters::native_lane_28::domain::StaffLevel;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    #[derive(Clone)]
    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl StaffLevelRead for Probe {
        fn facts<'a>(&'a self, company: &'a str) -> StaffLevelReadFuture<'a, super::super::domain::StaffLevelFacts> {
            let seen = self.seen.clone();
            let company = company.to_owned();
            Box::pin(async move {
                seen.lock().unwrap().push(company.clone());
                Ok(super::super::domain::StaffLevelFacts {
                    levels: vec![
                        StaffLevel { id: format!("{company}-l1"), rank: 1, level_number: 1 },
                        StaffLevel { id: format!("{company}-l2"), rank: 2, level_number: 6 },
                    ],
                    active_count: 2,
                })
            })
        }

        fn history<'a>(&'a self, engagement: &'a str) -> StaffLevelReadFuture<'a, Vec<super::super::domain::LevelHistoryRow>> {
            let engagement = engagement.to_owned();
            Box::pin(async move {
                Ok(vec![super::super::domain::LevelHistoryRow {
                    created_at: 100,
                    reason: format!("{engagement}-promotion"),
                    level_name: Some("Level 2".into()),
                    previous_level_name: Some("Level 1".into()),
                }])
            })
        }
    }

    fn target() -> Lane28Target {
        Lane28Target { host: "acme.example.test".into(), holding_slug: "acme".into() }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (status, serde_json::from_str(body).unwrap_or(serde_json::Value::Null))
    }

    async fn serve_probe(probe: Arc<Probe>) -> (u16, tokio::task::JoinHandle<()>) {
        let router = router_with_reader(probe, vec![target()]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (addr.port(), server)
    }

    fn request(host: &str, company: &str) -> String {
        format!(
            "GET /api/v1/holdings/acme/operations/lane28/staff-levels HTTP/1.1\r\n\
             Host: {host}\r\n\
             Accept: application/json\r\n\
             Connection: close\r\n\
             x-erpx-context-company: {company}\r\n\r\n"
        )
    }

    #[tokio::test]
    async fn staff_levels_parity() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(Arc::new(Probe { seen: seen.clone() })).await;
        let (status, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            request("acme.example.test", "company"),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body["data"]["activeCount"], 2);
        assert_eq!(body["data"]["levels"][0]["id"], "company-l1");
        assert_eq!(body["data"]["levels"][0]["rank"], 1);
        assert_eq!(body["data"]["levels"][1]["levelNumber"], 6);
        assert_eq!(*seen.lock().unwrap(), vec!["company".to_owned()]);
    }

    #[tokio::test]
    async fn wrong_host_fails_closed() {
        let (port, server) = serve_probe(Arc::new(Probe { seen: Arc::new(Mutex::new(Vec::new())) })).await;
        let (status, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            request("attacker.example.test", "company"),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
    }

    #[tokio::test]
    async fn invalid_company_fails_closed() {
        let (port, server) = serve_probe(Arc::new(Probe { seen: Arc::new(Mutex::new(Vec::new())) })).await;
        let (status, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            request("acme.example.test", "bad company!"),
        )
        .await;
        server.abort();
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "OPERATIONS_LANE28_REQUEST_INVALID");
    }

    #[tokio::test]
    async fn staff_level_history_parity() {
        let (port, server) = serve_probe(Arc::new(Probe { seen: Arc::new(Mutex::new(Vec::new())) })).await;
        let raw = format!(
            "GET /api/v1/holdings/acme/operations/lane28/staff-level-history HTTP/1.1\r\n\
             Host: acme.example.test\r\n\
             Accept: application/json\r\n\
             Connection: close\r\n\
             x-erpx-context-engagement: eng:1\r\n\r\n"
        );
        let (status, body) = http(std::net::SocketAddr::from(([127, 0, 0, 1], port)), raw).await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body["data"]["history"][0]["created_at"], 100);
        assert_eq!(body["data"]["history"][0]["level_name"], "Level 2");
    }

    #[test]
    fn configuration_requires_exact_distinct_holdings() {
        let probe = Arc::new(Probe { seen: Arc::new(Mutex::new(Vec::new())) });
        assert!(router_with_reader(probe.clone(), vec![target()]).is_ok());
        assert!(router_with_reader(probe.clone(), vec![target(), target()]).is_err());
        assert!(router_with_reader(probe, vec![]).is_err());
    }

    use crate::adapters::native_lane_28::application::{ExceptionCandidateFuture, ExceptionCandidateRead};
    use crate::domain::field_exceptions::Exception;

    #[derive(Clone)]
    struct CandidateProbe;

    impl ExceptionCandidateRead for CandidateProbe {
        fn candidates<'a>(
            &'a self,
            company: &'a str,
            branch: &'a str,
            department: &'a str,
        ) -> ExceptionCandidateFuture<'a, Vec<Exception>> {
            let company = company.to_owned();
            let branch = branch.to_owned();
            let department = department.to_owned();
            Box::pin(async move {
                Ok(vec![Exception {
                    id: "ex:1".into(),
                    company_id: company,
                    branch_id: if branch.is_empty() { None } else { Some(branch) },
                    department_id: if department.is_empty() { None } else { Some(department) },
                    area: "ops".into(),
                    source_kind: "staff_task".into(),
                    source_id: "task:1".into(),
                    source_version: 1,
                    source_reference_json: "{}".into(),
                    policy_id: "policy:1".into(),
                    policy_snapshot_json: "{}".into(),
                    title: "Queue".into(),
                    issue: "Issue".into(),
                    priority: "normal".into(),
                    status: "open".into(),
                    owner_id: "owner".into(),
                    escalation_owner_id: None,
                    resolution: None,
                    created_by: "owner".into(),
                    resolved_by: None,
                    reviewed_by: None,
                    version: 1,
                    created_at: 1,
                    updated_at: 2,
                    due_at: 3,
                }])
            })
        }
    }

    async fn candidate_http(port: u16, raw: String) -> (u16, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(std::net::SocketAddr::from(([127, 0, 0, 1], port)))
            .await
            .unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let status = text.lines().next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok()).unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (status, serde_json::from_str(body).unwrap_or(serde_json::Value::Null))
    }

    async fn candidate_server() -> (u16, tokio::task::JoinHandle<()>) {
        let router = candidate_router_with_reader(Arc::new(CandidateProbe), vec![target()]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move { let _ = serve(listener, router).await; });
        (port, server)
    }

    #[tokio::test]
    async fn candidate_route_runs_owner_read_and_keeps_scope() {
        let (port, server) = candidate_server().await;
        let raw = format!(
            "GET /api/v1/holdings/acme/operations/lane28/exception-candidates HTTP/1.1\r\n\
             Host: acme.example.test\r\nAccept: application/json\r\nConnection: close\r\n\
             x-erpx-context-company: company\r\nx-erpx-context-branch: branch\r\n\
             x-erpx-context-department: department\r\n\r\n"
        );
        let (status, body) = candidate_http(port, raw).await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body["data"]["candidates"][0]["id"], "ex:1");
        assert_eq!(body["data"]["candidates"][0]["company_id"], "company");
        assert_eq!(body["data"]["candidates"][0]["branch_id"], "branch");
        assert_eq!(body["data"]["candidates"][0]["department_id"], "department");
    }

    #[tokio::test]
    async fn candidate_route_fails_closed_on_wrong_host_and_bad_scope() {
        let (port, server) = candidate_server().await;
        let wrong_host = format!(
            "GET /api/v1/holdings/acme/operations/lane28/exception-candidates HTTP/1.1\r\n\
             Host: attacker.example.test\r\nAccept: application/json\r\nConnection: close\r\n\
             x-erpx-context-company: company\r\n\r\n"
        );
        let (status, body) = candidate_http(port, wrong_host).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        let bad_scope = format!(
            "GET /api/v1/holdings/acme/operations/lane28/exception-candidates HTTP/1.1\r\n\
             Host: acme.example.test\r\nAccept: application/json\r\nConnection: close\r\n\
             x-erpx-context-company: bad company!\r\n\r\n"
        );
        let (status, body) = candidate_http(port, bad_scope).await;
        server.abort();
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "OPERATIONS_LANE28_COMPANY_INVALID");
    }

    use crate::adapters::native_operations_queue_read::{
        ExceptionEventRow, OperationsQueueRead, OperationsQueueReadFuture, QueuePolicyRow,
    };

    #[derive(Clone)]
    struct QueueProbe {
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl OperationsQueueRead for QueueProbe {
        fn policies<'a>(
            &'a self,
            company_id: &'a str,
        ) -> OperationsQueueReadFuture<'a, Vec<QueuePolicyRow>> {
            let seen = self.seen.clone();
            let company_id = company_id.to_owned();
            Box::pin(async move {
                seen.lock().unwrap().push(company_id.clone());
                Ok(vec![QueuePolicyRow {
                    id: "policy:1".into(),
                    company_id,
                    area: "service".into(),
                    name: "Service queue".into(),
                    revision: 2,
                    source_kinds_json: "[\"staff_task\"]".into(),
                    target_minutes: 60,
                    status: "published".into(),
                    created_by: "maker".into(),
                    reviewed_by: Some("reviewer".into()),
                    version: 3,
                    created_at: 1,
                    updated_at: 2,
                }])
            })
        }

        fn events<'a>(
            &'a self,
            exception_id: &'a str,
        ) -> OperationsQueueReadFuture<'a, Vec<ExceptionEventRow>> {
            let seen = self.seen.clone();
            let exception_id = exception_id.to_owned();
            Box::pin(async move {
                seen.lock().unwrap().push(exception_id.clone());
                Ok(vec![ExceptionEventRow {
                    id: "event:1".into(),
                    exception_id,
                    version: 1,
                    action: "open".into(),
                    actor_id: "maker".into(),
                    reason: "Synthetic open issue".into(),
                    status: "open".into(),
                    details_json: "{}".into(),
                    created_at: 0,
                }])
            })
        }
    }

    async fn merged_server(
        queue_seen: Arc<Mutex<Vec<String>>>,
    ) -> (u16, tokio::task::JoinHandle<()>) {
        let staff = router_with_reader(
            Arc::new(Probe {
                seen: Arc::new(Mutex::new(Vec::new())),
            }),
            vec![target()],
        )
        .unwrap();
        let queue = queue_router_with_reader(Arc::new(QueueProbe { seen: queue_seen }), vec![target()])
            .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let _ = serve(listener, staff.merge(queue)).await;
        });
        (port, server)
    }

    fn queue_request(host: &str, path: &str, body: &str) -> String {
        format!(
            "POST /api/v1/holdings/acme/operations/{path} HTTP/1.1\r\n\
             Host: {host}\r\nAccept: application/json\r\nContent-Type: application/json\r\n\
             Connection: close\r\nContent-Length: {length}\r\n\r\n{body}",
            length = body.len(),
        )
    }

    #[tokio::test]
    async fn merged_queue_policies_route_serves_owner_rows() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = merged_server(seen.clone()).await;
        let raw = queue_request(
            "acme.example.test",
            "queue-policies",
            "{\"company_id\":\"company\"}",
        );
        let (status, body) = http(std::net::SocketAddr::from(([127, 0, 0, 1], port)), raw).await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body["data"]["policies"][0]["id"], "policy:1");
        assert_eq!(body["data"]["policies"][0]["company_id"], "company");
        assert_eq!(body["data"]["policies"][0]["revision"], 2);
        assert_eq!(*seen.lock().unwrap(), vec!["company".to_owned()]);
    }

    #[tokio::test]
    async fn merged_exception_events_route_serves_owner_rows() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = merged_server(seen.clone()).await;
        let raw = queue_request(
            "acme.example.test",
            "exception-events",
            "{\"exception_id\":\"exception:1\"}",
        );
        let (status, body) = http(std::net::SocketAddr::from(([127, 0, 0, 1], port)), raw).await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body["data"]["events"][0]["id"], "event:1");
        assert_eq!(body["data"]["events"][0]["exception_id"], "exception:1");
        assert_eq!(body["data"]["events"][0]["version"], 1);
        assert_eq!(*seen.lock().unwrap(), vec!["exception:1".to_owned()]);
    }

    #[tokio::test]
    async fn merged_queue_routes_fail_closed_on_wrong_host() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = merged_server(seen.clone()).await;
        let raw = queue_request(
            "attacker.example.test",
            "queue-policies",
            "{\"company_id\":\"company\"}",
        );
        let (status, body) = http(std::net::SocketAddr::from(([127, 0, 0, 1], port)), raw).await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn merged_router_still_serves_staff_levels() {
        let (port, server) = merged_server(Arc::new(Mutex::new(Vec::new()))).await;
        let (status, body) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            request("acme.example.test", "company"),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body["data"]["activeCount"], 2);
    }
}
