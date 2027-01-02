//! Owner-local HTTP ingress for the native Finance intercompany
//! workspace read.
//!
//! Canonical public successor of the TS catch-all
//! `GET finance/intercompany` and `GET finance/group-entities` arms
//! (both serve the same workspace object in the TS handler).
//! Transport facts only: registered Host/Holding target, exact origin
//! and an empty exact query (the TS arms take no selector; the Holding
//! and Company scopes come from the WorkContext). The Account
//! session, `finance.read` permission, the `finance.advanced`
//! purchase gate, Holding scope, actor capabilities and the
//! serializable owner unit (including
//! `lock_finance_intercompany_workspace_sources` and
//! `read_finance_intercompany_workspace` in
//! `finance_intercompany_workspace`) remain composition
//! responsibilities supplied through the backend trait; the router
//! never mints a session, actor, Holding scope or permission. The
//! composition backend runs the owner read on the Holding unit and
//! returns its object as `data`, with the authorized read context
//! as `context`; the router validates that context fail-closed.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type FinanceIntercompanyWorkspaceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceIntercompanyWorkspaceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct FinanceIntercompanyWorkspaceHttpResponse {
    pub data: Value,
    pub context: Value,
}

/// Composition-owned session, authority and owner-unit adapter. The
/// backend resolves the full selected WorkContext (including
/// `finance.read`, Holding scope and the write/approve/pay
/// capabilities), locks the intercompany workspace sources, and runs
/// `read_finance_intercompany_workspace` on that unit. The returned
/// data is the route's `data` payload and the returned context is
/// the route's `context` envelope, built by composition from that
/// same authorized work context, served identically on both paths.
pub trait FinanceIntercompanyWorkspaceHttpBackend: Send + Sync {
    fn intercompany_workspace<'a>(
        &'a self,
        request: FinanceIntercompanyWorkspaceHttpRequest<'a>,
    ) -> FinanceIntercompanyWorkspaceHttpFuture<'a, FinanceIntercompanyWorkspaceHttpResponse>;
}

pub struct FinanceIntercompanyWorkspaceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceIntercompanyWorkspaceHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceIntercompanyWorkspaceOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceIntercompanyWorkspaceHttpState {
    targets: BTreeMap<(String, String), FinanceIntercompanyWorkspaceHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceIntercompanyWorkspaceHttpTarget,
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

fn context_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_INTERCOMPANY_WORKSPACE_CONTEXT_INVALID",
        "The Finance intercompany workspace context is unavailable.",
    )
}

fn authorized_context(data: &Value, context: &Value) -> Result<(), BusinessError> {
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
    let company = data
        .get("companyId")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .ok_or_else(context_invalid)?;
    if context.get("companyId").and_then(Value::as_str) != Some(company) {
        return Err(context_invalid());
    }
    Ok(())
}

fn envelope(response: FinanceIntercompanyWorkspaceHttpResponse) -> Result<Value, BusinessError> {
    authorized_context(&response.data, &response.context)?;
    Ok(serde_json::json!({"data": response.data, "context": response.context}))
}

fn query_invalid() -> BusinessError {
    BusinessError::invalid(
        "FINANCE_INTERCOMPANY_WORKSPACE_QUERY_INVALID",
        "The intercompany workspace uses the current Holding without a query selector.",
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

fn valid_origin(
    origin: &str,
    host: &str,
    policy: FinanceIntercompanyWorkspaceOriginPolicy,
) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceIntercompanyWorkspaceOriginPolicy::NonProduction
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

impl FinanceIntercompanyWorkspaceHttpState {
    pub fn new(
        targets: Vec<FinanceIntercompanyWorkspaceHttpTarget>,
    ) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(
            targets,
            FinanceIntercompanyWorkspaceOriginPolicy::Production,
        )
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceIntercompanyWorkspaceHttpTarget>,
        policy: FinanceIntercompanyWorkspaceOriginPolicy,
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
                    "FINANCE_INTERCOMPANY_WORKSPACE_HTTP_CONFIGURATION_INVALID",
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
    pub async fn intercompany_workspace(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .intercompany_workspace_inner(headers, holding_slug, query_raw)
            .await
            .and_then(envelope)
        {
            Ok(body) => bounded(body),
            Err(error) => error_response(error),
        }
    }

    async fn intercompany_workspace_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<FinanceIntercompanyWorkspaceHttpResponse, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        parse_query(query_raw)?;
        target
            .target
            .backend
            .intercompany_workspace(FinanceIntercompanyWorkspaceHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
            })
            .await
    }
}

async fn intercompany_workspace_handler(
    State(state): State<Arc<FinanceIntercompanyWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .intercompany_workspace(&parts.headers, &slug, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
/// Both TS paths serve the identical workspace object.
pub fn finance_intercompany_workspace_http_router(
    targets: Vec<FinanceIntercompanyWorkspaceHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_intercompany_workspace_http_router_with_origin_policy(
        targets,
        FinanceIntercompanyWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_intercompany_workspace_http_router_with_origin_policy(
    targets: Vec<FinanceIntercompanyWorkspaceHttpTarget>,
    policy: FinanceIntercompanyWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceIntercompanyWorkspaceHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/intercompany",
            get(intercompany_workspace_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/group-entities",
            get(intercompany_workspace_handler),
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
        for raw in ["companyId=main", "bogus=1", "a=1&b=2"] {
            let error = parse_query(Some(raw)).unwrap_err();
            assert_eq!(
                error.code, "FINANCE_INTERCOMPANY_WORKSPACE_QUERY_INVALID",
                "{raw}"
            );
        }
    }

    fn fake_context() -> Value {
        serde_json::json!({
            "companyId": "company-1",
            "userId": "user-1",
            "role": "accountant",
            "permissions": ["finance.read", "finance.write"]
        })
    }

    struct FakeBackend {
        data: Value,
        context: Option<Value>,
        error: Option<(FailureKind, &'static str, &'static str)>,
    }

    impl FakeBackend {
        fn ok(data: Value) -> Self {
            Self {
                data,
                context: None,
                error: None,
            }
        }
    }

    impl FinanceIntercompanyWorkspaceHttpBackend for FakeBackend {
        fn intercompany_workspace<'a>(
            &'a self,
            _request: FinanceIntercompanyWorkspaceHttpRequest<'a>,
        ) -> FinanceIntercompanyWorkspaceHttpFuture<'a, FinanceIntercompanyWorkspaceHttpResponse>
        {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => {
                    let data = self.data.clone();
                    let context = self.context.clone().unwrap_or_else(fake_context);
                    Box::pin(async move {
                        Ok(FinanceIntercompanyWorkspaceHttpResponse { data, context })
                    })
                }
            }
        }
    }

    fn fake_state(backend: FakeBackend) -> FinanceIntercompanyWorkspaceHttpState {
        FinanceIntercompanyWorkspaceHttpState::new(vec![FinanceIntercompanyWorkspaceHttpTarget {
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
        let target = || FinanceIntercompanyWorkspaceHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(FakeBackend::ok(Value::Null)),
        };
        assert!(finance_intercompany_workspace_http_router(vec![target()]).is_ok());
        let duplicate = match finance_intercompany_workspace_http_router(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_INTERCOMPANY_WORKSPACE_HTTP_CONFIGURATION_INVALID"
        );
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".to_owned();
        let error = match FinanceIntercompanyWorkspaceHttpState::new(vec![misorigined]) {
            Ok(_) => panic!("misorigined target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            error.code,
            "FINANCE_INTERCOMPANY_WORKSPACE_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn success_pins_exact_body_and_no_store_headers() {
        let state = fake_state(FakeBackend::ok(serde_json::json!({
            "companyId": "company-1",
            "transactions": [],
            "entities": [],
            "availableCompanies": [],
            "canWrite": true,
            "canApprove": false,
            "canPay": false,
            "statusCounts": {}
        })));
        let (status, headers, body) = body_text(
            state
                .intercompany_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"context":{"companyId":"company-1","permissions":["finance.read","finance.write"],"role":"accountant","userId":"user-1"},"data":{"availableCompanies":[],"canApprove":false,"canPay":false,"canWrite":true,"companyId":"company-1","entities":[],"statusCounts":{},"transactions":[]}}"#
        );
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(headers[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    }

    #[tokio::test]
    async fn transport_errors_pin_exact_status_and_body() {
        let state = fake_state(FakeBackend::ok(Value::Null));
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
                Some("companyId=main"),
                StatusCode::UNPROCESSABLE_ENTITY,
                r#"{"error":{"code":"FINANCE_INTERCOMPANY_WORKSPACE_QUERY_INVALID","message":"The intercompany workspace uses the current Holding without a query selector."}}"#,
            ),
        ];
        for (request_headers, slug, query, want_status, want_body) in cases {
            let (status, _headers, body) = body_text(
                state
                    .intercompany_workspace(&request_headers, slug, query)
                    .await,
            )
            .await;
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
                    "HOLDING_FINANCE_REQUIRED",
                    "Intercompany finance requires a Holding-scoped Finance assignment.",
                ),
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"HOLDING_FINANCE_REQUIRED","message":"Intercompany finance requires a Holding-scoped Finance assignment."}}"#,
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
                    "FINANCE_INTERCOMPANY_WORKSPACE_UNAVAILABLE",
                    "The Finance intercompany workspace is unavailable.",
                ),
                StatusCode::SERVICE_UNAVAILABLE,
                r#"{"error":{"code":"FINANCE_INTERCOMPANY_WORKSPACE_UNAVAILABLE","message":"The Finance intercompany workspace is unavailable."}}"#,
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
                    .intercompany_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
    }

    #[tokio::test]
    async fn invalid_context_fails_closed() {
        let invalid = r#"{"error":{"code":"FINANCE_INTERCOMPANY_WORKSPACE_CONTEXT_INVALID","message":"The Finance intercompany workspace context is unavailable."}}"#;
        let cases: Vec<(Value, StatusCode, &str)> = vec![
            (
                serde_json::json!({"companyId":"company-2","userId":"user-1","role":"accountant","permissions":["finance.read"]}),
                StatusCode::SERVICE_UNAVAILABLE,
                invalid,
            ),
            (
                serde_json::json!({"companyId":"company-1","role":"accountant","permissions":["finance.read"]}),
                StatusCode::SERVICE_UNAVAILABLE,
                invalid,
            ),
            (Value::Null, StatusCode::SERVICE_UNAVAILABLE, invalid),
            (
                serde_json::json!({"companyId":"company-1","userId":"user-1","role":"accountant","permissions":["finance.write"]}),
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"Finance read permission is required."}}"#,
            ),
        ];
        for (context, want_status, want_body) in cases {
            let state = fake_state(FakeBackend {
                data: serde_json::json!({"companyId": "company-1"}),
                context: Some(context),
                error: None,
            });
            let (status, _headers, body) = body_text(
                state
                    .intercompany_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
    }
}
