//! Native Identity Access role/review HTTP ingress.
//!
//! Transport facts only: registered Host/Holding targets, bounded JSON commands,
//! strict Idempotency-Key and business-error mapping. Normal Account session
//! resolution, selected Company/branch/department scope, current IAM authority,
//! the permission catalogue and the serializable owner unit remain composition
//! responsibilities behind [`IamRolesReviewsHttpBackend`].
use crate::domain::iam_roles::{
    AccessReviewCampaignInput, AccessReviewCancelInput, AccessReviewDecisionInput,
    ReviewDecisionInput, RoleSaveInput, request_invalid,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;

pub type IamRolesReviewsHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub enum IamRolesReviewsHttpCommand {
    SaveRole {
        input: RoleSaveInput,
        idempotency_key: String,
    },
    DecideReview {
        review_id: String,
        input: ReviewDecisionInput,
        idempotency_key: String,
    },
    StartAccessReview {
        input: AccessReviewCampaignInput,
        idempotency_key: String,
    },
    DecideAccessReviewItem {
        item_id: String,
        input: AccessReviewDecisionInput,
        idempotency_key: String,
    },
    CancelAccessReview {
        campaign_id: String,
        input: AccessReviewCancelInput,
        idempotency_key: String,
    },
}

pub struct IamRolesReviewsHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: IamRolesReviewsHttpCommand,
}

/// Platform ingress has no Holding slug: the registered Host identifies the
/// Platform Company and the backend resolves the Platform assignment itself.
pub struct IamPlatformRolesReviewsHttpRequest<'a> {
    pub host: &'a str,
    pub headers: &'a HeaderMap,
    pub command: IamRolesReviewsHttpCommand,
}

#[derive(Clone, Debug)]
pub struct IamRolesReviewsHttpResponse {
    /// Owner data. The backend adds the validated current context.
    pub data: Value,
    pub context: Value,
}

impl IamRolesReviewsHttpResponse {
    pub fn value(self) -> Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned Account session, scope, catalogue and owner-unit adapter.
/// The router never mints a session, actor, Company, permission or role.
pub trait IamRolesReviewsHttpBackend: Send + Sync {
    fn execute<'a>(
        &'a self,
        request: IamRolesReviewsHttpRequest<'a>,
    ) -> IamRolesReviewsHttpFuture<'a, IamRolesReviewsHttpResponse>;

    /// The same command/response contract for the Platform namespace. Holding
    /// backends keep the fail-closed default; the Platform composition backend
    /// resolves the Platform actor and executes the owner handlers.
    fn execute_platform<'a>(
        &'a self,
        _request: IamPlatformRolesReviewsHttpRequest<'a>,
    ) -> IamRolesReviewsHttpFuture<'a, IamRolesReviewsHttpResponse> {
        Box::pin(async { Err(missing()) })
    }
}

pub struct IamRolesReviewsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn IamRolesReviewsHttpBackend>,
}

/// Registered Platform Host target. There is no Holding slug in the path; the
/// composition backend supplies the Platform Company/assignment actor.
pub struct IamPlatformRolesReviewsHttpTarget {
    pub host: String,
    /// Exact browser origin for this registered Platform Host, for example
    /// `https://erpx-internal.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn IamRolesReviewsHttpBackend>,
}

struct IamRolesReviewsHttpState {
    targets: BTreeMap<(String, String), IamRolesReviewsHttpTarget>,
}

struct IamPlatformRolesReviewsHttpState {
    targets: BTreeMap<String, IamPlatformRolesReviewsHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn malformed() -> BusinessError {
    request_invalid()
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "IAM_ROLES_REVIEWS_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}
fn platform_configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "IAM_PLATFORM_ROLES_REVIEWS_HTTP_CONFIGURATION_INVALID",
        "Use exact distinct registered Platform Host targets.",
    )
}
fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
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
fn valid_id(value: &str) -> bool {
    RecordId::new(value.to_owned()).is_ok()
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b':'))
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
fn bounded(body: Value) -> Response {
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
fn target<'a>(
    state: &'a IamRolesReviewsHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a IamRolesReviewsHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}
fn platform_target<'a>(
    state: &'a IamPlatformRolesReviewsHttpState,
    headers: &HeaderMap,
) -> Result<&'a IamPlatformRolesReviewsHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = state.targets.get(host).ok_or_else(missing)?;
    if unique_header(headers, header::ORIGIN)? != Some(target.origin.as_str()) {
        return Err(origin_forbidden());
    }
    Ok(target)
}
fn ensure_no_query(request: &Request) -> Result<(), BusinessError> {
    match request.uri().query() {
        None | Some("") => Ok(()),
        Some(_) => Err(malformed()),
    }
}
async fn strict_body(request: Request) -> Result<Value, BusinessError> {
    let content_type =
        unique_header(request.headers(), header::CONTENT_TYPE)?.ok_or_else(malformed)?;
    if content_type.split(';').next().map(str::trim) != Some("application/json") {
        return Err(malformed());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| malformed())?;
    if bytes.is_empty() {
        return Err(malformed());
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
    if !value.is_object() {
        return Err(malformed());
    }
    Ok(value)
}
fn strict_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let value =
        unique_header(headers, HeaderName::from_static("idempotency-key"))?.ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Idempotency-Key is required for this identity command.",
            )
        })?;
    CommandKey::new(value.to_owned())?;
    Ok(value.to_owned())
}

pub fn iam_roles_reviews_http_router(
    targets: Vec<IamRolesReviewsHttpTarget>,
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
    Ok(Router::new()
        .route("/api/v1/holdings/{holding_slug}/iam/roles", post(save_role))
        .route(
            "/api/v1/holdings/{holding_slug}/iam/reviews/{review_id}/decide",
            post(decide_review),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/iam/access-reviews",
            post(start_access_review),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/iam/access-review-items/{item_id}/decide",
            post(decide_access_review_item),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/iam/access-reviews/{campaign_id}/cancel",
            post(cancel_access_review),
        )
        .with_state(Arc::new(IamRolesReviewsHttpState {
            targets: configured,
        })))
}

/// Platform namespace ingress for the same five owner commands. Paths carry no
/// Holding slug and the exact browser origin is required on every command.
pub fn iam_platform_roles_reviews_http_router(
    targets: Vec<IamPlatformRolesReviewsHttpTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_origin(&target.origin)
            || target.origin.strip_prefix("https://") != Some(target.host.as_str())
            || configured.insert(target.host.clone(), target).is_some()
        {
            return Err(platform_configuration_invalid());
        }
    }
    Ok(Router::new()
        .route("/api/v1/platform/iam/roles", post(platform_save_role))
        .route(
            "/api/v1/platform/iam/reviews/{review_id}/decide",
            post(platform_decide_review),
        )
        .route(
            "/api/v1/platform/iam/access-reviews",
            post(platform_start_access_review),
        )
        .route(
            "/api/v1/platform/iam/access-review-items/{item_id}/decide",
            post(platform_decide_access_review_item),
        )
        .route(
            "/api/v1/platform/iam/access-reviews/{campaign_id}/cancel",
            post(platform_cancel_access_review),
        )
        .with_state(Arc::new(IamPlatformRolesReviewsHttpState {
            targets: configured,
        })))
}

async fn platform_dispatch(
    state: &IamPlatformRolesReviewsHttpState,
    request: Request,
    build: impl FnOnce(Value, String) -> Result<IamRolesReviewsHttpCommand, BusinessError>,
) -> Response {
    let result = async move {
        let target = platform_target(state, request.headers())?;
        ensure_no_query(&request)?;
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let command = build(body, key)?;
        target
            .backend
            .execute_platform(IamPlatformRolesReviewsHttpRequest {
                host: &target.host,
                headers: &headers,
                command,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn platform_save_role(
    State(state): State<Arc<IamPlatformRolesReviewsHttpState>>,
    request: Request,
) -> Response {
    platform_dispatch(&state, request, |body, key| {
        Ok(IamRolesReviewsHttpCommand::SaveRole {
            input: serde_json::from_value(body).map_err(|_| malformed())?,
            idempotency_key: key,
        })
    })
    .await
}

async fn platform_decide_review(
    State(state): State<Arc<IamPlatformRolesReviewsHttpState>>,
    Path(review_id): Path<String>,
    request: Request,
) -> Response {
    if !valid_id(&review_id) {
        return error_response(missing());
    }
    platform_dispatch(&state, request, move |body, key| {
        Ok(IamRolesReviewsHttpCommand::DecideReview {
            review_id,
            input: serde_json::from_value(body).map_err(|_| malformed())?,
            idempotency_key: key,
        })
    })
    .await
}

async fn platform_start_access_review(
    State(state): State<Arc<IamPlatformRolesReviewsHttpState>>,
    request: Request,
) -> Response {
    platform_dispatch(&state, request, |body, key| {
        Ok(IamRolesReviewsHttpCommand::StartAccessReview {
            input: serde_json::from_value(body).map_err(|_| malformed())?,
            idempotency_key: key,
        })
    })
    .await
}

async fn platform_decide_access_review_item(
    State(state): State<Arc<IamPlatformRolesReviewsHttpState>>,
    Path(item_id): Path<String>,
    request: Request,
) -> Response {
    if !valid_id(&item_id) {
        return error_response(missing());
    }
    platform_dispatch(&state, request, move |body, key| {
        Ok(IamRolesReviewsHttpCommand::DecideAccessReviewItem {
            item_id,
            input: serde_json::from_value(body).map_err(|_| malformed())?,
            idempotency_key: key,
        })
    })
    .await
}

async fn platform_cancel_access_review(
    State(state): State<Arc<IamPlatformRolesReviewsHttpState>>,
    Path(campaign_id): Path<String>,
    request: Request,
) -> Response {
    if !valid_id(&campaign_id) {
        return error_response(missing());
    }
    platform_dispatch(&state, request, move |body, key| {
        Ok(IamRolesReviewsHttpCommand::CancelAccessReview {
            campaign_id,
            input: serde_json::from_value(body).map_err(|_| malformed())?,
            idempotency_key: key,
        })
    })
    .await
}

async fn save_role(
    State(state): State<Arc<IamRolesReviewsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input: RoleSaveInput = serde_json::from_value(body).map_err(|_| malformed())?;
        target
            .backend
            .execute(IamRolesReviewsHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: IamRolesReviewsHttpCommand::SaveRole {
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn decide_review(
    State(state): State<Arc<IamRolesReviewsHttpState>>,
    Path((slug, review_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !valid_id(&review_id) {
            return Err(missing());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input: ReviewDecisionInput = serde_json::from_value(body).map_err(|_| malformed())?;
        target
            .backend
            .execute(IamRolesReviewsHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: IamRolesReviewsHttpCommand::DecideReview {
                    review_id,
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn start_access_review(
    State(state): State<Arc<IamRolesReviewsHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input: AccessReviewCampaignInput =
            serde_json::from_value(body).map_err(|_| malformed())?;
        target
            .backend
            .execute(IamRolesReviewsHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: IamRolesReviewsHttpCommand::StartAccessReview {
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn decide_access_review_item(
    State(state): State<Arc<IamRolesReviewsHttpState>>,
    Path((slug, item_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !valid_id(&item_id) {
            return Err(missing());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input: AccessReviewDecisionInput =
            serde_json::from_value(body).map_err(|_| malformed())?;
        target
            .backend
            .execute(IamRolesReviewsHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: IamRolesReviewsHttpCommand::DecideAccessReviewItem {
                    item_id,
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn cancel_access_review(
    State(state): State<Arc<IamRolesReviewsHttpState>>,
    Path((slug, campaign_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        ensure_no_query(&request)?;
        if !valid_id(&campaign_id) {
            return Err(missing());
        }
        let key = strict_key(request.headers())?;
        let headers = request.headers().clone();
        let body = strict_body(request).await?;
        let input: AccessReviewCancelInput =
            serde_json::from_value(body).map_err(|_| malformed())?;
        target
            .backend
            .execute(IamRolesReviewsHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: IamRolesReviewsHttpCommand::CancelAccessReview {
                    campaign_id,
                    input,
                    idempotency_key: key,
                },
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::serde_json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    struct Probe {
        fail: bool,
        platform: bool,
    }

    impl Probe {
        fn reply(
            &self,
            command: &IamRolesReviewsHttpCommand,
        ) -> Result<IamRolesReviewsHttpResponse, BusinessError> {
            if self.fail {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "ROLE_CHANGED",
                    "Synthetic changed role.",
                ));
            }
            let data = match command {
                IamRolesReviewsHttpCommand::SaveRole { .. } => serde_json::json!({
                    "id": "iam-review-iam-role-key-1",
                    "status": "pending",
                    "roleId": "custom_role",
                    "revision": 2
                }),
                IamRolesReviewsHttpCommand::DecideReview { review_id, .. } => {
                    serde_json::json!({"id": review_id, "status": "approved"})
                }
                IamRolesReviewsHttpCommand::StartAccessReview { .. } => serde_json::json!({
                    "id": "ar-campaign-iam-role-key-1",
                    "status": "open",
                    "version": 1,
                    "itemCount": 1
                }),
                IamRolesReviewsHttpCommand::DecideAccessReviewItem { item_id, .. } => {
                    serde_json::json!({
                        "id": item_id,
                        "campaignId": "ar-campaign-iam-role-key-1",
                        "decision": "keep",
                        "campaignStatus": "completed",
                        "campaignVersion": 3
                    })
                }
                IamRolesReviewsHttpCommand::CancelAccessReview { campaign_id, .. } => {
                    serde_json::json!({
                        "id": campaign_id,
                        "status": "cancelled",
                        "version": 3
                    })
                }
            };
            Ok(IamRolesReviewsHttpResponse {
                data,
                context: serde_json::json!({
                    "userId": if self.platform { "platform-actor" } else { "actor" }
                }),
            })
        }
    }

    impl IamRolesReviewsHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            request: IamRolesReviewsHttpRequest<'a>,
        ) -> IamRolesReviewsHttpFuture<'a, IamRolesReviewsHttpResponse> {
            Box::pin(async move { self.reply(&request.command) })
        }

        fn execute_platform<'a>(
            &'a self,
            request: IamPlatformRolesReviewsHttpRequest<'a>,
        ) -> IamRolesReviewsHttpFuture<'a, IamRolesReviewsHttpResponse> {
            Box::pin(async move { self.reply(&request.command) })
        }
    }

    struct HoldingOnly;

    impl IamRolesReviewsHttpBackend for HoldingOnly {
        fn execute<'a>(
            &'a self,
            _request: IamRolesReviewsHttpRequest<'a>,
        ) -> IamRolesReviewsHttpFuture<'a, IamRolesReviewsHttpResponse> {
            Box::pin(async {
                Ok(IamRolesReviewsHttpResponse {
                    data: serde_json::json!({"id": "unused"}),
                    context: serde_json::json!({"userId": "actor"}),
                })
            })
        }
    }

    fn exact_error(code: &str, message: &str) -> String {
        format!(r#"{{"error":{{"code":"{code}","message":"{message}"}}}}"#)
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
        let bytes = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
            stream.write_all(raw.as_bytes()).await.unwrap();
            let mut bytes = Vec::new();
            stream.read_to_end(&mut bytes).await.unwrap();
            bytes
        })
        .await
        .expect("bounded HTTP test exchange");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let headers = text
            .split("\r\n\r\n")
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, headers, body)
    }

    async fn serve(router: Router) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    fn post(path: &str, host: &str, origin: Option<&str>, key: Option<&str>, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\n{}Content-Type: application/json\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
            origin
                .map(|value| format!("Origin: {value}\r\n"))
                .unwrap_or_default(),
            key.map(|value| format!("Idempotency-Key: {value}\r\n"))
                .unwrap_or_default(),
            body.len()
        )
    }

    fn holding_target(host: &str, slug: &str, fail: bool) -> IamRolesReviewsHttpTarget {
        IamRolesReviewsHttpTarget {
            host: host.into(),
            holding_slug: slug.into(),
            origin: format!("https://{host}"),
            backend: Arc::new(Probe {
                fail,
                platform: false,
            }),
        }
    }

    fn platform_target(host: &str, fail: bool) -> IamPlatformRolesReviewsHttpTarget {
        IamPlatformRolesReviewsHttpTarget {
            host: host.into(),
            origin: format!("https://{host}"),
            backend: Arc::new(Probe {
                fail,
                platform: true,
            }),
        }
    }

    const ROLE: &str = r#"{"name":"Finance reader","expectedVersion":0,"permissions":["iam.read"],"grantablePermissions":["iam.read"],"scopes":["holding"],"reason":"Independent role revision"}"#;
    const REVIEW: &str =
        r#"{"expectedVersion":1,"decision":"approve","reason":"Independent decision"}"#;
    const START: &str =
        r#"{"name":"Quarterly certification","dueAt":86400500,"reason":"Quarterly review"}"#;
    const ITEM: &str =
        r#"{"expectedCampaignVersion":2,"decision":"keep","reason":"Certify access"}"#;
    const CANCEL: &str = r#"{"expectedVersion":2,"reason":"Superseded campaign"}"#;
    const REQUEST_INVALID: (&str, &str) = (
        "IAM_ROLES_REVIEWS_REQUEST_INVALID",
        "Review the identity request and try again.",
    );
    const NOT_FOUND: (&str, &str) = ("NOT_FOUND", "Not found.");
    const KEY_MISSING: (&str, &str) = (
        "COMMAND_KEY_REQUIRED",
        "Idempotency-Key is required for this identity command.",
    );
    const KEY_INVALID: (&str, &str) = (
        "COMMAND_KEY_REQUIRED",
        "Use a valid Idempotency-Key for this action.",
    );
    #[test]
    fn configuration_errors_pin_exact_code_and_message() {
        let duplicate = iam_roles_reviews_http_router(vec![
            holding_target("acme.example.test", "acme", false),
            holding_target("acme.example.test", "acme", false),
        ])
        .unwrap_err();
        assert_eq!(
            duplicate.code,
            "IAM_ROLES_REVIEWS_HTTP_CONFIGURATION_INVALID"
        );
        assert_eq!(
            duplicate.message,
            "Use exact distinct registered Holding targets."
        );
        let bad_slug = iam_roles_reviews_http_router(vec![IamRolesReviewsHttpTarget {
            holding_slug: "Acme".into(),
            ..holding_target("acme.example.test", "acme", false)
        }])
        .unwrap_err();
        assert_eq!(
            bad_slug.code,
            "IAM_ROLES_REVIEWS_HTTP_CONFIGURATION_INVALID"
        );
        assert_eq!(
            bad_slug.message,
            "Use exact distinct registered Holding targets."
        );

        let duplicate = iam_platform_roles_reviews_http_router(vec![
            platform_target("erpx-internal.example.test", false),
            platform_target("erpx-internal.example.test", false),
        ])
        .unwrap_err();
        assert_eq!(
            duplicate.code,
            "IAM_PLATFORM_ROLES_REVIEWS_HTTP_CONFIGURATION_INVALID"
        );
        assert_eq!(
            duplicate.message,
            "Use exact distinct registered Platform Host targets."
        );
        let origin_mismatch =
            iam_platform_roles_reviews_http_router(vec![IamPlatformRolesReviewsHttpTarget {
                origin: "https://other.example.test".into(),
                ..platform_target("erpx-internal.example.test", false)
            }])
            .unwrap_err();
        assert_eq!(
            origin_mismatch.code,
            "IAM_PLATFORM_ROLES_REVIEWS_HTTP_CONFIGURATION_INVALID"
        );
        assert_eq!(
            origin_mismatch.message,
            "Use exact distinct registered Platform Host targets."
        );
    }

    #[tokio::test]
    async fn holding_router_pins_exact_success_and_error_bodies() {
        let router = iam_roles_reviews_http_router(vec![
            holding_target("acme.example.test", "acme", false),
            holding_target("fail.example.test", "fail", true),
        ])
        .unwrap();
        let (addr, server) = serve(router).await;
        let base = "/api/v1/holdings/acme/iam";
        for (path, key, body, data) in [
            (
                format!("{base}/roles"),
                "iam-role-key-1",
                ROLE,
                serde_json::json!({"id":"iam-review-iam-role-key-1","status":"pending","roleId":"custom_role","revision":2}),
            ),
            (
                format!("{base}/reviews/iam-review-iam-role-key-1/decide"),
                "iam-review-key-1",
                REVIEW,
                serde_json::json!({"id":"iam-review-iam-role-key-1","status":"approved"}),
            ),
            (
                format!("{base}/access-reviews"),
                "iam-campaign-key-1",
                START,
                serde_json::json!({"id":"ar-campaign-iam-role-key-1","status":"open","version":1,"itemCount":1}),
            ),
            (
                format!("{base}/access-review-items/ar-item-iam-role-key-1-0/decide"),
                "iam-item-key-1",
                ITEM,
                serde_json::json!({"id":"ar-item-iam-role-key-1-0","campaignId":"ar-campaign-iam-role-key-1","decision":"keep","campaignStatus":"completed","campaignVersion":3}),
            ),
            (
                format!("{base}/access-reviews/ar-campaign-iam-role-key-1/cancel"),
                "iam-cancel-key-1",
                CANCEL,
                serde_json::json!({"id":"ar-campaign-iam-role-key-1","status":"cancelled","version":3}),
            ),
        ] {
            let (status, headers, body) = http(
                addr,
                post(&path, "acme.example.test", None, Some(key), body),
            )
            .await;
            let expected = serde_json::json!({"data": data, "context": {"userId": "actor"}});
            assert_eq!(status, 200, "{path}");
            assert_eq!(body, serde_json::to_string(&expected).unwrap(), "{path}");
            assert!(
                headers.contains("cache-control: private, no-store"),
                "{path}"
            );
            assert!(headers.contains("referrer-policy: no-referrer"), "{path}");
            assert!(
                headers.contains("x-content-type-options: nosniff"),
                "{path}"
            );
        }

        let cases: Vec<(String, u16, String, String)> = vec![
            (
                post("/api/v1/holdings/fail/iam/roles", "fail.example.test", None, Some("iam-role-key-2"), ROLE),
                409,
                exact_error("ROLE_CHANGED", "Synthetic changed role."),
                "backend conflict".into(),
            ),
            (
                post("/api/v1/holdings/other/iam/roles", "acme.example.test", None, Some("iam-role-key-1"), ROLE),
                404,
                exact_error(NOT_FOUND.0, NOT_FOUND.1),
                "unknown holding".into(),
            ),
            (
                post("/api/v1/holdings/acme/iam/reviews/bad%21id/decide", "acme.example.test", None, Some("iam-review-key-2"), REVIEW),
                404,
                exact_error(NOT_FOUND.0, NOT_FOUND.1),
                "bad review id".into(),
            ),
            (
                post("/api/v1/holdings/acme/iam/roles?scope=all", "acme.example.test", None, Some("iam-role-key-1"), ROLE),
                422,
                exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1),
                "query".into(),
            ),
            (
                post("/api/v1/holdings/acme/iam/roles", "acme.example.test", None, None, ROLE),
                422,
                exact_error(KEY_MISSING.0, KEY_MISSING.1),
                "missing key".into(),
            ),
            (
                post("/api/v1/holdings/acme/iam/roles", "acme.example.test", None, Some("short"), ROLE),
                422,
                exact_error(KEY_INVALID.0, KEY_INVALID.1),
                "invalid key".into(),
            ),
            (
                "POST /api/v1/holdings/acme/iam/roles HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: text/plain\r\nIdempotency-Key: iam-role-key-3\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}".to_string(),
                422,
                exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1),
                "bad content type".into(),
            ),
        ];
        for (raw, expected_status, expected_body, label) in cases {
            let (status, _, body) = http(addr, raw).await;
            assert_eq!(status, expected_status, "{label}");
            assert_eq!(body, expected_body, "{label}");
        }
        server.abort();
    }
    #[tokio::test]
    async fn platform_router_pins_exact_success_and_error_bodies() {
        const HOST: &str = "erpx-internal.example.test";
        const ORIGIN: &str = "https://erpx-internal.example.test";
        let router = iam_platform_roles_reviews_http_router(vec![
            platform_target(HOST, false),
            platform_target("fail.example.test", true),
        ])
        .unwrap();
        let (addr, server) = serve(router).await;
        let base = "/api/v1/platform/iam";
        for (path, key, body, data) in [
            (
                format!("{base}/roles"),
                "platform-role-key-1",
                ROLE,
                serde_json::json!({"id":"iam-review-iam-role-key-1","status":"pending","roleId":"custom_role","revision":2}),
            ),
            (
                format!("{base}/reviews/platform-review-iam-role-key-1/decide"),
                "platform-review-key-1",
                REVIEW,
                serde_json::json!({"id":"platform-review-iam-role-key-1","status":"approved"}),
            ),
            (
                format!("{base}/access-reviews"),
                "platform-campaign-key-1",
                START,
                serde_json::json!({"id":"ar-campaign-iam-role-key-1","status":"open","version":1,"itemCount":1}),
            ),
            (
                format!("{base}/access-review-items/ar-item-platform-key-1-0/decide"),
                "platform-item-key-1",
                ITEM,
                serde_json::json!({"id":"ar-item-platform-key-1-0","campaignId":"ar-campaign-iam-role-key-1","decision":"keep","campaignStatus":"completed","campaignVersion":3}),
            ),
            (
                format!("{base}/access-reviews/ar-campaign-platform-key-1/cancel"),
                "platform-cancel-key-1",
                CANCEL,
                serde_json::json!({"id":"ar-campaign-platform-key-1","status":"cancelled","version":3}),
            ),
        ] {
            let (status, headers, body) =
                http(addr, post(&path, HOST, Some(ORIGIN), Some(key), body)).await;
            let expected =
                serde_json::json!({"data": data, "context": {"userId": "platform-actor"}});
            assert_eq!(status, 200, "{path}");
            assert_eq!(body, serde_json::to_string(&expected).unwrap(), "{path}");
            assert!(
                headers.contains("cache-control: private, no-store"),
                "{path}"
            );
            assert!(headers.contains("referrer-policy: no-referrer"), "{path}");
            assert!(
                headers.contains("x-content-type-options: nosniff"),
                "{path}"
            );
        }

        let origin_forbidden = exact_error("ORIGIN_FORBIDDEN", "Use the application origin.");
        let cases: Vec<(String, u16, String, String)> = vec![
            (
                post(
                    "/api/v1/platform/iam/roles",
                    "fail.example.test",
                    Some("https://fail.example.test"),
                    Some("platform-role-key-2"),
                    ROLE,
                ),
                409,
                exact_error("ROLE_CHANGED", "Synthetic changed role."),
                "backend conflict".into(),
            ),
            (
                post(
                    "/api/v1/platform/iam/roles",
                    HOST,
                    None,
                    Some("platform-role-key-1"),
                    ROLE,
                ),
                403,
                origin_forbidden.clone(),
                "missing origin".into(),
            ),
            (
                post(
                    "/api/v1/platform/iam/roles",
                    HOST,
                    Some("https://other.example.test"),
                    Some("platform-role-key-1"),
                    ROLE,
                ),
                403,
                origin_forbidden.clone(),
                "wrong origin".into(),
            ),
            (
                post(
                    "/api/v1/platform/iam/roles",
                    "unknown.example.test",
                    Some("https://unknown.example.test"),
                    Some("platform-role-key-1"),
                    ROLE,
                ),
                404,
                exact_error(NOT_FOUND.0, NOT_FOUND.1),
                "unknown host".into(),
            ),
            (
                post(
                    "/api/v1/platform/iam/reviews/bad%21id/decide",
                    HOST,
                    Some(ORIGIN),
                    Some("platform-review-key-2"),
                    REVIEW,
                ),
                404,
                exact_error(NOT_FOUND.0, NOT_FOUND.1),
                "bad review id".into(),
            ),
            (
                post(
                    "/api/v1/platform/iam/roles?scope=all",
                    HOST,
                    Some(ORIGIN),
                    Some("platform-role-key-1"),
                    ROLE,
                ),
                422,
                exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1),
                "query".into(),
            ),
            (
                post("/api/v1/platform/iam/roles", HOST, Some(ORIGIN), None, ROLE),
                422,
                exact_error(KEY_MISSING.0, KEY_MISSING.1),
                "missing key".into(),
            ),
            (
                post(
                    "/api/v1/platform/iam/roles",
                    HOST,
                    Some(ORIGIN),
                    Some("short"),
                    ROLE,
                ),
                422,
                exact_error(KEY_INVALID.0, KEY_INVALID.1),
                "invalid key".into(),
            ),
        ];
        for (raw, expected_status, expected_body, label) in cases {
            let (status, _, body) = http(addr, raw).await;
            assert_eq!(status, expected_status, "{label}");
            assert_eq!(body, expected_body, "{label}");
        }
        server.abort();
    }

    #[tokio::test]
    async fn platform_default_backend_fails_closed_with_exact_not_found() {
        let router =
            iam_platform_roles_reviews_http_router(vec![IamPlatformRolesReviewsHttpTarget {
                host: "erpx-internal.example.test".into(),
                origin: "https://erpx-internal.example.test".into(),
                backend: Arc::new(HoldingOnly),
            }])
            .unwrap();
        let (addr, server) = serve(router).await;
        let (status, _, body) = http(
            addr,
            post(
                "/api/v1/platform/iam/roles",
                "erpx-internal.example.test",
                Some("https://erpx-internal.example.test"),
                Some("platform-role-key-1"),
                ROLE,
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body, exact_error(NOT_FOUND.0, NOT_FOUND.1));
        server.abort();
    }

    #[tokio::test]
    async fn mismatched_payload_company_and_role_are_rejected_before_the_backend() {
        let edit_company = r#"{"id":"custom_role","name":"Finance reader","expectedVersion":1,"permissions":["iam.read"],"grantablePermissions":["iam.read"],"scopes":["holding"],"reason":"Independent role revision","companyId":"other-company"}"#;
        let edit_role = r#"{"id":"custom_role","name":"Finance reader","expectedVersion":1,"permissions":["iam.read"],"grantablePermissions":["iam.read"],"scopes":["holding"],"reason":"Independent role revision","roleId":"custom_other"}"#;
        let review_id =
            r#"{"id":"iam-review-other","expectedVersion":1,"decision":"approve","reason":"Independent decision"}"#;
        let review_company = r#"{"expectedVersion":1,"decision":"approve","reason":"Independent decision","companyId":"other-company"}"#;
        let item_campaign = r#"{"campaignId":"ar-campaign-other","expectedCampaignVersion":2,"decision":"keep","reason":"Certify access"}"#;
        let cancel_id =
            r#"{"id":"ar-campaign-other","expectedVersion":2,"reason":"Superseded campaign"}"#;
        let router =
            iam_roles_reviews_http_router(vec![holding_target("acme.example.test", "acme", true)])
                .unwrap();
        let (addr, server) = serve(router).await;
        let holding = "/api/v1/holdings/acme/iam";
        for (path, key, body) in [
            (format!("{holding}/roles"), "iam-role-key-9", edit_company),
            (format!("{holding}/roles"), "iam-role-key-9", edit_role),
            (
                format!("{holding}/reviews/iam-review-1/decide"),
                "iam-review-key-9",
                review_id,
            ),
            (
                format!("{holding}/reviews/iam-review-1/decide"),
                "iam-review-key-9",
                review_company,
            ),
            (
                format!("{holding}/access-review-items/ar-item-1/decide"),
                "iam-item-key-9",
                item_campaign,
            ),
            (
                format!("{holding}/access-reviews/ar-campaign-1/cancel"),
                "iam-cancel-key-9",
                cancel_id,
            ),
        ] {
            let (status, _, body) = http(
                addr,
                post(&path, "acme.example.test", None, Some(key), body),
            )
            .await;
            assert_eq!(status, 422, "{path}");
            assert_eq!(
                body,
                exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1),
                "{path}"
            );
        }
        server.abort();
        let router = iam_platform_roles_reviews_http_router(vec![platform_target(
            "erpx-internal.example.test",
            true,
        )])
        .unwrap();
        let (addr, server) = serve(router).await;
        for (path, key, body) in [
            (
                "/api/v1/platform/iam/roles".to_owned(),
                "platform-role-key-9",
                edit_company,
            ),
            (
                "/api/v1/platform/iam/reviews/iam-review-1/decide".to_owned(),
                "platform-review-key-9",
                review_id,
            ),
        ] {
            let (status, _, body) = http(
                addr,
                post(
                    &path,
                    "erpx-internal.example.test",
                    Some("https://erpx-internal.example.test"),
                    Some(key),
                    body,
                ),
            )
            .await;
            assert_eq!(status, 422, "{path}");
            assert_eq!(
                body,
                exact_error(REQUEST_INVALID.0, REQUEST_INVALID.1),
                "{path}"
            );
        }
        server.abort();
    }
}
