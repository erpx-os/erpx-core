//! Owner-local axum ingress for
//! `GET .../people/organization/readiness` (`expenseRoute` branch).
//! Host/Holding targets and gateway context headers mirror the
//! retained catch-all GET branch; the retained arm sets no
//! `Cache-Control` header, so neither does this router. The
//! Organization department port is fail-closed until composition
//! binds it. No TypeScript fallback.

use super::application::{FailClosedOrgReadiness, OrgReadinessPort};
use super::domain::{
    configuration_invalid, invalid, readiness_kind, valid_id, valid_slug,
};
use super::postgres::PgOrgReadiness;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");

/// One exact registered browser origin/Holding pair.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OrgReadinessTarget {
    pub host: String,
    pub holding_slug: String,
}

#[derive(Clone)]
struct Pair {
    readiness: Arc<PgOrgReadiness>,
}

struct ReadsState {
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
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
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

fn required_id(headers: &HeaderMap, name: HeaderName) -> Result<String, BusinessError> {
    unique_header(headers, name)?
        .filter(|value| valid_id(value))
        .map(str::to_owned)
        .ok_or_else(invalid)
}

fn configure(
    entries: impl IntoIterator<Item = (OrgReadinessTarget, Pair)>,
) -> Result<BTreeMap<(String, String), Pair>, BusinessError> {
    let mut configured = BTreeMap::new();
    for (target, pair) in entries {
        if target.host.is_empty()
            || target.host.len() > 253
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), pair)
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
            "/api/v1/holdings/{holding_slug}/people/organization/readiness",
            get(readiness_handler),
        )
        .with_state(Arc::new(ReadsState {
            targets: configured,
        }))
}

/// Native router with one Pg owner reader per registered Holding
/// pool; the department port fails closed until composition binds it.
pub fn router(targets: Vec<(OrgReadinessTarget, DatabasePool)>) -> Result<Router, BusinessError> {
    router_with_ports_external(targets, Arc::new(FailClosedOrgReadiness))
}

/// Composition form: one owner pool per registered Holding target
/// plus the bound Organization department port.
pub fn router_with_ports_external(
    targets: Vec<(OrgReadinessTarget, DatabasePool)>,
    port: Arc<dyn OrgReadinessPort>,
) -> Result<Router, BusinessError> {
    Ok(finish(configure(targets.into_iter().map(
        |(target, pool)| {
            (
                target,
                Pair {
                    readiness: Arc::new(PgOrgReadiness::new(pool, port.clone())),
                },
            )
        },
    ))?))
}

fn pair<'a>(
    state: &'a ReadsState,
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

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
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

/// Retained `searchParams.get("kind")`: first occurrence wins.
fn query_kind(request: &Request) -> Option<String> {
    let query = request.uri().query()?;
    for pair in query.split('&') {
        let (raw_key, raw_value) = pair.split_once('=').unwrap_or((pair, ""));
        if percent_decode(raw_key) == "kind" {
            return Some(percent_decode(raw_value));
        }
    }
    None
}

async fn readiness_handler(
    State(state): State<Arc<ReadsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let pair = pair(&state, &headers, &slug)?.clone();
        let company_id = required_id(&headers, CONTEXT_COMPANY)?;
        let user_id = required_id(&headers, CONTEXT_USER)?;
        let kind = readiness_kind(query_kind(&request).as_deref());
        pair.readiness
            .readiness(&company_id, &user_id, kind, now_ms())
            .await
    }
    .await;
    match result {
        Ok(data) => Json(serde_json::json!({"data": data})).into_response(),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::{PoolLimits, connect_pool_lazy};
    use std::str::FromStr;

    fn test_pool() -> DatabasePool {
        let options = sqlx::postgres::PgConnectOptions::from_str(
            "postgres://erpx_test_admin@127.0.0.1:1/unused",
        )
        .unwrap();
        let config =
            erpx_platform_runtime_server::public::postgres::DatabaseConfig::from_options(options)
                .unwrap();
        connect_pool_lazy(&config, PoolLimits::default()).unwrap()
    }

    fn target() -> OrgReadinessTarget {
        OrgReadinessTarget {
            host: "acme.test".into(),
            holding_slug: "acme".into(),
        }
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

    fn get(host: &str, company: Option<&str>) -> String {
        let mut raw = format!(
            "GET /api/v1/holdings/acme/people/organization/readiness?kind=purchase HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\nx-erpx-context-user: user-1\r\n"
        );
        if let Some(value) = company {
            raw.push_str(&format!("x-erpx-context-company: {value}\r\n"));
        }
        raw.push_str("\r\n");
        raw
    }

    #[tokio::test]
    async fn gates_before_store_work() {
        let router = router(vec![(target(), test_pool())]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });

        // Unknown Holding target: plain 404.
        let (status, body) = http(addr, get("other.test", Some("acme-co"))).await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], serde_json::json!("NOT_FOUND"));

        // Missing Company context: validation failure before store work.
        let (status, body) = http(addr, get("acme.test", None)).await;
        assert_eq!(status, 422);
        assert_eq!(
            body["error"]["code"],
            serde_json::json!("PEOPLE_PAYROLL_ORG_READINESS_REQUEST_INVALID")
        );

        server.abort();
    }

    #[tokio::test]
    async fn targets_must_be_exact_and_distinct() {
        assert!(router(vec![(target(), test_pool())]).is_ok());
        assert!(router(vec![]).is_err());
        assert!(router(vec![(target(), test_pool()), (target(), test_pool())]).is_err());
    }
}
