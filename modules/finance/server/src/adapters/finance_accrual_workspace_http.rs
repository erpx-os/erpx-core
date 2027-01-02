//! Owner-local HTTP ingress for the native Finance accrual-schedule
//! page read.
//!
//! Canonical public successor of the TS catch-all
//! `GET finance/accrual-schedules` arm. Transport facts only:
//! registered Host/Holding target, exact origin and an empty exact
//! query (the TS arm takes no selector; the Company scope comes from
//! the WorkContext). The Account session, `finance.read` permission,
//! the `finance.accounting` purchase gate, Company scope and the
//! serializable owner unit (including
//! `lock_finance_accrual_workspace_sources` and
//! `read_finance_accrual_workspace` in `finance_accrual_workspace`)
//! remain composition responsibilities supplied through the backend
//! trait; the router never mints a session, actor, Company scope or
//! permission. The composition backend runs the owner read on the
//! Holding unit and returns its object as `data`, together with the
//! authorized read context built from that same work context
//! (authenticated company and viewer, effective role and held
//! permissions) as `context`. The router validates that context
//! fail-closed and never grants a permission itself.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type FinanceAccrualWorkspaceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceAccrualWorkspaceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct FinanceAccrualWorkspaceHttpResponse {
    pub data: Value,
    pub context: Value,
}

/// Composition-owned session, authority and owner-unit adapter. The
/// backend resolves the full selected WorkContext (including
/// `finance.read` and the Company scope), locks the accrual workspace
/// sources, and runs `read_finance_accrual_workspace` on that unit.
/// The returned data is the route's `data` payload and the returned
/// context is the route's `context` envelope, built by composition
/// from that same authorized work context.
pub trait FinanceAccrualWorkspaceHttpBackend: Send + Sync {
    fn accrual_workspace<'a>(
        &'a self,
        request: FinanceAccrualWorkspaceHttpRequest<'a>,
    ) -> FinanceAccrualWorkspaceHttpFuture<'a, FinanceAccrualWorkspaceHttpResponse>;
}

pub struct FinanceAccrualWorkspaceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceAccrualWorkspaceHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceAccrualWorkspaceOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceAccrualWorkspaceHttpState {
    targets: BTreeMap<(String, String), FinanceAccrualWorkspaceHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceAccrualWorkspaceHttpTarget,
    host: &'a str,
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

fn query_invalid() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_ACCRUAL_WORKSPACE_QUERY_INVALID",
        "The accrual workspace uses the current Company without a query selector.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(query_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| query_invalid()))
        .transpose()
}

fn valid_origin(origin: &str, host: &str, policy: FinanceAccrualWorkspaceOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceAccrualWorkspaceOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
}

fn parse_query(raw: Option<&str>) -> Result<(), BusinessError> {
    match raw {
        None | Some("") => Ok(()),
        Some(_) => Err(query_invalid()),
    }
}

fn status_code(kind: FailureKind) -> StatusCode {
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
        status_code(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn context_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_ACCRUAL_WORKSPACE_CONTEXT_INVALID",
        "The Finance accrual workspace context is unavailable.",
    )
}

fn authorized_context(context: &Value) -> Result<(), BusinessError> {
    let context = context.as_object().ok_or_else(context_invalid)?;
    let permissions = context
        .get("permissions")
        .and_then(Value::as_array)
        .ok_or_else(context_invalid)?;
    if permissions
        .iter()
        .any(|permission| permission.as_str().is_none_or(|value| value.is_empty()))
    {
        return Err(context_invalid());
    }
    if !permissions
        .iter()
        .any(|permission| permission.as_str() == Some("finance.read"))
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "FINANCE_PERMISSION_REQUIRED",
            "Finance read permission is required.",
        ));
    }
    for key in ["companyId", "role", "userId"] {
        if context
            .get(key)
            .and_then(Value::as_str)
            .is_none_or(|value| value.is_empty())
        {
            return Err(context_invalid());
        }
    }
    Ok(())
}

fn scoped_runs(data: &Value, company_id: &str) -> Result<(), BusinessError> {
    let Some(runs) = data.get("runs") else {
        return Ok(());
    };
    let runs = runs.as_array().ok_or_else(context_invalid)?;
    for row in runs {
        match row.get("company_id") {
            None | Some(Value::Null) => {}
            Some(Value::String(owner)) if !owner.is_empty() && owner == company_id => {}
            _ => return Err(context_invalid()),
        }
        if let Some(amount) = row.get("amount_minor") {
            let valid = amount
                .as_i64()
                .is_some_and(|value| (1..=9_007_199_254_740_991).contains(&value));
            if !valid {
                return Err(context_invalid());
            }
        }
    }
    Ok(())
}

fn envelope(response: FinanceAccrualWorkspaceHttpResponse) -> Result<Value, BusinessError> {
    authorized_context(&response.context)?;
    let company_id = response
        .context
        .get("companyId")
        .and_then(Value::as_str)
        .ok_or_else(context_invalid)?;
    scoped_runs(&response.data, company_id)?;
    Ok(serde_json::json!({"data": response.data, "context": response.context}))
}

fn bounded(body: impl serde::Serialize) -> Response {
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

impl FinanceAccrualWorkspaceHttpState {
    pub fn new(targets: Vec<FinanceAccrualWorkspaceHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceAccrualWorkspaceOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceAccrualWorkspaceHttpTarget>,
        policy: FinanceAccrualWorkspaceOriginPolicy,
    ) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || target.host.contains('/')
                || target.host.contains(':')
                || !valid_origin(&target.origin, &target.host, policy)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "FINANCE_ACCRUAL_WORKSPACE_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<ParsedTarget<'a>, BusinessError> {
        let host = unique_header(headers, "host")?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(ParsedTarget { target, host })
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn accrual_workspace(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .accrual_workspace_inner(headers, holding_slug, query_raw)
            .await
        {
            Ok(envelope) => bounded(envelope),
            Err(error) => error_response(error),
        }
    }

    async fn accrual_workspace_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<Value, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        parse_query(query_raw)?;
        let response = target
            .target
            .backend
            .accrual_workspace(FinanceAccrualWorkspaceHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
            })
            .await?;
        envelope(response)
    }
}

async fn accrual_workspace_handler(
    State(state): State<Arc<FinanceAccrualWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .accrual_workspace(&parts.headers, &slug, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_accrual_workspace_http_router(
    targets: Vec<FinanceAccrualWorkspaceHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_accrual_workspace_http_router_with_origin_policy(
        targets,
        FinanceAccrualWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_accrual_workspace_http_router_with_origin_policy(
    targets: Vec<FinanceAccrualWorkspaceHttpTarget>,
    policy: FinanceAccrualWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceAccrualWorkspaceHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/accrual-schedules",
            get(accrual_workspace_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::to_bytes;

    #[test]
    fn parse_query_accepts_only_the_empty_query() {
        assert!(parse_query(None).is_ok());
        assert!(parse_query(Some("")).is_ok());
        for raw in ["status=active", "bogus=1", "a=1&b=2"] {
            let error = parse_query(Some(raw)).unwrap_err();
            assert_eq!(
                error.code, "FINANCE_ACCRUAL_WORKSPACE_QUERY_INVALID",
                "{raw}"
            );
        }
    }

    struct FakeBackend {
        data: Value,
        context: Option<Value>,
        error: Option<(FailureKind, &'static str, &'static str)>,
    }

    fn fake_authorized_context() -> Value {
        serde_json::json!({
            "companyId": "company-1",
            "role": "accountant",
            "userId": "user-1",
            "permissions": ["finance.read", "finance.write"],
        })
    }

    impl FinanceAccrualWorkspaceHttpBackend for FakeBackend {
        fn accrual_workspace<'a>(
            &'a self,
            _request: FinanceAccrualWorkspaceHttpRequest<'a>,
        ) -> FinanceAccrualWorkspaceHttpFuture<'a, FinanceAccrualWorkspaceHttpResponse> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => {
                    let context = self
                        .context
                        .clone()
                        .unwrap_or_else(fake_authorized_context);
                    let data = self.data.clone();
                    Box::pin(async move {
                        Ok(FinanceAccrualWorkspaceHttpResponse { data, context })
                    })
                }
            }
        }
    }

    fn fake_state(backend: FakeBackend) -> FinanceAccrualWorkspaceHttpState {
        FinanceAccrualWorkspaceHttpState::new(vec![FinanceAccrualWorkspaceHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(backend),
        }])
        .unwrap()
    }

    fn headers(host: Option<&str>, origin: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        if let Some(host) = host {
            headers.insert("host", HeaderValue::from_str(host).unwrap());
        }
        if let Some(origin) = origin {
            headers.insert("origin", HeaderValue::from_str(origin).unwrap());
        }
        headers
    }

    async fn body_text(response: Response) -> (StatusCode, HeaderMap, String) {
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    const GOOD_HOST: Option<&str> = Some("acme.jesadakorn.com");
    const GOOD_ORIGIN: Option<&str> = Some("https://acme.jesadakorn.com");

    #[test]
    fn router_constructs_and_rejects_duplicate_targets() {
        let target = || FinanceAccrualWorkspaceHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(FakeBackend {
                data: Value::Null,
                context: None,
                error: None,
            }),
        };
        assert!(finance_accrual_workspace_http_router(vec![target()]).is_ok());
        let duplicate = match finance_accrual_workspace_http_router(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_ACCRUAL_WORKSPACE_HTTP_CONFIGURATION_INVALID"
        );
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".to_owned();
        let error = match FinanceAccrualWorkspaceHttpState::new(vec![misorigined]) {
            Ok(_) => panic!("misorigined target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            error.code,
            "FINANCE_ACCRUAL_WORKSPACE_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn success_pins_exact_body_and_no_store_headers() {
        let state = fake_state(FakeBackend {
            data: serde_json::json!({
                "schedules": [{"id": "accrual-1"}],
                "runs": [],
                "accounts": []
            }),
            context: None,
            error: None,
        });
        let (status, headers, body) = body_text(
            state
                .accrual_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"context":{"companyId":"company-1","permissions":["finance.read","finance.write"],"role":"accountant","userId":"user-1"},"data":{"accounts":[],"runs":[],"schedules":[{"id":"accrual-1"}]}}"#
        );
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    }

    #[tokio::test]
    async fn transport_errors_pin_exact_status_and_body() {
        let state = fake_state(FakeBackend {
            data: Value::Null,
            context: None,
            error: None,
        });
        let not_found = r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#;
        let cases: Vec<(HeaderMap, &str, Option<&str>, StatusCode, &str)> = vec![
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "other",
                None,
                StatusCode::NOT_FOUND,
                not_found,
            ),
            (
                headers(None, GOOD_ORIGIN),
                "acme",
                None,
                StatusCode::NOT_FOUND,
                not_found,
            ),
            (
                headers(GOOD_HOST, Some("https://evil.example.com")),
                "acme",
                None,
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#,
            ),
            (
                headers(GOOD_HOST, GOOD_ORIGIN),
                "acme",
                Some("status=active"),
                StatusCode::UNPROCESSABLE_ENTITY,
                r#"{"error":{"code":"FINANCE_ACCRUAL_WORKSPACE_QUERY_INVALID","message":"The accrual workspace uses the current Company without a query selector."}}"#,
            ),
        ];
        for (request_headers, slug, query, want_status, want_body) in cases {
            let (status, _headers, body) =
                body_text(state.accrual_workspace(&request_headers, slug, query).await).await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
    }

    #[tokio::test]
    async fn backend_errors_pass_through_with_kind_status_mapping() {
        let cases: Vec<((FailureKind, &'static str, &'static str), StatusCode, &str)> = vec![
            (
                (
                    FailureKind::Forbidden,
                    "FINANCE_PERMISSION_REQUIRED",
                    "Finance read permission is required.",
                ),
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"Finance read permission is required."}}"#,
            ),
            (
                (
                    FailureKind::Forbidden,
                    "PACKAGE_REQUIRED",
                    "An accounting product or included foundation is required.",
                ),
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"PACKAGE_REQUIRED","message":"An accounting product or included foundation is required."}}"#,
            ),
            (
                (
                    FailureKind::Unavailable,
                    "FINANCE_ACCRUAL_WORKSPACE_UNAVAILABLE",
                    "The Finance accrual workspace is unavailable.",
                ),
                StatusCode::SERVICE_UNAVAILABLE,
                r#"{"error":{"code":"FINANCE_ACCRUAL_WORKSPACE_UNAVAILABLE","message":"The Finance accrual workspace is unavailable."}}"#,
            ),
        ];
        for (error, want_status, want_body) in cases {
            let state = fake_state(FakeBackend {
                data: Value::Null,
                context: None,
                error: Some(error),
            });
            let (status, _headers, body) = body_text(
                state
                    .accrual_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
    }

    #[tokio::test]
    async fn authorized_context_scope_passes_through_and_denial_fails_closed() {
        let data = serde_json::json!({
            "schedules": [{"id": "accrual-1"}],
            "runs": [],
            "accounts": []
        });
        let scoped = serde_json::json!({
            "companyId": "company-9",
            "role": "treasurer",
            "userId": "user-9",
            "permissions": ["finance.read"],
        });
        let state = fake_state(FakeBackend {
            data: data.clone(),
            context: Some(scoped.clone()),
            error: None,
        });
        let (status, _, body) = body_text(
            state
                .accrual_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let envelope: Value = serde_json::from_str(&body).unwrap();
        let root = envelope.as_object().unwrap();
        assert_eq!(root.len(), 2);
        assert!(root.contains_key("context"));
        assert!(root.contains_key("data"));
        assert_eq!(envelope["context"], scoped);
        assert_eq!(envelope["context"]["companyId"], "company-9");
        assert_eq!(envelope["context"]["role"], "treasurer");
        assert_eq!(envelope["context"]["userId"], "user-9");
        assert_eq!(envelope["data"], data);
        let permissions = envelope["context"]["permissions"].as_array().unwrap();
        assert_eq!(permissions.len(), 1);
        assert_eq!(permissions[0].as_str(), Some("finance.read"));

        let denied = r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"Finance read permission is required."}}"#;
        let state = fake_state(FakeBackend {
            data: Value::Null,
            context: None,
            error: Some((
                FailureKind::Forbidden,
                "FINANCE_PERMISSION_REQUIRED",
                "Finance read permission is required.",
            )),
        });
        let (status, _, body) = body_text(
            state
                .accrual_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                .await,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::FORBIDDEN, denied));
        assert!(!body.contains("\"data\""));

        let state = fake_state(FakeBackend {
            data,
            context: Some(serde_json::json!({
                "companyId": "company-9",
                "role": "treasurer",
                "userId": "user-9",
                "permissions": ["finance.write"],
            })),
            error: None,
        });
        let (status, _, body) = body_text(
            state
                .accrual_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                .await,
        )
        .await;
        assert_eq!((status, body.as_str()), (StatusCode::FORBIDDEN, denied));
        assert!(!body.contains("\"data\""));

        for permissions in [
            serde_json::json!([]),
            serde_json::json!(["Finance.Read"]),
            serde_json::json!(["finance.read "]),
        ] {
            let state = fake_state(FakeBackend {
                data: Value::Null,
                context: Some(serde_json::json!({
                    "companyId": "company-9",
                    "role": "treasurer",
                    "userId": "user-9",
                    "permissions": permissions,
                })),
                error: None,
            });
            let (status, _, body) = body_text(
                state
                    .accrual_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                    .await,
            )
            .await;
            assert_eq!((status, body.as_str()), (StatusCode::FORBIDDEN, denied));
            assert!(!body.contains("\"data\""));
        }

        let invalid = r#"{"error":{"code":"FINANCE_ACCRUAL_WORKSPACE_CONTEXT_INVALID","message":"The Finance accrual workspace context is unavailable."}}"#;
        for context in [
            serde_json::json!(null),
            serde_json::json!([]),
            serde_json::json!("treasurer"),
            serde_json::json!(7),
            serde_json::json!({"companyId": "company-9", "role": "treasurer", "permissions": ["finance.read"]}),
            serde_json::json!({"companyId": "company-9", "role": "treasurer", "userId": "", "permissions": ["finance.read"]}),
            serde_json::json!({"companyId": "company-9", "role": "treasurer", "userId": null, "permissions": ["finance.read"]}),
            serde_json::json!({"companyId": "company-9", "role": "treasurer", "userId": 9, "permissions": ["finance.read"]}),
            serde_json::json!({"role": "treasurer", "userId": "user-9", "permissions": ["finance.read"]}),
            serde_json::json!({"companyId": "", "role": "treasurer", "userId": "user-9", "permissions": ["finance.read"]}),
            serde_json::json!({"companyId": 9, "role": "treasurer", "userId": "user-9", "permissions": ["finance.read"]}),
            serde_json::json!({"companyId": null, "role": "treasurer", "userId": "user-9", "permissions": ["finance.read"]}),
            serde_json::json!({"companyId": "company-9", "userId": "user-9", "permissions": ["finance.read"]}),
            serde_json::json!({"companyId": "company-9", "role": "", "userId": "user-9", "permissions": ["finance.read"]}),
            serde_json::json!({"companyId": "company-9", "role": null, "userId": "user-9", "permissions": ["finance.read"]}),
            serde_json::json!({"companyId": "company-9", "role": ["treasurer"], "userId": "user-9", "permissions": ["finance.read"]}),
            serde_json::json!({"companyId": "company-9", "role": "treasurer", "userId": "user-9", "permissions": "finance.read"}),
            serde_json::json!({"companyId": "company-9", "role": "treasurer", "userId": "user-9", "permissions": null}),
            serde_json::json!({"companyId": "company-9", "role": "treasurer", "userId": "user-9", "permissions": {"0": "finance.read"}}),
            serde_json::json!({"companyId": "company-9", "role": "treasurer", "userId": "user-9", "permissions": [7]}),
            serde_json::json!({"companyId": "company-9", "role": "treasurer", "userId": "user-9", "permissions": [""]}),
            serde_json::json!({"companyId": "company-9", "role": "treasurer", "userId": "user-9", "permissions": [null]}),
            serde_json::json!({"companyId": "company-9", "role": "treasurer", "userId": "user-9", "permissions": [["finance.read"]]}),
            serde_json::json!({"companyId": "company-9", "role": "treasurer", "userId": "user-9", "permissions": ["finance.read", ""]}),
            serde_json::json!({"companyId": "company-9", "role": "treasurer", "userId": "user-9"}),
        ] {
            let state = fake_state(FakeBackend {
                data: Value::Null,
                context: Some(context),
                error: None,
            });
            let (status, _, body) = body_text(
                state
                    .accrual_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                    .await,
            )
            .await;
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::SERVICE_UNAVAILABLE, invalid)
            );
            assert!(!body.contains("\"data\""));
        }
    }

    #[tokio::test]
    async fn scoped_accrual_runs_pass_through_and_unscoped_runs_fail_closed() {
        let context = serde_json::json!({
            "companyId": "company-9",
            "role": "accountant",
            "userId": "user-9",
            "permissions": ["finance.read"],
        });
        let run = |company_id: Value, amount_minor: Value| {
            serde_json::json!({
                "id": "run-1",
                "schedule_id": "sched-1",
                "period_start": "2025-01-01",
                "period_end": "2025-01-31",
                "amount_minor": amount_minor,
                "currency": "THB",
                "journal_id": "journal-1",
                "schedule_version": 1,
                "status": "prepared",
                "version": 1,
                "prepared_by": "user-2",
                "company_id": company_id,
            })
        };
        let data = |row: Value| {
            serde_json::json!({
                "schedules": [],
                "runs": [row],
                "accounts": [],
            })
        };
        for row in [
            run(serde_json::json!("company-9"), serde_json::json!(10004)),
            run(
                serde_json::json!("company-9"),
                serde_json::json!(9007199254740991_i64),
            ),
            {
                let mut row = run(serde_json::json!("company-9"), serde_json::json!(10004));
                row.as_object_mut().unwrap().remove("company_id");
                row
            },
            run(Value::Null, serde_json::json!(10004)),
        ] {
            let want = data(row);
            let state = fake_state(FakeBackend {
                data: want.clone(),
                context: Some(context.clone()),
                error: None,
            });
            let (status, _, body) = body_text(
                state
                    .accrual_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                    .await,
            )
            .await;
            assert_eq!(status, StatusCode::OK, "{body}");
            let envelope: Value = serde_json::from_str(&body).unwrap();
            assert_eq!(envelope["data"], want);
            assert_eq!(envelope["context"], context);
        }
        let invalid = r#"{"error":{"code":"FINANCE_ACCRUAL_WORKSPACE_CONTEXT_INVALID","message":"The Finance accrual workspace context is unavailable."}}"#;
        for payload in [
            data(run(serde_json::json!("company-1"), serde_json::json!(10004))),
            data(run(serde_json::json!(7), serde_json::json!(10004))),
            data(run(serde_json::json!(""), serde_json::json!(10004))),
            data(run(serde_json::json!("company-9"), serde_json::json!("10004"))),
            data(run(serde_json::json!("company-9"), serde_json::json!(0))),
            data(run(serde_json::json!("company-9"), serde_json::json!(-1))),
            data(run(serde_json::json!("company-9"), serde_json::json!(100.5))),
            data(run(
                serde_json::json!("company-9"),
                serde_json::json!(9007199254740992_i64),
            )),
            serde_json::json!({"schedules": [], "runs": {}, "accounts": []}),
        ] {
            let state = fake_state(FakeBackend {
                data: payload,
                context: Some(context.clone()),
                error: None,
            });
            let (status, _, body) = body_text(
                state
                    .accrual_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                    .await,
            )
            .await;
            assert_eq!(
                (status, body.as_str()),
                (StatusCode::SERVICE_UNAVAILABLE, invalid)
            );
            assert!(!body.contains("\"data\""));
            assert!(!body.contains("10004"));
        }
    }
}
