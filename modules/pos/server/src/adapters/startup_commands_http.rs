//! Owner-local HTTP ingress for the native POS startup commands.
//!
//! Exact native counterpart of the retained TypeScript
//! `POST /api/v1/holdings/{holdingSlug}/pos/startup/{...path}` route
//! (`startup/[...path]/route.ts`, distinct from the `pos/startup` root
//! read in `startup_http.rs`): one whitelisted action segment
//! (`charts|accounts|periods|rates|mapping|warehouses|products`), one
//! `Idempotency-Key`, strict JSON body validated by the domain schemas,
//! and a `201 {data}` response with `private, no-store`. Transport facts
//! only: registered Host/Holding target, exact origin when present, the
//! selected Company header and business-error mapping. Normal Account
//! session resolution (`requireWorkContext`), Finance/Commerce
//! authority, purchase admission, context-key verification and the
//! owner writes remain composition responsibilities behind
//! [`PosStartupCommandHttpBackend`]; this router never mints a session,
//! actor or entitlement and never runs SQL.
use crate::domain::startup_commands::{StartupAction, StartupCommand, StartupCommandResult};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

/// Retained catch-all route (TS `startup/[...path]`); the bare
/// `.../pos/startup` root stays with the discovery-read router.
pub const STARTUP_COMMANDS_PATH: &str = "/api/v1/holdings/{holding_slug}/pos/startup/{*path}";

const BODY_LIMIT: usize = 64 * 1024;

pub type StartupCommandHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct StartupCommandHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub key: &'a str,
    pub command: StartupCommand,
    pub headers: &'a HeaderMap,
}

/// Composition-owned Account session, owner authority, purchase
/// admission and the seven startup applications. The router never
/// derives a permission, Company or context key.
pub trait PosStartupCommandHttpBackend: Send + Sync {
    /// Configured dispatch authority; the backend still authenticates
    /// the Account session and current work selection before executing.
    fn company_id(&self) -> &str;

    fn execute<'a>(
        &'a self,
        request: StartupCommandHttpRequest<'a>,
    ) -> StartupCommandHttpFuture<'a, StartupCommandResult>;
}

pub struct PosStartupCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding, for example
    /// `https://acme.jesadakorn.com`.
    pub origin: String,
    pub backend: Arc<dyn PosStartupCommandHttpBackend>,
}

pub struct PosStartupCommandHttpState {
    targets: BTreeMap<(String, String, String), PosStartupCommandHttpTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unknown_action() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Unknown POS startup action.",
    )
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "POS_STARTUP_COMMAND_INVALID",
        "Use one unambiguous POS startup command.",
    )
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

fn invalid_json() -> BusinessError {
    BusinessError::invalid("INVALID_JSON", "Invalid JSON.")
}

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_STARTUP_SOURCE_INVALID",
        "The POS startup command result could not be read back.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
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

impl PosStartupCommandHttpState {
    pub fn new(targets: Vec<PosStartupCommandHttpTarget>) -> Result<Self, BusinessError> {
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
                    "POS_STARTUP_COMMAND_CONFIGURATION_INVALID",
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
    ) -> Result<(&'a PosStartupCommandHttpTarget, &'a str), BusinessError> {
        let host = unique_header(headers, header::HOST.as_str())?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let company = unique_header(headers, "x-erpx-context-company")?
            .filter(|value| CompanyId::new(*value).is_ok())
            .ok_or_else(invalid)?;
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

    /// Exact POST handler used by both the Router and owner tests.
    pub async fn execute(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        path: &[String],
        body: &[u8],
    ) -> Response {
        match self.execute_inner(headers, holding_slug, path, body).await {
            Ok(value) => created(value),
            Err(error) => error_response(error),
        }
    }

    async fn execute_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        path: &[String],
        body: &[u8],
    ) -> Result<serde_json::Value, BusinessError> {
        let Some(action) = StartupAction::parse_path(path) else {
            return Err(unknown_action());
        };
        let (target, host) = self.target(headers, holding_slug)?;
        let key = unique_header(headers, "idempotency-key")?
            .filter(|value| !value.is_empty())
            .ok_or_else(key_required)?;
        let key = CommandKey::new(key)?;
        if body.len() > BODY_LIMIT {
            return Err(invalid());
        }
        let value: serde_json::Value = serde_json::from_slice(body).map_err(|_| invalid_json())?;
        let command = StartupCommand::parse(action, key, &value)?;
        let key = command.key().to_owned();
        let result = target
            .backend
            .execute(StartupCommandHttpRequest {
                host,
                holding_slug: &target.holding_slug,
                key: &key,
                command,
                headers,
            })
            .await?;
        if !result.valid_for(action, target.backend.company_id(), &key) {
            return Err(source_invalid());
        }
        Ok(serde_json::json!({"data": result.value()}))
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

fn created(value: serde_json::Value) -> Response {
    let mut response = (StatusCode::CREATED, Json(value)).into_response();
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

pub fn pos_startup_commands_router(
    targets: Vec<PosStartupCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    Ok(Router::new()
        .route(STARTUP_COMMANDS_PATH, post(handler))
        .with_state(Arc::new(PosStartupCommandHttpState::new(targets)?)))
}

async fn handler(
    State(state): State<Arc<PosStartupCommandHttpState>>,
    Path((slug, rest)): Path<(String, String)>,
    request: Request,
) -> Response {
    let segments: Vec<String> = rest
        .split('/')
        .filter(|segment| !segment.is_empty())
        .map(str::to_owned)
        .collect();
    let (parts, body) = request.into_parts();
    let body = match to_bytes(body, BODY_LIMIT + 1).await {
        Ok(body) => body,
        Err(_) => return error_response(invalid()),
    };
    state.execute(&parts.headers, &slug, &segments, &body).await
}
