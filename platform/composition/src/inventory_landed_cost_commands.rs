//! Native Inventory landed-cost command composition.
//!
//! Selected Account/Holding context, current Finance authority, Company purchase
//! admission, Inventory receipt/stock/lot effects, the Workflow command ledger
//! and the Finance revaluation journal share one serializable Holding unit.
use crate::finance_journal_actor::{command_actor, finance_actor};
use crate::http_scope::BusinessScopeSlugs;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseInspection, PurchaseRequest, PurchaseWitness, current_package_catalogue,
    lock_commercial_authority_sources,
};
use erpx_finance_server::public::{
    FinanceActor, FinanceCollation, JournalAuthority, JournalDraft, JournalError, JournalStatus,
    PgJournalPreparation, PgJournalStore, embedded_currency_rules, prepare_journal,
};
use erpx_identity_access_server::public::{
    AccountPolicy, DeviceProof, RequestAudience,
    account_inbound_http::{parse_inbound_account_request, unique_request_header},
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    work_context::HoldingWorkspaceRequest,
};
use erpx_inventory_server::public::landed_costs::{
    LandedCostAction, LandedCostActionInput, LandedCostCreateInput, LandedCostCreatePlan,
    LandedCostTransitionPlan, apply_landed_cost_create, apply_landed_cost_transition,
    landed_cost_credit_account, lock_landed_cost_sources, plan_create, plan_transition,
    read_landed_cost_create_source, read_landed_cost_transition_source,
};
use erpx_inventory_server::public::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryPurchaseAccessPort, InventoryPurchasedAccess,
};
use erpx_inventory_server::public::native_landed_cost_detail::{
    InventoryLandedCostDetailHttpBackend, LandedCostDetailActor, LandedCostDetailHttpFuture,
    LandedCostDetailHttpRequest, not_found as landed_cost_not_found,
    read_landed_cost_detail_pg, unavailable as landed_cost_unavailable,
};
use erpx_inventory_server::public::native_landed_options::{
    InventoryLandedOptionsHttpBackend, LandedForOrderHttpFuture, LandedForOrderHttpRequest,
    LandedOptionsActor, LandedOptionsHttpFuture, LandedOptionsHttpRequest,
    PgLandedOptionsFinancePort, read_landed_cost_options_pg, read_landed_costs_for_order_pg,
    unavailable as landed_options_unavailable,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId, IdentifierSource, RecordId,
    TimestampMillis,
};
use erpx_workflow_server::public::commands::{
    CommandActor, CommandDisposition, CommandJson, PgCommandAuthority, PgCommandLedger,
    PgOwnerCommandEffects, WorkflowOutput, WorkflowRequest,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use std::collections::BTreeMap;
use std::sync::Arc;

type Error = PgTransactionError<BusinessError>;

const CAPABILITIES: [&str; 3] = [
    "supply.advanced-inventory",
    "supply.receiving",
    "supply.stock",
];
const FINANCE_CAPABILITY: &str = "finance.inventory-valuation";

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "LANDED_COST_STATUS_INVALID",
        "The landed cost changed. Reload it before reviewing.",
    )
}

fn number(record: &str) -> String {
    let digest = Sha256::digest(record.as_bytes());
    let hex: String = digest
        .iter()
        .take(10)
        .map(|byte| format!("{byte:02X}"))
        .collect();
    format!("LC-{hex}")
}

#[derive(Clone, Debug)]
enum LandedCostWrite {
    Create(LandedCostCreateInput),
    Transition(String, LandedCostAction, LandedCostActionInput),
}

impl LandedCostWrite {
    fn operation(&self) -> String {
        match self {
            Self::Create(_) => "inventory.landed_cost.create".into(),
            Self::Transition(_, action, _) => action.operation(),
        }
    }

    fn permission(&self) -> &'static str {
        match self {
            Self::Create(_) => "finance.write",
            Self::Transition(_, LandedCostAction::Cancel, _) => "finance.write",
            Self::Transition(..) => "finance.approve",
        }
    }

    fn purpose(&self) -> CapabilityPurpose {
        match self {
            Self::Create(_) => CapabilityPurpose::NewWork,
            _ => CapabilityPurpose::SettleExisting,
        }
    }

    fn financial(&self) -> bool {
        matches!(self, Self::Transition(_, LandedCostAction::Post, _))
    }

    fn record_id(&self, key: &str) -> String {
        match self {
            Self::Create(_) => format!("landed-{key}"),
            Self::Transition(id, _, _) => id.clone(),
        }
    }
}

#[derive(Clone)]
pub struct InventoryLandedCostCommand<C> {
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub company: CompanyId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<C>,
}

#[derive(Serialize)]
struct LandedCostCreateResult {
    id: String,
    status: String,
    version: i64,
}

#[derive(Serialize)]
struct LandedCostResult {
    id: String,
    status: String,
    version: i64,
    #[serde(rename = "journalId")]
    journal_id: Option<String>,
}

impl<C: Clock + Send + Sync + 'static> InventoryLandedCostCommand<C> {
    pub async fn create<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
        input: LandedCostCreateInput,
        wire: CommandJson,
        key: CommandKey,
    ) -> Result<CommandJson, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        self.run(
            host,
            proof,
            workspace,
            LandedCostWrite::Create(input),
            wire,
            key,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn transition<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
        id: String,
        action: LandedCostAction,
        input: LandedCostActionInput,
        wire: CommandJson,
        key: CommandKey,
    ) -> Result<CommandJson, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        self.run(
            host,
            proof,
            workspace,
            LandedCostWrite::Transition(id, action, input),
            wire,
            key,
        )
        .await
    }

    async fn run<Input>(
        &self,
        host: &str,
        proof: DeviceProof,
        workspace: Input,
        write: LandedCostWrite,
        wire: CommandJson,
        key: CommandKey,
    ) -> Result<CommandJson, Error>
    where
        Input: FnOnce() -> Result<HoldingWorkspaceRequest, BusinessError> + Send + 'static,
    {
        let record = write.record_id(key.as_str());
        let expected_company = self.company.clone();
        let company = self.company.clone();
        let clock = self.clock.clone();
        let operation = write.operation();
        let permission = write.permission().to_owned();
        let purpose = write.purpose();
        let financial = write.financial();
        let request = WorkflowRequest {
            key: key.as_str().to_owned(),
            operation: operation.clone(),
            record_id: record,
            input: wire,
        };
        self.authorizer
            .execute_with_sources(
                host,
                proof,
                workspace()?,
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::AnyOf(vec![
                        permission.clone(),
                        "finance.read".into(),
                    ]),
                    module: Some("inventory".into()),
                    destination: operation,
                    api: true,
                },
                LandedCostSources,
                move |c, current| {
                    let expected_company = expected_company.clone();
                    let company = company.clone();
                    let clock = clock.clone();
                    let write = write.clone();
                    let request = request.clone();
                    let permission = permission.clone();
                    let purpose = purpose;
                    Box::pin(async move {
                        if current.selection().workspace().company_id != expected_company {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "FINANCE_SCOPE_REQUIRED",
                                "Use a Branch or Company Finance assignment.",
                            )
                            .into());
                        }
                        if current.selection().workspace().department_id.is_some() {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "FINANCE_SCOPE_REQUIRED",
                                "Use a Branch or Company Finance assignment.",
                            )
                            .into());
                        }
                        current.require_permission(&permission)?;
                        current.require_permission("finance.read")?;
                        let mut authority = Authority {
                            current,
                            request: &request,
                            clock: clock.as_ref(),
                            catalogue: current_package_catalogue()?,
                            purchase: None,
                            permission: &permission,
                            purpose,
                            financial,
                        };
                        let mut effects = Effects {
                            current,
                            company: &company,
                            clock: clock.as_ref(),
                            request: &request,
                            write: &write,
                            prepared: None,
                            journal: None,
                            journal_id: None,
                        };
                        let mut ids = Ids;
                        let outcome = PgCommandLedger::new(
                            company.clone(),
                            c,
                            &mut authority,
                            clock.as_ref(),
                            &mut ids,
                        )
                        .execute(&request, &mut effects)
                        .await?;
                        Ok(outcome.result)
                    })
                },
            )
            .await
    }
}

#[derive(Clone)]
struct LandedCostSources;

impl HoldingWorkSourcePreparation for LandedCostSources {
    fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
        Box::pin(async move {
            lock_commercial_authority_sources(c).await?;
            lock_landed_cost_sources(c).await?;
            sqlx::query(
                "LOCK TABLE finance_journals,finance_journal_lines,finance_periods,\
                 finance_accounts,finance_charts IN SHARE ROW EXCLUSIVE MODE",
            )
            .execute(&mut *c)
            .await?;
            Ok(())
        })
    }
}

struct Authority<'a, C> {
    current: &'a AuthorizedWorkContext,
    request: &'a WorkflowRequest,
    clock: &'a C,
    catalogue: CommercialCatalogue,
    purchase: Option<PurchaseWitness>,
    permission: &'a str,
    purpose: CapabilityPurpose,
    financial: bool,
}

impl<C: Clock + Sync> PgCommandAuthority for Authority<'_, C> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        HoldingWorkSourcePreparation::prepare(&LandedCostSources, c).await
    }

    async fn authorize(
        &mut self,
        _: &mut PgConnection,
        r: &WorkflowRequest,
    ) -> Result<CommandActor, Error> {
        if r.key != self.request.key
            || r.operation != self.request.operation
            || r.record_id != self.request.record_id
            || r.input.as_str() != self.request.input.as_str()
        {
            return Err(changed().into());
        }
        Ok(command_actor(self.current)?)
    }

    async fn verify_command(
        &mut self,
        c: &mut PgConnection,
        actor: &CommandActor,
        _: &WorkflowRequest,
        disposition: CommandDisposition,
    ) -> Result<(), Error> {
        self.current.require_permission(self.permission)?;
        if &command_actor(self.current)? != actor {
            return Err(changed().into());
        }
        let purpose = match disposition {
            CommandDisposition::Replay => CapabilityPurpose::History,
            CommandDisposition::Execute => self.purpose,
        };
        let mut capabilities: Vec<String> = CAPABILITIES
            .iter()
            .map(|value| (*value).to_owned())
            .collect();
        if self.financial {
            capabilities.push(FINANCE_CAPABILITY.to_owned());
        }
        let mut reader = PgCompanyPurchaseReader::new(
            self.current.holding_id().clone(),
            actor.company_id.clone(),
            c,
            &self.catalogue,
        );
        if let Some(witness) = &self.purchase {
            reader
                .revalidate(witness, self.clock.now())
                .await?
                .require_allowed()?;
        } else {
            self.purchase = Some(
                reader
                    .inspect(
                        &PurchaseRequest {
                            capabilities,
                            purpose,
                            mode: PackageEnforcementMode::Enforced,
                        },
                        self.clock.now(),
                    )
                    .await?
                    .require_allowed()?
                    .clone(),
            );
        }
        Ok(())
    }
}

struct BoundJournal {
    actor: FinanceActor,
    draft: JournalDraft,
}

impl JournalAuthority for BoundJournal {
    type Error = PgTransactionError<JournalError>;

    async fn authorize(
        &mut self,
        actor: &FinanceActor,
        draft: &JournalDraft,
    ) -> Result<(), Self::Error> {
        let lines = draft.lines.len() == self.draft.lines.len()
            && draft.lines.iter().zip(&self.draft.lines).all(|(a, b)| {
                a.account_id == b.account_id
                    && a.debit == b.debit
                    && a.credit == b.credit
                    && a.description == b.description
                    && a.dimensions == b.dimensions
            });
        if actor != &self.actor
            || !lines
            || draft.chart_id != self.draft.chart_id
            || draft.period_id != self.draft.period_id
            || draft.entry_date != self.draft.entry_date
            || draft.currency != self.draft.currency
            || draft.fx_rate != self.draft.fx_rate
            || draft.memo != self.draft.memo
            || draft.source_type != self.draft.source_type
            || draft.source_id != self.draft.source_id
            || draft.is_opening
        {
            return Err(JournalError {
                kind: FailureKind::Forbidden,
                code: "LANDED_COST_FINANCE_BINDING_REQUIRED",
                message: "Use the currently authorized landed-cost posting.".into(),
            }
            .into());
        }
        Ok(())
    }
}

fn journal_error(e: PgTransactionError<JournalError>) -> Error {
    match e {
        PgTransactionError::Persistence(e) => PgTransactionError::Persistence(e),
        PgTransactionError::Business(e) => BusinessError::new(
            e.kind,
            e.code,
            "The landed-cost Finance posting is unavailable.",
        )
        .into(),
    }
}

fn decimal_minor(value: i64) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let value = value.abs();
    format!("{sign}{}.{:02}", value / 100, value % 100)
}

enum Prepared {
    Create(LandedCostCreatePlan),
    Transition(LandedCostTransitionPlan),
}

struct Effects<'a, C> {
    current: &'a AuthorizedWorkContext,
    company: &'a CompanyId,
    clock: &'a C,
    request: &'a WorkflowRequest,
    write: &'a LandedCostWrite,
    prepared: Option<Prepared>,
    journal: Option<erpx_finance_server::public::JournalPreparation>,
    journal_id: Option<String>,
}

impl<C: Clock + Sync> PgOwnerCommandEffects for Effects<'_, C> {
    async fn lock_sources(
        &mut self,
        c: &mut PgConnection,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        HoldingWorkSourcePreparation::prepare(&LandedCostSources, c).await
    }

    async fn prepare(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<WorkflowOutput, Error> {
        let actor = self.current.user_id().as_str().to_owned();
        let workspace = self.current.selection().workspace();
        let branch = workspace.branch_id.as_ref().map(|id| id.as_str());
        match self.write {
            LandedCostWrite::Create(input) => {
                let source = read_landed_cost_create_source(
                    c,
                    self.company.as_str(),
                    branch,
                    &input.fulfillment_id,
                )
                .await?;
                let credit = landed_cost_credit_account(
                    c,
                    self.company.as_str(),
                    &source.receipt.chart_id,
                    &input.credit_account_id,
                )
                .await?;
                let source = erpx_inventory_server::public::landed_costs::LandedCostCreateSource {
                    credit_account_exists: credit,
                    ..source
                };
                let record = format!("landed-{}", self.request.key);
                let plan = plan_create(
                    &source,
                    input,
                    self.company.as_str(),
                    &actor,
                    &record,
                    &number(&record),
                )?;
                self.prepared = Some(Prepared::Create(plan.clone()));
                Ok(WorkflowOutput {
                    version: 1,
                    result: CommandJson::from_serializable(&LandedCostCreateResult {
                        id: plan.id,
                        status: "submitted".into(),
                        version: 1,
                    })?,
                    event_scope: None,
                })
            }
            LandedCostWrite::Transition(id, action, input) => {
                let source =
                    read_landed_cost_transition_source(c, self.company.as_str(), branch, id)
                        .await?;
                let period = if source.periods.len() == 1 {
                    Some(source.periods[0].clone())
                } else {
                    None
                };
                let plan = plan_transition(
                    &source,
                    input,
                    *action,
                    &actor,
                    self.current.same_person_user_raw(&source.cost.created_by),
                    branch,
                    period,
                )?;
                let mut journal_plan = None;
                if *action == LandedCostAction::Post {
                    let journal = plan.journal.as_ref().ok_or_else(changed)?;
                    let draft = JournalDraft {
                        chart_id: journal.chart_id.clone(),
                        period_id: journal.period_id.clone(),
                        entry_date: journal.entry_date.clone(),
                        currency: journal.currency.clone(),
                        fx_rate: None,
                        is_opening: false,
                        memo: journal.memo.clone(),
                        source_type: "landed_cost".into(),
                        source_id: Some(plan.id.clone()),
                        lines: vec![
                            erpx_finance_server::public::JournalLineInput {
                                account_id: journal.debit_account_id.clone(),
                                description: None,
                                debit: decimal_minor(journal.amount_minor),
                                credit: "0.00".into(),
                                dimensions: None,
                            },
                            erpx_finance_server::public::JournalLineInput {
                                account_id: journal.credit_account_id.clone(),
                                description: None,
                                debit: "0.00".into(),
                                credit: decimal_minor(journal.amount_minor),
                                dimensions: None,
                            },
                        ],
                    };
                    let actor_finance = finance_actor(self.current);
                    let mut authority = BoundJournal {
                        actor: actor_finance.clone(),
                        draft: draft.clone(),
                    };
                    let rules = embedded_currency_rules().map_err(|_| changed())?;
                    let collation = FinanceCollation::english().map_err(|_| changed())?;
                    let mut ports = PgJournalPreparation::new(
                        c,
                        &actor_finance,
                        &mut authority,
                        self.clock,
                        &rules,
                        &collation,
                    )
                    .map_err(journal_error)?;
                    let prepared = prepare_journal(
                        &mut ports,
                        &actor_finance,
                        &draft,
                        &CommandKey::new(self.request.key.clone())?,
                        JournalStatus::Posted,
                    )
                    .await
                    .map_err(journal_error)?;
                    journal_plan = Some(prepared);
                }
                self.journal_id = journal_plan
                    .as_ref()
                    .map(|journal| journal.journal_id().to_owned());
                self.journal = journal_plan;
                self.prepared = Some(Prepared::Transition(plan.clone()));
                Ok(WorkflowOutput {
                    version: plan.version,
                    result: CommandJson::from_serializable(&LandedCostResult {
                        id: plan.id,
                        status: plan.status.to_owned(),
                        version: plan.version,
                        journal_id: self.journal_id.clone(),
                    })?,
                    event_scope: None,
                })
            }
        }
    }

    async fn apply(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        let now = self.clock.now().get();
        let actor = self.current.user_id().as_str().to_owned();
        if let Some(journal) = self.journal.take() {
            PgJournalStore::new(self.current.holding_id().clone(), self.company.clone(), c)
                .persist(&journal)
                .await
                .map_err(journal_error)?;
        }
        match self.prepared.take().ok_or_else(changed)? {
            Prepared::Create(plan) => {
                apply_landed_cost_create(c, &plan, self.request.key.as_str(), &actor, now).await?;
            }
            Prepared::Transition(plan) => {
                apply_landed_cost_transition(
                    c,
                    &plan,
                    self.request.key.as_str(),
                    &actor,
                    now,
                    self.journal_id.as_deref(),
                )
                .await?;
            }
        }
        Ok(())
    }

    async fn retain(
        &mut self,
        c: &mut PgConnection,
        _: &CommandActor,
        _: &WorkflowRequest,
    ) -> Result<(), Error> {
        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
            .execute(&mut *c)
            .await?;
        Ok(())
    }
}

struct Ids;

impl IdentifierSource for Ids {
    fn next(&mut self) -> RecordId {
        RecordId::new(uuid::Uuid::new_v4().to_string()).expect("generated UUID")
    }
}

fn landed_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => landed_cost_unavailable(),
    }
}

/// Commercial purchase facts for the landed-cost detail port: one
/// inspection per purpose over the requested capabilities, mirroring the
/// retained `readPurchasedAccess` conjunction semantics.
#[derive(Clone)]
struct LandedCostPurchaseFacts {
    holding: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
}

impl InventoryPurchaseAccessPort for LandedCostPurchaseFacts {
    fn purchased_accesses<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        capabilities: &'a [&'a str],
        mode: InventoryEnforcementMode,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, BTreeMap<String, InventoryPurchasedAccess>, BusinessError> {
        Box::pin(async move {
            let company_id = CompanyId::new(company)?;
            let package_mode = match mode {
                InventoryEnforcementMode::Disabled => PackageEnforcementMode::Disabled,
                InventoryEnforcementMode::Shadow => PackageEnforcementMode::Shadow,
                InventoryEnforcementMode::Enforced => PackageEnforcementMode::Enforced,
            };
            let owned: Vec<String> = capabilities.iter().map(|value| (*value).to_owned()).collect();
            let mut reader = PgCompanyPurchaseReader::new(
                self.holding.clone(),
                company_id,
                connection,
                &self.catalogue,
            );
            let inspect = |purpose| PurchaseRequest {
                capabilities: owned.clone(),
                purpose,
                mode: package_mode,
            };
            let history = reader
                .inspect(&inspect(CapabilityPurpose::History), now)
                .await
                .map_err(landed_business)?;
            let new_work = reader
                .inspect(&inspect(CapabilityPurpose::NewWork), now)
                .await
                .map_err(landed_business)?;
            let settle_existing = reader
                .inspect(&inspect(CapabilityPurpose::SettleExisting), now)
                .await
                .map_err(landed_business)?;
            let allowed = |inspection: &PurchaseInspection, capability: &str| {
                inspection
                    .access
                    .iter()
                    .find(|access| access.capability == capability)
                    .is_some_and(|access| access.allowed_by_mode)
            };
            Ok(capabilities
                .iter()
                .map(|capability| {
                    (
                        (*capability).to_owned(),
                        InventoryPurchasedAccess {
                            new_work: allowed(&new_work, capability),
                            settle_existing: allowed(&settle_existing, capability),
                            history: allowed(&history, capability),
                        },
                    )
                })
                .collect())
        })
    }
}

/// Proof-verifying backend for the native landed-cost detail GET. The
/// Account proof and Holding scope resolve exactly as on the retained
/// POST command mount; the owner read enforces its retained gates.
pub struct InventoryLandedCostDetailBackend<C> {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub company: CompanyId,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<C>,
}

impl<C: Clock + Send + Sync + 'static> InventoryLandedCostDetailHttpBackend
    for InventoryLandedCostDetailBackend<C>
{
    fn detail<'a>(
        &'a self,
        request: &'a LandedCostDetailHttpRequest<'a>,
    ) -> LandedCostDetailHttpFuture<'a> {
        Box::pin(async move {
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(landed_cost_not_found());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = HoldingWorkspaceRequest {
                company_id: self.company.clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            };
            let proof = inbound.into_proof();
            let company = self.company.clone();
            let clock = self.clock.clone();
            let facts = LandedCostPurchaseFacts {
                holding: self.holding.clone(),
                catalogue: self.catalogue.clone(),
            };
            let id = request.id.to_owned();
            self.authorizer
                .execute_with_sources(
                    request.host,
                    proof,
                    selection,
                    WorkAuthorizationRequest {
                        permission: "finance.read".into(),
                        module: Some("inventory".into()),
                        destination: "inventory.landed-cost.detail".into(),
                        api: true,
                    },
                    LandedCostSources,
                    move |connection, current| {
                        let company = company.clone();
                        let clock = clock.clone();
                        let id = id.clone();
                        let facts = facts.clone();
                        Box::pin(async move {
                            if current.selection().workspace().company_id != company {
                                return Err(BusinessError::new(
                                    FailureKind::Forbidden,
                                    "FINANCE_SCOPE_REQUIRED",
                                    "Use a Branch or Company Finance assignment.",
                                )
                                .into());
                            }
                            let workspace = current.selection().workspace();
                            let assignment = current.selection().assignment();
                            let actor = LandedCostDetailActor {
                                user_id: current.user_id().as_str().to_owned(),
                                assignment_id: assignment.id.as_str().to_owned(),
                                role: assignment.role.clone(),
                                company_id: workspace.company_id.as_str().to_owned(),
                                branch_id: workspace
                                    .branch_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                department_id: workspace
                                    .department_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                has_finance_read: current.has_permission("finance.read"),
                            };
                            let mode = match crate::work_probe::package_mode(
                                "ERPX_COMMERCE_PACKAGE_ENFORCEMENT",
                            )? {
                                PackageEnforcementMode::Disabled => {
                                    InventoryEnforcementMode::Disabled
                                }
                                PackageEnforcementMode::Shadow => {
                                    InventoryEnforcementMode::Shadow
                                }
                                PackageEnforcementMode::Enforced => {
                                    InventoryEnforcementMode::Enforced
                                }
                            };
                            read_landed_cost_detail_pg(
                                connection,
                                &actor,
                                &id,
                                mode,
                                clock.now(),
                                &facts,
                            )
                            .await
                        })
                    },
                )
                .await
                .map_err(landed_business)
        })
    }
}

fn landed_options_missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn landed_options_business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => landed_options_unavailable(),
    }
}

pub struct InventoryLandedOptionsBackend<C> {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub companies: Vec<CompanyId>,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<C>,
}

impl<C> InventoryLandedOptionsBackend<C> {
    fn resolve_company(
        &self,
        headers: &axum::http::HeaderMap,
    ) -> Result<CompanyId, BusinessError> {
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
            return Err(landed_options_missing());
        }
        match self.companies.len() {
            1 => Ok(self.companies[0].clone()),
            0 => Err(landed_options_missing()),
            _ => Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_COMPANY_REQUIRED",
                "Select the Company before reading this Holding workspace.",
            )),
        }
    }
}

impl<C: Clock + Send + Sync + 'static> InventoryLandedOptionsHttpBackend
    for InventoryLandedOptionsBackend<C>
{
    fn options<'a>(
        &'a self,
        request: &'a LandedOptionsHttpRequest<'a>,
    ) -> LandedOptionsHttpFuture<'a> {
        Box::pin(async move {
            let company = self.resolve_company(request.headers)?;
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(landed_options_missing());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = HoldingWorkspaceRequest {
                company_id: company.clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            };
            let company = company.clone();
            let clock = self.clock.clone();
            let facts = LandedCostPurchaseFacts {
                holding: self.holding.clone(),
                catalogue: self.catalogue.clone(),
            };
            let fulfillment_id = request.fulfillment_id.to_owned();
            self.authorizer
                .execute_with_sources(
                    request.host,
                    inbound.into_proof(),
                    selection,
                    WorkAuthorizationRequest {
                        permission: "finance.read".into(),
                        module: Some("inventory".into()),
                        destination: "inventory.landed-cost.options".into(),
                        api: true,
                    },
                    LandedCostSources,
                    move |connection, current| {
                        let company = company.clone();
                        let clock = clock.clone();
                        let facts = facts.clone();
                        let fulfillment_id = fulfillment_id.clone();
                        Box::pin(async move {
                            if current.selection().workspace().company_id != company {
                                return Err(BusinessError::new(
                                    FailureKind::Forbidden,
                                    "FINANCE_SCOPE_REQUIRED",
                                    "Use a Branch or Company Finance assignment.",
                                )
                                .into());
                            }
                            let workspace = current.selection().workspace();
                            let assignment = current.selection().assignment();
                            let actor = LandedOptionsActor {
                                user_id: current.user_id().as_str().to_owned(),
                                assignment_id: assignment.id.as_str().to_owned(),
                                role: assignment.role.clone(),
                                company_id: workspace.company_id.as_str().to_owned(),
                                branch_id: workspace
                                    .branch_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                department_id: workspace
                                    .department_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                has_finance_write: current.has_permission("finance.write"),
                                has_finance_read: current.has_permission("finance.read"),
                            };
                            let mode = match crate::work_probe::package_mode(
                                "ERPX_COMMERCE_PACKAGE_ENFORCEMENT",
                            )? {
                                PackageEnforcementMode::Disabled => {
                                    InventoryEnforcementMode::Disabled
                                }
                                PackageEnforcementMode::Shadow => {
                                    InventoryEnforcementMode::Shadow
                                }
                                PackageEnforcementMode::Enforced => {
                                    InventoryEnforcementMode::Enforced
                                }
                            };
                            let finance = PgLandedOptionsFinancePort::new();
                            read_landed_cost_options_pg(
                                connection,
                                &actor,
                                &fulfillment_id,
                                mode,
                                clock.now(),
                                &facts,
                                &finance,
                            )
                            .await
                        })
                    },
                )
                .await
                .map_err(landed_options_business)
        })
    }

    fn for_order<'a>(
        &'a self,
        request: &'a LandedForOrderHttpRequest<'a>,
    ) -> LandedForOrderHttpFuture<'a> {
        Box::pin(async move {
            let company = self.resolve_company(request.headers)?;
            let inbound = parse_inbound_account_request(&self.policy, request.headers)?;
            if !matches!(inbound.audience(), RequestAudience::Holding { .. }) {
                return Err(landed_options_missing());
            }
            let (branch, department) = self.scopes.slugs(request.headers)?;
            let selection = HoldingWorkspaceRequest {
                company_id: company.clone(),
                branch_slug: branch,
                department_slug: department,
                expected: None,
                mutation: false,
            };
            let company = company.clone();
            let clock = self.clock.clone();
            let facts = LandedCostPurchaseFacts {
                holding: self.holding.clone(),
                catalogue: self.catalogue.clone(),
            };
            let order_id = request.order_id.to_owned();
            self.authorizer
                .execute_with_sources(
                    request.host,
                    inbound.into_proof(),
                    selection,
                    WorkAuthorizationRequest {
                        permission: "finance.read".into(),
                        module: Some("inventory".into()),
                        destination: "inventory.landed-cost.for-order".into(),
                        api: true,
                    },
                    LandedCostSources,
                    move |connection, current| {
                        let company = company.clone();
                        let clock = clock.clone();
                        let facts = facts.clone();
                        let order_id = order_id.clone();
                        Box::pin(async move {
                            if current.selection().workspace().company_id != company {
                                return Err(BusinessError::new(
                                    FailureKind::Forbidden,
                                    "FINANCE_SCOPE_REQUIRED",
                                    "Use a Branch or Company Finance assignment.",
                                )
                                .into());
                            }
                            let workspace = current.selection().workspace();
                            let assignment = current.selection().assignment();
                            let actor = LandedOptionsActor {
                                user_id: current.user_id().as_str().to_owned(),
                                assignment_id: assignment.id.as_str().to_owned(),
                                role: assignment.role.clone(),
                                company_id: workspace.company_id.as_str().to_owned(),
                                branch_id: workspace
                                    .branch_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                department_id: workspace
                                    .department_id
                                    .as_ref()
                                    .map(|value| value.as_str().to_owned()),
                                has_finance_write: current.has_permission("finance.write"),
                                has_finance_read: current.has_permission("finance.read"),
                            };
                            let mode = match crate::work_probe::package_mode(
                                "ERPX_COMMERCE_PACKAGE_ENFORCEMENT",
                            )? {
                                PackageEnforcementMode::Disabled => {
                                    InventoryEnforcementMode::Disabled
                                }
                                PackageEnforcementMode::Shadow => {
                                    InventoryEnforcementMode::Shadow
                                }
                                PackageEnforcementMode::Enforced => {
                                    InventoryEnforcementMode::Enforced
                                }
                            };
                            read_landed_costs_for_order_pg(
                                connection,
                                &actor,
                                &order_id,
                                mode,
                                clock.now(),
                                &facts,
                            )
                            .await
                        })
                    },
                )
                .await
                .map_err(landed_options_business)
        })
    }
}
