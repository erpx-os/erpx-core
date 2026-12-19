//! Owner-local HTTP ingress for the POS Stripe Connect OAuth pair left in
//! the TS `pos/{...path}` catch-all: `POST connection/oauth` (mints one
//! `pos_oauth_states` row and returns the authorize URL) and
//! `GET connect/callback` (claims the state, exchanges the code, binds the
//! account and redirects to POS settings).
//!
//! Transport fences mirror the TS handlers: POST requires an exact
//! registered Origin when present and one `Idempotency-Key` before owner
//! I/O; GET requires neither. Account session resolution, the sandbox
//! (`h004`) provider fence, the production live gate, client-id/secret
//! configuration, the state claim, the provider exchange and the account
//! binding remain composition responsibilities behind
//! [`PosStripeOAuthHttpBackend`]; this router never mints an actor and
//! never runs SQL. The authorize URL and the settings redirect returned by
//! the backend are structurally validated before they reach the caller.
use crate::domain::stripe::{
    parse_connect_callback, parse_oauth_begin_input, valid_oauth_authorize_url,
    valid_oauth_state,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::{get, post}, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

/// Retained TS `POST pos/connection/oauth` (`connection.oauth` operation).
pub const CONNECTION_OAUTH_PATH: &str =
    "/api/v1/holdings/{holding_slug}/pos/connection/oauth";
/// Retained TS `GET pos/connect/callback` Stripe redirect target.
pub const CONNECT_CALLBACK_PATH: &str =
    "/api/v1/holdings/{holding_slug}/pos/connect/callback";

const BODY_LIMIT: usize = 64 * 1024;

pub type PosStripeOAuthHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct PosStripeOAuthBeginRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub key: &'a str,
    pub livemode: bool,
    pub headers: &'a HeaderMap,
}

/// Backend-minted OAuth state receipt before the URL is attached.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosStripeOAuthBeginReceipt {
    pub state_id: String,
    pub livemode: bool,
}

pub struct PosStripeOAuthFinishRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub state: &'a str,
    pub code: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition-owned Account session, provider configuration and owner
/// transaction. The router never derives a permission, Company or secret.
pub trait PosStripeOAuthHttpBackend: Send + Sync {
    /// Configured dispatch authority; the backend still authenticates the
    /// Account session and current work selection before executing.
    fn company_id(&self) -> &str;
    /// Native-sandbox-only Holding (`h004` in TS): begin/finish fail with
    /// `POS_NATIVE_PROVIDER_REQUIRED` exactly like the retained route.
    fn sandbox_native_only(&self) -> bool {
        false
    }
    /// Mint one OAuth state row (`connection.oauth` perform branch).
    fn begin_oauth<'a>(
        &'a self,
        request: PosStripeOAuthBeginRequest<'a>,
    ) -> PosStripeOAuthHttpFuture<'a, PosStripeOAuthBeginReceipt>;
    /// Build the `connect.stripe.com/oauth/authorize` URL for a minted
    /// state (TS `oauthUrl`: production gate, secret, client id, callback).
    fn oauth_url(
        &self,
        holding_slug: &str,
        state: &str,
        livemode: bool,
    ) -> Result<String, BusinessError>;
    /// Claim the state, exchange the code and bind the account
    /// (TS `finishPosOAuth`); returns the settings handoff location.
    fn finish_oauth<'a>(
        &'a self,
        request: PosStripeOAuthFinishRequest<'a>,
    ) -> PosStripeOAuthHttpFuture<'a, String>;
}

pub struct PosStripeOAuthHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn PosStripeOAuthHttpBackend>,
}

pub struct PosStripeOAuthHttpState {
    targets: BTreeMap<(String, String, String), PosStripeOAuthHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn invalid_request() -> BusinessError {
    BusinessError::invalid("POS_COMMAND_INVALID", "Review the POS command fields.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn key_required() -> BusinessError {
    BusinessError::invalid("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
}

fn sandbox_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_NATIVE_PROVIDER_REQUIRED",
        "Use native sandbox setup from POS settings.",
    )
}

fn response_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_OAUTH_RESPONSE_INVALID",
        "The Stripe connection response is incomplete.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid_request());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid_request()))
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

fn valid_redirect(location: &str) -> bool {
    !location.is_empty()
        && location.chars().count() <= 2048
        && location.bytes().all(|byte| byte > 0x20 && byte < 0x7f)
        && (location.starts_with("https://")
            || (location.starts_with('/') && !location.starts_with("//")))
}

impl PosStripeOAuthHttpState {
    pub fn new(targets: Vec<PosStripeOAuthHttpTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || !valid_slug(&target.holding_slug)
                || !valid_origin(&target.origin)
                || CompanyId::new(target.backend.company_id()).is_err()
                || configured
                    .insert(
                        (
                            target.host.clone(),
                            target.holding_slug.clone(),
                            target.backend.company_id().to_owned(),
                        ),
                        target,
                    )
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "POS_STRIPE_OAUTH_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target_post<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<(&'a PosStripeOAuthHttpTarget, &'a str), BusinessError> {
        let host = unique_header(headers, header::HOST.as_str())?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let company = unique_header(headers, "x-erpx-context-company")?
            .filter(|value| CompanyId::new(*value).is_ok())
            .ok_or_else(invalid_request)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned(), company.to_owned()))
            .ok_or_else(missing)?;
        if unique_header(headers, header::ORIGIN.as_str())?
            .is_some_and(|value| value != target.origin)
        {
            return Err(origin_forbidden());
        }
        Ok((target, host))
    }

    /// Callback target: the browser redirect carries no Company selector, so
    /// a present valid selector narrows the registered Holding targets and
    /// an absent one must resolve to exactly one.
    fn target_callback<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<(&'a PosStripeOAuthHttpTarget, &'a str), BusinessError> {
        let host = unique_header(headers, header::HOST.as_str())?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let company = unique_header(headers, "x-erpx-context-company")?;
        if let Some(value) = company
            && CompanyId::new(value).is_err()
        {
            return Err(invalid_request());
        }
        let mut candidates = self
            .targets
            .values()
            .filter(|target| {
                target.host == host
                    && target.holding_slug == holding_slug
                    && company
                        .is_none_or(|value| value == target.backend.company_id())
            });
        let target = candidates.next().ok_or_else(missing)?;
        if candidates.next().is_some() {
            return Err(invalid_request());
        }
        Ok((target, host))
    }

    /// Exact POST handler used by both the Router and owner tests.
    pub async fn execute_begin(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        body: &[u8],
    ) -> Response {
        match self.execute_begin_inner(headers, holding_slug, body).await {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn execute_begin_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        body: &[u8],
    ) -> Result<serde_json::Value, BusinessError> {
        let (target, host) = self.target_post(headers, holding_slug)?;
        let key_text = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(key_required)?;
        let key = CommandKey::new(key_text).map_err(|_| key_required())?;
        if target.backend.sandbox_native_only() {
            return Err(sandbox_required());
        }
        if body.len() > BODY_LIMIT {
            return Err(invalid_request());
        }
        let value: serde_json::Value = serde_json::from_slice(body)
            .map_err(|_| BusinessError::invalid("INVALID_JSON", "Invalid JSON."))?;
        let livemode = parse_oauth_begin_input(&value)?;
        let key = key.as_str();
        let receipt = target
            .backend
            .begin_oauth(PosStripeOAuthBeginRequest {
                host,
                holding_slug: &target.holding_slug,
                key,
                livemode,
                headers,
            })
            .await?;
        if receipt.livemode != livemode || !valid_oauth_state(&receipt.state_id) {
            return Err(response_invalid());
        }
        let url = target
            .backend
            .oauth_url(&target.holding_slug, &receipt.state_id, livemode)?;
        if !valid_oauth_authorize_url(&url, &receipt.state_id) {
            return Err(response_invalid());
        }
        Ok(serde_json::json!({
            "data": {"id": receipt.state_id, "livemode": livemode, "url": url}
        }))
    }

    /// Exact GET handler used by both the Router and owner tests.
    pub async fn read_callback(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        match self.read_callback_inner(headers, holding_slug, query).await {
            Ok(location) => redirect(location),
            Err(error) => error_response(error),
        }
    }

    async fn read_callback_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Result<String, BusinessError> {
        let (target, host) = self.target_callback(headers, holding_slug)?;
        if target.backend.sandbox_native_only() {
            return Err(sandbox_required());
        }
        let callback = parse_connect_callback(query)?;
        let location = target
            .backend
            .finish_oauth(PosStripeOAuthFinishRequest {
                host,
                holding_slug: &target.holding_slug,
                state: &callback.state,
                code: &callback.code,
                headers,
            })
            .await?;
        if !valid_redirect(&location) {
            return Err(response_invalid());
        }
        Ok(location)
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

fn redirect(location: String) -> Response {
    let mut response = StatusCode::SEE_OTHER.into_response();
    if let Ok(value) = HeaderValue::from_str(&location) {
        response.headers_mut().insert(header::LOCATION, value);
    } else {
        return error_response(response_invalid());
    }
    response
}

pub fn pos_stripe_oauth_router(
    targets: Vec<PosStripeOAuthHttpTarget>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(CONNECTION_OAUTH_PATH, post(begin_handler))
        .route(CONNECT_CALLBACK_PATH, get(callback_handler))
        .with_state(Arc::new(PosStripeOAuthHttpState::new(targets)?)))
}

async fn begin_handler(
    State(state): State<Arc<PosStripeOAuthHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let (parts, body) = request.into_parts();
    let body = match to_bytes(body, BODY_LIMIT + 1).await {
        Ok(body) => body,
        Err(_) => return error_response(invalid_request()),
    };
    state.execute_begin(&parts.headers, &slug, &body).await
}

async fn callback_handler(
    State(state): State<Arc<PosStripeOAuthHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    state
        .read_callback(request.headers(), &slug, query.as_deref())
        .await
}
