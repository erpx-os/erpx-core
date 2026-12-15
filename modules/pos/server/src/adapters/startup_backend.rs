//! Production backend for the native POS startup HTTP traits.
//!
//! Fusion prep for Blocker B1: everything reachable from this owner
//! crate is implemented here; the genuinely composition-only pieces
//! stay behind the four ports below, each bound by
//! `platform/composition` per registered Holding:
//!
//! - [`StartupSessionPort`] — Account session proof (`requireWorkContext`
//!   equivalent) and Holding scope from the request headers. This crate
//!   does not depend on `erpx-identity-access-server`; composition
//!   resolves the session with `HoldingWorkAuthorizer` and returns the
//!   POS [`StartupWorkspaceActor`]. Unauthenticated and wrong-Company
//!   actors refuse here, before any port or SQL runs.
//! - [`StartupPrerequisitesPort`] / [`StartupMappingPort`] — the Finance
//!   prerequisites and Commerce posting-setup assemblers (their gate
//!   order, `can*` derivations and context-key images are owner logic
//!   composition binds onto the POS mirrors in `startup_port_facts`),
//!   mapped onto the POS views in [`crate::domain::startup`].
//! - [`StartupCommandPort`] — the seven owner writes (Finance
//!   chart/account/period/rate, Commerce mapping/products/warehouses)
//!   with their context-key verification, idempotency receipts and
//!   purchase gates inside the owner units.
//!
//! The workspace read needs no owner assembler beyond this crate: it
//! runs the retained [`pos_startup_workspace`] assembler on one
//! serializable Holding unit from the POS pool with the production
//! [`PgStartupWorkspacePorts`] binding (leases, queued authority,
//! production modules, enforced purchases and every fact read), exactly
//! as the retained TS `posStartupWorkspace` runs on
//! `holdingResources(actor.holdingId).write`.
use sqlx::PgConnection;
use crate::adapters::startup_commands_http::{
    PosStartupCommandHttpBackend, StartupCommandHttpFuture, StartupCommandHttpRequest,
};
use crate::adapters::startup_http::{
    PosStartupHttpBackend, StartupHttpFuture, StartupHttpRequest,
};
use crate::adapters::startup_port_facts::PgStartupWorkspacePorts;
use crate::application::startup_workspace::{
    StartupWorkspaceActor, pos_startup_workspace,
};
use crate::domain::startup::{PostingSetupView, PrerequisitesView, StartupWorkspaceView};
use crate::domain::startup_commands::{StartupCommand, StartupCommandResult};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::{future::Future, pin::Pin, sync::Arc};

pub type StartupPortFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Transport facts a session port needs to proof the Account session
/// and resolve the Holding scope. The Company selector header is
/// already consumed by router dispatch; the port re-derives the
/// authorized Company from the session, never from the client alone.
#[derive(Clone, Copy)]
pub struct StartupSessionRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Composition-owned Account session resolution (`requireWorkContext`):
/// cookie/device proof, current assignment and effective permissions.
/// Errors keep their retained codes (`UNAUTHENTICATED`, …) verbatim.
pub trait StartupSessionPort: Send + Sync {
    fn actor<'a>(
        &'a self,
        request: StartupSessionRequest<'a>,
    ) -> StartupPortFuture<'a, StartupWorkspaceActor>;
}

/// Finance `posStartupPrerequisites` assembler, mapped onto the POS
/// [`PrerequisitesView`]. Composition binds the Finance ports onto the
/// POS mirrors in `startup_port_facts` on the Holding unit.
pub trait StartupPrerequisitesPort: Send + Sync {
    fn prerequisites<'a>(
        &'a self,
        actor: &'a StartupWorkspaceActor,
    ) -> StartupPortFuture<'a, PrerequisitesView>;
}

/// Commerce `posPostingSetup` assembler, mapped onto the POS
/// [`PostingSetupView`]. Composition binds the Commerce ports onto the
/// POS mirrors in `startup_port_facts` on the Holding unit.
pub trait StartupMappingPort: Send + Sync {
    fn mapping<'a>(
        &'a self,
        actor: &'a StartupWorkspaceActor,
    ) -> StartupPortFuture<'a, PostingSetupView>;
}

/// The seven startup owner writes behind `POST .../pos/startup/{action}`:
/// Finance chart/account/period creation and rate confirmation,
/// Commerce posting-setup initialization and product/warehouse
/// creation. Each executes on its owner unit with context-key
/// verification, purchase admission and the idempotency receipt.
pub trait StartupCommandPort: Send + Sync {
    fn execute<'a>(
        &'a self,
        actor: &'a StartupWorkspaceActor,
        command: StartupCommand,
    ) -> StartupPortFuture<'a, StartupCommandResult>;
}

/// Evidence mirror of the Finance stock-master product-money receipt
/// (`StockMasterProductMoneyEvidence`). No `captured_at`: the TS
/// `posStartupProductMoneyMatches` check requires only a safe-integer
/// `captured_at`, never equality with the plan.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StartupProductMoneyEvidence {
    pub transaction_date: String,
    pub currency: String,
    pub currency_scale: i32,
    pub amount_units: String,
    pub usd_units: String,
    pub fx_rate_id: Option<String>,
    pub used_latest_fallback: bool,
}

/// Finance product-money snapshot quote+write on the caller's Holding
/// unit, bound by composition from the Finance-owned producer
/// (`prepare_stock_master_product_money`/`persist`). The POS crate
/// carries no Finance dependency; this is the one step of the seven
/// startup writes whose authority (currency scale rules, manual-rate
/// resolution, FX conversion) is Finance-owned — every other action
/// mirrors its writer owner-locally in `startup_commands_pg`.
pub trait StartupProductMoneyPort: Send + Sync {
    /// Quote `amount_minor` (scale-2 minor units) in `currency` at
    /// `captured_at_ms` and insert the single
    /// `commerce_product_revision/{product_id}:1` / `unit_price`
    /// snapshot row; returns its evidence. Fails when a snapshot
    /// already exists for the source (new-work only).
    fn snapshot<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company: &'a str,
        product_id: &'a str,
        currency: &'a str,
        amount_minor: i64,
        captured_at_ms: i64,
    ) -> StartupPortFuture<'a, StartupProductMoneyEvidence>;

    /// Re-read the snapshot for `product_id` and require it still
    /// matches `evidence` field-for-field (TS
    /// `posStartupProductMoneyMatches` against the created plan).
    fn require_current<'a>(
        &'a self,
        c: &'a mut PgConnection,
        company: &'a str,
        product_id: &'a str,
        evidence: &'a StartupProductMoneyEvidence,
    ) -> StartupPortFuture<'a, ()>;
}

fn scope_mismatch() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "POS_STARTUP_SCOPE_MISMATCH",
        "The authorized Company does not match this POS startup target.",
    )
}

/// The session-authorized Company must equal the dispatched backend
/// Company. Router dispatch already keys on the `x-erpx-context-company`
/// selector; this refuses a session authorized for another Company
/// (wrong Holding) before any owner port or SQL runs.
fn require_company(actor: &StartupWorkspaceActor, company: &str) -> Result<(), BusinessError> {
    if actor.company_id == company {
        Ok(())
    } else {
        Err(scope_mismatch())
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_STARTUP_UNAVAILABLE",
        "The native POS startup service is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Production `PosStartupHttpBackend`: session-gated prerequisites and
/// mapping delegate to their owner assemblers; the workspace read runs
/// owner-locally on the POS pool's serializable Holding unit.
pub struct PgPosStartupHttpBackend {
    company_id: String,
    pool: DatabasePool,
    session: Arc<dyn StartupSessionPort>,
    prerequisites: Arc<dyn StartupPrerequisitesPort>,
    mapping: Arc<dyn StartupMappingPort>,
}

impl PgPosStartupHttpBackend {
    pub fn new(
        company_id: impl Into<String>,
        pool: DatabasePool,
        session: Arc<dyn StartupSessionPort>,
        prerequisites: Arc<dyn StartupPrerequisitesPort>,
        mapping: Arc<dyn StartupMappingPort>,
    ) -> Self {
        Self {
            company_id: company_id.into(),
            pool,
            session,
            prerequisites,
            mapping,
        }
    }

    async fn actor(
        &self,
        host: &str,
        holding_slug: &str,
        headers: &HeaderMap,
    ) -> Result<StartupWorkspaceActor, BusinessError> {
        let actor = self
            .session
            .actor(StartupSessionRequest {
                host,
                holding_slug,
                headers,
            })
            .await?;
        require_company(&actor, &self.company_id)?;
        Ok(actor)
    }
}

impl PosStartupHttpBackend for PgPosStartupHttpBackend {
    fn company_id(&self) -> &str {
        &self.company_id
    }

    fn prerequisites<'a>(
        &'a self,
        request: StartupHttpRequest<'a>,
    ) -> StartupHttpFuture<'a, PrerequisitesView> {
        Box::pin(async move {
            let actor = self
                .actor(request.host, request.holding_slug, request.headers)
                .await?;
            self.prerequisites.prerequisites(&actor).await
        })
    }

    fn mapping<'a>(
        &'a self,
        request: StartupHttpRequest<'a>,
    ) -> StartupHttpFuture<'a, PostingSetupView> {
        Box::pin(async move {
            let actor = self
                .actor(request.host, request.holding_slug, request.headers)
                .await?;
            self.mapping.mapping(&actor).await
        })
    }

    fn workspace<'a>(
        &'a self,
        request: StartupHttpRequest<'a>,
    ) -> StartupHttpFuture<'a, StartupWorkspaceView> {
        Box::pin(async move {
            let actor = self
                .actor(request.host, request.holding_slug, request.headers)
                .await?;
            let actor = Arc::new(actor);
            PgUnitOfWork::new(self.pool.clone())
                .run(TransactionOptions::default(), move |connection| {
                    let actor = actor.clone();
                    Box::pin(async move {
                        let mut ports = PgStartupWorkspacePorts::new(connection);
                        pos_startup_workspace(&actor, &mut ports)
                            .await
                            .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(business)
        })
    }
}

/// Production `PosStartupCommandHttpBackend`: the session and Company
/// gates run here; each validated command then executes through the
/// composition-bound owner port on its owner unit (Finance/Commerce
/// writes, receipts and purchase gates stay with their owners).
pub struct GatedPosStartupCommandHttpBackend {
    company_id: String,
    session: Arc<dyn StartupSessionPort>,
    commands: Arc<dyn StartupCommandPort>,
}

impl GatedPosStartupCommandHttpBackend {
    pub fn new(
        company_id: impl Into<String>,
        session: Arc<dyn StartupSessionPort>,
        commands: Arc<dyn StartupCommandPort>,
    ) -> Self {
        Self {
            company_id: company_id.into(),
            session,
            commands,
        }
    }
}

impl PosStartupCommandHttpBackend for GatedPosStartupCommandHttpBackend {
    fn company_id(&self) -> &str {
        &self.company_id
    }

    fn execute<'a>(
        &'a self,
        request: StartupCommandHttpRequest<'a>,
    ) -> StartupCommandHttpFuture<'a, StartupCommandResult> {
        Box::pin(async move {
            let actor = self
                .session
                .actor(StartupSessionRequest {
                    host: request.host,
                    holding_slug: request.holding_slug,
                    headers: request.headers,
                })
                .await?;
            require_company(&actor, &self.company_id)?;
            self.commands.execute(&actor, request.command).await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::startup::{
        MappingUnavailable, PrerequisitesUnavailable,
    };
    use crate::domain::startup_commands::{
        ChartInput, ChartResult, PrerequisiteRequest, StartupAction,
    };
    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };
    use erpx_platform_shared_server::public::CommandKey;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn actor(company: &str) -> StartupWorkspaceActor {
        StartupWorkspaceActor {
            company_id: company.to_owned(),
            branch_id: None,
            department_id: None,
            user_id: "user-1".to_owned(),
            assignment_id: "asg-1".to_owned(),
            role: "manager".to_owned(),
            authority: None,
            iam: None,
            permissions: vec!["finance.read".to_owned(), "finance.write".to_owned()],
        }
    }

    fn lazy_pool() -> DatabasePool {
        // Never acquired: every refusal below returns before any unit
        // opens, and the purchase views come from the fake ports.
        let config =
            DatabaseConfig::from_url("postgres://127.0.0.1:1/erpx_unused").unwrap();
        connect_pool_lazy(&config, PoolLimits::default()).unwrap()
    }

    struct SessionFake {
        calls: Arc<AtomicUsize>,
        result: Result<StartupWorkspaceActor, BusinessError>,
    }

    impl StartupSessionPort for SessionFake {
        fn actor<'a>(
            &'a self,
            _request: StartupSessionRequest<'a>,
        ) -> StartupPortFuture<'a, StartupWorkspaceActor> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                match &self.result {
                    Ok(actor) => Ok(actor.clone()),
                    Err(error) => {
                        Err(BusinessError::new(error.kind, error.code, error.message))
                    }
                }
            })
        }
    }

    struct PrerequisitesFake {
        calls: Arc<AtomicUsize>,
    }

    impl StartupPrerequisitesPort for PrerequisitesFake {
        fn prerequisites<'a>(
            &'a self,
            actor: &'a StartupWorkspaceActor,
        ) -> StartupPortFuture<'a, PrerequisitesView> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(PrerequisitesView::unavailable(
                    actor.company_id.clone(),
                    PrerequisitesUnavailable::PurchaseRequired,
                ))
            })
        }
    }

    struct MappingFake {
        calls: Arc<AtomicUsize>,
    }

    impl StartupMappingPort for MappingFake {
        fn mapping<'a>(
            &'a self,
            actor: &'a StartupWorkspaceActor,
        ) -> StartupPortFuture<'a, PostingSetupView> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(PostingSetupView::unavailable(
                    actor.company_id.clone(),
                    MappingUnavailable::PurchaseRequired,
                ))
            })
        }
    }

    struct CommandFake {
        calls: Arc<AtomicUsize>,
        result: Result<StartupCommandResult, BusinessError>,
    }

    impl StartupCommandPort for CommandFake {
        fn execute<'a>(
            &'a self,
            _actor: &'a StartupWorkspaceActor,
            _command: StartupCommand,
        ) -> StartupPortFuture<'a, StartupCommandResult> {
            Box::pin(async move {
                self.calls.fetch_add(1, Ordering::SeqCst);
                match &self.result {
                    Ok(result) => Ok(result.clone()),
                    Err(error) => {
                        Err(BusinessError::new(error.kind, error.code, error.message))
                    }
                }
            })
        }
    }

    fn counters() -> Arc<AtomicUsize> {
        Arc::new(AtomicUsize::new(0))
    }

    fn http_backend(
        session_calls: Arc<AtomicUsize>,
        session_result: Result<StartupWorkspaceActor, BusinessError>,
        prereq_calls: Arc<AtomicUsize>,
        mapping_calls: Arc<AtomicUsize>,
    ) -> PgPosStartupHttpBackend {
        PgPosStartupHttpBackend::new(
            "company",
            lazy_pool(),
            Arc::new(SessionFake {
                calls: session_calls,
                result: session_result,
            }),
            Arc::new(PrerequisitesFake { calls: prereq_calls }),
            Arc::new(MappingFake { calls: mapping_calls }),
        )
    }

    fn assert_refused<T: std::fmt::Debug>(
        result: Result<T, BusinessError>,
        kind: FailureKind,
        code: &str,
    ) {
        let error = result.unwrap_err();
        assert_eq!(error.kind, kind);
        assert_eq!(error.code, code);
    }

    fn request(headers: &HeaderMap) -> StartupHttpRequest<'_> {
        StartupHttpRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            headers,
        }
    }

    fn chart_command() -> StartupCommand {
        StartupCommand::Chart {
            key: CommandKey::new("startup-key-1").unwrap(),
            request: PrerequisiteRequest {
                context_key: "a".repeat(64),
                input: ChartInput {
                    name: "Main".to_owned(),
                    base_currency: "THB".to_owned(),
                    accounting_basis: "IFRS".to_owned(),
                },
            },
        }
    }

    fn chart_result() -> StartupCommandResult {
        StartupCommandResult::Chart(ChartResult {
            id: "chart-1".to_owned(),
            name: "Main".to_owned(),
            base_currency: "THB".to_owned(),
            accounting_basis: "IFRS".to_owned(),
            company_id: "company".to_owned(),
            version: 1,
        })
    }

    #[tokio::test]
    async fn unauthenticated_session_refuses_before_any_port() {
        let denied = BusinessError::new(
            FailureKind::Unauthenticated,
            "UNAUTHENTICATED",
            "Sign in required.",
        );
        let (session_calls, prereq_calls, mapping_calls) =
            (counters(), counters(), counters());
        let backend = http_backend(
            session_calls.clone(),
            Err(denied.clone()),
            prereq_calls.clone(),
            mapping_calls.clone(),
        );
        let headers = HeaderMap::new();
        assert_refused(
            backend.prerequisites(request(&headers)).await,
            FailureKind::Unauthenticated,
            denied.code,
        );
        assert_refused(
            backend.mapping(request(&headers)).await,
            FailureKind::Unauthenticated,
            denied.code,
        );
        assert_refused(
            backend.workspace(request(&headers)).await,
            FailureKind::Unauthenticated,
            denied.code,
        );
        assert_eq!(session_calls.load(Ordering::SeqCst), 3);
        assert_eq!(prereq_calls.load(Ordering::SeqCst), 0);
        assert_eq!(mapping_calls.load(Ordering::SeqCst), 0);

        let command_calls = counters();
        let commands = GatedPosStartupCommandHttpBackend::new(
            "company",
            Arc::new(SessionFake {
                calls: counters(),
                result: Err(denied.clone()),
            }),
            Arc::new(CommandFake {
                calls: command_calls.clone(),
                result: Ok(chart_result()),
            }),
        );
        let result = commands
            .execute(StartupCommandHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                key: "startup-key-1",
                command: chart_command(),
                headers: &headers,
            })
            .await;
        let error = result.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, denied.code);
        assert_eq!(command_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn wrong_company_actor_refuses_before_any_port() {
        let (prereq_calls, mapping_calls) = (counters(), counters());
        let backend = http_backend(
            counters(),
            Ok(actor("other-company")),
            prereq_calls.clone(),
            mapping_calls.clone(),
        );
        let headers = HeaderMap::new();
        assert_refused(
            backend.prerequisites(request(&headers)).await,
            FailureKind::Forbidden,
            "POS_STARTUP_SCOPE_MISMATCH",
        );
        assert_refused(
            backend.mapping(request(&headers)).await,
            FailureKind::Forbidden,
            "POS_STARTUP_SCOPE_MISMATCH",
        );
        assert_refused(
            backend.workspace(request(&headers)).await,
            FailureKind::Forbidden,
            "POS_STARTUP_SCOPE_MISMATCH",
        );
        assert_eq!(prereq_calls.load(Ordering::SeqCst), 0);
        assert_eq!(mapping_calls.load(Ordering::SeqCst), 0);

        let command_calls = counters();
        let commands = GatedPosStartupCommandHttpBackend::new(
            "company",
            Arc::new(SessionFake {
                calls: counters(),
                result: Ok(actor("other-company")),
            }),
            Arc::new(CommandFake {
                calls: command_calls.clone(),
                result: Ok(chart_result()),
            }),
        );
        let result = commands
            .execute(StartupCommandHttpRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                key: "startup-key-1",
                command: chart_command(),
                headers: &headers,
            })
            .await;
        let error = result.unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "POS_STARTUP_SCOPE_MISMATCH");
        assert_eq!(command_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn purchase_gate_closed_views_pass_through() {
        let (prereq_calls, mapping_calls) = (counters(), counters());
        let backend = http_backend(
            counters(),
            Ok(actor("company")),
            prereq_calls.clone(),
            mapping_calls.clone(),
        );
        let headers = HeaderMap::new();
        let prerequisites = backend.prerequisites(request(&headers)).await.unwrap();
        assert!(!prerequisites.available);
        assert_eq!(
            prerequisites.unavailable_reason,
            Some(PrerequisitesUnavailable::PurchaseRequired)
        );
        assert_eq!(prerequisites.company_id, "company");
        let mapping = backend.mapping(request(&headers)).await.unwrap();
        assert!(!mapping.available);
        assert_eq!(
            mapping.unavailable_reason,
            Some(MappingUnavailable::PurchaseRequired)
        );
        assert_eq!(mapping.company_id, "company");
        assert_eq!(prereq_calls.load(Ordering::SeqCst), 1);
        assert_eq!(mapping_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn command_purchase_refusal_and_success_delegate_after_gates() {
        let headers = HeaderMap::new();
        let request = |command: StartupCommand| StartupCommandHttpRequest {
            host: "acme.example.test",
            holding_slug: "acme",
            key: "startup-key-1",
            command,
            headers: &headers,
        };
        let purchase_closed = BusinessError::new(
            FailureKind::Forbidden,
            "PURCHASE_REQUIRED",
            "This capability is not purchased for new work.",
        );
        let calls = counters();
        let commands = GatedPosStartupCommandHttpBackend::new(
            "company",
            Arc::new(SessionFake {
                calls: counters(),
                result: Ok(actor("company")),
            }),
            Arc::new(CommandFake {
                calls: calls.clone(),
                result: Err(purchase_closed.clone()),
            }),
        );
        let error = commands
            .execute(request(chart_command()))
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, purchase_closed.code);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert_eq!(chart_command().action(), StartupAction::Charts);

        let calls = counters();
        let commands = GatedPosStartupCommandHttpBackend::new(
            "company",
            Arc::new(SessionFake {
                calls: counters(),
                result: Ok(actor("company")),
            }),
            Arc::new(CommandFake {
                calls: calls.clone(),
                result: Ok(chart_result()),
            }),
        );
        let result = commands.execute(request(chart_command())).await.unwrap();
        assert!(matches!(result, StartupCommandResult::Chart(_)));
        assert!(result.valid_for(
            StartupAction::Charts,
            "company",
            "startup-key-1"
        ));
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
