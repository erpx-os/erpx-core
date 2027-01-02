//! Owner-local HTTP ingress for the native Finance group-edition
//! workspace read.
//!
//! Canonical public successor of the TS catch-all GET arm
//! `group-editions`. Transport facts only: registered
//! Host/Holding target, exact origin and an empty query. The
//! Account session, `finance.read` permission, the `finance.advanced`
//! purchased history gate, Holding scope, the enforced-mode fact,
//! and the serializable owner unit (including
//! `lock_finance_group_edition_workspace_sources` and the
//! `read_finance_group_edition_workspace` reader in
//! `finance_group_edition_workspace`) remain composition
//! responsibilities supplied through the backend trait; the router
//! never mints a session, actor, Company scope or permission. The
//! composition backend runs the owner read on the Holding unit and
//! returns its workspace object as the route's `data`, together with
//! the authorized read context built from that same work context
//! (authenticated company and viewer, effective role and held
//! permissions) as `context`. The router validates that context
//! fail-closed and never grants a permission itself.
#[cfg(test)]
use erpx_platform_runtime_server::public::http_support::to_bytes;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    get, header, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type FinanceGroupEditionWorkspaceHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FinanceGroupEditionWorkspaceHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

pub struct FinanceGroupEditionWorkspaceHttpResponse {
    pub data: Value,
    pub context: Value,
}

/// Composition-owned session, authority and owner-unit adapter.
/// The method resolves the full selected WorkContext (including
/// `finance.read`, the `finance.advanced` purchased history gate,
/// Holding scope and the enforced-mode fact), locks the workspace
/// sources and runs the `read_finance_group_edition_workspace`
/// reader on that unit. The returned data is the route's `data`
/// payload and the returned context is the route's `context`
/// envelope, built by composition from that same authorized work
/// context.
pub trait FinanceGroupEditionWorkspaceHttpBackend: Send + Sync {
    fn finance_group_edition_workspace<'a>(
        &'a self,
        request: FinanceGroupEditionWorkspaceHttpRequest<'a>,
    ) -> FinanceGroupEditionWorkspaceHttpFuture<'a, FinanceGroupEditionWorkspaceHttpResponse>;
}

pub struct FinanceGroupEditionWorkspaceHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn FinanceGroupEditionWorkspaceHttpBackend>,
}

/// Explicit trusted configuration about the frontend runtime's NODE_ENV.
/// Supplied by composition, never inferred from Host or headers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FinanceGroupEditionWorkspaceOriginPolicy {
    Production,
    NonProduction,
}

pub struct FinanceGroupEditionWorkspaceHttpState {
    targets: BTreeMap<(String, String), FinanceGroupEditionWorkspaceHttpTarget>,
}

struct ParsedTarget<'a> {
    target: &'a FinanceGroupEditionWorkspaceHttpTarget,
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
        "FINANCE_GROUP_EDITION_WORKSPACE_QUERY_INVALID",
        "Use a valid Finance group-edition workspace query.",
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
    policy: FinanceGroupEditionWorkspaceOriginPolicy,
) -> bool {
    if origin == format!("https://{host}") {
        return true;
    }
    policy == FinanceGroupEditionWorkspaceOriginPolicy::NonProduction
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

fn context_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FINANCE_GROUP_EDITION_WORKSPACE_CONTEXT_INVALID",
        "The Finance group-edition workspace context is unavailable.",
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

fn envelope(response: FinanceGroupEditionWorkspaceHttpResponse) -> Result<Value, BusinessError> {
    authorized_context(&response.context)?;
    Ok(serde_json::json!({"data": response.data, "context": response.context}))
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

impl FinanceGroupEditionWorkspaceHttpState {
    pub fn new(
        targets: Vec<FinanceGroupEditionWorkspaceHttpTarget>,
    ) -> Result<Self, BusinessError> {
        Self::new_with_origin_policy(
            targets,
            FinanceGroupEditionWorkspaceOriginPolicy::Production,
        )
    }

    pub fn new_with_origin_policy(
        targets: Vec<FinanceGroupEditionWorkspaceHttpTarget>,
        policy: FinanceGroupEditionWorkspaceOriginPolicy,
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
                    "FINANCE_GROUP_EDITION_WORKSPACE_HTTP_CONFIGURATION_INVALID",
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
    ) -> FinanceGroupEditionWorkspaceHttpRequest<'a> {
        FinanceGroupEditionWorkspaceHttpRequest {
            host: parsed.host,
            holding_slug: &parsed.target.holding_slug,
            headers,
        }
    }

    /// Exact `GET group-editions` handler used by the Router and tests.
    pub async fn finance_group_edition_workspace(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query_raw: Option<&str>,
    ) -> Response {
        match self.workspace_inner(headers, holding_slug, query_raw).await {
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
        query_raw: Option<&str>,
    ) -> Result<FinanceGroupEditionWorkspaceHttpResponse, BusinessError> {
        let parsed = self.target(headers, holding_slug)?;
        parse_empty_query(query_raw)?;
        parsed
            .target
            .backend
            .finance_group_edition_workspace(Self::request(&parsed, headers))
            .await
    }
}

async fn group_edition_workspace_handler(
    State(state): State<Arc<FinanceGroupEditionWorkspaceHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, _) = request.into_parts();
    state
        .finance_group_edition_workspace(&parts.headers, &slug, parts.uri.query())
        .await
}

/// Owner-local router; composition mounts it on the private native API.
pub fn finance_group_edition_workspace_http_router(
    targets: Vec<FinanceGroupEditionWorkspaceHttpTarget>,
) -> Result<Router, BusinessError> {
    finance_group_edition_workspace_http_router_with_origin_policy(
        targets,
        FinanceGroupEditionWorkspaceOriginPolicy::Production,
    )
}

pub fn finance_group_edition_workspace_http_router_with_origin_policy(
    targets: Vec<FinanceGroupEditionWorkspaceHttpTarget>,
    policy: FinanceGroupEditionWorkspaceOriginPolicy,
) -> Result<Router, BusinessError> {
    let state = FinanceGroupEditionWorkspaceHttpState::new_with_origin_policy(targets, policy)?;
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/group-editions",
            get(group_edition_workspace_handler),
        )
        .with_state(Arc::new(state)))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeBackend {
        error: Option<(FailureKind, &'static str, &'static str)>,
        context: Value,
    }

    impl FakeBackend {
        fn finish(
            &self,
            value: FinanceGroupEditionWorkspaceHttpResponse,
        ) -> FinanceGroupEditionWorkspaceHttpFuture<'_, FinanceGroupEditionWorkspaceHttpResponse>
        {
            match self.error {
                Some((kind, code, message)) => {
                    Box::pin(async move { Err(BusinessError::new(kind, code, message)) })
                }
                None => Box::pin(async move { Ok(value) }),
            }
        }
    }

    impl FinanceGroupEditionWorkspaceHttpBackend for FakeBackend {
        fn finance_group_edition_workspace<'a>(
            &'a self,
            _request: FinanceGroupEditionWorkspaceHttpRequest<'a>,
        ) -> FinanceGroupEditionWorkspaceHttpFuture<'a, FinanceGroupEditionWorkspaceHttpResponse>
        {
            self.finish(FinanceGroupEditionWorkspaceHttpResponse {
                data: serde_json::json!({"editions": [{"id": "edition-1"}], "pairs": []}),
                context: self.context.clone(),
            })
        }
    }

    fn valid_context() -> Value {
        serde_json::json!({
            "companyId": "co-1",
            "permissions": ["finance.read"],
            "role": "accountant",
            "userId": "user-1"
        })
    }

    fn fake_state(
        error: Option<(FailureKind, &'static str, &'static str)>,
    ) -> FinanceGroupEditionWorkspaceHttpState {
        fake_state_with_context(error, valid_context())
    }

    fn fake_state_with_context(
        error: Option<(FailureKind, &'static str, &'static str)>,
        context: Value,
    ) -> FinanceGroupEditionWorkspaceHttpState {
        FinanceGroupEditionWorkspaceHttpState::new(vec![FinanceGroupEditionWorkspaceHttpTarget {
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

    async fn body_text(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    #[tokio::test]
    async fn workspace_success() {
        let state = fake_state(None);
        let (status, body) = body_text(
            state
                .finance_group_edition_workspace(&headers(), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        let root: Value = serde_json::from_str(&body).expect("envelope json");
        assert_eq!(
            root["data"],
            serde_json::json!({"editions": [{"id": "edition-1"}], "pairs": []})
        );
        assert_eq!(root["context"], valid_context());
        assert_eq!(root["context"]["companyId"], "co-1");
        assert_eq!(root["context"]["role"], "accountant");
        assert_eq!(root["context"]["userId"], "user-1");
        assert_eq!(root["context"]["permissions"], serde_json::json!(["finance.read"]));
    }

    #[tokio::test]
    async fn context_without_read_and_malformed_context_fail_closed() {
        let denied = serde_json::json!({
            "companyId": "co-1",
            "permissions": ["finance.write"],
            "role": "accountant",
            "userId": "user-1"
        });
        let state = fake_state_with_context(None, denied);
        let (status, body) = body_text(
            state
                .finance_group_edition_workspace(&headers(), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(body.contains("FINANCE_PERMISSION_REQUIRED"));
        assert!(!body.contains("edition-1"));
        for malformed in [
            serde_json::json!({"companyId": "co-1", "permissions": ["finance.read"], "role": "accountant"}),
            serde_json::json!({"companyId": "co-1", "permissions": [""], "role": "accountant", "userId": "user-1"}),
            serde_json::json!(["finance.read"]),
        ] {
            let state = fake_state_with_context(None, malformed);
            let (status, body) = body_text(
                state
                    .finance_group_edition_workspace(&headers(), "acme", None)
                    .await,
            )
            .await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
            assert!(body.contains("FINANCE_GROUP_EDITION_WORKSPACE_CONTEXT_INVALID"));
            assert!(!body.contains("edition-1"));
        }
    }

    #[tokio::test]
    async fn backend_error_and_bad_query_pins() {
        let state = fake_state(Some((
            FailureKind::Forbidden,
            "HOLDING_FINANCE_REQUIRED",
            "Group reporting requires Holding Finance authority.",
        )));
        let (status, body) = body_text(
            state
                .finance_group_edition_workspace(&headers(), "acme", None)
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            body,
            "{\"error\":{\"code\":\"HOLDING_FINANCE_REQUIRED\",\"message\":\"Group reporting requires Holding Finance authority.\"}}"
        );
        let (status, body) = body_text(
            state
                .finance_group_edition_workspace(&headers(), "acme", Some("x=1"))
                .await,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(body.contains("FINANCE_GROUP_EDITION_WORKSPACE_QUERY_INVALID"));
    }
}
