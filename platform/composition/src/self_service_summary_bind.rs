//! Records self-service summary Actor/Work bridge (r16w90).
//!
//! `ActorPort::resolve` runs the full Holding authorizer unit
//! (retained `requireWorkContext` parity: current assignment, any
//! permission) and caches the request headers by assignment id;
//! `WorkPort::work` consumes that entry inside its own authorizer
//! unit under the `self.tasks` gate, mirroring
//! `NativeWorkSnapshotBackend` / `NativeWorkSnapshotService`.
use crate::business_http::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        HoldingWorkAuthorizer, HoldingWorkSourcePreparation, WorkAuthorizationRequest,
        WorkPermissionRequirement,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId,
};
use erpx_records_server::public::native_r3_self_service_summary::{
    ActorPort, NativeR3SelfServiceSummaryFuture, PackageMode, SelfServiceActor, WorkFacts,
    WorkPort,
};
use erpx_work_projection_server::public::self_service_work::PgSelfServiceWorkSnapshot;
use sqlx::PgConnection;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "SELF_SERVICE_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SELF_SERVICE_SUMMARY_UNAVAILABLE",
        "The self-service summary is unavailable.",
    )
}
fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct NoopPreparation;
impl HoldingWorkSourcePreparation for NoopPreparation {
    fn prepare<'c>(
        &'c self,
        _: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

/// Retained `requireWorkContext`: any current selected assignment,
/// no exact permission (r16w90: `SelectedAssignment`, not
/// `Exact("self.tasks")` — the authorizer enforces this field).
fn actor_access() -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: WorkPermissionRequirement::SelectedAssignment,
        module: None,
        destination: "records/self-service-summary".into(),
        api: true,
    }
}

/// Work-leg gate identical to the native snapshot route.
fn work_access() -> WorkAuthorizationRequest {
    WorkAuthorizationRequest {
        permission: "self.tasks".into(),
        module: None,
        destination: "work/native-snapshot".into(),
        api: true,
    }
}

/// Retained `peoplePackageEnforcementMode()` resolved once for the
/// PDA mount: records `PackageMode` for the shift read and
/// commercial `PackageEnforcementMode` for the leave read move
/// together (Disabled/Shadow read open in both branches).
pub fn people_package_modes(
) -> Result<(PackageMode, PackageEnforcementMode), &'static str> {
    let invalid = "PRIVATE_API_RECORDS_SELF_SERVICE_SUMMARY_CONFIGURATION_INVALID";
    let mode = match std::env::var("ERPX_PEOPLE_PACKAGE_ENFORCEMENT")
        .unwrap_or_else(|_| "disabled".to_owned())
        .as_str()
    {
        "disabled" => PackageEnforcementMode::Disabled,
        "shadow" => PackageEnforcementMode::Shadow,
        "enforced" => PackageEnforcementMode::Enforced,
        _ => return Err(invalid),
    };
    if mode != PackageEnforcementMode::Disabled
        && std::env::var("ERPX_ENVIRONMENT").unwrap_or_else(|_| "production".to_owned())
            != "local"
    {
        return Err(invalid);
    }
    let records = match mode {
        PackageEnforcementMode::Disabled => PackageMode::Disabled,
        PackageEnforcementMode::Shadow => PackageMode::Shadow,
        PackageEnforcementMode::Enforced => PackageMode::Enforced,
    };
    Ok((records, mode))
}

/// Shared Actor+Work backend: resolve caches request headers by
/// assignment id; the Work read consumes the entry inside its own
/// authorizer transaction.
pub struct SelfServiceSummaryBridge<C: Clock + Send + Sync + 'static> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    holding: HoldingId,
    work: Arc<PgSelfServiceWorkSnapshot>,
    clock: Arc<C>,
    cached: Arc<Mutex<HashMap<String, (String, HeaderMap)>>>,
}

impl<C: Clock + Send + Sync + 'static> SelfServiceSummaryBridge<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        holding: HoldingId,
        work: Arc<PgSelfServiceWorkSnapshot>,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            policy,
            scopes,
            holding,
            work,
            clock,
            cached: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    fn context(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, HoldingWorkspaceRequest), BusinessError> {
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(not_found());
        }
        let (branch_slug, department_slug) = self.scopes.slugs(headers)?;
        Ok((
            inbound.into_proof(),
            HoldingWorkspaceRequest {
                company_id: CompanyId::new(
                    headers
                        .get("x-erpx-context-company")
                        .and_then(|value| value.to_str().ok())
                        .unwrap_or_default(),
                )?,
                branch_slug,
                department_slug,
                expected: None,
                mutation: false,
            },
        ))
    }
}

impl<C: Clock + Send + Sync + 'static> ActorPort for SelfServiceSummaryBridge<C> {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        _holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> NativeR3SelfServiceSummaryFuture<'a, SelfServiceActor> {
        Box::pin(async move {
            let (proof, selection) = self.context(headers)?;
            let holding = self.holding.clone();
            let actor = self
                .authorizer
                .execute_with_sources_deferred(
                    host,
                    proof,
                    move || Ok(selection),
                    actor_access(),
                    NoopPreparation,
                    move |_connection, current| {
                        let holding = holding.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding {
                                return Err(scope().into());
                            }
                            Ok(SelfServiceActor {
                                company_id: current
                                    .selection()
                                    .workspace()
                                    .company_id
                                    .as_str()
                                    .to_owned(),
                                user_id: current.user_id().as_str().to_owned(),
                                assignment_id: current
                                    .selection()
                                    .assignment()
                                    .id
                                    .as_str()
                                    .to_owned(),
                            })
                        })
                    },
                )
                .await
                .map_err(business)?;
            self.cached
                .lock()
                .unwrap()
                .insert(actor.assignment_id.clone(), (host.to_owned(), headers.clone()));
            Ok(actor)
        })
    }
}

impl<C: Clock + Send + Sync + 'static> WorkPort for SelfServiceSummaryBridge<C> {
    fn work<'a>(
        &'a self,
        actor: &'a SelfServiceActor,
    ) -> NativeR3SelfServiceSummaryFuture<'a, WorkFacts> {
        Box::pin(async move {
            let (host, headers) = self
                .cached
                .lock()
                .unwrap()
                .remove(&actor.assignment_id)
                .ok_or_else(scope)?;
            let (proof, selection) = self.context(&headers)?;
            let holding = self.holding.clone();
            let work = self.work.clone();
            let clock = self.clock.clone();
            self.authorizer
                .execute_with_sources_deferred(
                    &host,
                    proof,
                    move || Ok(selection),
                    work_access(),
                    NoopPreparation,
                    move |connection, current| {
                        let holding = holding.clone();
                        let work = work.clone();
                        let clock = clock.clone();
                        Box::pin(async move {
                            if current.holding_id() != &holding {
                                return Err(scope().into());
                            }
                            current.require_permission("self.tasks")?;
                            work.work_facts_on(connection, current, clock.now())
                                .await
                                .map_err(PgTransactionError::<BusinessError>::Business)
                        })
                    },
                )
                .await
                .map_err(business)
        })
    }
}
