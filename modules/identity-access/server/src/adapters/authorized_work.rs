use super::account_holding_bindings::ConfiguredHoldingRegistry;
use crate::{
    adapters::{
        account_sessions::verify_session_in_transaction,
        permission_catalog::permission_catalog,
        postgres_effective_authority::{current_authority_facts, lock_effective_authority_sources},
        work_admission::work_module_catalog,
    },
    application::{
        account_ports::DeviceProof,
        effective_authority::{
            InitialAdmissionFailure, authorize_effective_work, authorize_effective_work_tagged,
            inspect_selected_work, same_selected_work, selected_context_read,
        },
    },
    domain::{
        account_auth::{AccountPolicy, RequestAudience},
        effective_authority::*,
        work_admission::{BusinessRoleModules, WorkModuleCatalog},
        work_context::{ExpectedWorkSelection, HoldingWorkspaceRequest, WorkContextRequest},
    },
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgRequestLease, PgTransactionError, PgUnitOfWork, PgWorkFuture, SessionLock,
    TransactionOptions,
};
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, Clock, CompanyId, FailureKind, HoldingId, RecordId, UserId,
};
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::{future::Future, pin::Pin, sync::Arc};

/// Owned asynchronous work created after selected Identity has been checked.
pub type SelectedIngressFuture<I, E> = Pin<Box<dyn Future<Output = Result<I, E>> + Send + 'static>>;

/// Owned transport callbacks; the denial factory sees only prepared data.
pub struct SelectedTransportCallbacks<Ingress, I, E, Action> {
    pub ingress: Ingress,
    pub read_denied: fn(&I, BusinessError) -> Result<E, BusinessError>,
    pub action: Action,
}

pub struct SelectedTypedRequest<'a, Input, P> {
    pub host: &'a str,
    pub proof: DeviceProof,
    pub input: Input,
    pub access: WorkAuthorizationRequest,
    pub preparation: P,
}

impl<Ingress, I, E, Action> SelectedTransportCallbacks<Ingress, I, E, Action> {
    /// Package callbacks without invoking them; the bounds supply closure expectations.
    pub fn new<T>(
        ingress: Ingress,
        read_denied: fn(&I, BusinessError) -> Result<E, BusinessError>,
        action: Action,
    ) -> Self
    where
        T: Send + 'static,
        I: Send + 'static,
        E: Send + 'static,
        Ingress: for<'s> Fn(&SelectedWorkIngress<'s>) -> SelectedIngressFuture<I, E>
            + Clone
            + Send
            + Sync
            + 'static,
        Action: for<'c> Fn(
                &'c mut PgConnection,
                &'c AuthorizedWorkContext,
                I,
            ) -> PgWorkFuture<'c, Result<T, E>, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        Self {
            ingress,
            read_denied,
            action,
        }
    }
}

pub(crate) trait SelectedAction<I, T, E>: Clone + Send + Sync + 'static {
    fn invoke<'c>(
        &self,
        connection: &'c mut PgConnection,
        current: &'c AuthorizedWorkContext,
        input: I,
    ) -> PgWorkFuture<'c, Result<T, E>, BusinessError>;
}
#[derive(Clone)]
struct LegacySelectedAction<F>(F);
impl<I: Send + 'static, T: Send + 'static, E: Send + 'static, F> SelectedAction<I, T, E>
    for LegacySelectedAction<F>
where
    F: for<'c> Fn(
            &'c mut PgConnection,
            &'c AuthorizedWorkContext,
            I,
        ) -> PgWorkFuture<'c, T, BusinessError>
        + Clone
        + Send
        + Sync
        + 'static,
{
    fn invoke<'c>(
        &self,
        c: &'c mut PgConnection,
        current: &'c AuthorizedWorkContext,
        input: I,
    ) -> PgWorkFuture<'c, Result<T, E>, BusinessError> {
        let future = (self.0)(c, current, input);
        Box::pin(async move { future.await.map(Ok) })
    }
}

struct TypedSelectedAction<F, P> {
    action: F,
    marker: std::marker::PhantomData<fn() -> P>,
}
impl<F: Clone, P> Clone for TypedSelectedAction<F, P> {
    fn clone(&self) -> Self {
        Self {
            action: self.action.clone(),
            marker: std::marker::PhantomData,
        }
    }
}
impl<I: Send + 'static, T: Send + 'static, E: Send + 'static, F, P> SelectedAction<I, T, E>
    for TypedSelectedAction<F, P>
where
    P: TypedHoldingWorkSourcePreparation,
    F: for<'c> Fn(
            &'c mut PgConnection,
            &'c AuthorizedWorkContext,
            I,
            &'c P::Token,
        ) -> PgWorkFuture<'c, Result<T, E>, BusinessError>
        + Clone
        + Send
        + Sync
        + 'static,
{
    fn invoke<'c>(
        &self,
        c: &'c mut PgConnection,
        current: &'c AuthorizedWorkContext,
        input: I,
    ) -> PgWorkFuture<'c, Result<T, E>, BusinessError> {
        let action = self.action.clone();
        Box::pin(async move {
            let token = typed_token::<P::Token>(current)?;
            token.require_current(&mut *c).await?;
            let result = action(&mut *c, current, input, token).await?;
            token.require_current(c).await?;
            Ok(result)
        })
    }
}
#[derive(Clone)]
struct TransportSelectedAction<F>(F);
impl<I: Send + 'static, T: Send + 'static, E: Send + 'static, F> SelectedAction<I, T, E>
    for TransportSelectedAction<F>
where
    F: for<'c> Fn(
            &'c mut PgConnection,
            &'c AuthorizedWorkContext,
            I,
        ) -> PgWorkFuture<'c, Result<T, E>, BusinessError>
        + Clone
        + Send
        + Sync
        + 'static,
{
    fn invoke<'c>(
        &self,
        c: &'c mut PgConnection,
        current: &'c AuthorizedWorkContext,
        input: I,
    ) -> PgWorkFuture<'c, Result<T, E>, BusinessError> {
        (self.0)(c, current, input)
    }
}

/// Borrowed selected-identity observation, with no permission-bearing actor.
pub struct SelectedWorkIngress<'a> {
    holding_id: &'a HoldingId,
    company_id: &'a erpx_platform_shared_server::public::CompanyId,
    request: &'a WorkContextRequest,
    facts: &'a EffectiveAuthorityFacts,
    now: i64,
    deadline: i64,
}
impl SelectedWorkIngress<'_> {
    pub fn holding_id(&self) -> &HoldingId {
        self.holding_id
    }
    pub fn company_id(&self) -> &erpx_platform_shared_server::public::CompanyId {
        self.company_id
    }
    /// Obtain presentation metadata only; the coordinator rechecks this source
    /// and the retained System binding before any typed denial is returned.
    pub fn read_context(&self) -> Result<SelectedContextRead, BusinessError> {
        selected_context_read(
            self.request,
            self.facts,
            work_module_catalog()?,
            self.now,
            self.deadline,
        )
    }
}

/// Owner-provided utility source fences run before the first Holding snapshot.
/// Implementations acquire locks only; they do not query facts or grant access.
pub trait HoldingWorkSourcePreparation: Clone + Send + Sync + 'static {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError>;
    #[doc(hidden)]
    fn prepare_token<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, Option<PreparedHoldingToken>, BusinessError> {
        Box::pin(async move {
            self.prepare(connection).await?;
            Ok(None)
        })
    }
}

/// A trusted owner token, created anew inside each Holding attempt. Its
/// implementation checks the actual transaction and retained source locks.
/// Callers must not release and reacquire those locks after preparation: held
/// lock checks cannot observe that history.
pub trait HoldingPreparedSource: Send + Sync + 'static {
    fn require_current<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError>;
}
/// Acquires all owner utility locks before its first data snapshot and returns
/// the owner token only after all participating locks have been acquired.
pub trait TypedHoldingWorkSourcePreparation: Clone + Send + Sync + 'static {
    type Token: HoldingPreparedSource;
    fn prepare_typed<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, Self::Token, BusinessError>;
}
trait ErasedHoldingToken: Send + Sync {
    fn as_any(&self) -> &dyn std::any::Any;
    fn require_current<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError>;
}
struct HoldingTokenValue<T>(T);
impl<T: HoldingPreparedSource> ErasedHoldingToken for HoldingTokenValue<T> {
    fn as_any(&self) -> &dyn std::any::Any {
        &self.0
    }
    fn require_current<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        self.0.require_current(connection)
    }
}
#[derive(Clone)]
struct TypedPreparation<P>(P);
impl<P: TypedHoldingWorkSourcePreparation> HoldingWorkSourcePreparation for TypedPreparation<P> {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            self.0.prepare_typed(c).await?;
            Ok(())
        })
    }
    fn prepare_token<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, Option<PreparedHoldingToken>, BusinessError> {
        Box::pin(async move {
            Ok(Some(PreparedHoldingToken(Box::new(
                Box::new(HoldingTokenValue(self.0.prepare_typed(c).await?))
                    as Box<dyn ErasedHoldingToken>,
            ))))
        })
    }
}
fn erased_token(token: &PreparedHoldingToken) -> Result<&dyn ErasedHoldingToken, BusinessError> {
    token
        .0
        .downcast_ref::<Box<dyn ErasedHoldingToken>>()
        .map(|value| value.as_ref())
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Conflict,
                "WORK_PREPARED_SOURCE_REQUIRED",
                "The prepared source is unavailable in this attempt.",
            )
        })
}
fn typed_token<T: HoldingPreparedSource>(
    current: &AuthorizedWorkContext,
) -> Result<&T, BusinessError> {
    current
        .prepared_holding_token
        .as_ref()
        .and_then(|v| {
            v.0.downcast_ref::<Box<dyn ErasedHoldingToken>>()
                .and_then(|value| value.as_any().downcast_ref::<T>())
        })
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Conflict,
                "WORK_PREPARED_SOURCE_REQUIRED",
                "The prepared source is unavailable in this attempt.",
            )
        })
}
fn typed_action_future<'c, T, P, F>(
    c: &'c mut PgConnection,
    current: &'c AuthorizedWorkContext,
    action: F,
) -> PgWorkFuture<'c, T, BusinessError>
where
    T: Send + 'static,
    P: TypedHoldingWorkSourcePreparation,
    F: for<'a> Fn(
            &'a mut PgConnection,
            &'a AuthorizedWorkContext,
            &'a P::Token,
        ) -> PgWorkFuture<'a, T, BusinessError>
        + Clone
        + Send
        + Sync
        + 'static,
{
    Box::pin(async move {
        let token = typed_token::<P::Token>(current)?;
        token.require_current(&mut *c).await?;
        let result = action(&mut *c, current, token).await?;
        token.require_current(c).await?;
        Ok(result)
    })
}
#[derive(Clone)]
pub(crate) struct IamSourcesOnly;
impl HoldingWorkSourcePreparation for IamSourcesOnly {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

/// Additional Identity-internal source constraints. They can only narrow the
/// normal IAM context; no copied selector or source object can mint authority.
pub(crate) trait WorkControlSources: Send + Sync {
    fn prepare_control<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError>;
    fn retain_control<'c>(
        &'c self,
        c: &'c mut PgConnection,
        session: &'c crate::domain::account_auth::AccountSession,
        input: &'c HoldingWorkspaceRequest,
        now: i64,
    ) -> PgWorkFuture<'c, Arc<dyn RetainedWorkControlSources>, BusinessError>;
}
pub(crate) trait RetainedWorkControlSources: Send + Sync {
    fn prepare_holding<'c>(
        &'c self,
        c: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError>;
    fn retain_holding<'c>(
        &'c self,
        c: &'c mut PgConnection,
        request: &'c WorkContextRequest,
        now: i64,
    ) -> PgWorkFuture<'c, Box<dyn RetainedWorkHoldingSources>, BusinessError>;
    fn require_current<'c>(
        &'c self,
        c: &'c mut PgConnection,
        now: i64,
    ) -> PgWorkFuture<'c, (), BusinessError>;
}
pub(crate) trait RetainedWorkHoldingSources: Send + Sync {
    #[cfg(feature = "directory-ldaps")]
    fn directory_administration(
        &self,
    ) -> Option<crate::domain::directory_source_review::DirectoryAdministrationProof> {
        None
    }
    fn deadline(&self) -> i64;
    fn require_current<'c>(
        &'c self,
        c: &'c mut PgConnection,
        now: i64,
    ) -> PgWorkFuture<'c, (), BusinessError>;
}

struct WorkSourceBundle<Preparation> {
    holding: Preparation,
    control: Option<Arc<dyn WorkControlSources>>,
}
#[cfg(feature = "directory-ldaps")]
pub(crate) struct IdentityWorkSourcePreparation<Preparation> {
    pub holding: Preparation,
    pub control: Arc<dyn WorkControlSources>,
}
#[derive(Clone, Debug)]
pub struct SeededWorkActor {
    pub user_id: UserId,
    pub assignment_id: AssignmentId,
    pub company_id: CompanyId,
    pub branch_slug: Option<String>,
    pub department_slug: Option<String>,
}

fn seed_requested_module(facts: &mut EffectiveAuthorityFacts, access: &WorkAuthorizationRequest) {
    if let Some(module) = &access.module
        && !facts.selection.assignment.modules.contains(module)
    {
        facts.selection.assignment.modules.push(module.clone());
    }
}

fn seeded_module_catalog(
    base: &WorkModuleCatalog,
    facts: &EffectiveAuthorityFacts,
    access: &WorkAuthorizationRequest,
) -> WorkModuleCatalog {
    let Some(module) = &access.module else {
        return base.clone();
    };
    let mut definitions: Vec<BusinessRoleModules> = base.definitions().to_vec();
    for definition in &mut definitions {
        if definition.id == facts.iam.role.id && !definition.modules.contains(module) {
            definition.modules.push(module.clone());
        }
    }
    WorkModuleCatalog::new(definitions).unwrap_or_else(|_| base.clone())
}

/// Owns transaction freshness, retries only the Holding operation, and retains
/// Control parent/device proof through its commit. This is not an HTTP router.
pub struct HoldingWorkAuthorizer {
    control: PgRequestLease,
    holding: PgUnitOfWork,
    holding_id: HoldingId,
    policy: AccountPolicy,
    holdings: Arc<ConfiguredHoldingRegistry>,
    clock: Arc<dyn Clock + Send + Sync>,
    #[cfg(feature = "directory-ldaps")]
    directory_refresh: Option<Arc<crate::adapters::directory_work::DirectoryRequestRefresh>>,
}
impl HoldingWorkAuthorizer {
    /// Typed preparation is attempt-local. The token must be owner-created and
    /// retained under trusted caller discipline: no releasing/reacquiring its
    /// utility locks after preparation. It does not itself grant authority.
    pub async fn execute_with_typed_sources_deferred<T, F, Input, P>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        access: WorkAuthorizationRequest,
        preparation: P,
        action: F,
    ) -> Result<T, PgTransactionError<BusinessError>>
    where
        T: Send + 'static,
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        P: TypedHoldingWorkSourcePreparation,
        F: for<'c> Fn(
                &'c mut PgConnection,
                &'c AuthorizedWorkContext,
                &'c P::Token,
            ) -> PgWorkFuture<'c, T, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        self.execute_with_sources_deferred(
            host,
            proof,
            input,
            access,
            TypedPreparation(preparation),
            move |c, current| typed_action_future::<T, P, F>(c, current, action.clone()),
        )
        .await
    }

    /// Selected transport ingress with the same attempt-local owner token.
    pub async fn execute_with_selected_typed_transport_ingress_deferred<
        T,
        I,
        E,
        F,
        Ingress,
        Input,
        P,
    >(
        &self,
        request: SelectedTypedRequest<'_, Input, P>,
        ingress: Ingress,
        read_denied: fn(&I, BusinessError) -> Result<E, BusinessError>,
        action: F,
    ) -> Result<Result<T, E>, PgTransactionError<BusinessError>>
    where
        T: Send + 'static,
        I: Send + 'static,
        E: Send + 'static,
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        P: TypedHoldingWorkSourcePreparation,
        Ingress: for<'c> Fn(&SelectedWorkIngress<'c>) -> SelectedIngressFuture<I, E>
            + Clone
            + Send
            + Sync
            + 'static,
        F: for<'c> Fn(
                &'c mut PgConnection,
                &'c AuthorizedWorkContext,
                I,
                &'c P::Token,
            ) -> PgWorkFuture<'c, Result<T, E>, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        let SelectedTypedRequest {
            host,
            proof,
            input,
            access,
            preparation,
        } = request;
        self.execute_selected_transport_core(
            host,
            proof,
            input,
            (access, TypedPreparation(preparation)),
            SelectedTransportCallbacks {
                ingress,
                read_denied,
                action: TypedSelectedAction::<F, P> {
                    action,
                    marker: std::marker::PhantomData,
                },
            },
        )
        .await
    }
    pub fn new(
        control: DatabasePool,
        holding: DatabasePool,
        holding_id: HoldingId,
        policy: AccountPolicy,
        clock: Arc<dyn Clock + Send + Sync>,
        holdings: Arc<ConfiguredHoldingRegistry>,
    ) -> Result<Self, BusinessError> {
        policy.validate()?;
        Ok(Self {
            control: PgRequestLease::new(control),
            holding: PgUnitOfWork::new(holding),
            holding_id,
            policy,
            holdings,
            clock,
            #[cfg(feature = "directory-ldaps")]
            directory_refresh: None,
        })
    }
    #[cfg(feature = "directory-ldaps")]
    pub(crate) fn with_directory_refresh(
        mut self,
        refresh: Arc<crate::adapters::directory_work::DirectoryRequestRefresh>,
    ) -> Self {
        self.directory_refresh = Some(refresh);
        self
    }
    /// The callback may run four times. It must write effects/outbox/receipts on
    /// this borrowed connection, and must not make external effects or commit it.
    /// Its context is borrowed, cannot escape in T, and is checked again after
    /// the callback before the only Holding commit.
    pub async fn execute<T: Send + 'static, F>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: HoldingWorkspaceRequest,
        access: WorkAuthorizationRequest,
        action: F,
    ) -> Result<T, PgTransactionError<BusinessError>>
    where
        F: for<'c> Fn(
                &'c mut PgConnection,
                &'c AuthorizedWorkContext,
            ) -> PgWorkFuture<'c, T, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        self.execute_with_sources(host, proof, input, access, IamSourcesOnly, action)
            .await
    }
    /// Participating owners must use this form to fence denial/phantom sources
    /// before IAM facts establish the transaction snapshot.
    pub async fn execute_with_sources<
        T: Send + 'static,
        F,
        Preparation: HoldingWorkSourcePreparation,
    >(
        &self,
        host: &str,
        proof: DeviceProof,
        input: HoldingWorkspaceRequest,
        access: WorkAuthorizationRequest,
        preparation: Preparation,
        action: F,
    ) -> Result<T, PgTransactionError<BusinessError>>
    where
        F: for<'c> Fn(
                &'c mut PgConnection,
                &'c AuthorizedWorkContext,
            ) -> PgWorkFuture<'c, T, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        self.execute_with_sources_deferred(
            host,
            proof,
            move || Ok(input),
            access,
            preparation,
            action,
        )
        .await
    }
    /// Resolve only transport selectors after the actual Account/Holding session
    /// is verified on the retained Control lease. No input can mint an Actor;
    /// all current IAM/owner policy checks and final retention remain canonical.
    pub async fn execute_with_sources_deferred<
        T: Send + 'static,
        F,
        Input,
        Preparation: HoldingWorkSourcePreparation,
    >(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        access: WorkAuthorizationRequest,
        preparation: Preparation,
        action: F,
    ) -> Result<T, PgTransactionError<BusinessError>>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        F: for<'c> Fn(
                &'c mut PgConnection,
                &'c AuthorizedWorkContext,
            ) -> PgWorkFuture<'c, T, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        #[cfg(feature = "directory-ldaps")]
        if let Some(refresh) = &self.directory_refresh {
            return refresh
                .execute(
                    self,
                    crate::adapters::directory_work::DirectoryWorkInvocation {
                        host: host.to_owned(),
                        proof,
                        input,
                        access,
                        preparation,
                        action,
                    },
                )
                .await;
        }
        self.execute_internal(
            host,
            proof,
            input,
            access,
            WorkSourceBundle {
                holding: preparation,
                control: None,
            },
            action,
        )
        .await
    }
    #[cfg(feature = "directory-ldaps")]
    pub(crate) async fn execute_prepared_without_refresh<
        T: Send + 'static,
        F,
        Preparation: HoldingWorkSourcePreparation,
    >(
        &self,
        host: &str,
        proof: DeviceProof,
        input: HoldingWorkspaceRequest,
        access: WorkAuthorizationRequest,
        preparation: Preparation,
        action: F,
    ) -> Result<T, PgTransactionError<BusinessError>>
    where
        F: for<'c> Fn(
                &'c mut PgConnection,
                &'c AuthorizedWorkContext,
            ) -> PgWorkFuture<'c, T, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        self.execute_internal(
            host,
            proof,
            move || Ok(input),
            access,
            WorkSourceBundle {
                holding: preparation,
                control: None,
            },
            action,
        )
        .await
    }
    #[cfg(feature = "directory-ldaps")]
    pub(crate) async fn execute_with_control_sources<
        T: Send + 'static,
        F,
        Preparation: HoldingWorkSourcePreparation,
    >(
        &self,
        host: &str,
        proof: DeviceProof,
        input: HoldingWorkspaceRequest,
        access: WorkAuthorizationRequest,
        sources: IdentityWorkSourcePreparation<Preparation>,
        action: F,
    ) -> Result<T, PgTransactionError<BusinessError>>
    where
        F: for<'c> Fn(
                &'c mut PgConnection,
                &'c AuthorizedWorkContext,
            ) -> PgWorkFuture<'c, T, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        self.execute_with_control_sources_deferred(
            host,
            proof,
            move || Ok(input),
            access,
            sources,
            action,
        )
        .await
    }
    #[cfg(feature = "directory-ldaps")]
    pub(crate) async fn execute_with_control_sources_deferred<
        T: Send + 'static,
        F,
        Input,
        Preparation: HoldingWorkSourcePreparation,
    >(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        access: WorkAuthorizationRequest,
        sources: IdentityWorkSourcePreparation<Preparation>,
        action: F,
    ) -> Result<T, PgTransactionError<BusinessError>>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        F: for<'c> Fn(
                &'c mut PgConnection,
                &'c AuthorizedWorkContext,
            ) -> PgWorkFuture<'c, T, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        self.execute_internal(
            host,
            proof,
            input,
            access,
            WorkSourceBundle {
                holding: sources.holding,
                control: Some(sources.control),
            },
            action,
        )
        .await
    }
    async fn execute_internal<
        T: Send + 'static,
        F,
        Input,
        Preparation: HoldingWorkSourcePreparation,
    >(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        access: WorkAuthorizationRequest,
        sources: WorkSourceBundle<Preparation>,
        action: F,
    ) -> Result<T, PgTransactionError<BusinessError>>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        F: for<'c> Fn(
                &'c mut PgConnection,
                &'c AuthorizedWorkContext,
            ) -> PgWorkFuture<'c, T, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        let WorkSourceBundle {
            holding: preparation,
            control: control_sources,
        } = sources;
        let Some(RequestAudience::Holding { audience }) = self.policy.audience(host) else {
            return Err(missing().into());
        };
        if audience
            != format!(
                "holding:{}:{}:{host}",
                self.policy.environment,
                self.holding_id.as_str()
            )
        {
            return Err(missing().into());
        }
        let audience = RequestAudience::Holding { audience };
        let environment = self.policy.environment.clone();
        let holding = self.holding.clone();
        let holding_id = self.holding_id.clone();
        let clock = self.clock.clone();
        let holdings = self.holdings.clone();
        self.control
            .run(move |connection| {
                Box::pin(async move {
                    if let Some(source) = &control_sources {
                        crate::adapters::account_sessions::lock_session_reads(connection).await?;
                        source.prepare_control(connection).await?;
                    }
                    let session = verify_session_in_transaction(
                        connection,
                        &proof,
                        &audience,
                        &environment,
                        clock.now().get(),
                        &holdings,
                    )
                    .await?
                    .ok_or_else(|| {
                        BusinessError::new(
                            FailureKind::Unauthenticated,
                            "UNAUTHENTICATED",
                            "Sign in to continue.",
                        )
                    })?;
                    let binding = holdings.read_current(connection, &audience).await?;
                    let input = input()?;
                    let retained_control = match &control_sources {
                        Some(source) => Some(
                            source
                                .retain_control(connection, &session, &input, clock.now().get())
                                .await?,
                        ),
                        None => None,
                    };
                    let request = WorkContextRequest {
                        holding_id: holding_id.clone(),
                        company_id: input.company_id,
                        branch_slug: input.branch_slug,
                        department_slug: input.department_slug,
                        session_id: RecordId::new(session.id)?,
                        user_id: UserId::new(session.user.id)?,
                        session_expires_at: session.expires_at,
                        expected: input.expected,
                        mutation: input.mutation,
                    };
                    let key = hex::encode(Sha256::digest(
                        format!(
                            "{}:{}{}:{}",
                            request.session_id.as_str().len(),
                            request.session_id.as_str(),
                            request.company_id.as_str().len(),
                            request.company_id.as_str()
                        )
                        .as_bytes(),
                    ));
                    let holding_sources = retained_control.clone();
                    let final_clock = clock.clone();
                    let result = holding
                        .run(
                            TransactionOptions {
                                session_lock: Some(SessionLock {
                                    namespace: "work-context".into(),
                                    key,
                                }),
                                prefer_indexed_reads: false,
                            },
                            move |connection| {
                                let request = request.clone();
                                let access = access.clone();
                                let clock = clock.clone();
                                let action = action.clone();
                                let preparation = preparation.clone();
                                let retained_control = holding_sources.clone();
                                Box::pin(async move {
                                    // Nothing may query this Holding transaction before all source locks.
                                    lock_effective_authority_sources(&mut *connection).await?;
                                    if let Some(source) = &retained_control {
                                        source.prepare_holding(connection).await?;
                                    }
                                    let prepared_holding_token =
                                        preparation.prepare_token(&mut *connection).await?;
                                    let retained_holding = match &retained_control {
                                        Some(source) => Some(
                                            source
                                                .retain_holding(
                                                    connection,
                                                    &request,
                                                    clock.now().get(),
                                                )
                                                .await?,
                                        ),
                                        None => None,
                                    };
                                    let facts = current_authority_facts(
                                        &mut *connection,
                                        &request,
                                        clock.now().get(),
                                    )
                                    .await?;
                                    let catalog = permission_catalog()?;
                                    let modules = work_module_catalog()?;
                                    let mut context = authorize_effective_work(
                                        &request,
                                        &access,
                                        facts,
                                        catalog,
                                        modules,
                                        clock.now().get(),
                                    )?;
                                    if let Some(source) = &retained_holding {
                                        #[cfg(feature = "directory-ldaps")]
                                        {
                                            context.directory_administration =
                                                source.directory_administration();
                                        }
                                        context.expires_at =
                                            context.expires_at.min(source.deadline());
                                        context.require_current_time(clock.now().get())?;
                                    }
                                    context.selected_unit = Some(
                                        super::selected_command_authority::selected_unit(
                                            connection,
                                        )
                                        .await?,
                                    );
                                    context.selected_request = Some(request.clone());
                                    context.prepared_holding_token = prepared_holding_token;
                                    let result = action(&mut *connection, &context).await?;
                                    if context.prepared_holding_token.is_some() {
                                        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                                            .execute(&mut *connection)
                                            .await?;
                                    }
                                    if let Some(source) = &retained_holding {
                                        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                                            .execute(&mut *connection)
                                            .await?;
                                        source
                                            .require_current(connection, clock.now().get())
                                            .await?;
                                    }
                                    context.require_current_time(clock.now().get())?;
                                    let facts = current_authority_facts(
                                        &mut *connection,
                                        &request,
                                        clock.now().get(),
                                    )
                                    .await?;
                                    let mut final_context = authorize_effective_work(
                                        &request,
                                        &access,
                                        facts,
                                        catalog,
                                        modules,
                                        clock.now().get(),
                                    )?;
                                    if let Some(source) = &retained_holding {
                                        final_context.expires_at =
                                            final_context.expires_at.min(source.deadline());
                                        final_context.require_current_time(clock.now().get())?;
                                    }
                                    if !same_authority(&context, &final_context) {
                                        return Err(authority_error(
                                            "WORK_AUTHORITY_CHANGED",
                                            "Your current work authority changed.",
                                        )
                                        .into());
                                    }
                                    if let Some(token) = &context.prepared_holding_token {
                                        erased_token(token)?
                                            .require_current(&mut *connection)
                                            .await?;
                                    }
                                    Ok(result)
                                })
                            },
                        )
                        .await?;
                    binding.require_current(connection).await?;
                    if let Some(source) = retained_control {
                        source
                            .require_current(connection, final_clock.now().get())
                            .await?;
                    }
                    Ok(result)
                })
            })
            .await
    }
    pub async fn execute_with_seeded_actor<T: Send + 'static, F, Preparation>(
        &self,
        host: &str,
        seeded: SeededWorkActor,
        access: WorkAuthorizationRequest,
        preparation: Preparation,
        action: F,
    ) -> Result<T, PgTransactionError<BusinessError>>
    where
        Preparation: HoldingWorkSourcePreparation,
        F: for<'c> Fn(
                &'c mut PgConnection,
                &'c AuthorizedWorkContext,
            ) -> PgWorkFuture<'c, T, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        let Some(RequestAudience::Holding { audience }) = self.policy.audience(host) else {
            return Err(missing().into());
        };
        if audience
            != format!(
                "holding:{}:{}:{host}",
                self.policy.environment,
                self.holding_id.as_str()
            )
        {
            return Err(missing().into());
        }
        let holding = self.holding.clone();
        let holding_id = self.holding_id.clone();
        let clock = self.clock.clone();
        let session_id = RecordId::new(format!("seeded-{}", self.holding_id.as_str()))?;
        let lock_key = hex::encode(Sha256::digest(
            format!(
                "{}:{}{}:{}",
                session_id.as_str(),
                seeded.company_id.as_str(),
                seeded.user_id.as_str(),
                "{seeded-lock}"
            )
            .as_bytes(),
        ));
        holding
            .run(
                TransactionOptions {
                    session_lock: Some(SessionLock {
                        namespace: "work-context".into(),
                        key: lock_key,
                    }),
                    prefer_indexed_reads: false,
                },
                move |connection| {
                    let seeded = seeded.clone();
                    let access = access.clone();
                    let preparation = preparation.clone();
                    let action = action.clone();
                    let holding_id = holding_id.clone();
                    let clock = clock.clone();
                    let session_id = session_id.clone();
                    Box::pin(async move {
                        lock_effective_authority_sources(&mut *connection).await?;
                        let prepared_token = preparation.prepare_token(&mut *connection).await?;
                        let now = clock.now().get();
                        let expires_at = now.checked_add(3_600_000).ok_or_else(|| {
                            BusinessError::new(
                                FailureKind::Conflict,
                                "WORK_CONTEXT_CHANGED",
                                "Your work role changed. Reload and review before submitting.",
                            )
                        })?;
                        let assignment_version: i64 = sqlx::query_scalar(
                            "SELECT version FROM assignments WHERE id=$1 AND user_id=$2 AND company_id=$3",
                        )
                        .bind(seeded.assignment_id.as_str())
                        .bind(seeded.user_id.as_str())
                        .bind(seeded.company_id.as_str())
                        .fetch_optional(&mut *connection)
                        .await?
                        .ok_or_else(|| {
                            BusinessError::new(
                                FailureKind::Forbidden,
                                "WORK_ROLE_UNAVAILABLE",
                                "Your selected role is no longer valid. Select another role or contact your administrator.",
                            )
                        })?;
                        let revision: i64 = sqlx::query_scalar(
                            "INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES($1,$2,$3,$4,$5,1,$6,$7) ON CONFLICT(session_id,company_id) DO UPDATE SET user_id=EXCLUDED.user_id,assignment_id=EXCLUDED.assignment_id,assignment_version=EXCLUDED.assignment_version,revision=active_work_contexts.revision+1,expires_at=EXCLUDED.expires_at,updated_at=EXCLUDED.updated_at RETURNING revision",
                        )
                        .bind(session_id.as_str())
                        .bind(seeded.user_id.as_str())
                        .bind(seeded.company_id.as_str())
                        .bind(seeded.assignment_id.as_str())
                        .bind(assignment_version)
                        .bind(expires_at)
                        .bind(now)
                        .fetch_one(&mut *connection)
                        .await?;
                        let request = WorkContextRequest {
                            holding_id: holding_id.clone(),
                            company_id: seeded.company_id.clone(),
                            branch_slug: seeded.branch_slug.clone(),
                            department_slug: seeded.department_slug.clone(),
                            session_id: session_id.clone(),
                            user_id: seeded.user_id.clone(),
                            session_expires_at: expires_at,
                            expected: Some(ExpectedWorkSelection {
                                revision,
                                assignment_id: seeded.assignment_id.clone(),
                                assignment_version,
                            }),
                            mutation: true,
                        };
                        let catalog = permission_catalog()?;
                        let base_modules = work_module_catalog()?;
                        let mut facts = current_authority_facts(
                            &mut *connection,
                            &request,
                            clock.now().get(),
                        )
                        .await?;
                        let modules = seeded_module_catalog(base_modules, &facts, &access);
                        seed_requested_module(&mut facts, &access);
                        let mut context = authorize_effective_work(
                            &request,
                            &access,
                            facts,
                            catalog,
                            &modules,
                            clock.now().get(),
                        )?;
                        context.prepared_holding_token = prepared_token;
                        context.selected_unit = Some(
                            super::selected_command_authority::selected_unit(&mut *connection)
                                .await?,
                        );
                        context.selected_request = Some(request.clone());
                        let result = action(&mut *connection, &context).await?;
                        if context.prepared_holding_token.is_some() {
                            sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                                .execute(&mut *connection)
                                .await?;
                        }
                        context.require_current_time(clock.now().get())?;
                        let mut facts = current_authority_facts(
                            &mut *connection,
                            &request,
                            clock.now().get(),
                        )
                        .await?;
                        seed_requested_module(&mut facts, &access);
                        let final_context = authorize_effective_work(
                            &request,
                            &access,
                            facts,
                            catalog,
                            &modules,
                            clock.now().get(),
                        )?;
                        if !same_authority(&context, &final_context) {
                            return Err(
                                crate::domain::work_context::context_error("WORK_CONTEXT_CHANGED")
                                    .into(),
                            );
                        }
                        if let Some(token) = &context.prepared_holding_token {
                            erased_token(token)?
                                .require_current(&mut *connection)
                                .await?;
                        }
                        Ok(result)
                    })
                },
            )
            .await
    }
    /// Run deterministic schema ingress only after current selected Identity, and
    /// grant the normal Work context only after schema succeeds.
    pub async fn execute_with_selected_ingress_deferred<T, I, E, F, Ingress, Input, Preparation>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        access_and_preparation: (WorkAuthorizationRequest, Preparation),
        ingress: Ingress,
        action: F,
    ) -> Result<Result<T, E>, PgTransactionError<BusinessError>>
    where
        T: Send + 'static,
        I: Send + 'static,
        E: Send + 'static,
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        Preparation: HoldingWorkSourcePreparation,
        Ingress:
            for<'c> Fn(&SelectedWorkIngress<'c>) -> Result<I, E> + Clone + Send + Sync + 'static,
        F: for<'c> Fn(
                &'c mut PgConnection,
                &'c AuthorizedWorkContext,
                I,
            ) -> PgWorkFuture<'c, T, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        let owned_ingress =
            move |selected: &SelectedWorkIngress<'_>| -> SelectedIngressFuture<I, E> {
                let result = ingress(selected);
                Box::pin(async move { result })
            };
        self.execute_selected_transport_core(
            host,
            proof,
            input,
            access_and_preparation,
            SelectedTransportCallbacks {
                ingress: owned_ingress,
                read_denied: |_, error| Err(error),
                action: LegacySelectedAction(action),
            },
        )
        .await
    }
    /// Await owned request transport only after current selected Identity. The
    /// returned future cannot retain the borrowed witness or a connection.
    pub async fn execute_with_selected_transport_ingress_deferred<
        T,
        I,
        E,
        F,
        Ingress,
        Input,
        Preparation,
    >(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        access_and_preparation: (WorkAuthorizationRequest, Preparation),
        callbacks: SelectedTransportCallbacks<Ingress, I, E, F>,
    ) -> Result<Result<T, E>, PgTransactionError<BusinessError>>
    where
        T: Send + 'static,
        I: Send + 'static,
        E: Send + 'static,
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        Preparation: HoldingWorkSourcePreparation,
        Ingress: for<'c> Fn(&SelectedWorkIngress<'c>) -> SelectedIngressFuture<I, E>
            + Clone
            + Send
            + Sync
            + 'static,
        F: for<'c> Fn(
                &'c mut PgConnection,
                &'c AuthorizedWorkContext,
                I,
            ) -> PgWorkFuture<'c, Result<T, E>, BusinessError>
            + Clone
            + Send
            + Sync
            + 'static,
    {
        let SelectedTransportCallbacks {
            ingress,
            read_denied,
            action,
        } = callbacks;
        self.execute_selected_transport_core(
            host,
            proof,
            input,
            access_and_preparation,
            SelectedTransportCallbacks {
                ingress,
                read_denied,
                action: TransportSelectedAction(action),
            },
        )
        .await
    }
    async fn execute_selected_transport_core<T, I, E, A, Ingress, Input, Preparation>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        access_and_preparation: (WorkAuthorizationRequest, Preparation),
        callbacks: SelectedTransportCallbacks<Ingress, I, E, A>,
    ) -> Result<Result<T, E>, PgTransactionError<BusinessError>>
    where
        T: Send + 'static,
        I: Send + 'static,
        E: Send + 'static,
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        Preparation: HoldingWorkSourcePreparation,
        Ingress: for<'c> Fn(&SelectedWorkIngress<'c>) -> SelectedIngressFuture<I, E>
            + Clone
            + Send
            + Sync
            + 'static,
        A: SelectedAction<I, T, E>,
    {
        let (access, preparation) = access_and_preparation;
        #[cfg(feature = "directory-ldaps")]
        if let Some(refresh) = &self.directory_refresh {
            return refresh
                .execute_selected(self, host, proof, input, (access, preparation), callbacks)
                .await;
        }
        self.execute_selected_internal(
            host,
            proof,
            input,
            (
                access,
                WorkSourceBundle {
                    holding: preparation,
                    control: None,
                },
            ),
            callbacks,
        )
        .await
    }
    #[cfg(feature = "directory-ldaps")]
    pub(crate) async fn execute_selected_prepared<T, I, E, F, Ingress, Preparation>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: HoldingWorkspaceRequest,
        policy_sources: (
            WorkAuthorizationRequest,
            Preparation,
            Option<Arc<dyn WorkControlSources>>,
        ),
        callbacks: SelectedTransportCallbacks<Ingress, I, E, F>,
    ) -> Result<Result<T, E>, PgTransactionError<BusinessError>>
    where
        T: Send + 'static,
        I: Send + 'static,
        E: Send + 'static,
        Preparation: HoldingWorkSourcePreparation,
        Ingress: for<'c> Fn(&SelectedWorkIngress<'c>) -> SelectedIngressFuture<I, E>
            + Clone
            + Send
            + Sync
            + 'static,
        F: SelectedAction<I, T, E>,
    {
        let (access, preparation, control) = policy_sources;
        self.execute_selected_internal(
            host,
            proof,
            move || Ok(input),
            (
                access,
                WorkSourceBundle {
                    holding: preparation,
                    control,
                },
            ),
            callbacks,
        )
        .await
    }
    async fn execute_selected_internal<
        T: Send + 'static,
        I: Send + 'static,
        E: Send + 'static,
        F,
        Ingress,
        Input,
        Preparation: HoldingWorkSourcePreparation,
    >(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        policy_sources: (WorkAuthorizationRequest, WorkSourceBundle<Preparation>),
        callbacks: SelectedTransportCallbacks<Ingress, I, E, F>,
    ) -> Result<Result<T, E>, PgTransactionError<BusinessError>>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
        Ingress: for<'c> Fn(&SelectedWorkIngress<'c>) -> SelectedIngressFuture<I, E>
            + Clone
            + Send
            + Sync
            + 'static,
        F: SelectedAction<I, T, E>,
    {
        let SelectedTransportCallbacks {
            ingress,
            read_denied,
            action,
        } = callbacks;
        let (access, sources) = policy_sources;
        let WorkSourceBundle {
            holding: preparation,
            control: control_sources,
        } = sources;
        let Some(RequestAudience::Holding { audience }) = self.policy.audience(host) else {
            return Err(missing().into());
        };
        if audience
            != format!(
                "holding:{}:{}:{host}",
                self.policy.environment,
                self.holding_id.as_str()
            )
        {
            return Err(missing().into());
        }
        let audience = RequestAudience::Holding { audience };
        let environment = self.policy.environment.clone();
        let holding = self.holding.clone();
        let holding_id = self.holding_id.clone();
        let clock = self.clock.clone();
        let holdings = self.holdings.clone();
        self.control
            .run(move |connection| {
                Box::pin(async move {
                    if let Some(source) = &control_sources {
                        crate::adapters::account_sessions::lock_session_reads(connection).await?;
                        source.prepare_control(connection).await?;
                    }
                    let session = verify_session_in_transaction(
                        connection,
                        &proof,
                        &audience,
                        &environment,
                        clock.now().get(),
                        &holdings,
                    )
                    .await?
                    .ok_or_else(|| {
                        BusinessError::new(
                            FailureKind::Unauthenticated,
                            "UNAUTHENTICATED",
                            "Sign in to continue.",
                        )
                    })?;
                    let binding = holdings.read_current(connection, &audience).await?;
                    let input = input()?;
                    let retained_control = match &control_sources {
                        Some(source) => Some(
                            source
                                .retain_control(connection, &session, &input, clock.now().get())
                                .await?,
                        ),
                        None => None,
                    };
                    let request = WorkContextRequest {
                        holding_id: holding_id.clone(),
                        company_id: input.company_id,
                        branch_slug: input.branch_slug,
                        department_slug: input.department_slug,
                        session_id: RecordId::new(session.id)?,
                        user_id: UserId::new(session.user.id)?,
                        session_expires_at: session.expires_at,
                        expected: input.expected,
                        mutation: input.mutation,
                    };
                    let key = hex::encode(Sha256::digest(
                        format!(
                            "{}:{}{}:{}",
                            request.session_id.as_str().len(),
                            request.session_id.as_str(),
                            request.company_id.as_str().len(),
                            request.company_id.as_str()
                        )
                        .as_bytes(),
                    ));
                    let holding_sources = retained_control.clone();
                    let final_clock = clock.clone();
                    let result = holding
                        .run(
                            TransactionOptions {
                                session_lock: Some(SessionLock {
                                    namespace: "work-context".into(),
                                    key,
                                }),
                                prefer_indexed_reads: false,
                            },
                            move |connection| {
                                let request = request.clone();
                                let access = access.clone();
                                let clock = clock.clone();
                                let action = action.clone();
                                let ingress = ingress.clone();
                                let preparation = preparation.clone();
                                let retained_control = holding_sources.clone();
                                Box::pin(async move {
                                    // Nothing may query this Holding transaction before all source locks.
                                    lock_effective_authority_sources(&mut *connection).await?;
                                    if let Some(source) = &retained_control {
                                        source.prepare_holding(connection).await?;
                                    }
                                    let prepared_holding_token = preparation.prepare_token(&mut *connection).await?;
                                    let retained_holding = match &retained_control {
                                        Some(source) => Some(
                                            source
                                                .retain_holding(
                                                    connection,
                                                    &request,
                                                    clock.now().get(),
                                                )
                                                .await?,
                                        ),
                                        None => None,
                                    };
                                    let facts = current_authority_facts(
                                        &mut *connection,
                                        &request,
                                        clock.now().get(),
                                    )
                                    .await?;
                                    let mut deadline = inspect_selected_work(&facts, &access, clock.now().get())?;
                                    if let Some(source) = &retained_holding { deadline = deadline.min(source.deadline()); }
                                    if clock.now().get() >= deadline { return Err(authority_error("WORK_AUTHORITY_EXPIRED", "Your work authority expired. Review your current access.").into()); }
                                    let witness = SelectedWorkIngress { holding_id: &request.holding_id, company_id: &facts.selection.workspace().company_id, request: &request, facts: &facts, now: clock.now().get(), deadline };
                                    let initial = match ingress(&witness).await {
                                        Ok(value) => {
                                            let catalog = permission_catalog()?;
                                            let modules = work_module_catalog()?;
                                            match authorize_effective_work_tagged(&request, &access, facts.clone(), catalog, modules, clock.now().get()) {
                                                Ok(context) => Ok((value, context)),
                                                Err(InitialAdmissionFailure::PermissionRequired(error)) => match read_denied(&value, error) {
                                                    Ok(local) => Err(local),
                                                    Err(error) => return Err(error.into()),
                                                },
                                                Err(InitialAdmissionFailure::Other(error)) => return Err(error.into()),
                                            }
                                        },
                                        Err(error) => Err(error),
                                    };
                                    let (normalized, mut context) = match initial {
                                        Ok(value) => value,
                                        Err(error) => {
                                            if let Some(source) = &retained_holding {
                                                sqlx::query("SET CONSTRAINTS ALL IMMEDIATE").execute(&mut *connection).await?;
                                                source.require_current(connection, clock.now().get()).await?;
                                            }
                                            if clock.now().get() >= deadline { return Err(authority_error("WORK_AUTHORITY_EXPIRED", "Your work authority expired. Review your current access.").into()); }
                                            let final_facts = current_authority_facts(&mut *connection, &request, clock.now().get()).await?;
                                            let mut final_deadline = inspect_selected_work(&final_facts, &access, clock.now().get())?;
                                            if let Some(source) = &retained_holding { final_deadline = final_deadline.min(source.deadline()); }
                                            if clock.now().get() >= final_deadline { return Err(authority_error("WORK_AUTHORITY_EXPIRED", "Your work authority expired. Review your current access.").into()); }
                                            if final_deadline != deadline || !same_selected_work(&facts, &final_facts) {
                                                return Err(authority_error("WORK_AUTHORITY_CHANGED", "Your current work authority changed.").into());
                                            }
                                            if let Some(token)=&prepared_holding_token {erased_token(token)?.require_current(&mut *connection).await?;}
                                            return Ok(Err(error));
                                        }
                                    };
                                    let catalog = permission_catalog()?;
                                    let modules = work_module_catalog()?;
                                    if let Some(source) = &retained_holding {
                                        #[cfg(feature = "directory-ldaps")]
                                        {
                                            context.directory_administration =
                                                source.directory_administration();
                                        }
                                        context.expires_at =
                                            context.expires_at.min(source.deadline());
                                        context.require_current_time(clock.now().get())?;
                                    }
                                    context.selected_unit = Some(super::selected_command_authority::selected_unit(connection).await?);
                                    context.selected_request = Some(request.clone());
                                    context.prepared_holding_token = prepared_holding_token;
                                    let result = action.invoke(&mut *connection, &context, normalized).await?;
                                    if context.prepared_holding_token.is_some() {
                                        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE").execute(&mut *connection).await?;
                                    }
                                    if let Some(source) = &retained_holding {
                                        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                                            .execute(&mut *connection)
                                            .await?;
                                        source
                                            .require_current(connection, clock.now().get())
                                            .await?;
                                    }
                                    context.require_current_time(clock.now().get())?;
                                    let facts = current_authority_facts(
                                        &mut *connection,
                                        &request,
                                        clock.now().get(),
                                    )
                                    .await?;
                                    let mut final_context = authorize_effective_work(
                                        &request,
                                        &access,
                                        facts,
                                        catalog,
                                        modules,
                                        clock.now().get(),
                                    )?;
                                    if let Some(source) = &retained_holding {
                                        final_context.expires_at =
                                            final_context.expires_at.min(source.deadline());
                                        final_context.require_current_time(clock.now().get())?;
                                    }
                                    if !same_authority(&context, &final_context) {
                                        return Err(authority_error(
                                            "WORK_AUTHORITY_CHANGED",
                                            "Your current work authority changed.",
                                        )
                                        .into());
                                    }
                                    if let Some(token)=&context.prepared_holding_token {erased_token(token)?.require_current(&mut *connection).await?;}
                                    Ok(result)
                                })
                            },
                        )
                        .await?;
                    binding.require_current(connection).await?;
                    if let Some(source) = retained_control {
                        source
                            .require_current(connection, final_clock.now().get())
                            .await?;
                    }
                    Ok(result)
                })
            })
            .await
    }
}
pub(crate) fn same_authority(a: &AuthorizedWorkContext, b: &AuthorizedWorkContext) -> bool {
    a.user_id == b.user_id
        && a.session_id == b.session_id
        && a.holding_id == b.holding_id
        && a.selection.assignment().id == b.selection.assignment().id
        && a.selection.assignment().version == b.selection.assignment().version
        && a.selection.revision() == b.selection.revision()
        && a.selection.role_revision() == b.selection.role_revision()
        && a.identity_version == b.identity_version
        && a.hr_appointment_version == b.hr_appointment_version
        && a.emergency_until == b.emergency_until
        && a.principal_id == b.principal_id
        && a.person_id == b.person_id
        && a.person_user_ids == b.person_user_ids
        && a.permissions == b.permissions
        && a.grantable_permissions == b.grantable_permissions
        && a.modules == b.modules
        && a.expires_at == b.expires_at
}
fn missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "WORKSPACE_NOT_FOUND",
        "Workspace not found.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{
        effective_authority::{
            CommandIamMetadata, CurrentIamAuthorityFacts, EffectiveAuthorityFacts,
            EffectiveRoleFact, PreparedHoldingToken, WorkAuthorizationRequest,
            WorkPermissionRequirement,
        },
        permission_catalog::PermissionEdition,
        work_context::{
            CurrentWorkSelection, WorkAssignmentFact, WorkContextRequest, WorkScopeKind,
            WorkspaceLineageFact,
        },
    };
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId};
    use std::{
        collections::BTreeSet,
        sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        },
    };

    const NOW: i64 = 1_800_000_000_000;

    fn selection() -> CurrentWorkSelection {
        CurrentWorkSelection {
            workspace: WorkspaceLineageFact {
                company_id: CompanyId::new("company-1").unwrap(),
                branch_id: None,
                department_id: None,
                branch_slug: None,
                department_slug: None,
            },
            assignment: WorkAssignmentFact {
                id: AssignmentId::new("assignment-1").unwrap(),
                user_id: UserId::new("user-1").unwrap(),
                company_id: CompanyId::new("company-1").unwrap(),
                role: "counter".into(),
                modules: vec!["inventory".into()],
                scope_kind: WorkScopeKind::Holding,
                scope_node_id: None,
                version: 2,
                valid_from: 0,
                valid_until: NOW + 3_600_000,
                revoked: false,
            },
            revision: 5,
            role_revision: 2,
            expires_at: NOW + 60_000,
        }
    }

    fn facts() -> EffectiveAuthorityFacts {
        EffectiveAuthorityFacts {
            selection: selection(),
            iam: CurrentIamAuthorityFacts {
                role: EffectiveRoleFact {
                    id: "counter".into(),
                    revision: 2,
                    permissions: vec!["inventory.read".into()],
                    grantable_permissions: vec![],
                    scopes: vec!["holding".into()],
                },
                member: None,
                fallback_person_id: None,
                aliases: vec![],
                hr: None,
                emergency_until: None,
            },
            beta: false,
            edition: PermissionEdition::Community,
        }
    }

    fn request() -> WorkContextRequest {
        WorkContextRequest {
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_slug: None,
            department_slug: None,
            session_id: RecordId::new("session-1").unwrap(),
            user_id: UserId::new("user-1").unwrap(),
            session_expires_at: NOW + 60_000,
            expected: None,
            mutation: false,
        }
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: WorkPermissionRequirement::Exact("inventory.read".into()),
            module: Some("inventory".into()),
            destination: "/inventory".into(),
            api: true,
        }
    }

    #[derive(Clone, Debug)]
    struct StubToken(u8);
    impl HoldingPreparedSource for StubToken {
        fn require_current<'c>(
            &'c self,
            _: &'c mut PgConnection,
        ) -> PgWorkFuture<'c, (), BusinessError> {
            Box::pin(async move { Ok(()) })
        }
    }

    fn erased<T: HoldingPreparedSource + 'static>(token: T) -> PreparedHoldingToken {
        PreparedHoldingToken(Box::new(
            Box::new(HoldingTokenValue(token)) as Box<dyn ErasedHoldingToken>
        ) as Box<dyn std::any::Any + Send + Sync>)
    }

    fn context(token: Option<PreparedHoldingToken>) -> AuthorizedWorkContext {
        let user = UserId::new("user-1").unwrap();
        AuthorizedWorkContext {
            prepared_holding_token: token,
            admitted_access: access(),
            selected_unit: None,
            selected_request: None,
            #[cfg(feature = "directory-ldaps")]
            directory_administration: None,
            holding_id: HoldingId::new("holding-1").unwrap(),
            user_id: user.clone(),
            session_id: RecordId::new("session-1").unwrap(),
            selection: selection(),
            beta: false,
            edition: PermissionEdition::Community,
            permissions: BTreeSet::from(["inventory.read".to_owned()]),
            grantable_permissions: vec![],
            modules: vec!["inventory".to_owned()],
            person_user_ids: BTreeSet::from([user]),
            person_id: Some(RecordId::new("person-1").unwrap()),
            principal_id: "principal-1".into(),
            identity_version: 3,
            hr_appointment_version: Some(2),
            emergency_until: None,
            expires_at: NOW + 60_000,
            command_iam: CommandIamMetadata {
                person_user_ids: vec![],
                emergency_until: None,
                role_revision: 2,
                identity_version: 3,
                permissions: vec!["inventory.read".into()],
                hr_appointment_version: Some(2),
                grantable_permissions: vec![],
                principal_id: "principal-1".into(),
                person_id: Some(RecordId::new("person-1").unwrap()),
                fresh_until: None,
            },
        }
    }

    #[test]
    fn missing_matches_retained_workspace_not_found() {
        // Retained TS: fail(404, 'WORKSPACE_NOT_FOUND', 'Workspace not found.')
        // in native-account-context.ts. The Rust kind must stay NotFound so the
        // HTTP status mapping remains the same 404.
        let error = missing();
        assert_eq!(error.kind, FailureKind::NotFound);
        assert_eq!(error.code, "WORKSPACE_NOT_FOUND");
        assert_eq!(error.message, "Workspace not found.");
    }

    #[test]
    fn prepared_source_required_for_missing_and_foreign_tokens() {
        let foreign = PreparedHoldingToken(Box::new(7_u8) as Box<dyn std::any::Any + Send + Sync>);
        let error = erased_token(&foreign)
            .err()
            .expect("foreign token must be rejected");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "WORK_PREPARED_SOURCE_REQUIRED");
        assert_eq!(
            error.message,
            "The prepared source is unavailable in this attempt."
        );

        let bare = context(None);
        let error = typed_token::<StubToken>(&bare)
            .err()
            .expect("bare context has no token");
        assert_eq!(error.code, "WORK_PREPARED_SOURCE_REQUIRED");

        let other = context(Some(erased(StubToken(9))));
        assert_eq!(typed_token::<StubToken>(&other).unwrap().0, 9);
        let mine = context(Some(erased(StubToken(3))));
        assert_eq!(typed_token::<StubToken>(&mine).unwrap().0, 3);
    }

    #[test]
    fn same_authority_detects_sealed_drift_and_ignores_attempt_local_state() {
        let base = context(None);
        assert!(same_authority(&base, &context(None)));

        for mutate in [
            (|c: &mut AuthorizedWorkContext| c.user_id = UserId::new("user-2").unwrap())
                as fn(&mut AuthorizedWorkContext),
            (|c| c.session_id = RecordId::new("session-2").unwrap()),
            (|c| c.holding_id = HoldingId::new("holding-2").unwrap()),
            (|c| c.selection.assignment.id = AssignmentId::new("assignment-2").unwrap()),
            (|c| c.selection.assignment.version += 1),
            (|c| c.selection.revision += 1),
            (|c| c.selection.role_revision += 1),
            (|c| c.identity_version += 1),
            (|c| c.hr_appointment_version = None),
            (|c| c.emergency_until = Some(NOW + 1)),
            (|c| c.principal_id = "principal-2".into()),
            (|c| c.person_id = None),
            (|c| {
                c.person_user_ids.insert(UserId::new("user-9").unwrap());
            }),
            (|c| {
                c.permissions.insert("inventory.write".into());
            }),
            (|c| c.grantable_permissions.push("x".into())),
            (|c| c.modules.push("sales".into())),
            (|c| c.expires_at += 1),
        ] {
            let mut drifted = context(None);
            mutate(&mut drifted);
            assert!(!same_authority(&base, &drifted));
        }

        // The final revalidation context is built fresh without the initial
        // attempt's selected unit, request or token; those must not read as drift.
        let mut initial = context(Some(erased(StubToken(1))));
        initial.selected_unit = Some(("unit".into(), 1, "c".into(), "s".into()));
        initial.selected_request = Some(request());
        assert!(same_authority(&initial, &base));
    }

    #[test]
    fn selected_transport_callbacks_package_without_invoking() {
        let ingress_calls = Arc::new(AtomicUsize::new(0));
        let action_calls = Arc::new(AtomicUsize::new(0));
        let ingress_seen = ingress_calls.clone();
        let action_seen = action_calls.clone();
        let callbacks = SelectedTransportCallbacks::<_, String, &'static str, _>::new::<()>(
            move |_: &SelectedWorkIngress<'_>| -> SelectedIngressFuture<String, &'static str> {
                ingress_seen.fetch_add(1, Ordering::SeqCst);
                Box::pin(async move { Ok("in".to_owned()) })
            },
            |_, error| Ok(error.code),
            move |_: &mut PgConnection,
                  _: &AuthorizedWorkContext,
                  _: String|
                  -> PgWorkFuture<'_, Result<(), &'static str>, BusinessError> {
                action_seen.fetch_add(1, Ordering::SeqCst);
                Box::pin(async move { Ok(Ok(())) })
            },
        );
        assert_eq!(ingress_calls.load(Ordering::SeqCst), 0);
        assert_eq!(action_calls.load(Ordering::SeqCst), 0);
        let denied = BusinessError::new(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        );
        assert_eq!(
            (callbacks.read_denied)(&"in".to_owned(), denied),
            Ok("PERMISSION_REQUIRED")
        );
    }

    #[test]
    fn selected_work_ingress_exposes_scope_and_read_deadline() {
        let holding = HoldingId::new("holding-1").unwrap();
        let company = CompanyId::new("company-1").unwrap();
        let request = request();
        let facts = facts();
        let ingress = SelectedWorkIngress {
            holding_id: &holding,
            company_id: &company,
            request: &request,
            facts: &facts,
            now: NOW,
            deadline: NOW + 60_000,
        };
        assert_eq!(ingress.holding_id().as_str(), "holding-1");
        assert_eq!(ingress.company_id().as_str(), "company-1");

        let read = ingress.read_context().unwrap();
        assert_eq!(read.holding_id().as_str(), "holding-1");
        assert_eq!(read.user_id().as_str(), "user-1");
        assert_eq!(read.permissions(), ["inventory.read"]);
        assert_eq!(read.expires_at(), NOW + 60_000);

        let expired = SelectedWorkIngress {
            holding_id: &holding,
            company_id: &company,
            request: &request,
            facts: &facts,
            now: NOW + 60_000,
            deadline: NOW + 60_000,
        };
        let error = expired.read_context().unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "WORK_AUTHORITY_EXPIRED");
        assert_eq!(
            error.message,
            "Your work authority expired. Review your current access."
        );
    }

    fn count_access(module: Option<&str>) -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: WorkPermissionRequirement::AnyOf(vec!["inventory.approve".into()]),
            module: module.map(str::to_owned),
            destination: "inventory.count.approve".into(),
            api: true,
        }
    }

    fn module_catalog() -> WorkModuleCatalog {
        WorkModuleCatalog::new(vec![
            BusinessRoleModules {
                id: "finance_approver".into(),
                modules: vec!["finance".into()],
            },
            BusinessRoleModules {
                id: "warehouse_manager".into(),
                modules: vec!["inventory".into()],
            },
        ])
        .unwrap()
    }

    fn approver_facts() -> EffectiveAuthorityFacts {
        let mut facts = facts();
        facts.iam.role.id = "finance_approver".into();
        facts.iam.role.permissions = vec!["inventory.approve".into()];
        facts.selection.assignment.role = "finance_approver".into();
        facts.selection.assignment.modules = vec!["finance".into()];
        facts
    }

    #[test]
    fn seeded_catalog_grants_requested_module_to_matching_role_only() {
        let base = module_catalog();
        let seeded =
            seeded_module_catalog(&base, &approver_facts(), &count_access(Some("inventory")));
        assert_eq!(
            seeded.effective_modules(
                "finance_approver",
                &["finance".to_owned(), "inventory".to_owned()],
                &["inventory.approve".to_owned()],
                false,
            ),
            ["finance", "inventory"]
        );
        assert_eq!(
            seeded
                .definitions()
                .iter()
                .find(|definition| definition.id == "warehouse_manager")
                .unwrap()
                .modules,
            ["inventory"]
        );
        assert_eq!(
            base.effective_modules(
                "finance_approver",
                &["finance".to_owned(), "inventory".to_owned()],
                &["inventory.approve".to_owned()],
                false,
            ),
            ["finance"]
        );
    }

    #[test]
    fn seeded_module_pushes_once_and_is_noop_without_module() {
        let mut with = approver_facts();
        seed_requested_module(&mut with, &count_access(Some("inventory")));
        seed_requested_module(&mut with, &count_access(Some("inventory")));
        assert_eq!(with.selection.assignment.modules, ["finance", "inventory"]);
        let mut without = approver_facts();
        seed_requested_module(&mut without, &count_access(None));
        assert_eq!(without.selection.assignment.modules, ["finance"]);
        let base = module_catalog();
        let unchanged = seeded_module_catalog(&base, &approver_facts(), &count_access(None));
        assert_eq!(unchanged.definitions().len(), base.definitions().len());
        for (left, right) in unchanged.definitions().iter().zip(base.definitions()) {
            assert_eq!(left.id, right.id);
            assert_eq!(left.modules, right.modules);
        }
    }

    #[test]
    fn seeded_grant_still_requires_the_permission() {
        let base = module_catalog();
        let mut facts = approver_facts();
        facts.iam.role.permissions = vec!["inventory.read".into()];
        let seeded = seeded_module_catalog(&base, &facts, &count_access(Some("inventory")));
        seed_requested_module(&mut facts, &count_access(Some("inventory")));
        let catalog = crate::domain::permission_catalog::PermissionCatalog::new(vec![
            crate::domain::permission_catalog::PermissionMetadata {
                id: "inventory.approve".into(),
                label: "inventory.approve".into(),
                module: "inventory".into(),
                roles: vec!["finance_approver".into()],
                conditions: vec![],
                risk: "normal".into(),
                availability: crate::domain::permission_catalog::PermissionAvailability::Live,
                namespace: crate::domain::permission_catalog::PermissionNamespace::Customer,
                permitted_scopes: None,
                identity_based: false,
                edition: PermissionEdition::Community,
            },
        ])
        .unwrap();
        let error = authorize_effective_work(
            &request(),
            &count_access(Some("inventory")),
            facts,
            &catalog,
            &seeded,
            NOW,
        )
        .unwrap_err();
        assert_eq!(error.code, "PERMISSION_REQUIRED");
    }
}
