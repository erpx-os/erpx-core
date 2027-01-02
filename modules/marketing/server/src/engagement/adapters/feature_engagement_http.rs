use crate::engagement::domain::feature_engagement::{
    EngagementTimelineQuery, RecordEngagementCommand, TIMELINE_DEFAULT_LIMIT, TIMELINE_MAX_LIMIT,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

pub type EngagementTimelineHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct EngagementTimelineHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub query: EngagementTimelineQuery,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct EngagementTimelineHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl EngagementTimelineHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

pub type RecordEngagementHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<RecordEngagementHttpResponse, BusinessError>> + Send + 'a>>;

pub struct RecordEngagementHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub candidate_id: String,
    pub key: CommandKey,
    pub command: RecordEngagementCommand,
    pub headers: &'a HeaderMap,
}

#[derive(Clone, Debug)]
pub struct RecordEngagementHttpResponse {
    pub data: serde_json::Value,
}

impl RecordEngagementHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data})
    }
}

pub const ENGAGEMENT_BODY_LIMIT: usize = 16 * 1024;

pub trait EngagementTimelineHttpBackend: Send + Sync {
    fn timeline<'a>(
        &'a self,
        request: EngagementTimelineHttpRequest<'a>,
    ) -> EngagementTimelineHttpFuture<'a, EngagementTimelineHttpResponse>;

    fn record_engagement<'a>(
        &'a self,
        request: RecordEngagementHttpRequest<'a>,
    ) -> RecordEngagementHttpFuture<'a> {
        let _ = request;
        Box::pin(async { Err(command_not_mounted()) })
    }
}

fn command_not_mounted() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_COMMAND_NOT_MOUNTED",
        "This native Marketing command is not mounted for the current workspace.",
    )
}

fn command_malformed() -> BusinessError {
    BusinessError::invalid(
        "ENGAGEMENT_COMMAND_REQUEST_INVALID",
        "Use one bounded engagement command.",
    )
}

pub struct EngagementTimelineHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn EngagementTimelineHttpBackend>,
}

struct EngagementTimelineHttpState {
    targets: BTreeMap<(String, String), EngagementTimelineHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "ENGAGEMENT_TIMELINE_REQUEST_INVALID",
        "Use one bounded engagement timeline request.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ENGAGEMENT_TIMELINE_CONFIGURATION_INVALID",
        "Use exact distinct registered Holding targets.",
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
                (1..=5).contains(&port.chars().count()) && port.bytes().all(|byte| byte.is_ascii_digit())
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
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
}

fn parse_query(
    raw: Option<&str>,
    candidate_id: &str,
) -> Result<EngagementTimelineQuery, BusinessError> {
    let mut limit = TIMELINE_DEFAULT_LIMIT;
    let mut cursor_version = None;
    if let Some(raw) = raw.filter(|value| !value.is_empty()) {
        let mut seen_limit = false;
        let mut seen_cursor = false;
        for pair in raw.split('&') {
            let (key, value) = pair.split_once('=').ok_or_else(malformed)?;
            if value.is_empty() || value.len() > 32 {
                return Err(malformed());
            }
            match key {
                "limit" if !seen_limit => {
                    seen_limit = true;
                    limit = value.parse::<usize>().map_err(|_| malformed())?;
                    if !(1..=TIMELINE_MAX_LIMIT).contains(&limit) {
                        return Err(malformed());
                    }
                }
                "cursorVersion" if !seen_cursor => {
                    seen_cursor = true;
                    let parsed = value.parse::<i64>().map_err(|_| malformed())?;
                    if !(1..=9_007_199_254_740_991).contains(&parsed) {
                        return Err(malformed());
                    }
                    cursor_version = Some(parsed);
                }
                _ => return Err(malformed()),
            }
        }
    }
    EngagementTimelineQuery::new(candidate_id, limit, cursor_version).map_err(|_| malformed())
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

fn bounded(body: serde_json::Value) -> Response {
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
    state: &'a EngagementTimelineHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a EngagementTimelineHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

pub fn engagement_timeline_http_router(
    targets: Vec<EngagementTimelineHttpTarget>,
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
        .route(
            "/api/v1/holdings/{holding_slug}/marketing/leads/{candidate_id}/engagement-timeline",
            get(read_timeline),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/marketing/leads/{candidate_id}/engagements",
            post(record_engagement),
        )
        .with_state(Arc::new(EngagementTimelineHttpState {
            targets: configured,
        })))
}

async fn read_timeline(
    State(state): State<Arc<EngagementTimelineHttpState>>,
    Path((slug, candidate_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        if !valid_id(&candidate_id) {
            return Err(malformed());
        }
        let query = parse_query(request.uri().query(), &candidate_id)?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        target
            .backend
            .timeline(EngagementTimelineHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                query,
                headers: &headers,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}

async fn parse_engagement_command(
    request: Request,
    origin: &str,
) -> Result<(HeaderMap, CommandKey, RecordEngagementCommand), BusinessError> {
    if request.uri().query().is_some() {
        return Err(command_malformed());
    }
    if unique_header(request.headers(), header::ORIGIN)?.is_some_and(|value| value != origin) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    let key = unique_header(
        request.headers(),
        HeaderName::from_static("idempotency-key"),
    )?
    .filter(|value| !value.is_empty())
    .ok_or_else(|| BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required."))
    .and_then(CommandKey::new)?;
    if !unique_header(request.headers(), header::CONTENT_TYPE)?.is_some_and(|value| {
        value
            .split(';')
            .next()
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
    }) {
        return Err(command_malformed());
    }
    let headers = request.headers().clone();
    let body = to_bytes(request.into_body(), ENGAGEMENT_BODY_LIMIT)
        .await
        .map_err(|_| {
            BusinessError::invalid("BODY_TOO_LARGE", "Use a smaller Marketing command.")
        })?;
    let command: RecordEngagementCommand =
        serde_json::from_slice(&body).map_err(|_| command_malformed())?;
    command.validate()?;
    Ok((headers, key, command))
}

async fn record_engagement(
    State(state): State<Arc<EngagementTimelineHttpState>>,
    Path((slug, candidate_id)): Path<(String, String)>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        if !valid_id(&candidate_id) {
            return Err(malformed());
        }
        let (headers, key, command) = parse_engagement_command(request, &target.origin).await?;
        target
            .backend
            .record_engagement(RecordEngagementHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                candidate_id,
                key,
                command,
                headers: &headers,
            })
            .await
    }
    .await;
    match result {
        Ok(reply) => bounded(reply.value()),
        Err(error) => error_response(error),
    }
}
