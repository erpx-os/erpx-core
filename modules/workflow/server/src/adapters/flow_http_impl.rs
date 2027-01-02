//! Owner-local [`FlowHttpPort`] binding: generic resolve/assign over
//! the combined resolver and the generic assign executor. Guard and
//! assign ports are injected because the owning crates depend on this
//! crate (no reverse edge); composition supplies the real guards,
//! actor closure and mounts. The retained TS special branches
//! (service-owned stock_count, field journal, service invoice) are
//! dispatched ahead of the generic resolver when composition binds a
//! [`FlowSpecialPort`] via [`FlowHttpPortImpl::with_special`]; their
//! wire projections stay composition-side over the existing native
//! owner endpoints, mirroring the retained TS dispatch order. Unbound
//! (the current composition), those three kinds use the generic
//! resolver exactly like the TS fallback branches.
use crate::adapters::flow_assign::{FlowAssignPorts, assign_flow_primary};
use crate::adapters::flow_http_postgres::{
    FlowHttpContext, FlowHttpPort, FlowSpecialPort, SpecialFlowResult,
};
use crate::adapters::flow_resolution::{
    PgCombinedFlowResolver, PgCombinedFlowResolvers, PgExpenseFlowResolver,
    PgInventoryFlowResolver, PgInvoiceFlowResolver, PgJournalFlowResolver, PgLeaveFlowResolver,
    PgOrderFlowResolver, PgPayrollFlowResolver, PgRequestFlowResolver,
};
use crate::application::flow_resolution::{
    CommerceFlowPurchaseGuard, CommerceOrderFlowFactsPort, ExpenseFlowFactsPort, ExpenseFlowGuard,
    InventoryFlowPurchaseGuard, InvoiceFlowFactsPort, InvoiceFlowGuard, JournalFlowGuard,
    MarkedCountAuthorityPort, RequestFlowFactsPort, WorkforceFlowPurchaseGuard,
};
use crate::adapters::routing_attention_ports::RoutingFlowAccessPort;
use crate::domain::flow_http::AssignFlowInput;
use crate::domain::routing_attention::FlowKind;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use serde_json::Value;
use sqlx::PgConnection;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

type Combined<I, W, J, G, F, V, S, E, FE, RF, A> =
    PgCombinedFlowResolver<I, W, J, G, F, V, S, E, FE, RF, A>;

/// Injected per-kind guard/facts ports for [`combined`], in the
/// `work_probe` construction order (inventory, authority, workforce,
/// journal, order, invoice, expense, request).
pub struct FlowGuards<I, W, J, G, F, V, S, E, FE, RF, A> {
    pub inventory: I,
    pub authority: A,
    pub workforce: W,
    pub journal: J,
    pub order: G,
    pub order_facts: F,
    pub invoice: V,
    pub invoice_facts: S,
    pub expense: E,
    pub expense_facts: FE,
    pub request_facts: RF,
}

/// Assemble the combined resolver from injected guards; mirrors the
/// composition `work_probe` construction limb for limb (the shared
/// workforce guard serves both leave and payroll).
pub fn combined<I, W, J, G, F, V, S, E, FE, RF, A>(
    g: FlowGuards<I, W, J, G, F, V, S, E, FE, RF, A>,
) -> Combined<I, W, J, G, F, V, S, E, FE, RF, A>
where
    I: InventoryFlowPurchaseGuard,
    W: WorkforceFlowPurchaseGuard + Clone,
    J: JournalFlowGuard,
    G: CommerceFlowPurchaseGuard,
    F: CommerceOrderFlowFactsPort,
    V: InvoiceFlowGuard,
    S: InvoiceFlowFactsPort,
    E: ExpenseFlowGuard,
    FE: ExpenseFlowFactsPort,
    RF: RequestFlowFactsPort,
    A: MarkedCountAuthorityPort,
{
    PgCombinedFlowResolver::new(PgCombinedFlowResolvers {
        inventory: PgInventoryFlowResolver::with_authority(g.inventory, g.authority),
        leave: PgLeaveFlowResolver::new(g.workforce.clone()),
        journal: PgJournalFlowResolver::new(g.journal),
        order: PgOrderFlowResolver::new(g.order, g.order_facts),
        invoice: PgInvoiceFlowResolver::new(g.invoice, g.invoice_facts),
        expense: PgExpenseFlowResolver::new(g.expense, g.expense_facts),
        payroll: PgPayrollFlowResolver::new(g.workforce),
        request: PgRequestFlowResolver::new(g.request_facts),
    })
}

fn now() -> TimestampMillis {
    TimestampMillis::new(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_millis() as i64)
            .unwrap_or(0),
    )
}

/// Generic-kind [`FlowHttpPort`] over the combined resolver plus
/// the generic assign executor. `production` is the composition
/// environment verdict (`environment == "production"`).
pub struct FlowHttpPortImpl<I, W, J, G, F, V, S, E, FE, RF, A, P> {
    resolver: Combined<I, W, J, G, F, V, S, E, FE, RF, A>,
    ports: P,
    production: bool,
    special: Option<Arc<dyn FlowSpecialPort>>,
    access: Option<Arc<dyn RoutingFlowAccessPort>>,
}

fn flow_access_unbound() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FLOW_ACCESS_PORT_UNAVAILABLE",
        "The flow access port is not bound.",
    )
}

impl<I, W, J, G, F, V, S, E, FE, RF, A, P> FlowHttpPortImpl<I, W, J, G, F, V, S, E, FE, RF, A, P>
where
    I: InventoryFlowPurchaseGuard,
    W: WorkforceFlowPurchaseGuard + Clone,
    J: JournalFlowGuard,
    G: CommerceFlowPurchaseGuard,
    F: CommerceOrderFlowFactsPort,
    V: InvoiceFlowGuard,
    S: InvoiceFlowFactsPort,
    E: ExpenseFlowGuard,
    FE: ExpenseFlowFactsPort,
    RF: RequestFlowFactsPort,
    A: MarkedCountAuthorityPort,
{
    pub fn new(
        guards: FlowGuards<I, W, J, G, F, V, S, E, FE, RF, A>,
        ports: P,
        production: bool,
    ) -> Self {
        Self {
            resolver: combined(guards),
            ports,
            production,
            special: None,
            access: None,
        }
    }

    /// Bind the composition special branches (service stock_count,
    /// field journal, service invoice) ahead of the generic resolver.
    pub fn with_special(mut self, special: Arc<dyn FlowSpecialPort>) -> Self {
        self.special = Some(special);
        self
    }

    pub fn with_flow_access(mut self, access: Arc<dyn RoutingFlowAccessPort>) -> Self {
        self.access = Some(access);
        self
    }

    async fn require_access(
        &self,
        connection: &mut PgConnection,
        context: &FlowHttpContext,
        kind: FlowKind,
        id: &str,
    ) -> Result<(), PgTransactionError<BusinessError>> {
        let access = self.access.as_ref().ok_or_else(flow_access_unbound)?;
        access
            .require_flow_access(connection, &context.actor, kind, id, now())
            .await
    }
}

impl<I, W, J, G, F, V, S, E, FE, RF, A, P> FlowHttpPort
    for FlowHttpPortImpl<I, W, J, G, F, V, S, E, FE, RF, A, P>
where
    I: InventoryFlowPurchaseGuard,
    W: WorkforceFlowPurchaseGuard + Clone,
    J: JournalFlowGuard,
    G: CommerceFlowPurchaseGuard,
    F: CommerceOrderFlowFactsPort,
    V: InvoiceFlowGuard,
    S: InvoiceFlowFactsPort,
    E: ExpenseFlowGuard,
    FE: ExpenseFlowFactsPort,
    RF: RequestFlowFactsPort,
    A: MarkedCountAuthorityPort,
    P: FlowAssignPorts,
{
    fn resolve<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        context: &'a FlowHttpContext,
        kind: FlowKind,
        id: &'a str,
    ) -> PgWorkFuture<'a, Value, BusinessError> {
        Box::pin(async move {
            self.require_access(connection, context, kind, id).await?;
            self.resolver
                .resolve_flow_view(connection, &context.actor, kind, id, now())
                .await
        })
    }

    fn assign<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        context: &'a FlowHttpContext,
        kind: FlowKind,
        id: &'a str,
        input: &'a AssignFlowInput,
        key: &'a str,
    ) -> PgWorkFuture<'a, Value, BusinessError> {
        Box::pin(async move {
            self.require_access(connection, context, kind, id).await?;
            let event_id = Uuid::new_v4().to_string();
            let notification_id = Uuid::new_v4().to_string();
            assign_flow_primary(
                connection,
                &self.resolver,
                &self.ports,
                &context.actor,
                kind.as_str(),
                id,
                input,
                key,
                now(),
                self.production,
                &event_id,
                &notification_id,
            )
            .await
        })
    }

    fn resolve_special<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        context: &'a FlowHttpContext,
        kind: FlowKind,
        id: &'a str,
    ) -> PgWorkFuture<'a, Option<SpecialFlowResult>, BusinessError> {
        match &self.special {
            Some(special) => special.resolve_special(connection, context, kind, id),
            None => Box::pin(async { Ok(None) }),
        }
    }

    fn assign_special<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        context: &'a FlowHttpContext,
        kind: FlowKind,
        id: &'a str,
        input: &'a AssignFlowInput,
        key: &'a str,
    ) -> PgWorkFuture<'a, Option<SpecialFlowResult>, BusinessError> {
        match &self.special {
            Some(special) => special.assign_special(connection, context, kind, id, input, key),
            None => Box::pin(async { Ok(None) }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::flow_resolution::{ExpenseRouteInput, RequestSpendingStepInput};
    use crate::domain::flow_resolution::{
        ExpenseRouteFact, FlowResolutionActor, InvoiceRequestFact, OrderFlowFacts, PurchasedAccess,
    };
    use erpx_platform_runtime_server::public::postgres::PgTransactionError;
    use std::sync::Mutex;
    #[derive(Clone)]
    struct InvG(&'static str);
    #[derive(Clone)]
    struct WfG(&'static str);
    #[derive(Clone)]
    struct JournalG(&'static str);
    #[derive(Clone)]
    struct OrderG(&'static str);
    #[derive(Clone)]
    struct OrderFactsG(&'static str);
    #[derive(Clone)]
    struct InvoiceG(&'static str);
    #[derive(Clone)]
    struct InvoiceFactsG(&'static str);
    #[derive(Clone)]
    struct ExpenseG(&'static str);
    #[derive(Clone)]
    struct ExpenseFactsG(&'static str);
    #[derive(Clone)]
    struct RequestFactsG(&'static str);

    type Access = PgWorkFuture<'static, Option<PurchasedAccess>, BusinessError>;

    impl InventoryFlowPurchaseGuard for InvG {
        fn count_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _id: &'a str,
            _auth: &'a dyn MarkedCountAuthorityPort,
            _now: TimestampMillis,
        ) -> Access {
            Box::pin(async { Ok(None) })
        }
        fn transfer_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> Access {
            Box::pin(async { Ok(None) })
        }
    }

    impl WorkforceFlowPurchaseGuard for WfG {
        fn payroll_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> Access {
            Box::pin(async { Ok(None) })
        }
        fn leave_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> Access {
            Box::pin(async { Ok(None) })
        }
    }

    impl JournalFlowGuard for JournalG {
        fn journal_guard<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async { Ok(()) })
        }
    }

    impl CommerceFlowPurchaseGuard for OrderG {
        fn order_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> Access {
            Box::pin(async { Ok(None) })
        }
    }

    impl CommerceOrderFlowFactsPort for OrderFactsG {
        fn order_facts<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Option<OrderFlowFacts>, BusinessError> {
            Box::pin(async { Ok(None) })
        }
    }

    impl InvoiceFlowGuard for InvoiceG {
        fn invoice_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> Access {
            Box::pin(async { Ok(None) })
        }
    }

    impl InvoiceFlowFactsPort for InvoiceFactsG {
        fn invoice_request<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _source: Option<&'a str>,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Option<InvoiceRequestFact>, BusinessError> {
            Box::pin(async { Ok(None) })
        }
        fn invoice_journal_posted_by<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _journal: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
            Box::pin(async { Ok(None) })
        }
        fn invoice_spending_users<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _branch: Option<&'a str>,
            _dept: Option<&'a str>,
            _role: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    impl ExpenseFlowGuard for ExpenseG {
        fn expense_access<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> Access {
            Box::pin(async { Ok(None) })
        }
    }

    fn route() -> ExpenseRouteFact {
        ExpenseRouteFact {
            steps: Vec::new(),
            blocked_reason: None,
        }
    }

    impl ExpenseFlowFactsPort for ExpenseFactsG {
        fn expense_route<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _input: &'a ExpenseRouteInput<'a>,
        ) -> PgWorkFuture<'a, ExpenseRouteFact, BusinessError> {
            Box::pin(async { Ok(route()) })
        }
        fn expense_pool_candidates<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _record: &'a str,
            _ordinal: i64,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn expense_spending_users<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _branch: Option<&'a str>,
            _dept: Option<&'a str>,
            _role: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    impl RequestFlowFactsPort for RequestFactsG {
        fn request_purchase_route<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _company: &'a str,
            _owner: &'a str,
            _excluded: &'a [&'a str],
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, ExpenseRouteFact, BusinessError> {
            Box::pin(async { Ok(route()) })
        }
        fn request_department_route<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _company: &'a str,
            _owner: &'a str,
            _excluded: &'a [&'a str],
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, ExpenseRouteFact, BusinessError> {
            Box::pin(async { Ok(route()) })
        }
        fn request_spending_step_candidates<'a>(
            &'a self,
            _c: &'a mut PgConnection,
            _a: &'a FlowResolutionActor,
            _input: &'a RequestSpendingStepInput<'a>,
        ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
            Box::pin(async { Ok(Vec::new()) })
        }
    }

    fn guards() -> FlowGuards<
        InvG,
        WfG,
        JournalG,
        OrderG,
        OrderFactsG,
        InvoiceG,
        InvoiceFactsG,
        ExpenseG,
        ExpenseFactsG,
        RequestFactsG,
        (),
    > {
        FlowGuards {
            inventory: InvG("inv"),
            authority: (),
            workforce: WfG("wf"),
            journal: JournalG("journal"),
            order: OrderG("order"),
            order_facts: OrderFactsG("order-facts"),
            invoice: InvoiceG("invoice"),
            invoice_facts: InvoiceFactsG("invoice-facts"),
            expense: ExpenseG("expense"),
            expense_facts: ExpenseFactsG("expense-facts"),
            request_facts: RequestFactsG("request-facts"),
        }
    }

    #[test]
    fn combined_wires_each_guard() {
        let resolver = combined(guards());
        assert_eq!(resolver.inventory().guard().0, "inv");
        assert_eq!(resolver.leave().guard().0, "wf");
        assert_eq!(resolver.payroll().guard().0, "wf");
        assert_eq!(resolver.journal().guard().0, "journal");
        assert_eq!(resolver.order().guard().0, "order");
        assert_eq!(resolver.order().facts().0, "order-facts");
        assert_eq!(resolver.invoice().guard().0, "invoice");
        assert_eq!(resolver.invoice().facts().0, "invoice-facts");
        assert_eq!(resolver.expense().guard().0, "expense");
        assert_eq!(resolver.expense().facts().0, "expense-facts");
        assert_eq!(resolver.request().facts().0, "request-facts");
    }

    #[test]
    fn new_stores_production_flag() {
        let port = FlowHttpPortImpl::new(guards(), (), true);
        assert!(port.production);
        assert!(now().get() > 0);
    }

    struct AllowAccess;

    impl RoutingFlowAccessPort for AllowAccess {
        fn require_flow_access<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            _kind: FlowKind,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async { Ok(()) })
        }
    }

    struct RecordingSpecial {
        seen: Arc<Mutex<Vec<String>>>,
    }

    fn special_result() -> SpecialFlowResult {
        SpecialFlowResult {
            data: serde_json::json!({"special": true}),
            command: None,
            headers: Vec::new(),
        }
    }

    impl FlowSpecialPort for RecordingSpecial {
        fn resolve_special<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _context: &'a FlowHttpContext,
            _kind: FlowKind,
            _id: &'a str,
        ) -> PgWorkFuture<'a, Option<SpecialFlowResult>, BusinessError> {
            self.seen.lock().unwrap().push("resolve_special".into());
            Box::pin(async { Ok(Some(special_result())) })
        }

        fn assign_special<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _context: &'a FlowHttpContext,
            _kind: FlowKind,
            _id: &'a str,
            _input: &'a AssignFlowInput,
            _key: &'a str,
        ) -> PgWorkFuture<'a, Option<SpecialFlowResult>, BusinessError> {
            self.seen.lock().unwrap().push("assign_special".into());
            Box::pin(async { Ok(Some(special_result())) })
        }
    }

    struct DenyAccess;

    impl RoutingFlowAccessPort for DenyAccess {
        fn require_flow_access<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            _kind: FlowKind,
            _id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            Box::pin(async {
                Err(BusinessError::new(
                    FailureKind::Forbidden,
                    "FLOW_ACCESS_DENIED",
                    "Denied.",
                )
                .into())
            })
        }
    }

    fn context() -> FlowHttpContext {
        FlowHttpContext {
            actor: FlowResolutionActor {
                user_id: "user-1".into(),
                company_id: "company-1".into(),
                assignment_id: "assignment-1".into(),
                role: "owner".into(),
                branch_id: None,
                department_id: None,
                has_inventory_read: false,
                has_commerce_read: false,
                has_leave_evidence_read: false,
                has_authority_context: true,
                session_id: None,
                authority_revision: None,
                assignment_version: None,
                role_revision: None,
                identity_version: None,
                emergency_until: None,
                hr_appointment_version: None,
                permissions: None,
                display_name: None,
            },
            cookie: None,
        }
    }

    async fn lazy_connection() -> Option<sqlx::pool::PoolConnection<sqlx::Postgres>> {
        let url = std::env::var("ERPX_TEST_ADMIN_URL").ok()?;
        let options =
            <sqlx::postgres::PgConnectOptions as std::str::FromStr>::from_str(&url).ok()?;
        sqlx::postgres::PgPoolOptions::new()
            .max_connections(1)
            .connect_lazy_with(options)
            .acquire()
            .await
            .ok()
    }

    #[tokio::test]
    async fn resolve_without_access_port_fails_closed() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        let port = FlowHttpPortImpl::new(guards(), (), false);
        let Some(mut connection) = lazy_connection().await else {
            return;
        };
        let error = port
            .resolve(
                &mut connection,
                &context(),
                FlowKind::Expense,
                "expense-1",
            )
            .await
            .unwrap_err();
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "FLOW_ACCESS_PORT_UNAVAILABLE");
    }

    #[tokio::test]
    async fn resolve_propagates_access_denial_before_resolving() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        let port =
            FlowHttpPortImpl::new(guards(), (), false).with_flow_access(Arc::new(DenyAccess));
        let Some(mut connection) = lazy_connection().await else {
            return;
        };
        let error = port
            .resolve(
                &mut connection,
                &context(),
                FlowKind::Order,
                "order-1",
            )
            .await
            .unwrap_err();
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "FLOW_ACCESS_DENIED");
    }

    fn assign_input() -> AssignFlowInput {
        AssignFlowInput {
            step_key: "primary".into(),
            user_id: "user-2".into(),
            expected_version: 1,
            record_version: 1,
            reason: "Reassign.".into(),
            save_default: false,
        }
    }

    #[tokio::test]
    async fn assign_without_access_port_fails_closed() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        let port = FlowHttpPortImpl::new(guards(), (), false);
        let Some(mut connection) = lazy_connection().await else {
            return;
        };
        let input = assign_input();
        let error = port
            .assign(
                &mut connection,
                &context(),
                FlowKind::Expense,
                "expense-1",
                &input,
                "assign-key-1",
            )
            .await
            .unwrap_err();
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "FLOW_ACCESS_PORT_UNAVAILABLE");
    }

    #[tokio::test]
    async fn assign_propagates_access_denial_before_assigning() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        let port =
            FlowHttpPortImpl::new(guards(), (), false).with_flow_access(Arc::new(DenyAccess));
        let Some(mut connection) = lazy_connection().await else {
            return;
        };
        let input = assign_input();
        let error = port
            .assign(
                &mut connection,
                &context(),
                FlowKind::Order,
                "order-1",
                &input,
                "assign-key-1",
            )
            .await
            .unwrap_err();
        let PgTransactionError::Business(error) = error else {
            panic!("expected business error");
        };
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "FLOW_ACCESS_DENIED");
    }

    fn special_port(
        seen: Arc<Mutex<Vec<String>>>,
        access: Option<Arc<dyn RoutingFlowAccessPort>>,
    ) -> FlowHttpPortImpl<
        InvG,
        WfG,
        JournalG,
        OrderG,
        OrderFactsG,
        InvoiceG,
        InvoiceFactsG,
        ExpenseG,
        ExpenseFactsG,
        RequestFactsG,
        (),
        (),
    > {
        let port = FlowHttpPortImpl::new(guards(), (), false)
            .with_special(Arc::new(RecordingSpecial { seen }));
        match access {
            Some(access) => port.with_flow_access(access),
            None => port,
        }
    }

    #[tokio::test]
    async fn resolve_special_delegates_without_access_port() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port = special_port(seen.clone(), None);
        let Some(mut connection) = lazy_connection().await else {
            return;
        };
        let result = port
            .resolve_special(
                &mut connection,
                &context(),
                FlowKind::Journal,
                "journal-1",
            )
            .await
            .unwrap();
        assert!(result.is_some());
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_eq!(seen.lock().unwrap()[0], "resolve_special");
    }

    #[tokio::test]
    async fn resolve_special_delegates_despite_access_denial() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port = special_port(seen.clone(), Some(Arc::new(DenyAccess)));
        let Some(mut connection) = lazy_connection().await else {
            return;
        };
        let result = port
            .resolve_special(
                &mut connection,
                &context(),
                FlowKind::Journal,
                "journal-1",
            )
            .await
            .unwrap();
        assert!(result.is_some());
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_eq!(seen.lock().unwrap()[0], "resolve_special");
    }

    #[tokio::test]
    async fn assign_special_delegates_despite_access_denial() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port = special_port(seen.clone(), Some(Arc::new(DenyAccess)));
        let Some(mut connection) = lazy_connection().await else {
            return;
        };
        let input = assign_input();
        let result = port
            .assign_special(
                &mut connection,
                &context(),
                FlowKind::Invoice,
                "invoice-1",
                &input,
                "assign-key-1",
            )
            .await
            .unwrap();
        assert!(result.is_some());
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_eq!(seen.lock().unwrap()[0], "assign_special");
    }

    #[tokio::test]
    async fn resolve_special_delegates_after_access_allows() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port = special_port(seen.clone(), Some(Arc::new(AllowAccess)));
        let Some(mut connection) = lazy_connection().await else {
            return;
        };
        let result = port
            .resolve_special(
                &mut connection,
                &context(),
                FlowKind::Journal,
                "journal-1",
            )
            .await
            .unwrap();
        assert!(result.is_some());
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_eq!(seen.lock().unwrap()[0], "resolve_special");
    }

    #[tokio::test]
    async fn assign_special_delegates_after_access_allows() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port = special_port(seen.clone(), Some(Arc::new(AllowAccess)));
        let Some(mut connection) = lazy_connection().await else {
            return;
        };
        let input = assign_input();
        let result = port
            .assign_special(
                &mut connection,
                &context(),
                FlowKind::Invoice,
                "invoice-1",
                &input,
                "assign-key-1",
            )
            .await
            .unwrap();
        assert!(result.is_some());
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_eq!(seen.lock().unwrap()[0], "assign_special");
    }

    #[tokio::test]
    async fn resolve_special_without_special_falls_through() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        let port =
            FlowHttpPortImpl::new(guards(), (), false).with_flow_access(Arc::new(DenyAccess));
        let Some(mut connection) = lazy_connection().await else {
            return;
        };
        let result = port
            .resolve_special(
                &mut connection,
                &context(),
                FlowKind::Journal,
                "journal-1",
            )
            .await
            .unwrap();
        assert!(result.is_none());
    }
}
