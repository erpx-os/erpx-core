//! Native Work summary HTTP assembly.
//!
//! Composition supplies the current Account/Holding proof and one
//! serializable Holding unit; the owner read
//! (`read_work_summary`) executes the retained summary payload on
//! that unit with the owner-side Pg ports binding
//! (`PgWorkSummaryPorts`), whose domain/expense probes and
//! combined-flow guards are injected here.
use crate::business_http::BusinessScopeSlugs;
use crate::expenses_flow::{PgExpenseFlowFactsAdapter, PgExpenseFlowGuardAdapter};
use crate::work_expense_probe::CommercialExpenseProbe;
use crate::work_probe::{
    OrderFlowFactsAdapter, OrderFlowGuard, OtherFlowInventoryGuard, OtherFlowInvoiceFacts,
    OtherFlowInvoiceGuard, OtherFlowJournalGuard, OtherFlowMarkedAuthority,
    OtherFlowRequestFacts, OtherFlowWorkforceGuard, WorkSnapshotProbe,
};
use erpx_commercial_server::public::purchases::CommercialCatalogue;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::parse_inbound_account_request,
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind, HoldingId};
use erpx_work_projection_server::public::native_r3_work_summary::{
    NativeWorkSummaryBackend, NativeWorkSummaryHttpFuture, NativeWorkSummaryHttpRequest,
    PgWorkSummaryPorts, read_work_summary,
};
use erpx_workflow_server::public::flow_http_impl::FlowGuards;
use sqlx::PgConnection;
use std::collections::BTreeSet;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn scope() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORK_SUMMARY_SCOPE_REQUIRED",
        "Choose the current authorized Company workspace.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORK_SUMMARY_UNAVAILABLE",
        "The native Work summary is unavailable.",
    )
}

fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

#[derive(Clone, Copy)]
struct WorkSummarySources;

impl HoldingWorkSourcePreparation for WorkSummarySources {
    fn prepare<'c>(&'c self, _: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async { Ok(()) })
    }
}

#[derive(Clone)]
pub struct NativeWorkSummaryConfiguration {
    holding: HoldingId,
    /// Holding pool for the composition-owned room-charge append read
    /// (the pool-backed POS reader cannot run on the summary unit).
    pool: erpx_platform_runtime_server::public::postgres::DatabasePool,
    /// Finance composition environment for the field-financial
    /// per-row journal-flow reads.
    environment: crate::finance_journal_environment::FinanceJournalEnvironment,
    /// Commercial package catalogue behind the Expense creation probe.
    catalogue: Arc<CommercialCatalogue>,
    /// Production rollout app splice; `None` outside production,
    /// exactly as `navigationContext` omits `availableAppIds` there.
    available_app_ids: Option<BTreeSet<String>>,
    /// `ERPX_FINANCE_WORKSPACE_V2=1` switch (finance v2 navigation).
    finance_workspace_v2: bool,
}

impl NativeWorkSummaryConfiguration {
    pub fn new(
        holding: HoldingId,
        pool: erpx_platform_runtime_server::public::postgres::DatabasePool,
        environment: crate::finance_journal_environment::FinanceJournalEnvironment,
        catalogue: Arc<CommercialCatalogue>,
        available_app_ids: Option<BTreeSet<String>>,
        finance_workspace_v2: bool,
    ) -> Self {
        Self {
            holding,
            pool,
            environment,
            catalogue,
            available_app_ids,
            finance_workspace_v2,
        }
    }
}

pub struct NativeWorkSummaryService<C> {
    authorizer: Arc<HoldingWorkAuthorizer>,
    configuration: NativeWorkSummaryConfiguration,
    clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> NativeWorkSummaryService<C> {
    pub fn new(
        authorizer: Arc<HoldingWorkAuthorizer>,
        configuration: NativeWorkSummaryConfiguration,
        clock: Arc<C>,
    ) -> Self {
        Self {
            authorizer,
            configuration,
            clock,
        }
    }

    fn access() -> WorkAuthorizationRequest {
        WorkAuthorizationRequest {
            permission: "self.tasks".into(),
            module: None,
            destination: "work/summary".into(),
            api: true,
        }
    }

    pub async fn read<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        input: Input,
        holding_slug: String,
        query: Option<String>,
    ) -> Result<serde_json::Value, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let holding = self.configuration.holding.clone();
        let pool = self.configuration.pool.clone();
        let environment = self.configuration.environment;
        let catalogue = self.configuration.catalogue.clone();
        let available_app_ids = self.configuration.available_app_ids.clone();
        let finance_workspace_v2 = self.configuration.finance_workspace_v2;
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                input,
                Self::access(),
                WorkSummarySources,
                move |connection, current| {
                    let holding = holding.clone();
                    let holding_slug = holding_slug.clone();
                    let pool = pool.clone();
                    let catalogue = catalogue.clone();
                    let available_app_ids = available_app_ids.clone();
                    let query = query.clone();
                    let clock = clock.clone();
                    Box::pin(async move {
                        if current.holding_id() != &holding {
                            return Err(scope().into());
                        }
                        current.require_permission("self.tasks")?;
                        let guards = FlowGuards {
                            inventory: OtherFlowInventoryGuard {
                                holding: current.holding_id().clone(),
                            },
                            authority: OtherFlowMarkedAuthority,
                            workforce: OtherFlowWorkforceGuard,
                            journal: OtherFlowJournalGuard,
                            order: OrderFlowGuard {
                                holding: current.holding_id().clone(),
                            },
                            order_facts: OrderFlowFactsAdapter,
                            invoice: OtherFlowInvoiceGuard,
                            invoice_facts: OtherFlowInvoiceFacts,
                            expense: PgExpenseFlowGuardAdapter,
                            expense_facts: PgExpenseFlowFactsAdapter::new(),
                            request_facts: OtherFlowRequestFacts,
                        };
                        let ports = PgWorkSummaryPorts::new(
                            Some(Arc::new(WorkSnapshotProbe::new(pool, environment))),
                            Arc::new(CommercialExpenseProbe::new(catalogue)),
                            guards,
                            available_app_ids,
                            finance_workspace_v2,
                        );
                        read_work_summary(
                            &ports,
                            connection,
                            current,
                            &holding_slug,
                            query.as_deref(),
                            clock.now(),
                        )
                        .await
                        .map_err(PgTransactionError::Business)
                    })
                },
            )
            .await
    }
}

pub struct NativeWorkSummaryHttpBackend<C> {
    policy: Arc<AccountPolicy>,
    scopes: Arc<dyn BusinessScopeSlugs>,
    service: Arc<NativeWorkSummaryService<C>>,
}

impl<C: Clock + Send + Sync + 'static> NativeWorkSummaryHttpBackend<C> {
    pub fn new(
        policy: Arc<AccountPolicy>,
        scopes: Arc<dyn BusinessScopeSlugs>,
        service: Arc<NativeWorkSummaryService<C>>,
    ) -> Self {
        Self {
            policy,
            scopes,
            service,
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
                company_id: erpx_platform_shared_server::public::CompanyId::new(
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

impl<C: Clock + Send + Sync + 'static> NativeWorkSummaryBackend
    for NativeWorkSummaryHttpBackend<C>
{
    fn read<'a>(
        &'a self,
        request: NativeWorkSummaryHttpRequest<'a>,
    ) -> NativeWorkSummaryHttpFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let (proof, selection) = self.context(request.headers)?;
            self.service
                .read(
                    request.host,
                    proof,
                    move || Ok(selection),
                    request.holding_slug.to_owned(),
                    request.query.map(str::to_owned),
                )
                .await
                .map_err(business)
        })
    }
}
