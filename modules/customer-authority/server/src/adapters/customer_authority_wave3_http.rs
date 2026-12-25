//! Native axum command ingress for the Customer Authority wf3a13 write slice.
//! Typed kind, bounded positional values, one Idempotency-Key and exact
//! registered Holding Host/Origin for browser writes. Company-keyed variant is
//! a private-API route for callers without a browser WorkContext.
use crate::domain::customer_authority_wave3::{CustomerAuthorityWave3Statement, supported};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;
const KEY_HEADER: header::HeaderName = header::HeaderName::from_static("idempotency-key");
const MAX_VALUES: usize = 64;

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CustomerAuthorityWave3CommandBody {
    pub kind: String,
    pub values: Vec<Value>,
    #[serde(default)]
    pub now: i64,
}

pub type CustomerAuthorityWave3Future<'a> = Pin<
    Box<dyn Future<Output = Result<CustomerAuthorityWave3Statement, BusinessError>> + Send + 'a>,
>;

pub struct CustomerAuthorityWave3Request<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub values: &'a [Value],
    pub now: i64,
    pub key: &'a str,
}

pub type CustomerAuthorityWave3ExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<Value>, BusinessError>> + Send + 'a>>;

pub trait CustomerAuthorityWave3Backend: Send + Sync {
    fn statement<'a>(
        &'a self,
        request: CustomerAuthorityWave3Request<'a>,
    ) -> CustomerAuthorityWave3Future<'a>;

    fn execute_plan<'a>(
        &'a self,
        _request: CustomerAuthorityWave3Request<'a>,
    ) -> CustomerAuthorityWave3ExecuteFuture<'a> {
        Box::pin(async { Ok(None) })
    }
}

#[derive(Clone)]
pub struct CustomerAuthorityWave3Target {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn CustomerAuthorityWave3Backend>,
}

struct AppState {
    targets: BTreeMap<(String, String), CustomerAuthorityWave3Target>,
    company_targets: BTreeMap<String, Arc<dyn CustomerAuthorityWave3Backend>>,
    /// Single-Company deployments also resolve runtime-created Companies whose
    /// ids are not listed in the startup configuration.
    default_company: Option<Arc<dyn CustomerAuthorityWave3Backend>>,
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "CUSTOMER_AUTHORITY_WAVE3_REQUEST_INVALID",
        "Use one bounded Customer Authority write request.",
    )
}
fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn configuration_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "CUSTOMER_AUTHORITY_WAVE3_CONFIG_INVALID",
        "Use exact distinct registered targets.",
    )
}
fn unique_header(
    headers: &HeaderMap,
    name: header::HeaderName,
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
fn valid_origin(value: &str) -> bool {
    value.starts_with("https://")
        && value.chars().count() <= 512
        && !value
            .bytes()
            .any(|byte| matches!(byte, b' ' | b'<' | b'>' | b'\r' | b'\n'))
}
fn decode(bytes: &[u8]) -> Result<CustomerAuthorityWave3CommandBody, BusinessError> {
    let body: CustomerAuthorityWave3CommandBody =
        serde_json::from_slice(bytes).map_err(|_| invalid())?;
    if !supported(&body.kind) || body.values.is_empty() || body.values.len() > MAX_VALUES {
        return Err(invalid());
    }
    Ok(body)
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
fn success(value: Value) -> Response {
    let mut response = (StatusCode::OK, Json(serde_json::json!({"data": value}))).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, header::HeaderValue::from_static(value));
    }
    response
}
fn browser_target<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a CustomerAuthorityWave3Target, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?
        .split(':')
        .next()
        .unwrap_or_default()
        .to_owned();
    let target = state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(missing)?;
    match unique_header(headers, header::ORIGIN)? {
        Some(origin) if origin == target.origin => Ok(()),
        _ => Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the registered application origin.",
        )),
    }
    .map(|()| target)
}

async fn browser_write(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = browser_target(&state, &headers, &slug)?;
        let key = unique_header(&headers, KEY_HEADER.clone())?
            .filter(|value| !value.is_empty() && value.chars().count() <= 200)
            .ok_or_else(invalid)?;
        let command = decode(
            &to_bytes(request.into_body(), BODY_LIMIT)
                .await
                .map_err(|_| invalid())?,
        )?;
        let request = CustomerAuthorityWave3Request {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: &headers,
            kind: &command.kind,
            values: &command.values,
            now: command.now,
            key,
        };
        if let Some(value) = target.backend.execute_plan(request).await? {
            return Ok(value);
        }
        let statement = target
            .backend
            .statement(CustomerAuthorityWave3Request {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind: &command.kind,
                values: &command.values,
                now: command.now,
                key,
            })
            .await?;
        Ok(serde_json::to_value(statement).map_err(|_| invalid())?)
    }
    .await;
    match result {
        Ok(value) => success(value),
        Err(error) => error_response(error),
    }
}

async fn company_write(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let authenticated = unique_header(
            &headers,
            header::HeaderName::from_static("x-erpx-context-company"),
        )?
        .filter(|value| !value.is_empty())
        .ok_or_else(invalid)?;
        if authenticated != company_id.as_str() {
            Err::<(), BusinessError>(invalid())?;
        }
        let backend = state
            .company_targets
            .get(&company_id)
            .or(state.default_company.as_ref())
            .ok_or_else(missing)?;
        let key = unique_header(&headers, KEY_HEADER.clone())?
            .filter(|value| !value.is_empty() && value.chars().count() <= 200)
            .ok_or_else(invalid)?;
        let command = decode(
            &to_bytes(request.into_body(), BODY_LIMIT)
                .await
                .map_err(|_| invalid())?,
        )?;
        let request = CustomerAuthorityWave3Request {
            host: "",
            holding_slug: "",
            headers: &headers,
            kind: &command.kind,
            values: &command.values,
            now: command.now,
            key,
        };
        if let Some(value) = backend.execute_plan(request).await? {
            return Ok(value);
        }
        let statement = backend
            .statement(CustomerAuthorityWave3Request {
                host: "",
                holding_slug: "",
                headers: &headers,
                kind: &command.kind,
                values: &command.values,
                now: command.now,
                key,
            })
            .await?;
        Ok(serde_json::to_value(statement).map_err(|_| invalid())?)
    }
    .await;
    match result {
        Ok(value) => success(value),
        Err(error) => error_response(error),
    }
}

pub fn customer_authority_wave3_browser_router(
    targets: Vec<CustomerAuthorityWave3Target>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        let host = target.host.split(':').next().unwrap_or_default().to_owned();
        if host.is_empty()
            || target.holding_slug.is_empty()
            || !valid_origin(&target.origin)
            || configured
                .insert((host, target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/customer-authority/wave3-command",
            post(browser_write),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
            company_targets: BTreeMap::new(),
            default_company: None,
        })))
}

pub fn customer_authority_wave3_company_router(
    pairs: Vec<(String, Arc<dyn CustomerAuthorityWave3Backend>)>,
) -> Result<Router, BusinessError> {
    let mut company_targets = BTreeMap::new();
    for (company, backend) in pairs {
        if company.is_empty() || company_targets.insert(company, backend).is_some() {
            return Err(configuration_invalid());
        }
    }
    let default_company = if company_targets.len() == 1 {
        company_targets.values().next().cloned()
    } else {
        None
    };
    Ok(Router::new()
        .route(
            "/api/v1/companies/{company_id}/customer-authority/wave3-command",
            post(company_write),
        )
        .with_state(Arc::new(AppState {
            targets: BTreeMap::new(),
            company_targets,
            default_company,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configuration_rejects_invalid_targets() {
        let backend: Arc<dyn CustomerAuthorityWave3Backend> = Arc::new(FakeBackend);
        let target = CustomerAuthorityWave3Target {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        };
        assert!(customer_authority_wave3_browser_router(vec![target.clone()]).is_ok());
        let mut bad = target.clone();
        bad.origin = "http://acme.example.test".into();
        assert!(customer_authority_wave3_browser_router(vec![bad]).is_err());
    }

    struct FakeBackend;
    impl CustomerAuthorityWave3Backend for FakeBackend {
        fn statement<'a>(
            &'a self,
            _request: CustomerAuthorityWave3Request<'a>,
        ) -> CustomerAuthorityWave3Future<'a> {
            Box::pin(async {
                Ok(CustomerAuthorityWave3Statement {
                    sql: "UPDATE customer_access_bindings SET version=version+1".to_owned(),
                    values: vec![],
                })
            })
        }
    }

    struct ExecutingBackend {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
        statements: Arc<std::sync::Mutex<usize>>,
    }

    impl CustomerAuthorityWave3Backend for ExecutingBackend {
        fn statement<'a>(
            &'a self,
            _request: CustomerAuthorityWave3Request<'a>,
        ) -> CustomerAuthorityWave3Future<'a> {
            let statements = self.statements.clone();
            Box::pin(async move {
                *statements.lock().unwrap() += 1;
                Ok(CustomerAuthorityWave3Statement {
                    sql: "planned".to_owned(),
                    values: vec![],
                })
            })
        }

        fn execute_plan<'a>(
            &'a self,
            request: CustomerAuthorityWave3Request<'a>,
        ) -> CustomerAuthorityWave3ExecuteFuture<'a> {
            let seen = self.seen.clone();
            Box::pin(async move {
                seen.lock().unwrap().push(format!(
                    "{}|{}|{}|{}|{}|{}",
                    request.host,
                    request.holding_slug,
                    request.kind,
                    serde_json::to_string(request.values).unwrap(),
                    request.now,
                    request.key
                ));
                Ok(Some(serde_json::json!({
                    "sql": "INSERT INTO customer_access_events VALUES(?,?,?,?,?,?)",
                    "values": request.values,
                    "rowsAffected": 1
                })))
            })
        }
    }

    struct DenyingBackend {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
        statements: Arc<std::sync::Mutex<usize>>,
    }

    impl CustomerAuthorityWave3Backend for DenyingBackend {
        fn statement<'a>(
            &'a self,
            _request: CustomerAuthorityWave3Request<'a>,
        ) -> CustomerAuthorityWave3Future<'a> {
            let statements = self.statements.clone();
            Box::pin(async move {
                *statements.lock().unwrap() += 1;
                Ok(CustomerAuthorityWave3Statement {
                    sql: "planned".to_owned(),
                    values: vec![],
                })
            })
        }

        fn execute_plan<'a>(
            &'a self,
            _request: CustomerAuthorityWave3Request<'a>,
        ) -> CustomerAuthorityWave3ExecuteFuture<'a> {
            let seen = self.seen.clone();
            Box::pin(async move {
                seen.lock().unwrap().push("execute".to_owned());
                Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "WRITE_DENIED",
                    "Denied.",
                ))
            })
        }
    }

    fn wave3_router(backend: Arc<dyn CustomerAuthorityWave3Backend>) -> Router {
        customer_authority_wave3_browser_router(vec![CustomerAuthorityWave3Target {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }])
        .unwrap()
    }

    async fn post_wave3(router: Router, path: &str, host: &str, origin: &str) -> (u16, String) {
        post_wave3_as(router, path, host, origin, None).await
    }

    async fn post_wave3_as(
        router: Router,
        path: &str,
        host: &str,
        origin: &str,
        company: Option<&str>,
    ) -> (u16, String) {
        use erpx_platform_runtime_server::public::http_support::serve;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let body = "{\"kind\":\"portal_evidence_event\",\"values\":[1,2,3,4,5,6],\"now\":7}";
        let company_header = company
            .map(|value| format!("x-erpx-context-company: {value}\r\n"))
            .unwrap_or_default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let mut socket = tokio::net::TcpStream::connect(address).await.unwrap();
        socket
            .write_all(
                format!(
                    "POST {path} HTTP/1.1\r\nHost: {host}\r\nOrigin: {origin}\r\nContent-Type: application/json\r\n{company_header}Idempotency-Key: key-1\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .as_bytes(),
            )
            .await
            .unwrap();
        let mut bytes = Vec::new();
        socket.read_to_end(&mut bytes).await.unwrap();
        server.abort();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        (status, text)
    }

    #[tokio::test]
    async fn browser_write_executes_full_payload_without_planning() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let statements = Arc::new(std::sync::Mutex::new(0));
        let router = wave3_router(Arc::new(ExecutingBackend {
            seen: seen.clone(),
            statements: statements.clone(),
        }));
        let (status, text) = post_wave3(
            router.clone(),
            "/api/v1/holdings/acme/customer-authority/wave3-command",
            "acme.example.test",
            "https://acme.example.test",
        )
        .await;
        assert_eq!(status, 200, "{text}");
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        let value: Value = serde_json::from_str(body).unwrap();
        assert_eq!(value["data"]["rowsAffected"], serde_json::json!(1));
        assert_eq!(
            value["data"]["values"],
            serde_json::json!([1, 2, 3, 4, 5, 6])
        );
        assert!(
            value["data"]["sql"]
                .as_str()
                .is_some_and(|sql| sql.starts_with("INSERT INTO customer_access_events")),
            "{value}"
        );
        assert_eq!(*statements.lock().unwrap(), 0);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["acme.example.test|acme|portal_evidence_event|[1,2,3,4,5,6]|7|key-1"]
        );
        let (status, _) = post_wave3(
            router.clone(),
            "/api/v1/holdings/acme/customer-authority/wave3-command",
            "unknown.example.test",
            "https://acme.example.test",
        )
        .await;
        assert_eq!(status, 404);
        let (status, _) = post_wave3(
            router,
            "/api/v1/holdings/acme/customer-authority/wave3-command",
            "acme.example.test",
            "https://other.example.test",
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_eq!(*statements.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn company_write_executes_full_payload_without_planning() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let statements = Arc::new(std::sync::Mutex::new(0));
        let backend: Arc<dyn CustomerAuthorityWave3Backend> = Arc::new(ExecutingBackend {
            seen: seen.clone(),
            statements: statements.clone(),
        });
        let router =
            customer_authority_wave3_company_router(vec![("company-1".into(), backend)]).unwrap();
        let (status, text) = post_wave3_as(
            router,
            "/api/v1/companies/company-1/customer-authority/wave3-command",
            "127.0.0.1",
            "https://acme.example.test",
            Some("company-1"),
        )
        .await;
        assert_eq!(status, 200, "{text}");
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        let value: Value = serde_json::from_str(body).unwrap();
        assert_eq!(value["data"]["rowsAffected"], serde_json::json!(1));
        assert_eq!(*statements.lock().unwrap(), 0);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            ["||portal_evidence_event|[1,2,3,4,5,6]|7|key-1"]
        );
    }

    #[tokio::test]
    async fn company_write_rejects_uri_header_company_mismatch() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let statements = Arc::new(std::sync::Mutex::new(0));
        let backend: Arc<dyn CustomerAuthorityWave3Backend> = Arc::new(ExecutingBackend {
            seen: seen.clone(),
            statements: statements.clone(),
        });
        let router =
            customer_authority_wave3_company_router(vec![("company-1".into(), backend)]).unwrap();
        let (status, text) = post_wave3_as(
            router.clone(),
            "/api/v1/companies/company-1/customer-authority/wave3-command",
            "127.0.0.1",
            "https://acme.example.test",
            Some("company-2"),
        )
        .await;
        assert_eq!(status, 422, "{text}");
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        let value: Value = serde_json::from_str(body).unwrap();
        assert_eq!(
            value["error"]["code"],
            serde_json::json!("CUSTOMER_AUTHORITY_WAVE3_REQUEST_INVALID")
        );
        assert!(seen.lock().unwrap().is_empty());
        assert_eq!(*statements.lock().unwrap(), 0);
        let (status, text) = post_wave3_as(
            router.clone(),
            "/api/v1/companies/wrong-id/customer-authority/wave3-command",
            "127.0.0.1",
            "https://acme.example.test",
            Some("company-1"),
        )
        .await;
        assert_eq!(status, 422, "{text}");
        assert!(seen.lock().unwrap().is_empty());
        assert_eq!(*statements.lock().unwrap(), 0);
        let (status, _) = post_wave3_as(
            router.clone(),
            "/api/v1/companies/company-1/customer-authority/wave3-command",
            "127.0.0.1",
            "https://acme.example.test",
            None,
        )
        .await;
        assert_eq!(status, 422);
        assert!(seen.lock().unwrap().is_empty());
        assert_eq!(*statements.lock().unwrap(), 0);
        let (status, text) = post_wave3_as(
            router,
            "/api/v1/companies/company-1/customer-authority/wave3-command",
            "127.0.0.1",
            "https://acme.example.test",
            Some("company-1"),
        )
        .await;
        assert_eq!(status, 200, "{text}");
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_eq!(*statements.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn denied_write_fails_closed_without_planning() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let statements = Arc::new(std::sync::Mutex::new(0));
        let router = wave3_router(Arc::new(DenyingBackend {
            seen: seen.clone(),
            statements: statements.clone(),
        }));
        let (status, text) = post_wave3(
            router,
            "/api/v1/holdings/acme/customer-authority/wave3-command",
            "acme.example.test",
            "https://acme.example.test",
        )
        .await;
        assert_eq!(status, 403, "{text}");
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        let value: Value = serde_json::from_str(body).unwrap();
        assert_eq!(value["error"]["code"], serde_json::json!("WRITE_DENIED"));
        assert!(value["data"].is_null(), "{value}");
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_eq!(*statements.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn planning_backend_keeps_statement_reply() {
        let router = wave3_router(Arc::new(FakeBackend));
        let (status, text) = post_wave3(
            router,
            "/api/v1/holdings/acme/customer-authority/wave3-command",
            "acme.example.test",
            "https://acme.example.test",
        )
        .await;
        assert_eq!(status, 200, "{text}");
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        let value: Value = serde_json::from_str(body).unwrap();
        assert_eq!(
            value["data"]["sql"],
            serde_json::json!("UPDATE customer_access_bindings SET version=version+1")
        );
        assert!(value["data"].get("rowsAffected").is_none(), "{value}");
    }
}
