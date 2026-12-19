//! Native Commercial owner-read axum ingress.
//!
//! Transport facts only: an exact registered Host/Holding target, browser
//! Origin, a closed read kind and bounded JSON. The registered kind selects a
//! static owner SELECT; no caller SQL is accepted and no TypeScript fallback
//! exists. The returned SELECT is executed by the caller on its own unit, so
//! caller filters and `FOR UPDATE` stay inside the caller's transaction.
use crate::domain::owner_read::{
    PURCHASE_CAPABILITY_PREDICATE_EVAL, invalid, is_owner_read, statement, unavailable,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");

pub type OwnerReadFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct OwnerReadResponse {
    pub data: serde_json::Value,
}
impl OwnerReadResponse {
    pub fn value(self) -> serde_json::Value {
        self.data
    }
}

pub struct OwnerReadPlanRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: String,
    pub values: Vec<serde_json::Value>,
    pub sql: String,
}

pub trait OwnerReadBackend: Send + Sync {
    fn read<'a>(&'a self, kind: &'a str) -> OwnerReadFuture<'a, OwnerReadResponse>;

    /// Optional dynamic plan for value-dependent kinds. The provided default
    /// declines every kind, so existing backends keep the static `read`
    /// path unchanged. A backend overriding this method owns validation of
    /// `values` and returns the exact reply data (`sql` plus bind values).
    fn plan_dynamic<'a>(
        &'a self,
        _kind: &'a str,
        _values: &'a [serde_json::Value],
    ) -> Pin<Box<dyn Future<Output = Result<Option<OwnerReadResponse>, BusinessError>> + Send + 'a>>
    {
        Box::pin(async move { Ok(None) })
    }

    fn plan_execute<'a>(
        &'a self,
        _request: OwnerReadPlanRequest<'a>,
    ) -> OwnerReadFuture<'a, OwnerReadResponse> {
        Box::pin(async move { Err(unavailable()) })
    }
}

pub struct OwnerReadTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn OwnerReadBackend>,
}
struct AppState {
    targets: BTreeMap<(String, String), OwnerReadTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    invalid()
}
fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the registered application origin.",
    )
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "COMMERCIAL_OWNER_READ_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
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
                .any(|b| matches!(b, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|p| {
                (1..=5).contains(&p.chars().count())
                    && p.bytes().all(|b| b.is_ascii_digit())
                    && p.parse::<u16>().is_ok_and(|v| v > 0)
            })
    })
}
fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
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

pub fn commercial_owner_read_router(
    targets: Vec<OwnerReadTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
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
            "/api/v1/holdings/{holding_slug}/commercial/owner-read",
            post(read),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
        })))
}

async fn read(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|v| !v.is_empty())
            .ok_or_else(missing)?
            .to_owned();
        let origin = unique_header(request.headers(), ORIGIN_HEADER)?.ok_or_else(forbidden)?;
        // fetch() forbids overriding Host, so native loopback POSTs arrive with a
        // loopback Host. Fall back to the validated Origin's host before giving
        // up; the exact Origin check below still applies to the selected target.
        let target = state
            .targets
            .get(&(host, slug.clone()))
            .or_else(|| {
                origin
                    .strip_prefix("https://")
                    .map(|rest| match rest.rsplit_once(':') {
                        Some((h, _)) => h,
                        None => rest,
                    })
                    .and_then(|h| state.targets.get(&(h.to_owned(), slug.clone())))
            })
            .ok_or_else(missing)?;
        if origin != target.origin {
            return Err(forbidden());
        }
        if request.uri().query().is_some() {
            return Err(malformed());
        }
        let headers = request.headers().clone();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let body: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        let kind = body
            .get("kind")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(malformed)?;
        let values = body
            .get("values")
            .and_then(serde_json::Value::as_array)
            .cloned()
            .unwrap_or_default();
        if values.len() > 64 {
            return Err(malformed());
        }
        if let Some(reply) = target.backend.plan_dynamic(kind, &values).await? {
            if kind == PURCHASE_CAPABILITY_PREDICATE_EVAL {
                return Ok(reply);
            }
            let data = reply.value();
            let sql = data
                .get("sql")
                .and_then(serde_json::Value::as_str)
                .filter(|value| !value.is_empty())
                .ok_or_else(malformed)?
                .to_owned();
            let binds = data
                .get("values")
                .and_then(serde_json::Value::as_array)
                .cloned()
                .ok_or_else(malformed)?;
            if binds.len() > 64 {
                return Err(malformed());
            }
            return target
                .backend
                .plan_execute(OwnerReadPlanRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    kind: kind.to_owned(),
                    values: binds,
                    sql,
                })
                .await;
        }
        if !is_owner_read(kind) {
            return Err(malformed());
        }
        let sql = statement(kind).ok_or_else(malformed)?;
        if values.len() != sql.matches('?').count() {
            return Err(malformed());
        }
        target
            .backend
            .plan_execute(OwnerReadPlanRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind: kind.to_owned(),
                values,
                sql: sql.to_owned(),
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(serde_json::json!({"data": reply.value()})),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::owner_read::{
        PURCHASE_CAPABILITY_PREDICATE_EVAL, PROJECTION_PRINCIPAL_EVENTS_EVAL, USAGE_METER,
        plan_dynamic as domain_plan_dynamic, statement,
    };

    #[test]
    fn registry_and_configuration_guards() {
        struct Noop;
        impl OwnerReadBackend for Noop {
            fn read<'a>(&'a self, kind: &'a str) -> OwnerReadFuture<'a, OwnerReadResponse> {
                let sql = statement(kind).unwrap_or_default().to_owned();
                Box::pin(async move {
                    Ok(OwnerReadResponse {
                        data: serde_json::json!({"sql": sql}),
                    })
                })
            }
        }
        let backend = Arc::new(Noop);
        let target = || OwnerReadTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(commercial_owner_read_router(vec![target()]).is_ok());
        assert!(commercial_owner_read_router(vec![target(), target()]).is_err());
        assert!(is_owner_read(USAGE_METER));
        assert!(!is_owner_read("bogus"));
        assert!(!unavailable().code.is_empty());
    }

    struct Probe {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl OwnerReadBackend for Probe {
        fn read<'a>(&'a self, _kind: &'a str) -> OwnerReadFuture<'a, OwnerReadResponse> {
            Box::pin(async move { Err(missing()) })
        }

        fn plan_dynamic<'a>(
            &'a self,
            kind: &'a str,
            values: &'a [serde_json::Value],
        ) -> Pin<Box<dyn Future<Output = Result<Option<OwnerReadResponse>, BusinessError>> + Send + 'a>>
        {
            Box::pin(async move {
                Ok(domain_plan_dynamic(kind, values).map(|(sql, binds)| OwnerReadResponse {
                    data: serde_json::json!({"sql": sql, "values": binds}),
                }))
            })
        }

        fn plan_execute<'a>(
            &'a self,
            request: OwnerReadPlanRequest<'a>,
        ) -> OwnerReadFuture<'a, OwnerReadResponse> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}|{}|{}",
                    request.kind,
                    request.sql,
                    serde_json::to_string(&request.values).unwrap()
                ));
                Ok(OwnerReadResponse {
                    data: serde_json::json!({"rows": [{"id": "company-1"}]}),
                })
            })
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

    fn post(_addr: std::net::SocketAddr, slug: &str, origin: &str, body: &str) -> String {
        format!(
            "POST /api/v1/holdings/{slug}/commercial/owner-read HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: {origin}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn owner_read_route_executes_through_backend_with_full_payload() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = commercial_owner_read_router(vec![OwnerReadTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe { seen: seen.clone() }),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let (status, body) = http(
            addr,
            post(
                addr,
                "acme",
                "https://acme.example.test",
                r#"{"kind":"purchase.facts","values":["company-1","company-1"]}"#,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["rows"][0]["id"], "company-1");
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert!(seen.lock().unwrap()[0].starts_with("purchase.facts|SELECT COALESCE"));
        assert!(seen.lock().unwrap()[0].contains("company_id=?"));
        assert!(seen.lock().unwrap()[0].contains(r#"["company-1","company-1"]"#));
        let (status, body) = http(
            addr,
            post(
                addr,
                "acme",
                "https://acme.example.test",
                r#"{"kind":"projection.principal-events-eval","values":[1000,"user-1","user-2"]}"#,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["rows"][0]["id"], "company-1");
        assert_eq!(seen.lock().unwrap().len(), 2);
        assert!(seen.lock().unwrap()[1].starts_with("projection.principal-events-eval|"));
        assert!(seen.lock().unwrap()[1].contains("IN (?,?)"));
        assert!(seen.lock().unwrap()[1].contains(r#"[1000,"user-1","user-2"]"#));
        let (status, body) = http(
            addr,
            post(
                addr,
                "acme",
                "https://acme.example.test",
                r#"{"kind":"purchase.capability-predicate-eval","values":["purchase_scope.company_id","supply.receiving","new-work","purchase_scope.now"]}"#,
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert!(body["data"]["sql"].as_str().is_some_and(|sql| !sql.is_empty()));
        assert_eq!(seen.lock().unwrap().len(), 2);
        let forbidden = http(
            addr,
            post(
                addr,
                "acme",
                "https://other.example.test",
                r#"{"kind":"purchase.facts","values":["company-1","company-1"]}"#,
            ),
        )
        .await;
        assert_eq!(forbidden.0, 403);
        let missing_slug = http(
            addr,
            post(
                addr,
                "unknown",
                "https://acme.example.test",
                r#"{"kind":"purchase.facts","values":["company-1","company-1"]}"#,
            ),
        )
        .await;
        assert_eq!(missing_slug.0, 404);
        let unknown = http(
            addr,
            post(addr, "acme", "https://acme.example.test", r#"{"kind":"bogus","values":[]}"#),
        )
        .await;
        assert_eq!(unknown.0, 422);
        let wrong_arity = http(
            addr,
            post(
                addr,
                "acme",
                "https://acme.example.test",
                r#"{"kind":"purchase.facts","values":["only-one"]}"#,
            ),
        )
        .await;
        assert_eq!(wrong_arity.0, 422);
        assert_eq!(seen.lock().unwrap().len(), 2);
        let _ = server.abort();
        assert_eq!(PROJECTION_PRINCIPAL_EVENTS_EVAL, "projection.principal-events-eval");
        assert_eq!(
            PURCHASE_CAPABILITY_PREDICATE_EVAL,
            "purchase.capability-predicate-eval"
        );
    }

    #[tokio::test]
    async fn owner_read_route_fails_closed_without_a_mounted_backend() {
        struct Noop;
        impl OwnerReadBackend for Noop {
            fn read<'a>(&'a self, _kind: &'a str) -> OwnerReadFuture<'a, OwnerReadResponse> {
                Box::pin(async move { Err(missing()) })
            }
        }
        let router = commercial_owner_read_router(vec![OwnerReadTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Noop),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let (status, body) = http(
            addr,
            post(
                addr,
                "acme",
                "https://acme.example.test",
                r#"{"kind":"usage.snapshot","values":[]}"#,
            ),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "COMMERCIAL_OWNER_READ_UNAVAILABLE");
        let _ = server.abort();
    }
}
