//! Owner-local HTTP ingress for the native Finance refund
//! workspace reads.
//!
//! Canonical public successors of the TS catch-all GET arms
//! `refunds` and `refunds/{id}`. Transport facts only: registered
//! Host/Holding target, exact origin, the path id and an empty
//! query. The Account session, `finance.read` permission, the
//! purchased history gates, actor scope, the source-purchase and
//! bank-evidence scope facts, and the serializable owner unit
//! (including `lock_finance_refund_workspace_sources` and the
//! `read_finance_refund_*` readers in `finance_refund_workspace`)
//! remain composition responsibilities supplied through the
//! backend trait; the router never mints a session, actor,
//! Company scope or permission. The composition backend runs the
//! owner read on the Holding unit and returns its workspace value
//! (the bare rows array for the list) as the route's `data`
//! together with the authorized read context built from that same
//! work context as `context`; the router validates that context
//! fail-closed and never grants a permission itself.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type FinanceRefundWorkspaceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceRefundWorkspaceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct FinanceRefundWorkspaceHttpResponse {
    pub data: Value,
    pub context: Value,
}

/// Composition-owned session, authority and owner-unit adapter.
/// Each method resolves the full selected WorkContext (including
/// `finance.read`, the applicable purchased history gate and, for
/// the workspace, the source-purchase and bank-scope facts),
/// locks the workspace sources and runs the matching
/// `read_finance_refund_*` reader on that unit. The returned data
/// is the route's `data` payload; context is the route's `context`
/// envelope, built by composition from that same work context.
pub trait FinanceRefundWorkspaceHttpBackend: Send + Sync {
    fn finance_refund_list<'a>(
        &'a self,
        request: FinanceRefundWorkspaceHttpRequest<'a>,
    ) -> FinanceRefundWorkspaceHttpFuture<'a, FinanceRefundWorkspaceHttpResponse>;
    fn finance_refund_workspace<'a>(
        &'a self,
        request: FinanceRefundWorkspaceHttpRequest<'a>,
        id: String,
    ) -> FinanceRefundWorkspaceHttpFuture<'a, FinanceRefundWorkspaceHttpResponse>;
}

pub struct FinanceRefundWorkspaceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceRefundWorkspaceHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceRefundWorkspaceOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceRefundWorkspaceHttpState {
    targets: BTreeMap<(String, String), FinanceRefundWorkspaceHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceRefundWorkspaceHttpTarget,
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
        "FINANCE_REFUND_WORKSPACE_QUERY_INVALID",
        "Use a valid Finance refund workspace query.",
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

fn valid_origin(origin: &str, host: &str, policy: FinanceRefundWorkspaceOriginPolicy) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceRefundWorkspaceOriginPolicy::NonProduction
        && origin == format!("https://{host}:3443")
        && host.ends_with(".erpx.localhost")
}

fn parse_empty_query(raw: Option<&str>) -> Result<(), BusinessError> {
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
        "FINANCE_REFUND_WORKSPACE_CONTEXT_INVALID",
        "The Finance refund workspace context is unavailable.",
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

fn envelope(response: FinanceRefundWorkspaceHttpResponse) -> Result<Value, BusinessError> {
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

impl FinanceRefundWorkspaceHttpState {
    pub fn new(targets: Vec<FinanceRefundWorkspaceHttpTarget>) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(targets, FinanceRefundWorkspaceOriginPolicy::Production)
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceRefundWorkspaceHttpTarget>,
        policy: FinanceRefundWorkspaceOriginPolicy,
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
                    "FINANCE_REFUND_WORKSPACE_HTTP_CONFIGURATION_INVALID",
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

    fn request<'a>(
        parsed: &ParsedTarget<'a>,
        headers: &'a HeaderMap,
    ) -> FinanceRefundWorkspaceHttpRequest<'a> {
        FinanceRefundWorkspaceHttpRequest {
            host: parsed.host,
            holding_slug: &parsed.target.holding_slug,
            headers,
        }
    }

    /// Exact `GET refunds` handler used by the Router and tests
    /// (bare-array data with the server-issued context envelope).
    pub async fn finance_refund_list(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self.list_inner(headers, holding_slug, query_raw).await {
            Ok(response) => match envelope(response) {
                Ok(body) => bounded(body),
                Err(error) => error_response(error),
            },
            Err(error) => error_response(error),
        }
    }

    async fn list_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Result<FinanceRefundWorkspaceHttpResponse, BusinessError> {
        let parsed = self.target(headers, holding_slug)?;
        parse_empty_query(query_raw)?;
        parsed
            .target
            .backend
            .finance_refund_list(Self::request(&parsed, headers))
            .await
    }

    /// Exact `GET refunds/{id}` handler.
    pub async fn finance_refund_workspace(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        id: String,
        query_raw: Option<&str>,
    ) -> Response {
        match self
            .workspace_inner(headers, holding_slug, id, query_raw)
            .await
        {
            Ok(response) => match envelope(response) {
                Ok(body) => bounded(body),
                Err(error) => error_response(error),
            },
            Err(error) => error_response(error),
        }
    }

    async fn workspace_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        id: String,
        query_raw: Option<&str>,
    ) -> Result<FinanceRefundWorkspaceHttpResponse, BusinessError> {
        let parsed = self.target(headers, holding_slug)?;
        parse_empty_query(query_raw)?;
        parsed
            .target
            .backend
            .finance_refund_workspace(Self::request(&parsed, headers), id)
            .await
    }
}

async fn refund_list_handler(
    State(state): State<Arc<FinanceRefundWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_refund_list(&parts.headers, &slug, parts.uri.query())
        .await
}

async fn refund_workspace_handler(
    State(state): State<Arc<FinanceRefundWorkspaceHttpState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_refund_workspace(&parts.headers, &slug, id, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_refund_workspace_http_router(
    targets: Vec<FinanceRefundWorkspaceHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_refund_workspace_http_router_with_origin_policy(
        targets,
        FinanceRefundWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_refund_workspace_http_router_with_origin_policy(
    targets: Vec<FinanceRefundWorkspaceHttpTarget>,
    policy: FinanceRefundWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceRefundWorkspaceHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/refunds",
            get(refund_list_handler),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/refunds/{id}",
            get(refund_workspace_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::to_bytes;

    fn good_context() -> Value {
        serde_json::json!({
            "companyId": "company",
            "permissions": ["finance.read", "finance.write", "finance.approve", "finance.pay"],
            "role": "custom_finance_review",
            "userId": "user-1"
        })
    }

    struct FakeBackend {
        error: Option<(FailureKind, &'static str, &'static str)>,
        context: Value,
    }

    impl FakeBackend {
        fn finish(
            &self,
            data: Value,
        ) -> FinanceRefundWorkspaceHttpFuture<'_, FinanceRefundWorkspaceHttpResponse> {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => {
                    let context = self.context.clone();
                    Box::pin(async move {
                        Ok(FinanceRefundWorkspaceHttpResponse { data, context })
                    })
                }
            }
        }
    }

    impl FinanceRefundWorkspaceHttpBackend for FakeBackend {
        fn finance_refund_list<'a>(
            &'a self,
            _request: FinanceRefundWorkspaceHttpRequest<'a>,
        ) -> FinanceRefundWorkspaceHttpFuture<'a, FinanceRefundWorkspaceHttpResponse> {
            self.finish(serde_json::json!([{"id": "refund-1"}]))
        }
        fn finance_refund_workspace<'a>(
            &'a self,
            _request: FinanceRefundWorkspaceHttpRequest<'a>,
            id: String,
        ) -> FinanceRefundWorkspaceHttpFuture<'a, FinanceRefundWorkspaceHttpResponse> {
            self.finish(serde_json::json!({"owner": {"id": id}, "instructions": []}))
        }
    }

    fn fake_state(
        error: Option<(FailureKind, &'static str, &'static str)>,
    ) -> FinanceRefundWorkspaceHttpState {
        fake_state_with_context(error, good_context())
    }

    fn fake_state_with_context(
        error: Option<(FailureKind, &'static str, &'static str)>,
        context: Value,
    ) -> FinanceRefundWorkspaceHttpState {
        FinanceRefundWorkspaceHttpState::new(vec![FinanceRefundWorkspaceHttpTarget {
            host: "acme.jesadakorn.com".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.jesadakorn.com".to_owned(),
            backend: Arc::new(FakeBackend { error, context }),
        }])
        .unwrap()
    }

    fn headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", HeaderValue::from_static("acme.jesadakorn.com"));
        headers.insert(
            "origin",
            HeaderValue::from_static("https://acme.jesadakorn.com"),
        );
        headers
    }

    async fn body_text(response: Response) -> (StatusCode, HeaderMap, String) {
        let status = response.status();
        let headers = response.headers().clone();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, headers, String::from_utf8(bytes.to_vec()).unwrap())
    }

    const GOOD_CONTEXT_BODY: &str = r#"{"companyId":"company","permissions":["finance.read","finance.write","finance.approve","finance.pay"],"role":"custom_finance_review","userId":"user-1"}"#;

    #[tokio::test]
    async fn list_and_workspace_success() {
        let state = fake_state(None);
        let (status, hdrs, body) =
            body_text(state.finance_refund_list(&headers(), "acme", None).await).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(hdrs[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(hdrs[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(hdrs[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        assert_eq!(
            body,
            format!(r#"{{"context":{GOOD_CONTEXT_BODY},"data":[{{"id":"refund-1"}}]}}"#)
        );
        let (status, headers, body) = body_text(
            state
                .finance_refund_workspace(&headers(), "acme", "r1".to_owned(), None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(headers[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(
            body,
            format!(
                r#"{{"context":{GOOD_CONTEXT_BODY},"data":{{"instructions":[],"owner":{{"id":"r1"}}}}}}"#
            )
        );
    }

    #[tokio::test]
    async fn context_without_finance_read_or_shape_is_rejected() {
        let invalid = r#"{"error":{"code":"FINANCE_REFUND_WORKSPACE_CONTEXT_INVALID","message":"The Finance refund workspace context is unavailable."}}"#;
        let cases: Vec<(Value, StatusCode, &str)> = vec![
            (
                serde_json::json!({
                    "companyId": "company",
                    "permissions": ["finance.write"],
                    "role": "custom_finance_review",
                    "userId": "user-1"
                }),
                StatusCode::FORBIDDEN,
                r#"{"error":{"code":"FINANCE_PERMISSION_REQUIRED","message":"Finance read permission is required."}}"#,
            ),
            (
                serde_json::json!({
                    "companyId": "company",
                    "role": "custom_finance_review",
                    "userId": "user-1"
                }),
                StatusCode::SERVICE_UNAVAILABLE,
                invalid,
            ),
            (
                serde_json::json!({
                    "companyId": "",
                    "permissions": ["finance.read"],
                    "role": "custom_finance_review",
                    "userId": "user-1"
                }),
                StatusCode::SERVICE_UNAVAILABLE,
                invalid,
            ),
            (
                serde_json::json!({
                    "companyId": "company",
                    "permissions": ["finance.read", ""],
                    "role": "custom_finance_review",
                    "userId": "user-1"
                }),
                StatusCode::SERVICE_UNAVAILABLE,
                invalid,
            ),
            (
                serde_json::json!({
                    "companyId": "company",
                    "permissions": ["finance.read"],
                    "role": "custom_finance_review",
                    "userId": ""
                }),
                StatusCode::SERVICE_UNAVAILABLE,
                invalid,
            ),
            (Value::Null, StatusCode::SERVICE_UNAVAILABLE, invalid),
        ];
        for (context, want_status, want_body) in cases {
            let state = fake_state_with_context(None, context);
            let (status, _headers, body) =
                body_text(state.finance_refund_list(&headers(), "acme", None).await).await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
            let (status, _headers, body) = body_text(
                state
                    .finance_refund_workspace(&headers(), "acme", "r1".to_owned(), None)
                    .await,
            )
            .await;
            assert_eq!(status, want_status, "{body}");
            assert_eq!(body, want_body);
        }
    }

    #[tokio::test]
    async fn backend_error_and_bad_query_pins() {
        let state = fake_state(Some((
            FailureKind::NotFound,
            "REFUND_NOT_FOUND",
            "Refund obligation not found.",
        )));
        let (status, _headers, body) = body_text(
            state
                .finance_refund_workspace(&headers(), "acme", "r1".to_owned(), None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            body,
            "{\"error\":{\"code\":\"REFUND_NOT_FOUND\",\"message\":\"Refund obligation not found.\"}}"
        );
        let (status, _headers, body) = body_text(
            state
                .finance_refund_list(&headers(), "acme", Some("x=1"))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body.contains("FINANCE_REFUND_WORKSPACE_QUERY_INVALID"));
    }
}
