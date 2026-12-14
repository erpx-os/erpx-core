//! Legal portal authority. The cookie session is parsed by Identity and
//! verified inside one Control transaction (`verify_holding_account_control`,
//! as in `native_account_preferences`); this adapter mints nothing and only
//! projects the verified user plus the Holding binding id (`context_key`).
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_control_scope::verify_holding_account_control,
    account_holding_bindings::ConfiguredHoldingRegistry,
    account_inbound_http::parse_inbound_account_request,
};
use erpx_identity_access_server::public::account_sessions::verify_session_in_transaction;
use erpx_legal_server::public::legal_enrollment_continuation::{
    ContinuationAuthority, ContinuationVerified,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_legal_server::public::native_r3_legal_portal::{
    PortalActor, PortalAuthority, PortalFuture, PortalIdentifiers, PortalVerified,
    PortalVerifyRequest,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use std::sync::Arc;

/// Fresh `legal_access_events` identifiers for the portal detail audit
/// writer (`PgPortalDetailAudit`); the owner crate mints nothing itself.
pub struct LegalPortalIdentifiers;

impl PortalIdentifiers for LegalPortalIdentifiers {
    fn next(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_PORTAL_UNAVAILABLE",
        "The native Legal portal is unavailable.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

/// Real `legalPortalPurchasePredicate` semantics (`portal-purchases.ts:21`,
/// consumed at `portal-original-read.ts:16`): non-enforced modes are open.
/// Enforced mode needs the owner's dynamic EXISTS predicate, which the
/// bounded owner slice cannot execute yet, so it fails closed instead of
/// silently falling back to the open predicate.
pub fn purchase_predicate() -> Result<String, BusinessError> {
    match crate::work_probe::package_mode("ERPX_LEGAL_PACKAGE_ENFORCEMENT")? {
        PackageEnforcementMode::Enforced => Err(unavailable()),
        _ => Ok("TRUE".to_owned()),
    }
}

pub struct LegalPortalAuthority {
    control: DatabasePool,
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl LegalPortalAuthority {
    pub fn new(
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        registry: Arc<ConfiguredHoldingRegistry>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self {
            control,
            policy,
            registry,
            clock,
        }
    }
}

impl PortalAuthority for LegalPortalAuthority {
    fn verify<'a>(
        &'a self,
        request: PortalVerifyRequest<'a>,
    ) -> PortalFuture<'a, PortalVerified> {
        let inbound = parse_inbound_account_request(&self.policy, request.headers);
        let control = self.control.clone();
        let policy = self.policy.clone();
        let registry = self.registry.clone();
        let clock = self.clock.clone();
        let host = request.host.to_owned();
        let slug = request.holding_slug.to_owned();
        Box::pin(async move {
            let inbound = inbound?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(not_found());
            }
            let proof = inbound.into_proof();
            PgUnitOfWork::new(control)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |c| {
                    let policy = policy.clone();
                    let registry = registry.clone();
                    let clock = clock.clone();
                    let host = host.clone();
                    let slug = slug.clone();
                    let proof = proof.clone();
                    Box::pin(async move {
                        let account = verify_holding_account_control(
                            c,
                            &host,
                            proof,
                            (*policy).clone(),
                            registry,
                            clock.now().get(),
                        )
                        .await?;
                        // `holdingBindingBySlug`: the binding under the path
                        // slug must be the session's Holding; its id is the
                        // preference context key.
                        if account.holding_slug() != slug {
                            return Err(not_found().into());
                        }
                        let user = &account.session().user;
                        if !user.email_verified {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "LEGAL_EMAIL_UNVERIFIED",
                                "Verify your account email before opening shared legal documents.",
                            )
                            .into());
                        }
                        account.require_current(c, clock.now().get()).await?;
                        Ok(PortalVerified {
                            actor: PortalActor {
                                user_id: user.id.clone(),
                                email: user.email.to_lowercase(),
                                session_id: account.session().id.clone(),
                            },
                            context_key: account.holding_id().as_str().to_owned(),
                            audience: match policy.audience(&host) {
                                Some(RequestAudience::Holding { audience }) => Some(audience),
                                _ => None,
                            },
                            environment: Some(policy.environment.clone()),
                        })
                    })
                })
                .await
                .map_err(business)
        })
    }
}

fn session_changed() -> PgTransactionError<BusinessError> {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "SESSION_REVOKED",
        "Sign in again to continue.",
    )
    .into()
}

/// After the shell guard proved the account host, parse-stage
/// `NotFound` can only mean missing/mismatched cookie evidence —
/// the TS plain `UNAUTHENTICATED` throw. Availability/config
/// failures stay propagated, never masked as a login redirect.
fn continuation_login_error(error: BusinessError) -> BusinessError {
    match error.kind {
        FailureKind::Unauthenticated => error,
        FailureKind::NotFound => BusinessError::new(
            FailureKind::Unauthenticated,
            "UNAUTHENTICATED",
            "The shared Legal sign-in is required.",
        ),
        _ => error,
    }
}

/// Account-host enrollment-continuation authority: the central
/// (Account-audience) session plus the Holding binding resolved by
/// the continuation slug. Deliberately separate from
/// `LegalPortalAuthority` above, whose Holding-audience verify
/// cannot run on the account host.
pub struct LegalContinuationAuthority {
    control: DatabasePool,
    policy: Arc<AccountPolicy>,
    registry: Arc<ConfiguredHoldingRegistry>,
    clock: Arc<dyn Clock + Send + Sync>,
}

impl LegalContinuationAuthority {
    pub fn new(
        control: DatabasePool,
        policy: Arc<AccountPolicy>,
        registry: Arc<ConfiguredHoldingRegistry>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Self {
        Self { control, policy, registry, clock }
    }
}

impl ContinuationAuthority for LegalContinuationAuthority {
    fn verify<'a>(
        &'a self,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> PortalFuture<'a, ContinuationVerified> {
        let inbound = parse_inbound_account_request(&self.policy, headers)
            .map_err(continuation_login_error);
        let control = self.control.clone();
        let policy = self.policy.clone();
        let registry = self.registry.clone();
        let clock = self.clock.clone();
        let slug = holding_slug.to_owned();
        Box::pin(async move {
            let inbound = inbound?;
            if !matches!(inbound.audience(), RequestAudience::Account) {
                return Err(not_found());
            }
            let proof = inbound.into_proof();
            PgUnitOfWork::new(control)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |c| {
                    let policy = policy.clone();
                    let registry = registry.clone();
                    let clock = clock.clone();
                    let slug = slug.clone();
                    let proof = proof.clone();
                    Box::pin(async move {
                        let session = verify_session_in_transaction(
                            c,
                            &proof,
                            &RequestAudience::Account,
                            &policy.environment,
                            clock.now().get(),
                            &registry,
                        )
                        .await?
                        .ok_or_else(session_changed)?;
                        if !session.user.email_verified {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "LEGAL_EMAIL_UNVERIFIED",
                                "Verify your account email before opening shared legal documents.",
                            )
                            .into());
                        }
                        let entry = registry
                            .configured()
                            .find(|entry| entry.slug == slug)
                            .ok_or_else(|| PgTransactionError::Business(not_found()))?;
                        let audience = registry
                            .audience_for_holding(&entry.holding_id)
                            .map_err(PgTransactionError::Business)?;
                        let binding = registry.read_current(c, &audience).await?;
                        binding.require_current(c).await?;
                        Ok(ContinuationVerified {
                            actor: PortalActor {
                                user_id: session.user.id.clone(),
                                email: session.user.email.to_lowercase(),
                                session_id: session.id.clone(),
                            },
                            context_key: entry.holding_id.as_str().to_owned(),
                        })
                    })
                })
                .await
                .map_err(business)
        })
    }
}
