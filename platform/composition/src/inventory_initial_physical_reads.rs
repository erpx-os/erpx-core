//! Inventory initial-physical stock-count read backend: account proof,
//! Holding/company selection, locked queued authority (`inventory.read`)
//! materialized once per request, then the owner-local
//! `read_initial_physical_*_pg` / `capture_initial_physical_seed_pg`
//! producers on the caller's connection. The seed capture is chained
//! into the generic create/seed command in a second authorizer unit
//! (201 receipt, D1-A/D2/D3 verdicts in the r10w27 REPORT).
//!
//! Draft prepared in lane `r10w27-stockback`; the lead lands it via
//! `apply.py --step backends`. Struct fields are the mount contract:
//! `policy, scopes, authorizer, holding, companies, catalogue, clock`
//! plus `commands` (per-company generic create commands for the seed
//! chain, prep step 4b).

use crate::http_scope::BusinessScopeSlugs;
use crate::inventory_count_commands::{CountSeedInput, InventoryCountCommand};
use axum::http::HeaderMap;
use erpx_commercial_server::public::purchases::{
    CapabilityPurpose, CommercialCatalogue, PackageEnforcementMode, PgCompanyPurchaseReader,
    PurchaseInspection, PurchaseRequest,
};
use erpx_identity_access_server::public::{
    AccountPolicy, RequestAudience,
    account_inbound_http::{
        CapturedHoldingMutation, parse_inbound_account_request, unique_request_header,
    },
    effective_authority::{
        AuthorizedWorkContext, HoldingWorkAuthorizer, HoldingWorkSourcePreparation,
        WorkAuthorizationRequest, WorkPermissionRequirement,
    },
    service_count_flow_participants::{
        current_journal_flow_principal, service_count_flow_active_members,
        service_count_flow_reviewers,
    },
};
use erpx_inventory_server::public::flow_purchase_guard::{
    InventoryEnforcementMode, InventoryPurchaseAccessPort, InventoryPurchasedAccess,
};
use erpx_inventory_server::public::marked_count_authority::{
    MarkedCountKind, PgMarkedCountAuthorityPort,
};
use erpx_inventory_server::public::native_initial_physical_commands::{
    chain_seed_capture, require_seed_receipt, seed_proof_invalid,
};
use erpx_inventory_server::public::native_initial_physical_reads::{
    capture_manufacturing_initial_physical_seed_pg, read_manufacturing_initial_physical_flow_pg,
    read_manufacturing_initial_physical_workspace_pg, InitialFlowHttpRequest, InitialFlowReadPort, InitialHttpFuture,
    InitialSeedHttpRequest, InitialWorkspaceHttpRequest,
    InitialPhysicalActor, InitialSelection,
    InventoryInitialPhysicalReadHttpBackend, PgInitialPhysicalSourcePort, SeedInput,
    WorkspacePorts, capture_initial_physical_seed_pg, read_initial_physical_flow_pg,
    read_initial_physical_workspace_pg, record_unavailable, unavailable as initial_unavailable,
};
#[cfg(feature = "private-field-api")]
use erpx_inventory_server::public::native_initial_physical_reads::{
    capture_pos_initial_physical_seed_pg, read_pos_initial_physical_flow_pg,
};
use erpx_organization_server::public::journal_flow_department::journal_flow_team_name;
use erpx_people_payroll_server::public::service_count_flow_people::{
    current_journal_flow_people, read_service_count_member_names,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{
    BusinessError, Clock, CommandKey, CompanyId, FailureKind, HoldingId, TimestampMillis,
};
use erpx_workflow_server::public::commands::CommandJson;
use erpx_workflow_server::public::stock_count_flow::{
    StockCountFlowBasis, StockCountFlowRecord, StockCountFlowView, StockCountParticipant,
    StockCountStep, StockCountStepFacts, lock_stock_count_flow_sources,
    read_stock_count_flow_basis, resolve_stock_count_flow,
};
use sqlx::PgConnection;
use std::collections::{BTreeMap, BTreeSet};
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

/// Retained `today` for the workspace fallback date: the TS oracle is
/// `new Date().toISOString().slice(0, 10)` (UTC civil date), so no
/// Bangkok shift here (unlike `work_probe::bangkok_today`).
pub(crate) fn today_utc(now: TimestampMillis) -> String {
    let days = now.get().div_euclid(86_400_000);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02}")
}

/// Project the sealed work context onto the owner actor. `person_user_ids`
/// is D3 verdict A: the live `command_iam_metadata()` alias list (transit
/// precedent), never a `[user_id]`-only placeholder.
pub(crate) fn initial_actor(
    current: &AuthorizedWorkContext,
    holding: &HoldingId,
) -> InitialPhysicalActor {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    InitialPhysicalActor {
        holding_id: holding.as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        user_id: current.user_id().as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        authority: Some(serde_json::json!({
            "sessionId": current.session_id().as_str(),
            "revision": selected.revision(),
            "assignmentVersion": assignment.version,
        })),
        queued_assignment_version: Some(serde_json::json!(assignment.version)),
        identity_version: Some(serde_json::json!(current.identity_version())),
        role_revision: Some(serde_json::json!(selected.role_revision())),
        hr_appointment_version: current
            .hr_appointment_version()
            .map(|version| serde_json::json!(version)),
        has_inventory_read: current.has_permission("inventory.read"),
        has_inventory_prepare: current.has_permission("inventory.prepare"),
        has_inventory_approve: current.has_permission("inventory.approve"),
        person_user_ids: current
            .command_iam_metadata()
            .person_user_ids
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect(),
    }
}

/// Commercial purchase facts for the initial-physical ports: one
/// inspection per purpose (count-reads pattern, shared with the
/// commands backend).
pub(crate) struct InitialPurchasedAccess {
    pub holding: HoldingId,
    pub catalogue: Arc<CommercialCatalogue>,
}

impl InventoryPurchaseAccessPort for InitialPurchasedAccess {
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
            let owned: Vec<String> = capabilities
                .iter()
                .map(|value| (*value).to_owned())
                .collect();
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
                .map_err(business)?;
            let new_work = reader
                .inspect(&inspect(CapabilityPurpose::NewWork), now)
                .await
                .map_err(business)?;
            let settle_existing = reader
                .inspect(&inspect(CapabilityPurpose::SettleExisting), now)
                .await
                .map_err(business)?;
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

#[derive(Clone)]
struct InitialReadSources;

impl HoldingWorkSourcePreparation for InitialReadSources {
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

type FlowRecordRow = (
    String,
    Option<String>,
    String,
    i64,
    String,
    Option<String>,
    Option<String>,
);

/// Scoped count row as the Workflow flow record (sales path; mirrors the
/// service record loader's field set from `inventory_counts`).
pub(crate) async fn load_flow_record(
    connection: &mut PgConnection,
    actor: &InitialPhysicalActor,
    count_id: &str,
) -> Result<StockCountFlowRecord, Error> {
    let row: Option<FlowRecordRow> = sqlx::query_as(
        "SELECT company_id,branch_id,status,version,created_by,prepared_by,approved_by \
         FROM inventory_counts WHERE id=$1 AND company_id=$2 \
         AND ($3::text IS NULL OR branch_id=$3)",
    )
    .bind(count_id)
    .bind(&actor.company_id)
    .bind(actor.branch_id.as_deref())
    .fetch_optional(&mut *connection)
    .await?;
    let row = row.ok_or_else(|| PgTransactionError::Business(record_unavailable()))?;
    Ok(StockCountFlowRecord {
        company_id: row.0,
        count_id: count_id.to_owned(),
        branch_id: row.1.unwrap_or_default(),
        status: row.2,
        version: row.3,
        creator: row.4,
        preparer: row.5.unwrap_or_default(),
        approved_by: row.6,
    })
}

pub(crate) async fn flow_company_admin(
    connection: &mut PgConnection,
    context: &AuthorizedWorkContext,
    now: i64,
) -> Result<bool, Error> {
    let selection = context.selection();
    let assignment = selection.assignment();
    let company = &selection.workspace().company_id;
    Ok(sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM assignments WHERE id=$1 AND company_id=$2 \
         AND iam_role_allows(role,company_id,'organization.manage') \
         AND scope_kind='holding' AND revoked_at IS NULL \
         AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
         AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
         AND valid_from<=$3 AND valid_until>$3)",
    )
    .bind(assignment.id.as_str())
    .bind(company.as_str())
    .bind(now)
    .fetch_one(&mut *connection)
    .await?)
}

pub(crate) async fn flow_purchase_allowed(
    kind: MarkedCountKind,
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
            kind.capabilities(),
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
    Ok(kind.capabilities()
        .iter()
        .all(|capability| axis(accesses.get(*capability).copied().unwrap_or(denied))))
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct FlowParticipants {
    pub facts: [StockCountStepFacts; 3],
    pub teams: BTreeMap<String, Option<String>>,
}

/// Participant gathering for the sales flow ports, adapted from the
/// service counts gatherer (`service_initial_physical_stock_flow`)
/// minus the service authority/purchases coupling.
pub(crate) async fn flow_participants(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    record: &StockCountFlowRecord,
    basis: &StockCountFlowBasis,
    now: i64,
) -> Result<FlowParticipants, Error> {
    let company = &current.selection().workspace().company_id;
    let staff = current_journal_flow_people(connection, company).await?;
    let members = service_count_flow_active_members(connection, company, now).await?;
    let names = read_service_count_member_names(connection, company, &members).await?;
    let active_members: BTreeSet<&str> = members.iter().map(String::as_str).collect();
    let mut known = BTreeMap::new();
    let mut teams = BTreeMap::new();
    for person in staff
        .iter()
        .filter(|person| active_members.contains(person.user_id.as_str()))
    {
        let name =
            journal_flow_team_name(connection, company, person.department_id.as_deref()).await?;
        known.insert(
            person.user_id.clone(),
            StockCountParticipant {
                user_id: person.user_id.clone(),
                name: person.name.clone(),
                team_name: name,
            },
        );
        teams.insert(person.user_id.clone(), person.department_id.clone());
    }
    let member_names: BTreeMap<String, String> = names.into_iter().collect();
    for id in members {
        known
            .entry(id.clone())
            .or_insert_with(|| StockCountParticipant {
                user_id: id.clone(),
                name: member_names.get(&id).cloned().unwrap_or_else(|| id.clone()),
                team_name: "Company".into(),
            });
        teams.entry(id).or_insert(None);
    }
    let staff_ids: Vec<String> = staff.iter().map(|person| person.user_id.clone()).collect();
    let raw = service_count_flow_reviewers(
        connection,
        company,
        &staff_ids,
        &record.creator,
        &record.preparer,
        now,
    )
    .await?;
    let mut reviewers = Vec::new();
    let mut seen = BTreeSet::new();
    for id in raw {
        let canonical = current_journal_flow_principal(connection, company, &id).await?;
        if seen.insert(canonical.clone())
            && let Some(person) = known.get(&canonical)
        {
            reviewers.push(person.clone());
        }
    }
    let owner_id = current_journal_flow_principal(connection, company, &record.creator).await?;
    let draft = known
        .get(&owner_id)
        .cloned()
        .into_iter()
        .collect::<Vec<_>>();
    let preferred = [
        Some(record.creator.as_str()),
        None,
        record.approved_by.as_deref(),
    ];
    let mut selected: Vec<Option<String>> = Vec::new();
    for (index, step) in [
        StockCountStep::Draft,
        StockCountStep::Submitted,
        StockCountStep::Approved,
    ]
    .into_iter()
    .enumerate()
    {
        let value = basis.selected_user(step, preferred[index])?;
        selected.push(match value {
            Some(value) => Some(current_journal_flow_principal(connection, company, &value).await?),
            None => None,
        });
    }
    let draft_role = [
        "workflow.warehouse_manager",
        "workflow.operations_manager",
        "workflow.holding_owner",
    ]
    .iter()
    .any(|permission| current.has_permission(permission));
    let review_role = ["workflow.finance_approver", "workflow.holding_owner"]
        .iter()
        .any(|permission| current.has_permission(permission));
    Ok(FlowParticipants {
        facts: [
            StockCountStepFacts {
                step: StockCountStep::Draft,
                candidates: draft,
                selected: selected[0].clone(),
                actor_role_allowed: draft_role,
            },
            StockCountStepFacts {
                step: StockCountStep::Submitted,
                candidates: reviewers.clone(),
                selected: selected[1].clone(),
                actor_role_allowed: review_role,
            },
            StockCountStepFacts {
                step: StockCountStep::Approved,
                candidates: reviewers,
                selected: selected[2].clone(),
                actor_role_allowed: review_role,
            },
        ],
        teams,
    })
}

pub(crate) fn flow_wire(
    view: &StockCountFlowView,
    basis: &StockCountFlowBasis,
    participants: &FlowParticipants,
) -> Result<serde_json::Value, Error> {
    let changed = || PgTransactionError::Business(initial_unavailable());
    let events: Vec<serde_json::Value> =
        serde_json::from_str(basis.events_json()).map_err(|_| changed())?;
    let history: Vec<serde_json::Value> = events
        .iter()
        .map(|event| {
            serde_json::json!({"action":event["action"],"actorName":event["actor_name"],"at":event["created_at"],"reason":event["reason"],"step":event["step_key"]})
        })
        .collect();
    let person = |participant: &StockCountParticipant| serde_json::json!({"userId":participant.user_id,"name":participant.name,"teamId":participants.teams.get(&participant.user_id).cloned().flatten(),"teamName":participant.team_name});
    let steps: Vec<serde_json::Value> = view
        .steps
        .iter()
        .map(|step| {
            let (action, role, roles) = match step.step {
                StockCountStep::Draft => (
                    "Prepare and submit warehouse document",
                    "warehouse_manager",
                    vec!["warehouse_manager", "operations_manager", "holding_owner"],
                ),
                StockCountStep::Submitted => (
                    "Approve stock count for GL review",
                    "finance_approver",
                    vec!["finance_approver", "holding_owner"],
                ),
                StockCountStep::Approved => (
                    "Review Debit / Credit and post stock adjustment",
                    "finance_approver",
                    vec!["finance_approver", "holding_owner"],
                ),
            };
            let status = if view.current == Some(step.step) {
                "current"
            } else if events.iter().any(|event| {
                event["step_key"].as_str() == Some(step.step.key())
                    && !matches!(event["action"].as_str(), Some("assign" | "configure"))
            }) {
                "recorded"
            } else {
                "upcoming"
            };
            serde_json::json!({"key":step.step.key(),"action":action,"role":role,"allowedRoles":roles,"teamName":step.team_name,"primary":step.decision.primary.as_ref().map(person),"candidates":step.candidates.iter().map(&person).collect::<Vec<_>>(),"status":status,"blocker":step.decision.blocker})
        })
        .collect();
    let current = view.current.map(|step| steps[step.index()].clone());
    let next = view
        .current
        .and_then(|step| steps.get(step.index() + 1))
        .cloned();
    Ok(
        serde_json::json!({"kind":"stock_count","recordId":view.record.count_id,"recordVersion":view.record.version,"version":view.flow_version,"defaultsRevision":view.defaults_revision,"state":view.record.status,"steps":steps,"current":current,"next":next,"canAct":view.can_act,"canManage":view.can_manage,"blocker":view.blocker,"history":history}),
    )
}

/// Sales `InitialFlowReadPort`: basis + participants + pure resolver,
/// carrying the sealed context the owner trait signature does not.
struct InitialFlowReadAdapter<'a> {
    kind: MarkedCountKind,
    current: &'a AuthorizedWorkContext,
    holding: HoldingId,
    catalogue: Arc<CommercialCatalogue>,
    now: TimestampMillis,
}

impl InitialFlowReadPort for InitialFlowReadAdapter<'_> {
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
            let allowed = flow_purchase_allowed(
                self.kind,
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

#[derive(Clone)]
pub(crate) enum InitialOp {
    ManufacturingWorkspace(InitialSelection),
    ManufacturingFlow(String),
    ManufacturingSeed(SeedInput, String),
    Workspace(InitialSelection),
    Flow(String),
    SeedCapture(SeedInput, String),
    #[cfg(feature = "private-field-api")]
    PosFlow(String),
    #[cfg(feature = "private-field-api")]
    PosSeedCapture(SeedInput, String),
}

impl InitialOp {
    fn kind(&self) -> MarkedCountKind {
        match self {
            Self::ManufacturingWorkspace(_) | Self::ManufacturingFlow(_) | Self::ManufacturingSeed(..) => MarkedCountKind::Manufacturing,
            #[cfg(feature = "private-field-api")]
            Self::PosFlow(_) | Self::PosSeedCapture(..) => MarkedCountKind::Pos,
            Self::Workspace(_) | Self::Flow(_) | Self::SeedCapture(..) => MarkedCountKind::Initial,
        }
    }

    fn destination(&self) -> &'static str {
        match self {
            InitialOp::Workspace(_) | InitialOp::ManufacturingWorkspace(_) => "inventory.count.read",
            InitialOp::Flow(_) | InitialOp::ManufacturingFlow(_) => "flow.read",
            InitialOp::SeedCapture(..) | InitialOp::ManufacturingSeed(..) => "inventory.count.create",
            #[cfg(feature = "private-field-api")]
            InitialOp::PosFlow(_) => "flow.read",
            #[cfg(feature = "private-field-api")]
            InitialOp::PosSeedCapture(..) => "inventory.count.create",
        }
    }
}

/// One backend per Holding (the owner router keys targets by
/// `(host, holding_slug)`). `commands` carries the same per-company
/// generic create services the generic count router was built with,
/// for the seed chain (prep step 4b); never a second configuration.
pub struct InventoryInitialPhysicalReadBackend<C> {
    pub policy: Arc<AccountPolicy>,
    pub scopes: Arc<dyn BusinessScopeSlugs>,
    pub authorizer: Arc<HoldingWorkAuthorizer>,
    pub holding: HoldingId,
    pub companies: Vec<CompanyId>,
    pub catalogue: Arc<CommercialCatalogue>,
    pub clock: Arc<C>,
    pub commands: Vec<(CompanyId, Arc<InventoryCountCommand<C>>)>,
}

impl<C: Clock + Send + Sync + 'static> InventoryInitialPhysicalReadBackend<C> {
    /// Same header-hint rule as `InventoryCountReadService::resolve_company`.
    pub(crate) fn resolve_company(&self, headers: &HeaderMap) -> Result<CompanyId, BusinessError> {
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

    pub(crate) async fn execute(
        &self,
        host: &str,
        headers: &HeaderMap,
        op: InitialOp,
    ) -> Result<serde_json::Value, BusinessError> {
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
        let expected_company = company.clone();
        let expected_company_text = company.as_str().to_owned();
        let clock = self.clock.clone();
        let holding = self.holding.clone();
        let catalogue = self.catalogue.clone();
        let destination = op.destination();
        self.authorizer
            .execute_with_sources_deferred(
                host,
                inbound.into_proof(),
                move || captured.resolve_read(expected_company),
                WorkAuthorizationRequest {
                    permission: WorkPermissionRequirement::Exact("inventory.read".into()),
                    module: Some("inventory".into()),
                    destination: destination.into(),
                    api: true,
                },
                InitialReadSources,
                move |connection: &mut PgConnection, current: &AuthorizedWorkContext| {
                    let clock = clock.clone();
                    let holding = holding.clone();
                    let catalogue = catalogue.clone();
                    let op = op.clone();
                    let expected_company_text = expected_company_text.clone();
                    Box::pin(async move {
                        let actor = initial_actor(current, &holding);
                        if actor.company_id != expected_company_text {
                            return Err(BusinessError::new(
                                FailureKind::Forbidden,
                                "INVENTORY_SCOPE_REQUIRED",
                                "Use the current Company.",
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
                        let flow_port = InitialFlowReadAdapter {
                            kind: op.kind(),
                            current,
                            holding: holding.clone(),
                            catalogue: catalogue.clone(),
                            now,
                        };
                        match &op {
                            InitialOp::ManufacturingWorkspace(selection) => {
                                read_manufacturing_initial_physical_workspace_pg(
                                    connection,
                                    &actor,
                                    selection,
                                    &today_utc(now),
                                    now,
                                    WorkspacePorts {
                                        facts: &facts,
                                        authority: &marked,
                                        sources: &sources,
                                        flow_port: &flow_port,
                                    },
                                )
                                .await
                            }
                            InitialOp::ManufacturingFlow(count_id) => {
                                read_manufacturing_initial_physical_flow_pg(
                                    connection, &actor, count_id, now, &facts, &marked,
                                    &flow_port,
                                )
                                .await
                            }
                            InitialOp::ManufacturingSeed(input, key) => {
                                capture_manufacturing_initial_physical_seed_pg(
                                    connection, &actor, input, key, &sources,
                                )
                                .await
                            }
                            InitialOp::Workspace(selection) => {
                                read_initial_physical_workspace_pg(
                                    connection,
                                    &actor,
                                    selection,
                                    &today_utc(now),
                                    now,
                                    WorkspacePorts {
                                        facts: &facts,
                                        authority: &marked,
                                        sources: &sources,
                                        flow_port: &flow_port,
                                    },
                                )
                                .await
                            }
                            InitialOp::Flow(count_id) => {
                                read_initial_physical_flow_pg(
                                    connection, &actor, count_id, now, &facts, &marked, &flow_port,
                                )
                                .await
                            }
                            InitialOp::SeedCapture(input, key) => {
                                capture_initial_physical_seed_pg(
                                    connection, &actor, input, key, &sources,
                                )
                                .await
                            }
                            #[cfg(feature = "private-field-api")]
                            InitialOp::PosFlow(count_id) => {
                                read_pos_initial_physical_flow_pg(
                                    connection, &actor, count_id, now, &facts, &marked, &flow_port,
                                )
                                .await
                            }
                            #[cfg(feature = "private-field-api")]
                            InitialOp::PosSeedCapture(input, key) => {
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

    /// Seed chain (prep step 3a, D2/A): capture in one authorizer unit
    /// (read-only), then the generic create in a second unit with a
    /// fresh proof parse — the retained two-request TS semantics. The
    /// validated receipt is returned to the owner router, whose seed
    /// handler emits it at 201 (`bounded_created`, D2 verdict i-a).
    async fn seed(
        &self,
        host: &str,
        headers: &HeaderMap,
        key: &str,
        input: SeedInput,
    ) -> Result<serde_json::Value, BusinessError> {
        self.save_seed(host, headers, key, InitialOp::SeedCapture(input, key.to_owned())).await
    }

    pub(crate) async fn save_seed(
        &self,
        host: &str,
        headers: &HeaderMap,
        key: &str,
        operation: InitialOp,
    ) -> Result<serde_json::Value, BusinessError> {
        let company = self.resolve_company(headers)?;
        let kind = operation.kind();
        let captured = self.execute(host, headers, operation).await?;
        let chained = chain_seed_capture(kind, &captured, key)?;
        let seed_value = captured
            .get("seed")
            .cloned()
            .ok_or_else(seed_proof_invalid)?;
        let seed_input: CountSeedInput =
            serde_json::from_value(seed_value).map_err(|_| seed_proof_invalid())?;
        let command = self
            .commands
            .iter()
            .find(|(bound, _)| bound == &company)
            .map(|(_, command)| command.clone())
            .ok_or_else(initial_unavailable)?;
        let inbound = parse_inbound_account_request(&self.policy, headers)?;
        let (branch, department) = self.scopes.slugs(headers)?.clone();
        let captured_mutation = CapturedHoldingMutation::capture(headers, branch, department);
        let body_input = captured
            .get("input")
            .cloned()
            .ok_or_else(seed_proof_invalid)?;
        let wire = CommandJson::from_serializable(&body_input)?;
        let outcome = command
            .save(
                host,
                Some(inbound.into_proof()),
                None,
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
        Ok(data)
    }
}

#[cfg(feature = "private-field-api")]
impl<C: Clock + Send + Sync + 'static> InventoryInitialPhysicalReadBackend<C> {
    /// POS workspace read: identical selection semantics and owner fn
    /// as the inventory workspace (TS `posInitialPhysicalStockCountWorkspace`
    /// delegates the same inventory workspace read).
    pub(crate) async fn pos_workspace(
        &self,
        host: &str,
        headers: &HeaderMap,
        selection: InitialSelection,
    ) -> Result<serde_json::Value, BusinessError> {
        self.execute(host, headers, InitialOp::Workspace(selection))
            .await
    }

    /// POS flow read (`posInitialPhysicalStockCountFlow`, Pos marked kind).
    pub(crate) async fn pos_flow(
        &self,
        host: &str,
        headers: &HeaderMap,
        count_id: String,
    ) -> Result<serde_json::Value, BusinessError> {
        self.execute(host, headers, InitialOp::PosFlow(count_id)).await
    }

    /// POS seed chain: `capture_pos_initial_physical_seed_pg` in one
    /// authorizer unit, then the generic create in a second unit —
    /// the retained TS two-step seed semantics.
    pub(crate) async fn pos_seed(
        &self,
        host: &str,
        headers: &HeaderMap,
        key: &str,
        input: SeedInput,
    ) -> Result<serde_json::Value, BusinessError> {
        self.save_seed(host, headers, key, InitialOp::PosSeedCapture(input, key.to_owned())).await
    }
}

impl<C: Clock + Send + Sync + 'static> InventoryInitialPhysicalReadHttpBackend
    for InventoryInitialPhysicalReadBackend<C>
{
    fn workspace<'a>(
        &'a self,
        request: &'a InitialWorkspaceHttpRequest<'a>,
    ) -> InitialHttpFuture<'a> {
        Box::pin(async move {
            self.execute(
                request.host,
                request.headers,
                InitialOp::Workspace(request.selection.clone()),
            )
            .await
        })
    }

    fn flow<'a>(&'a self, request: &'a InitialFlowHttpRequest<'a>) -> InitialHttpFuture<'a> {
        Box::pin(async move {
            self.execute(
                request.host,
                request.headers,
                InitialOp::Flow(request.id.to_owned()),
            )
            .await
        })
    }

    fn seed<'a>(&'a self, request: &'a InitialSeedHttpRequest<'a>) -> InitialHttpFuture<'a> {
        Box::pin(async move {
            self.seed(
                request.host,
                request.headers,
                request.key,
                request.input.clone(),
            )
            .await
        })
    }
}
