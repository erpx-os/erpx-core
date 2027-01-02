//! Owner-local axum ingress for the native Talent owner read (W1).
//!
//! One route executes one allow-listed read kind on one owner unit:
//! `POST /api/v1/holdings/{holding_slug}/talent/owner-read` with body
//! `{kind, values}` — a registered discriminator and positional scalar
//! binds, never SQL. The reply is `{data:{rows}}` with complete owner
//! rows; failures use the shared `{error:{code,message}}` envelope.
//! Target isolation is the registered Host/Holding pair, as on the
//! command-plan and evidence routes; the kind statements carry their
//! own assignment/company witnesses in the binds, so no gate headers
//! are minted or trusted here.

use crate::native_talent_owner_read::native_talent_owner_read::postgres::PgTalentOwnerRead;
use crate::native_talent_owner_read::application_native_talent_owner_read::{OwnerReadQuery, TalentOwnerRead};
use crate::native_talent_owner_read::domain_native_talent_owner_read::{OwnerReadActor, invalid};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;

const BODY_LIMIT: usize = 16 * 1024;
const MAX_VALUES: usize = 64;
const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_ACTOR: HeaderName = HeaderName::from_static("x-erpx-context-actor");
const CONTEXT_ASSIGNMENT: HeaderName = HeaderName::from_static("x-erpx-context-assignment");
const CONTEXT_ROLE: HeaderName = HeaderName::from_static("x-erpx-context-role");
const CONTEXT_BRANCH: HeaderName = HeaderName::from_static("x-erpx-context-branch");
const CONTEXT_DEPARTMENT: HeaderName = HeaderName::from_static("x-erpx-context-department");

/// Exact registered Holding target for this owner route.
pub struct TalentOwnerReadTarget {
    pub host: String,
    pub holding_slug: String,
}

struct TalentOwnerReadState {
    targets: BTreeMap<(String, String), Arc<dyn TalentOwnerRead>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "TALENT_OWNER_READ_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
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

fn assemble(
    targets: BTreeMap<(String, String), Arc<dyn TalentOwnerRead>>,
) -> Result<Router, BusinessError> {
    if targets.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/talent/owner-read",
            post(read_owner),
        )
        .with_state(Arc::new(TalentOwnerReadState { targets })))
}

/// Build from one owner pool shared by all targets.
pub fn router(
    pool: DatabasePool,
    targets: Vec<TalentOwnerReadTarget>,
) -> Result<Router, BusinessError> {
    router_for_holdings(
        targets
            .into_iter()
            .map(|target| (target, pool.clone()))
            .collect(),
    )
}

/// Build with one owner reader per target/pool, keyed by `(host, holding_slug)`.
pub fn router_for_holdings(
    targets: Vec<(TalentOwnerReadTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, pool) in targets {
        if target.host.is_empty() || !valid_slug(&target.holding_slug) {
            return Err(configuration_invalid());
        }
        let reader: Arc<dyn TalentOwnerRead> = Arc::new(PgTalentOwnerRead::new(pool));
        if configured
            .insert((target.host.clone(), target.holding_slug.clone()), reader)
            .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    assemble(configured)
}

/// Reader-injected variant used by unit tests and by a composition that
/// already owns the pooled reader instance. No TypeScript reader is
/// ever consulted.
pub fn router_with_reader(
    reader: Arc<dyn TalentOwnerRead>,
    targets: Vec<TalentOwnerReadTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    reader.clone(),
                )
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    assemble(configured)
}

fn resolve_target<'a>(
    state: &'a TalentOwnerReadState,
    slug: &str,
    headers: &HeaderMap,
) -> Result<&'a dyn TalentOwnerRead, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .map(|reader| reader.as_ref())
        .ok_or_else(missing)
}

async fn strict_body(request: Request) -> Result<Value, BusinessError> {
    let content_type = unique_header(request.headers(), header::CONTENT_TYPE)
        .ok()
        .flatten()
        .ok_or_else(invalid)?;
    if content_type.split(';').next().map(str::trim) != Some("application/json") {
        return Err(invalid());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid())?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if !value.is_object() {
        return Err(invalid());
    }
    Ok(value)
}

fn actor_from(headers: &HeaderMap) -> Result<OwnerReadActor, BusinessError> {
    let company = unique_header(headers, CONTEXT_COMPANY)?.ok_or_else(invalid)?;
    let actor = unique_header(headers, CONTEXT_ACTOR)?.ok_or_else(invalid)?;
    let assignment = unique_header(headers, CONTEXT_ASSIGNMENT)?.ok_or_else(invalid)?;
    let role = unique_header(headers, CONTEXT_ROLE)?.ok_or_else(invalid)?;
    OwnerReadActor::new(
        company,
        actor,
        assignment,
        role,
        unique_header(headers, CONTEXT_BRANCH)?,
        unique_header(headers, CONTEXT_DEPARTMENT)?,
    )
}

/// Strict `{kind, values}` body: no other field (in particular no
/// `guard`/`write` discriminator and no SQL key) is accepted.
fn body_query(body: &Value, headers: &HeaderMap) -> Result<OwnerReadQuery, BusinessError> {
    let object = body.as_object().ok_or_else(invalid)?;
    if object.len() != 2 || !object.contains_key("kind") || !object.contains_key("values") {
        return Err(invalid());
    }
    let kind = body
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    let values = body
        .get("values")
        .and_then(Value::as_array)
        .ok_or_else(invalid)?;
    if values.len() > MAX_VALUES {
        return Err(invalid());
    }
    OwnerReadQuery::with_actor(kind, values.clone(), actor_from(headers)?)
}

async fn read_owner(
    State(state): State<Arc<TalentOwnerReadState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let has_query = request.uri().query().is_some();
    let result = async {
        let reader = resolve_target(&state, &slug, &headers)?;
        if has_query {
            return Err(invalid());
        }
        let body = strict_body(request).await?;
        let query = body_query(&body, &headers)?;
        let rows = reader.owner_read(&query).await?;
        Ok::<_, BusinessError>(serde_json::json!({"data": {"rows": rows}}))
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
    use crate::native_talent_owner_read::application_native_talent_owner_read::OwnerReadFuture;
    use erpx_platform_runtime_server::public::http_support::serve;
    use serde_json::json;

    #[derive(Clone)]
    struct Probe;

    impl TalentOwnerRead for Probe {
        fn owner_read<'a>(&'a self, query: &'a OwnerReadQuery) -> OwnerReadFuture<'a, Vec<Value>> {
            let kind = query.kind.clone();
            let values = query.values.clone();
            Box::pin(async move {
                Ok(vec![json!({
                    "kind": kind,
                    "binds": values.len(),
                    "first": values.first().cloned().unwrap_or(Value::Null),
                })])
            })
        }
    }

    fn target() -> TalentOwnerReadTarget {
        TalentOwnerReadTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
        }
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
        (
            status,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        )
    }

    async fn serve_probe() -> (u16, tokio::task::JoinHandle<()>) {
        let router = router_with_reader(Arc::new(Probe), vec![target()]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        (addr.port(), server)
    }

    fn post(body: &str, host: &str) -> String {
        format!(
            "POST /api/v1/holdings/acme/talent/owner-read HTTP/1.1\r\n\
             Host: {host}\r\nAccept: application/json\r\nConnection: close\r\n\
             x-erpx-context-company: company-1\r\n\
             x-erpx-context-actor: user-1\r\n\
             x-erpx-context-assignment: assignment-1\r\n\
             x-erpx-context-role: role-1\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\n\r\n\
             {body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn owner_read_returns_rows_in_the_data_envelope() {
        let (port, server) = serve_probe().await;
        let body = "{\"kind\":\"talent_rd_assignment_version\",\"values\":\
            [\"assignment-1\",\"user-1\",\"company-1\",\"role-1\"]}";
        let (status, reply) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            post(body, "acme.example.test"),
        )
        .await;
        server.abort();
        assert_eq!(status, 200);
        assert_eq!(
            reply["data"]["rows"][0]["kind"],
            "talent_rd_assignment_version"
        );
        assert_eq!(reply["data"]["rows"][0]["binds"], 4);
        assert_eq!(reply["data"]["rows"][0]["first"], "assignment-1");
    }

    #[tokio::test]
    async fn unknown_kind_wrong_binds_and_extra_fields_fail_closed() {
        for body in [
            // Lock kinds stay caller-unit planned statements (W2).
            "{\"kind\":\"talent_rd_owner_source_locks\",\"values\":[]}",
            "{\"kind\":\"talent_gd_candidate_source_image_file\",\"values\":[]}",
            // Registered but not in the W1 allow-list.
            "{\"kind\":\"talent_rd_candidate_source_image\",\"values\":[\"c\",\"co\"]}",
            "{\"kind\":\"talent_rd_candidate_source_image_file\",\"values\":[\"c\",\"company-1\"]}",
            "{\"kind\":\"talent_rd_offer_source_image_file\",\"values\":[\"o\",\"company-1\",null,null,null,null]}",
            "{\"kind\":\"talent_rd_assignment_version\",\"values\":[\"assignment-1\",\"user-1\",\"company-2\",\"role-1\"]}",
            // Wrong bind count for an allow-listed kind.
            "{\"kind\":\"talent_rd_assignment_version\",\"values\":[\"assignment-1\"]}",
            // Composite/float binds are not scalar wire values.
            "{\"kind\":\"talent_rd_assignment_version\",\"values\":[\"a\",\"u\",\"c\",[\"r\"]]}",
            "{\"kind\":\"talent_rd_assignment_version\",\"values\":[\"a\",\"u\",\"c\",1.5]}",
            // No guard/write/SQL discriminators cross this route.
            "{\"kind\":\"talent_rd_assignment_version\",\"values\":[\"a\",\"u\",\"c\",\"r\"],\"guard\":true}",
            "{\"kind\":\"talent_rd_assignment_version\",\"values\":[\"a\",\"u\",\"c\",\"r\"],\"sql\":\"SELECT 1\"}",
            "{\"kind\":\"talent_rd_assignment_version\"}",
        ] {
            let (port, server) = serve_probe().await;
            let (status, reply) = http(
                std::net::SocketAddr::from(([127, 0, 0, 1], port)),
                post(body, "acme.example.test"),
            )
            .await;
            server.abort();
            assert_eq!(status, 422, "{body}");
            assert_eq!(
                reply["error"]["code"], "TALENT_OWNER_READ_INVALID",
                "{body}"
            );
        }
    }

    #[tokio::test]
    async fn wrong_host_fails_closed_as_not_found() {
        let (port, server) = serve_probe().await;
        let body = "{\"kind\":\"talent_rd_assignment_version\",\"values\":\
            [\"assignment-1\",\"user-1\",\"company-1\",\"role-1\"]}";
        let (status, reply) = http(
            std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            post(body, "attacker.example.test"),
        )
        .await;
        server.abort();
        assert_eq!(status, 404);
        assert_eq!(reply["error"]["code"], "NOT_FOUND");
    }

    #[tokio::test]
    async fn missing_actor_context_fails_closed() {
        let (port, server) = serve_probe().await;
        let body = "{\"kind\":\"talent_rd_assignment_version\",\"values\":\
            [\"assignment-1\",\"user-1\",\"company-1\",\"role-1\"]}";
        let raw = format!(
            "POST /api/v1/holdings/acme/talent/owner-read HTTP/1.1\r\n\
             Host: acme.example.test\r\nAccept: application/json\r\nConnection: close\r\n\
             Content-Type: application/json\r\nContent-Length: {}\r\n\r\n\
             {body}",
            body.len()
        );
        let (status, reply) = http(std::net::SocketAddr::from(([127, 0, 0, 1], port)), raw).await;
        server.abort();
        assert_eq!(status, 422);
        assert_eq!(reply["error"]["code"], "TALENT_OWNER_READ_INVALID");
    }

    #[test]
    fn configuration_requires_exact_distinct_holdings() {
        let probe = Arc::new(Probe);
        assert!(router_with_reader(probe.clone(), vec![target()]).is_ok());
        assert!(router_with_reader(probe.clone(), vec![target(), target()]).is_err());
        assert!(router_with_reader(probe, vec![]).is_err());
    }
}
