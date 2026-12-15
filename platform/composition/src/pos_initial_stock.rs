//! Composition backend for register entry [140]
//! `GET|POST /pos/initial-physical-stock/{...path}`: POS-kind owner
//! delegations (`MarkedCountKind::Pos`) over the shared inventory
//! initial-physical-stock units; POS receipt trigger reads stay here
//! (r55w04/r56w04 drafts, lead decisions: owner `post` guard kept on
//! the POS wire, Origin enforced on POST only).
//!

use crate::http_scope::BusinessScopeSlugs;
use crate::inventory_count_commands::{
    CountSeedInput, InventoryCountCommand, execute_initial_count_transition_on_connection,
    initial_count_transition_replayed,
};
use crate::inventory_initial_physical_reads::{
    FlowParticipants, InitialPurchasedAccess, flow_company_admin, flow_participants, flow_wire,
    initial_actor, load_flow_record,
};
use axum::http::HeaderMap;
use erpx_commercial_server::public::purchases::CommercialCatalogue;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{CapturedHoldingMutation, parse_inbound_account_request},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
};
use erpx_inventory_server::public::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryPurchaseAccessPort, InventoryPurchasedAccess,
};
use erpx_inventory_server::public::marked_count_authority::{
    MarkedCountKind, PgMarkedCountAuthorityPort,
};
use erpx_inventory_server::public::native_initial_physical_commands::{
    CountActionInput, FlowAssignInput, InitialCommandFlowPort, InitialCommandTransitionPort,
    action_operation, action_permission, assign_initial_physical_flow_pg, chain_seed_capture,
    require_seed_receipt, transition_initial_physical_pg,
};
use erpx_inventory_server::public::native_initial_physical_reads::{
    InitialFlowReadPort, InitialPhysicalActor, InitialPhysicalSourcePort, InitialSelection,
    POS_CAPABILITIES, PgInitialPhysicalSourcePort, SeedInput,
    capture_pos_initial_physical_seed_pg, read_pos_initial_physical_flow_pg,
    read_pos_initial_physical_workspace_pg, unavailable as initial_unavailable,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_pos_server::public::initial_physical_stock_http::{
    Action as PosAction, ActionInput as PosActionInput, AssignFlowRequest, BranchChoice,
    CountReceipt, CreateInput as PosCreateInput, CreateRequest, DecisionLine, FlowAssignReceipt,
    FlowInput as PosFlowInput, FlowRequest, InitialStockHttpFuture, LotLine,
    PosInitialStockHttpBackend, ProductChoice, Readiness, Record as PosRecord, Selection,
    SelectionView, TransitionRequest, Unavailable, View, WarehouseChoice, WorkspaceRequest,
};
use erpx_workflow_server::public::commands::CommandJson;
use erpx_workflow_server::public::stock_count_flow::{
    StockCountFlowAssignmentRequest, StockCountFlowAssignmentWitness, StockCountFlowBasis,
    StockCountFlowRecord, StockCountStep, lock_stock_count_flow_sources,
    read_stock_count_flow_basis, resolve_stock_count_flow,
};
use sqlx::PgConnection;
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

fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_INITIAL_PHYSICAL_STOCK_SOURCE_INVALID",
        "The POS initial physical stock source could not be read back.",
    )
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
struct PosReadSources;

impl HoldingWorkSourcePreparation for PosReadSources {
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
struct PosCommandSources;

impl HoldingWorkSourcePreparation for PosCommandSources {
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

/// POS twin of Sales `flow_purchase_allowed`: same axis rule over
/// `POS_CAPABILITIES` (Sales fn hardcodes Sales caps).
pub(crate) async fn pos_flow_purchase_allowed(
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
            &POS_CAPABILITIES,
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
    Ok(POS_CAPABILITIES
        .iter()
        .all(|capability| axis(accesses.get(*capability).copied().unwrap_or(denied))))
}

/// POS `InitialFlowReadPort`: Sales `SalesFlowReadPort` body with the
/// POS purchase conjunction. Grants nothing itself; the owner
/// `require_unit` gate already ran for `MarkedCountKind::Pos`.
struct PosFlowReadPort<'a> {
    current: &'a AuthorizedWorkContext,
    holding: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
    now: TimestampMillis,
}

impl InitialFlowReadPort for PosFlowReadPort<'_> {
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
            let allowed = pos_flow_purchase_allowed(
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

/// POS source-proof read (`RD_POS_COUNT_SOURCE_PROOF` SQL literal,
/// `?` renumbered to `$1..$4`; owner `statement_sql` is crate-private).
/// LEAD-CHECK: prefer an owner export over this copy at landing.
fn command_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "INVENTORY_INITIAL_PHYSICAL_COMMAND_UNAVAILABLE",
        "The native initial physical stock count command is unavailable.",
    )
}

fn count_action(action: PosAction) -> erpx_inventory_server::public::service_initial_physical_count::CountAction {
    use erpx_inventory_server::public::service_initial_physical_count::CountAction as C;
    match action {
        PosAction::Submit => C::Submit,
        PosAction::Approve => C::Approve,
        PosAction::Post => C::Post,
        PosAction::Reject => C::Reject,
        PosAction::Cancel => C::Cancel,
    }
}

/// Transition port: Sales `InitialTransitionPortImpl` body verbatim
/// (generic on-connection helpers are kind-agnostic).
struct PosTransitionPortImpl<'a, C> {
    current: &'a AuthorizedWorkContext,
    company: CompanyId,
    clock: Arc<C>,
    action: erpx_inventory_server::public::service_initial_physical_count::CountAction,
    input: CountActionInput,
}

impl<C: Clock + Sync + Send> InitialCommandTransitionPort for PosTransitionPortImpl<'_, C> {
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

/// POS transition orchestration (owner `transition_initial_physical_pg`
/// twin): flags, POS marked+proof, replay probe, POS purpose access,
/// fresh-`post` posting-source guard, generic commit, finance-image
/// and proof completion guards. LEAD-CHECK (f): posting guard present.
pub async fn transition_pos_initial_physical_pg(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    count_id: &str,
    action: PosAction,
    input: &PosActionInput,
    key: &str,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
    transitions: &dyn InitialCommandTransitionPort,
) -> Result<serde_json::Value, Error> {
    let action = count_action(action);
    let mapped = CountActionInput {
        expected_version: input.expected_version,
        attachment_set_ids: input.attachment_set_ids.clone(),
        reason: input.reason.clone(),
    };
    let marked = PgMarkedCountAuthorityPort::new();
    let sources = PgInitialPhysicalSourcePort::new();
    transition_initial_physical_pg(
        connection,
        actor,
        MarkedCountKind::Pos,
        count_id,
        action,
        &mapped,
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

/// Flow port: Sales `InitialFlowPortImpl` body with POS purchase.
struct PosFlowPortImpl<'a, C> {
    current: &'a AuthorizedWorkContext,
    clock: Arc<C>,
    holding: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
}

impl<C: Clock + Sync + Send> InitialCommandFlowPort for PosFlowPortImpl<'_, C> {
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
            let allowed = pos_flow_purchase_allowed(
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

/// POS flow-assignment orchestration (owner
/// `assign_initial_physical_flow_pg` twin with POS substitutions).
pub async fn assign_pos_initial_physical_flow_pg(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    count_id: &str,
    input: &PosFlowInput,
    key: &str,
    now: TimestampMillis,
    facts: &dyn InventoryPurchaseAccessPort,
    flows: &dyn InitialCommandFlowPort,
) -> Result<serde_json::Value, Error> {
    let mapped = FlowAssignInput {
        step_key: input.step_key.clone(),
        user_id: input.user_id.clone(),
        expected_version: input.expected_version,
        record_version: input.record_version,
        reason: input.reason.clone(),
        save_default: input.save_default,
    };
    let marked = PgMarkedCountAuthorityPort::new();
    assign_initial_physical_flow_pg(
        connection,
        actor,
        MarkedCountKind::Pos,
        count_id,
        &mapped,
        key,
        now,
        facts,
        &marked,
        flows,
    )
    .await
}

fn seed_proof_invalid() -> BusinessError {
    BusinessError::invalid(
        "COUNT_SEED_PROOF_INVALID",
        "Use the captured first-Count source proof.",
    )
}

fn receipt_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_INVENTORY_COUNT_RESPONSE_INVALID",
        "The stock Count command is unavailable.",
    )
}

/// POS twin of owner `chain_seed_capture`: expects `kind:"pos"` and
/// proof kind `pos-initial-physical-stock-count` (owner fn demands
/// the Sales `initial` pair). Identity bindings only.
fn seed_input_from_create(input: &PosCreateInput) -> Result<SeedInput, BusinessError> {
    let line = input.lines.first().ok_or_else(source_invalid)?;
    let allocations: Vec<serde_json::Value> = line
        .allocations
        .iter()
        .map(|allocation| {
            let mut row = serde_json::json!({
                "manufacturedDate": allocation.manufactured_date,
                "expiryDate": allocation.expiry_date,
                "countedQuantity": allocation.counted_quantity,
            });
            let object = row.as_object_mut().expect("object literal");
            if let Some(value) = &allocation.lot_id {
                object.insert("lotId".into(), value.clone().into());
            }
            if let Some(value) = &allocation.lot_code {
                object.insert("lotCode".into(), value.clone().into());
            }
            if let Some(value) = &allocation.serial_number {
                object.insert("serialNumber".into(), value.clone().into());
            }
            if let Some(value) = &allocation.unit_cost {
                object.insert("unitCost".into(), value.clone().into());
            }
            row
        })
        .collect();
    let mut line_value = serde_json::json!({
        "productId": line.product_id,
        "countedQuantity": line.counted_quantity,
        "allocations": allocations,
    });
    if let Some(value) = &line.unit_cost {
        line_value
            .as_object_mut()
            .expect("object literal")
            .insert("unitCost".into(), value.clone().into());
    }
    Ok(SeedInput {
        context_key: input.context_key.clone(),
        warehouse_id: input.warehouse_id.clone(),
        product_id: line.product_id.clone(),
        count_date: input.count_date.clone(),
        input: serde_json::json!({
            "warehouseId": input.warehouse_id,
            "countDate": input.count_date,
            "reason": input.reason,
            "lines": [line_value],
        }),
    })
}

fn value_str(value: &serde_json::Value, key: &str) -> Result<String, BusinessError> {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
        .ok_or_else(source_invalid)
}

fn value_opt_str(value: &serde_json::Value, key: &str) -> Result<Option<String>, BusinessError> {
    match value.get(key) {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(source_invalid()),
    }
}

fn value_bool(value: &serde_json::Value, key: &str) -> Result<bool, BusinessError> {
    value
        .get(key)
        .and_then(serde_json::Value::as_bool)
        .ok_or_else(source_invalid)
}

fn value_i64(value: &serde_json::Value, key: &str) -> Result<i64, BusinessError> {
    value
        .get(key)
        .and_then(serde_json::Value::as_i64)
        .ok_or_else(source_invalid)
}

fn map_record(value: &serde_json::Value) -> Result<PosRecord, BusinessError> {
    // `sourceKind` in the producer Value is the Sales literal
    // (inventory `shape_record_kind` ignores its parameter);
    // `Record::value()` re-stamps the POS kind, so it is dropped here.
    let lots = value
        .get("lots")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(source_invalid)?;
    let decisions = value
        .get("decisions")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(source_invalid)?;
    Ok(PosRecord {
        id: value_str(value, "id")?,
        number: value_str(value, "number")?,
        status: value_str(value, "status")?,
        version: value_i64(value, "version")?,
        count_date: value_str(value, "countDate")?,
        reason: value_str(value, "reason")?,
        warehouse_id: value_str(value, "warehouseId")?,
        warehouse_name: value_str(value, "warehouseName")?,
        product_id: value_str(value, "productId")?,
        sku: value_str(value, "sku")?,
        product_name: value_str(value, "productName")?,
        unit: value_str(value, "unit")?,
        tracking_mode: value_str(value, "trackingMode")?,
        counted_quantity: value_str(value, "countedQuantity")?,
        counted_value: value_str(value, "countedValue")?,
        unit_cost: value_opt_str(value, "unitCost")?,
        lots: lots
            .iter()
            .map(|lot| {
                Ok(LotLine {
                    lot_code: value_opt_str(lot, "lotCode")?,
                    serial_number: value_opt_str(lot, "serialNumber")?,
                    manufactured_date: value_opt_str(lot, "manufacturedDate")?,
                    expiry_date: value_opt_str(lot, "expiryDate")?,
                    counted_quantity: value_str(lot, "countedQuantity")?,
                    unit_cost: value_opt_str(lot, "unitCost")?,
                })
            })
            .collect::<Result<Vec<_>, _>>()?,
        journal_id: value_opt_str(value, "journalId")?,
        can_submit: value_bool(value, "canSubmit")?,
        can_approve: value_bool(value, "canApprove")?,
        can_post: value_bool(value, "canPost")?,
        can_reject: value_bool(value, "canReject")?,
        can_cancel: value_bool(value, "canCancel")?,
        decisions: decisions
            .iter()
            .map(|decision| {
                Ok(DecisionLine {
                    action: value_str(decision, "action")?,
                    reason: value_opt_str(decision, "reason")?,
                    actor_name: value_str(decision, "actorName")?,
                    created_at: value_i64(decision, "createdAt")?,
                })
            })
            .collect::<Result<Vec<_>, _>>()?,
    })
}

fn map_unavailable(value: &serde_json::Value) -> Result<Option<Unavailable>, BusinessError> {
    match value.get("unavailableReason") {
        None | Some(serde_json::Value::Null) => Ok(None),
        Some(serde_json::Value::String(text)) => Ok(Some(match text.as_str() {
            "purchase-required" => Unavailable::PurchaseRequired,
            "stock-authority-required" => Unavailable::StockAuthorityRequired,
            "selection-required" => Unavailable::SelectionRequired,
            "selection-unavailable" => Unavailable::SelectionUnavailable,
            "variance-account-required" => Unavailable::VarianceAccountRequired,
            "period-required" => Unavailable::PeriodRequired,
            "prior-stock-history" => Unavailable::PriorStockHistory,
            "pos-posting-required" => Unavailable::PosPostingRequired,
            "pos-accounting-required" => Unavailable::PosAccountingRequired,
            "schema-required" => Unavailable::SchemaRequired,
            _ => return Err(source_invalid()),
        })),
        Some(_) => Err(source_invalid()),
    }
}

/// Map the inventory POS workspace `Value` onto the POS domain `View`.
fn map_view(value: serde_json::Value) -> Result<View, BusinessError> {
    let readiness = value.get("readiness").ok_or_else(source_invalid)?;
    let selection = value.get("selection").ok_or_else(source_invalid)?;
    let warehouses = value
        .get("warehouses")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(source_invalid)?;
    let branches = value
        .get("branches")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(source_invalid)?;
    let products = value
        .get("products")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(source_invalid)?;
    Ok(View {
        company_id: value_str(&value, "companyId")?,
        available: value_bool(&value, "available")?,
        currency: value_opt_str(&value, "currency")?,
        document_currency: value_opt_str(&value, "documentCurrency")?,
        context_key: value_opt_str(&value, "contextKey")?,
        unavailable_reason: map_unavailable(&value)?,
        can_prepare: value_bool(&value, "canPrepare")?,
        can_create_warehouse: value_bool(&value, "canCreateWarehouse")?,
        can_create_product: value_bool(&value, "canCreateProduct")?,
        selection: SelectionView {
            warehouse_id: value_opt_str(selection, "warehouseId")?,
            product_id: value_opt_str(selection, "productId")?,
            count_date: value_opt_str(selection, "countDate")?,
        },
        readiness: Readiness {
            schema_available: value_bool(readiness, "schemaAvailable")?,
            posting_configured: value_bool(readiness, "postingConfigured")?,
            accounting_approved: value_bool(readiness, "accountingApproved")?,
            variance_account_available: value_bool(readiness, "varianceAccountAvailable")?,
            posting_period_available: value_bool(readiness, "postingPeriodAvailable")?,
        },
        warehouses: warehouses
            .iter()
            .map(|row| {
                Ok(WarehouseChoice {
                    id: value_str(row, "id")?,
                    name: value_str(row, "name")?,
                    branch_id: value_str(row, "branchId")?,
                })
            })
            .collect::<Result<Vec<_>, _>>()?,
        branches: branches
            .iter()
            .map(|row| {
                Ok(BranchChoice {
                    id: value_str(row, "id")?,
                    name: value_str(row, "name")?,
                })
            })
            .collect::<Result<Vec<_>, _>>()?,
        products: products
            .iter()
            .map(|row| {
                Ok(ProductChoice {
                    id: value_str(row, "id")?,
                    sku: value_str(row, "sku")?,
                    name: value_str(row, "name")?,
                    unit: value_str(row, "unit")?,
                    tracking_mode: value_str(row, "trackingMode")?,
                })
            })
            .collect::<Result<Vec<_>, _>>()?,
        record: match value.get("record") {
            None | Some(serde_json::Value::Null) => None,
            Some(record) => Some(map_record(record)?),
        },
    })
}

fn count_receipt(value: &serde_json::Value) -> Result<CountReceipt, BusinessError> {
    Ok(CountReceipt {
        id: value
            .get("id")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .ok_or_else(receipt_invalid)?,
        status: value
            .get("status")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .ok_or_else(receipt_invalid)?,
        version: value
            .get("version")
            .and_then(serde_json::Value::as_i64)
            .ok_or_else(receipt_invalid)?,
    })
}

fn flow_receipt(value: &serde_json::Value) -> Result<FlowAssignReceipt, BusinessError> {
    Ok(FlowAssignReceipt {
        id: value
            .get("id")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .ok_or_else(receipt_invalid)?,
        version: value
            .get("version")
            .and_then(serde_json::Value::as_i64)
            .ok_or_else(receipt_invalid)?,
    })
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

/// One backend per (Holding, Company) — POS router targets key by
/// `(host, holding_slug, x-erpx-context-company)`; `commands` is the
/// same generic create the Sales seed chain uses (no second config).
pub struct PosInitialStockBackend<C> {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub company: CompanyId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<C>,
    pub commands: Arc<InventoryCountCommand<C>>,
}

impl<C: Clock + Send + Sync + 'static> PosInitialStockBackend<C> {
    fn proof_and_workspace(
        &self,
        headers: &HeaderMap,
        check_origin: bool,
    ) -> Result<(DeviceProof, CapturedHoldingMutation), BusinessError> {
        use erpx_identity_access_server::public::account_inbound_http::unique_request_header;
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing());
        }
        // Origin enforced on POST paths only (router checks POST;
        // TS POS GET ignores Origin) — lead decision V9, [140].
        if check_origin
            && unique_request_header(headers, "origin")?
            .is_some_and(|value| value != inbound.expected_origin())
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let (branch, department) = self.scopes.slugs(headers)?.clone();
        let captured = CapturedHoldingMutation::capture(headers, branch, department);
        Ok((inbound.into_proof(), captured))
    }

    async fn execute_read(
        &self,
        host: &str,
        headers: &HeaderMap,
        op: ReadOp,
    ) -> Result<serde_json::Value, BusinessError> {
        let (proof, captured) = self.proof_and_workspace(headers, false)?;
        let company = self.company.clone();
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
                PosReadSources,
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
                        let flow_port = PosFlowReadPort {
                            current,
                            holding: holding.clone(),
                            catalogue: catalogue.clone(),
                            now,
                        };
                        match &op {
                            ReadOp::Workspace(selection) => {
                                read_pos_initial_physical_workspace_pg(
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
                                read_pos_initial_physical_flow_pg(
                                    connection, &actor, count_id, now, &facts, &marked,
                                    &flow_port,
                                )
                                .await
                            }
                            ReadOp::SeedCapture(input, key) => {
                                capture_pos_initial_physical_seed_pg(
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

    /// Seed chain: POS capture in one read unit, then the generic
    /// create (POS seed kind) in a second unit with a fresh proof
    /// parse — the retained two-request TS semantics.
    async fn seed_chain(
        &self,
        host: &str,
        headers: &HeaderMap,
        key: &str,
        input: SeedInput,
    ) -> Result<CountReceipt, BusinessError> {
        let captured = self
            .execute_read(host, headers, ReadOp::SeedCapture(input, key.to_owned()))
            .await?;
        let chained = chain_seed_capture(MarkedCountKind::Pos, &captured, key)?;
        let seed_value = captured
            .get("seed")
            .cloned()
            .ok_or_else(seed_proof_invalid)?;
        let seed_input: CountSeedInput =
            serde_json::from_value(seed_value).map_err(|_| seed_proof_invalid())?;
        let (proof, captured_mutation) = self.proof_and_workspace(headers, true)?;
        let body_input = captured
            .get("input")
            .cloned()
            .ok_or_else(seed_proof_invalid)?;
        let wire = CommandJson::from_serializable(&body_input)?;
        let outcome = self
            .commands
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
            serde_json::from_str(outcome.as_str()).map_err(|_| receipt_invalid())?;
        require_seed_receipt(&data, key)?;
        count_receipt(&data)
    }

    async fn execute_transition(
        &self,
        host: &str,
        headers: &HeaderMap,
        id: String,
        action: PosAction,
        input: PosActionInput,
        key: String,
    ) -> Result<CountReceipt, BusinessError> {
        let (proof, captured) = self.proof_and_workspace(headers, true)?;
        let company_text = self.company.as_str().to_owned();
        let mapped_action = count_action(action);
        let permission = action_permission(mapped_action).to_owned();
        let operation = action_operation(mapped_action);
        let holding = self.holding.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        let value = self
            .authorizer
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
                PosCommandSources,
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
                        let port = PosTransitionPortImpl {
                            current,
                            company: CompanyId::new(&actor.company_id)?,
                            clock: clock.clone(),
                            action: mapped_action,
                            input: CountActionInput {
                                expected_version: input.expected_version,
                                attachment_set_ids: input.attachment_set_ids.clone(),
                                reason: input.reason.clone(),
                            },
                        };
                        transition_pos_initial_physical_pg(
                            connection, &actor, &id, action, &input, &key, now, &facts, &port,
                        )
                        .await
                    })
                },
            )
            .await
            .map_err(business)?;
        count_receipt(&value)
    }

    async fn execute_assign(
        &self,
        host: &str,
        headers: &HeaderMap,
        id: String,
        input: PosFlowInput,
        key: String,
    ) -> Result<FlowAssignReceipt, BusinessError> {
        let (proof, captured) = self.proof_and_workspace(headers, true)?;
        let company_text = self.company.as_str().to_owned();
        let holding = self.holding.clone();
        let catalogue = self.catalogue.clone();
        let clock = self.clock.clone();
        let value = self
            .authorizer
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
                PosCommandSources,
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
                        let port = PosFlowPortImpl {
                            current,
                            clock: clock.clone(),
                            holding: holding.clone(),
                            catalogue: catalogue.clone(),
                        };
                        assign_pos_initial_physical_flow_pg(
                            connection, &actor, &id, &input, &key, now, &facts, &port,
                        )
                        .await
                    })
                },
            )
            .await
            .map_err(business)?;
        flow_receipt(&value)
    }
}

impl<C: Clock + Send + Sync + 'static> PosInitialStockHttpBackend for PosInitialStockBackend<C> {
    fn company_id(&self) -> &str {
        self.company.as_str()
    }

    fn workspace<'a>(
        &'a self,
        request: WorkspaceRequest<'a>,
    ) -> InitialStockHttpFuture<'a, View> {
        Box::pin(async move {
            let selection = request.selection;
            let value = self
                .execute_read(
                    request.host,
                    request.headers,
                    ReadOp::Workspace(InitialSelection {
                        count_id: selection.count_id.clone(),
                        warehouse_id: selection.warehouse_id.clone(),
                        product_id: selection.product_id.clone(),
                        count_date: selection.count_date.clone(),
                    }),
                )
                .await?;
            map_view(value)
        })
    }

    fn flow<'a>(
        &'a self,
        request: FlowRequest<'a>,
    ) -> InitialStockHttpFuture<'a, serde_json::Value> {
        Box::pin(async move {
            self.execute_read(
                request.host,
                request.headers,
                ReadOp::Flow(request.count_id.to_owned()),
            )
            .await
        })
    }

    fn create<'a>(
        &'a self,
        request: CreateRequest<'a>,
    ) -> InitialStockHttpFuture<'a, CountReceipt> {
        Box::pin(async move {
            let input = seed_input_from_create(request.input)?;
            self.seed_chain(request.host, request.headers, request.key, input)
                .await
        })
    }

    fn assign_flow<'a>(
        &'a self,
        request: AssignFlowRequest<'a>,
    ) -> InitialStockHttpFuture<'a, FlowAssignReceipt> {
        Box::pin(async move {
            self.execute_assign(
                request.host,
                request.headers,
                request.count_id.to_owned(),
                request.input.clone(),
                request.key.to_owned(),
            )
            .await
        })
    }

    fn transition<'a>(
        &'a self,
        request: TransitionRequest<'a>,
    ) -> InitialStockHttpFuture<'a, CountReceipt> {
        Box::pin(async move {
            self.execute_transition(
                request.host,
                request.headers,
                request.count_id.to_owned(),
                request.action,
                request.input.clone(),
                request.key.to_owned(),
            )
            .await
        })
    }
}









