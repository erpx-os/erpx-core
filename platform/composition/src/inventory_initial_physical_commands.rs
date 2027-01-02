//! Inventory initial-physical stock-count command backend: account
//! proof, Holding/company selection and the retained authorizer unit
//! per request, then the owner-local
//! `transition_initial_physical_pg` / `assign_initial_physical_flow_pg`
//! orchestration on the caller's connection (D1 verdict A: the Finance
//! proof guard runs inside the owner function, before the port; the
//! generic transition is never bound directly).
//!
//! The transition port delegates to the generic count ledger machinery
//! through the `pub(crate)` on-connection helpers added to
//! `inventory_count_commands.rs` by `apply.py` (same Authority /
//! TransitionEffects, no fork). The flow port is a sales adaptation of
//! the service assignment ledger shape minus the field-service fence
//! (prep step 2c). Draft prepared in lane `r10w27-stockback`.

use crate::finance_journal_actor::command_actor;
use crate::http_scope::BusinessScopeSlugs;
use crate::inventory_count_commands::{
    InitialTransitionArgs, execute_initial_count_transition_on_connection,
    initial_count_transition_replayed,
};
use crate::inventory_initial_physical_reads::{
    FlowParticipants, InitialPurchasedAccess, flow_company_admin, flow_participants,
    flow_purchase_allowed, initial_actor, load_flow_record,
};
use axum::http::HeaderMap;
use erpx_collaboration_server::public::service_count_flow_notification::{
    CountFlowNotificationFacts, PgCountFlowNotificationSource, RetainedCountFlowNotification,
    prepare_count_flow_notification,
};
use erpx_commercial_server::public::purchases::CommercialCatalogue;
use erpx_files_server::public::business_evidence::lock_business_evidence_sources;
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
};
use erpx_inventory_server::public::counts::{
    lock_count_sources, lock_count_transition_guard_sources,
};
use erpx_inventory_server::public::marked_count_authority::{
    MarkedCountKind, PgMarkedCountAuthorityPort,
};
use erpx_inventory_server::public::native_initial_physical_commands::{
    AssignCtx, CountActionInput, FlowAssignInput, InitialActionHttpFuture,
    InitialActionHttpRequest, InitialCommandFlowPort, InitialCommandTransitionPort,
    InitialFlowAssignHttpRequest, InventoryInitialPhysicalCommandHttpBackend, TransitionCtx,
    action_operation, action_permission, assign_initial_physical_flow_pg,
    transition_initial_physical_pg,
    unavailable as command_unavailable,
};
use erpx_inventory_server::public::native_initial_physical_reads::{
    InitialPhysicalActor, PgInitialPhysicalSourcePort,
};
use erpx_inventory_server::public::service_initial_physical_count::CountAction;
use erpx_people_payroll_server::public::service_count_flow_people::read_service_count_member_names;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CompanyId, FailureKind, HoldingId, IdentifierSource, RecordId,
    TimestampMillis,
};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandDisposition, CommandEventScope, CommandField, CommandJson,
    PgCommandAuthority, PgCommandLedger, PgOwnerCommandEffects, WorkflowOutput, WorkflowRequest,
};
use erpx_workflow_server::public::service_count_command_evidence::{
    CountCommandClock, CountCommandGeneratedIds, PlannedCountCommandEvidence,
    RetainedCountCommandEvidence, plan_count_command_evidence,
};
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
        PgTransactionError::Persistence(_) => command_unavailable(),
    }
}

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

#[derive(Clone)]
pub(crate) struct InitialCommandSources;

impl HoldingWorkSourcePreparation for InitialCommandSources {
    fn prepare<'c>(
        &'c self,
        connection: &'c mut PgConnection,
    ) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            // Ordered fences (generic transition pattern + flow sources).
            erpx_commercial_server::public::purchases::lock_commercial_authority_sources(
                connection,
            )
            .await?;
            lock_count_sources(connection).await?;
            lock_count_transition_guard_sources(connection).await?;
            sqlx::query(
                "LOCK TABLE finance_journals,finance_journal_lines,finance_periods,\
                 finance_accounts,finance_charts IN SHARE ROW EXCLUSIVE MODE",
            )
            .execute(&mut *connection)
            .await?;
            lock_business_evidence_sources(connection).await?;
            lock_stock_count_flow_sources(connection).await?;
            Ok(())
        })
    }
}

/// Transition port: replay probe + ledger execute through the generic
/// count machinery on the caller's connection. The owner unit has
/// already run the marked/Finance guards before `transition` is
/// called; this port never re-runs them and never classifies service
/// writers (marked-initial gate excludes them).
struct InitialTransitionPortImpl<'a, C> {
    current: &'a AuthorizedWorkContext,
    company: CompanyId,
    clock: Arc<C>,
    action: CountAction,
    input: CountActionInput,
}

impl<C: Clock + Sync + Send> InitialCommandTransitionPort for InitialTransitionPortImpl<'_, C> {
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
            initial_count_transition_replayed(InitialTransitionArgs {
                connection,
                current: self.current,
                company: self.company.clone(),
                clock: self.clock.as_ref(),
                key,
                id: count_id,
                action: self.action,
                input: &self.input,
            })
            .await
        })
    }

    fn transition<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        _actor: &'a InitialPhysicalActor,
        count_id: &'a str,
        action: CountAction,
        input: &'a CountActionInput,
        key: &'a str,
    ) -> PgWorkFuture<'a, serde_json::Value, BusinessError> {
        Box::pin(async move {
            let outcome = execute_initial_count_transition_on_connection(InitialTransitionArgs {
                connection,
                current: self.current,
                company: self.company.clone(),
                clock: self.clock.as_ref(),
                key,
                id: count_id,
                action,
                input,
            })
            .await?;
            serde_json::from_str(outcome.as_str())
                .map_err(|_| PgTransactionError::Business(command_unavailable()))
        })
    }
}

/// Flow-assignment owner state for the sales ledger unit: the prepared
/// record/participants snapshots rechecked before and after the
/// witness apply (service `AssignmentOwner` shape minus the service
/// record source, module fence and purchase capture).
struct FlowAssignOwner<'a> {
    current: &'a AuthorizedWorkContext,
    actor: InitialPhysicalActor,
    record: StockCountFlowRecord,
    basis_before: StockCountFlowBasis,
    participants_before: FlowParticipants,
    plan: StockCountFlowAssignmentWitness,
    names: Vec<(String, String)>,
    now: i64,
    applied: std::sync::OnceLock<()>,
    notification: std::sync::OnceLock<RetainedCountFlowNotification>,
    evidence: std::sync::OnceLock<PlannedCountCommandEvidence>,
    retained: std::sync::OnceLock<RetainedCountCommandEvidence>,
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
                .await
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
        Ok(command_actor(self.owner.current)?)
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
            // Exact replay was already purpose-checked by the owner unit;
            // the before-snapshot must still be current.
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
                branch_id: CommandField::Value(record.branch_id.clone()),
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

/// Flow port: retained replay probe (`RD_COMMAND_REPLAY` binds) plus
/// the sales `flow.assign` ledger unit above.
struct InitialFlowPortImpl<'a, C> {
    kind: MarkedCountKind,
    current: &'a AuthorizedWorkContext,
    clock: Arc<C>,
    holding: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
}

impl<C: Clock + Sync + Send> InitialCommandFlowPort for InitialFlowPortImpl<'_, C> {
    fn replay_exists<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a InitialPhysicalActor,
        _count_id: &'a str,
        key: &'a str,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            // Retained `commandReplayExists(key, operation, user, company)`
            // probe (RD_COMMAND_REPLAY); record id is not a probe bind.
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
            let allowed = flow_purchase_allowed(
                self.kind,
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
                std::slice::from_ref(&actor.user_id),
            )
            .await?;
            let actor_name = names
                .first()
                .map(|(_, name)| name.as_str())
                .unwrap_or(actor.user_id.as_str())
                .to_owned();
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
                    actor_name: &actor_name,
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
                applied: std::sync::OnceLock::new(),
                notification: std::sync::OnceLock::new(),
                evidence: std::sync::OnceLock::new(),
                retained: std::sync::OnceLock::new(),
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
                CompanyId::new(&record.company_id).map_err(PgTransactionError::Business)?,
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

/// One backend per Holding (owner router keys by `(host, slug)`).
pub struct InventoryInitialPhysicalCommandBackend<C> {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub companies: Vec<CompanyId>,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> InventoryInitialPhysicalCommandBackend<C> {
    /// Same header-hint rule as `InventoryCountReadService::resolve_company`.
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

    pub(crate) fn proof_and_workspace(
        &self,
        headers: &HeaderMap,
    ) -> Result<(DeviceProof, CapturedHoldingMutation, CompanyId), BusinessError> {
        let company = self.resolve_company(headers)?;
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
            return Err(missing());
        }
        if unique_request_header(headers, "origin")?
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
        Ok((inbound.into_proof(), captured, company))
    }

    pub(crate) async fn execute_transition(
        &self,
        kind: MarkedCountKind,
        host: &str,
        headers: &HeaderMap,
        id: String,
        action: CountAction,
        input: CountActionInput,
        key: String,
    ) -> Result<serde_json::Value, BusinessError> {
        let (proof, captured, company) = self.proof_and_workspace(headers)?;
        let company_text = company.as_str().to_owned();
        let permission = action_permission(action).to_owned();
        let operation = action_operation(action);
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
                InitialCommandSources,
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
                                "Use a Company or Branch inventory assignment.",
                            )
                            .into());
                        }
                        current.require_permission(&permission)?;
                        let now: TimestampMillis = clock.now();
                        let facts = InitialPurchasedAccess {
                            holding: holding.clone(),
                            catalogue: catalogue.clone(),
                        };
                        let marked = PgMarkedCountAuthorityPort::new();
                        let sources = PgInitialPhysicalSourcePort::new();
                        let port = InitialTransitionPortImpl {
                            current,
                            company: CompanyId::new(&actor.company_id)?,
                            clock: clock.clone(),
                            action,
                            input: input.clone(),
                        };
                        transition_initial_physical_pg(
                            connection,
                            &actor,
                            &id,
                            action,
                            &input,
                            TransitionCtx {
                                kind,
                                key: &key,
                                now,
                                facts: &facts,
                                authority: &marked,
                                sources: &sources,
                                transitions: &port,
                            },
                        )
                        .await
                    })
                },
            )
            .await
            .map_err(business)
    }

    pub(crate) async fn execute_assign(
        &self,
        kind: MarkedCountKind,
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
                InitialCommandSources,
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
                                "Use a Company or Branch inventory assignment.",
                            )
                            .into());
                        }
                        let now: TimestampMillis = clock.now();
                        let facts = InitialPurchasedAccess {
                            holding: holding.clone(),
                            catalogue: catalogue.clone(),
                        };
                        let marked = PgMarkedCountAuthorityPort::new();
                        let port = InitialFlowPortImpl {
                            kind,
                            current,
                            clock: clock.clone(),
                            holding: holding.clone(),
                            catalogue: catalogue.clone(),
                        };
                        assign_initial_physical_flow_pg(
                            connection,
                            &actor,
                            &id,
                            &input,
                            AssignCtx {
                                kind,
                                key: &key,
                                now,
                                facts: &facts,
                                authority: &marked,
                                flows: &port,
                            },
                        )
                        .await
                    })
                },
            )
            .await
            .map_err(business)
    }
}

#[cfg(feature = "private-field-api")]
impl<C: Clock + Send + Sync + 'static> InventoryInitialPhysicalCommandBackend<C> {
    /// POS Flow assignment (`assignPosInitialPhysicalStockCountFlow`):
    /// identical unit, purpose derivation and workflow assign as the
    /// inventory Flow assignment.
    pub(crate) async fn pos_assign_flow(
        &self,
        host: &str,
        headers: &HeaderMap,
        id: String,
        input: FlowAssignInput,
        key: String,
    ) -> Result<serde_json::Value, BusinessError> {
        self.execute_assign(MarkedCountKind::Pos, host, headers, id, input, key)
            .await
    }

    /// POS Count transition (`nativeStockCountTransition`): identical
    /// marked/Finance guards and generic transition execute as the
    /// inventory Count transitions.
    pub(crate) async fn pos_transition(
        &self,
        host: &str,
        headers: &HeaderMap,
        id: String,
        action: CountAction,
        input: CountActionInput,
        key: String,
    ) -> Result<serde_json::Value, BusinessError> {
        self.execute_transition(MarkedCountKind::Pos, host, headers, id, action, input, key)
            .await
    }
}

impl<C: Clock + Send + Sync + 'static> InventoryInitialPhysicalCommandHttpBackend
    for InventoryInitialPhysicalCommandBackend<C>
{
    fn assign_flow<'a>(
        &'a self,
        request: &'a InitialFlowAssignHttpRequest<'a>,
    ) -> InitialActionHttpFuture<'a> {
        Box::pin(async move {
            self.execute_assign(
                MarkedCountKind::Initial,
                request.host,
                request.headers,
                request.id.to_owned(),
                request.input.clone(),
                request.key.to_owned(),
            )
            .await
        })
    }

    fn transition<'a>(
        &'a self,
        request: &'a InitialActionHttpRequest<'a>,
    ) -> InitialActionHttpFuture<'a> {
        Box::pin(async move {
            self.execute_transition(
                MarkedCountKind::Initial,
                request.host,
                request.headers,
                request.id.to_owned(),
                request.action,
                request.input.clone(),
                request.key.to_owned(),
            )
            .await
        })
    }
}
