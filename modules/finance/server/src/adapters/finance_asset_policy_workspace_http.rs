//! Owner-local HTTP ingress for the native Finance asset-policy
//! workspace read.
//!
//! Canonical public successor of the TS catch-all
//! `GET finance/asset-policies` arm. Transport facts only: registered
//! Host/Holding target, exact origin and an empty exact query (the TS
//! arm takes no selector; the Company scope comes from the
//! WorkContext). The Account session, `finance.read` permission, the
//! `finance.accounting` purchase gate, Company scope and the
//! serializable owner unit (including
//! `lock_finance_asset_policy_workspace_sources` and
//! `read_finance_asset_policy_workspace` in
//! `finance_asset_policy_workspace`) remain composition
//! responsibilities supplied through the backend trait; the router
//! never mints a session, actor, Company scope or permission. The
//! composition backend runs the owner read on the Holding unit and
//! returns its object as `data`, together with the authorized read
//! context built from that same work context (authenticated company
//! and viewer, effective role and held permissions) as `context`.
//! The router validates that context fail-closed and never grants a
//! permission itself.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type FinanceAssetPolicyWorkspaceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceAssetPolicyWorkspaceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct FinanceAssetPolicyWorkspaceHttpResponse {
    pub data: Value,
    pub context: Value,
}

/// Composition-owned session, authority and owner-unit adapter. The
/// backend resolves the full selected WorkContext (including
/// `finance.read` and the Company scope), locks the asset-policy
/// workspace sources, and runs `read_finance_asset_policy_workspace`
/// on that unit. The returned data is the route's `data` payload and
/// the returned context is the route's `context` envelope, built by
/// composition from that same authorized work context.
pub trait FinanceAssetPolicyWorkspaceHttpBackend: Send + Sync {
    fn asset_policy_workspace<'a>(
        &'a self,
        request: FinanceAssetPolicyWorkspaceHttpRequest<'a>,
    ) -> FinanceAssetPolicyWorkspaceHttpFuture<'a, FinanceAssetPolicyWorkspaceHttpResponse>;
}

pub struct FinanceAssetPolicyWorkspaceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceAssetPolicyWorkspaceHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceAssetPolicyWorkspaceOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceAssetPolicyWorkspaceHttpState {
    targets: BTreeMap<(String, String), FinanceAssetPolicyWorkspaceHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceAssetPolicyWorkspaceHttpTarget,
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
        "FINANCE_ASSET_POLICY_WORKSPACE_QUERY_INVALID",
        "The asset-policy workspace uses the current Company without a query selector.",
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

fn valid_origin(origin: &str, host: &str, policy: FinanceAssetPolicyWorkspaceOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceAssetPolicyWorkspaceOriginPolicy::NonProduction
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
        "FINANCE_ASSET_POLICY_WORKSPACE_CONTEXT_INVALID",
        "The Finance asset-policy workspace context is unavailable.",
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

fn envelope(response: FinanceAssetPolicyWorkspaceHttpResponse) -> Result<Value, BusinessError> {
    authorized_context(&response.context)?;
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

impl FinanceAssetPolicyWorkspaceHttpState {
    pub fn new(targets: Vec<FinanceAssetPolicyWorkspaceHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceAssetPolicyWorkspaceOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceAssetPolicyWorkspaceHttpTarget>,
        policy: FinanceAssetPolicyWorkspaceOriginPolicy,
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
                    "FINANCE_ASSET_POLICY_WORKSPACE_HTTP_CONFIGURATION_INVALID",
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
    pub async fn asset_policy_workspace(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .asset_policy_workspace_inner(headers, holding_slug, query_raw)
            .await
        {
            Ok(response) => match envelope(response) {
                Ok(body) => bounded(body),
                Err(error) => error_response(error),
            },
            Err(error) => error_response(error),
        }
    }

    async fn asset_policy_workspace_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<FinanceAssetPolicyWorkspaceHttpResponse, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        parse_query(query_raw)?;
        target
            .target
            .backend
            .asset_policy_workspace(FinanceAssetPolicyWorkspaceHttpRequest {
                host: target.host,
                holding_slug: &target.target.holding_slug,
                headers,
            })
            .await
    }
}

async fn asset_policy_workspace_handler(
    State(state): State<Arc<FinanceAssetPolicyWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .asset_policy_workspace(&parts.headers, &slug, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_asset_policy_workspace_http_router(
    targets: Vec<FinanceAssetPolicyWorkspaceHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_asset_policy_workspace_http_router_with_origin_policy(
        targets,
        FinanceAssetPolicyWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_asset_policy_workspace_http_router_with_origin_policy(
    targets: Vec<FinanceAssetPolicyWorkspaceHttpTarget>,
    policy: FinanceAssetPolicyWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceAssetPolicyWorkspaceHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/asset-policies",
            get(asset_policy_workspace_handler),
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
                error.code, "FINANCE_ASSET_POLICY_WORKSPACE_QUERY_INVALID",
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

    impl FinanceAssetPolicyWorkspaceHttpBackend for FakeBackend {
        fn asset_policy_workspace<'a>(
            &'a self,
            _request: FinanceAssetPolicyWorkspaceHttpRequest<'a>,
        ) -> FinanceAssetPolicyWorkspaceHttpFuture<'a, FinanceAssetPolicyWorkspaceHttpResponse> {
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
                        Ok(FinanceAssetPolicyWorkspaceHttpResponse { data, context })
                    })
                }
            }
        }
    }

    fn fake_state(backend: FakeBackend) -> FinanceAssetPolicyWorkspaceHttpState {
        FinanceAssetPolicyWorkspaceHttpState::new(vec![FinanceAssetPolicyWorkspaceHttpTarget {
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
        let target = || FinanceAssetPolicyWorkspaceHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(FakeBackend {
                data: Value::Null,
                context: None,
                error: None,
            }),
        };
        assert!(finance_asset_policy_workspace_http_router(vec![target()]).is_ok());
        let duplicate = match finance_asset_policy_workspace_http_router(vec![target(), target()]) {
            Ok(_) => panic!("duplicate target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            duplicate.code,
            "FINANCE_ASSET_POLICY_WORKSPACE_HTTP_CONFIGURATION_INVALID"
        );
        let mut misorigined = target();
        misorigined.origin = "https://other.example.com".to_owned();
        let error = match FinanceAssetPolicyWorkspaceHttpState::new(vec![misorigined]) {
            Ok(_) => panic!("misorigined target accepted"),
            Err(error) => error,
        };
        assert_eq!(
            error.code,
            "FINANCE_ASSET_POLICY_WORKSPACE_HTTP_CONFIGURATION_INVALID"
        );
    }

    #[tokio::test]
    async fn success_pins_exact_body_and_no_store_headers() {
        let state = fake_state(FakeBackend {
            data: serde_json::json!({
                "policies": [{"id": "policy-1"}],
                "runs": [],
                "assets": [],
                "books": [],
                "periods": []
            }),
            context: None,
            error: None,
        });
        let (status, headers, body) = body_text(
            state
                .asset_policy_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"context":{"companyId":"company-1","permissions":["finance.read","finance.write"],"role":"accountant","userId":"user-1"},"data":{"assets":[],"books":[],"periods":[],"policies":[{"id":"policy-1"}],"runs":[]}}"#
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
                r#"{"error":{"code":"FINANCE_ASSET_POLICY_WORKSPACE_QUERY_INVALID","message":"The asset-policy workspace uses the current Company without a query selector."}}"#,
            ),
        ];
        for (request_headers, slug, query, want_status, want_body) in cases {
            let (status, _headers, body) = body_text(
                state
                    .asset_policy_workspace(&request_headers, slug, query)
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
                    "FINANCE_ASSET_POLICY_WORKSPACE_UNAVAILABLE",
                    "The Finance asset-policy workspace is unavailable.",
                ),
                StatusCode::SERVICE_UNAVAILABLE,
                r#"{"error":{"code":"FINANCE_ASSET_POLICY_WORKSPACE_UNAVAILABLE","message":"The Finance asset-policy workspace is unavailable."}}"#,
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
                    .asset_policy_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
    }

    #[tokio::test]
    async fn context_without_finance_read_or_identity_fails_closed() {
        let invalid = r#"{"error":{"code":"FINANCE_ASSET_POLICY_WORKSPACE_CONTEXT_INVALID","message":"The Finance asset-policy workspace context is unavailable."}}"#;
        let cases: Vec<(Value, StatusCode, &str)> = vec![
            (
                serde_json::json!({
                    "companyId": "company-1",
                    "role": "accountant",
                    "userId": "user-1",
                    "permissions": ["finance.write"],
                }),
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"Finance read permission is required."}}"#,
            ),
            (
                serde_json::json!({}),
                StatusCode::SERVICE_UNAVAILABLE,
                invalid,
            ),
            (
                serde_json::json!({
                    "companyId": "company-1",
                    "role": "accountant",
                    "userId": "",
                    "permissions": ["finance.read"],
                }),
                StatusCode::SERVICE_UNAVAILABLE,
                invalid,
            ),
            (
                serde_json::json!({
                    "companyId": "company-1",
                    "role": "accountant",
                    "userId": "user-1",
                    "permissions": [""],
                }),
                StatusCode::SERVICE_UNAVAILABLE,
                invalid,
            ),
        ];
        for (context, want_status, want_body) in cases {
            let state = fake_state(FakeBackend {
                data: Value::Null,
                context: Some(context),
                error: None,
            });
            let (status, _headers, body) = body_text(
                state
                    .asset_policy_workspace(&headers(GOOD_HOST, GOOD_ORIGIN), "acme", None)
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
    }
}
