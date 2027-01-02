//! Axum ingress for the native private-session quick-access preference command.
//!
//! The retired TypeScript `withCurrentSelfAccountPreferences` opened its own
//! Control transaction, took `LOCK TABLE session IN EXCLUSIVE MODE` and then
//! delegated the preference write back to Rust over HTTP, so the write needed a
//! conflicting lock on relations the caller already held and aborted. This
//! module runs the whole command in one caller-owned Control transaction: the
//! table locks, the session authority, the preference read/write, the deferred
//! constraint flush and the second authorization. Composition owns only that
//! transaction boundary through [`SessionPreferenceCommandPort`]; this file owns
//! every SQL statement, authorization rule and business error.
//!
//! No TypeScript SQL, transaction, plan reply or payload overlay exists for this
//! command: the caller receives only the rendered payload.

use crate::domain::account_auth::SESSION_LIFETIME_MS;
use crate::domain::environment::valid_environment;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::{patch, post},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_SESSION: HeaderName = HeaderName::from_static("x-erpx-context-session");
const PREFERENCE_AUDIENCE: HeaderName = HeaderName::from_static("x-erpx-preference-audience");
const PREFERENCE_ENVIRONMENT_HEADER: HeaderName =
    HeaderName::from_static("x-erpx-preference-environment");
const PREFERENCE_HOST: HeaderName = HeaderName::from_static("x-erpx-preference-host");
const PREFERENCE_EMAIL: HeaderName = HeaderName::from_static("x-erpx-preference-email");
const PREFERENCE_VERIFIED_RECIPIENT: HeaderName =
    HeaderName::from_static("x-erpx-preference-verified-recipient");
const ORIGIN: HeaderName = HeaderName::from_static("origin");
const COMMAND_BODY_LIMIT: usize = 8 * 1024;
/// Retained environment for callers that send no `x-erpx-preference-environment`
/// header. Migration 0044 relaxed the `sso_session_bindings.environment` CHECK
/// to a bounded label, so a caller-policy environment (when sent) binds the
/// comparison instead of this literal.
const PREFERENCE_ENVIRONMENT: &str = "development";
const MAX_SCOPE_UNITS: usize = 200;
const MAX_PINS: usize = 6;
const MAX_AVAILABLE: usize = 64;
const MAX_KEY_UNITS: usize = 200;

/// The private caller's already authenticated session identity. The owner
/// re-verifies its authority inside the same transaction and never reads a
/// cookie or mints an identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionPreferenceActor {
    pub user_id: String,
    pub session_id: String,
    pub audience: Option<String>,
    /// Caller-policy binding environment; `None` retains the development
    /// default for callers that predate the environment header.
    pub environment: Option<String>,
    /// Set only by the Legal portal surface, whose recipient identity must stay
    /// currently verified. The owner re-reads the verified email at every
    /// authorization inside the same transaction, so a deferred verification
    /// withdrawal rolls the whole command back.
    pub verified_recipient: bool,
    pub email: Option<String>,
}

/// The catalogue scope of one personal picker. The caller owns the exact
/// available ids; the owner only enforces them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionPreferenceScope {
    pub surface: String,
    pub context_key: String,
    pub available_ids: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionPreferenceChange {
    pub pinned_ids: Option<Vec<String>>,
    pub expected_version: i64,
    pub request_key: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionPreferenceCommand {
    Read(SessionPreferenceScope),
    Save(SessionPreferenceScope, SessionPreferenceChange),
}

/// Byte-identical successor of the retired `{pinnedIds,version}` payload.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionPreferenceResult {
    pub pinned_ids: Option<Vec<String>>,
    pub version: i64,
}

pub type SessionPreferenceFuture<'a> =
    Pin<Box<dyn Future<Output = Result<SessionPreferenceResult, BusinessError>> + Send + 'a>>;

/// Composition-owned transaction boundary. The owner never opens, commits or
/// retries a transaction; it executes its own statements on the caller's
/// already-open serializable Control unit.
pub trait SessionPreferenceCommandPort: Send + Sync {
    fn execute<'a>(
        &'a self,
        actor: SessionPreferenceActor,
        command: SessionPreferenceCommand,
    ) -> SessionPreferenceFuture<'a>;
}

pub struct SessionPreferenceTarget {
    pub host: String,
    pub holding_slug: String,
    pub command: Arc<dyn SessionPreferenceCommandPort>,
}

struct SessionPreferenceState {
    targets: BTreeMap<(String, String), Arc<dyn SessionPreferenceCommandPort>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn persistence() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SESSION_PREFERENCE_PERSISTENCE",
        "Your personal shortcuts could not be saved.",
    )
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "SESSION_PREFERENCE_REQUEST_INVALID",
        "Use one bounded personal preference command.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn session_revoked() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SESSION_REVOKED",
        "Sign in again to edit your account.",
    )
}

fn sign_in_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SIGN_IN_REQUIRED",
        "Sign in to edit your account.",
    )
}

fn invalid_scope() -> BusinessError {
    BusinessError::invalid("INVALID_SCOPE", "The shortcut scope is invalid.")
}

fn idempotency_required() -> BusinessError {
    BusinessError::invalid(
        "IDEMPOTENCY_KEY_REQUIRED",
        "Provide a command key to save shortcuts.",
    )
}

fn invalid_shortcuts() -> BusinessError {
    BusinessError::invalid("INVALID_SHORTCUTS", "Choose up to six unique shortcuts.")
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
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

fn status(kind: FailureKind, code: &str) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        // A persistence fault inside the retired TypeScript transaction
        // surfaced as an untyped 500, not a transport 503.
        FailureKind::Unavailable if code == "SESSION_PREFERENCE_PERSISTENCE" => {
            StatusCode::INTERNAL_SERVER_ERROR
        }
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind, error.code),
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

/// Composition mounts the returned Router on the private service. Targets must
/// be exact, distinct registered Holding Hosts; an empty allow-list is rejected
/// before any route is built.
pub fn session_preference_command_router(
    targets: Vec<SessionPreferenceTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    target.command,
                )
                .is_some()
        {
            return Err(BusinessError::invalid(
                "SESSION_PREFERENCE_COMMAND_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(BusinessError::invalid(
            "SESSION_PREFERENCE_COMMAND_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/account/session-preferences/read",
            post(read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/account/session-preferences",
            patch(save),
        )
        .with_state(Arc::new(SessionPreferenceState {
            targets: configured,
        })))
}

async fn command_actor(
    state: &SessionPreferenceState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<
    (
        SessionPreferenceActor,
        Arc<dyn SessionPreferenceCommandPort>,
    ),
    BusinessError,
> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let command = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .cloned()
        .ok_or_else(missing)?;
    // The caller repeats the exact public Host it already validated; the
    // command refuses any origin that does not belong to that same Host.
    let public_host = unique_header(headers, PREFERENCE_HOST)?
        .filter(|value| !value.is_empty() && value.chars().count() <= 253)
        .ok_or_else(origin_forbidden)?;
    let origin_host = unique_header(headers, ORIGIN)?
        .filter(|value| !value.is_empty())
        .and_then(|origin| {
            let parsed = url::Url::parse(origin).ok()?;
            let host = parsed.host_str()?.to_owned();
            Some(match parsed.port() {
                Some(port) => format!("{host}:{port}"),
                None => host,
            })
        });
    if origin_host.as_deref() != Some(public_host) {
        return Err(origin_forbidden());
    }
    let user_id = unique_header(headers, CONTEXT_USER)?
        .filter(|value| !value.is_empty() && value.chars().count() <= 200)
        .ok_or_else(sign_in_required)?;
    let session_id = unique_header(headers, CONTEXT_SESSION)?
        .filter(|value| !value.is_empty() && value.chars().count() <= 200)
        .ok_or_else(session_revoked)?;
    let audience = match unique_header(headers, PREFERENCE_AUDIENCE)? {
        Some(value) if value.is_empty() || value.chars().count() > 128 => return Err(malformed()),
        Some(value) => Some(value.to_owned()),
        None => None,
    };
    let environment = match unique_header(headers, PREFERENCE_ENVIRONMENT_HEADER)? {
        Some(value) if !valid_environment(value) => return Err(malformed()),
        Some(value) => Some(value.to_owned()),
        None => None,
    };
    let verified_recipient = unique_header(headers, PREFERENCE_VERIFIED_RECIPIENT)?
        .filter(|value| !value.is_empty())
        .is_some_and(|value| value == "1" || value == "true");
    let email = if verified_recipient {
        Some(
            unique_header(headers, PREFERENCE_EMAIL)?
                .filter(|value| !value.is_empty() && value.chars().count() <= 320)
                .ok_or_else(malformed)?,
        )
    } else {
        None
    };
    Ok((
        SessionPreferenceActor {
            user_id: user_id.to_owned(),
            session_id: session_id.to_owned(),
            audience,
            environment,
            verified_recipient,
            email: email.map(str::to_owned),
        },
        command,
    ))
}

async fn command_body(request: Request) -> Result<serde_json::Value, BusinessError> {
    if request.uri().query().is_some() {
        return Err(malformed());
    }
    let bytes = to_bytes(request.into_body(), COMMAND_BODY_LIMIT)
        .await
        .map_err(|_| malformed())?;
    let body: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
    if !body.is_object() {
        return Err(malformed());
    }
    Ok(body)
}

fn bounded_scope(value: Option<&serde_json::Value>) -> Option<String> {
    let text = value?.as_str()?;
    (!text.is_empty() && text.encode_utf16().count() <= MAX_SCOPE_UNITS).then(|| text.to_owned())
}

fn bounded_ids(value: Option<&serde_json::Value>, maximum: usize) -> Option<Vec<String>> {
    let list = value?.as_array()?;
    if list.len() > maximum {
        return None;
    }
    let mut ids = Vec::with_capacity(list.len());
    for item in list {
        let text = item.as_str()?;
        if text.is_empty() || text.encode_utf16().count() > MAX_SCOPE_UNITS {
            return None;
        }
        ids.push(text.to_owned());
    }
    Some(ids)
}

fn parse_scope(body: &serde_json::Value) -> Result<SessionPreferenceScope, BusinessError> {
    let object = body.as_object().ok_or_else(invalid_scope)?;
    let available = match object.get("availableIds") {
        Some(value) => bounded_ids(Some(value), MAX_AVAILABLE).ok_or_else(invalid_scope)?,
        None => Vec::new(),
    };
    Ok(SessionPreferenceScope {
        surface: bounded_scope(object.get("surface")).ok_or_else(invalid_scope)?,
        context_key: bounded_scope(object.get("contextKey")).ok_or_else(invalid_scope)?,
        available_ids: available,
    })
}

fn bounded_key(value: Option<&serde_json::Value>) -> Option<String> {
    let text = value?.as_str()?;
    (!text.is_empty() && text.encode_utf16().count() <= MAX_KEY_UNITS).then(|| text.to_owned())
}

fn parse_change(body: &serde_json::Value) -> Result<SessionPreferenceChange, BusinessError> {
    let object = body.as_object().ok_or_else(invalid_shortcuts)?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(|value| value.as_i64());
    let pinned = match object.get("pinnedIds") {
        Some(serde_json::Value::Null) | None => None,
        Some(value) => Some(bounded_ids(Some(value), MAX_PINS).ok_or_else(invalid_shortcuts)?),
    };
    if let Some(pins) = &pinned {
        let mut seen = std::collections::HashSet::with_capacity(pins.len());
        if pins.iter().any(|id| !seen.insert(id.as_str())) {
            return Err(invalid_shortcuts());
        }
    }
    Ok(SessionPreferenceChange {
        pinned_ids: pinned,
        expected_version: expected_version
            .filter(|version| *version >= 0)
            .ok_or_else(invalid_shortcuts)?,
        request_key: bounded_key(object.get("requestKey")).ok_or_else(idempotency_required)?,
    })
}

async fn read(
    State(state): State<Arc<SessionPreferenceState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (actor, command) = command_actor(&state, &headers, &slug).await?;
        let body = command_body(request).await?;
        let scope = parse_scope(&body)?;
        command
            .execute(actor, SessionPreferenceCommand::Read(scope))
            .await
    }
    .await;
    match result {
        Ok(preference) => bounded(serde_json::json!({"data": preference})),
        Err(error) => error_response(error),
    }
}

async fn save(
    State(state): State<Arc<SessionPreferenceState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (actor, command) = command_actor(&state, &headers, &slug).await?;
        let body = command_body(request).await?;
        let scope = parse_scope(&body)?;
        let change = parse_change(&body)?;
        command
            .execute(actor, SessionPreferenceCommand::Save(scope, change))
            .await
    }
    .await;
    match result {
        Ok(preference) => bounded(serde_json::json!({"data": preference})),
        Err(error) => error_response(error),
    }
}

// ---------------------------------------------------------------------------
// Session authority (port of the retired `assertAccountPreferenceSession`)
// ---------------------------------------------------------------------------

fn persistence_of(error: sqlx::Error) -> BusinessError {
    if matches!(
        error.as_database_error().and_then(|e| e.code()).as_deref(),
        Some("55P03" | "40P01")
    ) {
        return BusinessError::new(
            FailureKind::Conflict,
            "SESSION_AUTHORITY_BUSY",
            "Your sign-in is changing. Reload and try again.",
        );
    }
    persistence()
}

#[derive(Clone, Debug)]
struct BindingRow {
    audience: String,
    environment: String,
    parent_session_id: Option<String>,
    authenticated_at: i64,
    absolute_expires_at: i64,
}

fn binding_row(row: &sqlx::postgres::PgRow) -> Result<BindingRow, BusinessError> {
    Ok(BindingRow {
        audience: row.try_get("audience").map_err(|_| persistence())?,
        environment: row.try_get("environment").map_err(|_| persistence())?,
        parent_session_id: row
            .try_get("parent_session_id")
            .map_err(|_| persistence())?,
        authenticated_at: row.try_get("authenticated_at").map_err(|_| persistence())?,
        absolute_expires_at: row
            .try_get("absolute_expires_at")
            .map_err(|_| persistence())?,
    })
}

/// Same rule as `bindingIsCurrent` in the retired TypeScript owner domain,
/// with the environment supplied by the caller's policy (retained
/// `development` when the caller sent no environment).
fn binding_is_current(binding: &BindingRow, audience: &str, environment: &str, now: i64) -> bool {
    binding.audience == audience
        && binding.environment == environment
        && binding.authenticated_at <= now
        && binding.absolute_expires_at > now
        && binding
            .authenticated_at
            .checked_add(SESSION_LIFETIME_MS)
            .is_some_and(|limit| binding.absolute_expires_at <= limit)
}

async fn binding_probe(
    connection: &mut PgConnection,
    session_id: &str,
) -> Result<Option<BindingRow>, BusinessError> {
    let row = sqlx::query("SELECT * FROM sso_session_bindings WHERE session_id=$1")
        .bind(session_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(persistence_of)?;
    match row {
        Some(row) => Ok(Some(binding_row(&row)?)),
        None => Ok(None),
    }
}

async fn binding_share(
    connection: &mut PgConnection,
    session_id: &str,
) -> Result<Option<BindingRow>, BusinessError> {
    let row = sqlx::query("SELECT * FROM sso_session_bindings WHERE session_id=$1 FOR SHARE")
        .bind(session_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(persistence_of)?;
    match row {
        Some(row) => Ok(Some(binding_row(&row)?)),
        None => Ok(None),
    }
}

struct ParentBinding {
    binding: BindingRow,
    user_id: String,
    expires_at: i64,
}

async fn parent_binding_share(
    connection: &mut PgConnection,
    session_id: &str,
) -> Result<Option<ParentBinding>, BusinessError> {
    let row = sqlx::query(
        "SELECT b.*,s.\"userId\" user_id,\
         (EXTRACT(EPOCH FROM s.\"expiresAt\"::timestamptz)*1000)::bigint expires_at \
         FROM sso_session_bindings b JOIN session s ON s.id=b.session_id \
         WHERE b.session_id=$1 FOR SHARE OF b",
    )
    .bind(session_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(persistence_of)?;
    match row {
        Some(row) => Ok(Some(ParentBinding {
            binding: binding_row(&row)?,
            user_id: row.try_get("user_id").map_err(|_| persistence())?,
            expires_at: row.try_get("expires_at").map_err(|_| persistence())?,
        })),
        None => Ok(None),
    }
}

struct SessionImage {
    user_id: String,
    expires_at: i64,
}

async fn session_image(
    connection: &mut PgConnection,
    session_id: &str,
) -> Result<Option<SessionImage>, BusinessError> {
    let row = sqlx::query(
        "SELECT \"userId\" user_id,\
         (EXTRACT(EPOCH FROM \"expiresAt\"::timestamptz)*1000)::bigint expires_at \
         FROM session WHERE id=$1",
    )
    .bind(session_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(persistence_of)?;
    match row {
        Some(row) => Ok(Some(SessionImage {
            user_id: row.try_get("user_id").map_err(|_| persistence())?,
            expires_at: row.try_get("expires_at").map_err(|_| persistence())?,
        })),
        None => Ok(None),
    }
}

async fn device_session_selected(
    connection: &mut PgConnection,
    session_id: &str,
) -> Result<bool, BusinessError> {
    let row = sqlx::query(
        "SELECT b.active_session_id FROM account_device_accounts a \
         JOIN account_device_browsers b ON b.id=a.browser_id WHERE a.session_id=$1",
    )
    .bind(session_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(persistence_of)?;
    Ok(match row {
        Some(row) => {
            let active: Option<String> = row
                .try_get("active_session_id")
                .map_err(|_| persistence())?;
            active.as_deref() == Some(session_id)
        }
        // No device row: the retained `deviceSessionSelected` treats the
        // session as selected when nothing registers the opposite.
        None => true,
    })
}

/// The parent-first `FOR SHARE` lock order and every session-authority rule of
/// the retired TypeScript `assertAccountPreferenceSession`, executed as owner
/// SQL inside the caller's transaction. `now` is supplied fresh by the caller
/// for every authorization, exactly like the retired `clock = Date.now`.
pub async fn assert_session_preference_authority(
    connection: &mut PgConnection,
    actor: &SessionPreferenceActor,
    now: i64,
) -> Result<(), BusinessError> {
    let invalid = session_revoked;
    // The Legal portal surface additionally requires the currently verified
    // recipient email. This is re-read at every authorization the caller makes,
    // so a deferred verification withdrawal inside the same transaction rolls
    // the whole command back exactly like the retired TypeScript unit.
    if actor.verified_recipient {
        let expected = actor.email.as_deref().ok_or_else(malformed)?;
        let row = sqlx::query_as::<_, (String, i64)>(
            "SELECT email,\"emailVerified\" FROM \"user\" WHERE id=$1",
        )
        .bind(&actor.user_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(persistence_of)?;
        let Some((email, verified)) = row else {
            return Err(invalid());
        };
        if verified == 0 || !email.eq_ignore_ascii_case(expected) {
            return Err(invalid());
        }
    }
    let first = binding_probe(connection, &actor.session_id).await?;
    if (actor.audience.is_none() && first.is_some())
        || (actor.audience.is_some() && first.is_none())
    {
        return Err(invalid());
    }
    let parent_id = first.as_ref().and_then(|row| row.parent_session_id.clone());
    for id in [parent_id.clone(), Some(actor.session_id.clone())]
        .into_iter()
        .flatten()
    {
        sqlx::query("SELECT id FROM session WHERE id=$1 FOR SHARE")
            .bind(id)
            .fetch_optional(&mut *connection)
            .await
            .map_err(persistence_of)?;
    }
    let session = session_image(connection, &actor.session_id)
        .await?
        .ok_or_else(invalid)?;
    if session.user_id != actor.user_id {
        return Err(invalid());
    }
    let Some(audience) = actor.audience.clone() else {
        if session.expires_at <= now {
            return Err(invalid());
        }
        return Ok(());
    };
    let current = binding_share(connection, &actor.session_id)
        .await?
        .ok_or_else(invalid)?;
    if current.parent_session_id != parent_id {
        return Err(invalid());
    }
    let environment = actor
        .environment
        .as_deref()
        .unwrap_or(PREFERENCE_ENVIRONMENT);
    if audience == "account" {
        if parent_id.is_some()
            || !binding_is_current(&current, "account", environment, now)
            || session.expires_at <= now
            || !device_session_selected(connection, &actor.session_id).await?
        {
            return Err(invalid());
        }
        return Ok(());
    }
    let Some(parent_id) = parent_id else {
        return Err(invalid());
    };
    let parent = parent_binding_share(connection, &parent_id).await?;
    let current_ok = binding_is_current(&current, &audience, environment, now);
    let parent_ok = parent.as_ref().is_some_and(|parent| {
        parent.binding.parent_session_id.is_none()
            && parent.user_id == actor.user_id
            && parent.expires_at > now
            && binding_is_current(&parent.binding, "account", environment, now)
            && parent.binding.authenticated_at == current.authenticated_at
            && parent.binding.absolute_expires_at >= current.absolute_expires_at
    });
    if session.expires_at <= now
        || !current_ok
        || !parent_ok
        || !device_session_selected(connection, &parent_id).await?
    {
        return Err(invalid());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Probe {
        seen: std::sync::Arc<
            std::sync::Mutex<Vec<(SessionPreferenceActor, SessionPreferenceCommand)>>,
        >,
        reply: Result<SessionPreferenceResult, BusinessError>,
    }

    impl SessionPreferenceCommandPort for Probe {
        fn execute<'a>(
            &'a self,
            actor: SessionPreferenceActor,
            command: SessionPreferenceCommand,
        ) -> SessionPreferenceFuture<'a> {
            let seen = self.seen.clone();
            Box::pin(async move {
                seen.lock().unwrap().push((actor, command));
                self.reply.clone()
            })
        }
    }

    fn target(probe: Arc<Probe>) -> SessionPreferenceTarget {
        SessionPreferenceTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            command: probe,
        }
    }

    fn probe() -> Arc<Probe> {
        Arc::new(Probe {
            seen: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
            reply: Ok(SessionPreferenceResult {
                pinned_ids: Some(vec!["roles".into()]),
                version: 1,
            }),
        })
    }

    fn scope() -> serde_json::Value {
        serde_json::json!({"surface":"account-my-access","contextKey":"account","availableIds":["roles","security"]})
    }

    fn change() -> serde_json::Value {
        serde_json::json!({"surface":"account-my-access","contextKey":"account","availableIds":["roles","security"],
            "pinnedIds":["roles"],"expectedVersion":0,"requestKey":"account-save-001"})
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, String, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or((text.as_ref(), ""));
        (
            status,
            head.to_owned(),
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        )
    }

    const IDENTITY: &str = "Origin: https://acme.example.test\r\nx-erpx-preference-host: acme.example.test\r\nx-erpx-context-user: user-1\r\nx-erpx-context-session: session-1\r\n";

    #[test]
    fn command_targets_are_exact_and_distinct() {
        assert!(session_preference_command_router(vec![target(probe())]).is_ok());
        assert!(session_preference_command_router(vec![target(probe()), target(probe())]).is_err());
        assert!(session_preference_command_router(vec![]).is_err());
        assert!(
            session_preference_command_router(vec![SessionPreferenceTarget {
                holding_slug: "BAD".into(),
                ..target(probe())
            }])
            .is_err()
        );
    }

    #[tokio::test]
    async fn save_requires_target_origin_identity_and_a_bounded_body() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = session_preference_command_router(vec![target(Arc::new(Probe {
            seen: seen.clone(),
            reply: Ok(SessionPreferenceResult {
                pinned_ids: Some(vec!["roles".into()]),
                version: 1,
            }),
        }))])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let body = change().to_string();
        let post = |extra: &str| {
            format!(
                "PATCH /api/v1/holdings/acme/account/session-preferences HTTP/1.1\r\nHost: acme.example.test\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        let forbidden = http(addr, post("Origin: https://other.example.test\r\nx-erpx-preference-host: acme.example.test\r\nx-erpx-context-user: user-1\r\nx-erpx-context-session: session-1\r\n")).await;
        assert_eq!(forbidden.0, 403);
        let mismatched = http(addr, post("Origin: https://acme.example.test\r\nx-erpx-preference-host: other.example.test\r\nx-erpx-context-user: user-1\r\nx-erpx-context-session: session-1\r\n")).await;
        assert_eq!(mismatched.0, 403);
        let unauthenticated = http(addr, post("Origin: https://acme.example.test\r\nx-erpx-preference-host: acme.example.test\r\n")).await;
        assert_eq!(unauthenticated.0, 401);
        let wrong_holding = http(
            addr,
            format!("PATCH /api/v1/holdings/other/account/session-preferences HTTP/1.1\r\nHost: acme.example.test\r\n{IDENTITY}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()),
        )
        .await;
        assert_eq!(wrong_holding.0, 404);
        let ok = http(addr, post(IDENTITY)).await;
        assert_eq!(ok.0, 200);
        assert_eq!(
            ok.2,
            serde_json::json!({"data":{"pinnedIds":["roles"],"version":1}})
        );
        assert!(
            ok.1.to_ascii_lowercase()
                .contains("cache-control: private, no-store")
        );
        let recorded = seen.lock().unwrap().clone();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].0.user_id, "user-1");
        assert_eq!(recorded[0].0.session_id, "session-1");
        assert!(recorded[0].0.audience.is_none());
        assert!(matches!(
            &recorded[0].1,
            SessionPreferenceCommand::Save(_, change) if change.expected_version == 0
        ));
        server.abort();
    }

    #[tokio::test]
    async fn read_routes_only_the_bounded_scope() {
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = session_preference_command_router(vec![target(Arc::new(Probe {
            seen: seen.clone(),
            reply: Ok(SessionPreferenceResult {
                pinned_ids: None,
                version: 0,
            }),
        }))])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let body = scope().to_string();
        let response = http(
            addr,
            format!("POST /api/v1/holdings/acme/account/session-preferences/read HTTP/1.1\r\nHost: acme.example.test\r\n{IDENTITY}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()),
        )
        .await;
        assert_eq!(response.0, 200);
        assert_eq!(
            response.2,
            serde_json::json!({"data":{"pinnedIds":null,"version":0}})
        );
        let recorded = seen.lock().unwrap().clone();
        assert_eq!(recorded.len(), 1);
        assert!(matches!(&recorded[0].1, SessionPreferenceCommand::Read(_)));
        server.abort();
    }

    #[test]
    fn scope_and_change_validation_is_strict_and_bounded() {
        assert_eq!(
            parse_scope(&serde_json::json!({"surface":"","contextKey":"account"}))
                .unwrap_err()
                .code,
            "INVALID_SCOPE"
        );
        assert_eq!(
            parse_scope(&serde_json::json!({"surface":"account","contextKey":"account"}))
                .unwrap()
                .available_ids,
            Vec::<String>::new()
        );
        let mut long = "a".repeat(201);
        assert_eq!(
            parse_scope(&serde_json::json!({"surface":long,"contextKey":"account"}))
                .unwrap_err()
                .code,
            "INVALID_SCOPE"
        );
        long = "a".repeat(201);
        assert_eq!(
            parse_change(&serde_json::json!({"surface":"a","contextKey":"b","pinnedIds":[long],"expectedVersion":0,"requestKey":"k"}))
                .unwrap_err()
                .code,
            "INVALID_SHORTCUTS"
        );
        assert_eq!(
            parse_change(&serde_json::json!({"surface":"a","contextKey":"b","pinnedIds":["a","a"],"expectedVersion":0,"requestKey":"k"}))
                .unwrap_err()
                .code,
            "INVALID_SHORTCUTS"
        );
        assert_eq!(
            parse_change(&serde_json::json!({"surface":"a","contextKey":"b","pinnedIds":null,"expectedVersion":0,"requestKey":""}))
                .unwrap_err()
                .code,
            "IDEMPOTENCY_KEY_REQUIRED"
        );
        let change = parse_change(&change()).unwrap();
        assert_eq!(change.expected_version, 0);
        assert_eq!(change.pinned_ids, Some(vec!["roles".to_owned()]));
    }
}
