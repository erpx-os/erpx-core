//! Axum ingress for the native Account profile read and profile/preferences
//! command.
//!
//! The owner owns the exact Host/Holding target allow-list, caller identity
//! validation, the `{ data: profile }` envelope and response headers. The
//! application handler owns the read and projection; the Pg adapter owns the
//! only SQL. There is no TypeScript fallback, plan reply or payload overlay.
//!
//! The command half of this file ports the retired TypeScript
//! `createAccountPreferencesApplication`/`createAccountPreferencePatch`
//! transaction: session authority, the user-row lock, CAS on name and version,
//! the preference insert/update, the user name update,
//! `SET CONSTRAINTS ALL IMMEDIATE` and the re-authorization all run inside one
//! caller-owned Control transaction. Composition owns only that transaction
//! boundary through [`AccountProfileCommandPort`]; this file owns every SQL
//! statement, validation rule and business error.

use crate::application::account_profile::{AccountProfileReader, ProfileQuery, read_profile};
use crate::domain::account_auth::SESSION_LIFETIME_MS;
use crate::domain::account_profile::{
    AccountProfile, ProfileRecord, project_profile, valid_user_id,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::{get, patch},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use hex::encode;
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");

pub struct AccountProfileReadTarget {
    pub host: String,
    pub holding_slug: String,
    pub reader: Arc<dyn AccountProfileReader>,
}

struct AccountProfileReadState {
    targets: BTreeMap<(String, String), Arc<dyn AccountProfileReader>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_PROFILE_UNAVAILABLE",
        "The native Account profile service is unavailable.",
    )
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
        return Err(BusinessError::invalid(
            "ACCOUNT_PROFILE_REQUEST_INVALID",
            "Use one bounded account profile read.",
        ));
    }
    first
        .map(|value| {
            value.to_str().map_err(|_| {
                BusinessError::invalid(
                    "ACCOUNT_PROFILE_REQUEST_INVALID",
                    "Use one bounded account profile read.",
                )
            })
        })
        .transpose()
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

fn with_bounded_headers(mut response: Response) -> Response {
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

/// Exact response headers used by the retired TypeScript route.
fn bounded(body: impl serde::Serialize) -> Response {
    with_bounded_headers((StatusCode::OK, Json(body)).into_response())
}

/// Serde struct order preserves the retained TypeScript insertion order;
/// `json!({"data": profile})` would sort the profile keys alphabetically
/// when converting the struct to a `Value` and break byte parity.
#[derive(serde::Serialize)]
struct ProfileEnvelope<'a> {
    data: &'a AccountProfile,
}

/// Lead mounts the returned Router in the private service. Targets must be
/// exact, distinct registered Holding Hosts; an empty allow-list is rejected.
pub fn account_profile_read_router(
    targets: Vec<AccountProfileReadTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    target.reader,
                )
                .is_some()
        {
            return Err(BusinessError::invalid(
                "ACCOUNT_PROFILE_READ_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(BusinessError::invalid(
            "ACCOUNT_PROFILE_READ_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/account/profile",
            get(current),
        )
        .with_state(Arc::new(AccountProfileReadState {
            targets: configured,
        })))
}

async fn current(
    State(state): State<Arc<AccountProfileReadState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let reader = state
            .targets
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let user_id = unique_header(request.headers(), CONTEXT_USER)?
            .filter(|value| valid_user_id(value))
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Unauthenticated,
                    "SIGN_IN_REQUIRED",
                    "Sign in to read your account.",
                )
            })?;
        let profile = read_profile(
            reader.as_ref(),
            ProfileQuery {
                user_id: user_id.to_owned(),
            },
        )
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Unauthenticated,
                "SIGN_IN_REQUIRED",
                "Sign in again to read your account.",
            )
        })?;
        Ok::<_, BusinessError>(profile)
    }
    .await;
    match result {
        Ok(profile) => bounded(ProfileEnvelope { data: &profile }),
        Err(error) => error_response(error),
    }
}

// ---------------------------------------------------------------------------
// Native Account profile/preferences command
// ---------------------------------------------------------------------------

/// `sso_session_bindings.environment` carries a `CHECK(...='development')`, so
/// the audience comparison is pinned to that exact value.
const PREFERENCE_ENVIRONMENT: &str = "development";
const COMMAND_BODY_LIMIT: usize = 8 * 1024;
const COMMAND_ORIGIN: HeaderName = HeaderName::from_static("origin");
const COMMAND_SESSION: HeaderName = HeaderName::from_static("x-erpx-context-session");
const COMMAND_AUDIENCE: HeaderName = HeaderName::from_static("x-erpx-preference-audience");
const COMMAND_PUBLIC_HOST: HeaderName = HeaderName::from_static("x-erpx-preference-host");
const PROFILE_CHANGED: &str =
    "Your account settings changed. Reload and review the current settings.";
const PREFERENCE_CHANGED: &str = "Your account settings changed. Review the current settings.";
const PROFILE_INVALID: &str = "Review your name, language and theme.";
const PREFERENCE_INVALID: &str = "Review your language and theme.";

pub type AccountProfileCommandFuture<'a> =
    Pin<Box<dyn Future<Output = Result<AccountProfile, BusinessError>> + Send + 'a>>;

/// Composition-owned transaction boundary. The owner never opens, commits or
/// retries a transaction; it only executes its own statements on the caller's
/// already-open serializable Control unit.
pub trait AccountProfileCommandPort: Send + Sync {
    fn save<'a>(
        &'a self,
        actor: CommandActor,
        input: AccountProfileCommandInput,
    ) -> AccountProfileCommandFuture<'a>;
}

/// The private caller's already authenticated session identity. The owner
/// re-verifies its authority inside the same transaction and never reads a
/// cookie or mints an identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandActor {
    pub user_id: String,
    pub session_id: String,
    pub audience: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccountProfileCommandInput {
    Profile(ProfileCommand),
    Preference(PreferenceCommand),
}

/// Byte-identical successor of `accountPreferencesInput` in the retired
/// TypeScript owner domain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileCommand {
    pub account_key: String,
    pub name: String,
    pub expected_name: String,
    pub language: String,
    pub appearance: String,
    pub expected_version: i64,
}

/// Byte-identical successor of `accountPreferencePatchInput`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreferenceCommand {
    pub account_key: String,
    pub expected_version: i64,
    pub language: Option<String>,
    pub appearance: Option<String>,
}

pub struct AccountProfileCommandTarget {
    pub host: String,
    pub holding_slug: String,
    pub command: Arc<dyn AccountProfileCommandPort>,
}

struct AccountProfileCommandState {
    targets: BTreeMap<(String, String), AccountProfileCommandTarget>,
}

fn command_malformed() -> BusinessError {
    BusinessError::invalid(
        "ACCOUNT_PROFILE_REQUEST_INVALID",
        "Use one bounded account profile command.",
    )
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the registered application origin.",
    )
}

fn persistence() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_PREFERENCES_FAILED",
        "Your account settings could not be saved.",
    )
}

fn invalid_input(message: &'static str) -> BusinessError {
    BusinessError::invalid("INVALID_ACCOUNT_PREFERENCES", message)
}

fn context_changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ACCOUNT_CONTEXT_CHANGED",
        "Your account changed. Reload before saving these settings.",
    )
}

fn sign_in_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SIGN_IN_REQUIRED",
        "Sign in again to edit your account.",
    )
}

fn session_revoked() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SESSION_REVOKED",
        "Sign in again to edit your account.",
    )
}

fn preferences_changed(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ACCOUNT_PREFERENCES_CHANGED",
        message,
    )
}

/// Byte-identical to `accountPreferenceKey` in the retired TypeScript owner.
fn account_preference_key(user_id: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(b"account-profile:");
    hash.update(user_id.as_bytes());
    encode(hash.finalize())
}

fn bounded_key(value: Option<&serde_json::Value>) -> Option<String> {
    let text = value?.as_str()?;
    (text.chars().count() == 64
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f')))
    .then(|| text.to_owned())
}

fn bounded_name(value: Option<&serde_json::Value>) -> Option<String> {
    let text = value?.as_str()?;
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 160 {
        return None;
    }
    if trimmed
        .chars()
        .any(|character| character <= '\u{1f}' || character == '\u{7f}')
    {
        return None;
    }
    Some(trimmed.to_owned())
}

fn bounded_expected_name(value: Option<&serde_json::Value>) -> Option<String> {
    let text = value?.as_str()?;
    (text.chars().count() <= 160).then(|| text.to_owned())
}

fn bounded_language(value: Option<&serde_json::Value>) -> Option<String> {
    match value?.as_str()? {
        "en" | "th" => Some(value?.as_str()?.to_owned()),
        _ => None,
    }
}

fn bounded_appearance(value: Option<&serde_json::Value>) -> Option<String> {
    match value?.as_str()? {
        "system" | "light" | "dark" => Some(value?.as_str()?.to_owned()),
        _ => None,
    }
}

fn bounded_version(value: Option<&serde_json::Value>) -> Option<i64> {
    let version = value?.as_i64()?;
    (version >= 0).then_some(version)
}

pub fn parse_profile_command(body: &serde_json::Value) -> Result<ProfileCommand, BusinessError> {
    let object = body
        .as_object()
        .ok_or_else(|| invalid_input(PROFILE_INVALID))?;
    if object.len() != 6 {
        return Err(invalid_input(PROFILE_INVALID));
    }
    Ok(ProfileCommand {
        account_key: bounded_key(object.get("accountKey"))
            .ok_or_else(|| invalid_input(PROFILE_INVALID))?,
        name: bounded_name(object.get("name")).ok_or_else(|| invalid_input(PROFILE_INVALID))?,
        expected_name: bounded_expected_name(object.get("expectedName"))
            .ok_or_else(|| invalid_input(PROFILE_INVALID))?,
        language: bounded_language(object.get("language"))
            .ok_or_else(|| invalid_input(PROFILE_INVALID))?,
        appearance: bounded_appearance(object.get("appearance"))
            .ok_or_else(|| invalid_input(PROFILE_INVALID))?,
        expected_version: bounded_version(object.get("expectedVersion"))
            .ok_or_else(|| invalid_input(PROFILE_INVALID))?,
    })
}

const PREFERENCE_KEYS: [&str; 4] = ["accountKey", "expectedVersion", "language", "appearance"];

pub fn parse_preference_command(
    body: &serde_json::Value,
) -> Result<PreferenceCommand, BusinessError> {
    let object = body
        .as_object()
        .ok_or_else(|| invalid_input(PREFERENCE_INVALID))?;
    if object
        .keys()
        .any(|key| !PREFERENCE_KEYS.contains(&key.as_str()))
        || !object.contains_key("accountKey")
        || !object.contains_key("expectedVersion")
    {
        return Err(invalid_input(PREFERENCE_INVALID));
    }
    let language = match object.get("language") {
        Some(value) => {
            Some(bounded_language(Some(value)).ok_or_else(|| invalid_input(PREFERENCE_INVALID))?)
        }
        None => None,
    };
    let appearance = match object.get("appearance") {
        Some(value) => {
            Some(bounded_appearance(Some(value)).ok_or_else(|| invalid_input(PREFERENCE_INVALID))?)
        }
        None => None,
    };
    if language.is_none() && appearance.is_none() {
        return Err(invalid_input(PREFERENCE_INVALID));
    }
    Ok(PreferenceCommand {
        account_key: bounded_key(object.get("accountKey"))
            .ok_or_else(|| invalid_input(PREFERENCE_INVALID))?,
        expected_version: bounded_version(object.get("expectedVersion"))
            .ok_or_else(|| invalid_input(PREFERENCE_INVALID))?,
        language,
        appearance,
    })
}

#[derive(Clone, Debug)]
struct BindingRow {
    audience: String,
    environment: String,
    parent_session_id: Option<String>,
    authenticated_at: i64,
    absolute_expires_at: i64,
}

fn binding_row(row: &sqlx::postgres::PgRow) -> Result<BindingRow, sqlx::Error> {
    Ok(BindingRow {
        audience: row.try_get("audience")?,
        environment: row.try_get("environment")?,
        parent_session_id: row.try_get("parent_session_id")?,
        authenticated_at: row.try_get("authenticated_at")?,
        absolute_expires_at: row.try_get("absolute_expires_at")?,
    })
}

/// Same rule as `bindingIsCurrent` in the retired TypeScript owner domain.
fn binding_is_current(binding: &BindingRow, audience: &str, environment: &str, now: i64) -> bool {
    binding.audience == audience
        && binding.environment == environment
        && binding.authenticated_at <= now
        && binding.absolute_expires_at > now
        && binding.absolute_expires_at <= binding.authenticated_at + SESSION_LIFETIME_MS
}

async fn binding_probe(
    connection: &mut PgConnection,
    session_id: &str,
) -> Result<Option<BindingRow>, BusinessError> {
    let row = sqlx::query("SELECT * FROM sso_session_bindings WHERE session_id=$1")
        .bind(session_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| persistence())?;
    match row {
        Some(row) => Ok(Some(binding_row(&row).map_err(|_| persistence())?)),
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
        .map_err(|_| persistence())?;
    match row {
        Some(row) => Ok(Some(binding_row(&row).map_err(|_| persistence())?)),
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
    .map_err(|_| persistence())?;
    match row {
        Some(row) => Ok(Some(ParentBinding {
            binding: binding_row(&row).map_err(|_| persistence())?,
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
    .map_err(|_| persistence())?;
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
    .map_err(|_| persistence())?;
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

/// Port of the retired `assertAccountPreferenceSession`: the parent-first
/// `FOR SHARE` lock order and every session-authority rule, executed as
/// owner SQL inside the caller's transaction.
async fn assert_preference_session(
    connection: &mut PgConnection,
    actor: &CommandActor,
    now: i64,
) -> Result<(), BusinessError> {
    let invalid = session_revoked;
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
            .map_err(|_| persistence())?;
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
    if audience == "account" {
        if parent_id.is_some()
            || !binding_is_current(&current, "account", PREFERENCE_ENVIRONMENT, now)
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
    let current_ok = binding_is_current(&current, &audience, PREFERENCE_ENVIRONMENT, now);
    let parent_ok = parent.as_ref().is_some_and(|parent| {
        parent.binding.parent_session_id.is_none()
            && parent.user_id == actor.user_id
            && parent.expires_at > now
            && binding_is_current(&parent.binding, "account", PREFERENCE_ENVIRONMENT, now)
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

async fn current_profile(
    connection: &mut PgConnection,
    user_id: &str,
) -> Result<Option<AccountProfile>, BusinessError> {
    sqlx::query("SELECT id FROM \"user\" WHERE id=$1 FOR UPDATE")
        .bind(user_id)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| persistence())?;
    let row = sqlx::query(
        "SELECT u.name,u.email,p.language,p.appearance,p.version FROM \"user\" u \
         LEFT JOIN account_preferences p ON p.user_id=u.id WHERE u.id=$1",
    )
    .bind(user_id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| persistence())?;
    let Some(row) = row else {
        return Ok(None);
    };
    Ok(Some(project_profile(ProfileRecord {
        name: row.try_get("name").map_err(|_| persistence())?,
        email: row.try_get("email").map_err(|_| persistence())?,
        language: row.try_get("language").map_err(|_| persistence())?,
        appearance: row.try_get("appearance").map_err(|_| persistence())?,
        version: row.try_get("version").map_err(|_| persistence())?,
    })))
}

async fn insert_preference(
    connection: &mut PgConnection,
    user_id: &str,
    language: &str,
    appearance: &str,
    now: i64,
) -> Result<Option<i64>, BusinessError> {
    let row = sqlx::query(
        "INSERT INTO account_preferences(user_id,language,appearance,version,updated_at) \
         VALUES($1,$2,$3,1,$4) ON CONFLICT(user_id) DO NOTHING RETURNING version",
    )
    .bind(user_id)
    .bind(language)
    .bind(appearance)
    .bind(now)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| persistence())?;
    match row {
        Some(row) => {
            let version: i32 = row.try_get("version").map_err(|_| persistence())?;
            Ok(Some(i64::from(version)))
        }
        None => Ok(None),
    }
}

async fn update_preference(
    connection: &mut PgConnection,
    user_id: &str,
    language: &str,
    appearance: &str,
    now: i64,
    expected_version: i64,
) -> Result<Option<i64>, BusinessError> {
    let row = sqlx::query(
        "UPDATE account_preferences SET language=$1,appearance=$2,version=version+1,updated_at=$3 \
         WHERE user_id=$4 AND version=$5 RETURNING version",
    )
    .bind(language)
    .bind(appearance)
    .bind(now)
    .bind(user_id)
    .bind(expected_version as i32)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| persistence())?;
    match row {
        Some(row) => {
            let version: i32 = row.try_get("version").map_err(|_| persistence())?;
            Ok(Some(i64::from(version)))
        }
        None => Ok(None),
    }
}

async fn update_user_name(
    connection: &mut PgConnection,
    user_id: &str,
    name: &str,
    now: i64,
) -> Result<(), BusinessError> {
    sqlx::query("UPDATE \"user\" SET name=$1,\"updatedAt\"=$2 WHERE id=$3")
        .bind(name)
        .bind(now)
        .bind(user_id)
        .execute(&mut *connection)
        .await
        .map_err(|_| persistence())?;
    Ok(())
}

/// The whole command: authorization, user-row lock, CAS on name and version,
/// the preference write, the user name write, the deferred-constraint flush and
/// the second authorization, in one caller-owned transaction.
///
/// `now` stamps the committed rows; `moment` is read again for every
/// authorization, exactly like the retired TypeScript `clock = Date.now`
/// default, so an absolute lifetime that expires inside a deferred effect is
/// still detected by the re-authorization.
pub async fn save_account_profile<C: Fn() -> i64 + Send>(
    connection: &mut PgConnection,
    actor: CommandActor,
    input: AccountProfileCommandInput,
    now: i64,
    moment: C,
) -> Result<AccountProfile, BusinessError> {
    let account_key = match &input {
        AccountProfileCommandInput::Profile(command) => command.account_key.clone(),
        AccountProfileCommandInput::Preference(command) => command.account_key.clone(),
    };
    if account_key != account_preference_key(&actor.user_id) {
        return Err(context_changed());
    }
    assert_preference_session(connection, &actor, moment()).await?;
    let current = current_profile(connection, &actor.user_id)
        .await?
        .ok_or_else(sign_in_required)?;
    let (name, expected_name, language, appearance, expected_version, changed_message) =
        match &input {
            AccountProfileCommandInput::Profile(command) => {
                if current.name != command.expected_name
                    || current.preferences.version != command.expected_version
                {
                    return Err(preferences_changed(PROFILE_CHANGED));
                }
                (
                    Some(command.name.clone()),
                    Some(command.expected_name.clone()),
                    command.language.clone(),
                    command.appearance.clone(),
                    command.expected_version,
                    PROFILE_CHANGED,
                )
            }
            AccountProfileCommandInput::Preference(command) => {
                if current.preferences.version != command.expected_version {
                    return Err(preferences_changed(PREFERENCE_CHANGED));
                }
                (
                    None,
                    None,
                    command
                        .language
                        .clone()
                        .unwrap_or_else(|| current.preferences.language.clone()),
                    command
                        .appearance
                        .clone()
                        .unwrap_or_else(|| current.preferences.appearance.clone()),
                    command.expected_version,
                    PREFERENCE_CHANGED,
                )
            }
        };
    let _saved = if expected_version == 0 {
        insert_preference(connection, &actor.user_id, &language, &appearance, now)
            .await?
            .ok_or_else(|| preferences_changed(PROFILE_CHANGED))?
    } else {
        update_preference(
            connection,
            &actor.user_id,
            &language,
            &appearance,
            now,
            expected_version,
        )
        .await?
        .ok_or_else(|| preferences_changed(changed_message))?
    };
    if let (Some(name), Some(expected_name)) = (name, expected_name)
        && name != expected_name
    {
        update_user_name(connection, &actor.user_id, &name, now).await?;
    }
    let profile = current_profile(connection, &actor.user_id)
        .await?
        .ok_or_else(persistence)?;
    sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
        .execute(&mut *connection)
        .await
        .map_err(|_| persistence())?;
    assert_preference_session(connection, &actor, moment()).await?;
    Ok(profile)
}

/// Composition mounts the returned Router on the private service. Targets must
/// be exact, distinct registered Holding Hosts; an empty allow-list is
/// rejected before any route is built.
pub fn account_profile_command_router(
    targets: Vec<AccountProfileCommandTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "ACCOUNT_PROFILE_COMMAND_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(BusinessError::invalid(
            "ACCOUNT_PROFILE_COMMAND_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/account/profile",
            patch(profile),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/account/preferences",
            patch(preferences),
        )
        .with_state(Arc::new(AccountProfileCommandState {
            targets: configured,
        })))
}

fn command_status(kind: FailureKind, code: &str) -> StatusCode {
    // Public-boundary codes the retained TypeScript handler emitted directly,
    // and the owner persistence code its deferred failure surfaced as.
    match code {
        "JSON_REQUIRED" => return StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "REQUEST_TOO_LARGE" => return StatusCode::PAYLOAD_TOO_LARGE,
        "ACCOUNT_PREFERENCES_FAILED" => return StatusCode::INTERNAL_SERVER_ERROR,
        _ => {}
    }
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

pub fn command_error_response(error: BusinessError) -> Response {
    (
        command_status(error.kind, error.code),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

async fn command_actor(
    state: &AccountProfileCommandState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<(CommandActor, Arc<dyn AccountProfileCommandPort>), BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    let origin = unique_header(headers, COMMAND_ORIGIN)?.filter(|value| !value.is_empty());
    let Some(origin) = origin else {
        return Err(origin_forbidden());
    };
    // The caller repeats the exact public Host it already validated; the
    // command refuses any origin that does not belong to that same Host.
    let public_host = unique_header(headers, COMMAND_PUBLIC_HOST)?
        .filter(|value| !value.is_empty() && value.chars().count() <= 253)
        .ok_or_else(origin_forbidden)?;
    let origin_host = url::Url::parse(origin).ok().and_then(|parsed| {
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
        .filter(|value| valid_user_id(value))
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Unauthenticated,
                "SIGN_IN_REQUIRED",
                "Sign in to edit your account.",
            )
        })?;
    let session_id = unique_header(headers, COMMAND_SESSION)?
        .filter(|value| !value.is_empty() && value.chars().count() <= 200)
        .ok_or_else(session_revoked)?;
    let audience = match unique_header(headers, COMMAND_AUDIENCE)? {
        Some(value) if value.is_empty() || value.chars().count() > 128 => return Err(command_malformed()),
        Some(value) => Some(value.to_owned()),
        None => None,
    };
    Ok((
        CommandActor {
            user_id: user_id.to_owned(),
            session_id: session_id.to_owned(),
            audience,
        },
        target.command.clone(),
    ))
}

async fn command_body(request: Request) -> Result<serde_json::Value, BusinessError> {
    if request.uri().query().is_some() {
        return Err(command_malformed());
    }
    let bytes = to_bytes(request.into_body(), COMMAND_BODY_LIMIT)
        .await
        .map_err(|_| command_malformed())?;
    let body: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| command_malformed())?;
    if !body.is_object() {
        return Err(command_malformed());
    }
    Ok(body)
}

async fn profile(
    State(state): State<Arc<AccountProfileCommandState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (actor, command) = command_actor(&state, &headers, &slug).await?;
        let body = command_body(request).await?;
        let input = parse_profile_command(&body)?;
        command
            .save(actor, AccountProfileCommandInput::Profile(input))
            .await
    }
    .await;
    match result {
        Ok(profile) => bounded(ProfileEnvelope { data: &profile }),
        Err(error) => command_error_response(error),
    }
}

async fn preferences(
    State(state): State<Arc<AccountProfileCommandState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (actor, command) = command_actor(&state, &headers, &slug).await?;
        let body = command_body(request).await?;
        let input = parse_preference_command(&body)?;
        command
            .save(actor, AccountProfileCommandInput::Preference(input))
            .await
    }
    .await;
    match result {
        Ok(profile) => bounded(ProfileEnvelope { data: &profile }),
        Err(error) => command_error_response(error),
    }
}

// ---------------------------------------------------------------------------
// Public browser Account profile ingress.
// ---------------------------------------------------------------------------

pub trait AccountProfilePublicPort: Send + Sync {
    fn read<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<AccountProfile, BusinessError>> + Send + 'a>,
    >;
    fn save<'a>(
        &'a self,
        headers: &'a HeaderMap,
        body: serde_json::Value,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<AccountProfile, BusinessError>> + Send + 'a>,
    >;
}

pub struct AccountProfilePublicTarget {
    pub host: String,
    pub origin: String,
    pub port: Arc<dyn AccountProfilePublicPort>,
}

struct AccountProfilePublicState {
    targets: BTreeMap<String, (String, Arc<dyn AccountProfilePublicPort>)>,
}

pub fn account_profile_public_router(
    targets: Vec<AccountProfilePublicTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.origin.is_empty()
            || configured
                .insert(target.host, (target.origin, target.port))
                .is_some()
        {
            return Err(BusinessError::invalid(
                "ACCOUNT_PROFILE_PUBLIC_CONFIGURATION_INVALID",
                "Use exact distinct public Host targets.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(BusinessError::invalid(
            "ACCOUNT_PROFILE_PUBLIC_CONFIGURATION_INVALID",
            "Use exact distinct public Host targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/account/profile",
            get(public_read).patch(public_save),
        )
        .with_state(Arc::new(AccountProfilePublicState {
            targets: configured,
        })))
}

fn public_target<'a>(
    state: &'a AccountProfilePublicState,
    headers: &HeaderMap,
) -> Result<&'a (String, Arc<dyn AccountProfilePublicPort>), BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state.targets.get(host).ok_or_else(missing)
}

async fn public_read(
    State(state): State<Arc<AccountProfilePublicState>>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (_, port) = public_target(&state, &headers)?;
        port.read(&headers).await
    }
    .await;
    match result {
        Ok(profile) => bounded(ProfileEnvelope { data: &profile }),
        Err(error) => with_bounded_headers(error_response(error)),
    }
}

/// Byte-identical to the retained TypeScript `accountProfileRequest` PATCH
/// boundary: exact Origin (403), `application/json` content type (415),
/// 8192-byte bound (413), JSON syntax (422 INVALID_JSON). A non-object JSON
/// value still reaches the owner command validation, which rejects it as
/// INVALID_ACCOUNT_PREFERENCES. The session and `?accountKey` context check
/// stay with the composition port, which owns the authenticated identity.
async fn public_save(
    State(state): State<Arc<AccountProfilePublicState>>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let (origin, port) = public_target(&state, &headers)?;
        let origin_ok = matches!(
            unique_header(&headers, header::ORIGIN),
            Ok(Some(value)) if value == origin.as_str()
        );
        if !origin_ok {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use ERPX Account to change your settings.",
            ));
        }
        let content_type_ok = headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("application/json"));
        if !content_type_ok {
            return Err(BusinessError::invalid(
                "JSON_REQUIRED",
                "Submit your account settings as JSON.",
            ));
        }
        let bytes = to_bytes(request.into_body(), 8192).await.map_err(|_| {
            BusinessError::invalid("REQUEST_TOO_LARGE", "This request is too large.")
        })?;
        let body: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| {
            BusinessError::invalid("INVALID_JSON", "Submit valid account settings.")
        })?;
        if !body.is_object() {
            return Err(invalid_input(PROFILE_INVALID));
        }
        port.save(&headers, body).await
    }
    .await;
    match result {
        Ok(profile) => bounded(ProfileEnvelope { data: &profile }),
        Err(error) => with_bounded_headers(command_error_response(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::account_profile::AccountProfileFuture;
    use crate::domain::account_profile::{AccountPreferences, ProfileRecord};
    use std::sync::Mutex;

    struct Probe {
        record: Option<ProfileRecord>,
        seen: Arc<Mutex<Vec<String>>>,
    }

    impl AccountProfileReader for Probe {
        fn read<'a>(&'a self, user_id: &'a str) -> AccountProfileFuture<'a, Option<ProfileRecord>> {
            let seen = self.seen.clone();
            let record = self.record.clone();
            Box::pin(async move {
                seen.lock().unwrap().push(user_id.to_owned());
                Ok(record)
            })
        }
    }

    fn target(reader: Arc<dyn AccountProfileReader>) -> AccountProfileReadTarget {
        AccountProfileReadTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            reader,
        }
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

    async fn serve(reader: Arc<dyn AccountProfileReader>) -> (u16, tokio::task::JoinHandle<()>) {
        let router = account_profile_read_router(vec![target(reader)]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr.port(), server)
    }

    #[test]
    fn configuration_requires_exact_distinct_holdings() {
        let probe: Arc<dyn AccountProfileReader> = Arc::new(Probe {
            record: None,
            seen: Arc::new(Mutex::new(Vec::new())),
        });
        assert!(account_profile_read_router(vec![target(probe.clone())]).is_ok());
        assert!(
            account_profile_read_router(vec![target(probe.clone()), target(probe.clone())])
                .is_err()
        );
        assert!(account_profile_read_router(vec![]).is_err());
        let bad = AccountProfileReadTarget {
            holding_slug: "BAD".into(),
            ..target(probe)
        };
        assert!(account_profile_read_router(vec![bad]).is_err());
    }

    #[tokio::test]
    async fn returns_exact_owner_payload_and_headers() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let probe = Arc::new(Probe {
            record: Some(ProfileRecord {
                name: "Ada".into(),
                email: "ada@example.test".into(),
                language: Some("th".into()),
                appearance: Some("dark".into()),
                version: Some(7),
            }),
            seen: seen.clone(),
        });
        let (port, server) = serve(probe).await;
        let response = http(
            format!("127.0.0.1:{port}").parse().unwrap(),
            format!(
                "GET /api/v1/holdings/acme/account/profile HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-user: user-1\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert_eq!(response.0, 200);
        assert_eq!(
            response.2,
            serde_json::json!({"data":{"name":"Ada","email":"ada@example.test","preferences":{"language":"th","appearance":"dark","version":7}}})
        );
        assert!(
            response
                .1
                .to_ascii_lowercase()
                .contains("cache-control: private, no-store")
        );
        assert!(
            response
                .1
                .to_ascii_lowercase()
                .contains("referrer-policy: no-referrer")
        );
        assert!(
            response
                .1
                .to_ascii_lowercase()
                .contains("x-content-type-options: nosniff")
        );
        assert_eq!(seen.lock().unwrap().as_slice(), &["user-1".to_owned()]);
        server.abort();
    }

    #[tokio::test]
    async fn missing_identity_and_unknown_target_fail_closed() {
        let probe: Arc<dyn AccountProfileReader> = Arc::new(Probe {
            record: None,
            seen: Arc::new(Mutex::new(Vec::new())),
        });
        let (port, server) = serve(probe).await;
        let missing_user = http(
            format!("127.0.0.1:{port}").parse().unwrap(),
            format!(
                "GET /api/v1/holdings/acme/account/profile HTTP/1.1\r\nHost: acme.example.test\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert_eq!(missing_user.0, 401);
        let unknown = http(
            format!("127.0.0.1:{port}").parse().unwrap(),
            format!(
                "GET /api/v1/holdings/acme/account/profile HTTP/1.1\r\nHost: other.example.test\r\nx-erpx-context-user: user-1\r\nConnection: close\r\n\r\n"
            ),
        )
        .await;
        assert_eq!(unknown.0, 404);
        server.abort();
    }

    // -- command router ------------------------------------------------------

    struct CommandProbe {
        seen: Arc<Mutex<Vec<(CommandActor, AccountProfileCommandInput)>>>,
        reply: Result<AccountProfile, BusinessError>,
    }

    impl AccountProfileCommandPort for CommandProbe {
        fn save<'a>(
            &'a self,
            actor: CommandActor,
            input: AccountProfileCommandInput,
        ) -> AccountProfileCommandFuture<'a> {
            let seen = self.seen.clone();
            Box::pin(async move {
                seen.lock().unwrap().push((actor, input));
                self.reply.clone()
            })
        }
    }

    fn command_target(probe: Arc<CommandProbe>) -> AccountProfileCommandTarget {
        AccountProfileCommandTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            command: probe,
        }
    }

    fn probe_profile() -> AccountProfile {
        AccountProfile {
            name: "Ada".into(),
            email: "ada@example.test".into(),
            preferences: AccountPreferences::default(),
        }
    }

    fn command_probe() -> Arc<CommandProbe> {
        Arc::new(CommandProbe {
            seen: Arc::new(Mutex::new(Vec::new())),
            reply: Ok(probe_profile()),
        })
    }

    fn profile_body() -> serde_json::Value {
        serde_json::json!({
            "accountKey": "a".repeat(64),
            "name": "  Ada  ",
            "expectedName": "Ada",
            "language": "th",
            "appearance": "dark",
            "expectedVersion": 0
        })
    }

    #[tokio::test]
    async fn command_router_merges_with_the_read_router_on_the_same_path() {
        let reader: Arc<dyn AccountProfileReader> = Arc::new(Probe {
            record: Some(ProfileRecord {
                name: "Ada".into(),
                email: "ada@example.test".into(),
                language: Some("th".into()),
                appearance: Some("dark".into()),
                version: Some(7),
            }),
            seen: Arc::new(Mutex::new(Vec::new())),
        });
        let read = account_profile_read_router(vec![target(reader)]).unwrap();
        let command =
            account_profile_command_router(vec![command_target(command_probe())]).unwrap();
        // Axum rejects a duplicate route+method at merge time, so a silent
        // overwrite of either handler fails this proof.
        let merged = read.merge(command);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, merged).await;
        });
        let body = profile_body().to_string();
        let read_response = http(
            addr,
            "GET /api/v1/holdings/acme/account/profile HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-user: user-1\r\nConnection: close\r\n\r\n".to_owned(),
        )
        .await;
        assert_eq!(read_response.0, 200);
        let command_response = http(
            addr,
            format!(
                "PATCH /api/v1/holdings/acme/account/profile HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nx-erpx-preference-host: acme.example.test\r\nx-erpx-context-user: user-1\r\nx-erpx-context-session: session-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(command_response.0, 200);
        assert_eq!(
            command_response.2,
            serde_json::json!({"data":{"name":"Ada","email":"ada@example.test","preferences":{"language":"en","appearance":"system","version":0}}})
        );
        server.abort();
    }

    #[test]
    fn command_targets_are_exact_and_distinct() {
        assert!(account_profile_command_router(vec![command_target(command_probe())]).is_ok());
        assert!(
            account_profile_command_router(vec![
                command_target(command_probe()),
                command_target(command_probe())
            ])
            .is_err()
        );
        assert!(account_profile_command_router(vec![]).is_err());
        assert!(
            account_profile_command_router(vec![AccountProfileCommandTarget {
                holding_slug: "BAD".into(),
                ..command_target(command_probe())
            }])
            .is_err()
        );
    }

    #[test]
    fn profile_command_validation_is_strict_and_bounded() {
        let valid = profile_body();
        let command = parse_profile_command(&valid).unwrap();
        assert_eq!(command.name, "Ada");
        assert_eq!(command.expected_version, 0);
        for mutation in [
            serde_json::json!({"unknown": 1}),
            serde_json::json!({"accountKey": "A".repeat(64), "name": "Ada", "expectedName": "Ada",
                "language": "th", "appearance": "dark", "expectedVersion": 0}),
            serde_json::json!({"accountKey": "a".repeat(63), "name": "Ada", "expectedName": "Ada",
                "language": "th", "appearance": "dark", "expectedVersion": 0}),
            serde_json::json!({"accountKey": "a".repeat(64), "name": "  ", "expectedName": "Ada",
                "language": "th", "appearance": "dark", "expectedVersion": 0}),
            serde_json::json!({"accountKey": "a".repeat(64), "name": "Ada\u{1f}", "expectedName": "Ada",
                "language": "th", "appearance": "dark", "expectedVersion": 0}),
            serde_json::json!({"accountKey": "a".repeat(64), "name": "Ada", "expectedName": "Ada",
                "language": "fr", "appearance": "dark", "expectedVersion": 0}),
            serde_json::json!({"accountKey": "a".repeat(64), "name": "Ada", "expectedName": "Ada",
                "language": "th", "appearance": "dark", "expectedVersion": -1}),
            serde_json::json!({"accountKey": "a".repeat(64), "name": "Ada", "expectedName": "Ada",
                "language": "th", "appearance": "dark", "expectedVersion": 1.5}),
            serde_json::json!({"accountKey": "a".repeat(64), "name": "Ada", "expectedName": "Ada",
                "language": "th", "appearance": "dark", "expectedVersion": 0, "extra": true}),
        ] {
            let mut broken = valid.clone();
            if let Some(object) = mutation.as_object() {
                for (key, value) in object {
                    if key == "unknown" {
                        broken
                            .as_object_mut()
                            .unwrap()
                            .insert(key.clone(), value.clone());
                    } else {
                        broken[key] = value.clone();
                    }
                }
            }
            let error = parse_profile_command(&broken).unwrap_err();
            assert_eq!(error.code, "INVALID_ACCOUNT_PREFERENCES");
            assert_eq!(error.message, PROFILE_INVALID);
        }
    }

    #[test]
    fn preference_command_requires_one_field_and_rejects_unknown_keys() {
        let base = serde_json::json!({"accountKey": "a".repeat(64), "expectedVersion": 0});
        let command = parse_preference_command(&serde_json::json!({
            "accountKey": "a".repeat(64), "expectedVersion": 0, "appearance": "light"
        }))
        .unwrap();
        assert_eq!(command.appearance.as_deref(), Some("light"));
        assert!(command.language.is_none());
        assert_eq!(
            parse_preference_command(&base).unwrap_err().code,
            "INVALID_ACCOUNT_PREFERENCES"
        );
        assert_eq!(
            parse_preference_command(&serde_json::json!({
                "accountKey": "a".repeat(64), "expectedVersion": 0, "language": "th", "extra": 1
            }))
            .unwrap_err()
            .code,
            "INVALID_ACCOUNT_PREFERENCES"
        );
        assert_eq!(
            parse_preference_command(&serde_json::json!({
                "accountKey": "a".repeat(64), "expectedVersion": 0, "language": "th", "appearance": "dark"
            }))
            .unwrap()
            .appearance
            .as_deref(),
            Some("dark")
        );
    }

    #[test]
    fn account_key_matches_the_retired_owner_hash() {
        assert_eq!(
            account_preference_key("user-1"),
            "113fd15ac4a7a2ea23d256f170ad6445c75f6f62304f11db519faddb20f54cb9"
        );
    }

    #[tokio::test]
    async fn command_router_requires_target_origin_identity_and_session() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = account_profile_command_router(vec![command_target(Arc::new(CommandProbe {
            seen: seen.clone(),
            reply: Ok(probe_profile()),
        }))])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let body = profile_body().to_string();
        let post = |extra: &str| {
            format!(
                "PATCH /api/v1/holdings/acme/account/profile HTTP/1.1\r\nHost: acme.example.test\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        let identity = "Origin: https://acme.example.test\r\nx-erpx-context-user: user-1\r\nx-erpx-context-session: session-1\r\nx-erpx-preference-host: acme.example.test\r\n";
        let forbidden = http(addr, post("Origin: https://other.example.test\r\nx-erpx-preference-host: acme.example.test\r\nx-erpx-context-user: user-1\r\nx-erpx-context-session: session-1\r\n")).await;
        assert_eq!(forbidden.0, 403);
        let mismatched_host = http(addr, post("Origin: https://acme.example.test\r\nx-erpx-preference-host: other.example.test\r\nx-erpx-context-user: user-1\r\nx-erpx-context-session: session-1\r\n")).await;
        assert_eq!(mismatched_host.0, 403);
        let unauthenticated = http(addr, post("Origin: https://acme.example.test\r\nx-erpx-preference-host: acme.example.test\r\n")).await;
        assert_eq!(unauthenticated.0, 401);
        let wrong_holding = http(
            addr,
            format!(
                "PATCH /api/v1/holdings/other/account/profile HTTP/1.1\r\nHost: acme.example.test\r\n{identity}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(wrong_holding.0, 404);
        let ok = http(addr, post(identity)).await;
        assert_eq!(ok.0, 200);
        assert_eq!(
            ok.2,
            serde_json::json!({"data":{"name":"Ada","email":"ada@example.test","preferences":{"language":"en","appearance":"system","version":0}}})
        );
        let recorded = seen.lock().unwrap().clone();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].0.user_id, "user-1");
        assert_eq!(recorded[0].0.session_id, "session-1");
        assert!(recorded[0].0.audience.is_none());
        server.abort();
    }

    // -- public browser ingress parity ---------------------------------------
    // Exact bytes/codes/headers of the retained TypeScript
    // `accountProfileRequest` (public/account-preferences.ts).

    struct PublicProbe {
        saved: Arc<Mutex<Vec<serde_json::Value>>>,
    }

    impl AccountProfilePublicPort for PublicProbe {
        fn read<'a>(
            &'a self,
            _: &'a HeaderMap,
        ) -> std::pin::Pin<
            Box<dyn Future<Output = Result<AccountProfile, BusinessError>> + Send + 'a>,
        > {
            Box::pin(std::future::ready(Ok(probe_profile())))
        }
        fn save<'a>(
            &'a self,
            _: &'a HeaderMap,
            body: serde_json::Value,
        ) -> std::pin::Pin<
            Box<dyn Future<Output = Result<AccountProfile, BusinessError>> + Send + 'a>,
        > {
            self.saved.lock().unwrap().push(body);
            Box::pin(std::future::ready(Ok(probe_profile())))
        }
    }

    async fn http_raw(addr: std::net::SocketAddr, raw: String) -> (u16, String, String) {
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
        (status, head.to_owned(), body.to_owned())
    }

    fn assert_bounded_headers(head: &str) {
        let lower = head.to_ascii_lowercase();
        assert!(lower.contains("cache-control: private, no-store"), "{head}");
        assert!(lower.contains("referrer-policy: no-referrer"), "{head}");
        assert!(lower.contains("x-content-type-options: nosniff"), "{head}");
    }

    #[tokio::test]
    async fn public_ingress_matches_retained_handler_bytes_codes_and_headers() {
        let saved = Arc::new(Mutex::new(Vec::new()));
        let probe = Arc::new(PublicProbe {
            saved: saved.clone(),
        });
        let router = account_profile_public_router(vec![AccountProfilePublicTarget {
            host: "account.example.test".into(),
            origin: "https://account.example.test".into(),
            port: probe,
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ =
                erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let profile = r#"{"data":{"name":"Ada","email":"ada@example.test","preferences":{"language":"en","appearance":"system","version":0}}}"#;
        let get = http_raw(addr, "GET /api/v1/account/profile HTTP/1.1\r\nHost: account.example.test\r\nConnection: close\r\n\r\n".to_owned()).await;
        assert_eq!(get.0, 200);
        assert_eq!(get.2, profile);
        assert_bounded_headers(&get.1);

        let unknown = http_raw(addr, "GET /api/v1/account/profile HTTP/1.1\r\nHost: other.example.test\r\nConnection: close\r\n\r\n".to_owned()).await;
        assert_eq!(unknown.0, 404);
        assert_eq!(
            unknown.2,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );
        assert_bounded_headers(&unknown.1);

        let patch = |extra: &str, body: &str| {
            format!(
                "PATCH /api/v1/account/profile HTTP/1.1\r\nHost: account.example.test\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
        };
        let origin = "Origin: https://account.example.test\r\n";
        let forbidden = http_raw(
            addr,
            patch(
                "Origin: https://other.example.test\r\nContent-Type: application/json\r\n",
                "{}",
            ),
        )
        .await;
        assert_eq!(forbidden.0, 403);
        assert_eq!(
            forbidden.2,
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use ERPX Account to change your settings."}}"#
        );
        assert_bounded_headers(&forbidden.1);

        let wrong_type = http_raw(
            addr,
            patch(&format!("{origin}Content-Type: text/plain\r\n"), "{}"),
        )
        .await;
        assert_eq!(wrong_type.0, 415);
        assert_eq!(
            wrong_type.2,
            r#"{"error":{"code":"JSON_REQUIRED","message":"Submit your account settings as JSON."}}"#
        );
        assert_bounded_headers(&wrong_type.1);

        let case_type = http_raw(
            addr,
            patch(&format!("{origin}Content-Type: Application/JSON\r\n"), "{}"),
        )
        .await;
        assert_eq!(case_type.0, 415);
        assert_eq!(case_type.2, wrong_type.2);

        let too_large = http_raw(
            addr,
            patch(
                &format!("{origin}Content-Type: application/json\r\n"),
                &"x".repeat(8193),
            ),
        )
        .await;
        assert_eq!(too_large.0, 413);
        assert_eq!(
            too_large.2,
            r#"{"error":{"code":"REQUEST_TOO_LARGE","message":"This request is too large."}}"#
        );
        assert_bounded_headers(&too_large.1);

        let invalid_json = http_raw(
            addr,
            patch(&format!("{origin}Content-Type: application/json\r\n"), "{"),
        )
        .await;
        assert_eq!(invalid_json.0, 422);
        assert_eq!(
            invalid_json.2,
            r#"{"error":{"code":"INVALID_JSON","message":"Submit valid account settings."}}"#
        );
        assert_bounded_headers(&invalid_json.1);

        let body = profile_body().to_string();
        let ok = http_raw(
            addr,
            format!(
                "PATCH /api/v1/account/profile?accountKey=abc HTTP/1.1\r\nHost: account.example.test\r\n{origin}Content-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(ok.0, 200);
        assert_eq!(ok.2, profile);
        assert_bounded_headers(&ok.1);
        assert_eq!(saved.lock().unwrap().len(), 1);
        server.abort();
    }

    #[test]
    fn public_targets_are_exact_and_distinct() {
        let probe = |saved: Arc<Mutex<Vec<serde_json::Value>>>| AccountProfilePublicTarget {
            host: "account.example.test".into(),
            origin: "https://account.example.test".into(),
            port: Arc::new(PublicProbe { saved }),
        };
        let saved = Arc::new(Mutex::new(Vec::new()));
        assert!(account_profile_public_router(vec![probe(saved.clone())]).is_ok());
        assert!(
            account_profile_public_router(vec![probe(saved.clone()), probe(saved.clone())])
                .is_err()
        );
        assert!(account_profile_public_router(vec![]).is_err());
    }
}
