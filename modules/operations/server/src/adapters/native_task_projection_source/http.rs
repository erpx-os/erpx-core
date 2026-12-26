//! Owner-local axum router for the native task projection source read.
//!
//! Composition mounts this router on the private service. A request is routed
//! only to the Postgres pool registered for its exact `(Host, holding_slug)`
//! pair; no TypeScript writer or fallback is involved.
//!
//! The route executes SQL with sqlx on the owner's Holding pool and returns
//! typed rows directly. No SQL is ever returned to the caller.

use super::application::{TaskProjectionSourceRead, TaskProjectionSourceReadHandler};
use super::domain::TaskProjectionSourceRow;
use erpx_platform_runtime_server::public::http_support::{
    body::to_bytes, header, routing::post, serde_json, HeaderMap, HeaderName, HeaderValue,
    IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::Arc;

const BODY_LIMIT: usize = 8 * 1024;
const MAX_ID_BYTES: usize = 200;

/// Registered Holding target for task projection source reads.
#[derive(Clone)]
pub struct TaskProjectionSourceTarget {
    pub host: String,
    pub holding_slug: String,
}

struct TaskProjectionSourceState {
    targets: BTreeMap<(String, String), TaskProjectionSourceReadHandler>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "OPERATIONS_TASK_PROJECTION_SOURCE_INVALID",
        "Use a valid task projection source read request.",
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

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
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

#[derive(Deserialize)]
struct ReadBody {
    id: String,
}

fn read_body(body: &[u8]) -> Result<String, BusinessError> {
    let parsed: ReadBody = serde_json::from_slice(body).map_err(|_| invalid())?;
    let id = parsed.id.trim();
    if id.is_empty() || id.chars().count() > MAX_ID_BYTES {
        return Err(invalid());
    }
    Ok(id.to_owned())
}

fn configured(
    targets: Vec<(TaskProjectionSourceTarget, TaskProjectionSourceReadHandler)>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, handler) in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), handler)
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
            "/api/v1/holdings/{holding_slug}/operations/task-projection-source",
            post(read_task_projection_source),
        )
        .with_state(Arc::new(TaskProjectionSourceState {
            targets: configured,
        })))
}

/// Build the native read router from the owner Postgres pool.
pub fn router(
    pool: DatabasePool,
    target: TaskProjectionSourceTarget,
) -> Result<Router, BusinessError> {
    router_for_holdings(vec![(target, pool)])
}

/// Build the native read router with one owner reader per Holding pool. Each
/// `(TaskProjectionSourceTarget, DatabasePool)` pair is keyed by
/// `(host, holding_slug)` so a request can only reach the Postgres pool
/// registered for that exact target.
pub fn router_for_holdings(
    targets: Vec<(TaskProjectionSourceTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    configured(
        targets
            .into_iter()
            .map(|(target, pool)| {
                (
                    target,
                    TaskProjectionSourceReadHandler::new(Arc::new(
                        super::postgres::PgTaskProjectionSourceRead::new(pool),
                    )),
                )
            })
            .collect(),
    )
}

/// Reader-injected variant used by unit tests and by composition when a shared
/// owner reader already exists.
pub fn router_with_reader(
    reader: Arc<dyn TaskProjectionSourceRead>,
    targets: Vec<TaskProjectionSourceTarget>,
) -> Result<Router, BusinessError> {
    configured(
        targets
            .into_iter()
            .map(|target| (target, TaskProjectionSourceReadHandler::new(reader.clone())))
            .collect(),
    )
}

async fn read_task_projection_source(
    State(state): State<Arc<TaskProjectionSourceState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let body = match to_bytes(request.into_body(), BODY_LIMIT).await {
        Ok(body) => body,
        Err(_) => return error_response(invalid()),
    };
    let result = async move {
        let host = unique_header(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        // The retired owner statement is scoped by the task identity only. The
        // Holding pool is selected by the exact (host, holding slug) pair, so
        // no additional company predicate is applied to the row.
        let handler = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let id = read_body(&body)?;
        let row = handler.read(&id).await?;
        Ok::<_, BusinessError>(serde_json::json!({
            "data": row.map(|row: TaskProjectionSourceRow| serde_json::json!({
                "state": row.state,
                "version": row.version,
                "companyId": row.company_id,
                "branchId": row.branch_id,
                "departmentId": row.department_id,
            })),
        }))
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
    use crate::adapters::native_task_projection_source::application::TaskProjectionSourceReadFuture;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    #[derive(Clone)]
    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        row: Option<TaskProjectionSourceRow>,
    }

    impl TaskProjectionSourceRead for Probe {
        fn read<'a>(&'a self, id: &'a str) -> TaskProjectionSourceReadFuture<'a> {
            let seen = self.seen.clone();
            let id = id.to_owned();
            let row = self.row.clone();
            Box::pin(async move {
                seen.lock().unwrap().push(id.clone());
                Ok(row)
            })
        }
    }

    fn target() -> TaskProjectionSourceTarget {
        TaskProjectionSourceTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
        }
    }

    fn row() -> TaskProjectionSourceRow {
        TaskProjectionSourceRow {
            state: "in_progress".into(),
            version: 7,
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
        }
    }

    async fn http(port: u16, raw: String) -> (u16, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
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
        (
            status,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        )
    }

    async fn serve_probe(probe: Arc<Probe>) -> (u16, tokio::task::JoinHandle<()>) {
        let router = router_with_reader(probe, vec![target()]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (port, server)
    }

    fn request(host: &str, body: &str) -> String {
        format!(
            "POST /api/v1/holdings/acme/operations/task-projection-source HTTP/1.1\r\n\
             Host: {host}\r\n\
             Accept: application/json\r\n\
             Content-Type: application/json\r\n\
             Connection: close\r\n\
             Content-Length: {length}\r\n\r\n\
             {body}",
            length = body.len(),
        )
    }

    #[tokio::test]
    async fn returns_the_owner_row() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(Arc::new(Probe {
            seen: seen.clone(),
            row: Some(row()),
        }))
        .await;
        let (status, body) = http(port, request("acme.example.test", "{\"id\":\"task:1\"}")).await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body["data"]["state"], "in_progress");
        assert_eq!(body["data"]["version"], 7);
        assert_eq!(body["data"]["companyId"], "company");
        assert_eq!(body["data"]["branchId"], "branch");
        assert_eq!(body["data"]["departmentId"], serde_json::Value::Null);
        assert_eq!(*seen.lock().unwrap(), vec!["task:1".to_owned()]);
    }

    #[tokio::test]
    async fn missing_row_is_a_null_payload() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(Arc::new(Probe {
            seen: seen.clone(),
            row: None,
        }))
        .await;
        let (status, body) = http(port, request("acme.example.test", "{\"id\":\"task:1\"}")).await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body["data"], serde_json::Value::Null);
    }

    #[tokio::test]
    async fn wrong_host_fails_closed() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(Arc::new(Probe {
            seen: seen.clone(),
            row: Some(row()),
        }))
        .await;
        let (status, body) = http(
            port,
            request("attacker.example.test", "{\"id\":\"task:1\"}"),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn invalid_body_fails_closed() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(Arc::new(Probe {
            seen: seen.clone(),
            row: Some(row()),
        }))
        .await;
        let empty_id = http(port, request("acme.example.test", "{\"id\":\"  \"}")).await;
        assert_eq!(empty_id.0, 422);
        assert_eq!(
            empty_id.1["error"]["code"],
            "OPERATIONS_TASK_PROJECTION_SOURCE_INVALID"
        );
        let malformed = http(port, request("acme.example.test", "{\"id\":")).await;
        assert_eq!(malformed.0, 422);
        server.abort();
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn configuration_requires_exact_distinct_holdings() {
        let probe = Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            row: Some(row()),
        });
        assert!(router_with_reader(probe.clone(), vec![target()]).is_ok());
        assert!(router_with_reader(probe.clone(), vec![target(), target()]).is_err());
        assert!(router_with_reader(probe, vec![]).is_err());
    }
}
