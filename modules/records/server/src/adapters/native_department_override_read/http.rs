//! Owner-local axum ingress for the department override pending-request read.
//!
//! The router is mounted with the owner-local Records router, so composition
//! needs no change. A request is routed only to the PostgreSQL pool registered
//! for its exact `(Host, holding_slug)` pair, and the Company it reads must be
//! the one in the signed scope header.

use super::application::{PendingRequestsHandler, PendingRequestsRead};
use super::domain::{PATH, invalid, missing, valid_company, valid_slug};
use crate::adapters::native_employee_request_override_read::{OverrideActorFacts, valid_actor};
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
const COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");

/// Registered Holding target for the pending-request read.
#[derive(Clone)]
pub struct PendingRequestsTarget {
    pub host: String,
    pub holding_slug: String,
}

struct PendingRequestsState {
    targets: BTreeMap<(String, String), PendingRequestsHandler>,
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
#[serde(deny_unknown_fields)]
struct ActorBody {
    #[serde(rename = "userId")]
    user_id: String,
    #[serde(rename = "assignmentId")]
    assignment_id: String,
    #[serde(rename = "branchId", default)]
    branch_id: Option<String>,
    #[serde(rename = "departmentId", default)]
    department_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadBody {
    #[serde(rename = "companyId")]
    company_id: String,
    #[serde(default)]
    actor: Option<ActorBody>,
}

fn read_body(body: &[u8]) -> Result<(String, Option<OverrideActorFacts>), BusinessError> {
    let parsed: ReadBody = serde_json::from_slice(body).map_err(|_| invalid())?;
    if !valid_company(&parsed.company_id) {
        return Err(invalid());
    }
    let actor = parsed.actor.map(|actor| OverrideActorFacts {
        user_id: actor.user_id,
        assignment_id: actor.assignment_id,
        branch_id: actor.branch_id,
        department_id: actor.department_id,
    });
    if actor.as_ref().is_some_and(|actor| !valid_actor(actor)) {
        return Err(invalid());
    }
    Ok((parsed.company_id, actor))
}

fn configured(
    targets: Vec<(PendingRequestsTarget, PendingRequestsHandler)>,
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
        .route(PATH, post(read_pending_requests))
        .with_state(Arc::new(PendingRequestsState {
            targets: configured,
        })))
}

/// Build the native read router from one owner pool.
pub fn router(pool: DatabasePool, target: PendingRequestsTarget) -> Result<Router, BusinessError> {
    router_for_holdings(vec![(target, pool)])
}

/// Build the native read router with one owner reader per Holding pool. Each
/// `(PendingRequestsTarget, DatabasePool)` pair is keyed by `(host,
/// holding_slug)` so a request can only reach the PostgreSQL pool registered
/// for that exact target.
pub fn router_for_holdings(
    targets: Vec<(PendingRequestsTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    configured(
        targets
            .into_iter()
            .map(|(target, pool)| {
                (
                    target,
                    PendingRequestsHandler::new(Arc::new(
                        super::postgres::PgPendingRequestsRead::new(pool),
                    )),
                )
            })
            .collect(),
    )
}

/// Reader-injected variant used by unit tests and by composition when a shared
/// owner reader already exists.
pub fn router_with_reader(
    reader: Arc<dyn PendingRequestsRead>,
    targets: Vec<PendingRequestsTarget>,
) -> Result<Router, BusinessError> {
    configured(
        targets
            .into_iter()
            .map(|target| (target, PendingRequestsHandler::new(reader.clone())))
            .collect(),
    )
}

async fn read_pending_requests(
    State(state): State<Arc<PendingRequestsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async move {
        let host = unique_header(&headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let company = unique_header(&headers, COMPANY)?
            .filter(|value| valid_company(value))
            .ok_or_else(invalid)?
            .to_owned();
        let handler = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let (body_company, actor) = read_body(&bytes)?;
        if body_company != company {
            return Err(invalid());
        }
        let actor = actor.as_ref().ok_or_else(missing)?;
        let rows = handler.read(&company, actor).await?;
        Ok::<_, BusinessError>(serde_json::json!({"data": rows}))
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
    use crate::adapters::native_department_override_read::application::PendingRequestsFuture;
    use crate::adapters::native_department_override_read::domain::PendingRequest;
    use erpx_platform_runtime_server::public::http_support::serve;
    use std::sync::Mutex;

    #[derive(Clone)]
    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        rows: Vec<PendingRequest>,
    }

    impl PendingRequestsRead for Probe {
        fn read<'a>(
            &'a self,
            company_id: &'a str,
            _actor: &crate::adapters::native_employee_request_override_read::OverrideActorFacts,
        ) -> PendingRequestsFuture<'a> {
            let seen = self.seen.clone();
            let company_id = company_id.to_owned();
            let rows = self.rows.clone();
            Box::pin(async move {
                seen.lock().unwrap().push(company_id.clone());
                Ok(rows)
            })
        }
    }

    fn target() -> PendingRequestsTarget {
        PendingRequestsTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
        }
    }

    fn row() -> PendingRequest {
        PendingRequest {
            id: "request:1".into(),
            company_id: "company".into(),
            branch_id: Some("branch".into()),
            department_id: None,
            kind: "purchase".into(),
            category: "it".into(),
            title: "Laptop".into(),
            description: String::new(),
            location: String::new(),
            impact: "normal".into(),
            needed_date: None,
            items_json: "[]".into(),
            currency: String::new(),
            requester_user_id: "maker".into(),
            created_by: "maker".into(),
            parent_request_id: None,
            state: "awaiting_approval".into(),
            team_id: None,
            assignee_user_id: None,
            routing_json: "{}".into(),
            approval_json: "{}".into(),
            blocked_reason: None,
            resolution: String::new(),
            purchase_order_id: None,
            handover_json: "{}".into(),
            version: 7,
            evidence_version: 2,
            created_at: 100,
            updated_at: 200,
            engagement_id: None,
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

    fn request(host: &str, company: &str, body: &str) -> String {
        format!(
            "POST /api/v1/holdings/acme/records/department-override-pending-requests HTTP/1.1\r\n\
             Host: {host}\r\n\
             x-erpx-context-company: {company}\r\n\
             Accept: application/json\r\n\
             Content-Type: application/json\r\n\
             Connection: close\r\n\
             Content-Length: {length}\r\n\r\n\
             {body}",
            length = body.len(),
        )
    }

    #[tokio::test]
    async fn returns_the_owner_rows() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(Arc::new(Probe {
            seen: seen.clone(),
            rows: vec![row()],
        }))
        .await;
        let (status, body) = http(
            port,
            request(
                "acme.example.test",
                "company",
                "{\"companyId\":\"company\",\"actor\":{\"userId\":\"reviewer\",\"assignmentId\":\"a1\"}}",
            ),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(body["data"][0]["id"], "request:1");
        assert_eq!(body["data"][0]["version"], 7);
        assert_eq!(body["data"][0]["updated_at"], 200);
        assert_eq!(body["data"][0]["department_id"], serde_json::Value::Null);
        assert_eq!(*seen.lock().unwrap(), vec!["company".to_owned()]);
    }

    #[tokio::test]
    async fn missing_actor_fails_closed() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(Arc::new(Probe {
            seen: seen.clone(),
            rows: vec![row()],
        }))
        .await;
        let (status, body) = http(
            port,
            request("acme.example.test", "company", "{\"companyId\":\"company\"}"),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn wrong_host_fails_closed() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(Arc::new(Probe {
            seen: seen.clone(),
            rows: vec![row()],
        }))
        .await;
        let (status, body) = http(
            port,
            request("attacker.example.test", "company", "{\"companyId\":\"company\"}"),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn another_company_fails_closed() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(Arc::new(Probe {
            seen: seen.clone(),
            rows: vec![row()],
        }))
        .await;
        let (status, body) = http(
            port,
            request("acme.example.test", "company", "{\"companyId\":\"other\"}"),
        )
        .await;
        server.abort();
        assert_eq!(status, 422);
        assert_eq!(
            body["error"]["code"],
            "RECORDS_DEPARTMENT_OVERRIDE_PENDING_INVALID"
        );
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn invalid_body_fails_closed() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (port, server) = serve_probe(Arc::new(Probe {
            seen: seen.clone(),
            rows: vec![row()],
        }))
        .await;
        let malformed = http(
            port,
            request("acme.example.test", "company", "{\"companyId\":"),
        )
        .await;
        assert_eq!(malformed.0, 422);
        let empty = http(
            port,
            request("acme.example.test", "company", "{\"companyId\":\"\"}"),
        )
        .await;
        assert_eq!(empty.0, 422);
        server.abort();
        assert!(seen.lock().unwrap().is_empty());
    }

    #[test]
    fn configuration_requires_exact_distinct_holdings() {
        let probe = Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            rows: vec![row()],
        });
        assert!(router_with_reader(probe.clone(), vec![target()]).is_ok());
        assert!(router_with_reader(probe.clone(), vec![target(), target()]).is_err());
        assert!(router_with_reader(probe, vec![]).is_err());
    }
}
