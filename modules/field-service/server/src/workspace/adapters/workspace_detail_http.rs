//! Native Field Service workspace/detail axum ingress (owner-local port).
//!
//! Exact paths (composition mounts the router; retained Next routes are not
//! deleted by this crate):
//! - `GET /api/v1/holdings/{holding_slug}/field-service/workspace`
//! - `GET /api/v1/holdings/{holding_slug}/field-service/orders/{id}/detail`
//!
//! Transport facts only: exact registered Host/Holding pair, exact browser
//! Origin when present, closed order identifier, no query string, empty body,
//! and error mapping — mirroring `reservation_read_http`. The backend is the
//! composition port: it resolves the Account session/current Company scope and
//! executes the existing owner SQL on a serializable unit —
//! `lock_workspace_sources` + `read_workspace_rows` for workspace, and
//! `lock_detail_sources` + `read_detail_rows` for detail
//! ([`crate::workspace::adapters::workspace`], [`crate::workspace::adapters::detail`]). No SQL, plan
//! or TypeScript fallback is accepted from the wire. Returned payload keeps
//! the retained `{context,data}` envelope; detail additionally pins
//! `data.order.id` to the path id (the retired TS reader made the same check).
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type FieldWorkspaceDetailFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct FieldWorkspaceRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub holding_id: &'a str,
    pub headers: &'a HeaderMap,
}
pub struct FieldDetailRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub holding_id: &'a str,
    pub order_id: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition executes the owner SQL reads above and returns the exact
/// `{context,data}` payload the retained routes returned.
pub trait FieldWorkspaceDetailBackend: Send + Sync {
    fn workspace<'a>(
        &'a self,
        request: FieldWorkspaceRequest<'a>,
    ) -> FieldWorkspaceDetailFuture<'a, Value>;
    fn detail<'a>(
        &'a self,
        request: FieldDetailRequest<'a>,
    ) -> FieldWorkspaceDetailFuture<'a, Value>;
}

pub struct FieldWorkspaceDetailTarget {
    pub host: String,
    pub holding_slug: String,
    pub holding_id: String,
    pub origin: String,
    pub backend: Arc<dyn FieldWorkspaceDetailBackend>,
}

pub struct FieldWorkspaceDetailState {
    targets: BTreeMap<(String, String), FieldWorkspaceDetailTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "FIELD_SERVICE_WORKSPACE_DETAIL_INVALID",
        "Use one bounded Field workspace or detail read.",
    )
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "FIELD_SERVICE_WORKSPACE_DETAIL_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FIELD_SERVICE_WORKSPACE_DETAIL_SOURCE_INVALID",
        "The native Field workspace response is unavailable.",
    )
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
fn bounded(value: Value) -> Response {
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
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.chars().count())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}
fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}
/// Closed order id: same admission as the retired detail reader
/// (non-empty, no `/` or `\`); control characters are also refused.
fn valid_order_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= 2 * 1024 * 1024
        && !id.contains('/')
        && !id.contains('\\')
        && !id.chars().any(char::is_control)
}
/// Pin the `{context,data}` envelope; for detail, `data.order.id` must equal
/// the path id. Returns the payload unchanged when valid.
pub fn project_workspace_detail(
    value: Value,
    order_id: Option<&str>,
) -> Result<Value, BusinessError> {
    let object = value.as_object().ok_or_else(source_invalid)?;
    if !object.get("context").is_some_and(Value::is_object)
        || !object.get("data").is_some_and(Value::is_object)
    {
        return Err(source_invalid());
    }
    if let Some(order_id) = order_id {
        let data_order_id = value
            .get("data")
            .and_then(|data| data.get("order"))
            .and_then(|order| order.get("id"))
            .and_then(Value::as_str);
        if data_order_id != Some(order_id) {
            return Err(source_invalid());
        }
    }
    Ok(value)
}

impl FieldWorkspaceDetailState {
    pub fn new(targets: Vec<FieldWorkspaceDetailTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || !valid_slug(&target.holding_slug)
                || target.holding_id.is_empty()
                || target.holding_id.chars().count() > 200
                || !valid_origin(&target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(configuration_invalid());
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        slug: &str,
    ) -> Result<&'a FieldWorkspaceDetailTarget, BusinessError> {
        let host = unique_header(headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), slug.to_owned()))
            .ok_or_else(missing)?;
        if unique_header(headers, header::ORIGIN)?.is_some_and(|origin| origin != target.origin) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        Ok(target)
    }

    /// Socket-free dispatch used by the axum handlers and parity tests.
    /// Branch order matches the composition predecessor and
    /// `reservation_read_http`: exact Host/Holding target and browser
    /// Origin, then query, then empty body, then the backend read.
    pub async fn workspace(&self, headers: &HeaderMap, slug: &str) -> Response {
        self.workspace_dispatch(headers, slug, false, true).await
    }
    async fn workspace_dispatch(
        &self,
        headers: &HeaderMap,
        slug: &str,
        has_query: bool,
        body_empty: bool,
    ) -> Response {
        match self
            .workspace_inner(headers, slug, has_query, body_empty)
            .await
        {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }
    async fn workspace_inner(
        &self,
        headers: &HeaderMap,
        slug: &str,
        has_query: bool,
        body_empty: bool,
    ) -> Result<Value, BusinessError> {
        let target = self.target(headers, slug)?;
        if has_query || !body_empty {
            return Err(malformed());
        }
        let value = target
            .backend
            .workspace(FieldWorkspaceRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                holding_id: &target.holding_id,
                headers,
            })
            .await?;
        project_workspace_detail(value, None)
    }

    pub async fn detail(&self, headers: &HeaderMap, slug: &str, order_id: &str) -> Response {
        self.detail_dispatch(headers, slug, order_id, false, true)
            .await
    }
    async fn detail_dispatch(
        &self,
        headers: &HeaderMap,
        slug: &str,
        order_id: &str,
        has_query: bool,
        body_empty: bool,
    ) -> Response {
        match self
            .detail_inner(headers, slug, order_id, has_query, body_empty)
            .await
        {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }
    async fn detail_inner(
        &self,
        headers: &HeaderMap,
        slug: &str,
        order_id: &str,
        has_query: bool,
        body_empty: bool,
    ) -> Result<Value, BusinessError> {
        // Predecessor order (composition `read_detail`, as in
        // `reservation_read_http`): exact Host/Holding target and browser
        // Origin resolve before query, the closed order id, and body, so a
        // bad id or query with a wrong Origin is 403, not 404 or 422.
        let target = self.target(headers, slug)?;
        if has_query {
            return Err(malformed());
        }
        if !valid_order_id(order_id) {
            return Err(missing());
        }
        if !body_empty {
            return Err(malformed());
        }
        let value = target
            .backend
            .detail(FieldDetailRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                holding_id: &target.holding_id,
                order_id,
                headers,
            })
            .await?;
        project_workspace_detail(value, Some(order_id))
    }
}

/// Build the exact Holding-target workspace/detail router. Every target must
/// be a distinct registered host/slug pair with a valid browser Origin and a
/// non-empty Holding identifier.
pub fn field_workspace_detail_router(
    targets: Vec<FieldWorkspaceDetailTarget>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/field-service/workspace",
            get(read_workspace),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/field-service/orders/{id}/detail",
            get(read_detail),
        )
        .with_state(Arc::new(FieldWorkspaceDetailState::new(targets)?)))
}

async fn read_workspace(
    State(state): State<Arc<FieldWorkspaceDetailState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let has_query = request.uri().query().is_some();
    let headers = request.headers().clone();
    let body_empty = to_bytes(request.into_body(), 0).await.is_ok();
    state
        .workspace_dispatch(&headers, &slug, has_query, body_empty)
        .await
}

async fn read_detail(
    State(state): State<Arc<FieldWorkspaceDetailState>>,
    Path((slug, id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let has_query = request.uri().query().is_some();
    let headers = request.headers().clone();
    let body_empty = to_bytes(request.into_body(), 0).await.is_ok();
    state
        .detail_dispatch(&headers, &slug, &id, has_query, body_empty)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origin_slug_and_order_admission_is_closed() {
        assert!(valid_origin("https://acme.jesadakorn.com"));
        assert!(!valid_origin("http://acme.jesadakorn.com"));
        assert!(!valid_origin("https://acme.jesadakorn.com/path"));
        assert!(valid_slug("acme"));
        assert!(!valid_slug("Acme"));
        assert!(valid_order_id("order-1"));
        assert!(!valid_order_id(""));
        assert!(!valid_order_id("a/b"));
        assert!(!valid_order_id("a\\b"));
        assert!(!valid_order_id("a\nb"));
    }

    #[test]
    fn order_and_holding_bounds_count_unicode_scalars() {
        assert!(valid_order_id(&"😀".repeat(1024 * 1024)));
        assert!(valid_order_id(&"ก".repeat(2 * 1024 * 1024)));
        assert!(!valid_order_id(&"ก".repeat(2 * 1024 * 1025)));
        assert!(FieldWorkspaceDetailState::new(vec![FieldWorkspaceDetailTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            holding_id: "ก".repeat(200),
            origin: "https://acme.jesadakorn.com".into(),
            backend: Arc::new(Noop),
        }])
        .is_ok());
        assert!(FieldWorkspaceDetailState::new(vec![FieldWorkspaceDetailTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            holding_id: "ก".repeat(201),
            origin: "https://acme.jesadakorn.com".into(),
            backend: Arc::new(Noop),
        }])
        .is_err());
    }

    #[test]
    fn projection_pins_envelope_and_detail_order() {
        let workspace = serde_json::json!({"context":{},"data":{"orders":[]}});
        assert!(project_workspace_detail(workspace, None).is_ok());
        let detail = serde_json::json!({"context":{},"data":{"order":{"id":"o1"}}});
        assert!(project_workspace_detail(detail.clone(), Some("o1")).is_ok());
        assert!(project_workspace_detail(detail, Some("o2")).is_err());
        assert!(project_workspace_detail(serde_json::json!({"data":{}}), None).is_err());
        assert!(project_workspace_detail(serde_json::json!([]), None).is_err());
    }

    struct Noop;
    impl FieldWorkspaceDetailBackend for Noop {
        fn workspace<'a>(
            &'a self,
            _: FieldWorkspaceRequest<'a>,
        ) -> FieldWorkspaceDetailFuture<'a, Value> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ))
            })
        }
        fn detail<'a>(
            &'a self,
            _: FieldDetailRequest<'a>,
        ) -> FieldWorkspaceDetailFuture<'a, Value> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::NotFound,
                    "NOT_FOUND",
                    "Not found.",
                ))
            })
        }
    }

    #[test]
    fn configured_targets_must_be_distinct() {
        let target = || FieldWorkspaceDetailTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            holding_id: "holding".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend: Arc::new(Noop),
        };
        assert!(FieldWorkspaceDetailState::new(vec![target()]).is_ok());
        assert!(FieldWorkspaceDetailState::new(vec![target(), target()]).is_err());
        let mut bad = target();
        bad.origin = "http://acme.jesadakorn.com".into();
        assert!(FieldWorkspaceDetailState::new(vec![bad]).is_err());
    }

    #[test]
    fn configuration_error_exact_code() {
        let target = FieldWorkspaceDetailTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            holding_id: "h1".into(),
            origin: "http://acme.jesadakorn.com".into(),
            backend: Arc::new(Noop),
        };
        let error = field_workspace_detail_router(vec![target]).unwrap_err();
        assert_eq!(error.code, "FIELD_SERVICE_WORKSPACE_DETAIL_CONFIG_INVALID");
        assert_eq!(
            error.message,
            "Use exact distinct registered Holding targets."
        );
        assert_eq!(error.kind, FailureKind::InvalidInput);
    }

    struct Fake {
        workspace: Value,
        detail: Value,
    }
    impl FieldWorkspaceDetailBackend for Fake {
        fn workspace<'a>(
            &'a self,
            _: FieldWorkspaceRequest<'a>,
        ) -> FieldWorkspaceDetailFuture<'a, Value> {
            let value = self.workspace.clone();
            Box::pin(async move { Ok(value) })
        }
        fn detail<'a>(
            &'a self,
            _: FieldDetailRequest<'a>,
        ) -> FieldWorkspaceDetailFuture<'a, Value> {
            let value = self.detail.clone();
            Box::pin(async move { Ok(value) })
        }
    }

    struct FailFake;
    impl FieldWorkspaceDetailBackend for FailFake {
        fn workspace<'a>(
            &'a self,
            _: FieldWorkspaceRequest<'a>,
        ) -> FieldWorkspaceDetailFuture<'a, Value> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "BACKEND_DENIED",
                    "Backend denied.",
                ))
            })
        }
        fn detail<'a>(
            &'a self,
            _: FieldDetailRequest<'a>,
        ) -> FieldWorkspaceDetailFuture<'a, Value> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "BACKEND_DENIED",
                    "Backend denied.",
                ))
            })
        }
    }

    fn state_with(backend: Arc<dyn FieldWorkspaceDetailBackend>) -> FieldWorkspaceDetailState {
        FieldWorkspaceDetailState::new(vec![FieldWorkspaceDetailTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            holding_id: "h1".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend,
        }])
        .unwrap()
    }
    fn good_headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, "acme.jesadakorn.com".parse().unwrap());
        headers.insert(
            header::ORIGIN,
            "https://acme.jesadakorn.com".parse().unwrap(),
        );
        headers
    }
    fn wrong_origin_headers() -> HeaderMap {
        let mut headers = good_headers();
        headers.insert(header::ORIGIN, "https://other.example.com".parse().unwrap());
        headers
    }
    async fn status_and_body(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }
    const NOT_FOUND_BODY: &str = "{\"error\":{\"code\":\"NOT_FOUND\",\"message\":\"Not found.\"}}";
    const MALFORMED_BODY: &str = "{\"error\":{\"code\":\"FIELD_SERVICE_WORKSPACE_DETAIL_INVALID\",\"message\":\"Use one bounded Field workspace or detail read.\"}}";
    const ORIGIN_BODY: &str =
        "{\"error\":{\"code\":\"ORIGIN_FORBIDDEN\",\"message\":\"Use the application origin.\"}}";
    const SOURCE_BODY: &str = "{\"error\":{\"code\":\"FIELD_SERVICE_WORKSPACE_DETAIL_SOURCE_INVALID\",\"message\":\"The native Field workspace response is unavailable.\"}}";

    #[tokio::test]
    async fn workspace_success_exact_bytes_and_cache_headers() {
        let payload =
            serde_json::json!({"context":{"userId":"u1"},"data":{"orders":[],"workspaceKey":"k"}});
        let state = state_with(Arc::new(Fake {
            workspace: payload.clone(),
            detail: payload.clone(),
        }));
        let response = state.workspace(&good_headers(), "acme").await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        assert_eq!(
            response.headers().get(header::REFERRER_POLICY).unwrap(),
            "no-referrer"
        );
        assert_eq!(
            response
                .headers()
                .get(header::X_CONTENT_TYPE_OPTIONS)
                .unwrap(),
            "nosniff"
        );
        assert_eq!(
            response.headers().get(header::CONTENT_TYPE).unwrap(),
            "application/json"
        );
        let (_, body) = status_and_body(response).await;
        assert_eq!(body, serde_json::to_string(&payload).unwrap());
    }

    #[tokio::test]
    async fn detail_success_exact_bytes_and_cache_headers() {
        let payload = serde_json::json!({"context":{"userId":"u1"},"data":{"order":{"id":"o1"}}});
        let state = state_with(Arc::new(Fake {
            workspace: payload.clone(),
            detail: payload.clone(),
        }));
        let response = state.detail(&good_headers(), "acme", "o1").await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        let (_, body) = status_and_body(response).await;
        assert_eq!(body, serde_json::to_string(&payload).unwrap());
    }

    #[tokio::test]
    async fn workspace_error_branches_exact_bytes() {
        let payload = serde_json::json!({"context":{},"data":{}});
        let state = state_with(Arc::new(Fake {
            workspace: payload.clone(),
            detail: payload,
        }));
        assert_eq!(
            status_and_body(state.workspace(&good_headers(), "other").await).await,
            (StatusCode::NOT_FOUND, NOT_FOUND_BODY.to_owned())
        );
        assert_eq!(
            status_and_body(state.workspace(&HeaderMap::new(), "acme").await).await,
            (StatusCode::NOT_FOUND, NOT_FOUND_BODY.to_owned())
        );
        assert_eq!(
            status_and_body(state.workspace(&wrong_origin_headers(), "acme").await).await,
            (StatusCode::FORBIDDEN, ORIGIN_BODY.to_owned())
        );
        let mut duplicate = good_headers();
        duplicate.append(header::HOST, "acme.jesadakorn.com".parse().unwrap());
        assert_eq!(
            status_and_body(state.workspace(&duplicate, "acme").await).await,
            (StatusCode::UNPROCESSABLE_ENTITY, MALFORMED_BODY.to_owned())
        );
        // Backend BusinessError passes through verbatim (status/code/message).
        let failing = state_with(Arc::new(FailFake));
        assert_eq!(
            status_and_body(failing.workspace(&good_headers(), "acme").await).await,
            (
                StatusCode::FORBIDDEN,
                "{\"error\":{\"code\":\"BACKEND_DENIED\",\"message\":\"Backend denied.\"}}"
                    .to_owned()
            )
        );
        // Backend payload without the {context,data} envelope is unavailable.
        let bare = state_with(Arc::new(Fake {
            workspace: serde_json::json!({"data":{}}),
            detail: serde_json::json!({"data":{}}),
        }));
        assert_eq!(
            status_and_body(bare.workspace(&good_headers(), "acme").await).await,
            (StatusCode::SERVICE_UNAVAILABLE, SOURCE_BODY.to_owned())
        );
    }

    #[tokio::test]
    async fn detail_error_branches_exact_bytes() {
        let payload = serde_json::json!({"context":{},"data":{"order":{"id":"o1"}}});
        let state = state_with(Arc::new(Fake {
            workspace: payload.clone(),
            detail: payload,
        }));
        // Closed id admission after target+Origin resolution.
        assert_eq!(
            status_and_body(state.detail(&good_headers(), "acme", "a/b").await).await,
            (StatusCode::NOT_FOUND, NOT_FOUND_BODY.to_owned())
        );
        // Wrong Origin wins over a bad id (composition predecessor order).
        assert_eq!(
            status_and_body(state.detail(&wrong_origin_headers(), "acme", "a/b").await).await,
            (StatusCode::FORBIDDEN, ORIGIN_BODY.to_owned())
        );
        // Backend order id differing from the path id is unavailable, not leaked.
        let mismatched = serde_json::json!({"context":{},"data":{"order":{"id":"other"}}});
        let state = state_with(Arc::new(Fake {
            workspace: mismatched.clone(),
            detail: mismatched,
        }));
        assert_eq!(
            status_and_body(state.detail(&good_headers(), "acme", "o1").await).await,
            (StatusCode::SERVICE_UNAVAILABLE, SOURCE_BODY.to_owned())
        );
    }

    struct Probe {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
    }
    impl FieldWorkspaceDetailBackend for Probe {
        fn workspace<'a>(
            &'a self,
            request: FieldWorkspaceRequest<'a>,
        ) -> FieldWorkspaceDetailFuture<'a, Value> {
            self.seen.lock().unwrap().push(format!(
                "workspace:{}:{}:{}",
                request.host, request.holding_slug, request.holding_id
            ));
            Box::pin(async {
                Ok(
                    serde_json::json!({"context":{"userId":"u1"},"data":{"orders":[],"workspaceKey":"k"}}),
                )
            })
        }
        fn detail<'a>(
            &'a self,
            request: FieldDetailRequest<'a>,
        ) -> FieldWorkspaceDetailFuture<'a, Value> {
            self.seen.lock().unwrap().push(format!(
                "detail:{}:{}:{}:{}",
                request.host, request.holding_slug, request.holding_id, request.order_id
            ));
            let order_id = request.order_id.to_owned();
            Box::pin(async move {
                Ok(serde_json::json!({"context":{"userId":"u1"},"data":{"order":{"id":order_id}}}))
            })
        }
    }

    async fn start(
        backend: Arc<dyn FieldWorkspaceDetailBackend>,
    ) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let router = field_workspace_detail_router(vec![FieldWorkspaceDetailTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            holding_id: "h1".into(),
            origin: "https://acme.jesadakorn.com".into(),
            backend,
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }
    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, String, String) {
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
        let (head, body) = text.split_once("\r\n\r\n").unwrap();
        (status, head.to_lowercase(), body.to_owned())
    }
    fn get(path: &str, host: &str, origin: Option<&str>) -> String {
        let origin_header = origin.map_or(String::new(), |value| format!("Origin: {value}\r\n"));
        format!("GET {path} HTTP/1.1\r\nHost: {host}\r\n{origin_header}Connection: close\r\n\r\n")
    }
    const GOOD_HOST: &str = "acme.jesadakorn.com";
    const GOOD_ORIGIN: &str = "https://acme.jesadakorn.com";
    const WORKSPACE_PATH: &str = "/api/v1/holdings/acme/field-service/workspace";
    const DETAIL_PATH: &str = "/api/v1/holdings/acme/field-service/orders/o1/detail";

    #[tokio::test]
    async fn live_router_pins_success_bytes_headers_and_forwarding() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (addr, server) = start(Arc::new(Probe { seen: seen.clone() })).await;
        let (status, head, body) =
            http(addr, &get(WORKSPACE_PATH, GOOD_HOST, Some(GOOD_ORIGIN))).await;
        assert_eq!(status, 200);
        assert!(head.contains("content-type: application/json"));
        assert!(head.contains("cache-control: private, no-store"));
        assert!(head.contains("referrer-policy: no-referrer"));
        assert!(head.contains("x-content-type-options: nosniff"));
        assert_eq!(
            body,
            r#"{"context":{"userId":"u1"},"data":{"orders":[],"workspaceKey":"k"}}"#
        );
        let (status, head, body) =
            http(addr, &get(DETAIL_PATH, GOOD_HOST, Some(GOOD_ORIGIN))).await;
        assert_eq!(status, 200);
        assert!(head.contains("cache-control: private, no-store"));
        assert!(head.contains("referrer-policy: no-referrer"));
        assert!(head.contains("x-content-type-options: nosniff"));
        assert_eq!(
            body,
            r#"{"context":{"userId":"u1"},"data":{"order":{"id":"o1"}}}"#
        );
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "workspace:acme.jesadakorn.com:acme:h1",
                "detail:acme.jesadakorn.com:acme:h1:o1"
            ]
        );
        server.abort();
    }

    #[tokio::test]
    async fn live_router_pins_error_bytes_and_branch_order() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (addr, server) = start(Arc::new(Probe { seen: seen.clone() })).await;
        async fn call(addr: std::net::SocketAddr, raw: &str) -> (u16, String) {
            let (status, _, body) = http(addr, raw).await;
            (status, body)
        }
        assert_eq!(
            call(
                addr,
                &get(
                    "/api/v1/holdings/other/field-service/workspace",
                    GOOD_HOST,
                    Some(GOOD_ORIGIN)
                )
            )
            .await,
            (404, NOT_FOUND_BODY.to_owned())
        );
        assert_eq!(
            call(
                addr,
                &get(WORKSPACE_PATH, "unknown.example.com", Some(GOOD_ORIGIN))
            )
            .await,
            (404, NOT_FOUND_BODY.to_owned())
        );
        assert_eq!(
            call(
                addr,
                &get(WORKSPACE_PATH, GOOD_HOST, Some("https://other.example.com"))
            )
            .await,
            (403, ORIGIN_BODY.to_owned())
        );
        assert_eq!(
            call(
                addr,
                &get(
                    &format!("{WORKSPACE_PATH}?x=1"),
                    GOOD_HOST,
                    Some(GOOD_ORIGIN)
                )
            )
            .await,
            (422, MALFORMED_BODY.to_owned())
        );
        // Predecessor order: target/Origin resolve before query and body, so
        // a query or body with a wrong Origin is 403 and with an unknown
        // Holding is 404, not 422 (mirrors `reservation_read_http`).
        assert_eq!(
            call(
                addr,
                &get(
                    &format!("{WORKSPACE_PATH}?x=1"),
                    GOOD_HOST,
                    Some("https://other.example.com")
                )
            )
            .await,
            (403, ORIGIN_BODY.to_owned())
        );
        assert_eq!(
            call(
                addr,
                &get(
                    "/api/v1/holdings/other/field-service/workspace?x=1",
                    GOOD_HOST,
                    Some(GOOD_ORIGIN)
                )
            )
            .await,
            (404, NOT_FOUND_BODY.to_owned())
        );
        let with_body = format!(
            "GET {WORKSPACE_PATH} HTTP/1.1\r\nHost: {GOOD_HOST}\r\nOrigin: {GOOD_ORIGIN}\r\nContent-Length: 1\r\nConnection: close\r\n\r\nx"
        );
        assert_eq!(
            call(addr, &with_body).await,
            (422, MALFORMED_BODY.to_owned())
        );
        let body_wrong_origin = with_body.replace(GOOD_ORIGIN, "https://other.example.com");
        assert_eq!(
            call(addr, &body_wrong_origin).await,
            (403, ORIGIN_BODY.to_owned())
        );
        assert_eq!(
            call(
                addr,
                &get(
                    "/api/v1/holdings/acme/field-service/orders/a%2Fb/detail",
                    GOOD_HOST,
                    Some(GOOD_ORIGIN)
                )
            )
            .await,
            (404, NOT_FOUND_BODY.to_owned())
        );
        assert_eq!(
            call(
                addr,
                &get(
                    &format!("{DETAIL_PATH}?x=1"),
                    GOOD_HOST,
                    Some("https://other.example.com")
                )
            )
            .await,
            (403, ORIGIN_BODY.to_owned())
        );
        let post = format!(
            "POST {WORKSPACE_PATH} HTTP/1.1\r\nHost: {GOOD_HOST}\r\nOrigin: {GOOD_ORIGIN}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        assert_eq!(call(addr, &post).await, (405, String::new()));
        assert_eq!(
            call(
                addr,
                &get(&format!("{WORKSPACE_PATH}/"), GOOD_HOST, Some(GOOD_ORIGIN))
            )
            .await,
            (404, String::new())
        );
        assert!(seen.lock().unwrap().is_empty());
        server.abort();

        let (addr, server) = start(Arc::new(FailFake)).await;
        assert_eq!(
            call(addr, &get(WORKSPACE_PATH, GOOD_HOST, Some(GOOD_ORIGIN))).await,
            (
                403,
                "{\"error\":{\"code\":\"BACKEND_DENIED\",\"message\":\"Backend denied.\"}}"
                    .to_owned()
            )
        );
        server.abort();

        let mismatched = serde_json::json!({"context":{},"data":{"order":{"id":"other"}}});
        let (addr, server) = start(Arc::new(Fake {
            workspace: mismatched.clone(),
            detail: mismatched,
        }))
        .await;
        assert_eq!(
            call(addr, &get(DETAIL_PATH, GOOD_HOST, Some(GOOD_ORIGIN))).await,
            (503, SOURCE_BODY.to_owned())
        );
        server.abort();
    }
}
