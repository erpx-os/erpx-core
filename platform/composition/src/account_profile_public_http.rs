//! Composition boundary for the public Account profile route.
//!
//! The canonical Account parser verifies the browser cookie; this backend then
//! calls the existing native profile reader or the profile/preferences command
//! owner inside one serializable Control transaction. No SQL or TS session
//! logic lives here.

use erpx_identity_access_server::public::{
    AccountPolicy, AccountSession, DeviceProof, RequestAudience,
    account_holding_bindings::ConfiguredHoldingRegistry,
    account_inbound_http::parse_inbound_account_request,
    account_profile_read::{
        AccountProfile, AccountProfileCommandInput, AccountProfilePublicPort,
        AccountProfilePublicTarget, CommandActor, PgAccountProfileReader, ProfileQuery,
        parse_profile_command, read_profile, save_account_profile,
    },
    account_sessions::verify_session_in_transaction,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, Router};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "ACCOUNT_PREFERENCES_FAILED",
            "Your account settings could not be saved.",
        ),
    }
}

fn sign_in_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SIGN_IN_REQUIRED",
        "Sign in to edit your account.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub struct AccountProfilePublicBackend {
    control: DatabasePool,
    policy: Arc<AccountPolicy>,
    holdings: Arc<ConfiguredHoldingRegistry>,
    clock: Arc<dyn Clock + Send + Sync>,
    reader: Arc<PgAccountProfileReader>,
}

impl AccountProfilePublicBackend {
    pub fn new(
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        holdings: Arc<ConfiguredHoldingRegistry>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            reader: Arc::new(PgAccountProfileReader::new(control.clone())),
            control,
            policy,
            holdings,
            clock,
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
            .map_err(business)?
            .ok_or_else(sign_in_required)?;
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

impl AccountProfilePublicPort for AccountProfilePublicBackend {
    fn read<'a>(
        &'a self,
        headers: &'a HeaderMap,
    ) -> Pin<Box<dyn Future<Output = Result<AccountProfile, BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            let session = self.session(headers).await?;
            read_profile(
                self.reader.as_ref(),
                ProfileQuery {
                    user_id: session.user.id,
                },
            )
            .await?
            .ok_or_else(sign_in_required)
        })
    }

    fn save<'a>(
        &'a self,
        headers: &'a HeaderMap,
        body: serde_json::Value,
    ) -> Pin<Box<dyn Future<Output = Result<AccountProfile, BusinessError>> + Send + 'a>> {
        Box::pin(async move {
            let session = self.session(headers).await?;
            let input = AccountProfileCommandInput::Profile(parse_profile_command(&body)?);
            let actor = Self::actor(&session);
            let now = self.clock.now().get();
            let control = self.control.clone();
            let clock = self.clock.clone();
            PgUnitOfWork::new(control)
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
                .map_err(business)
        })
    }
}

pub fn account_profile_public_router(
    control: DatabasePool,
    policy: Arc<AccountPolicy>,
    holdings: Arc<ConfiguredHoldingRegistry>,
    clock: Arc<dyn Clock + Send + Sync>,
    targets: Vec<(String, String)>,
) -> Result<Router, BusinessError> {
    let backend: Arc<dyn AccountProfilePublicPort> =
        Arc::new(AccountProfilePublicBackend::new(control, policy, holdings, clock));
    erpx_identity_access_server::public::account_profile_read::account_profile_public_router(
        targets
            .into_iter()
            .map(|(host, origin)| AccountProfilePublicTarget {
                host,
                origin,
                port: backend.clone(),
            })
            .collect(),
    )
}
