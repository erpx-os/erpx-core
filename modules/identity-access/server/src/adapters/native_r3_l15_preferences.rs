//! Native parity for `GET` and `PATCH /api/v1/account/preferences`.
//!
//! Retained Next route: `platform/workplace/src/routes/api/v1/account/preferences/route.ts`.
//! This module only adds an owner-owned router; it never mounts itself or deletes
//! the Next route. The read reuses the owner SQL in
//! `account_profile_postgres.rs` (`PgAccountProfileReader`) through the
//! `AccountProfileReader` port with no second query. The PATCH command reuses
//! the owner validation in `account_profile_http.rs`
//! (`parse_preference_command`) and delegates the transaction to the
//! composition-implemented [`PreferencesCommandPort`], which runs
//! `save_account_profile` under [`crate::adapters::account_profile_http::AccountProfileCommandPort`]
//! semantics; this adapter executes no SQL itself.

use crate::{
    adapters::account_profile_http::{PreferenceCommand, parse_preference_command},
    application::account_profile::{AccountProfileReader, ProfileQuery, read_profile},
    domain::account_profile::{AccountProfile, valid_user_id},
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Query, Request, Response, Router,
    State, StatusCode,
    body::to_bytes,
    header,
    routing::{get, patch},
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use hex::encode;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    future::Future,
    pin::Pin,
    sync::Arc,
};

const KEY_HEADER: &str = "accountKey";

pub type PreferencesSessionFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<String>, BusinessError>> + Send + 'a>>;

/// Composition resolves the installed Better Auth session from the request
/// cookie and returns only the bounded user id. The owner never reads cookies
/// or mints sessions; this port keeps the authority with composition.
pub trait PreferencesSession: Send + Sync {
    fn current_user<'a>(&'a self, headers: &'a HeaderMap) -> PreferencesSessionFuture<'a>;
}

pub type PreferencesCommandFuture<'a> =
    Pin<Box<dyn Future<Output = Result<AccountProfile, BusinessError>> + Send + 'a>>;

/// Composition-implemented PATCH command. The adapter owns every
/// public-boundary check (host, origin, session presence, content type, body
/// bounds, JSON shape and the account key) and passes the already validated
/// [`PreferenceCommand`] with the request headers and the session-resolved
/// user id. Composition resolves the session id and audience from the
/// headers and runs the owner transaction (`save_account_profile`); its
/// business errors surface verbatim, exactly as the retained TypeScript
/// `saveNativePreference` relayed the native owner reply.
pub trait PreferencesCommandPort: Send + Sync {
    fn save_preference<'a>(
        &'a self,
        headers: &'a HeaderMap,
        user_id: &'a str,
        command: PreferenceCommand,
    ) -> PreferencesCommandFuture<'a>;
}

/// Exact registered public host -> origin target. Composition owns the host
/// allow-list; an empty or duplicate allow-list is rejected at construction.
pub struct PreferencesTarget {
    pub host: String,
    pub origin: String,
    pub session: Arc<dyn PreferencesSession>,
    pub reader: Arc<dyn AccountProfileReader>,
    pub command: Arc<dyn PreferencesCommandPort>,
}

struct PreferencesState {
    targets: BTreeMap<String, PreferencesTarget>,
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn sign_in() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SIGN_IN_REQUIRED",
        "Sign in to save your preferences.",
    )
}

/// PATCH-only errors, byte-identical to the retained TypeScript fn.
fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Change these settings from the current application.",
    )
}

fn json_required() -> BusinessError {
    BusinessError::invalid("JSON_REQUIRED", "Submit valid preferences.")
}

fn request_too_large() -> BusinessError {
    BusinessError::invalid("REQUEST_TOO_LARGE", "This request is too large.")
}

fn invalid_json() -> BusinessError {
    BusinessError::invalid("INVALID_JSON", "Submit valid preferences.")
}

fn context_changed_saving() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "ACCOUNT_CONTEXT_CHANGED",
        "Your account changed. Reload before saving these settings.",
    )
}

fn status(kind: FailureKind, code: &str) -> StatusCode {
    // Public-boundary codes the retained TypeScript fn emitted directly, and
    // the owner persistence code its deferred failure surfaced as.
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

/// Byte-identical to `accountPreferenceKey` in the retained owner:
/// `createHash('sha256').update('account-profile:').update(userId).digest('hex')`.
pub fn account_preference_key(user_id: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(b"account-profile:");
    hash.update(user_id.as_bytes());
    encode(hash.finalize())
}

fn with_headers(mut response: Response) -> Response {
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

fn error_response(error: BusinessError) -> Response {
    with_headers(
        (
            status(error.kind, error.code),
            Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
        )
            .into_response(),
    )
}

/// Serde structs preserve the retained TypeScript insertion order; `json!`
/// would sort the inner preference keys and break byte parity.
#[derive(serde::Serialize)]
struct PreferenceProjection {
    language: String,
    appearance: String,
    version: i64,
}

#[derive(serde::Serialize)]
struct PreferenceData {
    key: String,
    preference: PreferenceProjection,
}

#[derive(serde::Serialize)]
struct PreferencesEnvelope {
    data: PreferenceData,
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(not_found());
    }
    first
        .map(|value| value.to_str().map_err(|_| not_found()))
        .transpose()
}

/// Owner-owned router constructor for the exact public path. Composition
/// mounts it once the retained Next route is retired; this module adds nothing
/// to any live router by itself.
pub fn native_l15_preferences_router(
    targets: Vec<PreferencesTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !target.origin.starts_with("https://")
            || configured.insert(target.host.clone(), target).is_some()
        {
            return Err(BusinessError::invalid(
                "ACCOUNT_PREFERENCES_ROUTER_CONFIGURATION_INVALID",
                "Use exact distinct registered public hosts and origins.",
            ));
        }
    }
    if configured.is_empty() {
        return Err(BusinessError::invalid(
            "ACCOUNT_PREFERENCES_ROUTER_CONFIGURATION_INVALID",
            "Use exact distinct registered public hosts and origins.",
        ));
    }
    Ok(Router::new()
        .route("/api/v1/account/preferences", get(current).patch(save))
        .with_state(Arc::new(PreferencesState {
            targets: configured,
        })))
}

async fn current(
    State(state): State<Arc<PreferencesState>>,
    Query(query): Query<HashMap<String, String>>,
    request: Request,
) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(not_found)?;
        let target = state.targets.get(host).ok_or_else(not_found)?;
        let origin = unique_header(request.headers(), header::ORIGIN)?
            .map(str::to_owned)
            .unwrap_or_else(|| format!("https://{host}"));
        if origin != target.origin || {
            let parsed = url::Url::parse(&origin).map_err(|_| not_found())?;
            parsed.host_str() != Some(host)
        } {
            return Err(not_found());
        }

        let headers = request.headers().clone();
        let user_id = target
            .session
            .current_user(&headers)
            .await?
            .filter(|value| valid_user_id(value))
            .ok_or_else(sign_in)?;
        let key = account_preference_key(&user_id);
        if query.get(KEY_HEADER).is_some_and(|value| value != &key) {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "ACCOUNT_CONTEXT_CHANGED",
                "Your account changed. Reload before editing these settings.",
            ));
        }

        let profile = read_profile(
            target.reader.as_ref(),
            ProfileQuery {
                user_id: user_id.clone(),
            },
        )
        .await?
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Unauthenticated,
                "SIGN_IN_REQUIRED",
                "Sign in again to read your preferences.",
            )
        })?;
        Ok::<_, BusinessError>(PreferencesEnvelope {
            data: PreferenceData {
                key,
                preference: PreferenceProjection {
                    language: profile.preferences.language,
                    appearance: profile.preferences.appearance,
                    version: profile.preferences.version,
                },
            },
        })
    }
    .await;
    match result {
        Ok(body) => with_headers((StatusCode::OK, Json(body)).into_response()),
        Err(error) => error_response(error),
    }
}

/// PATCH parity with the retained TypeScript `accountPreferencesRequest`:
/// registered-host gate (404), exact Origin header (403), session (401),
/// JSON content type (415), 2048-byte bound (413), JSON syntax (422), then
/// the owner command validation, account key and transaction. The command
/// port's business errors surface verbatim.
async fn save(State(state): State<Arc<PreferencesState>>, request: Request) -> Response {
    let result = async move {
        let host = unique_header(request.headers(), header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(not_found)?;
        let target = state.targets.get(host).ok_or_else(not_found)?;
        let origin_ok = matches!(
            unique_header(request.headers(), header::ORIGIN),
            Ok(Some(value)) if value == target.origin
                && url::Url::parse(value)
                    .map(|parsed| parsed.host_str() == Some(host))
                    .unwrap_or(false)
        );
        if !origin_ok {
            return Err(origin_forbidden());
        }

        let headers = request.headers().clone();
        let user_id = target
            .session
            .current_user(&headers)
            .await?
            .filter(|value| valid_user_id(value))
            .ok_or_else(sign_in)?;

        let content_type_ok = headers
            .get(header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
            .is_some_and(|value| value.starts_with("application/json"));
        if !content_type_ok {
            return Err(json_required());
        }
        let bytes = to_bytes(request.into_body(), 2048)
            .await
            .map_err(|_| request_too_large())?;
        let body: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| invalid_json())?;
        let command = parse_preference_command(&body)?;

        let key = account_preference_key(&user_id);
        if command.account_key != key {
            return Err(context_changed_saving());
        }
        let profile = target
            .command
            .save_preference(&headers, &user_id, command)
            .await?;
        Ok::<_, BusinessError>(PreferencesEnvelope {
            data: PreferenceData {
                key,
                preference: PreferenceProjection {
                    language: profile.preferences.language,
                    appearance: profile.preferences.appearance,
                    version: profile.preferences.version,
                },
            },
        })
    }
    .await;
    match result {
        Ok(body) => with_headers((StatusCode::OK, Json(body)).into_response()),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        application::account_profile::AccountProfileFuture,
        domain::account_profile::{AccountPreferences, ProfileRecord},
    };
    use axum::{
        body::{Body, to_bytes},
        http::Request as HttpRequest,
    };
    use std::sync::Mutex;
    use tower::ServiceExt;

    #[derive(Clone)]
    struct Session {
        user: Option<String>,
        calls: Arc<Mutex<usize>>,
    }
    impl Session {
        fn new(user: Option<&str>) -> Self {
            Self {
                user: user.map(str::to_owned),
                calls: Arc::new(Mutex::new(0)),
            }
        }
    }
    impl PreferencesSession for Session {
        fn current_user<'a>(&'a self, _: &'a HeaderMap) -> PreferencesSessionFuture<'a> {
            *self.calls.lock().unwrap() += 1;
            Box::pin(std::future::ready(Ok(self.user.clone())))
        }
    }

    struct Command {
        seen: Arc<Mutex<Vec<(String, PreferenceCommand)>>>,
        result: Result<AccountProfile, BusinessError>,
    }
    impl PreferencesCommandPort for Command {
        fn save_preference<'a>(
            &'a self,
            _: &'a HeaderMap,
            user_id: &'a str,
            command: PreferenceCommand,
        ) -> PreferencesCommandFuture<'a> {
            self.seen
                .lock()
                .unwrap()
                .push((user_id.to_owned(), command));
            let result = self.result.clone();
            Box::pin(async move { result })
        }
    }

    fn command_ok() -> (Arc<Command>, Arc<Mutex<Vec<(String, PreferenceCommand)>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let probe = Arc::new(Command {
            seen: seen.clone(),
            result: Ok(AccountProfile {
                name: "Ada".into(),
                email: "ada@example.test".into(),
                preferences: AccountPreferences {
                    language: "th".into(),
                    appearance: "dark".into(),
                    version: 8,
                },
            }),
        });
        (probe, seen)
    }

    fn session(user: Option<&str>) -> Session {
        Session::new(user)
    }

    struct Reader {
        record: Option<ProfileRecord>,
        seen: Arc<Mutex<Vec<String>>>,
    }
    impl AccountProfileReader for Reader {
        fn read<'a>(&'a self, user_id: &'a str) -> AccountProfileFuture<'a, Option<ProfileRecord>> {
            self.seen.lock().unwrap().push(user_id.to_owned());
            Box::pin(std::future::ready(Ok(self.record.clone())))
        }
    }

    fn target(
        session: Session,
        reader: Arc<dyn AccountProfileReader>,
        command: Arc<dyn PreferencesCommandPort>,
    ) -> PreferencesTarget {
        PreferencesTarget {
            host: "acme.example.test".into(),
            origin: "https://acme.example.test".into(),
            session: Arc::new(session),
            reader,
            command,
        }
    }

    fn ok_command() -> Arc<dyn PreferencesCommandPort> {
        command_ok().0
    }

    fn record() -> ProfileRecord {
        ProfileRecord {
            name: "Ada".into(),
            email: "ada@example.test".into(),
            language: Some("th".into()),
            appearance: Some("dark".into()),
            version: Some(7),
        }
    }

    fn router(session: Session, reader: Arc<dyn AccountProfileReader>) -> Router {
        native_l15_preferences_router(vec![target(session, reader, ok_command())]).unwrap()
    }

    async fn get(router: Router, uri: &str, host: &str, origin: Option<&str>) -> Response {
        let mut builder = HttpRequest::builder().uri(uri).header(header::HOST, host);
        if let Some(origin) = origin {
            builder = builder.header(header::ORIGIN, origin);
        }
        router
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    const USER_KEY: &str = "113fd15ac4a7a2ea23d256f170ad6445c75f6f62304f11db519faddb20f54cb9";
    const HOST: &str = "acme.example.test";
    const ORIGIN: &str = "https://acme.example.test";

    fn patch_body() -> String {
        format!(r#"{{"accountKey":"{USER_KEY}","expectedVersion":7,"appearance":"dark"}}"#)
    }

    async fn patch(
        router: Router,
        host: &str,
        origin: Option<&str>,
        content_type: Option<&str>,
        body: &str,
    ) -> Response {
        let mut builder = HttpRequest::builder()
            .method("PATCH")
            .uri("/api/v1/account/preferences")
            .header(header::HOST, host);
        if let Some(origin) = origin {
            builder = builder.header(header::ORIGIN, origin);
        }
        if let Some(content_type) = content_type {
            builder = builder.header(header::CONTENT_TYPE, content_type);
        }
        router
            .oneshot(builder.body(Body::from(body.to_owned())).unwrap())
            .await
            .unwrap()
    }

    async fn body_text(response: Response) -> Vec<u8> {
        to_bytes(response.into_body(), 8192).await.unwrap().to_vec()
    }

    #[test]
    fn key_is_byte_identical_to_the_owner_hash() {
        assert_eq!(
            account_preference_key("user-1"),
            "113fd15ac4a7a2ea23d256f170ad6445c75f6f62304f11db519faddb20f54cb9"
        );
    }

    #[test]
    fn router_rejects_empty_and_duplicate_targets() {
        let reader: Arc<dyn AccountProfileReader> = Arc::new(Reader {
            record: None,
            seen: Arc::new(Mutex::new(Vec::new())),
        });
        assert!(native_l15_preferences_router(vec![]).is_err());
        let t = target(session(Some("user-1")), reader.clone(), ok_command());
        assert!(native_l15_preferences_router(vec![t]).is_ok());
        assert!(
            native_l15_preferences_router(vec![
                target(session(Some("user-1")), reader.clone(), ok_command()),
                target(session(Some("user-1")), reader, ok_command()),
            ])
            .is_err()
        );
    }

    #[tokio::test]
    async fn read_returns_the_exact_public_envelope_and_headers() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let reader = Arc::new(Reader {
            record: Some(record()),
            seen: seen.clone(),
        });
        let response = get(
            router(session(Some("user-1")), reader),
            "/api/v1/account/preferences",
            "acme.example.test",
            Some("https://acme.example.test"),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        assert_eq!(response.headers()[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
        let body = to_bytes(response.into_body(), 8192).await.unwrap();
        assert_eq!(
            &body[..],
            br#"{"data":{"key":"113fd15ac4a7a2ea23d256f170ad6445c75f6f62304f11db519faddb20f54cb9","preference":{"language":"th","appearance":"dark","version":7}}}"#
        );
        assert_eq!(seen.lock().unwrap().as_slice(), &["user-1".to_owned()]);
    }

    #[tokio::test]
    async fn missing_preference_row_uses_owner_defaults() {
        let reader = Arc::new(Reader {
            record: Some(ProfileRecord {
                language: None,
                appearance: None,
                version: None,
                ..record()
            }),
            seen: Arc::new(Mutex::new(Vec::new())),
        });
        let response = get(
            router(session(Some("user-1")), reader),
            "/api/v1/account/preferences",
            "acme.example.test",
            None,
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), 8192).await.unwrap();
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            value["data"]["preference"],
            serde_json::json!({"language":"en","appearance":"system","version":0})
        );
    }

    #[tokio::test]
    async fn absent_user_fails_closed() {
        let reader = Arc::new(Reader {
            record: None,
            seen: Arc::new(Mutex::new(Vec::new())),
        });
        let response = get(
            router(session(Some("user-1")), reader),
            "/api/v1/account/preferences",
            "acme.example.test",
            None,
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn host_origin_session_and_key_guard_fail_closed() {
        let reader: Arc<dyn AccountProfileReader> = Arc::new(Reader {
            record: Some(record()),
            seen: Arc::new(Mutex::new(Vec::new())),
        });
        let app = router(session(Some("user-1")), reader.clone());
        assert_eq!(
            get(
                app.clone(),
                "/api/v1/account/preferences",
                "other.example.test",
                None
            )
            .await
            .status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            get(
                app.clone(),
                "/api/v1/account/preferences",
                "acme.example.test",
                Some("https://evil.example.test")
            )
            .await
            .status(),
            StatusCode::NOT_FOUND
        );
        let anonymous = router(session(None), reader.clone());
        let response = get(
            anonymous,
            "/api/v1/account/preferences",
            "acme.example.test",
            None,
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        let stale = get(
            app,
            "/api/v1/account/preferences?accountKey=stale",
            "acme.example.test",
            None,
        )
        .await;
        assert_eq!(stale.status(), StatusCode::CONFLICT);
        let body = to_bytes(stale.into_body(), 8192).await.unwrap();
        assert_eq!(body[..], *br#"{"error":{"code":"ACCOUNT_CONTEXT_CHANGED","message":"Your account changed. Reload before editing these settings."}}"#);
    }

    fn patch_router(
        session: Session,
        command: Arc<dyn PreferencesCommandPort>,
    ) -> (Router, Arc<Mutex<Vec<String>>>) {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let reader = Arc::new(Reader {
            record: Some(record()),
            seen: seen.clone(),
        });
        let app = native_l15_preferences_router(vec![target(session, reader, command)]).unwrap();
        (app, seen)
    }

    #[tokio::test]
    async fn patch_saves_and_returns_the_exact_public_envelope() {
        let (command, command_seen) = command_ok();
        let (app, reader_seen) = patch_router(session(Some("user-1")), command);
        let response = patch(
            app,
            HOST,
            Some(ORIGIN),
            Some("application/json; charset=utf-8"),
            &patch_body(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers()[header::CACHE_CONTROL],
            "private, no-store"
        );
        assert_eq!(response.headers()[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(
            response.headers()[header::X_CONTENT_TYPE_OPTIONS],
            "nosniff"
        );
        assert_eq!(
            body_text(response).await,
            br#"{"data":{"key":"113fd15ac4a7a2ea23d256f170ad6445c75f6f62304f11db519faddb20f54cb9","preference":{"language":"th","appearance":"dark","version":8}}}"#.to_vec()
        );
        assert_eq!(
            command_seen.lock().unwrap().as_slice(),
            &[(
                "user-1".to_owned(),
                PreferenceCommand {
                    account_key: USER_KEY.into(),
                    expected_version: 7,
                    language: None,
                    appearance: Some("dark".into()),
                },
            )]
        );
        assert!(reader_seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn patch_origin_gate_runs_before_session_and_command() {
        let (command, command_seen) = command_ok();
        let probe = session(Some("user-1"));
        let calls = probe.calls.clone();
        let (app, _) = patch_router(probe, command);
        for origin in [Some("https://elsewhere.example.test"), None] {
            let response = patch(
                app.clone(),
                HOST,
                origin,
                Some("application/json"),
                &patch_body(),
            )
            .await;
            assert_eq!(response.status(), StatusCode::FORBIDDEN);
            assert_eq!(
                body_text(response).await,
                br#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Change these settings from the current application."}}"#.to_vec()
            );
        }
        let unknown = patch(
            app,
            "unknown.example.test",
            Some("https://unknown.example.test"),
            Some("application/json"),
            &patch_body(),
        )
        .await;
        assert_eq!(unknown.status(), StatusCode::NOT_FOUND);
        assert_eq!(*calls.lock().unwrap(), 0);
        assert!(command_seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn patch_session_content_type_size_and_json_fail_closed() {
        let (command, command_seen) = command_ok();
        let (app, _) = patch_router(session(None), command);
        let response = patch(
            app,
            HOST,
            Some(ORIGIN),
            Some("application/json"),
            &patch_body(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert_eq!(
            body_text(response).await,
            br#"{"error":{"code":"SIGN_IN_REQUIRED","message":"Sign in to save your preferences."}}"#.to_vec()
        );
        assert!(command_seen.lock().unwrap().is_empty());

        let (command, command_seen) = command_ok();
        let (app, _) = patch_router(session(Some("user-1")), command);
        let response = patch(
            app.clone(),
            HOST,
            Some(ORIGIN),
            Some("text/plain"),
            &patch_body(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
        assert_eq!(
            body_text(response).await,
            br#"{"error":{"code":"JSON_REQUIRED","message":"Submit valid preferences."}}"#.to_vec()
        );

        let oversized = "x".repeat(2049);
        let response = patch(
            app.clone(),
            HOST,
            Some(ORIGIN),
            Some("application/json"),
            &oversized,
        )
        .await;
        assert_eq!(response.status(), StatusCode::PAYLOAD_TOO_LARGE);
        assert_eq!(
            body_text(response).await,
            br#"{"error":{"code":"REQUEST_TOO_LARGE","message":"This request is too large."}}"#
                .to_vec()
        );

        let response = patch(app, HOST, Some(ORIGIN), Some("application/json"), "{").await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(
            body_text(response).await,
            br#"{"error":{"code":"INVALID_JSON","message":"Submit valid preferences."}}"#.to_vec()
        );
        assert!(command_seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn patch_shape_and_key_errors_match_the_owner() {
        let (command, command_seen) = command_ok();
        let (app, _) = patch_router(session(Some("user-1")), command);
        for body in [
            r#"{"accountKey":"113fd15ac4a7a2ea23d256f170ad6445c75f6f62304f11db519faddb20f54cb9","expectedVersion":7}"#,
            r#"{"accountKey":"113fd15ac4a7a2ea23d256f170ad6445c75f6f62304f11db519faddb20f54cb9","expectedVersion":7,"appearance":"dark","extra":1}"#,
            r#"{"accountKey":"113fd15ac4a7a2ea23d256f170ad6445c75f6f62304f11db519faddb20f54cb9","expectedVersion":7,"language":"fr"}"#,
            r#"{"accountKey":"not-hex","expectedVersion":7,"appearance":"dark"}"#,
            r#"[1,2]"#,
        ] {
            let response = patch(
                app.clone(),
                HOST,
                Some(ORIGIN),
                Some("application/json"),
                body,
            )
            .await;
            assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(
                body_text(response).await,
                br#"{"error":{"code":"INVALID_ACCOUNT_PREFERENCES","message":"Review your language and theme."}}"#.to_vec()
            );
        }

        let stale_key = "0".repeat(64);
        let body =
            format!(r#"{{"accountKey":"{stale_key}","expectedVersion":7,"appearance":"dark"}}"#);
        let response = patch(app, HOST, Some(ORIGIN), Some("application/json"), &body).await;
        assert_eq!(response.status(), StatusCode::CONFLICT);
        assert_eq!(
            body_text(response).await,
            br#"{"error":{"code":"ACCOUNT_CONTEXT_CHANGED","message":"Your account changed. Reload before saving these settings."}}"#.to_vec()
        );
        assert!(command_seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn patch_surfaces_owner_errors_verbatim() {
        for (error, expected_status, expected_body) in [
            (
                BusinessError::new(
                    FailureKind::Unauthenticated,
                    "SESSION_REVOKED",
                    "Sign in again to edit your account.",
                ),
                StatusCode::UNAUTHORIZED,
                br#"{"error":{"code":"SESSION_REVOKED","message":"Sign in again to edit your account."}}"#.to_vec(),
            ),
            (
                BusinessError::new(
                    FailureKind::Conflict,
                    "ACCOUNT_PREFERENCES_CHANGED",
                    "Your account settings changed. Review the current settings.",
                ),
                StatusCode::CONFLICT,
                br#"{"error":{"code":"ACCOUNT_PREFERENCES_CHANGED","message":"Your account settings changed. Review the current settings."}}"#.to_vec(),
            ),
            (
                BusinessError::new(
                    FailureKind::Unavailable,
                    "ACCOUNT_PREFERENCES_FAILED",
                    "Your account settings could not be saved.",
                ),
                StatusCode::INTERNAL_SERVER_ERROR,
                br#"{"error":{"code":"ACCOUNT_PREFERENCES_FAILED","message":"Your account settings could not be saved."}}"#.to_vec(),
            ),
        ] {
            let seen = Arc::new(Mutex::new(Vec::new()));
            let probe = Arc::new(Command { seen, result: Err(error) });
            let (app, _) = patch_router(session(Some("user-1")), probe);
            let response = patch(
                app,
                HOST,
                Some(ORIGIN),
                Some("application/json"),
                &patch_body(),
            )
            .await;
            assert_eq!(response.status(), expected_status);
            assert_eq!(body_text(response).await, expected_body);
        }
    }
}
