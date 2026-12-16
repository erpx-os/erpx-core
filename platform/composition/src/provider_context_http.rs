//! Composition transaction boundary for the native Platform provider-context
//! read/select owner. This file owns no SQL and no business rule: it opens one
//! serializable Control unit per call and delegates to the identity owner.

use erpx_identity_access_server::public::{
    AccountPolicy, AccountSession, DeviceProof, RequestAudience,
    account_holding_bindings::ConfiguredHoldingRegistry,
    account_inbound_http::parse_inbound_account_request,
    account_sessions::verify_session_in_transaction,
    provider_context::{
        ProviderContextActor, ProviderContextFuture, ProviderContextPort,
        ProviderContextPublicPort, ProviderContextPublicTarget, ProviderContextSelection,
        ProviderContextTarget, read_provider_context, select_provider_context,
    },
};
use erpx_platform_runtime_server::public::http_support::Router;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use std::sync::Arc;

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "PROVIDER_CONTEXT_PERSISTENCE",
            "The Platform role selection could not be completed.",
        ),
    }
}

pub struct ProviderContextBackend {
    control: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl ProviderContextBackend {
    pub fn new(control: DatabasePool, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self { control, clock }
    }
}

impl ProviderContextPort for ProviderContextBackend {
    fn read<'a>(&'a self, actor: ProviderContextActor) -> ProviderContextFuture<'a> {
        let control = self.control.clone();
        let clock = self.clock.clone();
        Box::pin(async move {
            let now = clock.now().get();
            PgUnitOfWork::new(control)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    Box::pin(async move {
                        read_provider_context(&mut *connection, &actor, now)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn select<'a>(
        &'a self,
        actor: ProviderContextActor,
        input: ProviderContextSelection,
        key: String,
    ) -> ProviderContextFuture<'a> {
        let control = self.control.clone();
        let clock = self.clock.clone();
        Box::pin(async move {
            let now = clock.now().get();
            PgUnitOfWork::new(control)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    let input = input.clone();
                    let key = key.clone();
                    Box::pin(async move {
                        select_provider_context(&mut *connection, &actor, &input, &key, now)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(business)
        })
    }
}

pub fn provider_context_router(
    control: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    targets: Vec<(String, String)>,
) -> Result<Router, BusinessError> {
    let backend: Arc<dyn ProviderContextPort> = Arc::new(ProviderContextBackend::new(control, clock));
    erpx_identity_access_server::public::provider_context::provider_context_router(
        targets
            .into_iter()
            .map(|(host, holding_slug)| ProviderContextTarget {
                host,
                holding_slug,
                port: backend.clone(),
            })
            .collect(),
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn sign_in_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SIGN_IN_REQUIRED",
        "Sign in to Administration.",
    )
}

fn session_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "ACCOUNT_SESSION_UNAVAILABLE",
            "The Account session is unavailable.",
        ),
    }
}

fn selected_cookie(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(erpx_platform_runtime_server::public::http_support::header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|part| {
            let (name, value) = part.trim().split_once('=')?;
            (name == "erpx_assignment_platform" && !value.is_empty() && value.len() <= 128)
                .then(|| value.to_owned())
        })
}

/// Browser-facing backend: the one canonical Account parser validates the
/// cookie, the Control unit verifies the current child session, and the owner
/// transaction runs the provider read/select. No Next transport or TS session
/// logic remains on this path.
pub struct ProviderContextPublicBackend {
    policy: Arc<AccountPolicy>,
    holdings: Arc<ConfiguredHoldingRegistry>,
    control: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    port: Arc<dyn ProviderContextPort>,
}

impl ProviderContextPublicBackend {
    pub fn new(
        policy: Arc<AccountPolicy>,
        holdings: Arc<ConfiguredHoldingRegistry>,
        control: DatabasePool,
        clock: Arc<dyn Clock + Send + Sync>,
        port: Arc<dyn ProviderContextPort>,
    ) -> Self {
        Self {
            policy,
            holdings,
            control,
            clock,
            port,
        }
    }

    async fn session(
        &self,
        headers: &HeaderMap,
    ) -> Result<(AccountSession, String), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        let audience = match inbound.audience() {
            RequestAudience::Holding { audience } => audience.clone(),
            RequestAudience::Account => return Err(not_found()),
        };
        let proof: DeviceProof = inbound.into_proof();
        let now = self.clock.now().get();
        let environment = self.policy.environment.clone();
        let holdings = self.holdings.clone();
        let requested = RequestAudience::Holding {
            audience: audience.clone(),
        };
        let session = PgUnitOfWork::new(self.control.clone())
            .run_once::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                Box::pin(async move {
                    verify_session_in_transaction(
                        &mut *connection,
                        &proof,
                        &requested,
                        &environment,
                        now,
                        &holdings,
                    )
                    .await
                })
            })
            .await
            .map_err(session_business)?
            .ok_or_else(sign_in_required)?;
        Ok((session, audience))
    }

    fn actor(session: AccountSession, audience: String, headers: &HeaderMap) -> ProviderContextActor {
        ProviderContextActor {
            user_id: session.user.id,
            session_id: session.id,
            audience: Some(audience),
            selected_cookie: selected_cookie(headers),
            remember: false,
        }
    }
}

impl ProviderContextPublicPort for ProviderContextPublicBackend {
    fn read<'a>(&'a self, headers: &'a HeaderMap) -> ProviderContextFuture<'a> {
        Box::pin(async move {
            let (session, audience) = self.session(headers).await?;
            self.port
                .read(Self::actor(session, audience, headers))
                .await
        })
    }

    fn select<'a>(
        &'a self,
        headers: &'a HeaderMap,
        input: ProviderContextSelection,
        key: String,
    ) -> ProviderContextFuture<'a> {
        Box::pin(async move {
            let (session, audience) = self.session(headers).await?;
            self.port
                .select(Self::actor(session, audience, headers), input, key)
                .await
        })
    }
}

pub fn provider_context_public_router(
    policy: Arc<AccountPolicy>,
    holdings: Arc<ConfiguredHoldingRegistry>,
    control: DatabasePool,
    clock: Arc<dyn Clock + Send + Sync>,
    targets: Vec<(String, String)>,
) -> Result<Router, BusinessError> {
    let port: Arc<dyn ProviderContextPort> =
        Arc::new(ProviderContextBackend::new(control.clone(), clock.clone()));
    let backend: Arc<dyn ProviderContextPublicPort> =
        Arc::new(ProviderContextPublicBackend::new(
            policy,
            holdings,
            control,
            clock,
            port,
        ));
    erpx_identity_access_server::public::provider_context::provider_context_public_router(
        targets
            .into_iter()
            .map(|(host, origin)| ProviderContextPublicTarget {
                host,
                origin,
                port: backend.clone(),
            })
            .collect(),
    )
}
