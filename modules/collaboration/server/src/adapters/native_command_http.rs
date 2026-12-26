//! Owner-local axum ingress for native Collaboration write commands.
//!
//! Transport facts only: exact registered Holding host/origin, one bounded
//! Idempotency-Key, a typed allow-listed command with a full-parity positional
//! payload and a bounded JSON body. Every kind and follow-up is admitted against
//! the Collaboration owner allow-list before the backend is called. The router
//! never opens a transaction, mints authority or holds caller SQL.
use crate::application::native_command::admit;
use crate::domain::native_command::NativeCommand;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type NativeCommandHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<NativeCommandHttpResponse, BusinessError>> + Send + 'a>>;

pub type NativeCommandHttpExecuteFuture<'a> = Pin<
    Box<dyn Future<Output = Result<Option<NativeCommandHttpResponse>, BusinessError>> + Send + 'a>,
>;

pub struct NativeCommandHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: &'a NativeCommand,
    pub key: &'a CommandKey,
}

#[derive(Clone, Debug)]
pub struct NativeCommandHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl NativeCommandHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned actor/authority/transaction adapter.
pub trait NativeCommandHttpBackend: Send + Sync {
    fn execute<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a>;

    fn execute_plan<'a>(
        &'a self,
        _request: NativeCommandHttpRequest<'a>,
    ) -> NativeCommandHttpExecuteFuture<'a> {
        Box::pin(async { Ok(None) })
    }

    /// Plan-only admission: validate and return the admitted statements
    /// (business family + receipt/audit/outbox ledger) without executing,
    /// for callers that already hold the transaction. The default refuses;
    /// backends opt in explicitly.
    fn plan<'a>(&'a self, _request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "COLLABORATION_NATIVE_PLAN_UNAVAILABLE",
                "This backend does not admit caller-transaction plans.",
            ))
        })
    }
}

#[derive(Clone)]
pub struct NativeCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn NativeCommandHttpBackend>,
}

struct AppState {
    targets: BTreeMap<(String, String), NativeCommandHttpTarget>,
    companies: BTreeMap<String, Arc<dyn NativeCommandHttpBackend>>,
}

fn invalid() -> BusinessError {
    crate::domain::native_command::invalid()
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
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
        "COLLABORATION_NATIVE_CONFIG_INVALID",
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
        let host = rest.rsplit_once(':').map_or(rest, |(host, _port)| host);
        !host.is_empty()
            && !host
                .bytes()
                .any(|b| matches!(b, b'/' | b'?' | b'#' | b'@' | b':'))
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

fn bounded(value: serde_json::Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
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

fn target<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a NativeCommandHttpTarget, BusinessError> {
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
    match unique_header(headers, ORIGIN_HEADER)? {
        Some(origin) if origin == target.origin => Ok(()),
        _ => Err(forbidden()),
    }
    .map(|()| target)
}

fn mutation_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
    unique_header(headers, KEY_HEADER)?
        .ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Use a valid Idempotency-Key for this action.",
            )
        })
        .and_then(CommandKey::new)
}

async fn bounded_body(request: Request) -> Result<NativeCommand, BusinessError> {
    if request.uri().query().is_some() {
        return Err(invalid());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid())?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if !value.is_object() {
        return Err(invalid());
    }
    let command = NativeCommand::parse(&value)?;
    // Admit the whole family before any backend I/O: unknown kinds or a wrong
    // bind arity can never reach the transaction.
    admit(&command)?;
    Ok(command)
}

async fn command(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let key = mutation_key(&headers)?;
        let command = bounded_body(request).await?;
        target
            .backend
            .execute(NativeCommandHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: &command,
                key: &key,
            })
            .await
            .map(|reply| reply.value())
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

async fn command_plan(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let key = mutation_key(&headers)?;
        let command = bounded_body(request).await?;
        let request = NativeCommandHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers: &headers,
            command: &command,
            key: &key,
        };
        if let Some(reply) = target.backend.execute_plan(request).await? {
            return Ok(reply.value());
        }
        target
            .backend
            .execute(NativeCommandHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: &command,
                key: &key,
            })
            .await
            .map(|reply| reply.value())
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

fn resolved_company_matches_path(headers: &HeaderMap, company_id: &str) -> Result<(), BusinessError> {
    match unique_header(headers, HeaderName::from_static("x-erpx-context-company"))? {
        Some(company) if company == company_id => Ok(()),
        Some(_) => Err(forbidden()),
        None => Ok(()),
    }
}

fn body_company_matches_path(command: &NativeCommand, company_id: &str) -> Result<(), BusinessError> {
    match command
        .authority
        .as_ref()
        .and_then(|value| value.get("companyId"))
        .and_then(serde_json::Value::as_str)
    {
        Some(company) if company != company_id => Err(forbidden()),
        _ => Ok(()),
    }
}

async fn company_command_plan(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let backend = state
            .companies
            .get(&company_id)
            .ok_or_else(missing)?
            .clone();
        let headers = request.headers().clone();
        resolved_company_matches_path(&headers, &company_id)?;
        let key = mutation_key(&headers)?;
        let command = bounded_body(request).await?;
        body_company_matches_path(&command, &company_id)?;
        let request = NativeCommandHttpRequest {
            host: "",
            holding_slug: "",
            headers: &headers,
            command: &command,
            key: &key,
        };
        if let Some(reply) = backend.execute_plan(request).await? {
            return Ok(reply.value());
        }
        backend
            .execute(NativeCommandHttpRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: &key,
            })
            .await
            .map(|reply| reply.value())
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

async fn company_command(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let backend = state
            .companies
            .get(&company_id)
            .ok_or_else(missing)?
            .clone();
        let headers = request.headers().clone();
        resolved_company_matches_path(&headers, &company_id)?;
        let key = mutation_key(&headers)?;
        let command = bounded_body(request).await?;
        body_company_matches_path(&command, &company_id)?;
        backend
            .execute(NativeCommandHttpRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: &key,
            })
            .await
            .map(|reply| reply.value())
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

/// Browser-facing router: exact registered Holding host/origin + one key.
pub fn native_command_router(
    targets: Vec<NativeCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        let host = target.host.split(':').next().unwrap_or_default().to_owned();
        if host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((host, target.holding_slug.clone()), target)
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
            "/api/v1/holdings/{holding_slug}/collaboration/native-command",
            post(command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/collaboration/native-command-plan",
            post(command_plan),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
            companies: BTreeMap::new(),
        })))
}

/// Private system router keyed by exact Company id.
pub fn native_command_company_router(
    pairs: Vec<(String, Arc<dyn NativeCommandHttpBackend>)>,
) -> Result<Router, BusinessError> {
    let mut companies = BTreeMap::new();
    for (company, backend) in pairs {
        if company.is_empty() || companies.insert(company, backend).is_some() {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/companies/{company_id}/collaboration/native-command",
            post(company_command),
        )
        .route(
            "/api/v1/companies/{company_id}/collaboration/native-command-plan",
            post(company_command_plan),
        )
        .with_state(Arc::new(AppState {
            targets: BTreeMap::new(),
            companies,
        })))
}

/// Ready mount function for the lead: one router for all registered Holdings.
pub fn collaboration_native_command_router(
    targets: Vec<(String, String, String, Arc<dyn NativeCommandHttpBackend>)>,
) -> Result<Router, BusinessError> {
    native_command_router(
        targets
            .into_iter()
            .map(|(host, slug, origin, backend)| NativeCommandHttpTarget {
                host,
                holding_slug: slug,
                origin,
                backend,
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{StatusCode as Code, body::Body};
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Probe {
        seen: Mutex<Vec<String>>,
    }

    impl NativeCommandHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            request: NativeCommandHttpRequest<'a>,
        ) -> NativeCommandHttpFuture<'a> {
            self.seen.lock().unwrap().push(request.command.kind.clone());
            Box::pin(async {
                Ok(NativeCommandHttpResponse {
                    data: json!({"id":"ok"}),
                    context: json!({"companyId":"c-1"}),
                })
            })
        }
    }

    fn post_request(body: &str, host: &str, origin: &str, key: Option<&str>) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/collaboration/native-command")
            .header(header::HOST, host)
            .header(header::ORIGIN, origin)
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(key) = key {
            builder = builder.header(KEY_HEADER, key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    #[tokio::test]
    async fn forwards_admitted_command_and_key() {
        let probe = Arc::new(Probe::default());
        let state = Arc::new(AppState {
            targets: [(
                ("acme.example.test".to_owned(), "acme".to_owned()),
                NativeCommandHttpTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    origin: "https://acme.example.test".into(),
                    backend: probe.clone(),
                },
            )]
            .into_iter()
            .collect(),
            companies: BTreeMap::new(),
        });
        let response = command(
            State(state),
            Path("acme".into()),
            post_request(
                &json!({"kind":"msg_room_insert","values":["a","b","c","d","e","f","g"]})
                    .to_string(),
                "acme.example.test",
                "https://acme.example.test",
                Some("collab-key-0001"),
            ),
        )
        .await;
        assert_eq!(response.status(), Code::OK);
        assert_eq!(*probe.seen.lock().unwrap(), vec!["msg_room_insert"]);
    }

    #[tokio::test]
    async fn rejects_unknown_kind_before_backend() {
        let probe = Arc::new(Probe::default());
        let state = Arc::new(AppState {
            targets: [(
                ("acme.example.test".to_owned(), "acme".to_owned()),
                NativeCommandHttpTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    origin: "https://acme.example.test".into(),
                    backend: probe.clone(),
                },
            )]
            .into_iter()
            .collect(),
            companies: BTreeMap::new(),
        });
        let response = command(
            State(state),
            Path("acme".into()),
            post_request(
                &json!({"kind":"not_real","values":["a"]}).to_string(),
                "acme.example.test",
                "https://acme.example.test",
                Some("collab-key-0002"),
            ),
        )
        .await;
        assert_eq!(response.status(), Code::UNPROCESSABLE_ENTITY);
        assert!(probe.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn requires_a_mutation_key() {
        let probe = Arc::new(Probe::default());
        let state = Arc::new(AppState {
            targets: [(
                ("acme.example.test".to_owned(), "acme".to_owned()),
                NativeCommandHttpTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    origin: "https://acme.example.test".into(),
                    backend: probe.clone(),
                },
            )]
            .into_iter()
            .collect(),
            companies: BTreeMap::new(),
        });
        let response = command(
            State(state),
            Path("acme".into()),
            post_request(
                &json!({"kind":"msg_room_insert","values":["a","b","c","d","e","f","g"]})
                    .to_string(),
                "acme.example.test",
                "https://acme.example.test",
                None,
            ),
        )
        .await;
        assert_eq!(response.status(), Code::UNPROCESSABLE_ENTITY);
        assert!(probe.seen.lock().unwrap().is_empty());
    }

    struct PlanProbe {
        seen: Mutex<Vec<String>>,
    }

    impl NativeCommandHttpBackend for PlanProbe {
        fn execute<'a>(
            &'a self,
            request: NativeCommandHttpRequest<'a>,
        ) -> NativeCommandHttpFuture<'a> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("execute:{}", request.command.kind));
            Box::pin(async {
                Ok(NativeCommandHttpResponse {
                    data: json!({"id":"ok"}),
                    context: json!({"companyId":"c-1"}),
                })
            })
        }

        fn plan<'a>(
            &'a self,
            request: NativeCommandHttpRequest<'a>,
        ) -> NativeCommandHttpFuture<'a> {
            self.seen
                .lock()
                .unwrap()
                .push(format!("plan:{}", request.command.kind));
            Box::pin(async {
                Ok(NativeCommandHttpResponse {
                    data: json!({
                        "statements": [{"sql": "SELECT ?", "values": ["a"]}],
                        "receiptIndex": 0,
                        "result": {"id": "ok"},
                    }),
                    context: json!({"companyId": "c-1"}),
                })
            })
        }
    }

    fn holding_state(backend: Arc<dyn NativeCommandHttpBackend>) -> Arc<AppState> {
        Arc::new(AppState {
            targets: [(
                ("acme.example.test".to_owned(), "acme".to_owned()),
                NativeCommandHttpTarget {
                    host: "acme.example.test".into(),
                    holding_slug: "acme".into(),
                    origin: "https://acme.example.test".into(),
                    backend,
                },
            )]
            .into_iter()
            .collect(),
            companies: BTreeMap::new(),
        })
    }

    fn company_state(backend: Arc<dyn NativeCommandHttpBackend>) -> Arc<AppState> {
        Arc::new(AppState {
            targets: BTreeMap::new(),
            companies: [("company-1".to_owned(), backend)].into_iter().collect(),
        })
    }

    async fn body_text(response: Response) -> String {
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        String::from_utf8(bytes.to_vec()).unwrap()
    }

    fn header_text(response: &Response, name: HeaderName) -> &str {
        response.headers().get(name).unwrap().to_str().unwrap()
    }

    const INVALID_BODY: &str = "{\"error\":{\"code\":\"COLLABORATION_NATIVE_COMMAND_INVALID\",\"message\":\"Use one bounded native Collaboration command.\"}}";
    const KEY_REQUIRED_BODY: &str = "{\"error\":{\"code\":\"COMMAND_KEY_REQUIRED\",\"message\":\"Use a valid Idempotency-Key for this action.\"}}";
    const NOT_FOUND_BODY: &str = "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}";

    #[tokio::test]
    async fn success_exact_bytes_and_headers() {
        let probe = Arc::new(Probe::default());
        let response = command(
            State(holding_state(probe.clone())),
            Path("acme".into()),
            post_request(
                &json!({"kind":"msg_room_insert","values":["a","b","c","d","e","f","g"]})
                    .to_string(),
                "acme.example.test",
                "https://acme.example.test",
                Some("collab-key-0001"),
            ),
        )
        .await;
        assert_eq!(response.status(), Code::OK);
        assert_eq!(
            header_text(&response, header::CONTENT_TYPE),
            "application/json"
        );
        assert_eq!(
            header_text(&response, header::CACHE_CONTROL),
            "private, no-store"
        );
        assert_eq!(
            header_text(&response, header::REFERRER_POLICY),
            "no-referrer"
        );
        assert_eq!(
            header_text(&response, header::X_CONTENT_TYPE_OPTIONS),
            "nosniff"
        );
        assert_eq!(
            body_text(response).await,
            "{\"context\":{\"companyId\":\"c-1\"},\"data\":{\"id\":\"ok\"}}"
        );
    }

    #[tokio::test]
    async fn missing_and_short_key_exact_error_bytes() {
        for key in [None, Some("short7")] {
            let probe = Arc::new(Probe::default());
            let response = command(
                State(holding_state(probe.clone())),
                Path("acme".into()),
                post_request(
                    &json!({"kind":"msg_room_insert","values":["a","b","c","d","e","f","g"]})
                        .to_string(),
                    "acme.example.test",
                    "https://acme.example.test",
                    key,
                ),
            )
            .await;
            assert_eq!(response.status(), Code::UNPROCESSABLE_ENTITY);
            assert_eq!(body_text(response).await, KEY_REQUIRED_BODY);
            assert!(probe.seen.lock().unwrap().is_empty());
        }
    }

    #[tokio::test]
    async fn wrong_origin_exact_error_bytes() {
        let probe = Arc::new(Probe::default());
        let response = command(
            State(holding_state(probe.clone())),
            Path("acme".into()),
            post_request(
                &json!({"kind":"msg_room_insert","values":["a","b","c","d","e","f","g"]})
                    .to_string(),
                "acme.example.test",
                "https://evil.example.test",
                Some("collab-key-0001"),
            ),
        )
        .await;
        assert_eq!(response.status(), Code::FORBIDDEN);
        assert_eq!(
            body_text(response).await,
            "{\"error\":{\"code\":\"ORIGIN_FORBIDDEN\",\"message\":\"Use the registered application origin.\"}}"
        );
        assert!(probe.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn unknown_holding_exact_error_bytes() {
        let probe = Arc::new(Probe::default());
        let response = command(
            State(holding_state(probe.clone())),
            Path("other".into()),
            post_request(
                &json!({"kind":"msg_room_insert","values":["a","b","c","d","e","f","g"]})
                    .to_string(),
                "acme.example.test",
                "https://acme.example.test",
                Some("collab-key-0001"),
            ),
        )
        .await;
        assert_eq!(response.status(), Code::NOT_FOUND);
        assert_eq!(body_text(response).await, NOT_FOUND_BODY);
        assert!(probe.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn duplicate_key_header_rejected_exact() {
        let probe = Arc::new(Probe::default());
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/collaboration/native-command")
            .header(header::HOST, "acme.example.test")
            .header(header::ORIGIN, "https://acme.example.test")
            .header(header::CONTENT_TYPE, "application/json")
            .header(KEY_HEADER, "collab-key-0001")
            .header(KEY_HEADER, "collab-key-0002")
            .body(Body::from(
                json!({"kind":"msg_room_insert","values":["a","b","c","d","e","f","g"]})
                    .to_string(),
            ))
            .unwrap();
        let response = command(
            State(holding_state(probe.clone())),
            Path("acme".into()),
            request,
        )
        .await;
        assert_eq!(response.status(), Code::UNPROCESSABLE_ENTITY);
        assert_eq!(body_text(response).await, INVALID_BODY);
        assert!(probe.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn query_string_rejected_exact() {
        let probe = Arc::new(Probe::default());
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/collaboration/native-command?probe=1")
            .header(header::HOST, "acme.example.test")
            .header(header::ORIGIN, "https://acme.example.test")
            .header(header::CONTENT_TYPE, "application/json")
            .header(KEY_HEADER, "collab-key-0001")
            .body(Body::from(
                json!({"kind":"msg_room_insert","values":["a","b","c","d","e","f","g"]})
                    .to_string(),
            ))
            .unwrap();
        let response = command(
            State(holding_state(probe.clone())),
            Path("acme".into()),
            request,
        )
        .await;
        assert_eq!(response.status(), Code::UNPROCESSABLE_ENTITY);
        assert_eq!(body_text(response).await, INVALID_BODY);
        assert!(probe.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn large_payload_within_domain_caps_admitted() {
        let probe = Arc::new(Probe::default());
        let values: Vec<serde_json::Value> = vec![json!("a".repeat(15_000)); 7];
        let body = json!({"kind":"msg_room_insert","values":values}).to_string();
        assert!(body.len() > 64 * 1024 && body.len() < 256 * 1024);
        let response = command(
            State(holding_state(probe.clone())),
            Path("acme".into()),
            post_request(
                &body,
                "acme.example.test",
                "https://acme.example.test",
                Some("collab-key-0001"),
            ),
        )
        .await;
        assert_eq!(response.status(), Code::OK);
        assert_eq!(*probe.seen.lock().unwrap(), vec!["msg_room_insert"]);
    }

    #[tokio::test]
    async fn oversized_body_rejected_exact() {
        let probe = Arc::new(Probe::default());
        let response = command(
            State(holding_state(probe.clone())),
            Path("acme".into()),
            post_request(
                &"a".repeat(300_000),
                "acme.example.test",
                "https://acme.example.test",
                Some("collab-key-0001"),
            ),
        )
        .await;
        assert_eq!(response.status(), Code::UNPROCESSABLE_ENTITY);
        assert_eq!(body_text(response).await, INVALID_BODY);
        assert!(probe.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn plan_route_without_executor_executes_exact() {
        let probe = Arc::new(Probe::default());
        let response = command_plan(
            State(holding_state(probe.clone())),
            Path("acme".into()),
            post_request(
                &json!({"kind":"msg_room_insert","values":["a","b","c","d","e","f","g"]})
                    .to_string(),
                "acme.example.test",
                "https://acme.example.test",
                Some("collab-key-0001"),
            ),
        )
        .await;
        assert_eq!(response.status(), Code::OK);
        assert_eq!(
            body_text(response).await,
            "{\"context\":{\"companyId\":\"c-1\"},\"data\":{\"id\":\"ok\"}}"
        );
        assert_eq!(*probe.seen.lock().unwrap(), vec!["msg_room_insert"]);
    }

    #[tokio::test]
    async fn plan_route_executes_instead_of_planning_exact_envelope() {
        let probe = Arc::new(PlanProbe {
            seen: Mutex::new(Vec::new()),
        });
        let response = command_plan(
            State(holding_state(probe.clone())),
            Path("acme".into()),
            post_request(
                &json!({"kind":"msg_room_insert","values":["a","b","c","d","e","f","g"]})
                    .to_string(),
                "acme.example.test",
                "https://acme.example.test",
                Some("collab-key-0001"),
            ),
        )
        .await;
        assert_eq!(response.status(), Code::OK);
        assert_eq!(
            header_text(&response, header::CONTENT_TYPE),
            "application/json"
        );
        assert_eq!(
            body_text(response).await,
            "{\"context\":{\"companyId\":\"c-1\"},\"data\":{\"id\":\"ok\"}}"
        );
        assert_eq!(
            *probe.seen.lock().unwrap(),
            vec!["execute:msg_room_insert"]
        );
    }

    fn configured(
        host: &str,
        slug: &str,
        origin: &str,
        backend: Arc<dyn NativeCommandHttpBackend>,
    ) -> NativeCommandHttpTarget {
        NativeCommandHttpTarget {
            host: host.into(),
            holding_slug: slug.into(),
            origin: origin.into(),
            backend,
        }
    }

    fn expect_config_invalid(result: Result<Router, BusinessError>) {
        match result {
            Ok(_) => panic!("router construction must fail closed"),
            Err(error) => {
                assert_eq!(error.code, "COLLABORATION_NATIVE_CONFIG_INVALID");
                assert_eq!(
                    error.message,
                    "Use exact distinct registered Holding targets."
                );
            }
        }
    }

    #[test]
    fn router_config_rejections() {
        let probe = Arc::new(Probe::default());
        expect_config_invalid(native_command_router(Vec::new()));
        for origin in [
            "http://acme.example.test",
            "https://",
            "https://acme.example.test/path",
            "https://acme.example.test?x=1",
            "https://acme.example.test#frag",
            "https://user@acme.example.test",
            "https://:8443",
        ] {
            expect_config_invalid(native_command_router(vec![configured(
                "acme.example.test",
                "acme",
                origin,
                probe.clone(),
            )]));
        }
        expect_config_invalid(native_command_router(vec![configured(
            "acme.example.test",
            "Bad Slug",
            "https://acme.example.test",
            probe.clone(),
        )]));
        expect_config_invalid(native_command_router(vec![configured(
            "",
            "acme",
            "https://acme.example.test",
            probe.clone(),
        )]));
        expect_config_invalid(native_command_router(vec![
            configured(
                "acme.example.test",
                "acme",
                "https://acme.example.test",
                probe.clone(),
            ),
            configured(
                "acme.example.test:8443",
                "acme",
                "https://acme.example.test:8443",
                probe.clone(),
            ),
        ]));
        assert!(
            native_command_router(vec![configured(
                "acme.example.test:8443",
                "acme",
                "https://acme.example.test:8443",
                probe,
            )])
            .is_ok()
        );
    }

    #[test]
    fn company_router_config_rejections() {
        let probe = Arc::new(Probe::default());
        expect_config_invalid(native_command_company_router(vec![
            ("company-1".into(), probe.clone()),
            ("company-1".into(), probe.clone()),
        ]));
        expect_config_invalid(native_command_company_router(vec![("".into(), probe)]));
    }

    #[tokio::test]
    async fn company_command_forwards_and_unknown_404() {
        let probe = Arc::new(Probe::default());
        let response = company_command(
            State(company_state(probe.clone())),
            Path("company-1".into()),
            post_request(
                &json!({"kind":"msg_room_insert","values":["a","b","c","d","e","f","g"]})
                    .to_string(),
                "unused.example.test",
                "https://unused.example.test",
                Some("collab-key-0001"),
            ),
        )
        .await;
        assert_eq!(response.status(), Code::OK);
        assert_eq!(*probe.seen.lock().unwrap(), vec!["msg_room_insert"]);

        let missing = company_command(
            State(company_state(probe.clone())),
            Path("missing".into()),
            post_request(
                &json!({"kind":"msg_room_insert","values":["a","b","c","d","e","f","g"]})
                    .to_string(),
                "unused.example.test",
                "https://unused.example.test",
                Some("collab-key-0001"),
            ),
        )
        .await;
        assert_eq!(missing.status(), Code::NOT_FOUND);
        assert_eq!(body_text(missing).await, NOT_FOUND_BODY);
    }

    #[tokio::test]
    async fn company_command_rejects_mismatched_context_company() {
        let probe = Arc::new(Probe::default());
        let builder = Request::builder()
            .method("POST")
            .uri("/api/v1/companies/company-1/collaboration/native-command")
            .header(header::HOST, "unused.example.test")
            .header(header::ORIGIN, "https://unused.example.test")
            .header(header::CONTENT_TYPE, "application/json")
            .header(KEY_HEADER, "collab-key-0001")
            .header("x-erpx-context-company", "company-2");
        let request = builder
            .body(Body::from(
                json!({"kind":"msg_room_insert","values":["a","b","c","d","e","f","g"]}).to_string(),
            ))
            .unwrap();
        let response = company_command(
            State(company_state(probe.clone())),
            Path("company-1".into()),
            request,
        )
        .await;
        assert_eq!(response.status(), Code::FORBIDDEN);
        assert!(probe.seen.lock().unwrap().is_empty());
    }

    struct ExecutingProbe {
        seen: Mutex<Vec<String>>,
        planned: Mutex<usize>,
        deny: Mutex<bool>,
    }

    impl ExecutingProbe {
        fn new() -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                planned: Mutex::new(0),
                deny: Mutex::new(false),
            }
        }
    }

    impl NativeCommandHttpBackend for ExecutingProbe {
        fn execute<'a>(
            &'a self,
            _request: NativeCommandHttpRequest<'a>,
        ) -> NativeCommandHttpFuture<'a> {
            Box::pin(async {
                Ok(NativeCommandHttpResponse {
                    data: json!({"id": "ok"}),
                    context: json!({"companyId": "c-1"}),
                })
            })
        }

        fn execute_plan<'a>(
            &'a self,
            request: NativeCommandHttpRequest<'a>,
        ) -> NativeCommandHttpExecuteFuture<'a> {
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.command.kind,
                serde_json::to_string(&request.command.values).unwrap(),
                request.key.as_str()
            ));
            let deny = *self.deny.lock().unwrap();
            Box::pin(async move {
                if deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    ));
                }
                Ok(Some(NativeCommandHttpResponse {
                    data: json!({"executed": true, "rows": 1, "id": "ok"}),
                    context: json!({"companyId": "c-1"}),
                }))
            })
        }

        fn plan<'a>(
            &'a self,
            _request: NativeCommandHttpRequest<'a>,
        ) -> NativeCommandHttpFuture<'a> {
            *self.planned.lock().unwrap() += 1;
            Box::pin(async {
                Ok(NativeCommandHttpResponse {
                    data: json!({"statements": []}),
                    context: json!({"companyId": "c-1"}),
                })
            })
        }
    }

    #[tokio::test]
    async fn command_plan_executes_with_full_payload_before_planning() {
        let probe = Arc::new(ExecutingProbe::new());
        let state = holding_state(probe.clone() as Arc<dyn NativeCommandHttpBackend>);
        let body = json!({"kind": "msg_room_insert", "values": ["a", "b", "c", "d", "e", "f", "g"]})
            .to_string();
        let response = command_plan(
            State(state.clone()),
            Path("acme".into()),
            post_request(
                &body,
                "acme.example.test",
                "https://acme.example.test",
                Some("collab-key-0001"),
            ),
        )
        .await;
        assert_eq!(response.status(), Code::OK);
        let text = body_text(response).await;
        let value: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["data"]["executed"], json!(true));
        assert_eq!(value["data"]["rows"], json!(1));
        assert_eq!(
            probe.seen.lock().unwrap().as_slice(),
            ["acme.example.test|acme|msg_room_insert|[\"a\",\"b\",\"c\",\"d\",\"e\",\"f\",\"g\"]|collab-key-0001"]
        );
        assert_eq!(*probe.planned.lock().unwrap(), 0);
        let missing = command_plan(
            State(state.clone()),
            Path("unknown".into()),
            post_request(
                &body,
                "acme.example.test",
                "https://acme.example.test",
                Some("collab-key-0001"),
            ),
        )
        .await;
        assert_eq!(missing.status(), Code::NOT_FOUND);
        assert_eq!(body_text(missing).await, NOT_FOUND_BODY);
        let forbidden = command_plan(
            State(state.clone()),
            Path("acme".into()),
            post_request(
                &body,
                "acme.example.test",
                "https://evil.test",
                Some("collab-key-0001"),
            ),
        )
        .await;
        assert_eq!(forbidden.status(), Code::FORBIDDEN);
        let invalid = command_plan(
            State(state),
            Path("acme".into()),
            post_request(
                r#"{"kind":"not_a_real_kind","values":[1]}"#,
                "acme.example.test",
                "https://acme.example.test",
                Some("collab-key-0001"),
            ),
        )
        .await;
        assert_eq!(invalid.status(), Code::UNPROCESSABLE_ENTITY);
        assert_eq!(probe.seen.lock().unwrap().len(), 1);
        assert_eq!(*probe.planned.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn command_plan_execution_denial_fails_closed_without_planning() {
        let probe = Arc::new(ExecutingProbe::new());
        *probe.deny.lock().unwrap() = true;
        let state = holding_state(probe.clone() as Arc<dyn NativeCommandHttpBackend>);
        let body = json!({"kind": "msg_room_insert", "values": ["a", "b", "c", "d", "e", "f", "g"]})
            .to_string();
        let response = command_plan(
            State(state),
            Path("acme".into()),
            post_request(
                &body,
                "acme.example.test",
                "https://acme.example.test",
                Some("collab-key-0001"),
            ),
        )
        .await;
        assert_eq!(response.status(), Code::FORBIDDEN);
        let value: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
        assert_eq!(value["error"]["code"], json!("PLAN_DENIED"));
        assert_eq!(*probe.planned.lock().unwrap(), 0);
    }

    #[tokio::test]
    async fn command_plan_without_executor_executes_via_backend() {
        let probe = Arc::new(Probe::default());
        let state = holding_state(probe.clone() as Arc<dyn NativeCommandHttpBackend>);
        let body = json!({"kind": "msg_room_insert", "values": ["a", "b", "c", "d", "e", "f", "g"]})
            .to_string();
        let response = command_plan(
            State(state),
            Path("acme".into()),
            post_request(
                &body,
                "acme.example.test",
                "https://acme.example.test",
                Some("collab-key-0001"),
            ),
        )
        .await;
        assert_eq!(response.status(), Code::OK);
        let value: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
        assert_eq!(value["data"]["id"], json!("ok"));
        assert_eq!(*probe.seen.lock().unwrap(), vec!["msg_room_insert"]);
    }

    #[tokio::test]
    async fn company_command_plan_without_executor_executes_and_miss_is_not_found() {
        let probe = Arc::new(Probe::default());
        let state = company_state(probe.clone() as Arc<dyn NativeCommandHttpBackend>);
        let body = json!({"kind": "msg_room_insert", "values": ["a", "b", "c", "d", "e", "f", "g"]})
            .to_string();
        let missing = company_command_plan(
            State(state.clone()),
            Path("unknown-company".into()),
            post_request(
                &body,
                "acme.example.test",
                "https://acme.example.test",
                Some("collab-key-0001"),
            ),
        )
        .await;
        assert_eq!(missing.status(), Code::NOT_FOUND);
        assert_eq!(body_text(missing).await, NOT_FOUND_BODY);
        assert!(probe.seen.lock().unwrap().is_empty());
        let response = company_command_plan(
            State(state),
            Path("company-1".into()),
            post_request(
                &body,
                "acme.example.test",
                "https://acme.example.test",
                Some("collab-key-0001"),
            ),
        )
        .await;
        assert_eq!(response.status(), Code::OK);
        let value: serde_json::Value = serde_json::from_str(&body_text(response).await).unwrap();
        assert_eq!(value["data"]["id"], json!("ok"));
        assert_eq!(*probe.seen.lock().unwrap(), vec!["msg_room_insert"]);
    }
}
