//! Native axum ingress for the PMS workflow-compatible command ledger.
//!
//! Transport facts only: exact registered Holding host/origin, one bounded
//! Idempotency-Key and a validated command envelope. The ledger SQL and its
//! serializable unit belong to the owner crate; this router never accepts SQL,
//! opens a transaction or mints authority.
use crate::domain::pms_command::PmsCommandLedger;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type PmsCommandFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct PmsCommandRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub company_id: &'a str,
    pub user_id: &'a str,
    pub assignment_id: &'a str,
    pub authority_json: &'a str,
    pub headers: &'a HeaderMap,
    pub key: &'a CommandKey,
    pub command: &'a PmsCommandLedger,
}

pub trait PmsCommandBackend: Send + Sync {
    fn commit<'a>(
        &'a self,
        request: PmsCommandRequest<'a>,
    ) -> PmsCommandFuture<'a, serde_json::Value>;
}

pub struct PmsCommandTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn PmsCommandBackend>,
}

struct AppState {
    targets: BTreeMap<(String, String), PmsCommandTarget>,
    companies: BTreeMap<String, Arc<dyn PmsCommandBackend>>,
}

fn invalid() -> BusinessError {
    crate::domain::pms_command::invalid()
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PMS_COMMAND_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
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

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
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

fn bounded(data: serde_json::Value, context: serde_json::Value) -> Response {
    let mut response = (
        StatusCode::OK,
        Json(serde_json::json!({"data": data, "context": context})),
    )
        .into_response();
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

fn selector(headers: &HeaderMap, name: &'static str, max: usize) -> Result<String, BusinessError> {
    let value = unique_header(headers, HeaderName::from_static(name))?
        .ok_or_else(invalid)?
        .to_owned();
    if value.is_empty() || value.chars().count() > max || value.chars().any(char::is_control) {
        return Err(invalid());
    }
    Ok(value)
}

async fn body(request: Request) -> Result<PmsCommandLedger, BusinessError> {
    if request.uri().query().is_some() {
        return Err(invalid());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid())?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    PmsCommandLedger::parse(&value)
}

fn target<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a PmsCommandTarget, BusinessError> {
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
    if unique_header(headers, header::ORIGIN)? != Some(target.origin.as_str()) {
        return Err(origin_forbidden());
    }
    Ok(target)
}

fn command_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
    let key =
        unique_header(headers, HeaderName::from_static("idempotency-key"))?.ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Use a valid Idempotency-Key for this action.",
            )
        })?;
    CommandKey::new(key)
}

async fn commit(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let key = command_key(&headers)?;
        let command = body(request).await?;
        let company = selector(&headers, "x-erpx-context-company", 200)?;
        CompanyId::new(&company).map_err(|_| invalid())?;
        let user = selector(&headers, "x-erpx-actor-user", 200)?;
        let assignment = selector(&headers, "x-erpx-context-assignment", 200)?;
        let authority = unique_header(&headers, HeaderName::from_static("x-erpx-authority-json"))?
            .unwrap_or("{}")
            .to_owned();
        let data = target
            .backend
            .commit(PmsCommandRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                company_id: &company,
                user_id: &user,
                assignment_id: &assignment,
                authority_json: &authority,
                headers: &headers,
                key: &key,
                command: &command,
            })
            .await?;
        let context = serde_json::json!({
            "companyId": company,
            "userId": user,
            "assignmentId": assignment,
        });
        Ok::<_, BusinessError>(bounded(data, context))
    }
    .await;
    match result {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

async fn company_commit(
    State(state): State<Arc<AppState>>,
    Path(company): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let backend = state.companies.get(&company).ok_or_else(missing)?;
        let key = command_key(&headers)?;
        let command = body(request).await?;
        CompanyId::new(&company).map_err(|_| invalid())?;
        let user = match unique_header(&headers, HeaderName::from_static("x-erpx-actor-user"))? {
            None => "system:pms".to_owned(),
            Some(value)
                if !value.is_empty()
                    && value.chars().count() <= 200
                    && !value.chars().any(char::is_control) =>
            {
                value.to_owned()
            }
            Some(_) => return Err(invalid()),
        };
        let data = backend
            .commit(PmsCommandRequest {
                host: "",
                holding_slug: "",
                company_id: &company,
                user_id: &user,
                assignment_id: "system:pms",
                authority_json: "{}",
                headers: &headers,
                key: &key,
                command: &command,
            })
            .await?;
        Ok::<_, BusinessError>(bounded(
            data,
            serde_json::json!({"companyId": company, "userId": user, "system": true}),
        ))
    }
    .await;
    match result {
        Ok(response) => response,
        Err(error) => error_response(error),
    }
}

/// Build the browser-facing command-ledger router from exact targets.
pub fn pms_command_router(targets: Vec<PmsCommandTarget>) -> Result<Router, BusinessError> {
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
            "/api/v1/holdings/{holding_slug}/pms/command-ledger",
            post(commit),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
            companies: BTreeMap::new(),
        })))
}

/// Build the Company-keyed private router for workers without a browser actor.
pub fn pms_command_company_router(
    companies: Vec<(String, Arc<dyn PmsCommandBackend>)>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for (company, backend) in companies {
        if CompanyId::new(&company).is_err()
            || configured.insert(company.clone(), backend).is_some()
        {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/companies/{company_id}/pms/command-ledger",
            post(company_commit),
        )
        .with_state(Arc::new(AppState {
            targets: BTreeMap::new(),
            companies: configured,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Probe {
        seen: Mutex<Vec<String>>,
    }

    impl PmsCommandBackend for Probe {
        fn commit<'a>(
            &'a self,
            request: PmsCommandRequest<'a>,
        ) -> PmsCommandFuture<'a, serde_json::Value> {
            self.seen
                .lock()
                .unwrap()
                .push(request.command.operation.clone());
            Box::pin(async { Ok(json!({"id": "entry-1"})) })
        }
    }

    fn command() -> serde_json::Value {
        json!({
            "key": "pms-command-0003",
            "operation": "pms.charge.reverse",
            "recordId": "entry-1",
            "requestHash": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "version": 2,
            "result": {"id": "entry-1"},
            "userId": "user-1",
            "assignmentId": "assignment-1",
            "companyId": "company-1",
            "authority": {},
            "scope": {"companyId": "company-1"},
            "now": 1
        })
    }

    fn post_request(body: &str, host: &str, origin: &str, key: Option<&str>) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/pms/command-ledger")
            .header(header::HOST, host)
            .header(header::ORIGIN, origin)
            .header(header::CONTENT_TYPE, "application/json")
            .header("x-erpx-context-company", "company-1")
            .header("x-erpx-actor-user", "user-1")
            .header("x-erpx-context-assignment", "assignment-1");
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    fn state(probe: Arc<Probe>) -> Arc<AppState> {
        Arc::new(AppState {
            targets: [(
                ("acme.example.test".to_owned(), "acme".to_owned()),
                PmsCommandTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    origin: "https://acme.example.test".into(),
                    backend: probe,
                },
            )]
            .into_iter()
            .collect(),
            companies: BTreeMap::new(),
        })
    }

    #[tokio::test]
    async fn forwards_admitted_command_with_exact_target_and_key() {
        let probe = Arc::new(Probe::default());
        let response = commit(
            State(state(probe.clone())),
            Path("acme".into()),
            post_request(
                &command().to_string(),
                "acme.example.test",
                "https://acme.example.test",
                Some("pms-command-0003"),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(*probe.seen.lock().unwrap(), vec!["pms.charge.reverse"]);
    }

    #[tokio::test]
    async fn rejects_foreign_origin_and_missing_key_before_backend() {
        let probe = Arc::new(Probe::default());
        let response = commit(
            State(state(probe.clone())),
            Path("acme".into()),
            post_request(
                &command().to_string(),
                "acme.example.test",
                "https://evil.example.test",
                Some("pms-command-0003"),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let response = commit(
            State(state(probe.clone())),
            Path("acme".into()),
            post_request(
                &command().to_string(),
                "acme.example.test",
                "https://acme.example.test",
                None,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(probe.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn router_requires_distinct_exact_holdings() {
        let probe: Arc<dyn PmsCommandBackend> = Arc::new(Probe::default());
        let target = || PmsCommandTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: probe.clone(),
        };
        assert!(pms_command_router(vec![target()]).is_ok());
        assert!(pms_command_router(vec![target(), target()]).is_err());
        assert!(
            pms_command_router(vec![PmsCommandTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
    }

    struct ConflictProbe;

    impl PmsCommandBackend for ConflictProbe {
        fn commit<'a>(
            &'a self,
            _request: PmsCommandRequest<'a>,
        ) -> PmsCommandFuture<'a, serde_json::Value> {
            Box::pin(async { Err(crate::domain::pms_command::conflict()) })
        }
    }

    fn company_state(backend: Arc<dyn PmsCommandBackend>) -> Arc<AppState> {
        Arc::new(AppState {
            targets: BTreeMap::new(),
            companies: [("company-1".to_owned(), backend)].into_iter().collect(),
        })
    }

    fn company_request(body: &str, key: Option<&str>, user: Option<&str>) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .uri("/api/v1/companies/company-1/pms/command-ledger")
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        if let Some(user) = user {
            builder = builder.header("x-erpx-actor-user", user);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    async fn body_text(response: Response) -> String {
        String::from_utf8(
            to_bytes(response.into_body(), 64 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap()
    }

    #[tokio::test]
    async fn company_commit_success_exact_body_with_default_actor() {
        let probe = Arc::new(Probe::default());
        let response = company_commit(
            State(company_state(probe.clone())),
            Path("company-1".into()),
            company_request(&command().to_string(), Some("pms-command-0003"), None),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response
                .headers()
                .get(header::CACHE_CONTROL)
                .map(|value| value.to_str().unwrap()),
            Some("private, no-store")
        );
        assert_eq!(
            body_text(response).await,
            "{\"data\":{\"id\":\"entry-1\"},\"context\":{\"companyId\":\"company-1\",\"userId\":\"system:pms\",\"system\":true}}"
        );
        assert_eq!(*probe.seen.lock().unwrap(), vec!["pms.charge.reverse"]);
    }

    #[tokio::test]
    async fn company_commit_success_exact_body_with_named_actor() {
        let probe: Arc<dyn PmsCommandBackend> = Arc::new(Probe::default());
        let response = company_commit(
            State(company_state(probe)),
            Path("company-1".into()),
            company_request(
                &command().to_string(),
                Some("pms-command-0003"),
                Some("worker-1"),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            body_text(response).await,
            "{\"data\":{\"id\":\"entry-1\"},\"context\":{\"companyId\":\"company-1\",\"userId\":\"worker-1\",\"system\":true}}"
        );
    }

    #[tokio::test]
    async fn company_commit_errors_exact_body_before_backend() {
        let probe = Arc::new(Probe::default());
        let state = || company_state(probe.clone() as Arc<dyn PmsCommandBackend>);
        let response = company_commit(
            State(state()),
            Path("company-9".into()),
            company_request(&command().to_string(), Some("pms-command-0003"), None),
        )
        .await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        assert_eq!(
            body_text(response).await,
            "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}"
        );
        let response = company_commit(
            State(state()),
            Path("company-1".into()),
            company_request(&command().to_string(), None, None),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(response).await,
            "{\"error\":{\"code\":\"COMMAND_KEY_REQUIRED\",\"message\":\"Use a valid Idempotency-Key for this action.\"}}"
        );
        let response = company_commit(
            State(state()),
            Path("company-1".into()),
            company_request("not-json", Some("pms-command-0003"), None),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(response).await,
            "{\"error\":{\"code\":\"PMS_COMMAND_INVALID\",\"message\":\"Review the hotel command request.\"}}"
        );
        let duplicate = Request::builder()
            .method("POST")
            .uri("/api/v1/companies/company-1/pms/command-ledger")
            .header(header::CONTENT_TYPE, "application/json")
            .header("idempotency-key", "pms-command-0003")
            .header("x-erpx-actor-user", "worker-1")
            .header("x-erpx-actor-user", "worker-2")
            .body(Body::from(command().to_string()))
            .unwrap();
        let response = company_commit(State(state()), Path("company-1".into()), duplicate).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(response).await,
            "{\"error\":{\"code\":\"PMS_COMMAND_INVALID\",\"message\":\"Review the hotel command request.\"}}"
        );
        assert!(probe.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn company_commit_rejection_exact_body_pins() {
        let probe = Arc::new(Probe::default());
        let state = || company_state(probe.clone() as Arc<dyn PmsCommandBackend>);
        // Malformed-format key: TS validateKey parity (422 COMMAND_KEY_REQUIRED).
        let response = company_commit(
            State(state()),
            Path("company-1".into()),
            company_request(&command().to_string(), Some("bad"), None),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(response).await,
            "{\"error\":{\"code\":\"COMMAND_KEY_REQUIRED\",\"message\":\"Use a valid Idempotency-Key for this action.\"}}"
        );
        // Duplicate Idempotency-Key headers are a transport-invalid request.
        let duplicate_key = Request::builder()
            .method("POST")
            .uri("/api/v1/companies/company-1/pms/command-ledger")
            .header(header::CONTENT_TYPE, "application/json")
            .header("idempotency-key", "pms-command-0003")
            .header("idempotency-key", "pms-command-0004")
            .body(Body::from(command().to_string()))
            .unwrap();
        let response =
            company_commit(State(state()), Path("company-1".into()), duplicate_key).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(response).await,
            "{\"error\":{\"code\":\"PMS_COMMAND_INVALID\",\"message\":\"Review the hotel command request.\"}}"
        );
        // Empty actor header is invalid; only an absent header defaults.
        let response = company_commit(
            State(state()),
            Path("company-1".into()),
            company_request(&command().to_string(), Some("pms-command-0003"), Some("")),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(response).await,
            "{\"error\":{\"code\":\"PMS_COMMAND_INVALID\",\"message\":\"Review the hotel command request.\"}}"
        );
        // Query strings are not part of the command transport.
        let with_query = Request::builder()
            .method("POST")
            .uri("/api/v1/companies/company-1/pms/command-ledger?probe=1")
            .header(header::CONTENT_TYPE, "application/json")
            .header("idempotency-key", "pms-command-0003")
            .body(Body::from(command().to_string()))
            .unwrap();
        let response = company_commit(State(state()), Path("company-1".into()), with_query).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(response).await,
            "{\"error\":{\"code\":\"PMS_COMMAND_INVALID\",\"message\":\"Review the hotel command request.\"}}"
        );
        // Bodies over the 64 KiB transport bound never reach the backend.
        let oversized = "a".repeat(64 * 1024 + 1);
        let response = company_commit(
            State(state()),
            Path("company-1".into()),
            company_request(&oversized, Some("pms-command-0003"), None),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(response).await,
            "{\"error\":{\"code\":\"PMS_COMMAND_INVALID\",\"message\":\"Review the hotel command request.\"}}"
        );
        assert!(probe.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn company_commit_backend_conflict_exact_body() {
        let backend: Arc<dyn PmsCommandBackend> = Arc::new(ConflictProbe);
        let response = company_commit(
            State(company_state(backend)),
            Path("company-1".into()),
            company_request(&command().to_string(), Some("pms-command-0003"), None),
        )
        .await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(
            body_text(response).await,
            "{\"error\":{\"code\":\"IDEMPOTENCY_CONFLICT\",\"message\":\"This command key belongs to a different request.\"}}"
        );
    }

    #[test]
    fn company_router_requires_distinct_companies() {
        let backend: Arc<dyn PmsCommandBackend> = Arc::new(Probe::default());
        assert!(pms_command_company_router(vec![("company-1".into(), backend.clone())]).is_ok());
        assert!(
            pms_command_company_router(vec![
                ("company-1".into(), backend.clone()),
                ("company-1".into(), backend.clone()),
            ])
            .is_err()
        );
        assert!(pms_command_company_router(vec![("".into(), backend)]).is_err());
    }

    #[tokio::test]
    async fn holdings_commit_success_and_origin_exact_body() {
        let probe = Arc::new(Probe::default());
        let response = commit(
            State(state(probe.clone())),
            Path("acme".into()),
            post_request(
                &command().to_string(),
                "acme.example.test",
                "https://acme.example.test",
                Some("pms-command-0003"),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            body_text(response).await,
            "{\"data\":{\"id\":\"entry-1\"},\"context\":{\"companyId\":\"company-1\",\"userId\":\"user-1\",\"assignmentId\":\"assignment-1\"}}"
        );
        let response = commit(
            State(state(probe)),
            Path("acme".into()),
            post_request(
                &command().to_string(),
                "acme.example.test",
                "https://evil.example.test",
                Some("pms-command-0003"),
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert_eq!(
            body_text(response).await,
            "{\"error\":{\"code\":\"ORIGIN_FORBIDDEN\",\"message\":\"Use the application origin.\"}}"
        );
    }
}
