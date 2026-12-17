//! Owner-local axum router for the native Operations queue reads.
//!
//! Composition mounts this router on the private service. A request is routed
//! only to the Postgres pool registered for its exact `(Host, holding_slug)`
//! pair; no TypeScript writer or fallback is involved.
//!
//! The routes execute SQL with sqlx on the owner's Holding pool and return
//! typed rows directly. No SQL is ever returned to the caller.

use super::application::{OperationsQueueRead, OperationsQueueReadHandler};
use super::domain::{ExceptionEventRow, QueuePolicyRow};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::Arc;

const BODY_LIMIT: usize = 8 * 1024;
const MAX_ID_BYTES: usize = 200;

/// Registered Holding target for the Operations queue reads.
#[derive(Clone)]
pub struct OperationsQueueReadTarget {
    pub host: String,
    pub holding_slug: String,
}

struct OperationsQueueReadState {
    targets: BTreeMap<(String, String), OperationsQueueReadHandler>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "OPERATIONS_QUEUE_READ_INVALID",
        "Use a valid Operations queue read request.",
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
        && slug
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_')
}

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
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

#[derive(Deserialize)]
struct PoliciesBody {
    company_id: String,
}

#[derive(Deserialize)]
struct EventsBody {
    exception_id: String,
}

fn bounded_identity(value: &str) -> Result<String, BusinessError> {
    let identity = value.trim();
    if identity.is_empty() || identity.chars().count() > MAX_ID_BYTES {
        return Err(invalid());
    }
    Ok(identity.to_owned())
}

fn policies_body(body: &[u8]) -> Result<String, BusinessError> {
    let parsed: PoliciesBody = serde_json::from_slice(body).map_err(|_| invalid())?;
    bounded_identity(&parsed.company_id)
}

fn events_body(body: &[u8]) -> Result<String, BusinessError> {
    let parsed: EventsBody = serde_json::from_slice(body).map_err(|_| invalid())?;
    bounded_identity(&parsed.exception_id)
}

fn configured(
    targets: Vec<(OperationsQueueReadTarget, OperationsQueueReadHandler)>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, handler) in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    handler,
                )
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
            "/api/v1/holdings/{holding_slug}/operations/queue-policies",
            post(read_queue_policies),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/operations/exception-events",
            post(read_exception_events),
        )
        .with_state(Arc::new(OperationsQueueReadState {
            targets: configured,
        })))
}

/// Build the native read router from the owner Postgres pool.
pub fn router(pool: DatabasePool, target: OperationsQueueReadTarget) -> Result<Router, BusinessError> {
    router_for_holdings(vec![(target, pool)])
}

/// Build the native read router with one owner reader per Holding pool. Each
/// `(OperationsQueueReadTarget, DatabasePool)` pair is keyed by
/// `(host, holding_slug)` so a request can only reach the Postgres pool
/// registered for that exact target.
pub fn router_for_holdings(
    targets: Vec<(OperationsQueueReadTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    configured(
        targets
            .into_iter()
            .map(|(target, pool)| {
                (
                    target,
                    OperationsQueueReadHandler::new(Arc::new(
                        super::postgres::PgOperationsQueueRead::new(pool),
                    )),
                )
            })
            .collect(),
    )
}

/// Reader-injected variant used by unit tests and by composition when a shared
/// owner reader already exists.
pub fn router_with_reader(
    reader: Arc<dyn OperationsQueueRead>,
    targets: Vec<OperationsQueueReadTarget>,
) -> Result<Router, BusinessError> {
    configured(
        targets
            .into_iter()
            .map(|target| {
                (
                    target,
                    OperationsQueueReadHandler::new(reader.clone()),
                )
            })
            .collect(),
    )
}

async fn read_queue_policies(
    State(state): State<Arc<OperationsQueueReadState>>,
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
        let handler = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let company_id = policies_body(&body)?;
        let rows = handler.policies(&company_id).await?;
        Ok::<_, BusinessError>(serde_json::json!({
            "data": {
                "policies": rows
                    .iter()
                    .map(|row: &QueuePolicyRow| serde_json::to_value(row).unwrap_or(serde_json::Value::Null))
                    .collect::<Vec<_>>(),
            },
        }))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn read_exception_events(
    State(state): State<Arc<OperationsQueueReadState>>,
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
        let handler = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let exception_id = events_body(&body)?;
        let rows = handler.events(&exception_id).await?;
        Ok::<_, BusinessError>(serde_json::json!({
            "data": {
                "events": rows
                    .iter()
                    .map(|row: &ExceptionEventRow| serde_json::to_value(row).unwrap_or(serde_json::Value::Null))
                    .collect::<Vec<_>>(),
            },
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
    use crate::adapters::native_operations_queue_read::application::OperationsQueueReadFuture;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    #[derive(Clone)]
    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        policies: Vec<QueuePolicyRow>,
        events: Vec<ExceptionEventRow>,
    }

    impl OperationsQueueRead for Probe {
        fn policies<'a>(
            &'a self,
            company_id: &'a str,
        ) -> OperationsQueueReadFuture<'a, Vec<QueuePolicyRow>> {
            let seen = self.seen.clone();
            let company_id = company_id.to_owned();
            let policies = self.policies.clone();
            Box::pin(async move {
                seen.lock().unwrap().push(company_id.clone());
                Ok(policies)
            })
        }

        fn events<'a>(
            &'a self,
            exception_id: &'a str,
        ) -> OperationsQueueReadFuture<'a, Vec<ExceptionEventRow>> {
            let seen = self.seen.clone();
            let exception_id = exception_id.to_owned();
            let events = self.events.clone();
            Box::pin(async move {
                seen.lock().unwrap().push(exception_id.clone());
                Ok(events)
            })
        }
    }

    fn target() -> OperationsQueueReadTarget {
        OperationsQueueReadTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
        }
    }

    fn policy() -> QueuePolicyRow {
        QueuePolicyRow {
            id: "policy:1".into(),
            company_id: "company".into(),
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
        }
    }

    fn event() -> ExceptionEventRow {
        ExceptionEventRow {
            id: "event:1".into(),
            exception_id: "exception:1".into(),
            version: 1,
            action: "open".into(),
            actor_id: "maker".into(),
            reason: "Synthetic open issue".into(),
            status: "open".into(),
            details_json: "{}".into(),
            created_at: 0,
        }
    }

    async fn http(port: u16, raw: String) -> (u16, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port)).await.unwrap();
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
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (port, server)
    }

    fn request(host: &str, path: &str, body: &str) -> String {
        format!(
            "POST /api/v1/holdings/acme/operations/{path} HTTP/1.1\r\n\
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
    async fn returns_the_owner_policy_rows() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(Arc::new(Probe {
            seen: seen.clone(),
            policies: vec![policy()],
            events: vec![],
        }))
        .await;
        let (status, body) = http(
            port,
            request(
                "acme.example.test",
                "queue-policies",
                "{\"company_id\":\"company\"}",
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body["data"]["policies"][0]["id"], "policy:1");
        assert_eq!(body["data"]["policies"][0]["revision"], 2);
        assert_eq!(body["data"]["policies"][0]["target_minutes"], 60);
        assert_eq!(body["data"]["policies"][0]["reviewed_by"], "reviewer");
        assert_eq!(*seen.lock().unwrap(), vec!["company".to_owned()]);
    }

    #[tokio::test]
    async fn returns_the_owner_event_rows() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(Arc::new(Probe {
            seen: seen.clone(),
            policies: vec![],
            events: vec![event()],
        }))
        .await;
        let (status, body) = http(
            port,
            request(
                "acme.example.test",
                "exception-events",
                "{\"exception_id\":\"exception:1\"}",
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body["data"]["events"][0]["id"], "event:1");
        assert_eq!(body["data"]["events"][0]["exception_id"], "exception:1");
        assert_eq!(body["data"]["events"][0]["version"], 1);
        assert_eq!(*seen.lock().unwrap(), vec!["exception:1".to_owned()]);
    }

    #[tokio::test]
    async fn wrong_host_fails_closed() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(Arc::new(Probe {
            seen: seen.clone(),
            policies: vec![policy()],
            events: vec![],
        }))
        .await;
        let (status, body) = http(
            port,
            request(
                "attacker.example.test",
                "queue-policies",
                "{\"company_id\":\"company\"}",
            ),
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
            policies: vec![policy()],
            events: vec![],
        }))
        .await;
        let empty = http(
            port,
            request("acme.example.test", "queue-policies", "{\"company_id\":\"  \"}"),
        )
        .await;
        assert_eq!(empty.0, 422);
        assert_eq!(empty.1["error"]["code"], "OPERATIONS_QUEUE_READ_INVALID");
        let malformed = http(
            port,
            request("acme.example.test", "exception-events", "{\"exception_id\""),
        )
        .await;
        assert_eq!(malformed.0, 422);
        server.abort();
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn configuration_requires_exact_distinct_holdings() {
        let probe = Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            policies: vec![],
            events: vec![],
        });
        assert!(router_with_reader(probe.clone(), vec![target()]).is_ok());
        assert!(router_with_reader(probe.clone(), vec![target(), target()]).is_err());
        assert!(router_with_reader(probe, vec![]).is_err());
    }
}
