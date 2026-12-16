//! Owner-local HTTP ingress for Holding template publish, adoption
//! preview and adoption.
//!
//! Transport facts only: exact registered Host/Holding target, exact
//! browser origin, bounded JSON object body and business error
//! mapping. Session, authorizer admission and the owner transaction
//! remain composition responsibilities behind
//! [`PeopleTemplatesHttpBackend`]. All three retained TS POST arms
//! answer 200 (no 201) under `{data}`.
use erpx_platform_runtime_server::public::http_support::{
    body::to_bytes, header, routing::post, serde_json, HeaderMap, HeaderName, HeaderValue,
    IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type PeopleTemplatesHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PeopleTemplatesHttpKind {
    Publish,
    Preview,
    Adopt,
}

impl PeopleTemplatesHttpKind {
    pub fn is_mutation(&self) -> bool {
        matches!(self, Self::Publish | Self::Adopt)
    }

    pub fn destination(&self) -> &'static str {
        match self {
            Self::Publish => "people/templates/publish",
            Self::Preview => "people/templates/preview",
            Self::Adopt => "people/templates/adopt",
        }
    }
}

pub struct PeopleTemplatesHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: PeopleTemplatesHttpKind,
    pub body: &'a serde_json::Value,
    pub key: Option<&'a CommandKey>,
}

#[derive(Clone, Debug)]
pub struct PeopleTemplatesHttpResponse {
    pub data: serde_json::Value,
}

impl PeopleTemplatesHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data})
    }
}

/// Composition-owned Account/IAM/owner-unit adapter.
pub trait PeopleTemplatesHttpBackend: Send + Sync {
    fn command<'a>(
        &'a self,
        request: PeopleTemplatesHttpRequest<'a>,
    ) -> PeopleTemplatesHttpFuture<'a, PeopleTemplatesHttpResponse>;
}

pub struct PeopleTemplatesHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn PeopleTemplatesHttpBackend>,
}

struct PeopleTemplatesHttpState {
    targets: BTreeMap<(String, String), PeopleTemplatesHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_TEMPLATES_REQUEST_INVALID",
        "Use one bounded Holding template request.",
    )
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
        "PEOPLE_PAYROLL_TEMPLATES_CONFIGURATION_INVALID",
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
                (1..=5).contains(&port.len())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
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
    state: &'a PeopleTemplatesHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a PeopleTemplatesHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

pub fn people_templates_router(
    targets: Vec<PeopleTemplatesHttpTarget>,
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
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/people/templates/publish",
            post(publish_template),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/templates/preview",
            post(preview_template),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people/templates/adopt",
            post(adopt_template),
        )
        .with_state(Arc::new(PeopleTemplatesHttpState {
            targets: configured,
        })))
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

/// The retained route requires the Idempotency-Key header on every
/// POST (its `command()` helper) but preview never consumes the
/// value, so presence and non-emptiness are all that is checked.
fn preview_key_present(headers: &HeaderMap) -> Result<(), BusinessError> {
    match unique_header(headers, KEY_HEADER)? {
        Some(value) if !value.is_empty() => Ok(()),
        _ => Err(BusinessError::invalid(
            "IDEMPOTENCY_KEY_REQUIRED",
            "Idempotency-Key is required.",
        )),
    }
}

async fn bounded_body(request: Request) -> Result<serde_json::Value, BusinessError> {
    if request.uri().query().is_some() {
        return Err(malformed());
    }
    let body = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| malformed())?;
    let body: serde_json::Value = serde_json::from_slice(&body).map_err(|_| malformed())?;
    if !body.is_object() {
        return Err(malformed());
    }
    Ok(body)
}

async fn publish_template(
    State(state): State<Arc<PeopleTemplatesHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    dispatch(state, slug, request, PeopleTemplatesHttpKind::Publish).await
}

async fn preview_template(
    State(state): State<Arc<PeopleTemplatesHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    dispatch(state, slug, request, PeopleTemplatesHttpKind::Preview).await
}

async fn adopt_template(
    State(state): State<Arc<PeopleTemplatesHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    dispatch(state, slug, request, PeopleTemplatesHttpKind::Adopt).await
}

async fn dispatch(
    state: Arc<PeopleTemplatesHttpState>,
    slug: String,
    request: Request,
    kind: PeopleTemplatesHttpKind,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let headers = request.headers().clone();
        let origin = unique_header(&headers, ORIGIN_HEADER)?.ok_or_else(forbidden)?;
        if origin != target.origin {
            return Err(forbidden());
        }
        let key = if kind.is_mutation() {
            Some(mutation_key(&headers)?)
        } else {
            preview_key_present(&headers)?;
            None
        };
        let body = bounded_body(request).await?;
        target
            .backend
            .command(PeopleTemplatesHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind,
                body: &body,
                key: key.as_ref(),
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

    struct Noop;
    impl PeopleTemplatesHttpBackend for Noop {
        fn command<'a>(
            &'a self,
            _: PeopleTemplatesHttpRequest<'a>,
        ) -> PeopleTemplatesHttpFuture<'a, PeopleTemplatesHttpResponse> {
            Box::pin(async { Err(missing()) })
        }
    }

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        let backend = Arc::new(Noop);
        let target = || PeopleTemplatesHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(people_templates_router(vec![target()]).is_ok());
        assert!(people_templates_router(vec![target(), target()]).is_err());
        assert!(people_templates_router(vec![PeopleTemplatesHttpTarget {
            origin: "http://acme.example.test".into(),
            ..target()
        }])
        .is_err());
    }

    #[test]
    fn kind_destinations_match_retained_post_paths() {
        assert_eq!(
            PeopleTemplatesHttpKind::Publish.destination(),
            "people/templates/publish"
        );
        assert_eq!(
            PeopleTemplatesHttpKind::Preview.destination(),
            "people/templates/preview"
        );
        assert_eq!(
            PeopleTemplatesHttpKind::Adopt.destination(),
            "people/templates/adopt"
        );
        assert!(PeopleTemplatesHttpKind::Publish.is_mutation());
        assert!(!PeopleTemplatesHttpKind::Preview.is_mutation());
        assert!(PeopleTemplatesHttpKind::Adopt.is_mutation());
    }
}
