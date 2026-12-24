//! Portable flow-resolution contract for Work Projection routing attention.
//!
//! Exact subset of the retained TypeScript `resolveFlow`
//! (`modules/workflow/server/src/adapters/flow-routing.ts` +
//! `application/flow-routing.ts`): the eleven `FlowKind`s, the per-kind
//! purchase guard that runs before resolution, and the
//! `current`/`blocker`/`canManage` facts of the resolved `FlowView`. This
//! module owns no SQL, authority or purchase policy; the caller supplies
//! the actor, the per-item resolver and the company-authority reader.
//!
//! Census of `adapters/flow-routing.ts` (lines 40-48):
//! - Pre-resolution purchase guards: `invoice`/`journal` legacy Finance,
//!   `expense` history, `leave` workforce history, `order` Commerce
//!   history, `stock_count` count read, `transfer` transfer read. The
//!   other kinds (`staff_task`, `request`, `payroll`, `record`) have none.
//! - Post-resolution document decoration: `expenseDocumentFlow`,
//!   `payrollDocumentFlow`, `commerceDocumentFlow`, `countDocumentFlow`,
//!   `transferDocumentFlow`, `workforceDocumentFlow` for
//!   expense/payroll/order/stock_count/transfer/leave respectively.
//! - `canManage` is `companyAuthority(actor)` (default
//!   `organization.manage`, holding scope, bound to the actor's
//!   assignment), read inside every `readFlow`.
//! - `current` is the step whose status is `current` (absent when the
//!   flow is terminal or no step matches); `blocker` is
//!   `terminal ? null : row.blocked_reason || current.blocker ||
//!   (!current ? "routing repair" : null)`.
//! - A kind outside the eleven (the retained cast lets e.g. `landed_cost`
//!   through) fails its flow-record read with 404, so the owner skips
//!   that item. Unknown kinds therefore resolve to `None` here without
//!   consulting the resolver.
use crate::domain::routing_attention::FlowKind;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

/// One snapshot item to resolve a flow for: the mapped flow kind string
/// and the record id, exactly the retained
/// `resolveFlow(actor, workFlowKind(item.type), item.id)` arguments. The
/// kind stays a raw string because the retained cast can produce values
/// outside the eleven kinds; those resolve to `None` per item.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlowResolutionRef {
    pub flow_kind: String,
    pub id: String,
}

impl FlowResolutionRef {
    /// The retained kind, or `None` for an unresolvable cast value.
    pub fn kind(&self) -> Option<FlowKind> {
        FlowKind::parse(&self.flow_kind)
    }
}

/// The actor facts flow resolution binds: the user, the selected company
/// and the selected assignment `companyAuthority` is scoped to. Mirrors
/// the `StaffActor` fields `companyAuthority` and the owner reads use;
/// composition projects its authorized context onto these fields.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlowResolutionActor {
    pub user_id: String,
    pub company_id: String,
    pub assignment_id: String,
    /// Assignment role, bound for owner purchase guards.
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    /// Retained `hasPermission(actor, "inventory.read")` result,
    /// projected by composition from the authorized context.
    pub has_inventory_read: bool,
    /// Retained `hasPermission(actor, "commerce.read")` result.
    pub has_commerce_read: bool,
    /// Retained `hasPermission(actor, "leave.evidence.read")` result.
    pub has_leave_evidence_read: bool,
    /// Whether the actor carries an admitted authority context
    /// (`actor.authority`), selecting the workforce source variant.
    pub has_authority_context: bool,
    pub session_id: Option<String>,
    pub authority_revision: Option<i64>,
    /// `authority.assignmentVersion ?? iam.queuedAssignmentVersion`.
    pub assignment_version: Option<i64>,
    pub role_revision: Option<i64>,
    pub identity_version: Option<i64>,
    pub emergency_until: Option<i64>,
    /// `iam.hrAppointmentVersion` (`None` = no HR appointment binding).
    pub hr_appointment_version: Option<i64>,
    /// The actor's evaluated permission ids (`iam.permissions ??
    /// permissions` in the retained `hasPermission`), projected by
    /// composition from its authorized context. `None` means the
    /// actor carries no permission list, so the retained fallback
    /// (the permission definition's roles include the actor role)
    /// applies; `Some(list)` admits exactly the listed ids.
    pub permissions: Option<Vec<String>>,
    /// The actor's display name (retained `actor.name` on the
    /// runtime WorkContext). Used only by the people-roster miss
    /// fallback: a roster-less member who is the actor is named
    /// from this field, exactly as retained `readFlow` does.
    /// `None` keeps the previous legal-name behavior.
    pub display_name: Option<String>,
}

impl FlowResolutionActor {
    /// Attach the evaluated permission list (see [`Self::permissions`]).
    /// Existing struct literals keep compiling; composition calls
    /// this (or sets the field) when it binds the enriched producer.
    pub fn with_permissions(mut self, permissions: Vec<String>) -> Self {
        self.permissions = Some(permissions);
        self
    }

    /// Attach the actor display name (see [`Self::display_name`]).
    pub fn with_display_name(mut self, display_name: String) -> Self {
        self.display_name = Some(display_name);
        self
    }

    /// Retained `hasWorkflowPermission(actor, role)` =
    /// `hasPermission(actor, "workflow.<role>")`. Census of the
    /// permission catalog: every `workflow.*` definition is `live`,
    /// scope-free and not identity-based, with `roles = [role]`, so
    /// the retained evaluation reduces exactly to: a present
    /// permission list admits iff it contains the id, otherwise the
    /// actor's role must equal the workflow role.
    pub fn has_workflow_permission(&self, role: &str) -> bool {
        match &self.permissions {
            Some(list) => list.iter().any(|id| id == &format!("workflow.{role}")),
            None => self.role == role,
        }
    }
}

/// Retained `flowRoleAllowed(actor, step)`
/// (`domain/flow-routing.ts`): with declared `allowedRoles`, any one
/// granting the workflow permission admits; without, the
/// identity-participation roles admit unconditionally and every
/// other role maps through `named`/`department` →
/// `people_manager`.
pub fn flow_role_allowed(
    actor: &FlowResolutionActor,
    role: &str,
    allowed_roles: &[String],
) -> bool {
    if !allowed_roles.is_empty() {
        return allowed_roles
            .iter()
            .any(|candidate| actor.has_workflow_permission(candidate));
    }
    if [
        "requester",
        "assignee",
        "team_lead",
        "team_member",
        "personal_approver",
    ]
    .contains(&role)
    {
        return true;
    }
    actor.has_workflow_permission(if role == "named" || role == "department" {
        "people_manager"
    } else {
        role
    })
}

/// Retained view `canAct` folded with its document decoration:
/// `!blocker && current.primary is the actor && flowRoleAllowed`,
/// then every retained document decoration (`expenseDocumentFlow`,
/// `payrollDocumentFlow`, `commerceDocumentFlow`,
/// `countDocumentFlow`, `transferDocumentFlow`,
/// `workforceDocumentFlow`) zeroes `canAct` together with
/// `canManage` when its purchase purpose is not granted — the exact
/// fact the routing producer already folds into `manage_blocked`.
/// JS truthiness applies to the blocker. No current step (or no
/// primary) never acts.
#[allow(clippy::too_many_arguments)]
pub fn flow_can_act(
    actor: &FlowResolutionActor,
    primary_user_id: Option<&str>,
    role: &str,
    allowed_roles: &[String],
    blocker: Option<&str>,
    manage_blocked: bool,
) -> bool {
    let blocked = blocker.is_some_and(|value| !value.is_empty());
    !blocked
        && !manage_blocked
        && matches!(primary_user_id, Some(id) if id == actor.user_id)
        && flow_role_allowed(actor, role, allowed_roles)
}

/// Retained current-step team name (`readFlow` step materialization):
/// a definition-level team name wins, then the primary person's
/// team, then the role with underscores spaced.
pub fn resolve_team_name(
    step_team_name: Option<&str>,
    primary_team_name: Option<&str>,
    role: &str,
) -> String {
    step_team_name
        .map(str::to_owned)
        .or_else(|| primary_team_name.map(str::to_owned))
        .unwrap_or_else(|| role.replace('_', " "))
}

/// The `current`/`blocker` subset of one resolved flow, before
/// `canManage` is attached by the batch driver. `has_current` is
/// `flow.current != null`; `blocker` keeps the retained string-or-null
/// shape.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedFlowFact {
    pub has_current: bool,
    pub blocker: Option<String>,
    /// The retained document decoration zeroed `canManage` for this
    /// item (purchase purpose not granted). The batch driver ANDs it
    /// with the shared `companyAuthority` fact.
    pub manage_blocked: bool,
}

/// The purchased-access subset a purchase guard returns (`undefined`
/// in TS when enforcement is disabled).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PurchasedAccess {
    pub new_work: bool,
    pub settle_existing: bool,
    pub history: bool,
}

/// Retained `countDocumentFlow`/`transferDocumentFlow` decoration:
/// `canAct = !access || (draft|rejected state ? newWork :
/// settleExisting)`; when `canAct` is false the view's `canManage`
/// is zeroed. Current/blocker are never changed by the decoration.
pub fn decoration_manage_blocked(access: Option<&PurchasedAccess>, state: &str) -> bool {
    match access {
        None => false,
        Some(access) => {
            let can_act = if state == "draft" || state == "rejected" {
                access.new_work
            } else {
                access.settle_existing
            };
            !can_act
        }
    }
}

/// One aligned routing fact, field-for-field the retained `FlowView`
/// routing subset: `can_manage` from `companyAuthority(actor)`,
/// `has_current`/`blocker` from the item's resolved flow.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RoutingFlowFact {
    pub can_manage: bool,
    pub has_current: bool,
    pub blocker: Option<String>,
}

/// Attach the shared `canManage` fact to the per-item resolved facts,
/// preserving index alignment (`None` stays `None`). A fact whose
/// decoration blocked management resolves `can_manage=false` even
/// when the shared authority read is true.
pub fn assemble(
    can_manage: bool,
    facts: Vec<Option<ResolvedFlowFact>>,
) -> Vec<Option<RoutingFlowFact>> {
    facts
        .into_iter()
        .map(|fact| {
            fact.map(|fact| RoutingFlowFact {
                can_manage: can_manage && !fact.manage_blocked,
                has_current: fact.has_current,
                blocker: fact.blocker,
            })
        })
        .collect()
}

/// The retained pre-resolution purchase guard for a kind, named after
/// the owner read `adapters/flow-routing.ts` awaits before resolving.
/// The guard itself belongs to the owning crate; the per-item resolver
/// contract includes it (a refusal is a `Forbidden`/`NotFound` business
/// error and skips the item), so composition can order guard-then-read
/// exactly like the retained adapter.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PurchaseGuard {
    /// `requireLegacyFinanceInvoiceFlow` (`invoice`).
    LegacyFinanceInvoice,
    /// `requireLegacyFinanceJournal` (`journal`).
    LegacyFinanceJournal,
    /// `requireExpensePurchasedHistory` (`expense`, actor-scoped).
    ExpenseHistory,
    /// `requireWorkforceFlowHistory` (`leave`).
    WorkforceHistory,
    /// `requireCommerceFlowHistory` (`order`).
    CommerceHistory,
    /// `requireCountPurchasedRead` (`stock_count`).
    CountPurchasedRead,
    /// `requireTransferPurchasedRead` (`transfer`).
    TransferPurchasedRead,
}

/// The exact retained guard table: seven kinds are guarded, the other
/// four (`staff_task`, `request`, `payroll`, `record`) resolve directly.
pub fn purchase_guard(kind: FlowKind) -> Option<PurchaseGuard> {
    match kind {
        FlowKind::Invoice => Some(PurchaseGuard::LegacyFinanceInvoice),
        FlowKind::Journal => Some(PurchaseGuard::LegacyFinanceJournal),
        FlowKind::Expense => Some(PurchaseGuard::ExpenseHistory),
        FlowKind::Leave => Some(PurchaseGuard::WorkforceHistory),
        FlowKind::Order => Some(PurchaseGuard::CommerceHistory),
        FlowKind::StockCount => Some(PurchaseGuard::CountPurchasedRead),
        FlowKind::Transfer => Some(PurchaseGuard::TransferPurchasedRead),
        FlowKind::StaffTask | FlowKind::Request | FlowKind::Payroll | FlowKind::Record => None,
    }
}

/// Exact retained step/view blocker strings (`application/flow-routing.ts`).
pub const BLOCKER_REPAIR: &str = "This document requires routing repair before proceeding.";
pub const BLOCKER_NO_ELIGIBLE: &str =
    "No eligible staff member. Configure active staff and role coverage.";
pub const BLOCKER_SELECT_PRIMARY: &str = "Select a primary staff member from the eligible team.";
pub const BLOCKER_INELIGIBLE_PRIMARY: &str =
    "The primary staff member is no longer eligible. Reassign with a reason.";

/// JavaScript truthiness for the retained string-or-null facts.
pub fn truthy(value: Option<&str>) -> bool {
    matches!(value, Some(value) if !value.is_empty())
}

/// Retained per-step blocker (`s.blocker ?? (primary ? null : selected ?
/// ineligible : candidates.length ? select : no-eligible)`), with JS
/// truthiness on `selected`.
pub fn step_blocker(
    definition_blocker: Option<&str>,
    has_primary: bool,
    selected: Option<&str>,
    candidates: usize,
) -> Option<String> {
    if let Some(blocker) = definition_blocker {
        return Some(blocker.to_owned());
    }
    if has_primary {
        return None;
    }
    if truthy(selected) {
        return Some(BLOCKER_INELIGIBLE_PRIMARY.to_owned());
    }
    if candidates > 0 {
        return Some(BLOCKER_SELECT_PRIMARY.to_owned());
    }
    Some(BLOCKER_NO_ELIGIBLE.to_owned())
}

/// Retained view blocker (`terminal ? null : str(row.blocked_reason) ||
/// current?.blocker || (!current ? repair : null)`), with JS truthiness.
pub fn flow_blocker(
    terminal: bool,
    blocked_reason: &str,
    current_blocker: Option<&str>,
    has_current: bool,
) -> Option<String> {
    if terminal {
        return None;
    }
    if !blocked_reason.is_empty() {
        return Some(blocked_reason.to_owned());
    }
    if truthy(current_blocker) {
        return current_blocker.map(str::to_owned);
    }
    if !has_current {
        return Some(BLOCKER_REPAIR.to_owned());
    }
    None
}

/// The marked initial-physical-stock count kinds, in the retained
/// detection order (service, POS, manufacturing, initial).
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum MarkedCountKind {
    Service,
    Pos,
    Manufacturing,
    Initial,
}

impl MarkedCountKind {
    pub const DETECTION_ORDER: [MarkedCountKind; 4] = [
        MarkedCountKind::Service,
        MarkedCountKind::Pos,
        MarkedCountKind::Manufacturing,
        MarkedCountKind::Initial,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            MarkedCountKind::Service => "service",
            MarkedCountKind::Pos => "pos",
            MarkedCountKind::Manufacturing => "manufacturing",
            MarkedCountKind::Initial => "initial",
        }
    }
}

/// One retained definition step before candidate/primary materialization.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StepDef {
    pub key: String,
    /// Retained definition action label (the current step's
    /// `nextAction` source for enrichment).
    pub action: String,
    pub role: String,
    /// Retained `allowedRoles` metadata (see `definitions()`).
    pub allowed_roles: Vec<String>,
    /// Retained definition-level team name, set only on the
    /// service-request `queued`/`in_progress` steps.
    pub team_name: Option<String>,
    pub ids: Vec<String>,
    pub preferred: Option<String>,
    /// Retained definition blocker, when the branch sets one
    /// (order invoicing supplier-matching gate).
    pub blocker: Option<String>,
}

/// One saved approval step fact the definitions read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ApprovalStepFact {
    pub stage: Option<String>,
    pub ordinal: i64,
    pub approver_user_id: String,
    pub state: String,
    pub authority: Option<String>,
    pub has_approver_pool: bool,
    pub snapshot_spending_policy: bool,
    pub has_department_policy: bool,
    /// Snapshot carries `departmentPolicyVersion` (any value) or a
    /// truthy `appointedPersonId`: the step is a personal approver.
    pub personal_approver: bool,
}

/// One fresh-route step fact (`expenseRoute` output subset).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExpenseRouteStepFact {
    pub user_id: String,
    pub authority: String,
    pub candidate_user_ids: Vec<String>,
    pub required_role: Option<String>,
    pub stage: Option<String>,
    pub snapshot_department_policy: bool,
}

/// The fresh expense route for one record with no saved steps.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ExpenseRouteFact {
    pub steps: Vec<ExpenseRouteStepFact>,
    pub blocked_reason: Option<String>,
}

/// One saved-route step from a request's `approval_json` route.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RequestRouteStepFact {
    pub stage: Option<String>,
    pub user_id: Option<String>,
    pub candidate_user_ids: Vec<String>,
    pub required_role: Option<String>,
    pub snapshot_department_policy: bool,
}

/// One saved approval decision from `approval_json`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RequestDecisionFact {
    pub stage: Option<String>,
    pub user_id: String,
}

/// Parsed `approval_json` for a non-service request: the saved
/// route (when present), decisions, current step, approval pool,
/// and the strict/policy verdicts the retained branch computes.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct RequestApprovalFact {
    pub route_steps: Option<Vec<RequestRouteStepFact>>,
    pub decisions: Vec<RequestDecisionFact>,
    pub current_step: Option<i64>,
    pub pool: Option<Vec<String>>,
    pub strict: bool,
    pub policy: bool,
}

fn snapshot_truthy(object: &serde_json::Map<String, serde_json::Value>, key: &str) -> bool {
    object.get(key).is_some_and(|value| match value {
        serde_json::Value::Bool(flag) => *flag,
        serde_json::Value::Number(number) => number.as_f64().is_some_and(|number| number != 0.0),
        serde_json::Value::String(text) => !text.is_empty(),
        serde_json::Value::Null => false,
        _ => true,
    })
}

/// Parse the retained `approval_json` shape. Empty text reads as the
/// retained `{}` default; malformed JSON fails like the retained
/// `JSON.parse` (non-skip propagation at the resolver).
pub fn parse_request_approval(text: &str) -> Result<RequestApprovalFact, BusinessError> {
    if text.is_empty() {
        return Ok(RequestApprovalFact::default());
    }
    let parsed: serde_json::Value = serde_json::from_str(text).map_err(|_| document_invalid())?;
    let Some(object) = parsed.as_object() else {
        return Ok(RequestApprovalFact::default());
    };
    let route_steps = object
        .get("route")
        .and_then(serde_json::Value::as_object)
        .and_then(|route| route.get("steps"))
        .and_then(serde_json::Value::as_array)
        .map(|steps| {
            steps
                .iter()
                .filter_map(|step| {
                    let step = step.as_object()?;
                    let snapshot = step.get("snapshot").and_then(serde_json::Value::as_object);
                    Some(RequestRouteStepFact {
                        stage: step
                            .get("stage")
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned),
                        user_id: step
                            .get("userId")
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned),
                        candidate_user_ids: step
                            .get("candidateUserIds")
                            .and_then(serde_json::Value::as_array)
                            .map(|ids| {
                                ids.iter()
                                    .filter_map(serde_json::Value::as_str)
                                    .map(str::to_owned)
                                    .collect()
                            })
                            .unwrap_or_default(),
                        required_role: step
                            .get("requiredRole")
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned),
                        snapshot_department_policy: snapshot.is_some_and(|snapshot| {
                            snapshot.contains_key("departmentPolicyVersion")
                        }),
                    })
                })
                .collect()
        });
    // Strict/policy verdicts from the raw snapshots (truthiness rules).
    let (strict, policy) = match object.get("route").and_then(serde_json::Value::as_object) {
        Some(route) => {
            let steps = route.get("steps").and_then(serde_json::Value::as_array);
            let mut strict = false;
            let mut policy = false;
            if let Some(steps) = steps {
                for step in steps {
                    if let Some(snapshot) = step
                        .as_object()
                        .and_then(|s| s.get("snapshot"))
                        .and_then(serde_json::Value::as_object)
                    {
                        if snapshot.contains_key("departmentPolicyVersion") {
                            policy = true;
                        }
                        if snapshot_truthy(snapshot, "spendingPolicy")
                            || snapshot.contains_key("departmentPolicyVersion")
                        {
                            strict = true;
                        }
                    }
                }
            }
            (strict, policy)
        }
        None => (false, false),
    };
    let decisions = object
        .get("decisions")
        .and_then(serde_json::Value::as_array)
        .map(|decisions| {
            decisions
                .iter()
                .filter_map(|decision| {
                    let decision = decision.as_object()?;
                    Some(RequestDecisionFact {
                        stage: decision
                            .get("stage")
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned),
                        user_id: decision
                            .get("userId")
                            .and_then(serde_json::Value::as_str)?
                            .to_owned(),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let pool = object
        .get("pool")
        .and_then(serde_json::Value::as_array)
        .map(|pool| {
            pool.iter()
                .filter_map(serde_json::Value::as_str)
                .map(str::to_owned)
                .collect()
        });
    Ok(RequestApprovalFact {
        route_steps,
        decisions,
        current_step: object
            .get("currentStep")
            .and_then(serde_json::Value::as_i64),
        pool,
        strict,
        policy,
    })
}

/// Owner facts `definitions()` reads for the four unguarded kinds,
/// supplied by the adapter's native reads. `role_pools` maps a workflow
/// role to its scoped eligible user ids (`expenseRoleUsers`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DefinitionInputs {
    pub instance_phase: Option<String>,
    pub instance_current_step: Option<i64>,
    /// Persisted `approval_instances.blocked_reason` of the latest
    /// instance (set from the route reason at legacy init), when read.
    pub instance_blocked_reason: Option<String>,
    pub approval_steps: Vec<ApprovalStepFact>,
    pub delegation_user_id: Option<String>,
    pub handler_ids: Vec<String>,
    pub lead_ids: Vec<String>,
    pub submitted_identity_ids: Vec<String>,
    pub payment_batch_status: Option<String>,
    pub payment_batch_created_by: Option<String>,
    pub role_pools: std::collections::BTreeMap<String, Vec<String>>,
    /// `peopleRequestRoute` steps, read only when no approval steps
    /// are saved (the retained definitions condition).
    pub leave_route_steps: Vec<LeaveRouteStep>,
    /// Stock-GL primary of the linked order flow (journal only).
    pub journal_source_primary: Option<String>,
    /// Commerce fulfillment witnesses for `order` (facts port).
    pub order_has_service_lines: bool,
    pub order_pending: bool,
    pub order_ready: bool,
    pub order_stock_gl: bool,
    /// Invoice facts from the bound ports: the linked request's
    /// requester/creator and parsed spending decisions, the linked
    /// journal's `posted_by`, the strict `spendingPolicy` verdict,
    /// the raw `spendingUsers` pools (finance approvers / treasurers),
    /// and the invoice outstanding amount. Absent request fields read
    /// as the retained `undefined`, which only ever excludes nothing.
    pub invoice_requester_user_id: Option<String>,
    pub invoice_request_created_by: Option<String>,
    pub invoice_decision_user_ids: Vec<String>,
    pub invoice_journal_posted_by: Option<String>,
    pub invoice_strict: bool,
    pub invoice_spending_accountants: Vec<String>,
    pub invoice_spending_treasurers: Vec<String>,
    pub invoice_outstanding_minor: Option<i64>,
    /// Whether an approval instance row was found (expense pool
    /// candidates only run against a saved instance).
    pub has_instance: bool,
    pub expense_route: Option<ExpenseRouteFact>,
    pub expense_pool_candidates: std::collections::BTreeMap<i64, Vec<String>>,
    pub expense_spending_finance: Vec<String>,
    pub expense_spending_treasury: Vec<String>,
    pub expense_journal_posted_by: Option<String>,
    /// Non-service request inputs: the parsed approval, the fresh
    /// purchase route (only when no saved route exists), the
    /// department-only fallback route, and per-step spending pools
    /// keyed by route-step index (undecided steps only).
    pub request_approval: Option<RequestApprovalFact>,
    pub request_fresh_route: Option<ExpenseRouteFact>,
    pub request_department_route: Option<ExpenseRouteFact>,
    pub request_step_pools: std::collections::BTreeMap<usize, Vec<String>>,
    /// Service-request team display name (`readDefinitionsTeam`),
    /// applied to the `queued`/`in_progress` steps only.
    pub request_team_name: Option<String>,
}

/// The commerce facts of one `order` flow item (workflow mirror of
/// the Commerce port's `CommerceOrderFlowFacts` record subset).
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct OrderFlowFacts {
    pub has_service_lines: bool,
    pub fulfillment_pending: bool,
    pub fulfillment_ready: bool,
    pub fulfillment_stock_gl: bool,
}

/// One retained `FlowStep` candidate person (`FlowPerson` subset):
/// canonical user id, display name, team id (the roster
/// `department_id`, `None` for assignment-only members) and team
/// display name.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FlowCandidateFact {
    pub user_id: String,
    pub name: String,
    pub team_id: Option<String>,
    pub team_name: String,
}

/// One resolved order flow step (retained FlowView step subset):
/// the step key, its selected primary (canonical user id +
/// display name) and its effective blocker. Steps are returned
/// for every defined step in retained order; `primary_user_id`
/// is `None` when the selected user is not among the step's
/// candidates (the retained `FlowStep.primary` null rule).
///
/// The retained `FlowStep` fields (`action`, `role`,
/// `allowedRoles`, resolved `teamName`, `candidates`, `status`)
/// ride along additively so the full FlowView JSON can be
/// assembled owner-locally (see `adapters::flow_resolution`
/// `resolve_flow_view`); existing per-step consumers read only
/// the original subset.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OrderFlowStepFact {
    pub key: String,
    pub primary_user_id: Option<String>,
    pub primary_name: Option<String>,
    pub blocker: Option<String>,
    /// Retained definition action label (`FlowStep.action`).
    pub action: String,
    /// Retained definition role (`FlowStep.role`).
    pub role: String,
    /// Retained `allowedRoles` metadata (`FlowStep.allowedRoles`).
    pub allowed_roles: Vec<String>,
    /// Resolved `FlowStep.teamName` (definition team name, then
    /// the primary person's team, then the spaced role).
    pub team_name: String,
    /// Retained candidate people in retained order (deduplicated
    /// canonical principals present in the known roster).
    pub candidates: Vec<FlowCandidateFact>,
    /// Retained step status: `current`, `recorded` or `upcoming`.
    /// The history arm only fires when the caller read history
    /// (the view path always does).
    pub status: String,
}

/// One linked-request fact of an `invoice` flow item (workflow
/// mirror of the Records port's `DefinitionsRequestFact` subset).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InvoiceRequestFact {
    pub requester_user_id: String,
    pub created_by: String,
    pub approval_json: Option<String>,
}

/// JS truthiness for a parsed JSON value (`snapshot?.spendingPolicy`).
fn json_truthy(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::Null => false,
        serde_json::Value::Bool(flag) => *flag,
        serde_json::Value::Number(number) => number.as_f64().is_none_or(|number| number != 0.0),
        serde_json::Value::String(text) => !text.is_empty(),
        serde_json::Value::Array(_) | serde_json::Value::Object(_) => true,
    }
}

/// Retained invoice savedApproval parse (`JSON.parse(request.approval_json)`
/// in the invoice branch of `definitions()`): the strict verdict is
/// `route.steps.some(s => s.snapshot?.spendingPolicy)` under JS
/// truthiness, and the payer exclusions carry every decision's
/// `userId`. A missing or null approval reads as no saved approval;
/// non-object JSON has no route or decisions, exactly like the
/// retained optional chaining. Invalid JSON is the native document
/// failure (`FLOW_DOCUMENT_INVALID`), matching the snapshot reads.
pub fn parse_invoice_approval(
    approval_json: Option<&str>,
) -> Result<(bool, Vec<String>), BusinessError> {
    let Some(text) = approval_json.filter(|text| !text.trim().is_empty()) else {
        return Ok((false, Vec::new()));
    };
    let parsed: serde_json::Value = serde_json::from_str(text).map_err(|_| document_invalid())?;
    let Some(saved) = parsed.as_object() else {
        return Ok((false, Vec::new()));
    };
    let strict = saved
        .get("route")
        .and_then(|route| route.get("steps"))
        .and_then(serde_json::Value::as_array)
        .is_some_and(|steps| {
            steps.iter().any(|step| {
                step.get("snapshot")
                    .and_then(|snapshot| snapshot.get("spendingPolicy"))
                    .is_some_and(json_truthy)
            })
        });
    let decisions = saved
        .get("decisions")
        .and_then(serde_json::Value::as_array)
        .map(|decisions| {
            decisions
                .iter()
                .filter_map(|decision| decision.get("userId"))
                .filter_map(serde_json::Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    Ok((strict, decisions))
}

/// Retained decoration new-work predicate (`commerceWorkAccess`):
/// draft/submitted, or a confirmed quote.
pub fn commerce_flow_new_work(kind: &str, state: &str) -> bool {
    state == "draft" || state == "submitted" || (kind == "quote" && state == "confirmed")
}

/// Retained `commerceDocumentFlow` can-act result replicated from
/// the Commerce port (`commerce_flow_manage_blocked` semantics):
/// disabled enforcement leaves the view unchanged.
/// Retained payroll decoration refusal (`payrollDocumentFlow`):
/// an enforced access fact without history refuses the whole read
/// (`PACKAGE_REQUIRED`); shadow reads grant every purpose and
/// disabled enforcement carries no fact, so neither refuses.
pub fn payroll_history_denied(access: Option<&PurchasedAccess>) -> bool {
    matches!(access, Some(access) if !access.history)
}

/// Retained payroll decoration manage block: a granted history fact
/// without settle-existing zeroes `canManage`, with no state
/// dependence (unlike the inventory/expense decorations).
pub fn payroll_manage_blocked(access: Option<&PurchasedAccess>) -> bool {
    matches!(access, Some(access) if !access.settle_existing)
}

pub fn commerce_decoration_manage_blocked(
    access: Option<&PurchasedAccess>,
    kind: &str,
    state: &str,
) -> bool {
    match access {
        None => false,
        Some(access) => {
            !(if commerce_flow_new_work(kind, state) {
                access.new_work
            } else {
                access.settle_existing
            })
        }
    }
}

/// One `peopleRequestRoute` step for a leave with no saved steps.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeaveRouteStep {
    pub authority: String,
    pub user_id: String,
}

/// One active-staff fact for the reporting chain.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StaffPersonFact {
    pub person_id: String,
    pub user_id: String,
    pub manager_person_id: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub self_service_top_level: bool,
}

fn reporting_conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

/// Retained `reportingChain` (`operations-server/domain/staff-policy`):
/// walk `manager_person_id` from the requester, requiring exactly one
/// active engagement per manager.
pub fn reporting_chain(
    people: &[StaffPersonFact],
    person_id: &str,
) -> Result<Vec<StaffPersonFact>, BusinessError> {
    let mut chain = Vec::new();
    let mut seen: std::collections::HashSet<String> =
        std::collections::HashSet::from([person_id.to_owned()]);
    let mut next: Option<String> = people
        .iter()
        .find(|person| person.person_id == person_id)
        .and_then(|person| person.manager_person_id.clone());
    while next.is_some() {
        let manager_id = next.clone().unwrap();
        let manager_id = manager_id.as_str();
        if seen.contains(manager_id) {
            return Err(reporting_conflict(
                "REPORTING_CYCLE",
                "A reporting cycle must be corrected before submission.",
            ));
        }
        seen.insert(manager_id.to_owned());
        let matches: Vec<&StaffPersonFact> = people
            .iter()
            .filter(|person| person.person_id == manager_id)
            .collect();
        if matches.len() != 1 {
            return Err(reporting_conflict(
                "MANAGER_UNAVAILABLE",
                "The reporting manager needs one active engagement and account.",
            ));
        }
        let manager = matches[0].clone();
        next = manager.manager_person_id.clone();
        chain.push(manager);
        if chain.len() > 100 {
            return Err(reporting_conflict(
                "REPORTING_CYCLE",
                "The reporting chain is too deep to resolve safely.",
            ));
        }
    }
    Ok(chain)
}

/// The retained `definitions()` result subset: steps, remapped current
/// key and terminal flag.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Definitions {
    pub steps: Vec<StepDef>,
    pub current: String,
    pub terminal: bool,
}

fn field<'a>(row: &'a std::collections::BTreeMap<String, String>, name: &str) -> &'a str {
    row.get(name).map(String::as_str).unwrap_or("")
}

fn first_truthy<'a>(
    row: &'a std::collections::BTreeMap<String, String>,
    names: &[&str],
) -> &'a str {
    for name in names {
        let value = field(row, name);
        if !value.is_empty() {
            return value;
        }
    }
    ""
}

fn document_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FLOW_DOCUMENT_INVALID",
        "The workflow document facts are invalid.",
    )
}

fn string_array(value: &str) -> Result<Vec<String>, BusinessError> {
    if value.is_empty() {
        return Ok(Vec::new());
    }
    let parsed: serde_json::Value = serde_json::from_str(value).map_err(|_| document_invalid())?;
    let entries = parsed.as_array().ok_or_else(document_invalid)?;
    entries
        .iter()
        .map(|entry| {
            entry
                .as_str()
                .map(str::to_owned)
                .ok_or_else(document_invalid)
        })
        .collect()
}

/// Exact port of the `staff_task`, `request` (service rows), `payroll`,
/// `record`, `leave`, `order`, `invoice`, `journal`, `stock_count` and
/// `transfer` branches of `definitions()` in
/// `application/flow-routing.ts`, including the common scope/owner/
/// terminal derivation and each branch's current remap. `expense` and
/// non-service requests are not defined here (the adapter refuses
/// them before calling).
pub fn definitions(
    kind: FlowKind,
    row: &std::collections::BTreeMap<String, String>,
    inputs: &DefinitionInputs,
) -> Result<Definitions, BusinessError> {
    let owner = first_truthy(
        row,
        &[
            "requester_user_id",
            "claimant_user_id",
            "creator_user_id",
            "created_by",
        ],
    )
    .to_owned();
    let draft_owner = {
        let created = first_truthy(row, &["created_by", "creator_user_id"]);
        if created.is_empty() {
            owner.clone()
        } else {
            created.to_owned()
        }
    };
    let excluded: std::collections::HashSet<&str> = [
        owner.as_str(),
        field(row, "created_by"),
        field(row, "prepared_by"),
    ]
    .into_iter()
    .collect();
    // Retained `candidateRoles` WeakMap, keyed by candidate-list
    // contents (the retained keys by array identity): `roles()`
    // registers the post-exclusion ids it returns; a caller that
    // filters the list afterwards gets a new array and misses the
    // registry in TS, exactly as the contents key misses here, with
    // two documented exceptions handled at their call sites
    // (payroll `in_review`/`payment_draft`, where TS splices the
    // registered array in place).
    let candidate_roles =
        std::cell::RefCell::new(std::collections::BTreeMap::<Vec<String>, Vec<String>>::new());
    let role_ids = |names: &[&str], independent: bool| -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        for name in names {
            for id in inputs.role_pools.get(*name).into_iter().flatten() {
                let id = id.clone();
                if !ids.contains(&id) && !(independent && excluded.contains(id.as_str())) {
                    ids.push(id);
                }
            }
        }
        candidate_roles.borrow_mut().insert(
            ids.clone(),
            names.iter().map(|name| (*name).to_owned()).collect(),
        );
        ids
    };
    // Retained `add()` allowedRoles default when the candidate list
    // carries no registered roles.
    let default_allowed_roles = |key: &str, role: &str| -> Vec<String> {
        if key == "draft" && matches!(kind, FlowKind::StockCount | FlowKind::Transfer) {
            vec![
                "warehouse_manager".to_owned(),
                "operations_manager".to_owned(),
                "holding_owner".to_owned(),
            ]
        } else if key == "draft" && kind == FlowKind::Order {
            vec![
                role.to_owned(),
                if role == "purchasing_operator" {
                    "purchasing_manager".to_owned()
                } else {
                    "sales_manager".to_owned()
                },
                "holding_owner".to_owned(),
            ]
        } else if [
            "requester",
            "assignee",
            "team_lead",
            "team_member",
            "personal_approver",
        ]
        .contains(&role)
        {
            Vec::new()
        } else {
            vec![if role == "named" || role == "department" {
                "people_manager".to_owned()
            } else {
                role.to_owned()
            }]
        }
    };
    let step =
        |key: &str, action: String, role: &str, ids: Vec<String>, preferred: Option<String>| {
            let allowed_roles = candidate_roles
                .borrow()
                .get(&ids)
                .cloned()
                .unwrap_or_else(|| default_allowed_roles(key, role));
            StepDef {
                key: key.to_owned(),
                action,
                role: role.to_owned(),
                allowed_roles,
                team_name: None,
                ids,
                preferred,
                blocker: None,
            }
        };

    let mut current = first_truthy(row, &["workflow_stage", "state", "status"]).to_owned();
    let mut terminal = !field(row, "cancelled_at").is_empty()
        || [
            "cancelled",
            "completed",
            "closed",
            "reimbursed",
            "reversed",
            "void",
        ]
        .contains(&current.as_str());
    let mut steps: Vec<StepDef> = Vec::new();

    match kind {
        FlowKind::StaffTask => {
            steps.push(step(
                "draft",
                "Prepare and submit".to_owned(),
                "requester",
                vec![draft_owner.clone()],
                Some(draft_owner.clone()),
            ));
            let assigned = inputs
                .approval_steps
                .iter()
                .any(|step| step.has_department_policy);
            let phase = inputs.instance_phase.clone();
            let start_steps: Vec<String> = if assigned && phase.as_deref() == Some("start") {
                inputs
                    .approval_steps
                    .iter()
                    .map(|step| step.approver_user_id.clone())
                    .collect()
            } else {
                string_array(field(row, "start_approvers_json"))?
            };
            for (index, id) in start_steps.iter().enumerate() {
                let department = assigned
                    && phase.as_deref() == Some("start")
                    && inputs
                        .approval_steps
                        .get(index)
                        .is_some_and(|s| s.stage.as_deref() == Some("department_approval"));
                steps.push(step(
                    &format!("start_{index}"),
                    if department {
                        "Department approval".to_owned()
                    } else {
                        "Approve task start".to_owned()
                    },
                    "personal_approver",
                    vec![id.clone()],
                    Some(id.clone()),
                ));
            }
            let work_owner = inputs
                .delegation_user_id
                .clone()
                .unwrap_or_else(|| field(row, "assignee_user_id").to_owned());
            steps.push(step(
                "work",
                "Start / complete assigned work".to_owned(),
                "assignee",
                vec![work_owner.clone()],
                Some(work_owner),
            ));
            let completion_steps: Vec<String> =
                if assigned && phase.as_deref() == Some("completion") {
                    inputs
                        .approval_steps
                        .iter()
                        .map(|step| step.approver_user_id.clone())
                        .collect()
                } else {
                    string_array(field(row, "completion_approvers_json"))?
                };
            for (index, id) in completion_steps.iter().enumerate() {
                let department = assigned
                    && phase.as_deref() == Some("completion")
                    && inputs
                        .approval_steps
                        .get(index)
                        .is_some_and(|s| s.stage.as_deref() == Some("department_approval"));
                steps.push(step(
                    &format!("completion_{index}"),
                    if department {
                        "Department approval".to_owned()
                    } else {
                        "Approve task completion".to_owned()
                    },
                    "personal_approver",
                    vec![id.clone()],
                    Some(id.clone()),
                ));
            }
            let current_step = inputs.instance_current_step.unwrap_or(0);
            current = match current.as_str() {
                "start_approval" => format!("start_{current_step}"),
                "completion_approval" => format!("completion_{current_step}"),
                "ready" | "in_progress" | "rework" => "work".to_owned(),
                _ => current,
            };
            // Rerouted named approvals remain authoritative.
            let phase_key = phase.as_deref().unwrap_or("undefined");
            for approval in &inputs.approval_steps {
                let key = format!("{phase_key}_{}", approval.ordinal);
                if let Some(definition) = steps.iter_mut().find(|step| step.key == key) {
                    definition.ids = vec![approval.approver_user_id.clone()];
                    definition.preferred = Some(approval.approver_user_id.clone());
                }
            }
        }
        FlowKind::Request => {
            steps.push(step(
                "draft",
                "Prepare and submit request".to_owned(),
                "requester",
                vec![draft_owner.clone()],
                Some(draft_owner.clone()),
            ));
            if field(row, "kind") != "service" {
                let approval = inputs.request_approval.clone().unwrap_or_default();
                let fresh = inputs.request_fresh_route.as_ref();
                if approval.strict || fresh.is_some() {
                    // Unified purchase-step source: saved route when
                    // present, else the fresh route's steps.
                    struct SourceStep {
                        stage: Option<String>,
                        user_id: Option<String>,
                        required_role: Option<String>,
                        snapshot_department_policy: bool,
                    }
                    let source: Vec<SourceStep> = match &approval.route_steps {
                        Some(saved) => saved
                            .iter()
                            .map(|step| SourceStep {
                                stage: step.stage.clone(),
                                user_id: step.user_id.clone(),
                                required_role: step.required_role.clone(),
                                snapshot_department_policy: step.snapshot_department_policy,
                            })
                            .collect(),
                        None => fresh
                            .map(|fresh| {
                                fresh
                                    .steps
                                    .iter()
                                    .map(|step| SourceStep {
                                        stage: step.stage.clone(),
                                        user_id: Some(step.user_id.clone()),
                                        required_role: step.required_role.clone(),
                                        snapshot_department_policy: step.snapshot_department_policy,
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                    };
                    for (index, source_step) in source.iter().enumerate() {
                        let decision = approval
                            .decisions
                            .iter()
                            .find(|decision| decision.stage == source_step.stage);
                        let ids: Vec<String> = match decision {
                            Some(decision) => vec![decision.user_id.clone()],
                            None => inputs
                                .request_step_pools
                                .get(&index)
                                .cloned()
                                .unwrap_or_default(),
                        };
                        let preferred = match decision {
                            Some(decision) => Some(decision.user_id.clone()),
                            None => source_step.user_id.clone(),
                        };
                        let key = if approval.policy {
                            format!("purchase_{index}")
                        } else {
                            format!(
                                "purchase_{}",
                                source_step.stage.as_deref().unwrap_or("undefined")
                            )
                        };
                        let label = match source_step.stage.as_deref() {
                            Some("department_approval") => "Approve business purpose",
                            Some("accounts_review") => "Prepare planned spending details",
                            Some("accounts_approval") => "Approve planned spending before ordering",
                            _ => "Approve spending",
                        };
                        steps.push(step(
                            &key,
                            label.to_owned(),
                            if source_step.snapshot_department_policy {
                                "personal_approver"
                            } else {
                                source_step
                                    .required_role
                                    .as_deref()
                                    .unwrap_or("people_manager")
                            },
                            ids,
                            preferred,
                        ));
                    }
                    if current == "awaiting_approval" {
                        current = if approval.policy {
                            format!("purchase_{}", approval.current_step.unwrap_or(0))
                        } else {
                            format!(
                                "purchase_{}",
                                source
                                    .get(
                                        usize::try_from(approval.current_step.unwrap_or(0))
                                            .unwrap_or(usize::MAX)
                                    )
                                    .and_then(|step| step.stage.as_deref())
                                    .unwrap_or("undefined")
                            )
                        };
                    }
                } else {
                    let ids: Vec<String> = inputs
                        .request_department_route
                        .as_ref()
                        .and_then(|route| route.steps.first())
                        .map(|step| {
                            step.candidate_user_ids
                                .iter()
                                .filter(|id| {
                                    approval.pool.as_ref().is_none_or(|pool| pool.contains(*id))
                                })
                                .cloned()
                                .collect()
                        })
                        .unwrap_or_default();
                    steps.push(step(
                        "awaiting_approval",
                        "Approve department request".to_owned(),
                        "people_manager",
                        ids,
                        None,
                    ));
                }
            }
            // Retained `s.teamName = team?.name` on the two team steps.
            let mut queued = step(
                "queued",
                "Assign request to a team member".to_owned(),
                "team_lead",
                inputs.lead_ids.clone(),
                None,
            );
            queued.team_name = inputs.request_team_name.clone();
            steps.push(queued);
            let assignee = field(row, "assignee_user_id");
            let mut in_progress = step(
                "in_progress",
                "Handle request and record outcome".to_owned(),
                "team_member",
                inputs.handler_ids.clone(),
                if assignee.is_empty() {
                    None
                } else {
                    Some(assignee.to_owned())
                },
            );
            in_progress.team_name = inputs.request_team_name.clone();
            steps.push(in_progress);
            steps.push(step(
                "waiting_requester",
                "Reply with the requested information".to_owned(),
                "requester",
                vec![owner.clone()],
                Some(owner.clone()),
            ));
            steps.push(step(
                "confirm",
                "Confirm the completed work".to_owned(),
                "requester",
                vec![owner.clone()],
                Some(owner.clone()),
            ));
            current = match current.as_str() {
                "returned" | "draft" => "draft".to_owned(),
                "resolved" | "fulfilled" => "confirm".to_owned(),
                _ => current,
            };
            terminal = terminal || current == "rejected";
        }
        FlowKind::Payroll => {
            let preparers = role_ids(&["payroll_preparer", "hr_admin"], false);
            steps.push(step(
                "calculate",
                "Calculate payroll preview".to_owned(),
                "payroll_preparer",
                preparers.clone(),
                None,
            ));
            steps.push(step(
                "preview",
                "Check payroll and submit review".to_owned(),
                "payroll_preparer",
                preparers,
                None,
            ));
            let approvers: Vec<String> = role_ids(&["payroll_approver", "people_manager"], true)
                .into_iter()
                .filter(|id| !inputs.submitted_identity_ids.contains(id))
                .collect();
            // TS splices the registered candidate array in place, so
            // `allowedRoles` keeps both registered roles.
            let mut in_review = step(
                "in_review",
                "Review and approve payroll".to_owned(),
                "payroll_approver",
                approvers,
                None,
            );
            in_review.allowed_roles =
                vec!["payroll_approver".to_owned(), "people_manager".to_owned()];
            steps.push(in_review);
            steps.push(step(
                "approved",
                "Post payroll GL and prepare payment".to_owned(),
                "finance_approver",
                role_ids(&["finance_approver", "holding_owner"], true),
                None,
            ));
            steps.push(step(
                "posted",
                "Prepare payroll payment batch".to_owned(),
                "finance_approver",
                role_ids(&["finance_approver", "treasury"], true),
                None,
            ));
            let batch_created_by = inputs
                .payment_batch_created_by
                .as_ref()
                .filter(|created| !created.is_empty());
            let payment_approvers: Vec<String> = role_ids(&["finance_approver", "treasury"], true)
                .into_iter()
                .filter(|id| batch_created_by != Some(id))
                .collect();
            // Same in-place splice as `in_review` above.
            let mut payment_draft = step(
                "payment_draft",
                "Approve payroll payment batch".to_owned(),
                "finance_approver",
                payment_approvers,
                None,
            );
            payment_draft.allowed_roles =
                vec!["finance_approver".to_owned(), "treasury".to_owned()];
            steps.push(payment_draft);
            for (key, action) in [
                ("payment_approved", "Export payroll payment instruction"),
                ("payment_exported", "Confirm payroll payment results"),
                ("payment_partially_settled", "Retry failed payroll payments"),
                ("payment_settled", "Payroll payment settled"),
            ] {
                let role = if key == "payment_approved" {
                    "finance_approver"
                } else {
                    "treasury"
                };
                steps.push(step(
                    key,
                    action.to_owned(),
                    role,
                    role_ids(&["treasury"], true),
                    None,
                ));
            }
            if ["draft", "calculating", "failed"].contains(&current.as_str()) {
                current = "calculate".to_owned();
            } else if current == "posted" {
                current = match inputs.payment_batch_status.as_deref() {
                    Some("draft") => "payment_draft",
                    Some("approved") => "payment_approved",
                    Some("exported") => "payment_exported",
                    Some("partially_settled") => "payment_partially_settled",
                    Some("settled") => "payment_settled",
                    _ => "posted",
                }
                .to_owned();
            }
            terminal = terminal || inputs.payment_batch_status.as_deref() == Some("settled");
        }
        FlowKind::Expense => {
            let status = field(row, "status");
            if field(row, "workflow_version").parse::<i64>().unwrap_or(0) != 2 {
                current = match status {
                    "draft" | "rejected" => "draft",
                    "in_review" => "department_approval",
                    "approved" => "gl_posting",
                    "posted" => "payment",
                    "reimbursed" => "completed",
                    _ => current.as_str(),
                }
                .to_owned();
            }
            steps.push(step(
                "draft",
                "Prepare and submit claim".to_owned(),
                "requester",
                vec![draft_owner.clone()],
                Some(draft_owner.clone()),
            ));
            let saved = &inputs.approval_steps;
            let fresh = inputs.expense_route.as_ref();
            let policy_saved: Vec<&ApprovalStepFact> = saved
                .iter()
                .filter(|s| {
                    s.stage.as_deref() == Some("department_approval") && s.has_department_policy
                })
                .collect();
            let proposed: Vec<&ExpenseRouteStepFact> = fresh
                .map(|fresh| {
                    fresh
                        .steps
                        .iter()
                        .filter(|s| {
                            s.stage.as_deref() == Some("department_approval")
                                && s.snapshot_department_policy
                        })
                        .collect()
                })
                .unwrap_or_default();
            if !policy_saved.is_empty() || !proposed.is_empty() {
                let named = |user: &str| -> (Vec<String>, Option<String>) {
                    if user.is_empty() {
                        (Vec::new(), None)
                    } else {
                        (vec![user.to_owned()], Some(user.to_owned()))
                    }
                };
                if !policy_saved.is_empty() {
                    for (index, saved_step) in policy_saved.iter().enumerate() {
                        let (ids, preferred) = named(&saved_step.approver_user_id);
                        steps.push(step(
                            &format!("department_approval_{index}"),
                            format!("Department approval · step {}", index + 1),
                            "personal_approver",
                            ids,
                            preferred,
                        ));
                    }
                } else {
                    for (index, proposed_step) in proposed.iter().enumerate() {
                        let (ids, preferred) = named(&proposed_step.user_id);
                        steps.push(step(
                            &format!("department_approval_{index}"),
                            format!("Department approval · step {}", index + 1),
                            "personal_approver",
                            ids,
                            preferred,
                        ));
                    }
                }
                if current == "department_approval" {
                    current = format!(
                        "department_approval_{}",
                        inputs.instance_current_step.unwrap_or(0)
                    );
                }
            }
            for (index, key, role, label) in [
                (
                    0,
                    "department_approval",
                    "people_manager",
                    "Approve business purpose",
                ),
                (
                    1,
                    "accounts_review",
                    "finance_preparer",
                    "Prepare and check Debit / Credit",
                ),
                (
                    2,
                    "accounts_approval",
                    "finance_approver",
                    "Approve accounting preparation",
                ),
            ] {
                if key == "department_approval"
                    && (!policy_saved.is_empty() || !proposed.is_empty())
                {
                    continue;
                }
                let saved_step = saved
                    .iter()
                    .find(|s| s.stage.as_deref() == Some(key))
                    .or_else(|| {
                        if saved
                            .iter()
                            .any(|s| s.stage.as_ref().is_some_and(|stage| !stage.is_empty()))
                        {
                            None
                        } else {
                            saved.get(index)
                        }
                    });
                let proposed_step = fresh
                    .and_then(|fresh| fresh.steps.iter().find(|s| s.stage.as_deref() == Some(key)));
                if key == "department_approval" && saved_step.is_none() {
                    let skip = !saved.is_empty()
                        || (fresh.is_some_and(|fresh| {
                            fresh.blocked_reason.is_none() && proposed_step.is_none()
                        }));
                    if skip {
                        continue;
                    }
                }
                let (ids, preferred) = if let Some(saved_step) = saved_step {
                    let ids = if saved_step.state == "approved" {
                        vec![saved_step.approver_user_id.clone()]
                    } else if saved_step.has_approver_pool && inputs.has_instance {
                        inputs
                            .expense_pool_candidates
                            .get(&saved_step.ordinal)
                            .cloned()
                            .unwrap_or_default()
                    } else {
                        vec![saved_step.approver_user_id.clone()]
                    };
                    let preferred = if !saved_step.has_approver_pool {
                        Some(saved_step.approver_user_id.clone())
                    } else {
                        None
                    };
                    (ids, preferred)
                } else if let Some(proposed_step) = proposed_step {
                    let ids = if proposed_step.candidate_user_ids.is_empty() {
                        vec![proposed_step.user_id.clone()]
                    } else {
                        proposed_step.candidate_user_ids.clone()
                    };
                    (ids, None)
                } else {
                    (Vec::new(), None)
                };
                let mut definition = step(key, label.to_owned(), role, ids.clone(), preferred);
                if ids.is_empty() {
                    definition.blocker = fresh.and_then(|fresh| fresh.blocked_reason.clone());
                }
                steps.push(definition);
            }
            let prepared_by =
                serde_json::from_str::<serde_json::Value>(field(row, "accounting_json"))
                    .ok()
                    .and_then(|value| {
                        value
                            .get("preparedBy")
                            .and_then(serde_json::Value::as_str)
                            .map(str::to_owned)
                    })
                    .unwrap_or_default();
            let strict = saved.iter().any(|s| s.snapshot_spending_policy);
            let decisions: std::collections::HashSet<&str> = saved
                .iter()
                .filter(|s| s.state == "approved")
                .map(|s| s.approver_user_id.as_str())
                .collect();
            let posters: Vec<String> = (if strict {
                inputs.expense_spending_finance.clone()
            } else {
                role_ids(&["finance_approver"], true)
            })
            .into_iter()
            .filter(|id| !excluded.contains(id.as_str()) && id != &prepared_by)
            .collect();
            let approved_by = field(row, "approved_by");
            steps.push(step(
                "gl_posting",
                "Review and post balanced GL".to_owned(),
                "finance_approver",
                posters,
                if approved_by.is_empty() {
                    None
                } else {
                    Some(approved_by.to_owned())
                },
            ));
            let mut payers: Vec<String> = (if strict {
                inputs.expense_spending_treasury.clone()
            } else {
                role_ids(&["treasury"], true)
            })
            .into_iter()
            .filter(|id| {
                !excluded.contains(id.as_str())
                    && id != &prepared_by
                    && id != approved_by
                    && !decisions.contains(id.as_str())
            })
            .collect();
            if let Some(posted_by) = &inputs.expense_journal_posted_by {
                payers.retain(|id| id != posted_by);
            }
            steps.push(step(
                "payment",
                "Record payment and settle payable".to_owned(),
                "treasury",
                payers,
                None,
            ));
            if status == "rejected" {
                current = "draft".to_owned();
            }
        }
        FlowKind::Leave => {
            steps.push(step(
                "draft",
                "Prepare and submit".to_owned(),
                "requester",
                vec![draft_owner.clone()],
                Some(draft_owner.clone()),
            ));
            if !inputs.approval_steps.is_empty() {
                for approval in &inputs.approval_steps {
                    let authority = approval.authority.as_deref().unwrap_or("");
                    steps.push(step(
                        &format!("approval_{}", approval.ordinal),
                        if authority == "hr_admin" {
                            "HR approval".to_owned()
                        } else {
                            "Department approval".to_owned()
                        },
                        if approval.personal_approver {
                            "personal_approver"
                        } else {
                            authority
                        },
                        vec![approval.approver_user_id.clone()],
                        Some(approval.approver_user_id.clone()),
                    ));
                }
            } else {
                for (index, route_step) in inputs.leave_route_steps.iter().enumerate() {
                    steps.push(step(
                        &format!("approval_{index}"),
                        if route_step.authority == "hr_admin" {
                            "HR approval".to_owned()
                        } else {
                            "Department approval".to_owned()
                        },
                        &route_step.authority,
                        vec![route_step.user_id.clone()],
                        Some(route_step.user_id.clone()),
                    ));
                }
            }
            current = match current.as_str() {
                "pending_approval" => {
                    format!("approval_{}", inputs.instance_current_step.unwrap_or(0))
                }
                "rejected" => "draft".to_owned(),
                _ => current,
            };
            terminal = terminal || current == "approved";
        }
        FlowKind::Order => {
            let purchase = field(row, "kind") == "purchase";
            let quote = field(row, "kind") == "quote";
            steps.push(step(
                "draft",
                "Prepare and submit order".to_owned(),
                if purchase {
                    "purchasing_operator"
                } else {
                    "sales_operator"
                },
                vec![owner.clone()],
                Some(owner.clone()),
            ));
            steps.push(step(
                "submitted",
                "Approve order".to_owned(),
                if purchase {
                    "purchasing_manager"
                } else {
                    "sales_manager"
                },
                role_ids(
                    if purchase {
                        &["purchasing_manager", "holding_owner"]
                    } else {
                        &["sales_manager", "holding_owner"]
                    },
                    true,
                ),
                None,
            ));
            steps.push(step(
                "confirmed",
                if quote {
                    "Convert quotation to sales order".to_owned()
                } else if purchase {
                    "Receive goods".to_owned()
                } else {
                    "Deliver goods / confirm completed services".to_owned()
                },
                if quote {
                    "sales_operator"
                } else {
                    "warehouse_manager"
                },
                if quote {
                    role_ids(&["sales_operator", "sales_manager", "holding_owner"], false)
                } else if purchase || !inputs.order_has_service_lines {
                    role_ids(
                        &["warehouse_manager", "operations_manager", "holding_owner"],
                        false,
                    )
                } else {
                    role_ids(
                        &[
                            "sales_operator",
                            "sales_manager",
                            "warehouse_manager",
                            "operations_manager",
                            "holding_owner",
                        ],
                        false,
                    )
                },
                None,
            ));
            steps.push(step(
                "stock_gl",
                "Review and post goods movement GL".to_owned(),
                "finance_approver",
                role_ids(&["finance_approver", "holding_owner"], true),
                None,
            ));
            steps.push(step(
                "invoicing",
                "Prepare invoice for independent GL review".to_owned(),
                "finance_preparer",
                role_ids(
                    &["finance_preparer", "finance_approver", "holding_owner"],
                    false,
                ),
                None,
            ));
            if purchase
                && inputs.order_pending
                && !inputs.order_ready
                && let Some(invoicing) = steps.iter_mut().find(|step| step.key == "invoicing")
            {
                invoicing.blocker = Some(
                    "Supplier invoice matching requires independent review or supplier correction before AP preparation."
                        .to_owned(),
                );
            }
            if current == "fulfilled" && inputs.order_stock_gl {
                current = "stock_gl".to_owned();
            } else if current == "fulfilled" && inputs.order_pending {
                current = "invoicing".to_owned();
            }
            terminal = terminal || current == "fulfilled" || current == "converted";
            if current == "partially_fulfilled" {
                current = "confirmed".to_owned();
            }
        }
        FlowKind::Invoice => {
            let created_by = field(row, "created_by");
            let requester = inputs.invoice_requester_user_id.as_deref().unwrap_or("");
            let request_created = inputs.invoice_request_created_by.as_deref().unwrap_or("");
            // `excludedPayers`: creator, approver, linked-request
            // owners, every saved decision maker, and the linked
            // journal's poster.
            let mut excluded_payers: std::collections::HashSet<&str> = [
                created_by,
                field(row, "approved_by"),
                requester,
                request_created,
            ]
            .into_iter()
            .collect();
            excluded_payers.extend(inputs.invoice_decision_user_ids.iter().map(String::as_str));
            if let Some(posted_by) = &inputs.invoice_journal_posted_by {
                excluded_payers.insert(posted_by);
            }
            // Draft accountants: strict snapshots pool through
            // `spendingUsers`, excluding only the invoice creator and
            // the linked-request owners; otherwise the independent
            // finance/holder role pools apply.
            let accountants: Vec<String> = if inputs.invoice_strict {
                inputs
                    .invoice_spending_accountants
                    .iter()
                    .filter(|id| {
                        id.as_str() != created_by
                            && id.as_str() != requester
                            && id.as_str() != request_created
                    })
                    .cloned()
                    .collect()
            } else {
                role_ids(&["finance_approver", "holding_owner"], true)
            };
            steps.push(step(
                "draft",
                "Review invoice Debit / Credit and post GL".to_owned(),
                "finance_approver",
                accountants,
                None,
            ));
            // Posted payers: payable invoices always pool through
            // `spendingUsers`; every other kind uses the independent
            // treasury role pool. Both drop the excluded payers.
            let payers: Vec<String> = if field(row, "kind") == "payable" {
                inputs.invoice_spending_treasurers.clone()
            } else {
                role_ids(&["treasury"], true)
            };
            let payers: Vec<String> = payers
                .into_iter()
                .filter(|id| !excluded_payers.contains(id.as_str()))
                .collect();
            steps.push(step(
                "posted",
                if field(row, "kind") == "receivable" {
                    "Record receipt and settle receivable".to_owned()
                } else {
                    "Record payment and attach bank slip".to_owned()
                },
                "treasury",
                payers,
                None,
            ));
            current = match current.as_str() {
                "in_review" => "draft".to_owned(),
                "partially_paid" => "posted".to_owned(),
                _ => current,
            };
            terminal = terminal
                || ["paid", "settled", "voided", "no_charge_confirmed"].contains(&current.as_str())
                || (current == "posted" && inputs.invoice_outstanding_minor == Some(0));
        }
        FlowKind::Journal => {
            steps.push(step(
                "draft",
                "Review Debit / Credit and post GL".to_owned(),
                "finance_approver",
                role_ids(&["finance_approver", "holding_owner"], true),
                inputs.journal_source_primary.clone(),
            ));
            if current == "in_review" {
                current = "draft".to_owned();
            }
            terminal = terminal || current == "posted";
        }
        FlowKind::StockCount | FlowKind::Transfer => {
            let transfer = kind == FlowKind::Transfer;
            steps.push(step(
                "draft",
                "Prepare and submit warehouse document".to_owned(),
                "warehouse_manager",
                vec![owner.clone()],
                Some(owner.clone()),
            ));
            steps.push(step(
                "submitted",
                if transfer {
                    if field(row, "delivery_mode") == "transit" {
                        "Approve transport for source dispatch".to_owned()
                    } else {
                        "Confirm receipt and post stock transfer".to_owned()
                    }
                } else {
                    "Approve stock count for GL review".to_owned()
                },
                if transfer {
                    "warehouse_manager"
                } else {
                    "finance_approver"
                },
                role_ids(
                    if transfer {
                        &[
                            "warehouse_manager",
                            "operations_manager",
                            "finance_approver",
                            "holding_owner",
                        ]
                    } else {
                        &["finance_approver", "holding_owner"]
                    },
                    true,
                ),
                None,
            ));
            if !transfer {
                let approved_by = field(row, "approved_by");
                steps.push(step(
                    "approved",
                    "Review Debit / Credit and post stock adjustment".to_owned(),
                    "finance_approver",
                    role_ids(&["finance_approver", "holding_owner"], true),
                    if approved_by.is_empty() {
                        None
                    } else {
                        Some(approved_by.to_owned())
                    },
                ));
            }
            if current == "rejected" {
                current = "draft".to_owned();
            }
            terminal = terminal || current == "posted";
        }
        FlowKind::Record => {
            steps.push(step(
                "draft",
                "Prepare and submit record".to_owned(),
                "requester",
                vec![owner.clone()],
                Some(owner.clone()),
            ));
            steps.push(step(
                "in_review",
                "Review and approve record".to_owned(),
                "people_manager",
                role_ids(&["people_manager", "holding_owner"], true),
                None,
            ));
            steps.push(step(
                "approved",
                "Complete approved work".to_owned(),
                "assignee",
                vec![owner.clone()],
                Some(owner.clone()),
            ));
            if current == "rejected" {
                current = "draft".to_owned();
            }
        }
    }
    Ok(Definitions {
        steps,
        current,
        terminal,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(has_current: bool, blocker: Option<&str>) -> ResolvedFlowFact {
        ResolvedFlowFact {
            has_current,
            blocker: blocker.map(str::to_owned),
            manage_blocked: false,
        }
    }

    fn blocked_fact(has_current: bool, blocker: Option<&str>) -> ResolvedFlowFact {
        ResolvedFlowFact {
            manage_blocked: true,
            ..fact(has_current, blocker)
        }
    }

    #[test]
    fn known_kinds_parse_and_unknown_casts_do_not() {
        for kind in [
            "expense",
            "leave",
            "staff_task",
            "request",
            "stock_count",
            "transfer",
            "order",
            "invoice",
            "journal",
            "payroll",
            "record",
        ] {
            let reference = FlowResolutionRef {
                flow_kind: kind.into(),
                id: "record-1".into(),
            };
            assert_eq!(reference.kind().map(|kind| kind.as_str()), Some(kind));
        }
        // Retained cast edge: not a flow kind, its record read 404s.
        let reference = FlowResolutionRef {
            flow_kind: "landed_cost".into(),
            id: "record-1".into(),
        };
        assert_eq!(reference.kind(), None);
        let reference = FlowResolutionRef {
            flow_kind: String::new(),
            id: "record-1".into(),
        };
        assert_eq!(reference.kind(), None);
    }

    #[test]
    fn purchase_guard_table_is_the_retained_seven() {
        assert_eq!(
            purchase_guard(FlowKind::Invoice),
            Some(PurchaseGuard::LegacyFinanceInvoice)
        );
        assert_eq!(
            purchase_guard(FlowKind::Journal),
            Some(PurchaseGuard::LegacyFinanceJournal)
        );
        assert_eq!(
            purchase_guard(FlowKind::Expense),
            Some(PurchaseGuard::ExpenseHistory)
        );
        assert_eq!(
            purchase_guard(FlowKind::Leave),
            Some(PurchaseGuard::WorkforceHistory)
        );
        assert_eq!(
            purchase_guard(FlowKind::Order),
            Some(PurchaseGuard::CommerceHistory)
        );
        assert_eq!(
            purchase_guard(FlowKind::StockCount),
            Some(PurchaseGuard::CountPurchasedRead)
        );
        assert_eq!(
            purchase_guard(FlowKind::Transfer),
            Some(PurchaseGuard::TransferPurchasedRead)
        );
        for kind in [
            FlowKind::StaffTask,
            FlowKind::Request,
            FlowKind::Payroll,
            FlowKind::Record,
        ] {
            assert_eq!(purchase_guard(kind), None, "{kind:?}");
        }
    }

    fn row_of(entries: Vec<(&str, &str)>) -> std::collections::BTreeMap<String, String> {
        entries
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect()
    }

    fn pools(entries: Vec<(&str, Vec<&str>)>) -> std::collections::BTreeMap<String, Vec<String>> {
        entries
            .into_iter()
            .map(|(role, users)| {
                (
                    role.to_owned(),
                    users.into_iter().map(str::to_owned).collect(),
                )
            })
            .collect()
    }

    #[test]
    fn step_and_flow_blocker_truth_tables() {
        // Step: definition blocker wins verbatim (even empty), then primary.
        assert_eq!(step_blocker(Some(""), false, None, 0), Some(String::new()));
        assert_eq!(
            step_blocker(Some("Defined."), true, None, 0),
            Some("Defined.".into())
        );
        assert_eq!(step_blocker(None, true, None, 0), None);
        // Selected truthiness is JS: "" falls through to candidates.
        assert_eq!(
            step_blocker(None, false, Some(""), 2),
            Some(BLOCKER_SELECT_PRIMARY.to_owned())
        );
        assert_eq!(
            step_blocker(None, false, Some("ghost"), 0),
            Some(BLOCKER_INELIGIBLE_PRIMARY.to_owned())
        );
        assert_eq!(
            step_blocker(None, false, None, 0),
            Some(BLOCKER_NO_ELIGIBLE.to_owned())
        );

        // Flow: terminal clears everything; blocked_reason wins; an
        // empty current blocker is falsy and falls through to repair.
        assert_eq!(flow_blocker(true, "Held.", Some("Step."), true), None);
        assert_eq!(
            flow_blocker(false, "Held.", Some("Step."), true),
            Some("Held.".into())
        );
        assert_eq!(
            flow_blocker(false, "", Some("Step."), true),
            Some("Step.".into())
        );
        assert_eq!(
            flow_blocker(false, "", Some(""), false),
            Some(BLOCKER_REPAIR.to_owned())
        );
        assert_eq!(
            flow_blocker(false, "", None, false),
            Some(BLOCKER_REPAIR.to_owned())
        );
        assert_eq!(flow_blocker(false, "", None, true), None);
    }

    #[test]
    fn task_definitions_remap_current_and_reroute_named_steps() {
        let row = row_of(vec![
            ("state", "start_approval"),
            ("created_by", "creator"),
            ("assignee_user_id", "assignee"),
            ("start_approvers_json", "[\"mgr\"]"),
            ("completion_approvers_json", "[]"),
        ]);
        let inputs = DefinitionInputs {
            instance_phase: Some("start".into()),
            instance_current_step: Some(1),
            approval_steps: vec![ApprovalStepFact {
                stage: Some("department_approval".into()),
                ordinal: 0,
                approver_user_id: "rerouted".into(),
                state: "pending".into(),
                authority: None,
                has_approver_pool: false,
                snapshot_spending_policy: false,
                has_department_policy: true,
                personal_approver: false,
            }],
            ..DefinitionInputs::default()
        };
        let resolved = definitions(FlowKind::StaffTask, &row, &inputs).unwrap();
        assert_eq!(resolved.current, "start_1");
        assert!(!resolved.terminal);
        // Assigned policy steps come from the instance, then the
        // reroute override replaces start_0's candidate.
        let start0 = resolved
            .steps
            .iter()
            .find(|step| step.key == "start_0")
            .unwrap();
        assert_eq!(start0.ids, ["rerouted"]);
        assert_eq!(start0.preferred.as_deref(), Some("rerouted"));
        let work = resolved
            .steps
            .iter()
            .find(|step| step.key == "work")
            .unwrap();
        assert_eq!(work.ids, ["assignee"]);

        // Delegation wins over the assignee; ready maps to work.
        let ready = row_of(vec![
            ("state", "ready"),
            ("created_by", "creator"),
            ("assignee_user_id", "assignee"),
        ]);
        let inputs = DefinitionInputs {
            delegation_user_id: Some("delegate".into()),
            ..DefinitionInputs::default()
        };
        let resolved = definitions(FlowKind::StaffTask, &ready, &inputs).unwrap();
        assert_eq!(resolved.current, "work");
        assert_eq!(resolved.steps[1].ids, ["delegate"]);

        // Terminal state and invalid approver JSON.
        let done = row_of(vec![("state", "completed"), ("created_by", "creator")]);
        assert!(
            definitions(FlowKind::StaffTask, &done, &DefinitionInputs::default())
                .unwrap()
                .terminal
        );
        let broken = row_of(vec![
            ("state", "ready"),
            ("created_by", "creator"),
            ("start_approvers_json", "not-json"),
        ]);
        assert_eq!(
            definitions(FlowKind::StaffTask, &broken, &DefinitionInputs::default())
                .unwrap_err()
                .code,
            "FLOW_DOCUMENT_INVALID"
        );
    }

    #[test]
    fn payroll_definitions_map_batch_states_and_exclusions() {
        let row = row_of(vec![
            ("status", "posted"),
            ("created_by", "creator"),
            ("submitted_by", "submitter"),
        ]);
        let mut inputs = DefinitionInputs {
            role_pools: pools(vec![
                ("payroll_preparer", vec!["prep"]),
                ("hr_admin", vec![]),
                ("payroll_approver", vec!["approver", "submitter-alias"]),
                ("people_manager", vec!["manager"]),
                ("finance_approver", vec!["fin"]),
                ("treasury", vec!["treasurer"]),
                ("holding_owner", vec!["owner"]),
            ]),
            payment_batch_status: Some("draft".into()),
            payment_batch_created_by: Some("fin".into()),
            ..DefinitionInputs::default()
        };
        let resolved = definitions(FlowKind::Payroll, &row, &inputs).unwrap();
        assert_eq!(resolved.current, "payment_draft");
        // Submitted identities never approve their own run.
        let inputs2 = DefinitionInputs {
            submitted_identity_ids: vec!["submitter-alias".into()],
            ..inputs.clone()
        };
        let resolved = definitions(FlowKind::Payroll, &row, &inputs2).unwrap();
        let in_review = resolved
            .steps
            .iter()
            .find(|step| step.key == "in_review")
            .unwrap();
        assert_eq!(in_review.ids, ["approver", "manager"]);
        let payment_draft = resolved
            .steps
            .iter()
            .find(|step| step.key == "payment_draft")
            .unwrap();
        // The batch creator never approves their own batch.
        assert_eq!(payment_approvers(payment_draft), ["treasurer"]);

        inputs.payment_batch_status = Some("settled".into());
        let resolved = definitions(FlowKind::Payroll, &row, &inputs).unwrap();
        assert_eq!(resolved.current, "payment_settled");
        assert!(resolved.terminal);

        let draft = row_of(vec![("status", "draft"), ("created_by", "creator")]);
        let resolved = definitions(FlowKind::Payroll, &draft, &inputs).unwrap();
        assert_eq!(resolved.current, "calculate");
    }

    fn payment_approvers(step: &StepDef) -> Vec<&str> {
        step.ids.iter().map(String::as_str).collect()
    }

    #[test]
    fn record_and_request_definitions_remap_current() {
        let record = row_of(vec![
            ("status", "rejected"),
            ("created_by", "creator"),
            ("requester_user_id", "owner"),
        ]);
        let inputs = DefinitionInputs {
            role_pools: pools(vec![
                ("people_manager", vec!["owner", "manager"]),
                ("holding_owner", vec!["creator", "boss"]),
            ]),
            ..DefinitionInputs::default()
        };
        let resolved = definitions(FlowKind::Record, &record, &inputs).unwrap();
        assert_eq!(resolved.current, "draft");
        let in_review = resolved
            .steps
            .iter()
            .find(|step| step.key == "in_review")
            .unwrap();
        // Independent pools exclude owner and creator.
        assert_eq!(in_review.ids, ["manager", "boss"]);

        for (state, expected_current, expected_terminal) in [
            ("resolved", "confirm", false),
            ("returned", "draft", false),
            ("blocked", "blocked", false),
            ("rejected", "rejected", true),
        ] {
            let request = row_of(vec![
                ("state", state),
                ("kind", "service"),
                ("created_by", "creator"),
                ("requester_user_id", "owner"),
                ("assignee_user_id", "worker"),
            ]);
            let inputs = DefinitionInputs {
                handler_ids: vec!["worker".into()],
                lead_ids: vec!["lead".into()],
                ..DefinitionInputs::default()
            };
            let resolved = definitions(FlowKind::Request, &request, &inputs).unwrap();
            assert_eq!(resolved.current, expected_current, "{state}");
            assert_eq!(resolved.terminal, expected_terminal, "{state}");
        }
    }

    #[test]
    fn inventory_definitions_remap_current_and_exclude_independent() {
        let inputs = DefinitionInputs {
            role_pools: pools(vec![
                ("warehouse_manager", vec!["owner", "wh"]),
                ("operations_manager", vec!["ops"]),
                ("finance_approver", vec!["fin"]),
                ("holding_owner", vec!["boss"]),
            ]),
            ..DefinitionInputs::default()
        };
        // Transfer: submitted pool is independent (owner excluded),
        // rejected remaps to draft, posted is terminal.
        let transfer = row_of(vec![
            ("status", "rejected"),
            ("created_by", "creator"),
            ("requester_user_id", "owner"),
        ]);
        let resolved = definitions(FlowKind::Transfer, &transfer, &inputs).unwrap();
        assert_eq!(resolved.current, "draft");
        assert_eq!(resolved.steps.len(), 2, "transfers have no approved step");
        let submitted = resolved
            .steps
            .iter()
            .find(|step| step.key == "submitted")
            .unwrap();
        assert_eq!(submitted.ids, ["wh", "ops", "fin", "boss"]);
        assert_eq!(submitted.role, "warehouse_manager");

        let posted = row_of(vec![
            ("status", "posted"),
            ("created_by", "creator"),
            ("requester_user_id", "owner"),
        ]);
        let resolved = definitions(FlowKind::Transfer, &posted, &inputs).unwrap();
        assert_eq!(resolved.current, "posted");
        assert!(resolved.terminal);

        // Stock count: approved step prefers approved_by and is absent
        // for transfers; empty approved_by means no preference.
        let count = row_of(vec![
            ("status", "submitted"),
            ("created_by", "creator"),
            ("approved_by", "fin"),
        ]);
        let resolved = definitions(FlowKind::StockCount, &count, &inputs).unwrap();
        assert_eq!(resolved.steps.len(), 3);
        let approved = resolved
            .steps
            .iter()
            .find(|step| step.key == "approved")
            .unwrap();
        assert_eq!(approved.ids, ["fin", "boss"]);
        assert_eq!(approved.preferred.as_deref(), Some("fin"));
        let submitted = resolved
            .steps
            .iter()
            .find(|step| step.key == "submitted")
            .unwrap();
        assert_eq!(submitted.role, "finance_approver");

        let count = row_of(vec![("status", "draft"), ("created_by", "creator")]);
        let resolved = definitions(FlowKind::StockCount, &count, &inputs).unwrap();
        let approved = resolved
            .steps
            .iter()
            .find(|step| step.key == "approved")
            .unwrap();
        assert_eq!(approved.preferred, None);
    }

    #[test]
    fn decoration_blocks_manage_only_when_purpose_denied() {
        let access = PurchasedAccess {
            new_work: true,
            settle_existing: false,
            history: true,
        };
        assert!(!decoration_manage_blocked(None, "submitted"));
        assert!(!decoration_manage_blocked(Some(&access), "draft"));
        assert!(!decoration_manage_blocked(Some(&access), "rejected"));
        assert!(decoration_manage_blocked(Some(&access), "submitted"));
        assert!(decoration_manage_blocked(Some(&access), "posted"));
        let denied = PurchasedAccess {
            new_work: false,
            settle_existing: true,
            history: true,
        };
        assert!(decoration_manage_blocked(Some(&denied), "draft"));
        assert!(!decoration_manage_blocked(Some(&denied), "submitted"));
    }

    #[test]
    fn leave_definitions_saved_steps_route_steps_and_remaps() {
        let row = row_of(vec![("state", "pending_approval"), ("created_by", "owner")]);
        // Saved instance steps win over the route; snapshot policy
        // makes the step a personal approver.
        let inputs = DefinitionInputs {
            instance_current_step: Some(1),
            approval_steps: vec![
                ApprovalStepFact {
                    stage: Some("department_approval".into()),
                    ordinal: 0,
                    approver_user_id: "mgr".into(),
                    state: "approved".into(),
                    authority: Some("named".into()),
                    has_approver_pool: false,
                    snapshot_spending_policy: false,
                    has_department_policy: true,
                    personal_approver: true,
                },
                ApprovalStepFact {
                    stage: Some("hr_approval".into()),
                    ordinal: 1,
                    approver_user_id: "hr".into(),
                    state: "pending".into(),
                    authority: Some("hr_admin".into()),
                    has_approver_pool: false,
                    snapshot_spending_policy: false,
                    has_department_policy: false,
                    personal_approver: false,
                },
            ],
            leave_route_steps: vec![LeaveRouteStep {
                authority: "named".into(),
                user_id: "unused".into(),
            }],
            ..DefinitionInputs::default()
        };
        let resolved = definitions(FlowKind::Leave, &row, &inputs).unwrap();
        assert_eq!(resolved.current, "approval_1");
        assert_eq!(resolved.steps.len(), 3);
        let first = &resolved.steps[1];
        assert_eq!(first.key, "approval_0");
        assert_eq!(first.role, "personal_approver");
        assert_eq!(first.ids, ["mgr"]);
        assert_eq!(resolved.steps[2].role, "hr_admin");

        // No saved steps: route steps become approval_0.. in order.
        let inputs = DefinitionInputs {
            leave_route_steps: vec![
                LeaveRouteStep {
                    authority: "named".into(),
                    user_id: "mgr".into(),
                },
                LeaveRouteStep {
                    authority: "hr_admin".into(),
                    user_id: "hr".into(),
                },
            ],
            ..DefinitionInputs::default()
        };
        let resolved = definitions(FlowKind::Leave, &row, &inputs).unwrap();
        assert_eq!(resolved.current, "approval_0");
        assert_eq!(resolved.steps[1].ids, ["mgr"]);
        assert_eq!(resolved.steps[2].role, "hr_admin");

        // Rejected remaps to draft; approved is terminal.
        let rejected = row_of(vec![("state", "rejected"), ("created_by", "owner")]);
        assert_eq!(
            definitions(FlowKind::Leave, &rejected, &inputs)
                .unwrap()
                .current,
            "draft"
        );
        let approved = row_of(vec![("state", "approved"), ("created_by", "owner")]);
        let resolved = definitions(FlowKind::Leave, &approved, &inputs).unwrap();
        assert!(resolved.terminal);
    }

    #[test]
    fn reporting_chain_walks_and_rejects_cycles() {
        let person = |id: &str, user: &str, manager: Option<&str>| StaffPersonFact {
            person_id: id.into(),
            user_id: user.into(),
            manager_person_id: manager.map(str::to_owned),
            branch_id: None,
            department_id: None,
            self_service_top_level: false,
        };
        let people = vec![
            person("p1", "u1", Some("p2")),
            person("p2", "u2", Some("p3")),
            person("p3", "u3", None),
        ];
        let chain = reporting_chain(&people, "p1").unwrap();
        assert_eq!(
            chain.iter().map(|p| p.user_id.as_str()).collect::<Vec<_>>(),
            ["u2", "u3"]
        );
        assert!(reporting_chain(&people, "p3").unwrap().is_empty());

        let cyclic = vec![
            person("p1", "u1", Some("p2")),
            person("p2", "u2", Some("p1")),
        ];
        assert_eq!(
            reporting_chain(&cyclic, "p1").unwrap_err().code,
            "REPORTING_CYCLE"
        );
        let broken = vec![person("p1", "u1", Some("missing"))];
        assert_eq!(
            reporting_chain(&broken, "p1").unwrap_err().code,
            "MANAGER_UNAVAILABLE"
        );
    }

    #[test]
    fn journal_definitions_prefer_stock_gl_primary_and_remap() {
        let row = row_of(vec![
            ("status", "in_review"),
            ("created_by", "creator"),
            ("requester_user_id", "owner"),
        ]);
        let inputs = DefinitionInputs {
            role_pools: pools(vec![
                ("finance_approver", vec!["owner", "fin"]),
                ("holding_owner", vec!["boss"]),
            ]),
            journal_source_primary: Some("fin".into()),
            ..DefinitionInputs::default()
        };
        let resolved = definitions(FlowKind::Journal, &row, &inputs).unwrap();
        assert_eq!(resolved.steps.len(), 1);
        assert_eq!(resolved.steps[0].key, "draft");
        assert_eq!(resolved.steps[0].ids, ["fin", "boss"]);
        assert_eq!(resolved.steps[0].preferred.as_deref(), Some("fin"));
        assert_eq!(resolved.current, "draft");

        let posted = row_of(vec![("status", "posted"), ("created_by", "creator")]);
        let resolved = definitions(FlowKind::Journal, &posted, &inputs).unwrap();
        assert!(resolved.terminal);
    }

    #[test]
    fn order_definitions_remaps_and_supplier_blocker() {
        let inputs = DefinitionInputs {
            role_pools: pools(vec![
                ("finance_approver", vec!["fin"]),
                ("finance_preparer", vec!["prep"]),
            ]),
            order_pending: true,
            order_ready: false,
            order_stock_gl: true,
            ..DefinitionInputs::default()
        };
        let fulfilled = row_of(vec![
            ("state", "fulfilled"),
            ("kind", "purchase"),
            ("created_by", "creator"),
        ]);
        // Fulfilled with stock-GL pending: stock_gl wins over invoicing.
        let resolved = definitions(FlowKind::Order, &fulfilled, &inputs).unwrap();
        assert_eq!(resolved.current, "stock_gl");
        assert!(!resolved.terminal);

        let mut inputs = inputs.clone();
        inputs.order_stock_gl = false;
        let resolved = definitions(FlowKind::Order, &fulfilled, &inputs).unwrap();
        assert_eq!(resolved.current, "invoicing");
        let invoicing = resolved
            .steps
            .iter()
            .find(|step| step.key == "invoicing")
            .unwrap();
        assert_eq!(
            invoicing.blocker.as_deref(),
            Some(
                "Supplier invoice matching requires independent review or supplier correction before AP preparation."
            )
        );

        inputs.order_pending = false;
        let resolved = definitions(FlowKind::Order, &fulfilled, &inputs).unwrap();
        assert!(resolved.terminal);

        let partial = row_of(vec![
            ("state", "partially_fulfilled"),
            ("kind", "sales"),
            ("created_by", "creator"),
        ]);
        assert_eq!(
            definitions(FlowKind::Order, &partial, &inputs)
                .unwrap()
                .current,
            "confirmed"
        );
        let converted = row_of(vec![
            ("state", "converted"),
            ("kind", "quote"),
            ("created_by", "creator"),
        ]);
        assert!(
            definitions(FlowKind::Order, &converted, &inputs)
                .unwrap()
                .terminal
        );

        // Decoration: draft/submitted and quote+confirmed use newWork.
        let access = PurchasedAccess {
            new_work: true,
            settle_existing: false,
            history: true,
        };
        assert!(!commerce_decoration_manage_blocked(
            None, "purchase", "draft"
        ));
        assert!(!commerce_decoration_manage_blocked(
            Some(&access),
            "purchase",
            "draft"
        ));
        assert!(!commerce_decoration_manage_blocked(
            Some(&access),
            "sales",
            "submitted"
        ));
        assert!(!commerce_decoration_manage_blocked(
            Some(&access),
            "quote",
            "confirmed"
        ));
        assert!(commerce_decoration_manage_blocked(
            Some(&access),
            "sales",
            "confirmed"
        ));
        assert!(commerce_decoration_manage_blocked(
            Some(&access),
            "purchase",
            "fulfilled"
        ));
    }

    #[test]
    fn invoice_definitions_pools_exclusions_remaps_and_terminal() {
        let pools_map = pools(vec![
            ("finance_approver", vec!["creator", "fin", "fin2"]),
            ("holding_owner", vec!["boss"]),
            ("treasury", vec!["creator", "treasurer", "decider"]),
        ]);
        // Non-strict receivable: independent finance/holder pool for
        // draft, independent treasury pool for posted; creator drops
        // from both, decision maker and journal poster drop posted.
        let row = row_of(vec![
            ("status", "in_review"),
            ("kind", "receivable"),
            ("created_by", "creator"),
            ("approved_by", "approver"),
        ]);
        let inputs = DefinitionInputs {
            role_pools: pools_map.clone(),
            invoice_decision_user_ids: vec!["decider".into()],
            invoice_journal_posted_by: Some("treasurer".into()),
            invoice_outstanding_minor: Some(10000),
            ..DefinitionInputs::default()
        };
        let resolved = definitions(FlowKind::Invoice, &row, &inputs).unwrap();
        assert_eq!(resolved.steps.len(), 2);
        let draft = &resolved.steps[0];
        assert_eq!(
            (draft.key.as_str(), draft.role.as_str()),
            ("draft", "finance_approver")
        );
        assert_eq!(draft.ids, ["fin", "fin2", "boss"]);
        assert_eq!(draft.preferred, None);
        let posted = &resolved.steps[1];
        assert_eq!(
            (posted.key.as_str(), posted.role.as_str()),
            ("posted", "treasury")
        );
        assert!(posted.ids.is_empty());
        assert_eq!(resolved.current, "draft", "in_review remaps to draft");
        assert!(!resolved.terminal);

        // Approver and the linked-request owners are excluded payers
        // too; without a journal poster the remaining treasurer stays.
        let mut inputs = inputs.clone();
        inputs.invoice_journal_posted_by = None;
        inputs.role_pools = pools(vec![
            ("finance_approver", vec!["fin"]),
            ("holding_owner", vec![]),
            ("treasury", vec!["approver", "treasurer"]),
        ]);
        inputs.invoice_requester_user_id = Some("treasurer".into());
        let resolved = definitions(FlowKind::Invoice, &row, &inputs).unwrap();
        assert!(resolved.steps[1].ids.is_empty());
        inputs.invoice_requester_user_id = Some("requester".into());
        inputs.invoice_request_created_by = Some("approver".into());
        let resolved = definitions(FlowKind::Invoice, &row, &inputs).unwrap();
        assert_eq!(resolved.steps[1].ids, ["treasurer"]);

        // Strict: accountants come from the spending pool, dropping
        // only the invoice creator and linked-request owners (not the
        // approver or a decision maker).
        let strict_inputs = DefinitionInputs {
            role_pools: pools_map.clone(),
            invoice_strict: true,
            invoice_spending_accountants: vec![
                "creator".into(),
                "requester".into(),
                "req-creator".into(),
                "approver".into(),
                "fin".into(),
            ],
            invoice_requester_user_id: Some("requester".into()),
            invoice_request_created_by: Some("req-creator".into()),
            invoice_decision_user_ids: vec!["approver".into()],
            invoice_outstanding_minor: Some(0),
            ..DefinitionInputs::default()
        };
        let resolved = definitions(FlowKind::Invoice, &row, &strict_inputs).unwrap();
        assert_eq!(resolved.steps[0].ids, ["approver", "fin"]);

        // Payable always pools payers through spendingUsers, even
        // without a strict snapshot; exclusions still apply.
        let payable = row_of(vec![
            ("status", "partially_paid"),
            ("kind", "payable"),
            ("created_by", "creator"),
            ("approved_by", "approver"),
        ]);
        let mut payable_inputs = strict_inputs.clone();
        payable_inputs.invoice_strict = false;
        payable_inputs.invoice_spending_accountants = vec!["spend-fin".into()];
        payable_inputs.invoice_spending_treasurers =
            vec!["creator".into(), "spend-treasurer".into()];
        payable_inputs.invoice_requester_user_id = None;
        payable_inputs.invoice_request_created_by = None;
        payable_inputs.invoice_decision_user_ids = vec![];
        payable_inputs.invoice_outstanding_minor = Some(5000);
        let resolved = definitions(FlowKind::Invoice, &payable, &payable_inputs).unwrap();
        assert_eq!(resolved.steps[0].ids, ["fin", "fin2", "boss"]);
        assert_eq!(resolved.steps[1].ids, ["spend-treasurer"]);
        assert_eq!(
            resolved.current, "posted",
            "partially_paid remaps to posted"
        );
        assert!(!resolved.terminal);

        // Terminal set: the invoice states, plus posted with nothing
        // outstanding (including via the partially_paid remap).
        for (status, outstanding) in [
            ("paid", Some(5000)),
            ("settled", Some(5000)),
            ("voided", Some(5000)),
            ("no_charge_confirmed", Some(5000)),
            ("posted", Some(0)),
            ("partially_paid", Some(0)),
        ] {
            let terminal_row = row_of(vec![
                ("status", status),
                ("kind", "receivable"),
                ("created_by", "creator"),
            ]);
            let mut terminal_inputs = payable_inputs.clone();
            terminal_inputs.invoice_outstanding_minor = outstanding;
            let resolved = definitions(FlowKind::Invoice, &terminal_row, &terminal_inputs).unwrap();
            assert!(resolved.terminal, "{status}");
        }
        // Posted with a balance, or unknown outstanding, is not terminal.
        let open = row_of(vec![
            ("status", "posted"),
            ("kind", "receivable"),
            ("created_by", "creator"),
        ]);
        let mut open_inputs = payable_inputs.clone();
        open_inputs.invoice_outstanding_minor = Some(1);
        assert!(
            !definitions(FlowKind::Invoice, &open, &open_inputs)
                .unwrap()
                .terminal
        );
        open_inputs.invoice_outstanding_minor = None;
        assert!(
            !definitions(FlowKind::Invoice, &open, &open_inputs)
                .unwrap()
                .terminal
        );
    }

    #[test]
    fn invoice_approval_parse_reads_strict_and_decisions() {
        // Missing / null / non-object approvals carry no route.
        for approval in [None, Some("null"), Some("42"), Some("\"x\""), Some("[]")] {
            assert_eq!(
                parse_invoice_approval(approval).unwrap(),
                (false, Vec::<String>::new()),
                "{approval:?}"
            );
        }
        // Empty stored approval_json reads as no saved approval.
        assert_eq!(
            parse_invoice_approval(Some("")).unwrap(),
            (false, Vec::<String>::new())
        );
        // Medical strictness: any truthy spendingPolicy marks strict;
        // zero / false / absent do not. Decisions keep string user ids.
        let (strict, decisions) = parse_invoice_approval(Some(
            "{\"route\":{\"steps\":[{\"snapshot\":{}},{\"snapshot\":{\"spendingPolicy\":1}}]},\
             \"decisions\":[{\"userId\":\"decider\"},{\"userId\":7},{\"other\":true}]}",
        ))
        .unwrap();
        assert!(strict);
        assert_eq!(decisions, ["decider"]);
        for approval in [
            "{\"route\":{\"steps\":[{\"snapshot\":{\"spendingPolicy\":0}}]}}",
            "{\"route\":{\"steps\":[{\"snapshot\":{\"spendingPolicy\":false}}]}}",
            "{\"route\":{\"steps\":[{\"snapshot\":{}}]}}",
            "{\"route\":{}}",
            "{}",
        ] {
            assert!(
                !parse_invoice_approval(Some(approval)).unwrap().0,
                "{approval}"
            );
        }
        // Invalid JSON is the document failure, never a silent miss.
        let error = parse_invoice_approval(Some("not-json")).unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "FLOW_DOCUMENT_INVALID");
    }

    #[test]
    fn expense_definitions_route_policy_pool_and_exclusions() {
        let step_fact =
            |stage: &str, user: &str, candidates: Vec<&str>, policy: bool| ExpenseRouteStepFact {
                required_role: None,
                user_id: user.into(),
                authority: "named".into(),
                candidate_user_ids: candidates.into_iter().map(str::to_owned).collect(),
                stage: Some(stage.into()),
                snapshot_department_policy: policy,
            };
        // V1 in_review remaps to department_approval; the proposed
        // policy department becomes department_approval_0.
        let row = row_of(vec![
            ("status", "in_review"),
            ("workflow_version", "1"),
            ("created_by", "owner"),
        ]);
        let inputs = DefinitionInputs {
            expense_route: Some(ExpenseRouteFact {
                steps: vec![
                    step_fact("department_approval", "mgr", vec!["mgr"], true),
                    step_fact("accounts_review", "prep", vec!["prep"], false),
                ],
                blocked_reason: None,
            }),
            role_pools: pools(vec![
                ("finance_approver", vec!["fin", "fin2"]),
                ("treasury", vec!["treasurer"]),
            ]),
            ..DefinitionInputs::default()
        };
        let resolved = definitions(FlowKind::Expense, &row, &inputs).unwrap();
        assert_eq!(resolved.current, "department_approval_0");
        assert!(resolved
            .steps
            .iter()
            .any(|step| step.key == "department_approval_0" && step.role == "personal_approver"));
        assert!(
            !resolved
                .steps
                .iter()
                .any(|step| step.key == "department_approval")
        );

        // Saved pool candidates win over the saved approver; the
        // approved step keeps its approver; exclusions apply to
        // gl_posting/payment pools.
        let saved =
            |stage: &str, ordinal: i64, user: &str, state: &str, pool: bool| ApprovalStepFact {
                stage: Some(stage.into()),
                ordinal,
                approver_user_id: user.into(),
                state: state.into(),
                authority: Some("named".into()),
                has_approver_pool: pool,
                snapshot_spending_policy: false,
                has_department_policy: false,
                personal_approver: false,
            };
        let row = row_of(vec![
            ("status", "approved"),
            ("workflow_version", "1"),
            ("created_by", "owner"),
            ("approved_by", "fin"),
            ("accounting_json", "{\"preparedBy\":\"fin2\"}"),
        ]);
        let mut inputs = DefinitionInputs {
            has_instance: true,
            approval_steps: vec![
                saved("department_approval", 0, "mgr", "approved", false),
                saved("accounts_review", 1, "prep", "pending", true),
            ],
            expense_pool_candidates: [(1, vec!["prep".to_owned(), "prep2".to_owned()])]
                .into_iter()
                .collect(),
            role_pools: pools(vec![
                ("finance_approver", vec!["fin", "fin2"]),
                ("treasury", vec!["treasurer", "fin"]),
            ]),
            expense_journal_posted_by: Some("treasurer".into()),
            ..DefinitionInputs::default()
        };
        let resolved = definitions(FlowKind::Expense, &row, &inputs).unwrap();
        assert_eq!(resolved.current, "gl_posting");
        let review = resolved
            .steps
            .iter()
            .find(|step| step.key == "accounts_review")
            .unwrap();
        assert_eq!(review.ids, ["prep", "prep2"]);
        assert_eq!(review.preferred, None);
        let payment = resolved
            .steps
            .iter()
            .find(|step| step.key == "payment")
            .unwrap();
        // treasurer excluded as journal poster; fin2 prepared payment
        // preparation is filtered from gl_posting, not payment.
        assert_eq!(payment.ids, Vec::<String>::new());
        let gl = resolved
            .steps
            .iter()
            .find(|step| step.key == "gl_posting")
            .unwrap();
        assert_eq!(gl.ids, ["fin"]);

        // Strict snapshots read the spending pools instead of roles.
        inputs.approval_steps[0].snapshot_spending_policy = true;
        inputs.expense_spending_finance = vec!["strict-fin".into()];
        inputs.expense_spending_treasury = vec!["strict-treasurer".into()];
        inputs.expense_journal_posted_by = None;
        let resolved = definitions(FlowKind::Expense, &row, &inputs).unwrap();
        let gl = resolved
            .steps
            .iter()
            .find(|step| step.key == "gl_posting")
            .unwrap();
        assert_eq!(gl.ids, ["strict-fin"]);
        let payment = resolved
            .steps
            .iter()
            .find(|step| step.key == "payment")
            .unwrap();
        assert_eq!(payment.ids, ["strict-treasurer"]);

        // Fresh blockedReason becomes the empty step's blocker.
        let row = row_of(vec![
            ("status", "in_review"),
            ("workflow_version", "1"),
            ("created_by", "owner"),
        ]);
        let inputs = DefinitionInputs {
            expense_route: Some(ExpenseRouteFact {
                steps: vec![],
                blocked_reason: Some("No route.".into()),
            }),
            ..DefinitionInputs::default()
        };
        let resolved = definitions(FlowKind::Expense, &row, &inputs).unwrap();
        let department = resolved
            .steps
            .iter()
            .find(|step| step.key == "department_approval")
            .unwrap();
        assert_eq!(department.blocker.as_deref(), Some("No route."));
    }

    #[test]
    fn expense_strict_spending_pools_exclude_owner_set() {
        let row = row_of(vec![
            ("status", "approved"),
            ("workflow_version", "1"),
            ("created_by", "creator"),
            ("requester_user_id", "req-owner"),
            ("prepared_by", "row-preparer"),
            ("approved_by", "fin"),
            ("accounting_json", "{\"preparedBy\":\"fin2\"}"),
        ]);
        let inputs = DefinitionInputs {
            has_instance: true,
            approval_steps: vec![ApprovalStepFact {
                stage: Some("department_approval".into()),
                ordinal: 0,
                approver_user_id: "decider".into(),
                state: "approved".into(),
                authority: Some("named".into()),
                has_approver_pool: false,
                snapshot_spending_policy: true,
                has_department_policy: false,
                personal_approver: false,
            }],
            expense_spending_finance: vec![
                "req-owner".into(),
                "creator".into(),
                "row-preparer".into(),
                "fin2".into(),
                "strict-fin".into(),
            ],
            expense_spending_treasury: vec![
                "req-owner".into(),
                "creator".into(),
                "row-preparer".into(),
                "fin2".into(),
                "decider".into(),
                "strict-treasurer".into(),
            ],
            ..DefinitionInputs::default()
        };
        let resolved = definitions(FlowKind::Expense, &row, &inputs).unwrap();
        let gl = resolved
            .steps
            .iter()
            .find(|step| step.key == "gl_posting")
            .unwrap();
        assert_eq!(gl.ids, ["strict-fin"]);
        let payment = resolved
            .steps
            .iter()
            .find(|step| step.key == "payment")
            .unwrap();
        assert_eq!(payment.ids, ["strict-treasurer"]);
    }

    #[test]
    fn payroll_decoration_rules() {
        let denied = PurchasedAccess {
            new_work: true,
            settle_existing: true,
            history: false,
        };
        let settle_denied = PurchasedAccess {
            settle_existing: false,
            history: true,
            ..denied
        };
        let granted = PurchasedAccess {
            new_work: true,
            settle_existing: true,
            history: true,
        };
        // Disabled (None) and shadow (all granted) never refuse or block.
        assert!(!payroll_history_denied(None));
        assert!(!payroll_manage_blocked(None));
        assert!(!payroll_history_denied(Some(&granted)));
        assert!(!payroll_manage_blocked(Some(&granted)));
        // Enforced without history refuses the whole read.
        assert!(payroll_history_denied(Some(&denied)));
        // Granted history without settle-existing only blocks manage,
        // regardless of state (no draft/rejected special case).
        assert!(!payroll_history_denied(Some(&settle_denied)));
        assert!(payroll_manage_blocked(Some(&settle_denied)));
    }

    #[test]
    fn request_approval_parsing_verdicts() {
        let parsed = parse_request_approval(
            "{\"route\":{\"steps\":[{\"stage\":\"department_approval\",\"userId\":\"mgr\",\"snapshot\":{\"departmentPolicyVersion\":1}},{\"stage\":\"accounts_review\",\"userId\":\"prep\",\"snapshot\":{\"spendingPolicy\":1}}]},\"decisions\":[{\"stage\":\"department_approval\",\"userId\":\"mgr\"}],\"currentStep\":1,\"pool\":[\"prep\"]}",
        )
        .unwrap();
        assert!(parsed.policy);
        assert!(parsed.strict);
        assert_eq!(parsed.current_step, Some(1));
        assert_eq!(parsed.pool.as_deref(), Some(["prep".to_owned()].as_slice()));
        assert_eq!(parsed.route_steps.as_ref().unwrap().len(), 2);
        assert_eq!(parsed.decisions[0].user_id, "mgr");

        let empty = parse_request_approval("").unwrap();
        assert_eq!(empty, RequestApprovalFact::default());
        let no_route = parse_request_approval("{\"currentStep\":0}").unwrap();
        assert!(no_route.route_steps.is_none());
        assert!(!no_route.strict && !no_route.policy);
        assert_eq!(
            parse_request_approval("not-json").unwrap_err().code,
            "FLOW_DOCUMENT_INVALID"
        );
    }

    #[test]
    fn request_definitions_purchase_and_department_branches() {
        let row = row_of(vec![
            ("state", "awaiting_approval"),
            ("kind", "equipment"),
            ("created_by", "creator"),
            ("requester_user_id", "owner"),
        ]);
        // Saved route: policy keys purchase_<index>, decision wins
        // over the pool port for the decided step.
        let approval = parse_request_approval(
            "{\"route\":{\"steps\":[{\"stage\":\"department_approval\",\"userId\":\"mgr\",\"snapshot\":{\"departmentPolicyVersion\":1}},{\"stage\":\"accounts_review\",\"userId\":\"prep\",\"snapshot\":{\"spendingPolicy\":1}}]},\"decisions\":[{\"stage\":\"department_approval\",\"userId\":\"boss\"}],\"currentStep\":1}",
        )
        .unwrap();
        let inputs = DefinitionInputs {
            request_approval: Some(approval),
            request_step_pools: [(1, vec!["prep".to_owned()])].into_iter().collect(),
            handler_ids: vec!["worker".into()],
            lead_ids: vec!["lead".into()],
            ..DefinitionInputs::default()
        };
        let resolved = definitions(FlowKind::Request, &row, &inputs).unwrap();
        assert_eq!(resolved.current, "purchase_1");
        let first = resolved
            .steps
            .iter()
            .find(|step| step.key == "purchase_0")
            .unwrap();
        assert_eq!(first.role, "personal_approver");
        assert_eq!(first.ids, ["boss"]);
        let second = resolved
            .steps
            .iter()
            .find(|step| step.key == "purchase_1")
            .unwrap();
        assert_eq!(second.ids, ["prep"]);

        // Department-only fallback: pool filters route candidates.
        let inputs = DefinitionInputs {
            request_approval: Some(RequestApprovalFact {
                pool: Some(vec!["prep".into()]),
                ..RequestApprovalFact::default()
            }),
            request_department_route: Some(ExpenseRouteFact {
                steps: vec![ExpenseRouteStepFact {
                    user_id: "mgr".into(),
                    authority: "department".into(),
                    candidate_user_ids: vec!["mgr".into(), "prep".into()],
                    required_role: None,
                    stage: Some("department_approval".into()),
                    snapshot_department_policy: false,
                }],
                blocked_reason: None,
            }),
            handler_ids: vec!["worker".into()],
            lead_ids: vec!["lead".into()],
            ..DefinitionInputs::default()
        };
        let resolved = definitions(FlowKind::Request, &row, &inputs).unwrap();
        let awaiting = resolved
            .steps
            .iter()
            .find(|step| step.key == "awaiting_approval")
            .unwrap();
        assert_eq!(awaiting.ids, ["prep"]);
        assert_eq!(resolved.current, "awaiting_approval");
    }

    #[test]
    fn assemble_attaches_can_manage_and_keeps_alignment() {
        assert_eq!(
            assemble(true, Vec::new()),
            Vec::<Option<RoutingFlowFact>>::new()
        );
        assert_eq!(
            assemble(
                true,
                vec![
                    Some(fact(true, Some("Blocked."))),
                    None,
                    Some(fact(false, None)),
                ],
            ),
            vec![
                Some(RoutingFlowFact {
                    can_manage: true,
                    has_current: true,
                    blocker: Some("Blocked.".into()),
                }),
                None,
                Some(RoutingFlowFact {
                    can_manage: true,
                    has_current: false,
                    blocker: None,
                }),
            ]
        );
        assert_eq!(
            assemble(false, vec![Some(fact(true, Some("Blocked.")))]),
            vec![Some(RoutingFlowFact {
                can_manage: false,
                has_current: true,
                blocker: Some("Blocked.".into()),
            })]
        );
        // Decoration-blocked facts never manage, even under authority.
        assert_eq!(
            assemble(true, vec![Some(blocked_fact(true, Some("Blocked.")))]),
            vec![Some(RoutingFlowFact {
                can_manage: false,
                has_current: true,
                blocker: Some("Blocked.".into()),
            })]
        );
    }

    // --- enriched producer: permission/canAct + definition labels ---

    fn permission_actor(role: &str, permissions: Option<Vec<&str>>) -> FlowResolutionActor {
        FlowResolutionActor {
            user_id: "actor-user".into(),
            company_id: "company".into(),
            assignment_id: "a-1".into(),
            role: role.into(),
            branch_id: None,
            department_id: None,
            has_inventory_read: false,
            has_commerce_read: false,
            has_leave_evidence_read: false,
            has_authority_context: false,
            session_id: None,
            authority_revision: None,
            assignment_version: None,
            role_revision: None,
            identity_version: None,
            emergency_until: None,
            hr_appointment_version: None,
            permissions: permissions.map(|list| list.into_iter().map(str::to_owned).collect()),
            display_name: None,
        }
    }

    #[test]
    fn workflow_permission_matches_catalogue_reduction() {
        // No permission list: the definition's roles ([role]) decide.
        let actor = permission_actor("finance_approver", None);
        assert!(actor.has_workflow_permission("finance_approver"));
        assert!(!actor.has_workflow_permission("treasury"));
        // Present list: only listed ids admit, role is irrelevant.
        let actor = permission_actor("viewer", Some(vec!["workflow.treasury"]));
        assert!(actor.has_workflow_permission("treasury"));
        assert!(!actor.has_workflow_permission("finance_approver"));
        // Explicit constructor attaches the list.
        let actor = permission_actor("viewer", None)
            .with_permissions(vec!["workflow.finance_approver".into()]);
        assert!(actor.has_workflow_permission("finance_approver"));
    }

    #[test]
    fn display_name_builder_attaches_actor_name() {
        let actor = permission_actor("viewer", None);
        assert_eq!(actor.display_name, None);
        let actor = actor.with_display_name("Solo Display".to_owned());
        assert_eq!(actor.display_name.as_deref(), Some("Solo Display"));
    }

    #[test]
    fn flow_role_allowed_covers_declared_and_identity_roles() {
        let actor = permission_actor("treasury", None);
        // Declared allowedRoles: any granting role admits.
        assert!(flow_role_allowed(
            &actor,
            "finance_approver",
            &["finance_approver".to_owned(), "treasury".to_owned()]
        ));
        assert!(!flow_role_allowed(
            &actor,
            "finance_approver",
            &["finance_approver".to_owned()]
        ));
        // No declared roles: identity-participation roles admit.
        for role in [
            "requester",
            "assignee",
            "team_lead",
            "team_member",
            "personal_approver",
        ] {
            assert!(flow_role_allowed(&actor, role, &[]), "{role}");
        }
        // named/department map to people_manager; others to themselves.
        let manager = permission_actor("people_manager", None);
        assert!(flow_role_allowed(&manager, "named", &[]));
        assert!(flow_role_allowed(&manager, "department", &[]));
        assert!(!flow_role_allowed(&actor, "named", &[]));
        assert!(!flow_role_allowed(&actor, "finance_approver", &[]));
    }

    #[test]
    fn flow_can_act_requires_primary_role_and_no_blocker_or_decoration() {
        let actor = permission_actor("finance_approver", None);
        let allowed = vec!["finance_approver".to_owned()];
        let act = |primary: Option<&str>, blocker: Option<&str>, blocked: bool| {
            flow_can_act(
                &actor,
                primary,
                "finance_approver",
                &allowed,
                blocker,
                blocked,
            )
        };
        assert!(act(Some("actor-user"), None, false));
        assert!(!act(Some("other-user"), None, false));
        assert!(!act(None, None, false));
        assert!(!act(Some("actor-user"), Some("Blocked."), false));
        // JS truthiness: an empty-string blocker never blocks.
        assert!(act(Some("actor-user"), Some(""), false));
        // Document decoration zeroes canAct with canManage.
        assert!(!act(Some("actor-user"), None, true));
    }

    fn step_named<'a>(steps: &'a [StepDef], key: &str) -> &'a StepDef {
        steps.iter().find(|step| step.key == key).unwrap()
    }

    #[test]
    fn definitions_carry_retained_actions_and_allowed_roles() {
        let row = row_of(vec![
            ("kind", "purchase"),
            ("state", "draft"),
            ("created_by", "owner-user"),
            ("company_id", "company"),
        ]);
        let mut inputs = DefinitionInputs::default();
        inputs
            .role_pools
            .insert("purchasing_manager".to_owned(), vec!["mgr-user".to_owned()]);
        inputs
            .role_pools
            .insert("warehouse_manager".to_owned(), vec!["wh-user".to_owned()]);
        let resolved = definitions(FlowKind::Order, &row, &inputs).unwrap();
        let draft = step_named(&resolved.steps, "draft");
        assert_eq!(draft.action, "Prepare and submit order");
        assert_eq!(
            draft.allowed_roles,
            vec!["purchasing_operator", "purchasing_manager", "holding_owner"]
        );
        let submitted = step_named(&resolved.steps, "submitted");
        assert_eq!(submitted.action, "Approve order");
        assert_eq!(
            submitted.allowed_roles,
            vec!["purchasing_manager", "holding_owner"]
        );
        assert_eq!(
            step_named(&resolved.steps, "confirmed").action,
            "Receive goods"
        );
        assert_eq!(
            step_named(&resolved.steps, "stock_gl").action,
            "Review and post goods movement GL"
        );
    }

    #[test]
    fn payroll_definitions_keep_spliced_allowed_roles() {
        let row = row_of(vec![
            ("status", "draft"),
            ("created_by", "creator-user"),
            ("company_id", "company"),
        ]);
        let mut inputs = DefinitionInputs::default();
        inputs
            .role_pools
            .insert("payroll_preparer".to_owned(), vec!["prep".into()]);
        inputs.role_pools.insert(
            "payroll_approver".to_owned(),
            vec!["creator-user".into(), "approver".into()],
        );
        inputs
            .role_pools
            .insert("people_manager".to_owned(), vec!["approver".into()]);
        let resolved = definitions(FlowKind::Payroll, &row, &inputs).unwrap();
        assert_eq!(
            step_named(&resolved.steps, "calculate").action,
            "Calculate payroll preview"
        );
        let in_review = step_named(&resolved.steps, "in_review");
        assert_eq!(in_review.action, "Review and approve payroll");
        // The retained in-place splice keeps both registered roles
        // even though the submitter was filtered out of the ids.
        assert_eq!(
            in_review.allowed_roles,
            vec!["payroll_approver", "people_manager"]
        );
    }

    #[test]
    fn request_definitions_stamp_team_name_on_team_steps_only() {
        let row = row_of(vec![
            ("kind", "service"),
            ("state", "queued"),
            ("created_by", "creator-user"),
            ("requester_user_id", "owner-user"),
            ("company_id", "company"),
        ]);
        let inputs = DefinitionInputs {
            request_team_name: Some("Facilities".to_owned()),
            handler_ids: vec!["member-user".into()],
            lead_ids: vec!["lead-user".into()],
            ..DefinitionInputs::default()
        };
        let resolved = definitions(FlowKind::Request, &row, &inputs).unwrap();
        assert_eq!(
            step_named(&resolved.steps, "queued").team_name.as_deref(),
            Some("Facilities")
        );
        assert_eq!(
            step_named(&resolved.steps, "in_progress")
                .team_name
                .as_deref(),
            Some("Facilities")
        );
        assert_eq!(step_named(&resolved.steps, "draft").team_name, None);
        assert_eq!(
            step_named(&resolved.steps, "in_progress").action,
            "Handle request and record outcome"
        );
    }

    #[test]
    fn invoice_and_staff_task_labels_follow_the_retained_branches() {
        let invoice_row = row_of(vec![
            ("kind", "receivable"),
            ("status", "posted"),
            ("created_by", "creator-user"),
            ("company_id", "company"),
        ]);
        let resolved = definitions(
            FlowKind::Invoice,
            &invoice_row,
            &DefinitionInputs::default(),
        )
        .unwrap();
        assert_eq!(
            step_named(&resolved.steps, "posted").action,
            "Record receipt and settle receivable"
        );
        assert_eq!(
            step_named(&resolved.steps, "draft").action,
            "Review invoice Debit / Credit and post GL"
        );

        let task_row = row_of(vec![
            ("state", "start_approval"),
            ("created_by", "creator-user"),
            ("assignee_user_id", "assignee-user"),
            ("start_approvers_json", "[\"mgr-user\"]"),
            ("completion_approvers_json", "[]"),
            ("company_id", "company"),
        ]);
        let inputs = DefinitionInputs {
            instance_phase: Some("start".to_owned()),
            instance_current_step: Some(0),
            approval_steps: vec![ApprovalStepFact {
                stage: Some("department_approval".to_owned()),
                ordinal: 0,
                approver_user_id: "mgr-user".into(),
                state: "pending".into(),
                authority: None,
                has_approver_pool: false,
                snapshot_spending_policy: false,
                has_department_policy: true,
                personal_approver: true,
            }],
            ..DefinitionInputs::default()
        };
        let resolved = definitions(FlowKind::StaffTask, &task_row, &inputs).unwrap();
        assert_eq!(
            step_named(&resolved.steps, "start_0").action,
            "Department approval"
        );
        assert_eq!(
            step_named(&resolved.steps, "work").action,
            "Start / complete assigned work"
        );
    }
}
