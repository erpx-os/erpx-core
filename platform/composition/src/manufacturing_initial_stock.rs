//! Composition backend for register entry [41]
//! `GET|POST /production/initial-physical-stock/{...path}`:
//! Manufacturing-kind owner delegations (`MarkedCountKind::Manufacturing`)
//! over the shared inventory initial-physical-stock units, mirroring the
//! landed POS backend (`pos_initial_stock.rs` at HEAD 0df324a0ae, bind
//! d5430faaff kind parameterization). The production trait
//! (`InitialStockBackend`, raw `Value`/`Selection`) replaces the POS typed
//! HTTP structs, so workspace/record/flow/create return owner `Value`
//! directly. One composition twin survives: the masters-create guard
//! wrapper (`masters_unit`), because no Rust producer exists for that
//! branch at HEAD. Lead decisions carried from [140]: owner fresh-`post`
//! guard kept with the bare `INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED` code
//! on the wire. Origin is enforced by the production router on POST
//! (absent allowed, present must equal); GET has no origin check, as in
//! the retained handler. Lead decisions carried in REPORT (r60a01).

use crate::http_scope::BusinessScopeSlugs;
use crate::inventory_count_commands::{
    CountSeedInput, InventoryCountCommand, execute_initial_count_transition_on_connection,
    initial_count_transition_replayed,
};
use crate::inventory_initial_physical_reads::{
    FlowParticipants, InitialPurchasedAccess, flow_company_admin, flow_participants, flow_wire,
    initial_actor, load_flow_record,
};
use erpx_commerce_server::public::commerce_masters::{
    ProductInput, WarehouseInput, parse_product_master, parse_warehouse_master,
    product_master_probe, save_product_master, save_warehouse_master, warehouse_master_probe,
};
use erpx_commerce_server::public::native_commerce_lock_sql::lock_plan;
use erpx_commerce_server::public::native_commerce_read_sql::read_statement as commerce_read_statement;
use erpx_commerce_server::public::posting_setup::current_mapping;
use erpx_commercial_server::public::purchases::CommercialCatalogue;
use erpx_finance_server::public::money_snapshot::{
    MoneySnapshotEvidence, MoneySnapshotInput, prepare_money_snapshot,
};
use erpx_finance_server::public::native_finance_lock_sql::lock_statement;
use erpx_finance_server::public::native_finance_read::read_statement as finance_read_statement;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    queued_command_lock::lock_queued_command_authority,
};
use erpx_inventory_server::public::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryFlowActor, InventoryPurchaseAccessPort,
    InventoryPurchasedAccess,
};
use erpx_inventory_server::public::marked_count_authority::{
    MarkedCountAuthorityPort, MarkedCountKind, PgMarkedCountAuthorityPort,
};
use erpx_inventory_server::public::native_initial_physical_commands::{
    CountActionInput, FlowAssignInput, InitialCommandFlowPort, InitialCommandTransitionPort,
    action_operation, action_permission, assign_initial_physical_flow_pg, chain_seed_capture,
    parse_count_action_input, parse_flow_assign_input, require_seed_receipt, seed_proof_invalid,
    transition_initial_physical_pg,
};
use erpx_inventory_server::public::native_initial_physical_reads::{
    InitialFlowReadPort, InitialPhysicalActor, InitialPhysicalSourcePort, InitialSelection,
    PgInitialPhysicalSourcePort, SeedInput, capture_manufacturing_initial_physical_seed_pg,
    parse_seed_input, read_manufacturing_initial_physical_flow_pg,
    read_manufacturing_initial_physical_workspace_pg, unavailable as initial_unavailable,
};
use erpx_manufacturing_server::public::production_subtrees::{
    CountAction as MfgAction, InitialStockBackend, InitialStockFuture, InitialStockHttpRequest,
    MasterKind, Selection,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_workflow_server::public::commands::CommandJson;
use erpx_workflow_server::public::stock_count_flow::{
    StockCountFlowAssignmentRequest, StockCountFlowAssignmentWitness, StockCountFlowBasis,
    StockCountFlowRecord, StockCountStep, lock_stock_count_flow_sources,
    read_stock_count_flow_basis, resolve_stock_count_flow,
};
use sqlx::{PgConnection, Row};
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn business(error: Error) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => initial_unavailable(),
    }
}


/// Retained `today` fallback (UTC civil date; copied from the Sales
/// reads precedent `today_utc`).
fn today_utc(now: TimestampMillis) -> String {
    let days = now.get().div_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{year:04}-{m:02}-{d:02}")
}

#[derive(Clone)]
struct MfgReadSources;

impl HoldingWorkSourcePreparation for MfgReadSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            erpx_commercial_server::public::purchases::lock_commercial_authority_sources(
                connection,
            )
            .await?;
            lock_stock_count_flow_sources(connection).await?;
            Ok(())
        })
    }
}

#[derive(Clone)]
struct MfgCommandSources;

impl HoldingWorkSourcePreparation for MfgCommandSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            erpx_commercial_server::public::purchases::lock_commercial_authority_sources(
                connection,
            )
            .await?;
            erpx_inventory_server::public::counts::lock_count_sources(connection).await?;
            erpx_inventory_server::public::counts::lock_count_transition_guard_sources(
                connection,
            )
            .await?;
            sqlx::query(
                "LOCK TABLE finance_journals,finance_journal_lines,finance_periods,\
                 finance_accounts,finance_charts IN SHARE ROW EXCLUSIVE MODE",
            )
            .execute(&mut *connection)
            .await?;
            erpx_files_server::public::business_evidence::lock_business_evidence_sources(
                connection,
            )
            .await?;
            lock_stock_count_flow_sources(connection).await?;
            Ok(())
        })
    }
}

/// Manufacturing twin of Sales `flow_purchase_allowed` / POS
/// `pos_flow_purchase_allowed`: same axis rule over the
/// `MarkedCountKind::Manufacturing` capabilities.
pub(crate) async fn mfg_flow_purchase_allowed(
    connection: &mut PgConnection,
    record: &StockCountFlowRecord,
    holding: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
    now: TimestampMillis,
) -> Result<bool, Error> {
    let facts = InitialPurchasedAccess { holding, catalogue };
    let accesses = facts
        .purchased_accesses(
            connection,
            &record.company_id,
            MarkedCountKind::Manufacturing.capabilities(),
            InventoryEnforcementMode::Enforced,
            now,
        )
        .await?;
    let denied = InventoryPurchasedAccess {
        new_work: false,
        settle_existing: false,
        history: false,
    };
    let axis = |access: InventoryPurchasedAccess| {
        if matches!(record.status.as_str(), "draft" | "rejected") {
            access.new_work
        } else {
            access.settle_existing
        }
    };
    Ok(MarkedCountKind::Manufacturing
        .capabilities()
        .iter()
        .all(|capability| axis(accesses.get(*capability).copied().unwrap_or(denied))))
}

/// Manufacturing `InitialFlowReadPort`: Sales `SalesFlowReadPort` body with the
/// Manufacturing purchase conjunction. Grants nothing itself; the owner
/// `require_unit` gate already ran for `MarkedCountKind::Manufacturing`.
struct MfgFlowReadPort<'a> {
    current: &'a AuthorizedWorkContext,
    holding: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
    now: TimestampMillis,
}

impl InitialFlowReadPort for MfgFlowReadPort<'_> {
    fn flow<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a InitialPhysicalActor,
        count_id: &'a str,
    ) -> PgWorkFuture<'a, serde_json::Value, BusinessError> {
        Box::pin(async move {
            let record = load_flow_record(connection, actor, count_id).await?;
            let basis = read_stock_count_flow_basis(
                connection,
                &record.company_id,
                count_id,
                &record.branch_id,
            )
            .await?;
            let participants =
                flow_participants(connection, self.current, &record, &basis, self.now.get())
                    .await?;
            let company_admin =
                flow_company_admin(connection, self.current, self.now.get()).await?;
            let allowed = mfg_flow_purchase_allowed(
                connection,
                &record,
                self.holding.clone(),
                self.catalogue.clone(),
                self.now,
            )
            .await?;
            let view = resolve_stock_count_flow(
                record,
                basis.version(),
                basis.defaults_revision(),
                participants.facts.clone(),
                &actor.user_id,
                company_admin,
                allowed,
            );
            flow_wire(&view, &basis, &participants)
        })
    }
}

fn command_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_INITIAL_PHYSICAL_COMMAND_UNAVAILABLE",
        "The native initial physical stock count command is unavailable.",
    )
}

fn count_action(action: MfgAction) -> erpx_inventory_server::public::service_initial_physical_count::CountAction {
    use erpx_inventory_server::public::service_initial_physical_count::CountAction as C;
    match action {
        MfgAction::Submit => C::Submit,
        MfgAction::Approve => C::Approve,
        MfgAction::Post => C::Post,
        MfgAction::Reject => C::Reject,
        MfgAction::Cancel => C::Cancel,
    }
}

/// Transition port: Sales `InitialTransitionPortImpl` body verbatim
/// (generic on-connection helpers are kind-agnostic; POS precedent).
struct TransitionPortImpl<'a, C> {
    current: &'a AuthorizedWorkContext,
    company: CompanyId,
    clock: Arc<C>,
    action: erpx_inventory_server::public::service_initial_physical_count::CountAction,
    input: CountActionInput,
}

impl<C: Clock + Sync + Send> InitialCommandTransitionPort for TransitionPortImpl<'_, C> {
    fn replay_exists<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        _actor: &'a InitialPhysicalActor,
        operation: &'a str,
        count_id: &'a str,
        key: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            if operation != action_operation(self.action) {
                return Err(command_unavailable().into());
            }
            initial_count_transition_replayed(
                connection,
                self.current,
                self.company.clone(),
                self.clock.as_ref(),
                key,
                count_id,
                self.action,
                &self.input,
            )
            .await
        })
    }

    fn transition<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        _actor: &'a InitialPhysicalActor,
        count_id: &'a str,
        action: erpx_inventory_server::public::service_initial_physical_count::CountAction,
        input: &'a CountActionInput,
        key: &'a str,
    ) -> PgWorkFuture<'a, serde_json::Value, BusinessError> {
        Box::pin(async move {
            let outcome = execute_initial_count_transition_on_connection(
                connection,
                self.current,
                self.company.clone(),
                self.clock.as_ref(),
                key,
                count_id,
                action,
                input,
            )
            .await?;
            serde_json::from_str(outcome.as_str())
                .map_err(|_| PgTransactionError::Business(command_unavailable()))
        })
    }
}

/// Manufacturing transition orchestration: owner
/// `transition_initial_physical_pg` with `MarkedCountKind::Manufacturing`
/// (fresh-`post` posting-source guard, finance-image and proof
/// completion guards all owner-side; bare
/// `INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED` code - see REPORT.md).
pub async fn transition_mfg_initial_physical_pg(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    count_id: &str,
    action: erpx_inventory_server::public::service_initial_physical_count::CountAction,
    input: &CountActionInput,
    key: &str,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
    transitions: &dyn InitialCommandTransitionPort,
) -> Result<serde_json::Value, Error> {
    let marked = PgMarkedCountAuthorityPort::new();
    let sources = PgInitialPhysicalSourcePort::new();
    transition_initial_physical_pg(
        connection,
        actor,
        MarkedCountKind::Manufacturing,
        count_id,
        action,
        input,
        key,
        now,
        facts,
        &marked,
        &sources,
        transitions,
    )
    .await
}

// --- Flow assignment machinery: copied from Sales
// `inventory_initial_physical_commands.rs` (private there), with the
// purchase conjunction swapped to POS in the port impl below.
use erpx_collaboration_server::public::service_count_flow_notification::{
    CountFlowNotificationFacts, PgCountFlowNotificationSource, RetainedCountFlowNotification,
    prepare_count_flow_notification,
};
use erpx_people_payroll_server::public::service_count_flow_people::read_service_count_member_names;
use erpx_platform_shared_server::public::{IdentifierSource, RecordId};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandDisposition, CommandEventScope, CommandField, PgCommandAuthority,
    PgCommandLedger, PgOwnerCommandEffects, WorkflowOutput, WorkflowRequest,
};
use erpx_workflow_server::public::service_count_command_evidence::{
    CountCommandClock, CountCommandGeneratedIds, PlannedCountCommandEvidence,
    RetainedCountCommandEvidence, plan_count_command_evidence,
};
use std::sync::OnceLock;

fn flow_changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "FLOW_PRIMARY_REQUIRED",
        "The current Count Flow participant source changed.",
    )
    .into()
}

struct BackendIds;

impl IdentifierSource for BackendIds {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).expect("generated UUID")
    }
}

fn next_id() -> String {
    BackendIds.next().as_str().to_owned()
}

struct FlowAssignOwner<'a> {
    current: &'a AuthorizedWorkContext,
    actor: InitialPhysicalActor,
    record: StockCountFlowRecord,
    basis_before: StockCountFlowBasis,
    participants_before: FlowParticipants,
    plan: StockCountFlowAssignmentWitness,
    names: Vec<(String, String)>,
    now: i64,
    applied: OnceLock<()>,
    notification: OnceLock<RetainedCountFlowNotification>,
    evidence: OnceLock<PlannedCountCommandEvidence>,
    retained: OnceLock<RetainedCountCommandEvidence>,
    generated: &'a CountCommandGeneratedIds,
}

impl FlowAssignOwner<'_> {
    async fn name_current(&self, connection: &mut PgConnection) -> Result<(), Error> {
        let company = &self.current.selection().workspace().company_id;
        let names = read_service_count_member_names(
            connection,
            company,
            &[self.current.user_id().as_str().to_owned()],
        )
        .await?;
        if names != self.names {
            return Err(flow_changed());
        }
        Ok(())
    }

    async fn record_current(&self, connection: &mut PgConnection) -> Result<(), Error> {
        let fresh = load_flow_record(connection, &self.actor, &self.record.count_id).await?;
        if fresh != self.record {
            return Err(flow_changed());
        }
        Ok(())
    }

    async fn before(&self, connection: &mut PgConnection) -> Result<(), Error> {
        self.name_current(connection).await?;
        self.record_current(connection).await?;
        self.basis_before.require_current(connection).await
    }

    async fn after(&self, connection: &mut PgConnection) -> Result<(), Error> {
        self.name_current(connection).await?;
        self.record_current(connection).await?;
        let basis = read_stock_count_flow_basis(
            connection,
            &self.record.company_id,
            &self.record.count_id,
            &self.record.branch_id,
        )
        .await?;
        let after =
            flow_participants(connection, self.current, &self.record, &basis, self.now).await?;
        if after.teams != self.participants_before.teams
            || after
                .facts
                .iter()
                .zip(&self.participants_before.facts)
                .any(|(a, b)| {
                    a.step != b.step
                        || a.candidates != b.candidates
                        || a.actor_role_allowed != b.actor_role_allowed
                })
        {
            return Err(flow_changed());
        }
        self.plan.retain(connection).await
    }

    async fn current(&self, connection: &mut PgConnection) -> Result<(), Error> {
        if self.applied.get().is_some() {
            self.after(connection).await?;
            self.notification
                .get()
                .ok_or_else(flow_changed)?
                .require_current(connection)
                .await?;
            self.retained
                .get()
                .ok_or_else(flow_changed)?
                .require_current(connection)
                .await?;
            Ok(())
        } else {
            self.before(connection).await
        }
    }
}

struct FlowAssignAuthority<'a, 'b> {
    owner: &'a FlowAssignOwner<'b>,
    request: &'a WorkflowRequest,
}

impl PgCommandAuthority for FlowAssignAuthority<'_, '_> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _request: &WorkflowRequest,
    ) -> Result<(), Error> {
        use sqlx::Connection;
        if !connection.is_in_transaction() {
            return Err(flow_changed());
        }
        Ok(())
    }

    async fn authorize(
        &mut self,
        connection: &mut PgConnection,
        request: &WorkflowRequest,
    ) -> Result<CommandActor, Error> {
        if request.key != self.request.key
            || request.record_id != self.request.record_id
            || request.operation != self.request.operation
            || request.input != self.request.input
        {
            return Err(flow_changed());
        }
        self.owner.current(connection).await?;
        Ok(crate::finance_journal_actor::command_actor(self.owner.current)?)
    }

    async fn verify_command(
        &mut self,
        connection: &mut PgConnection,
        _actor: &CommandActor,
        _request: &WorkflowRequest,
        disposition: CommandDisposition,
    ) -> Result<(), Error> {
        match disposition {
            CommandDisposition::Execute => self.owner.current(connection).await,
            CommandDisposition::Replay => self.owner.before(connection).await,
        }
    }
}

struct FlowAssignNotification<'a, 'b> {
    owner: &'a FlowAssignOwner<'b>,
    facts: CountFlowNotificationFacts,
}

impl PgCountFlowNotificationSource for FlowAssignNotification<'_, '_> {
    fn facts(&self) -> &CountFlowNotificationFacts {
        &self.facts
    }

    async fn require_before(&self, connection: &mut PgConnection) -> Result<(), Error> {
        self.owner.after(connection).await
    }

    async fn require_after(&self, connection: &mut PgConnection) -> Result<(), Error> {
        self.owner.after(connection).await
    }
}

struct FlowAssignEffects<'a, 'b> {
    owner: &'a FlowAssignOwner<'b>,
    notification_id: String,
    ledger_clock: CountCommandClock,
}

impl PgOwnerCommandEffects for FlowAssignEffects<'_, '_> {
    async fn lock_sources(
        &mut self,
        connection: &mut PgConnection,
        _request: &WorkflowRequest,
    ) -> Result<(), Error> {
        use sqlx::Connection;
        if !connection.is_in_transaction() {
            return Err(flow_changed());
        }
        Ok(())
    }

    async fn prepare(
        &mut self,
        connection: &mut PgConnection,
        actor: &CommandActor,
        request: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        self.owner.before(connection).await?;
        let record = &self.owner.record;
        let output = WorkflowOutput {
            version: record.version,
            result: CommandJson::from_serializable(
                &serde_json::json!({"id": record.count_id, "version": self.owner.plan.result_version()}),
            )?,
            event_scope: Some(CommandEventScope {
                company_id: CompanyId::new(&record.company_id)?,
                branch_id: CommandField::Value(record.branch_id.clone().into()),
                department_id: CommandField::Null,
            }),
        };
        let evidence =
            plan_count_command_evidence(connection, actor, request, &output, self.ledger_clock)
                .await?;
        self.owner
            .evidence
            .set(evidence)
            .map_err(|_| flow_changed())?;
        Ok(output)
    }

    async fn apply(
        &mut self,
        connection: &mut PgConnection,
        _actor: &CommandActor,
        _request: &WorkflowRequest,
    ) -> Result<(), Error> {
        self.owner.before(connection).await?;
        self.owner.plan.apply(connection).await?;
        self.owner.applied.set(()).map_err(|_| flow_changed())?;
        let notice = self.owner.plan.notification();
        let record = &self.owner.record;
        let source = FlowAssignNotification {
            owner: self.owner,
            facts: CountFlowNotificationFacts {
                id: self.notification_id.clone(),
                company_id: record.company_id.clone(),
                recipient: notice.recipient,
                count_id: record.count_id.clone(),
                version: notice.record_version,
                message: notice.message,
                created_at: self.owner.now,
            },
        };
        let prepared = prepare_count_flow_notification(connection, &source).await?;
        self.owner
            .notification
            .set(prepared.persist(connection).await?)
            .map_err(|_| flow_changed())?;
        Ok(())
    }

    async fn retain(
        &mut self,
        connection: &mut PgConnection,
        _actor: &CommandActor,
        _request: &WorkflowRequest,
    ) -> Result<(), Error> {
        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
            .execute(&mut *connection)
            .await?;
        self.owner.after(connection).await?;
        self.owner
            .notification
            .get()
            .ok_or_else(flow_changed)?
            .require_current(connection)
            .await?;
        let evidence = self
            .owner
            .evidence
            .get()
            .ok_or_else(flow_changed)?
            .retain(connection, self.owner.generated)
            .await?;
        self.owner
            .retained
            .set(evidence)
            .map_err(|_| flow_changed())?;
        self.owner.current(connection).await
    }
}

/// Flow port: Sales `InitialFlowPortImpl` body with Manufacturing purchase.
struct MfgFlowPortImpl<'a, C> {
    current: &'a AuthorizedWorkContext,
    clock: Arc<C>,
    holding: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
}

impl<C: Clock + Sync + Send> InitialCommandFlowPort for MfgFlowPortImpl<'_, C> {
    fn replay_exists<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a InitialPhysicalActor,
        _count_id: &'a str,
        key: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            let exists: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM command_receipts \
                 WHERE command_id=$1 AND operation='flow.assign' AND actor_id=$2 \
                 AND authority_json::jsonb->>'companyId'=$3)",
            )
            .bind(key)
            .bind(&actor.user_id)
            .bind(&actor.company_id)
            .fetch_one(&mut *connection)
            .await?;
            Ok(exists)
        })
    }

    fn assign_flow<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a InitialPhysicalActor,
        count_id: &'a str,
        input: &'a FlowAssignInput,
        key: &'a str,
    ) -> PgWorkFuture<'a, serde_json::Value, BusinessError> {
        Box::pin(async move {
            let now_timestamp = self.clock.now();
            let now = now_timestamp.get();
            let record = load_flow_record(connection, actor, count_id).await?;
            let basis_view = read_stock_count_flow_basis(
                connection,
                &record.company_id,
                count_id,
                &record.branch_id,
            )
            .await?;
            let participants =
                flow_participants(connection, self.current, &record, &basis_view, now).await?;
            let company_admin = flow_company_admin(connection, self.current, now).await?;
            let allowed = mfg_flow_purchase_allowed(
                connection,
                &record,
                self.holding.clone(),
                self.catalogue.clone(),
                now_timestamp,
            )
            .await?;
            let view = resolve_stock_count_flow(
                record.clone(),
                basis_view.version(),
                basis_view.defaults_revision(),
                participants.facts.clone(),
                &actor.user_id,
                company_admin,
                allowed,
            );
            let names = read_service_count_member_names(
                connection,
                &CompanyId::new(&record.company_id)
                    .map_err(|_| PgTransactionError::Business(command_unavailable()))?,
                &[actor.user_id.clone()],
            )
            .await?;
            let step = StockCountStep::parse(&input.step_key)
                .ok_or_else(|| PgTransactionError::Business(command_unavailable()))?;
            let event_id = next_id();
            let basis_plan = read_stock_count_flow_basis(
                connection,
                &record.company_id,
                count_id,
                &record.branch_id,
            )
            .await?;
            let plan = StockCountFlowAssignmentWitness::prepare(
                basis_plan,
                &view,
                StockCountFlowAssignmentRequest {
                    step,
                    user: &input.user_id,
                    expected_flow: input.expected_version,
                    expected_record: input.record_version,
                    company_admin,
                    actor: &actor.user_id,
                    actor_name: names
                        .first()
                        .map(|(_, name)| name.as_str())
                        .unwrap_or(actor.user_id.as_str()),
                    reason: &input.reason,
                    command: key,
                    event: &event_id,
                    now,
                },
            )?;
            let request = WorkflowRequest {
                key: key.to_owned(),
                operation: "flow.assign".into(),
                record_id: count_id.to_owned(),
                input: CommandJson::from_serializable(&serde_json::json!({
                    "stepKey": input.step_key,
                    "userId": input.user_id,
                    "expectedVersion": input.expected_version,
                    "recordVersion": input.record_version,
                    "reason": input.reason,
                }))?,
            };
            let notification_id = next_id();
            let ledger_clock = CountCommandClock::sample(self.clock.as_ref())
                .map_err(PgTransactionError::Business)?;
            let generated = CountCommandGeneratedIds::default();
            let owner = FlowAssignOwner {
                current: self.current,
                actor: actor.clone(),
                record: record.clone(),
                basis_before: basis_view,
                participants_before: participants,
                plan,
                names,
                now,
                applied: OnceLock::new(),
                notification: OnceLock::new(),
                evidence: OnceLock::new(),
                retained: OnceLock::new(),
                generated: &generated,
            };
            let mut authority = FlowAssignAuthority {
                owner: &owner,
                request: &request,
            };
            let mut effects = FlowAssignEffects {
                owner: &owner,
                notification_id,
                ledger_clock,
            };
            let mut ids = BackendIds;
            let mut ledger_ids = generated.wrap(&mut ids);
            let outcome = PgCommandLedger::new(
                CompanyId::new(&record.company_id)
                    .map_err(PgTransactionError::Business)?,
                connection,
                &mut authority,
                self.clock.as_ref(),
                &mut ledger_ids,
            )
            .execute(&request, &mut effects)
            .await?;
            serde_json::from_str(outcome.result.as_str())
                .map_err(|_| PgTransactionError::Business(command_unavailable()))
        })
    }
}

/// Manufacturing flow-assignment orchestration (owner
/// `assign_initial_physical_flow_pg` with `MarkedCountKind::Manufacturing`).
pub async fn assign_mfg_initial_physical_flow_pg(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    count_id: &str,
    input: &FlowAssignInput,
    key: &str,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
    flows: &dyn InitialCommandFlowPort,
) -> Result<serde_json::Value, Error> {
    let marked = PgMarkedCountAuthorityPort::new();
    assign_initial_physical_flow_pg(
        connection,
        actor,
        MarkedCountKind::Manufacturing,
        count_id,
        input,
        key,
        now,
        facts,
        &marked,
        flows,
    )
    .await
}

#[derive(Clone)]
enum ReadOp {
    Workspace(InitialSelection),
    Flow(String),
    SeedCapture(SeedInput, String),
}

impl ReadOp {
    fn destination(&self) -> &'static str {
        match self {
            ReadOp::Workspace(_) => "inventory.count.read",
            ReadOp::Flow(_) => "flow.read",
            ReadOp::SeedCapture(..) => "inventory.count.create",
        }
    }
}

// --- Masters-create guard wrapper: the one surviving composition twin --
// TS `manufacturing-initial-physical-stock-masters.ts` `create()` has no
// Rust producer at HEAD; `masters_unit` mirrors its guard order over the
// landed Rust ports (commerce master probes/saves, money snapshot,
// RD read statements by literal kind - LEAD-CHECK: prefer owner const
// exports for RD_MASTER_PRODUCT_SOURCE / RD_MASTER_WAREHOUSE_SOURCE /
// RD_POSTING_RECEIPT / RD_EXPENSE_RECEIPT_IMAGE / RD_MONEY_SETTINGS_IMAGE
// / RD_MONEY_TXN_SNAPSHOT_SOURCE, none re-exported at HEAD).

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MANUFACTURING_INITIAL_PHYSICAL_STOCK_SOURCE_CHANGED",
        "The original Manufacturing mapping, master or price source changed before completion.",
    )
}

fn setup_required(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "MANUFACTURING_INITIAL_PHYSICAL_STOCK_SETUP_REQUIRED",
        message,
    )
}

fn package_required_m() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PACKAGE_REQUIRED",
        "Stock counts require the Supply purchase or retained history.",
    )
}

fn pg_placeholders(template: &str) -> String {
    let mut out = String::with_capacity(template.len() + 8);
    let mut n = 0usize;
    for ch in template.chars() {
        if ch == '?' {
            n += 1;
            out.push('$');
            out.push_str(&n.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// First `image`/`source` text column of a planned read, or None.
async fn planned_text(
    connection: &mut PgConnection,
    template: &'static str,
    column: &str,
    binds: &[Option<String>],
) -> Result<Option<String>, Error> {
    let mut query = {
        let sql = pg_placeholders(template);
        sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
    };
    for bind in binds {
        query = query.bind(bind.as_deref());
    }
    let row = query
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(initial_unavailable()))?;
    match row {
        None => Ok(None),
        Some(row) => row
            .try_get::<String, _>(column)
            .map(Some)
            .map_err(|_| PgTransactionError::Business(initial_unavailable())),
    }
}

/// One closed Commerce lock plan by kind (0-bind LOCK TABLE plans).
async fn exec_commerce_lock(connection: &mut PgConnection, kind: &str) -> Result<(), Error> {
    let sql = lock_plan(kind).ok_or_else(|| PgTransactionError::Business(initial_unavailable()))?;
    let sql = pg_placeholders(sql);
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .execute(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(initial_unavailable()))?;
    Ok(())
}

/// One closed Finance lock plan by kind (TS finance leases).
/// LEAD-CHECK: both kinds are 0-bind at HEAD.
async fn exec_finance_lock(connection: &mut PgConnection, kind: &str) -> Result<(), Error> {
    let statement = lock_statement(kind)
        .ok_or_else(|| PgTransactionError::Business(initial_unavailable()))?;
    let sql = pg_placeholders(statement.sql);
    sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .execute(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(initial_unavailable()))?;
    Ok(())
}

fn flow_actor(actor: &InitialPhysicalActor) -> InventoryFlowActor {
    InventoryFlowActor {
        user_id: actor.user_id.clone(),
        assignment_id: actor.assignment_id.clone(),
        role: actor.role.clone(),
        company_id: actor.company_id.clone(),
        branch_id: actor.branch_id.clone(),
        department_id: actor.department_id.clone(),
        has_inventory_read: actor.has_inventory_read,
    }
}

fn field_text(value: &serde_json::Value, key: &str) -> Option<String> {
    match value.get(key) {
        Some(serde_json::Value::String(text)) => Some(text.clone()),
        Some(serde_json::Value::Number(number)) => Some(number.to_string()),
        Some(serde_json::Value::Bool(flag)) => Some(flag.to_string()),
        _ => None,
    }
}

/// TS `master()`: commerce_rd_master_product_source [id, company] /
/// commerce_rd_master_warehouse_source [id, company, branch, branch].
async fn master_source(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    kind: MasterKind,
    id: &str,
) -> Result<Option<String>, Error> {
    let statement = commerce_read_statement(match kind {
        MasterKind::Products => "commerce_rd_master_product_source",
        MasterKind::Warehouses => "commerce_rd_master_warehouse_source",
    })
    .ok_or_else(|| PgTransactionError::Business(initial_unavailable()))?;
    let binds: Vec<Option<String>> = match kind {
        MasterKind::Products => vec![Some(id.to_owned()), Some(actor.company_id.clone())],
        MasterKind::Warehouses => vec![
            Some(id.to_owned()),
            Some(actor.company_id.clone()),
            actor.branch_id.clone(),
            actor.branch_id.clone(),
        ],
    };
    planned_text(connection, statement.sql, "source", &binds).await
}

/// TS `ownReceipt()`: commerce_rd_expense_receipt_image
/// [key, operation, actor, record id, company] -> receipt row image.
async fn own_receipt_image(
    connection: &mut PgConnection,
    operation: &str,
    key: &str,
    actor_id: &str,
    id: &str,
    company: &str,
) -> Result<Option<String>, Error> {
    let statement = commerce_read_statement("commerce_rd_expense_receipt_image")
        .ok_or_else(|| PgTransactionError::Business(initial_unavailable()))?;
    planned_text(
        connection,
        statement.sql,
        "image",
        &[
            Some(key.to_owned()),
            Some(operation.to_owned()),
            Some(actor_id.to_owned()),
            Some(id.to_owned()),
            Some(company.to_owned()),
        ],
    )
    .await
}

/// TS posting-receipt probe: commerce_rd_posting_receipt
/// [key, operation, actor, company].
async fn master_receipt_exists(
    connection: &mut PgConnection,
    operation: &str,
    key: &str,
    actor_id: &str,
    company: &str,
) -> Result<bool, Error> {
    let statement = commerce_read_statement("commerce_rd_posting_receipt")
        .ok_or_else(|| PgTransactionError::Business(initial_unavailable()))?;
    let sql = pg_placeholders(statement.sql);
    let exists = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(key)
        .bind(operation)
        .bind(actor_id)
        .bind(company)
        .fetch_optional(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(initial_unavailable()))?;
    Ok(exists.is_some())
}

/// TS `manufacturingInitialPhysicalStockProductMoneySource`:
/// finance_rd_money_txn_snapshot_source [company, "{productId}:1"].
async fn money_rows(
    connection: &mut PgConnection,
    company: &str,
    id: &str,
) -> Result<Vec<serde_json::Value>, Error> {
    let statement = finance_read_statement("finance_rd_money_txn_snapshot_source")
        .ok_or_else(|| PgTransactionError::Business(initial_unavailable()))?;
    let sql = pg_placeholders(statement.sql);
    let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
        .bind(company)
        .bind(format!("{id}:1"))
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(initial_unavailable()))?;
    let mut out = Vec::with_capacity(rows.len());
    for row in &rows {
        // LEAD-CHECK column types at paste (SQL casts amount_units /
        // transaction_date to text; scale i32, captured_at i64).
        out.push(serde_json::json!({
            "company_id": row.try_get::<String, _>("company_id").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "source_type": row.try_get::<String, _>("source_type").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "source_id": row.try_get::<String, _>("source_id").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "amount_kind": row.try_get::<String, _>("amount_kind").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "transaction_date": row.try_get::<String, _>("transaction_date").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "currency": row.try_get::<String, _>("currency").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "currency_scale": row.try_get::<i64, _>("currency_scale").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "amount_units": row.try_get::<String, _>("amount_units").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "usd_units": row.try_get::<String, _>("usd_units").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "fx_rate_id": row.try_get::<Option<String>, _>("fx_rate_id").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "used_latest_fallback": row.try_get::<bool, _>("used_latest_fallback").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "captured_at": row.try_get::<i64, _>("captured_at").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
            "source": row.try_get::<String, _>("source").map_err(|_| PgTransactionError::Business(initial_unavailable()))?,
        }));
    }
    Ok(out)
}

/// TS `manufacturingInitialPhysicalStockProductMoneyMatches` over the
/// landed `MoneySnapshotEvidence` (native-quote source fields null).
fn money_matches(rows: &[serde_json::Value], evidence: &MoneySnapshotEvidence) -> bool {
    if rows.len() != 1 {
        return false;
    }
    let row = &rows[0];
    let Ok(source) = row
        .get("source")
        .and_then(serde_json::Value::as_str)
        .map(serde_json::from_str::<serde_json::Value>)
        .transpose()
        .map(|value| value.unwrap_or(serde_json::Value::Null))
    else {
        return false;
    };
    let native_quote = [
        "original_source_type",
        "original_source_id",
        "original_amount_kind",
        "carried_source_type",
        "carried_source_id",
        "carried_amount_kind",
        "carried_allocation_offset_units",
    ]
    .iter()
    .all(|field| source.get(*field).is_none_or(|value| value.is_null()));
    let captured_ok = row
        .get("captured_at")
        .and_then(serde_json::Value::as_i64)
        .is_some_and(|value| value.abs() <= 9_007_199_254_740_991);
    native_quote
        && captured_ok
        && field_text(row, "source_type").as_deref() == Some(evidence.source_type.as_str())
        && field_text(row, "source_id").as_deref() == Some(evidence.source_id.as_str())
        && field_text(row, "amount_kind").as_deref() == Some(evidence.amount_kind.as_str())
        && field_text(row, "transaction_date").as_deref()
            == Some(evidence.transaction_date.as_str())
        && field_text(row, "currency").as_deref() == Some(evidence.currency.as_str())
        && row.get("currency_scale").and_then(serde_json::Value::as_i64)
            == Some(i64::from(evidence.currency_scale))
        && field_text(row, "amount_units").as_deref() == Some(evidence.amount_units.as_str())
        && field_text(row, "usd_units").as_deref() == Some(evidence.usd_units.as_str())
        && row
            .get("fx_rate_id")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            == evidence.rate_id
        && row.get("used_latest_fallback").and_then(serde_json::Value::as_bool)
            == Some(evidence.used_latest_fallback)
}

/// TS `matches()` common head: id, company, version 1, input status.
fn master_head(row: &serde_json::Value, company: &str, id: &str, status: &str) -> bool {
    row.get("id").and_then(serde_json::Value::as_str) == Some(id)
        && row.get("company_id").and_then(serde_json::Value::as_str) == Some(company)
        && row.get("version").and_then(serde_json::Value::as_i64) == Some(1)
        && row.get("status").and_then(serde_json::Value::as_str) == Some(status)
}

fn matches_product(source: &str, company: &str, id: &str, input: &ProductInput) -> bool {
    let Ok(row) = serde_json::from_str::<serde_json::Value>(source) else {
        return false;
    };
    master_head(&row, company, id, &input.status)
        && row.get("item_type").and_then(serde_json::Value::as_str) == Some("stock")
        && row.get("sku").and_then(serde_json::Value::as_str) == Some(input.sku.as_str())
        && row.get("name").and_then(serde_json::Value::as_str) == Some(input.name.as_str())
        && row.get("unit").and_then(serde_json::Value::as_str) == Some(input.unit.as_str())
        && row.get("tracking_mode").and_then(serde_json::Value::as_str)
            == Some(input.tracking_mode.as_str())
        && row.get("price_minor").and_then(serde_json::Value::as_i64) == Some(input.price_minor)
        && row.get("tax_bps").and_then(serde_json::Value::as_i64) == Some(input.tax_bps)
}

fn matches_warehouse(source: &str, company: &str, id: &str, input: &WarehouseInput) -> bool {
    let Ok(row) = serde_json::from_str::<serde_json::Value>(source) else {
        return false;
    };
    master_head(&row, company, id, &input.status)
        && row.get("branch_id").and_then(serde_json::Value::as_str)
            == Some(input.branch_id.as_str())
        && row.get("code").and_then(serde_json::Value::as_str) == Some(input.code.as_str())
        && row.get("name").and_then(serde_json::Value::as_str) == Some(input.name.as_str())
}

/// TS `settings()` currency gate, copied from the landed Commerce
/// masters composition (`commerce_masters.rs` `settings_currency`).
/// LEAD-CHECK: TS `saveMaster` settings error code/message parity.
async fn settings_currency(connection: &mut PgConnection, company_id: &str) -> Result<String, Error> {
    let row = sqlx::query("SELECT currency FROM commerce_settings WHERE company_id=$1")
        .bind(company_id)
        .fetch_optional(&mut *connection)
        .await?;
    match row {
        Some(row) => Ok(row.try_get::<String, _>("currency")?),
        None => Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Conflict,
            "COMMERCE_SETUP_REQUIRED",
            "Configure the company posting accounts before processing orders.",
        ))),
    }
}

struct FixedClock(TimestampMillis);

impl Clock for FixedClock {
    fn now(&self) -> TimestampMillis {
        self.0
    }
}

/// TS `manufacturingInitialPhysicalStockMasterFinanceSource`:
/// effective Commerce settings (chart/currency via landed
/// `current_mapping`) + finance_rd_money_settings_image reference;
/// image = JSON([effective, reference]). Only equality within this
/// unit is consumed, so the effective object shape need not match
/// TS byte-for-byte. LEAD-CHECK at paste.
async fn master_finance(
    connection: &mut PgConnection,
    company: &str,
    chart_id: &str,
    currency: &str,
) -> Result<(Option<String>, Option<String>, String), Error> {
    let effective = current_mapping(connection, company).await?;
    let (eff_chart, eff_currency) = match &effective {
        Some(value) => (field_text(value, "chartId"), field_text(value, "currency")),
        None => (None, None),
    };
    let statement = finance_read_statement("finance_rd_money_settings_image")
        .ok_or_else(|| PgTransactionError::Business(initial_unavailable()))?;
    let reference = planned_text(
        connection,
        statement.sql,
        "image",
        &[
            Some(chart_id.to_owned()),
            Some(company.to_owned()),
            Some(company.to_owned()),
            Some(company.to_owned()),
            Some(currency.to_owned()),
            Some(company.to_owned()),
            Some(currency.to_owned()),
        ],
    )
    .await?
    .unwrap_or_default();
    let image = serde_json::json!([effective, reference]).to_string();
    Ok((eff_chart, eff_currency, image))
}

/// TS `branch()`: actor-branch scope check, then active-Branch-in-
/// Company existence over organization nodes (final read never
/// throws the CONFLICT half). Node rows via the landed choices port;
/// LEAD-CHECK node keys (`id`/`kind`) at paste.
async fn branch_selected(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    sources: &dyn InitialPhysicalSourcePort,
    company: &str,
    branch_id: &str,
    final_read: bool,
) -> Result<Option<serde_json::Value>, Error> {
    if actor
        .branch_id
        .as_deref()
        .is_some_and(|assigned| assigned != branch_id)
    {
        return Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Forbidden,
            "SCOPE_FORBIDDEN",
            "Choose your assigned branch.",
        )));
    }
    let choices = sources.choices(connection, company, None).await?;
    let selected = choices
        .nodes
        .iter()
        .find(|node| {
            node.get("kind").and_then(serde_json::Value::as_str) == Some("branch")
                && node.get("id").and_then(serde_json::Value::as_str) == Some(branch_id)
        })
        .cloned();
    if selected.is_none() && !final_read {
        return Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Conflict,
            "CONFLICT",
            "Choose an active Branch in this Company.",
        )));
    }
    Ok(selected)
}

/// TS `checkPurchasedCapability` axis over the Manufacturing caps
/// (prime/run boundary assertions have no Rust counterpart - G3
/// precedent in the landed posting-subtree backend; the axis is
/// re-checked at unit end below).
async fn master_purchase_ok(
    connection: &mut PgConnection,
    company: &str,
    replayed: bool,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
) -> Result<bool, Error> {
    let accesses = facts
        .purchased_accesses(
            connection,
            company,
            MarkedCountKind::Manufacturing.capabilities(),
            InventoryEnforcementMode::Enforced,
            now,
        )
        .await?;
    let denied = InventoryPurchasedAccess {
        new_work: false,
        settle_existing: false,
        history: false,
    };
    Ok(MarkedCountKind::Manufacturing
        .capabilities()
        .iter()
        .all(|capability| {
            let access = accesses.get(*capability).copied().unwrap_or(denied);
            if replayed {
                access.history
            } else {
                access.new_work
            }
        }))
}

/// TS `create()` unit (`manufacturing-initial-physical-stock-masters.ts:72`):
/// leases -> authority -> receipt/purpose -> mapping -> finance ->
/// creation-only inner save -> receipt-image + drift re-reads -> final
/// authority/purchase. Inner saves are the landed owner
/// `save_product_master` / `save_warehouse_master` with `id: None`
/// (record `"{kind}-{key}"`, operation `commerce.{kind}.create`,
/// version 1 - the TS creation-only shape); products additionally run
/// the landed probe + money-snapshot sequence from
/// `commerce_masters.rs` composition.
async fn masters_unit(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    actor: &InitialPhysicalActor,
    kind: MasterKind,
    raw: &serde_json::Value,
    key: &str,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
) -> Result<serde_json::Value, Error> {
    let _ = current;
    // Leases (TS `leases()`): commerce writer/settings plans, finance
    // master leases, queued-authority share. LEAD-CHECK at landing:
    // package-settlement / scheduled-feature / purchase read-lock
    // kinds resolve through their owner lock registries (same note as
    // the landed posting-subtree backend §locks).
    exec_commerce_lock(connection, "commerce_lock_receipts_writer").await?;
    exec_commerce_lock(connection, "commerce_lock_product_warehouse_writer").await?;
    exec_commerce_lock(connection, "commerce_lock_settings_share").await?;
    exec_finance_lock(connection, "finance_lock_product_sales_defaults_share").await?;
    exec_finance_lock(connection, "finance_lock_product_money_snapshots_sre").await?;
    lock_queued_command_authority(connection).await?;
    // Authority (TS `authority()`): department scope, then queued +
    // production modules for the Manufacturing kind. inventory.read /
    // inventory.prepare permissions are gated by the authorizer
    // request and re-checked by the caller on `current`.
    if actor.department_id.is_some() {
        return Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Forbidden,
            "INVENTORY_SCOPE_REQUIRED",
            "Use a current Company or Branch Stock assignment.",
        )));
    }
    let marked = PgMarkedCountAuthorityPort::new();
    marked
        .require_marked_authority(
            connection,
            &flow_actor(actor),
            MarkedCountKind::Manufacturing,
            now,
        )
        .await?;
    // Creation-only schemas (TS handler): product itemType literal
    // `stock`, no expectedVersion on either kind.
    let product: Option<ProductInput> = match kind {
        MasterKind::Products => {
            let input = parse_product_master(raw)?;
            if input.expected_version.is_some() || input.item_type != "stock" {
                return Err(PgTransactionError::Business(BusinessError::invalid(
                    "COMMERCE_PRODUCT_INVALID",
                    "Use a valid master record.",
                )));
            }
            Some(input)
        }
        MasterKind::Warehouses => None,
    };
    let warehouse: Option<WarehouseInput> = match kind {
        MasterKind::Warehouses => {
            let input = parse_warehouse_master(raw)?;
            if input.expected_version.is_some() {
                return Err(PgTransactionError::Business(BusinessError::invalid(
                    "COMMERCE_WAREHOUSE_INVALID",
                    "Use a valid master record.",
                )));
            }
            Some(input)
        }
        MasterKind::Products => None,
    };
    let operation = format!("commerce.{}.create", kind.as_str());
    let id = format!("{}-{}", kind.as_str(), key);
    let company = actor.company_id.as_str();
    let receipt = master_receipt_exists(connection, &operation, key, &actor.user_id, company).await?;
    if !master_purchase_ok(connection, company, receipt, now, facts).await? {
        return Err(PgTransactionError::Business(package_required_m()));
    }
    let sources = PgInitialPhysicalSourcePort::new();
    let goods = sources.mfg_goods(connection, company).await?;
    let Some(goods) = goods else {
        return Err(PgTransactionError::Business(setup_required(
            "Configure the original Manufacturing posting mapping first.",
        )));
    };
    let chart_id = field_text(&goods, "chart_id")
        .ok_or_else(|| PgTransactionError::Business(changed()))?;
    let currency = field_text(&goods, "currency")
        .ok_or_else(|| PgTransactionError::Business(changed()))?;
    let (eff_chart, eff_currency, finance_image) =
        master_finance(connection, company, &chart_id, &currency).await?;
    let before = master_source(connection, actor, kind, &id).await?;
    let before_money = match kind {
        MasterKind::Products => money_rows(connection, company, &id).await?,
        MasterKind::Warehouses => Vec::new(),
    };
    let selected_branch = match &warehouse {
        Some(input) if !receipt => {
            Some(branch_selected(connection, actor, &sources, company, &input.branch_id, false).await?)
        }
        _ => None,
    };
    let mut created_evidence: Option<MoneySnapshotEvidence> = None;
    let result: serde_json::Value = if receipt {
        // TS replay branch: owner replay probe (same receipt row the
        // inner save wrote); missing master or replay = changed.
        let replay = match kind {
            MasterKind::Products => {
                product_master_probe(connection, company, &actor.user_id, None, raw, key).await?.replay
            }
            MasterKind::Warehouses => {
                warehouse_master_probe(connection, company, &actor.user_id, None, raw, key).await?.replay
            }
        };
        let (Some(replay), true) = (replay, before.is_some()) else {
            return Err(PgTransactionError::Business(changed()));
        };
        replay
    } else {
        if before.is_some() || !before_money.is_empty() {
            return Err(PgTransactionError::Business(changed()));
        }
        if eff_chart.as_deref() != Some(chart_id.as_str())
            || eff_currency.as_deref() != Some(currency.as_str())
        {
            return Err(PgTransactionError::Business(setup_required(
                "Use the active original Manufacturing posting chart and document currency.",
            )));
        }
        match kind {
            MasterKind::Products => {
                let input = product.as_ref().expect("products branch");
                let money_currency = settings_currency(connection, company).await?;
                let probe =
                    product_master_probe(connection, company, &actor.user_id, None, raw, key).await?;
                if probe.replay.is_some() {
                    return Err(PgTransactionError::Business(changed()));
                }
                // Landed Commerce masters sequence: probe -> money
                // snapshot persist -> owner save (commerce_masters.rs).
                let prepared = prepare_money_snapshot(
                    connection,
                    &CompanyId::new(company)?,
                    MoneySnapshotInput {
                        source_type: "commerce_product_revision".to_owned(),
                        source_id: format!("{id}:1"),
                        amount_kind: "unit_price".to_owned(),
                        transaction_date: today_utc(now),
                        currency: money_currency,
                        currency_scale: Some(2),
                        amount_units: probe.amount_minor,
                    },
                    &FixedClock(now),
                )
                .await?;
                created_evidence = Some(prepared.evidence().clone());
                prepared.persist(connection).await?;
                let saved =
                    save_product_master(connection, company, &actor.user_id, None, raw, key, now.get()).await?;
                let after = master_source(connection, actor, kind, &id).await?;
                if !after
                    .as_deref()
                    .is_some_and(|source| matches_product(source, company, &id, input))
                {
                    return Err(PgTransactionError::Business(changed()));
                }
                if !money_matches(
                    &money_rows(connection, company, &id).await?,
                    created_evidence.as_ref().expect("evidence set"),
                ) {
                    return Err(PgTransactionError::Business(changed()));
                }
                saved
            }
            MasterKind::Warehouses => {
                let input = warehouse.as_ref().expect("warehouses branch");
                let saved =
                    save_warehouse_master(connection, company, &actor.user_id, None, raw, key, now.get()).await?;
                let after = master_source(connection, actor, kind, &id).await?;
                if !after
                    .as_deref()
                    .is_some_and(|source| matches_warehouse(source, company, &id, input))
                {
                    return Err(PgTransactionError::Business(changed()));
                }
                saved
            }
        }
    };
    if result.get("id").and_then(serde_json::Value::as_str) != Some(id.as_str())
        || result.get("version").and_then(serde_json::Value::as_i64) != Some(1)
    {
        return Err(PgTransactionError::Business(changed()));
    }
    // Final drift re-reads (TS :96-106): receipt row + hash, mapping,
    // finance image, master row, money rows; replay must not have
    // moved the master/money; fresh create must still match input,
    // branch and money evidence.
    let expected_master = master_source(connection, actor, kind, &id).await?;
    let expected_money = match kind {
        MasterKind::Products => money_rows(connection, company, &id).await?,
        MasterKind::Warehouses => Vec::new(),
    };
    let expected_receipt = own_receipt_image(connection, &operation, key, &actor.user_id, &id, company).await?;
    let Some(expected_receipt) = expected_receipt else {
        return Err(PgTransactionError::Business(changed()));
    };
    let saved: serde_json::Value = serde_json::from_str(&expected_receipt)
        .map_err(|_| PgTransactionError::Business(changed()))?;
    let saved_result: serde_json::Value = saved
        .get("result_json")
        .and_then(serde_json::Value::as_str)
        .map(serde_json::from_str::<serde_json::Value>)
        .transpose()
        .map_err(|_| PgTransactionError::Business(changed()))?
        .unwrap_or(serde_json::Value::Null);
    if saved
        .get("request_hash")
        .and_then(serde_json::Value::as_str)
        .is_none_or(|hash| hash.is_empty())
        || saved_result.get("id").and_then(serde_json::Value::as_str) != Some(id.as_str())
        || saved_result.get("version").and_then(serde_json::Value::as_i64) != Some(1)
    {
        return Err(PgTransactionError::Business(changed()));
    }
    if expected_receipt
        != own_receipt_image(connection, &operation, key, &actor.user_id, &id, company)
            .await?
            .unwrap_or_default()
    {
        return Err(PgTransactionError::Business(changed()));
    }
    let goods_after = sources.mfg_goods(connection, company).await?;
    if goods_after.as_ref() != Some(&goods) {
        return Err(PgTransactionError::Business(changed()));
    }
    let (_, _, finance_after) = master_finance(connection, company, &chart_id, &currency).await?;
    if finance_after != finance_image {
        return Err(PgTransactionError::Business(changed()));
    }
    if expected_master != master_source(connection, actor, kind, &id).await? {
        return Err(PgTransactionError::Business(changed()));
    }
    let money_after = match kind {
        MasterKind::Products => money_rows(connection, company, &id).await?,
        MasterKind::Warehouses => Vec::new(),
    };
    if money_after != expected_money {
        return Err(PgTransactionError::Business(changed()));
    }
    if receipt && (before != expected_master || before_money != expected_money) {
        return Err(PgTransactionError::Business(changed()));
    }
    if !receipt {
        let matched = match kind {
            MasterKind::Products => expected_master.as_deref().is_some_and(|source| {
                matches_product(source, company, &id, product.as_ref().expect("products branch"))
            }),
            MasterKind::Warehouses => expected_master.as_deref().is_some_and(|source| {
                matches_warehouse(source, company, &id, warehouse.as_ref().expect("warehouses branch"))
            }),
        };
        if !matched {
            return Err(PgTransactionError::Business(changed()));
        }
        if let Some(input) = &warehouse {
            let final_branch =
                branch_selected(connection, actor, &sources, company, &input.branch_id, true).await?;
            if selected_branch.flatten() != final_branch {
                return Err(PgTransactionError::Business(changed()));
            }
        }
        if let Some(evidence) = &created_evidence {
            if !money_matches(&expected_money, evidence) {
                return Err(PgTransactionError::Business(changed()));
            }
        }
    }
    // Final authority + purchase (TS :105-106): queued revalidation
    // over the same actor snapshot, purchase axis re-read.
    // LEAD-CHECK: TS compares full authority images; the owner port
    // re-resolves queued fields from the DB on each call.
    marked
        .require_marked_authority(connection, &flow_actor(actor), MarkedCountKind::Manufacturing, now)
        .await?;
    if !master_purchase_ok(connection, company, receipt, now, facts).await? {
        return Err(PgTransactionError::Business(package_required_m()));
    }
    Ok(serde_json::json!({"id": id, "version": 1}))
}

/// One backend per Holding (the production router keys targets by
/// `(host, holding_slug)` only, so Company resolves from the
/// `x-erpx-context-company` header hint - Sales reads precedent).
/// `commands` carries the per-Company generic create services for
/// the seed chain; never a second configuration.
pub struct ManufacturingInitialStockBackend<C> {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub companies: Vec<CompanyId>,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<C>,
    pub commands: Vec<(CompanyId, Arc<InventoryCountCommand<C>>)>,
}

impl<C: Clock + Send + Sync + 'static> ManufacturingInitialStockBackend<C> {
    /// Same header-hint rule as the Sales initial reads backend
    /// (`InventoryInitialPhysicalReadBackend::resolve_company`).
    fn resolve_company(&self, headers: &HeaderMap) -> Result<CompanyId, BusinessError> {
        let requested = unique_request_header(headers, "x-erpx-context-company")?;
        if let Some(hint) = &requested {
            if let Some(company) = self
                .companies
                .iter()
                .find(|company| company.as_str() == *hint)
            {
                return Ok(company.clone());
            }
            if self.companies.len() == 1 {
                return Ok(self.companies[0].clone());
            }
            if !self.companies.is_empty() {
                return Err(BusinessError::new(
                    FailureKind::Conflict,
                    "WORK_CONTEXT_CHANGED",
                    "Your work role changed. Reload and review before submitting.",
                ));
            }
            return Err(missing());
        }
        match self.companies.len() {
            1 => Ok(self.companies[0].clone()),
            0 => Err(missing()),
            _ => Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_COMPANY_REQUIRED",
                "Select the Company before reading this Holding workspace.",
            )),
        }
    }

    fn proof_and_workspace(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, CapturedHoldingMutation, CompanyId), BusinessError> {
        let company = self.resolve_company(headers)?;
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing());
        }
        // Origin: the production router owns the POST guard (absent
        // allowed, present must equal the registered origin); the
        // retained GET handler checks no Origin. No second check.
        let (branch, department) = self.scopes.slugs(headers)?.clone();
        let captured = CapturedHoldingMutation::capture(headers, branch, department);
        Ok((inbound.into_proof(), captured, company))
    }

    async fn execute_read(
        &self,
        host: &str,
        headers: &HeaderMap,
        op: ReadOp,
    ) -> Result<serde_json::Value, BusinessError> {
        let (proof, captured, company) = self.proof_and_workspace(headers)?;
        let company_text = company.as_str().to_owned();
        let clock = self.clock.clone();
        let holding = self.holding.clone();
        let catalogue = self.catalogue.clone();
        let destination = op.destination();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || captured.resolve_read(company),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::Exact("inventory.read".into()),
                    module: Some("inventory".into()),
                    destination: destination.into(),
                    api: true,
                },
                MfgReadSources,
                move |connection: &mut PgConnection, current: &AuthorizedWorkContext| {
                    let clock = clock.clone();
                    let holding = holding.clone();
                    let catalogue = catalogue.clone();
                    let op = op.clone();
                    let company_text = company_text.clone();
                    Box::pin(async move {
                        let actor = initial_actor(current, &holding);
                        if actor.company_id != company_text {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "INVENTORY_SCOPE_REQUIRED",
                                "Use a current Company or Branch Stock assignment.",
                            )
                            .into());
                        }
                        let now = clock.now();
                        let facts = InitialPurchasedAccess {
                            holding: holding.clone(),
                            catalogue: catalogue.clone(),
                        };
                        let marked = PgMarkedCountAuthorityPort::new();
                        let sources = PgInitialPhysicalSourcePort::new();
                        let flow_port = MfgFlowReadPort {
                            current,
                            holding: holding.clone(),
                            catalogue: catalogue.clone(),
                            now,
                        };
                        match &op {
                            ReadOp::Workspace(selection) => {
                                read_manufacturing_initial_physical_workspace_pg(
                                    connection,
                                    &actor,
                                    selection,
                                    &today_utc(now),
                                    now,
                                    &facts,
                                    &marked,
                                    &sources,
                                    &flow_port,
                                )
                                .await
                            }
                            ReadOp::Flow(count_id) => {
                                read_manufacturing_initial_physical_flow_pg(
                                    connection, &actor, count_id, now, &facts, &marked,
                                    &flow_port,
                                )
                                .await
                            }
                            ReadOp::SeedCapture(input, key) => {
                                capture_manufacturing_initial_physical_seed_pg(
                                    connection, &actor, input, key, &sources,
                                )
                                .await
                            }
                        }
                    })
                },
            )
            .await
            .map_err(business)
    }

    /// Seed chain: Manufacturing capture in one read unit, then the
    /// generic create (seed kind `manufacturing`) in a second unit
    /// with a fresh proof parse - the retained two-request TS
    /// semantics (Sales/POS precedent). `Ok(None)` = no generic
    /// create bound for the resolved Company (router surfaces the
    /// retained 503 `NATIVE_INVENTORY_COUNT_UNAVAILABLE`).
    async fn seed_chain(
        &self,
        host: &str,
        headers: &HeaderMap,
        key: &str,
        input: SeedInput,
    ) -> Result<Option<serde_json::Value>, BusinessError> {
        let company = self.resolve_company(headers)?;
        let Some(command) = self
            .commands
            .iter()
            .find(|(bound, _)| bound == &company)
            .map(|(_, command)| command.clone())
        else {
            return Ok(None);
        };
        let captured = self
            .execute_read(host, headers, ReadOp::SeedCapture(input, key.to_owned()))
            .await?;
        let chained = chain_seed_capture(MarkedCountKind::Manufacturing, &captured, key)?;
        let seed_value = captured
            .get("seed")
            .cloned()
            .ok_or_else(seed_proof_invalid)?;
        let seed_input: CountSeedInput =
            serde_json::from_value(seed_value).map_err(|_| seed_proof_invalid())?;
        let (proof, captured_mutation, _) = self.proof_and_workspace(headers)?;
        let body_input = captured
            .get("input")
            .cloned()
            .ok_or_else(seed_proof_invalid)?;
        let wire = CommandJson::from_serializable(&body_input)?;
        let outcome = command
            .save(
                host,
                proof,
                move || captured_mutation.resolve(),
                None,
                chained,
                Some(seed_input),
                wire,
                CommandKey::new(key)?,
            )
            .await
            .map_err(business)?;
        let data: serde_json::Value =
            serde_json::from_str(outcome.as_str()).map_err(|_| initial_unavailable())?;
        require_seed_receipt(&data, key)?;
        Ok(Some(data))
    }

    async fn execute_transition(
        &self,
        host: &str,
        headers: &HeaderMap,
        id: String,
        action: MfgAction,
        input: CountActionInput,
        key: String,
    ) -> Result<serde_json::Value, BusinessError> {
        let (proof, captured, company) = self.proof_and_workspace(headers)?;
        let company_text = company.as_str().to_owned();
        let mapped_action = count_action(action);
        let permission = action_permission(mapped_action).to_owned();
        let operation = action_operation(mapped_action);
        let holding = self.holding.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || captured.resolve(),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::AnyOf(vec![permission.clone()]),
                    module: Some("inventory".into()),
                    destination: operation,
                    api: true,
                },
                MfgCommandSources,
                move |connection: &mut PgConnection, current: &AuthorizedWorkContext| {
                    let holding = holding.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    let id = id.clone();
                    let input = input.clone();
                    let key = key.clone();
                    let permission = permission.clone();
                    let company_text = company_text.clone();
                    Box::pin(async move {
                        let actor = initial_actor(current, &holding);
                        if actor.company_id != company_text {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "INVENTORY_SCOPE_REQUIRED",
                                "Use a current Company or Branch Stock assignment.",
                            )
                            .into());
                        }
                        current.require_permission(&permission)?;
                        let now: TimestampMillis = clock.now();
                        let facts = InitialPurchasedAccess {
                            holding: holding.clone(),
                            catalogue: catalogue.clone(),
                        };
                        let port = TransitionPortImpl {
                            current,
                            company: CompanyId::new(&actor.company_id)?,
                            clock: clock.clone(),
                            action: mapped_action,
                            input: input.clone(),
                        };
                        transition_mfg_initial_physical_pg(
                            connection, &actor, &id, mapped_action, &input, &key, now, &facts,
                            &port,
                        )
                        .await
                    })
                },
            )
            .await
            .map_err(business)
    }

    async fn execute_assign(
        &self,
        host: &str,
        headers: &HeaderMap,
        id: String,
        input: FlowAssignInput,
        key: String,
    ) -> Result<serde_json::Value, BusinessError> {
        let (proof, captured, company) = self.proof_and_workspace(headers)?;
        let company_text = company.as_str().to_owned();
        let holding = self.holding.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || captured.resolve(),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::Exact("inventory.read".into()),
                    module: Some("inventory".into()),
                    destination: "flow.assign".into(),
                    api: true,
                },
                MfgCommandSources,
                move |connection: &mut PgConnection, current: &AuthorizedWorkContext| {
                    let holding = holding.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    let id = id.clone();
                    let input = input.clone();
                    let key = key.clone();
                    let company_text = company_text.clone();
                    Box::pin(async move {
                        let actor = initial_actor(current, &holding);
                        if actor.company_id != company_text {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "INVENTORY_SCOPE_REQUIRED",
                                "Use a current Company or Branch Stock assignment.",
                            )
                            .into());
                        }
                        let now: TimestampMillis = clock.now();
                        let facts = InitialPurchasedAccess {
                            holding: holding.clone(),
                            catalogue: catalogue.clone(),
                        };
                        let port = MfgFlowPortImpl {
                            current,
                            clock: clock.clone(),
                            holding: holding.clone(),
                            catalogue: catalogue.clone(),
                        };
                        assign_mfg_initial_physical_flow_pg(
                            connection, &actor, &id, &input, &key, now, &facts, &port,
                        )
                        .await
                    })
                },
            )
            .await
            .map_err(business)
    }

    async fn execute_master(
        &self,
        host: &str,
        headers: &HeaderMap,
        kind: MasterKind,
        input: serde_json::Value,
        key: String,
    ) -> Result<serde_json::Value, BusinessError> {
        let (proof, captured, company) = self.proof_and_workspace(headers)?;
        let company_text = company.as_str().to_owned();
        let operation = format!("commerce.{}.create", kind.as_str());
        let holding = self.holding.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                proof,
                move || captured.resolve(),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::AnyOf(vec![
                        "inventory.prepare".into(),
                    ]),
                    module: Some("inventory".into()),
                    destination: operation,
                    api: true,
                },
                MfgCommandSources,
                move |connection: &mut PgConnection, current: &AuthorizedWorkContext| {
                    let holding = holding.clone();
                    let catalogue = catalogue.clone();
                    let clock = clock.clone();
                    let input = input.clone();
                    let key = key.clone();
                    let company_text = company_text.clone();
                    Box::pin(async move {
                        let actor = initial_actor(current, &holding);
                        if actor.company_id != company_text {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "INVENTORY_SCOPE_REQUIRED",
                                "Use a current Company or Branch Stock assignment.",
                            )
                            .into());
                        }
                        // TS `authority()`: read + prepare on the
                        // queued-current context (prepare is also the
                        // authorizer request above).
                        current.require_permission("inventory.read")?;
                        current.require_permission("inventory.prepare")?;
                        let now: TimestampMillis = clock.now();
                        let facts = InitialPurchasedAccess {
                            holding: holding.clone(),
                            catalogue: catalogue.clone(),
                        };
                        masters_unit(connection, current, &actor, kind, &input, &key, now, &facts)
                            .await
                    })
                },
            )
            .await
            .map_err(business)
    }
}

impl<C: Clock + Send + Sync + 'static> InitialStockBackend
    for ManufacturingInitialStockBackend<C>
{
    fn workspace<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        selection: &'a Selection,
    ) -> InitialStockFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.execute_read(
                request.host,
                request.headers,
                ReadOp::Workspace(InitialSelection {
                    count_id: None,
                    warehouse_id: selection.warehouse_id.clone(),
                    product_id: selection.product_id.clone(),
                    count_date: selection.count_date.clone(),
                }),
            )
            .await
        })
    }

    fn record<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        count_id: &'a str,
    ) -> InitialStockFuture<'a, serde_json::Value> {
        Box::pin(async move {
            // Retained GET `{id}` is the workspace read with a
            // `countId` selection (handler `:19`); the producer's
            // countId branch returns the view with `record` set.
            self.execute_read(
                request.host,
                request.headers,
                ReadOp::Workspace(InitialSelection {
                    count_id: Some(count_id.to_owned()),
                    ..InitialSelection::default()
                }),
            )
            .await
        })
    }

    fn flow<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        count_id: &'a str,
    ) -> InitialStockFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.execute_read(
                request.host,
                request.headers,
                ReadOp::Flow(count_id.to_owned()),
            )
            .await
        })
    }

    fn create_master<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        kind: MasterKind,
        input: serde_json::Value,
        key: &'a str,
    ) -> InitialStockFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.execute_master(request.host, request.headers, kind, input, key.to_owned())
                .await
        })
    }

    fn create_count<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        input: serde_json::Value,
        key: &'a str,
    ) -> InitialStockFuture<'a, Option<serde_json::Value>> {
        Box::pin(async move {
            let input = parse_seed_input(&input)?;
            self.seed_chain(request.host, request.headers, key, input).await
        })
    }

    fn assign_flow<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        count_id: &'a str,
        input: serde_json::Value,
        key: &'a str,
    ) -> InitialStockFuture<'a, serde_json::Value> {
        Box::pin(async move {
            let input = parse_flow_assign_input(&input)?;
            self.execute_assign(
                request.host,
                request.headers,
                count_id.to_owned(),
                input,
                key.to_owned(),
            )
            .await
        })
    }

    fn count_action<'a>(
        &'a self,
        request: InitialStockHttpRequest<'a>,
        count_id: &'a str,
        action: MfgAction,
        input: serde_json::Value,
    ) -> InitialStockFuture<'a, Option<serde_json::Value>> {
        Box::pin(async move {
            // The production trait carries no key (the router
            // requires the header, then discards it); re-read it
            // here for the owner transition unit.
            // LEAD-CHECK: `unique_request_header` return shape.
            let key = unique_request_header(request.headers, "idempotency-key")?
                .map(str::to_owned)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    BusinessError::invalid(
                        "COMMAND_KEY_REQUIRED",
                        "Idempotency-Key is required.",
                    )
                })?;
            let input = parse_count_action_input(&input)?;
            let value = self
                .execute_transition(
                    request.host,
                    request.headers,
                    count_id.to_owned(),
                    action,
                    input,
                    key,
                )
                .await?;
            Ok(Some(value))
        })
    }
}
