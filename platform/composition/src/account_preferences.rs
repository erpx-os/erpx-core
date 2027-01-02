//! Self-contained Account R3 composition slice for the native read routes.
//!
//! `GET` and `PATCH /api/v1/account/preferences` are mounted here. The owner
//! router (`native_r3_l15_preferences`) owns the exact bytes, headers and
//! host/origin allow-list; this module only binds the composition-verified
//! Account context user, the owner Control reader and the Control command
//! backend. The same `x-erpx-context-user` mapping is used by the private
//! Account profile read that this route sits beside. Holding targets keep
//! those gateway-injected headers; the Account-host target instead adapts
//! the cookie-verifying profile backend ports (`AccountCookiePorts` below),
//! because the gateway injects no context headers on the Account host.
//!
//! `POST /api/v1/account/quick-access/{area}` and
//! `GET,POST /api/customer-portal/{holdingSlug}/quick-access` are deliberately
//! NOT mounted: their owner routers need a verified scope whose exact
//! `available_ids`/`context_key` inputs have no Rust public port yet (see the
//! gap notes at the bottom). Mounting them with inferred values would widen or
//! narrow the retired validation, so both fail closed at composition time.
//!
//! Lead integration lines:
//! `lib.rs`: `#[cfg(feature = "private-field-api")] pub mod account_r3;`
//! `holding_route_mounts.rs`: `router = crate::account_preferences::mount(router, config, pools)?;`

use crate::private_development_api::DevelopmentApiConfiguration;
use axum::Router;
use erpx_identity_access_server::public::{
    AccountPolicy, AccountSession, DeviceProof, RequestAudience, SystemAccountClock,
    account_holding_bindings::ConfiguredHoldingRegistry,
    account_inbound_http::parse_inbound_account_request,
    account_profile_read::{
        AccountProfileCommandInput, CommandActor, PgAccountProfileReader, PreferenceCommand,
        save_account_profile, valid_user_id,
    },
    account_sessions::verify_session_in_transaction,
    native_r3_l15_preferences::{
        PreferencesCommandFuture, PreferencesCommandPort, PreferencesSession,
        PreferencesSessionFuture, PreferencesTarget, native_l15_preferences_router,
    },
};
use erpx_platform_runtime_server::public::{
    http_support::{HeaderMap, HeaderName},
    postgres::{DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions},
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use std::{collections::BTreeSet, sync::Arc};

const CONTEXT_USER: HeaderName = HeaderName::from_static("x-erpx-context-user");
const CONTEXT_SESSION: HeaderName = HeaderName::from_static("x-erpx-context-session");
const PREFERENCE_AUDIENCE: HeaderName = HeaderName::from_static("x-erpx-preference-audience");
const PREFERENCES_ERROR: &str = "PRIVATE_API_ACCOUNT_R3_PREFERENCES_INVALID";

fn sign_in() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SIGN_IN_REQUIRED",
        "Sign in to save your preferences.",
    )
}

/// The private gateway verifies the Better Auth session through
/// `/internal/session-context` and injects exactly one bounded context-user
/// header. The owner never sees a cookie or mints an identity; it only receives
/// this port's mapped user id, exactly as the Account profile read does.
#[derive(Clone, Copy)]
struct ContextUserSession;

impl PreferencesSession for ContextUserSession {
    fn current_user<'a>(&'a self, headers: &'a HeaderMap) -> PreferencesSessionFuture<'a> {
        Box::pin(async move {
            let mut values = headers.get_all(CONTEXT_USER).iter();
            let first = values.next();
            if values.next().is_some() {
                return Err(sign_in());
            }
            Ok(first
                .and_then(|value| value.to_str().ok())
                .filter(|value| valid_user_id(value))
                .map(str::to_owned))
        })
    }
}

fn command_invalid() -> BusinessError {
    BusinessError::invalid(
        "ACCOUNT_PROFILE_REQUEST_INVALID",
        "Use one bounded account profile command.",
    )
}

fn session_revoked() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SESSION_REVOKED",
        "Sign in again to edit your account.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(command_invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| command_invalid()))
        .transpose()
}

/// Build the owner command actor from the gateway-injected headers, mirroring
/// `command_actor` in the owner command router: exactly one bounded session
/// id and at most one bounded audience.
fn actor_from_headers(headers: &HeaderMap, user_id: &str) -> Result<CommandActor, BusinessError> {
    let session_id = unique_header(headers, CONTEXT_SESSION)?
        .filter(|value| !value.is_empty() && value.len() <= 200)
        .ok_or_else(session_revoked)?;
    let audience = match unique_header(headers, PREFERENCE_AUDIENCE)? {
        Some(value) if value.is_empty() || value.len() > 128 => return Err(command_invalid()),
        Some(value) => Some(value.to_owned()),
        None => None,
    };
    Ok(CommandActor {
        user_id: user_id.to_owned(),
        session_id: session_id.to_owned(),
        audience,
    })
}

/// Composition PATCH backend mirroring `AccountProfileCommandBackend` in
/// `private_development_api`: one Control transaction per command, delegated
/// whole to `save_account_profile`, with a persistence fault reported as the
/// owner's `ACCOUNT_PREFERENCES_FAILED`.
struct PreferencesBackend {
    control: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl PreferencesBackend {
    fn new(control: DatabasePool) -> Self {
        Self {
            control,
            clock: Arc::new(SystemAccountClock),
        }
    }
}

impl PreferencesCommandPort for PreferencesBackend {
    fn save_preference<'a>(
        &'a self,
        headers: &'a HeaderMap,
        user_id: &'a str,
        command: PreferenceCommand,
    ) -> PreferencesCommandFuture<'a> {
        let control = self.control.clone();
        let clock = self.clock.clone();
        Box::pin(async move {
            let actor = actor_from_headers(headers, user_id)?;
            let now = clock.now().get();
            PgUnitOfWork::new(control)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let command = command.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        save_account_profile(
                            &mut *connection,
                            actor,
                            AccountProfileCommandInput::Preference(command),
                            now,
                            move || clock.now().get(),
                        )
                        .await
                        .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => BusinessError::new(
                        FailureKind::Unavailable,
                        "ACCOUNT_PREFERENCES_FAILED",
                        "Your account settings could not be saved.",
                    ),
                })
        })
    }
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn failed(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "ACCOUNT_PREFERENCES_FAILED",
            "Your account settings could not be saved.",
        ),
    }
}

/// Cookie-verifying ports for the Account-host target, mirroring
/// `AccountProfilePublicBackend` (`account_profile_public_http.rs`): the
/// browser cookie is verified inside Rust against the Account audience, so
/// no gateway-injected header is involved. The only adaptation is the
/// no-session error, which reuses this route's `sign_in()` bytes instead of
/// the profile route's message.
struct AccountCookiePorts {
    control: DatabasePool,
    policy: Arc<AccountPolicy>,
    holdings: Arc<ConfiguredHoldingRegistry>,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl AccountCookiePorts {
    fn new(
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        holdings: Arc<ConfiguredHoldingRegistry>,
    ) -> Self {
        Self {
            control,
            policy,
            holdings,
            clock: Arc::new(SystemAccountClock),
        }
    }

    async fn session(&self, headers: &HeaderMap) -> Result<AccountSession, BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Account) {
            return Err(not_found());
        }
        let proof: DeviceProof = inbound.into_proof();
        let now = self.clock.now().get();
        let environment = self.policy.environment.clone();
        let holdings = self.holdings.clone();
        let audience = RequestAudience::Account;
        let session = PgUnitOfWork::new(self.control.clone())
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    verify_session_in_transaction(
                        &mut *connection,
                        &proof,
                        &audience,
                        &environment,
                        now,
                        &holdings,
                    )
                    .await
                })
            })
            .await
            .map_err(failed)?
            .ok_or_else(sign_in)?;
        Ok(session)
    }

    fn actor(session: &AccountSession) -> CommandActor {
        CommandActor {
            user_id: session.user.id.clone(),
            session_id: session.id.clone(),
            audience: Some("account".into()),
        }
    }
}

impl PreferencesSession for AccountCookiePorts {
    fn current_user<'a>(&'a self, headers: &'a HeaderMap) -> PreferencesSessionFuture<'a> {
        Box::pin(async move { Ok(Some(self.session(headers).await?.user.id)) })
    }
}

impl PreferencesCommandPort for AccountCookiePorts {
    fn save_preference<'a>(
        &'a self,
        headers: &'a HeaderMap,
        _user_id: &'a str,
        command: PreferenceCommand,
    ) -> PreferencesCommandFuture<'a> {
        Box::pin(async move {
            let session = self.session(headers).await?;
            let actor = Self::actor(&session);
            let input = AccountProfileCommandInput::Preference(command);
            let now = self.clock.now().get();
            let clock = self.clock.clone();
            PgUnitOfWork::new(self.control.clone())
                .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    Box::pin(async move {
                        save_account_profile(
                            &mut *connection,
                            actor.clone(),
                            input.clone(),
                            now,
                            move || clock.now().get(),
                        )
                        .await
                        .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(failed)
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PreferenceSpec {
    host: String,
    origin: String,
}

/// Account-host spec beside the Holding specs, mirroring the profile public
/// router's single `(account_host, account_origin)` target. Appended only for
/// the https origins the owner router accepts; http loopback profiles keep
/// the retained TS route (no pin is added for those hosts).
fn with_account_spec(
    mut specs: Vec<PreferenceSpec>,
    account_host: &str,
    account_origin: &str,
) -> Vec<PreferenceSpec> {
    if account_origin == format!("https://{account_host}") {
        specs.push(PreferenceSpec {
            host: account_host.to_owned(),
            origin: account_origin.to_owned(),
        });
    }
    specs
}

fn specs(config: &DevelopmentApiConfiguration) -> Vec<PreferenceSpec> {
    let holdings: Vec<PreferenceSpec> = config
        .holdings
        .iter()
        .map(|holding| PreferenceSpec {
            host: holding.host.clone(),
            origin: format!("https://{}", holding.host),
        })
        .collect();
    with_account_spec(
        holdings,
        config.account_host(),
        &config.account_policy().account_origin,
    )
}

/// Transport-only validation; the owner router repeats it on every request.
fn validate_specs(specs: &[PreferenceSpec]) -> Result<(), &'static str> {
    let mut hosts = BTreeSet::new();
    for spec in specs {
        if spec.host.is_empty()
            || spec.origin != format!("https://{}", spec.host)
            || !hosts.insert(spec.host.clone())
        {
            return Err(PREFERENCES_ERROR);
        }
    }
    if specs.is_empty() {
        return Err(PREFERENCES_ERROR);
    }
    Ok(())
}

fn pool_count_matches(count: usize, holdings: usize) -> bool {
    count == holdings + 1
}

fn targets(config: &DevelopmentApiConfiguration, control: DatabasePool) -> Vec<PreferencesTarget> {
    let session: Arc<dyn PreferencesSession> = Arc::new(ContextUserSession);
    let command: Arc<dyn PreferencesCommandPort> =
        Arc::new(PreferencesBackend::new(control.clone()));
    let cookie = Arc::new(AccountCookiePorts::new(
        control.clone(),
        config.account_policy(),
        config.configured_holdings(),
    ));
    let cookie_session: Arc<dyn PreferencesSession> = cookie.clone();
    let cookie_command: Arc<dyn PreferencesCommandPort> = cookie;
    let account_host = config.account_host();
    specs(config)
        .into_iter()
        .map(|spec| {
            let (session, command) = if spec.host.as_str() == account_host {
                (cookie_session.clone(), cookie_command.clone())
            } else {
                (session.clone(), command.clone())
            };
            PreferencesTarget {
                host: spec.host,
                origin: spec.origin,
                session,
                reader: Arc::new(PgAccountProfileReader::new(control.clone())),
                command,
            }
        })
        .collect()
}

/// Merge the mounted Account R3 preferences routes into the private API
/// router. `pools[0]` is the Control pool that owns
/// `user`/`account_preferences`; no Holding pool is used by this slice.
pub fn mount(
    router: Router,
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
) -> Result<Router, &'static str> {
    if !pool_count_matches(pools.len(), config.holdings.len()) {
        return Err("PRIVATE_API_ACCOUNT_R3_POOL_MISMATCH");
    }
    let specs = specs(config);
    validate_specs(&specs)?;
    let preferences = native_l15_preferences_router(targets(config, pools[0].clone()))
        .map_err(|_| PREFERENCES_ERROR)?;
    Ok(router.merge(preferences))
}

// Gap 1 — account quick-access save (`native_r3_quick_access_save`): the owner
// port needs `QuickAccessSaveScope { user_id, surface, context_key,
// available_ids }`. The context user is available here, but the exact
// `available_ids` are the ids of `accountQuickAccessItems(area, {hasWorkspace,
// hasRoles})` (modules/identity-access/server/src/domain/account-quick-access.ts:5)
// and the `work-role` `context_key` is `workspaceBase(parsed.scope)` from a
// validated `from` page plus `workRoleOptions(parsed.scope)`
// (modules/identity-access/server/src/adapters/account-quick-access-request.ts:19-29).
// No Rust public port exposes those items/options; supplying an inferred list
// would change which pins `save_quick_access_preferences` accepts. Unmounted
// until identity-access/work-projection publish those ports.
//
// Gap 2 — customer-portal quick-access (`native_r3_portal_quick_access`): the
// owner port needs `PortalQuickAccessScope { user_id, context_key,
// available_ids }`. A verified customer identity can be proved through the
// existing `resolve_portal_customer` pattern, but the `context_key` is
// `holdingBindingBySlug(slug).id` and the `available_ids` come from
// `customerPortalQuickAccess(holdingSlug,(await nativeCustomerPortalItems(holdingSlug,requestHeaders)).items)`
// (modules/customer-360/server/src/adapters/portal-quick-access-request.ts:119).
// Native lane 33 exposes only `holding_id`/`slug`/`display_name`, not the
// binding id, and the portal projection items have no Rust port. Unmounted
// until those ports exist; no header-derived substitute is accepted.

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_identity_access_server::public::account_profile_read::{
        AccountPreferences, AccountProfile, AccountProfileFuture, AccountProfileReader,
        ProfileRecord,
    };
    use erpx_platform_runtime_server::public::http_support::{
        Body, Request, Response, StatusCode, body::to_bytes, header,
    };
    use tower::ServiceExt;

    fn spec(host: &str) -> PreferenceSpec {
        PreferenceSpec {
            host: host.to_owned(),
            origin: format!("https://{host}"),
        }
    }

    #[test]
    fn public_targets_are_exact_and_distinct() {
        assert!(validate_specs(&[
            spec("acme.jesadakorn.com"),
            spec("northstar.jesadakorn.com"),
            spec("erpx-internal.jesadakorn.com"),
        ])
        .is_ok());
        for invalid in [
            vec![],
            vec![spec("acme.jesadakorn.com"); 2],
            vec![spec("")],
            vec![PreferenceSpec {
                origin: "https://evil.test".to_owned(),
                ..spec("acme.jesadakorn.com")
            }],
        ] {
            assert_eq!(validate_specs(&invalid), Err(PREFERENCES_ERROR));
        }
    }

    #[test]
    fn account_spec_appends_only_for_https_account_origin() {
        let holdings = vec![spec("acme.jesadakorn.com")];
        let appended = with_account_spec(
            holdings.clone(),
            "account-dev-erpx.jesadakorn.com",
            "https://account-dev-erpx.jesadakorn.com",
        );
        assert_eq!(appended.len(), 2);
        assert_eq!(appended[1].host, "account-dev-erpx.jesadakorn.com");
        assert_eq!(
            appended[1].origin,
            "https://account-dev-erpx.jesadakorn.com"
        );
        assert!(validate_specs(&appended).is_ok());

        let skipped = with_account_spec(
            holdings.clone(),
            "loopback.erpxbrowser.test",
            "http://loopback.erpxbrowser.test:3102",
        );
        assert_eq!(skipped, holdings);

        let duplicate = with_account_spec(
            vec![spec("account-dev-erpx.jesadakorn.com")],
            "account-dev-erpx.jesadakorn.com",
            "https://account-dev-erpx.jesadakorn.com",
        );
        assert_eq!(validate_specs(&duplicate), Err(PREFERENCES_ERROR));
    }

    #[test]
    fn pool_count_must_be_control_plus_one_per_holding() {
        assert!(pool_count_matches(1, 0));
        assert!(pool_count_matches(3, 2));
        assert!(!pool_count_matches(0, 0));
        assert!(!pool_count_matches(2, 2));
        assert!(!pool_count_matches(1, 1));
    }

    #[test]
    fn context_user_session_is_single_bounded_and_verified() {
        let session = ContextUserSession;
        let mut headers = HeaderMap::new();
        assert_eq!(
            tokio::runtime::Runtime::new()
                .unwrap()
                .block_on(session.current_user(&headers))
                .unwrap(),
            None
        );
        headers.insert(CONTEXT_USER, "user-1".parse().unwrap());
        assert_eq!(
            tokio::runtime::Runtime::new()
                .unwrap()
                .block_on(session.current_user(&headers))
                .unwrap()
                .as_deref(),
            Some("user-1")
        );
        headers.append(CONTEXT_USER, "user-2".parse().unwrap());
        let error = tokio::runtime::Runtime::new()
            .unwrap()
            .block_on(session.current_user(&headers))
            .unwrap_err();
        assert_eq!(error.code, "SIGN_IN_REQUIRED");
        assert_eq!(error.kind, FailureKind::Unauthenticated);

        let mut bad = HeaderMap::new();
        bad.insert(CONTEXT_USER, "bad id!".parse().unwrap());
        assert_eq!(
            tokio::runtime::Runtime::new()
                .unwrap()
                .block_on(session.current_user(&bad))
                .unwrap(),
            None
        );
    }

    #[derive(Clone)]
    struct Reader;

    impl AccountProfileReader for Reader {
        fn read<'a>(&'a self, user_id: &'a str) -> AccountProfileFuture<'a, Option<ProfileRecord>> {
            let id = user_id.to_owned();
            Box::pin(async move {
                assert_eq!(id, "user-1");
                Ok(Some(ProfileRecord {
                    name: "Ada".into(),
                    email: "ada@example.test".into(),
                    language: Some("th".into()),
                    appearance: Some("dark".into()),
                    version: Some(7),
                }))
            })
        }
    }

    struct Command;

    impl PreferencesCommandPort for Command {
        fn save_preference<'a>(
            &'a self,
            _: &'a HeaderMap,
            _: &'a str,
            _: PreferenceCommand,
        ) -> PreferencesCommandFuture<'a> {
            Box::pin(std::future::ready(Ok(AccountProfile {
                name: "Ada".into(),
                email: "ada@example.test".into(),
                preferences: AccountPreferences {
                    language: "th".into(),
                    appearance: "dark".into(),
                    version: 8,
                },
            })))
        }
    }

    fn router() -> Router {
        native_l15_preferences_router(vec![PreferencesTarget {
            host: "acme.jesadakorn.com".into(),
            origin: "https://acme.jesadakorn.com".into(),
            session: Arc::new(ContextUserSession),
            reader: Arc::new(Reader),
            command: Arc::new(Command),
        }])
        .unwrap()
    }

    async fn get(headers: &[(&'static str, &str)]) -> Response {
        let mut builder = Request::builder().uri("/api/v1/account/preferences");
        for (name, value) in headers {
            builder = builder.header(*name, *value);
        }
        router()
            .oneshot(builder.body(Body::empty()).unwrap())
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn composition_authority_preserves_the_exact_public_read() {
        let response = get(&[
            ("host", "acme.jesadakorn.com"),
            ("x-erpx-context-user", "user-1"),
        ])
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(response.headers()[header::REFERRER_POLICY], "no-referrer");
        assert_eq!(response.headers()[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
        let body = to_bytes(response.into_body(), 8192).await.unwrap();
        assert_eq!(
            &body[..],
            br#"{"data":{"key":"113fd15ac4a7a2ea23d256f170ad6445c75f6f62304f11db519faddb20f54cb9","preference":{"language":"th","appearance":"dark","version":7}}}"#
        );
    }

    struct CookieUser;

    impl PreferencesSession for CookieUser {
        fn current_user<'a>(&'a self, headers: &'a HeaderMap) -> PreferencesSessionFuture<'a> {
            let user = headers.get_all(header::COOKIE).iter().any(|value| {
                value
                    .to_str()
                    .is_ok_and(|cookie| cookie.contains("session=user-1"))
            });
            Box::pin(std::future::ready(Ok(user.then(|| "user-1".to_owned()))))
        }
    }

    fn account_router() -> Router {
        native_l15_preferences_router(vec![PreferencesTarget {
            host: "account-dev-erpx.jesadakorn.com".into(),
            origin: "https://account-dev-erpx.jesadakorn.com".into(),
            session: Arc::new(CookieUser),
            reader: Arc::new(Reader),
            command: Arc::new(Command),
        }])
        .unwrap()
    }

    #[tokio::test]
    async fn account_host_cookie_target_preserves_the_exact_public_read() {
        let with_cookie = Request::builder()
            .uri("/api/v1/account/preferences")
            .header("host", "account-dev-erpx.jesadakorn.com")
            .header("origin", "https://account-dev-erpx.jesadakorn.com")
            .header("cookie", "session=user-1")
            .body(Body::empty())
            .unwrap();
        let response = account_router().oneshot(with_cookie).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body = to_bytes(response.into_body(), 8192).await.unwrap();
        assert_eq!(
            &body[..],
            br#"{"data":{"key":"113fd15ac4a7a2ea23d256f170ad6445c75f6f62304f11db519faddb20f54cb9","preference":{"language":"th","appearance":"dark","version":7}}}"#
        );

        // Header identity alone must not authenticate the Account-host target.
        let header_only = Request::builder()
            .uri("/api/v1/account/preferences")
            .header("host", "account-dev-erpx.jesadakorn.com")
            .header("origin", "https://account-dev-erpx.jesadakorn.com")
            .header("x-erpx-context-user", "user-1")
            .body(Body::empty())
            .unwrap();
        let response = account_router().oneshot(header_only).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn missing_or_ambiguous_context_fails_closed() {
        let anonymous = get(&[("host", "acme.jesadakorn.com")]).await;
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
        let ambiguous = Request::builder()
            .uri("/api/v1/account/preferences")
            .header("host", "acme.jesadakorn.com")
            .header("x-erpx-context-user", "user-1")
            .header("x-erpx-context-user", "user-2")
            .body(Body::empty())
            .unwrap();
        let response = router().oneshot(ambiguous).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
}
