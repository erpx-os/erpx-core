//! PostgreSQL flow-resolution batch adapter.
//!
//! Owns the workflow-owned half of the retained `resolveFlow` batch:
//! the `companyAuthority(actor)` read (default `organization.manage`,
//! holding scope, bound to the actor's selected assignment — the exact
//! predicate of the Identity `pc_staff_company_authority` read plan)
//! and the aligned batch driver in
//! `application::flow_resolution`. The per-item flow read (purchase
//! guard, flow record, definitions, decoration) belongs to the owning
//! crates and is bound through [`FlowItemResolver`] by composition;
//! this adapter never fabricates a flow fact itself.
use crate::application::flow_resolution::{
    CommerceFlowPurchaseGuard, CommerceOrderFlowFactsPort, CompanyAuthorityReader,
    EnrichedFlowItemResolver, EnrichedFlowReads, ExpenseFlowFactsPort, ExpenseFlowGuard,
    ExpenseRouteInput, FlowItemResolver, FlowReads, InventoryFlowPurchaseGuard,
    InvoiceFlowFactsPort, InvoiceFlowGuard, JournalFlowGuard, MarkedCountAuthorityPort,
    RequestFlowFactsPort, RequestSpendingStepInput, WorkforceFlowPurchaseGuard,
    resolve_enriched_batch_with, resolve_enriched_one_with, resolve_flow_batch_with,
};
use crate::domain::flow_resolution::{
    FlowResolutionActor, FlowResolutionRef, LeaveRouteStep, PurchasedAccess, RequestRouteStepFact,
    ResolvedFlowFact, RoutingFlowFact, StaffPersonFact, commerce_decoration_manage_blocked,
    decoration_manage_blocked, parse_request_approval, payroll_history_denied,
    payroll_manage_blocked, reporting_chain,
};
use crate::domain::routing_attention::FlowKind;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use serde_json::Value;
use sqlx::PgConnection;

/// The retained `companyAuthority` default permission.
pub const COMPANY_MANAGE_PERMISSION: &str = "organization.manage";

/// Reads live company authority on the caller's connection: an active,
/// unrevoked, holding-scope assignment (the actor's selected
/// assignment) whose role grants `organization.manage` for the
/// selected company at `now`. This is the retained
/// `SQL_STAFF_COMPANY_AUTHORITY` predicate with the permission and the
/// two `now` binds in their original positions.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PgCompanyAuthority;

impl CompanyAuthorityReader for PgCompanyAuthority {
    fn company_authority<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        Box::pin(async move {
            let now = now.get();
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM assignments WHERE id=$1 AND company_id=$2 AND user_id=$3 \
                 AND iam_role_allows(role,company_id,$4) \
                 AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
                 AND scope_kind='holding' AND revoked_at IS NULL \
                 AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
                 AND iam_principal_active(user_id,company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
                 AND valid_from<=$5 AND valid_until>$6)",
            )
            .bind(&actor.assignment_id)
            .bind(&actor.company_id)
            .bind(&actor.user_id)
            .bind(COMPANY_MANAGE_PERMISSION)
            .bind(now)
            .bind(now)
            .fetch_one(&mut *connection)
            .await
            .map_err(PgTransactionError::from)
        })
    }
}

/// The composition seam for the Work Projection routing probe: holds
/// the bound per-item resolver and resolves a whole ref batch on the
/// caller's Holding connection, attaching the one live
/// `companyAuthority` fact per the exact batch contract in
/// `application::flow_resolution`.
#[derive(Debug)]
pub struct PgFlowRouting<R> {
    resolver: R,
}

impl<R: FlowItemResolver> PgFlowRouting<R> {
    pub fn new(resolver: R) -> Self {
        Self { resolver }
    }

    pub fn resolver(&self) -> &R {
        &self.resolver
    }

    pub async fn resolve_batch(
        &self,
        connection: &mut PgConnection,
        actor: &FlowResolutionActor,
        items: &[FlowResolutionRef],
        now: TimestampMillis,
    ) -> Result<Vec<Option<RoutingFlowFact>>, PgTransactionError<BusinessError>> {
        let mut reads = PgReads {
            resolver: &self.resolver,
            authority: &PgCompanyAuthority,
            actor,
            now,
        };
        resolve_flow_batch_with(connection, &mut reads, items).await
    }
}

/// Binds the two batch reads to one caller connection for a single
/// `resolve_batch` call. Dropping it ends every borrow it created.
struct PgReads<'r> {
    resolver: &'r dyn FlowItemResolver,
    authority: &'r dyn CompanyAuthorityReader,
    actor: &'r FlowResolutionActor,
    now: TimestampMillis,
}

impl FlowReads<PgConnection> for PgReads<'_> {
    fn resolve_item<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        kind: FlowKind,
        id: &'a str,
    ) -> PgWorkFuture<'a, ResolvedFlowFact, BusinessError> {
        self.resolver
            .resolve_flow_item(connection, self.actor, kind, id, self.now)
    }

    fn read_authority<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        self.authority
            .company_authority(connection, self.actor, self.now)
    }
}

use crate::adapters::flow_resolution_sql::{
    SQL_ELIGIBLE_ROLE_USERS, SQL_STAFF_ACTIVE_PERSON, SQL_STAFF_PEOPLE, SQL_STAFF_REQUEST_ROUTE,
    SQL_WORKFLOW_FLOW_ROUTING_PEOPLE, SQL_WORKFLOW_ROLE_USERS,
};
use crate::domain::flow_resolution::{
    ApprovalStepFact, DefinitionInputs, definitions, flow_blocker, parse_invoice_approval,
    step_blocker,
};
use erpx_platform_shared_server::public::FailureKind;
use sqlx::{AssertSqlSafe, Column, Row};
use std::collections::{BTreeMap, HashMap, HashSet};

fn flow_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "FLOW_NOT_FOUND",
        "Workflow document not found in this company.",
    )
}

fn flow_document_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FLOW_DOCUMENT_INVALID",
        "The workflow document facts are invalid.",
    )
}

/// The unguarded resolver's refusal for kinds it does not implement
/// (the seven purchase-guarded kinds). Deliberately non-skip: binding
/// this resolver for a guarded kind must fail loudly, never silently
/// drop items.
fn flow_kind_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FLOW_KIND_NOT_IN_THIS_RESOLVER",
        "This resolver does not cover that flow kind.",
    )
}

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Retained `Row` access: `str()` of a missing/null/non-text value is
/// the empty string; JSON scalars stringify like JS `String(value)`.
fn text_of(row: &sqlx::postgres::PgRow, name: &str) -> String {
    if let Ok(Some(value)) = row.try_get::<Option<String>, _>(name) {
        return value;
    }
    if let Ok(Some(value)) = row.try_get::<Option<serde_json::Value>, _>(name) {
        return match value {
            serde_json::Value::String(text) => text,
            other => other.to_string(),
        };
    }
    if let Ok(Some(value)) = row.try_get::<Option<i64>, _>(name) {
        return value.to_string();
    }
    if let Ok(Some(value)) = row.try_get::<Option<bool>, _>(name) {
        return value.to_string();
    }
    String::new()
}

fn row_fields(row: &sqlx::postgres::PgRow) -> BTreeMap<String, String> {
    row.columns()
        .iter()
        .map(|column| {
            let name = column.name().to_owned();
            (name.clone(), text_of(row, &name))
        })
        .collect()
}

fn field<'a>(row: &'a BTreeMap<String, String>, name: &str) -> &'a str {
    row.get(name).map(String::as_str).unwrap_or("")
}

fn first_truthy_field<'a>(row: &'a BTreeMap<String, String>, names: &[&str]) -> &'a str {
    for name in names {
        let value = field(row, name);
        if !value.is_empty() {
            return value;
        }
    }
    ""
}

#[derive(Clone)]
struct Scope {
    company: String,
    branch: Option<String>,
    department: Option<String>,
}

fn scope_for(row: &BTreeMap<String, String>) -> Scope {
    let branch = field(row, "branch_id");
    let department = field(row, "department_id");
    Scope {
        company: field(row, "company_id").to_owned(),
        branch: if branch.is_empty() {
            None
        } else {
            Some(branch.to_owned())
        },
        department: if department.is_empty() {
            None
        } else {
            Some(department.to_owned())
        },
    }
}

/// First real `FlowItemResolver`: the four unguarded kinds
/// (`staff_task`, `request`, `payroll`, `record`) with the exact TS
/// `readFlow` current/blocker derivation — per-kind flow record
/// (`SELECT *` company-scoped, the owner native plans), the retained
/// `definitions()` branch, then step materialization over saved route
/// primaries, flow defaults, the active people/members roster and
/// current-person principals. No purchase guards run for these kinds.
/// Payroll lives in [`PgPayrollFlowResolver`] because its
/// purchased-history decoration is a purchase refusal.
///
/// Deliberate bounds, all failing loud rather than guessing:
/// - guarded kinds (`invoice`, `journal`, `expense`, `leave`, `order`,
///   `stock_count`, `transfer`) refuse with
///   `FLOW_KIND_NOT_IN_THIS_RESOLVER`;
/// - non-`service` `request` rows refuse with
///   `FLOW_REQUEST_ROUTE_PORT_UNAVAILABLE` (their steps come from the
///   People Payroll `expenseRoute`/`spendingStepCandidates` ports,
///   not yet native in this crate);
/// - the `recorded`/`upcoming` step statuses and `next` are not
///   projected: they never affect `current` or `blocker`, so the
///   history read is skipped.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PgUnguardedFlowResolver;

impl FlowItemResolver for PgUnguardedFlowResolver {
    fn resolve_flow_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, ResolvedFlowFact, BusinessError> {
        Box::pin(async move {
            match kind {
                FlowKind::StaffTask | FlowKind::Record => {
                    resolve_document(
                        connection, actor, kind, id, now, None, None, None, None, None, None, None,
                        None, None, None, None,
                    )
                    .await
                }
                _ => Err(flow_kind_unavailable().into()),
            }
        })
    }
}

/// The guarded Inventory sibling resolver for `stock_count` and
/// `transfer`: runs the bound purchase guard first (the retained
/// pre-guard), then the shared document read, then the
/// count/transfer decoration. Other kinds refuse loudly; composition
/// binds it beside [`PgUnguardedFlowResolver`] (see
/// [`PgCombinedFlowResolver`]).
#[derive(Debug)]
pub struct PgInventoryFlowResolver<G, A = ()> {
    guard: G,
    authority: A,
}

impl<G: InventoryFlowPurchaseGuard, A> PgInventoryFlowResolver<G, A> {
    pub fn with_authority(guard: G, authority: A) -> Self {
        Self { guard, authority }
    }

    pub fn guard(&self) -> &G {
        &self.guard
    }

    pub fn authority(&self) -> &A {
        &self.authority
    }
}

impl<G: InventoryFlowPurchaseGuard> PgInventoryFlowResolver<G, ()> {
    /// Unbound authority: marked counts refuse loudly with
    /// `FLOW_COUNT_MARKED_PORT_UNAVAILABLE`, exactly as before the
    /// authority port landed.
    pub fn new(guard: G) -> Self {
        Self {
            guard,
            authority: (),
        }
    }
}

impl<G: InventoryFlowPurchaseGuard, A: MarkedCountAuthorityPort> FlowItemResolver
    for PgInventoryFlowResolver<G, A>
{
    fn resolve_flow_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, ResolvedFlowFact, BusinessError> {
        Box::pin(async move {
            match kind {
                FlowKind::StockCount | FlowKind::Transfer => {
                    resolve_document(
                        connection,
                        actor,
                        kind,
                        id,
                        now,
                        Some(&self.guard),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        Some(&self.authority),
                    )
                    .await
                }
                _ => Err(flow_kind_unavailable().into()),
            }
        })
    }
}

/// The guarded People Payroll workforce sibling resolver for
/// `leave`: runs the bound workforce purchase guard first (the
/// retained pre-guard), then the shared document read with the
/// organization people route when no approval steps are saved, then
/// the workforce decoration. Other kinds refuse loudly.
#[derive(Debug)]
pub struct PgLeaveFlowResolver<W> {
    guard: W,
}

impl<W: WorkforceFlowPurchaseGuard> PgLeaveFlowResolver<W> {
    pub fn new(guard: W) -> Self {
        Self { guard }
    }

    pub fn guard(&self) -> &W {
        &self.guard
    }
}

impl<W: WorkforceFlowPurchaseGuard> FlowItemResolver for PgLeaveFlowResolver<W> {
    fn resolve_flow_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, ResolvedFlowFact, BusinessError> {
        Box::pin(async move {
            match kind {
                FlowKind::Leave => {
                    resolve_document(
                        connection,
                        actor,
                        kind,
                        id,
                        now,
                        None,
                        Some(&self.guard),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    )
                    .await
                }
                _ => Err(flow_kind_unavailable().into()),
            }
        })
    }
}

/// The guarded Finance sibling resolver for `journal`: runs the
/// bound legacy-field fence first, then the shared document read
/// (with the linked order's stock-GL primary preferred into the
/// draft step). Other kinds refuse loudly.
#[derive(Debug)]
pub struct PgJournalFlowResolver<J> {
    guard: J,
}

impl<J: JournalFlowGuard> PgJournalFlowResolver<J> {
    pub fn new(guard: J) -> Self {
        Self { guard }
    }

    pub fn guard(&self) -> &J {
        &self.guard
    }
}

impl<J: JournalFlowGuard> FlowItemResolver for PgJournalFlowResolver<J> {
    fn resolve_flow_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, ResolvedFlowFact, BusinessError> {
        Box::pin(async move {
            match kind {
                FlowKind::Journal => {
                    resolve_document(
                        connection,
                        actor,
                        kind,
                        id,
                        now,
                        None,
                        None,
                        Some(&self.guard),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    )
                    .await
                }
                _ => Err(flow_kind_unavailable().into()),
            }
        })
    }
}

/// The guarded Commerce sibling resolver for `order`: runs the
/// bound purchase guard first (the retained pre-guard), reads the
/// order facts through the bound facts port, then the shared
/// document read and the commerce decoration. Other kinds refuse
/// loudly.
#[derive(Debug)]
pub struct PgOrderFlowResolver<G, F> {
    guard: G,
    facts: F,
}

impl<G: CommerceFlowPurchaseGuard, F: CommerceOrderFlowFactsPort> PgOrderFlowResolver<G, F> {
    pub fn new(guard: G, facts: F) -> Self {
        Self { guard, facts }
    }

    pub fn guard(&self) -> &G {
        &self.guard
    }

    pub fn facts(&self) -> &F {
        &self.facts
    }
}

impl<G: CommerceFlowPurchaseGuard, F: CommerceOrderFlowFactsPort> FlowItemResolver
    for PgOrderFlowResolver<G, F>
{
    fn resolve_flow_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, ResolvedFlowFact, BusinessError> {
        Box::pin(async move {
            match kind {
                FlowKind::Order => {
                    resolve_document(
                        connection,
                        actor,
                        kind,
                        id,
                        now,
                        None,
                        None,
                        None,
                        Some(&self.guard),
                        Some(&self.facts),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    )
                    .await
                }
                _ => Err(flow_kind_unavailable().into()),
            }
        })
    }
}

impl<G: CommerceFlowPurchaseGuard, F: CommerceOrderFlowFactsPort> PgOrderFlowResolver<G, F> {
    /// Resolve the order's per-step primaries/blockers (retained
    /// FlowView steps), running the same purchase guard first as
    /// [`FlowItemResolver::resolve_flow_item`]: guard refusals
    /// propagate unchanged, a missing order resolves to `None`
    /// (the retained `FLOW_NOT_FOUND` arm), and every defined step
    /// carries its selected primary (canonical id + display name)
    /// and effective blocker — the invoicing step's pair is what
    /// the supplier-bill work binding consumes. Existing
    /// `resolve_flow_item` behaviour is unchanged.
    pub async fn resolve_order_steps(
        &self,
        connection: &mut PgConnection,
        actor: &FlowResolutionActor,
        id: &str,
        now: TimestampMillis,
    ) -> Result<
        Option<Vec<crate::domain::flow_resolution::OrderFlowStepFact>>,
        PgTransactionError<BusinessError>,
    > {
        match resolve_document_inner(
            connection,
            actor,
            FlowKind::Order,
            id,
            now,
            DocPorts {
                inventory_guard: None,
                workforce_guard: None,
                journal_guard: None,
                order_guard: Some(&self.guard),
                order_facts: Some(&self.facts),
                invoice_guard: None,
                invoice_facts: None,
                expense_guard: None,
                expense_facts: None,
                request_facts: None,
                marked_authority: None,
            },
            DocFlags {
                steps: true,
                history: false,
            },
        )
        .await
        {
            Ok((_, steps, _, _)) => Ok(Some(steps)),
            Err(PgTransactionError::Business(error))
                if error.kind == FailureKind::NotFound && error.code == "FLOW_NOT_FOUND" =>
            {
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }
}

/// The guarded Finance sibling resolver for `invoice`: runs the
/// bound legacy-invoice fence first (an `Unavailable` refusal fails
/// the whole batch), then the shared document read with the bound
/// invoice facts port (linked request, journal poster, spending
/// pools). There is no invoice decoration. Other kinds refuse
/// loudly.
#[derive(Debug)]
pub struct PgInvoiceFlowResolver<G, F> {
    guard: G,
    facts: F,
}

impl<G: InvoiceFlowGuard, F: InvoiceFlowFactsPort> PgInvoiceFlowResolver<G, F> {
    pub fn new(guard: G, facts: F) -> Self {
        Self { guard, facts }
    }

    pub fn guard(&self) -> &G {
        &self.guard
    }

    pub fn facts(&self) -> &F {
        &self.facts
    }
}

impl<G: InvoiceFlowGuard, F: InvoiceFlowFactsPort> FlowItemResolver
    for PgInvoiceFlowResolver<G, F>
{
    fn resolve_flow_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, ResolvedFlowFact, BusinessError> {
        Box::pin(async move {
            match kind {
                FlowKind::Invoice => {
                    resolve_document(
                        connection,
                        actor,
                        kind,
                        id,
                        now,
                        None,
                        None,
                        None,
                        None,
                        None,
                        Some(&self.guard),
                        Some(&self.facts),
                        None,
                        None,
                        None,
                        None,
                    )
                    .await
                }
                _ => Err(flow_kind_unavailable().into()),
            }
        })
    }
}

/// The guarded People Payroll sibling resolver for `expense`:
/// runs the bound purchase guard first, reads the route-stack
/// facts through the bound facts port, then the shared document
/// read and the expense decoration. Other kinds refuse loudly.
#[derive(Debug)]
pub struct PgExpenseFlowResolver<G, F> {
    guard: G,
    facts: F,
}

impl<G: ExpenseFlowGuard, F: ExpenseFlowFactsPort> PgExpenseFlowResolver<G, F> {
    pub fn new(guard: G, facts: F) -> Self {
        Self { guard, facts }
    }

    pub fn guard(&self) -> &G {
        &self.guard
    }

    pub fn facts(&self) -> &F {
        &self.facts
    }
}

impl<G: ExpenseFlowGuard, F: ExpenseFlowFactsPort> FlowItemResolver
    for PgExpenseFlowResolver<G, F>
{
    fn resolve_flow_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, ResolvedFlowFact, BusinessError> {
        Box::pin(async move {
            match kind {
                FlowKind::Expense => {
                    resolve_document(
                        connection,
                        actor,
                        kind,
                        id,
                        now,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        Some(&self.guard),
                        Some(&self.facts),
                        None,
                        None,
                    )
                    .await
                }
                _ => Err(flow_kind_unavailable().into()),
            }
        })
    }
}

/// The payroll sibling resolver: the shared document read plus
/// the retained `payrollDocumentFlow` decoration, applied after
/// derivation exactly like the retained adapter — an enforced
/// access fact without history refuses the read
/// (`PACKAGE_REQUIRED`), and a fact without settle-existing zeroes
/// `canManage` with current/blocker unchanged. Composition binds
/// the workforce guard's payroll entry to the People Payroll owner
/// port (`require_payroll_flow_access` to be landed there: people
/// enforcement mode, current-assignment read, `people.payroll`
/// catalogue decisions); this crate carries no such port yet.
#[derive(Debug)]
pub struct PgPayrollFlowResolver<W> {
    guard: W,
}

impl<W: WorkforceFlowPurchaseGuard> PgPayrollFlowResolver<W> {
    pub fn new(guard: W) -> Self {
        Self { guard }
    }

    pub fn guard(&self) -> &W {
        &self.guard
    }
}

impl<W: WorkforceFlowPurchaseGuard> FlowItemResolver for PgPayrollFlowResolver<W> {
    fn resolve_flow_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, ResolvedFlowFact, BusinessError> {
        Box::pin(async move {
            match kind {
                FlowKind::Payroll => {
                    resolve_document(
                        connection,
                        actor,
                        kind,
                        id,
                        now,
                        None,
                        Some(&self.guard),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    )
                    .await
                }
                _ => Err(flow_kind_unavailable().into()),
            }
        })
    }
}

/// The request sibling resolver: service rows resolve through the
/// shared core with no port calls; non-service rows route through
/// the bound facts port (fresh purchase route, saved-route step
/// candidates, department-only fallback). Other kinds refuse loudly.
#[derive(Debug)]
pub struct PgRequestFlowResolver<F> {
    facts: F,
}

impl<F: RequestFlowFactsPort> PgRequestFlowResolver<F> {
    pub fn new(facts: F) -> Self {
        Self { facts }
    }

    pub fn facts(&self) -> &F {
        &self.facts
    }
}

impl<F: RequestFlowFactsPort> FlowItemResolver for PgRequestFlowResolver<F> {
    fn resolve_flow_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, ResolvedFlowFact, BusinessError> {
        Box::pin(async move {
            match kind {
                FlowKind::Request => {
                    resolve_document(
                        connection,
                        actor,
                        kind,
                        id,
                        now,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        Some(&self.facts),
                        None,
                    )
                    .await
                }
                _ => Err(flow_kind_unavailable().into()),
            }
        })
    }
}

// ---------------------------------------------------------------------------
// Enriched-fact producers: parallel `EnrichedFlowItemResolver` impls
// over the same shared document read (same guards, same records,
// same definitions). Each mirrors its routing sibling's guard
// arguments exactly and returns only the enriched projection; the
// routing path above is unchanged.
// ---------------------------------------------------------------------------

type EnrichedResult<'a> =
    PgWorkFuture<'a, crate::domain::flow_work::EnrichedFlowFact, BusinessError>;

impl EnrichedFlowItemResolver for PgUnguardedFlowResolver {
    fn resolve_enriched_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> EnrichedResult<'a> {
        Box::pin(async move {
            match kind {
                FlowKind::StaffTask | FlowKind::Record => {
                    resolve_document_enriched(
                        connection, actor, kind, id, now, None, None, None, None, None, None, None,
                        None, None, None, None,
                    )
                    .await
                }
                _ => Err(flow_kind_unavailable().into()),
            }
        })
    }
}

impl<G: InventoryFlowPurchaseGuard, A: MarkedCountAuthorityPort> EnrichedFlowItemResolver
    for PgInventoryFlowResolver<G, A>
{
    fn resolve_enriched_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> EnrichedResult<'a> {
        Box::pin(async move {
            match kind {
                FlowKind::StockCount | FlowKind::Transfer => {
                    resolve_document_enriched(
                        connection,
                        actor,
                        kind,
                        id,
                        now,
                        Some(&self.guard),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        Some(&self.authority),
                    )
                    .await
                }
                _ => Err(flow_kind_unavailable().into()),
            }
        })
    }
}

impl<W: WorkforceFlowPurchaseGuard> EnrichedFlowItemResolver for PgLeaveFlowResolver<W> {
    fn resolve_enriched_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> EnrichedResult<'a> {
        Box::pin(async move {
            match kind {
                FlowKind::Leave => {
                    resolve_document_enriched(
                        connection,
                        actor,
                        kind,
                        id,
                        now,
                        None,
                        Some(&self.guard),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    )
                    .await
                }
                _ => Err(flow_kind_unavailable().into()),
            }
        })
    }
}

impl<J: JournalFlowGuard> EnrichedFlowItemResolver for PgJournalFlowResolver<J> {
    fn resolve_enriched_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> EnrichedResult<'a> {
        Box::pin(async move {
            match kind {
                FlowKind::Journal => {
                    resolve_document_enriched(
                        connection,
                        actor,
                        kind,
                        id,
                        now,
                        None,
                        None,
                        Some(&self.guard),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    )
                    .await
                }
                _ => Err(flow_kind_unavailable().into()),
            }
        })
    }
}

impl<G: CommerceFlowPurchaseGuard, F: CommerceOrderFlowFactsPort> EnrichedFlowItemResolver
    for PgOrderFlowResolver<G, F>
{
    fn resolve_enriched_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> EnrichedResult<'a> {
        Box::pin(async move {
            match kind {
                FlowKind::Order => {
                    resolve_document_enriched(
                        connection,
                        actor,
                        kind,
                        id,
                        now,
                        None,
                        None,
                        None,
                        Some(&self.guard),
                        Some(&self.facts),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    )
                    .await
                }
                _ => Err(flow_kind_unavailable().into()),
            }
        })
    }
}

impl<G: InvoiceFlowGuard, F: InvoiceFlowFactsPort> EnrichedFlowItemResolver
    for PgInvoiceFlowResolver<G, F>
{
    fn resolve_enriched_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> EnrichedResult<'a> {
        Box::pin(async move {
            match kind {
                FlowKind::Invoice => {
                    resolve_document_enriched(
                        connection,
                        actor,
                        kind,
                        id,
                        now,
                        None,
                        None,
                        None,
                        None,
                        None,
                        Some(&self.guard),
                        Some(&self.facts),
                        None,
                        None,
                        None,
                        None,
                    )
                    .await
                }
                _ => Err(flow_kind_unavailable().into()),
            }
        })
    }
}

impl<G: ExpenseFlowGuard, F: ExpenseFlowFactsPort> EnrichedFlowItemResolver
    for PgExpenseFlowResolver<G, F>
{
    fn resolve_enriched_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> EnrichedResult<'a> {
        Box::pin(async move {
            match kind {
                FlowKind::Expense => {
                    resolve_document_enriched(
                        connection,
                        actor,
                        kind,
                        id,
                        now,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        Some(&self.guard),
                        Some(&self.facts),
                        None,
                        None,
                    )
                    .await
                }
                _ => Err(flow_kind_unavailable().into()),
            }
        })
    }
}

impl<W: WorkforceFlowPurchaseGuard> EnrichedFlowItemResolver for PgPayrollFlowResolver<W> {
    fn resolve_enriched_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> EnrichedResult<'a> {
        Box::pin(async move {
            match kind {
                FlowKind::Payroll => {
                    resolve_document_enriched(
                        connection,
                        actor,
                        kind,
                        id,
                        now,
                        None,
                        Some(&self.guard),
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                    )
                    .await
                }
                _ => Err(flow_kind_unavailable().into()),
            }
        })
    }
}

impl<F: RequestFlowFactsPort> EnrichedFlowItemResolver for PgRequestFlowResolver<F> {
    fn resolve_enriched_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> EnrichedResult<'a> {
        Box::pin(async move {
            match kind {
                FlowKind::Request => {
                    resolve_document_enriched(
                        connection,
                        actor,
                        kind,
                        id,
                        now,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        None,
                        Some(&self.facts),
                        None,
                    )
                    .await
                }
                _ => Err(flow_kind_unavailable().into()),
            }
        })
    }
}

/// Composition-facing resolver covering all eleven implemented
/// kinds: the four unguarded kinds, guarded `stock_count`/
/// `transfer` behind the bound Inventory purchase guard, guarded
/// `leave` behind the bound workforce purchase guard, guarded
/// `journal` behind the bound Finance legacy-field fence, guarded
/// `order` behind the bound Commerce purchase guard + facts port,
/// guarded `invoice` behind the bound Finance legacy-invoice fence
/// + facts port, and guarded `expense` behind the bound People
///   Payroll purchase guard + route-stack facts port.
#[derive(Debug)]
pub struct PgCombinedFlowResolver<I, W, J, G, F, V, S, E, FE, RF, A = ()> {
    inventory: PgInventoryFlowResolver<I, A>,
    leave: PgLeaveFlowResolver<W>,
    journal: PgJournalFlowResolver<J>,
    order: PgOrderFlowResolver<G, F>,
    invoice: PgInvoiceFlowResolver<V, S>,
    expense: PgExpenseFlowResolver<E, FE>,
    payroll: PgPayrollFlowResolver<W>,
    request: PgRequestFlowResolver<RF>,
}

#[derive(Debug)]
pub struct PgCombinedFlowResolvers<I, W, J, G, F, V, S, E, FE, RF, A = ()> {
    pub inventory: PgInventoryFlowResolver<I, A>,
    pub leave: PgLeaveFlowResolver<W>,
    pub journal: PgJournalFlowResolver<J>,
    pub order: PgOrderFlowResolver<G, F>,
    pub invoice: PgInvoiceFlowResolver<V, S>,
    pub expense: PgExpenseFlowResolver<E, FE>,
    pub payroll: PgPayrollFlowResolver<W>,
    pub request: PgRequestFlowResolver<RF>,
}

impl<
    I: InventoryFlowPurchaseGuard,
    W: WorkforceFlowPurchaseGuard,
    J: JournalFlowGuard,
    G: CommerceFlowPurchaseGuard,
    F: CommerceOrderFlowFactsPort,
    V: InvoiceFlowGuard,
    S: InvoiceFlowFactsPort,
    E: ExpenseFlowGuard,
    FE: ExpenseFlowFactsPort,
    RF: RequestFlowFactsPort,
    A: MarkedCountAuthorityPort,
> PgCombinedFlowResolver<I, W, J, G, F, V, S, E, FE, RF, A>
{
    pub fn new(resolvers: PgCombinedFlowResolvers<I, W, J, G, F, V, S, E, FE, RF, A>) -> Self {
        Self {
            inventory: resolvers.inventory,
            leave: resolvers.leave,
            journal: resolvers.journal,
            order: resolvers.order,
            invoice: resolvers.invoice,
            expense: resolvers.expense,
            payroll: resolvers.payroll,
            request: resolvers.request,
        }
    }

    pub fn inventory(&self) -> &PgInventoryFlowResolver<I, A> {
        &self.inventory
    }

    pub fn leave(&self) -> &PgLeaveFlowResolver<W> {
        &self.leave
    }

    pub fn journal(&self) -> &PgJournalFlowResolver<J> {
        &self.journal
    }

    pub fn order(&self) -> &PgOrderFlowResolver<G, F> {
        &self.order
    }

    pub fn invoice(&self) -> &PgInvoiceFlowResolver<V, S> {
        &self.invoice
    }

    pub fn expense(&self) -> &PgExpenseFlowResolver<E, FE> {
        &self.expense
    }

    pub fn request(&self) -> &PgRequestFlowResolver<RF> {
        &self.request
    }

    pub fn payroll(&self) -> &PgPayrollFlowResolver<W> {
        &self.payroll
    }
}

impl<
    I: InventoryFlowPurchaseGuard,
    W: WorkforceFlowPurchaseGuard,
    J: JournalFlowGuard,
    G: CommerceFlowPurchaseGuard,
    F: CommerceOrderFlowFactsPort,
    V: InvoiceFlowGuard,
    S: InvoiceFlowFactsPort,
    E: ExpenseFlowGuard,
    FE: ExpenseFlowFactsPort,
    RF: RequestFlowFactsPort,
    A: MarkedCountAuthorityPort,
> FlowItemResolver for PgCombinedFlowResolver<I, W, J, G, F, V, S, E, FE, RF, A>
{
    fn resolve_flow_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, ResolvedFlowFact, BusinessError> {
        Box::pin(async move {
            match kind {
                FlowKind::StockCount | FlowKind::Transfer => {
                    self.inventory
                        .resolve_flow_item(connection, actor, kind, id, now)
                        .await
                }
                FlowKind::Leave => {
                    self.leave
                        .resolve_flow_item(connection, actor, kind, id, now)
                        .await
                }
                FlowKind::Journal => {
                    self.journal
                        .resolve_flow_item(connection, actor, kind, id, now)
                        .await
                }
                FlowKind::Order => {
                    self.order
                        .resolve_flow_item(connection, actor, kind, id, now)
                        .await
                }
                FlowKind::Invoice => {
                    self.invoice
                        .resolve_flow_item(connection, actor, kind, id, now)
                        .await
                }
                FlowKind::Expense => {
                    self.expense
                        .resolve_flow_item(connection, actor, kind, id, now)
                        .await
                }
                FlowKind::Payroll => {
                    self.payroll
                        .resolve_flow_item(connection, actor, kind, id, now)
                        .await
                }
                FlowKind::Request => {
                    self.request
                        .resolve_flow_item(connection, actor, kind, id, now)
                        .await
                }
                FlowKind::StaffTask | FlowKind::Record => {
                    PgUnguardedFlowResolver
                        .resolve_flow_item(connection, actor, kind, id, now)
                        .await
                }
            }
        })
    }
}

impl<
    I: InventoryFlowPurchaseGuard,
    W: WorkforceFlowPurchaseGuard,
    J: JournalFlowGuard,
    G: CommerceFlowPurchaseGuard,
    F: CommerceOrderFlowFactsPort,
    V: InvoiceFlowGuard,
    S: InvoiceFlowFactsPort,
    E: ExpenseFlowGuard,
    FE: ExpenseFlowFactsPort,
    RF: RequestFlowFactsPort,
    A: MarkedCountAuthorityPort,
> EnrichedFlowItemResolver for PgCombinedFlowResolver<I, W, J, G, F, V, S, E, FE, RF, A>
{
    fn resolve_enriched_item<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a FlowResolutionActor,
        kind: FlowKind,
        id: &'a str,
        now: TimestampMillis,
    ) -> EnrichedResult<'a> {
        Box::pin(async move {
            match kind {
                FlowKind::StockCount | FlowKind::Transfer => {
                    self.inventory
                        .resolve_enriched_item(connection, actor, kind, id, now)
                        .await
                }
                FlowKind::Leave => {
                    self.leave
                        .resolve_enriched_item(connection, actor, kind, id, now)
                        .await
                }
                FlowKind::Journal => {
                    self.journal
                        .resolve_enriched_item(connection, actor, kind, id, now)
                        .await
                }
                FlowKind::Order => {
                    self.order
                        .resolve_enriched_item(connection, actor, kind, id, now)
                        .await
                }
                FlowKind::Invoice => {
                    self.invoice
                        .resolve_enriched_item(connection, actor, kind, id, now)
                        .await
                }
                FlowKind::Expense => {
                    self.expense
                        .resolve_enriched_item(connection, actor, kind, id, now)
                        .await
                }
                FlowKind::Payroll => {
                    self.payroll
                        .resolve_enriched_item(connection, actor, kind, id, now)
                        .await
                }
                FlowKind::Request => {
                    self.request
                        .resolve_enriched_item(connection, actor, kind, id, now)
                        .await
                }
                FlowKind::StaffTask | FlowKind::Record => {
                    PgUnguardedFlowResolver
                        .resolve_enriched_item(connection, actor, kind, id, now)
                        .await
                }
            }
        })
    }
}

fn flow_candidate_value(candidate: &crate::domain::flow_resolution::FlowCandidateFact) -> Value {
    serde_json::json!({
        "userId": candidate.user_id,
        "name": candidate.name,
        "teamId": candidate.team_id,
        "teamName": candidate.team_name,
    })
}

fn flow_step_value(step: &crate::domain::flow_resolution::OrderFlowStepFact) -> Value {
    let candidates: Vec<Value> = step.candidates.iter().map(flow_candidate_value).collect();
    let primary = step.primary_user_id.as_ref().and_then(|user_id| {
        step.candidates
            .iter()
            .find(|candidate| &candidate.user_id == user_id)
            .map(flow_candidate_value)
    });
    serde_json::json!({
        "key": step.key,
        "action": step.action,
        "role": step.role,
        "allowedRoles": step.allowed_roles,
        "teamName": step.team_name,
        "primary": primary,
        "candidates": candidates,
        "status": step.status,
        "blocker": step.blocker,
    })
}

/// Assemble the retained `FlowView` JSON from one resolved view
/// read: scalar versions/revision/state, every defined step,
/// `current`/`next` (the retained request special cases, else
/// the step after current), `canAct`, the authority-finalized
/// `canManage`, the view blocker and the full history.
pub fn flow_view_value(
    kind: FlowKind,
    id: &str,
    fact: &crate::domain::flow_work::EnrichedFlowFact,
    steps: &[crate::domain::flow_resolution::OrderFlowStepFact],
    view: &crate::domain::flow_work::FlowViewFacts,
) -> Value {
    let step_values: Vec<Value> = steps.iter().map(flow_step_value).collect();
    let current_index = steps.iter().position(|step| step.status == "current");
    let current = current_index.map(|index| step_values[index].clone());
    let next = match (kind, current_index) {
        (FlowKind::Request, Some(index)) if steps[index].key == "in_progress" => steps
            .iter()
            .position(|step| step.key == "confirm")
            .map(|next| step_values[next].clone()),
        (FlowKind::Request, Some(index)) if steps[index].key == "waiting_requester" => steps
            .iter()
            .position(|step| step.key == "in_progress")
            .map(|next| step_values[next].clone()),
        (_, Some(index)) => step_values.get(index + 1).cloned(),
        (_, None) => None,
    };
    let history: Vec<Value> = view
        .history
        .iter()
        .map(|entry| {
            serde_json::json!({
                "action": entry.action,
                "actorName": entry.actor_name,
                "at": entry.at,
                "reason": entry.reason,
                "step": entry.step,
            })
        })
        .collect();
    serde_json::json!({
        "kind": kind.as_str(),
        "recordId": id,
        "recordVersion": view.record_version,
        "version": view.route_version,
        "defaultsRevision": view.defaults_revision,
        "state": fact.state.clone().unwrap_or_default(),
        "steps": step_values,
        "current": current,
        "next": next,
        "canAct": fact.can_act,
        "canManage": fact.can_manage,
        "blocker": fact.blocker,
        "history": history,
    })
}

impl<
    I: InventoryFlowPurchaseGuard,
    W: WorkforceFlowPurchaseGuard,
    J: JournalFlowGuard,
    G: CommerceFlowPurchaseGuard,
    F: CommerceOrderFlowFactsPort,
    V: InvoiceFlowGuard,
    S: InvoiceFlowFactsPort,
    E: ExpenseFlowGuard,
    FE: ExpenseFlowFactsPort,
    RF: RequestFlowFactsPort,
    A: MarkedCountAuthorityPort,
> PgCombinedFlowResolver<I, W, J, G, F, V, S, E, FE, RF, A>
{
    /// One full view read (enriched fact + steps + scalar view
    /// facts) for `kind`, dispatching to the same guard/facts
    /// combination the enriched sibling binds per kind.
    pub(crate) async fn resolve_view_parts(
        &self,
        connection: &mut PgConnection,
        actor: &FlowResolutionActor,
        kind: FlowKind,
        id: &str,
        now: TimestampMillis,
    ) -> Result<
        (
            crate::domain::flow_work::EnrichedFlowFact,
            Vec<crate::domain::flow_resolution::OrderFlowStepFact>,
            crate::domain::flow_work::FlowViewFacts,
        ),
        PgTransactionError<BusinessError>,
    > {
        match kind {
            FlowKind::StockCount | FlowKind::Transfer => {
                resolve_document_view(
                    connection,
                    actor,
                    kind,
                    id,
                    now,
                    Some(&self.inventory.guard),
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    Some(&self.inventory.authority),
                )
                .await
            }
            FlowKind::Leave => {
                resolve_document_view(
                    connection,
                    actor,
                    kind,
                    id,
                    now,
                    None,
                    Some(&self.leave.guard),
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                )
                .await
            }
            FlowKind::Journal => {
                resolve_document_view(
                    connection,
                    actor,
                    kind,
                    id,
                    now,
                    None,
                    None,
                    Some(&self.journal.guard),
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                )
                .await
            }
            FlowKind::Order => {
                resolve_document_view(
                    connection,
                    actor,
                    kind,
                    id,
                    now,
                    None,
                    None,
                    None,
                    Some(&self.order.guard),
                    Some(&self.order.facts),
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                )
                .await
            }
            FlowKind::Invoice => {
                resolve_document_view(
                    connection,
                    actor,
                    kind,
                    id,
                    now,
                    None,
                    None,
                    None,
                    None,
                    None,
                    Some(&self.invoice.guard),
                    Some(&self.invoice.facts),
                    None,
                    None,
                    None,
                    None,
                )
                .await
            }
            FlowKind::Expense => {
                resolve_document_view(
                    connection,
                    actor,
                    kind,
                    id,
                    now,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    Some(&self.expense.guard),
                    Some(&self.expense.facts),
                    None,
                    None,
                )
                .await
            }
            FlowKind::Payroll => {
                resolve_document_view(
                    connection,
                    actor,
                    kind,
                    id,
                    now,
                    None,
                    Some(&self.payroll.guard),
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                )
                .await
            }
            FlowKind::Request => {
                resolve_document_view(
                    connection,
                    actor,
                    kind,
                    id,
                    now,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    None,
                    Some(&self.request.facts),
                    None,
                )
                .await
            }
            FlowKind::StaffTask | FlowKind::Record => {
                resolve_document_view(
                    connection, actor, kind, id, now, None, None, None, None, None, None, None,
                    None, None, None, None,
                )
                .await
            }
        }
    }

    /// Authority-finalized single-item resolve to the full
    /// retained `FlowView` JSON (the exact read the browser
    /// `GET flows/{kind}/{id}` route returns for generic kinds):
    /// the per-kind purchase guard runs inside the view read,
    /// then the one live `companyAuthority` read finalizes
    /// `canManage` exactly like the enriched batch-of-one.
    pub async fn resolve_flow_view(
        &self,
        connection: &mut PgConnection,
        actor: &FlowResolutionActor,
        kind: FlowKind,
        id: &str,
        now: TimestampMillis,
    ) -> Result<Value, PgTransactionError<BusinessError>> {
        let (mut fact, steps, view) = self
            .resolve_view_parts(connection, actor, kind, id, now)
            .await?;
        let authority = PgCompanyAuthority
            .company_authority(connection, actor, now)
            .await?;
        fact.can_manage = fact.can_manage && authority;
        Ok(flow_view_value(kind, id, &fact, &steps, &view))
    }

    /// Authority-finalized single-item resolve projected to the
    /// routing-attention subset (the retained scan's
    /// `resolveFlow(...).{state,blocker,canManage,current,
    /// recordVersion,version}` read).
    pub async fn resolve_attention_flow(
        &self,
        connection: &mut PgConnection,
        actor: &FlowResolutionActor,
        kind: FlowKind,
        id: &str,
        now: TimestampMillis,
    ) -> Result<
        crate::domain::routing_attention::RoutingAttentionFlow,
        PgTransactionError<BusinessError>,
    > {
        let (mut fact, _steps, view) = self
            .resolve_view_parts(connection, actor, kind, id, now)
            .await?;
        let authority = PgCompanyAuthority
            .company_authority(connection, actor, now)
            .await?;
        fact.can_manage = fact.can_manage && authority;
        Ok(crate::domain::routing_attention::RoutingAttentionFlow::from_enriched(&fact, &view))
    }
}

/// The enriched composition seam, parallel to [`PgFlowRouting`]:
/// holds the bound enriched resolver and resolves refs on the
/// caller's Holding connection under the exact enriched batch
/// contract, including the one `companyAuthority` read that
/// finalizes `can_manage`.
#[derive(Debug)]
pub struct PgEnrichedFlowRouting<R> {
    resolver: R,
}

impl<R: EnrichedFlowItemResolver> PgEnrichedFlowRouting<R> {
    pub fn new(resolver: R) -> Self {
        Self { resolver }
    }

    pub fn resolver(&self) -> &R {
        &self.resolver
    }

    pub async fn resolve_enriched_batch(
        &self,
        connection: &mut PgConnection,
        actor: &FlowResolutionActor,
        items: &[FlowResolutionRef],
        now: TimestampMillis,
    ) -> Result<
        Vec<Option<crate::domain::flow_work::EnrichedFlowFact>>,
        PgTransactionError<BusinessError>,
    > {
        let mut reads = PgEnrichedReads {
            resolver: &self.resolver,
            authority: &PgCompanyAuthority,
            actor,
            now,
        };
        resolve_enriched_batch_with(connection, &mut reads, items).await
    }

    /// Authority-finalized single-item resolve (batch-of-one): the
    /// exact batch finalization for per-item composition consumers —
    /// one `companyAuthority` read when the item resolves, `false`
    /// zeroes `can_manage`, decoration-blocked stays `false`,
    /// unknown/refused items resolve `None`. Direct
    /// `resolve_enriched_item` calls remain pre-authority.
    pub async fn resolve_enriched_one(
        &self,
        connection: &mut PgConnection,
        actor: &FlowResolutionActor,
        item: &FlowResolutionRef,
        now: TimestampMillis,
    ) -> Result<Option<crate::domain::flow_work::EnrichedFlowFact>, PgTransactionError<BusinessError>>
    {
        let mut reads = PgEnrichedReads {
            resolver: &self.resolver,
            authority: &PgCompanyAuthority,
            actor,
            now,
        };
        resolve_enriched_one_with(connection, &mut reads, item).await
    }
}

/// Binds the enriched batch reads (items + the one authority read)
/// to one caller connection for a single `resolve_enriched_batch`
/// call.
struct PgEnrichedReads<'r> {
    resolver: &'r dyn EnrichedFlowItemResolver,
    authority: &'r dyn CompanyAuthorityReader,
    actor: &'r FlowResolutionActor,
    now: TimestampMillis,
}

impl EnrichedFlowReads<PgConnection> for PgEnrichedReads<'_> {
    fn resolve_enriched<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
        kind: FlowKind,
        id: &'a str,
    ) -> PgWorkFuture<'a, crate::domain::flow_work::EnrichedFlowFact, BusinessError> {
        self.resolver
            .resolve_enriched_item(connection, self.actor, kind, id, self.now)
    }

    fn read_authority<'a>(
        &'a mut self,
        connection: &'a mut PgConnection,
    ) -> PgWorkFuture<'a, bool, BusinessError> {
        self.authority
            .company_authority(connection, self.actor, self.now)
    }
}

struct DocPorts<'a> {
    inventory_guard: Option<&'a dyn InventoryFlowPurchaseGuard>,
    workforce_guard: Option<&'a dyn WorkforceFlowPurchaseGuard>,
    journal_guard: Option<&'a dyn JournalFlowGuard>,
    order_guard: Option<&'a dyn CommerceFlowPurchaseGuard>,
    order_facts: Option<&'a dyn CommerceOrderFlowFactsPort>,
    invoice_guard: Option<&'a dyn InvoiceFlowGuard>,
    invoice_facts: Option<&'a dyn InvoiceFlowFactsPort>,
    expense_guard: Option<&'a dyn ExpenseFlowGuard>,
    expense_facts: Option<&'a dyn ExpenseFlowFactsPort>,
    request_facts: Option<&'a dyn RequestFlowFactsPort>,
    marked_authority: Option<&'a dyn MarkedCountAuthorityPort>,
}

struct DocFlags {
    steps: bool,
    history: bool,
}

async fn resolve_document_inner(
    connection: &mut PgConnection,
    actor: &FlowResolutionActor,
    kind: FlowKind,
    id: &str,
    now: TimestampMillis,
    ports: DocPorts<'_>,
    flags: DocFlags,
) -> TxResult<(
    ResolvedFlowFact,
    Vec<crate::domain::flow_resolution::OrderFlowStepFact>,
    crate::domain::flow_work::EnrichedFlowFact,
    crate::domain::flow_work::FlowViewFacts,
)> {
    let DocPorts {
        inventory_guard,
        workforce_guard,
        journal_guard,
        order_guard,
        order_facts,
        invoice_guard,
        invoice_facts,
        expense_guard,
        expense_facts,
        request_facts,
        marked_authority,
    } = ports;
    let DocFlags {
        steps: want_steps,
        history: want_history,
    } = flags;
    // Retained pre-guard order: purchase access (and its scoped
    // source read) runs before the flow record is read.
    let access: Option<PurchasedAccess> = match kind {
        FlowKind::StockCount => {
            let guard = inventory_guard.ok_or_else(flow_kind_unavailable)?;
            let authority = marked_authority.ok_or_else(flow_kind_unavailable)?;
            guard
                .count_access(connection, actor, id, authority, now)
                .await?
        }
        FlowKind::Transfer => {
            let guard = inventory_guard.ok_or_else(flow_kind_unavailable)?;
            guard.transfer_access(connection, actor, id, now).await?
        }
        FlowKind::Leave => {
            let guard = workforce_guard.ok_or_else(flow_kind_unavailable)?;
            guard.leave_access(connection, actor, id, now).await?
        }
        FlowKind::Journal => {
            let guard = journal_guard.ok_or_else(flow_kind_unavailable)?;
            guard.journal_guard(connection, actor, id, now).await?;
            None
        }
        FlowKind::Order => {
            let guard = order_guard.ok_or_else(flow_kind_unavailable)?;
            guard.order_access(connection, actor, id, now).await?
        }
        FlowKind::Invoice => {
            let guard = invoice_guard.ok_or_else(flow_kind_unavailable)?;
            guard.invoice_access(connection, actor, id, now).await?
        }
        FlowKind::Expense => {
            let guard = expense_guard.ok_or_else(flow_kind_unavailable)?;
            guard.expense_access(connection, actor, id, now).await?
        }
        _ => None,
    };
    let table = match kind {
        FlowKind::StaffTask => "staff_tasks",
        FlowKind::Request => "employee_requests",
        FlowKind::Payroll => "hr_payroll_runs",
        FlowKind::Record => "workspace_records",
        FlowKind::Leave => "leave_requests",
        FlowKind::Journal => "finance_journals",
        FlowKind::Order => "commerce_orders",
        FlowKind::Invoice => "finance_invoices",
        FlowKind::Expense => "finance_expenses",
        FlowKind::StockCount => "inventory_counts",
        FlowKind::Transfer => "inventory_transfers",
    };
    let document_sql = format!("SELECT * FROM {table} WHERE company_id=$1 AND id=$2");
    let Some(document) = sqlx::query(AssertSqlSafe(document_sql.as_str()))
        .bind(&actor.company_id)
        .bind(id)
        .fetch_optional(&mut *connection)
        .await?
    else {
        return Err(flow_not_found().into());
    };
    let row = row_fields(&document);
    let scope = scope_for(&row);
    let now_ms = now.get();
    // Retained `known` FlowPerson roster: the registered people plan
    // already selects legal_name/team_name; members (assignment
    // holders without an active engagement) join with their legal
    // name and the retained "Company" team, with the retained
    // actor-name arm for a member who is the actor themselves
    // (`actor.display_name`, exact TS `actor.name` shape).
    // (legal name, team display name, team id): the roster plan
    // also selects `department_id` (`FlowPerson.teamId`); the
    // members arm below carries no team id (`null` retained).
    let mut known_people: std::collections::BTreeMap<String, (String, String, Option<String>)> =
        std::collections::BTreeMap::new();
    for row in sqlx::query(SQL_WORKFLOW_FLOW_ROUTING_PEOPLE)
        .bind(&scope.company)
        .bind(now_ms)
        .bind(now_ms)
        .fetch_all(&mut *connection)
        .await?
    {
        let user_id = text_of(&row, "user_id");
        let team_name = text_of(&row, "team_name");
        let team_id = text_of(&row, "department_id");
        known_people.insert(
            user_id,
            (
                text_of(&row, "legal_name"),
                if team_name.is_empty() {
                    "Company".to_owned()
                } else {
                    team_name
                },
                if team_id.is_empty() {
                    None
                } else {
                    Some(team_id)
                },
            ),
        );
    }
    for row in sqlx::query(
        "SELECT DISTINCT a.user_id, p.legal_name FROM assignments a \
         LEFT JOIN (SELECT \"id\",\"user_id\",\"company_id\",\"legal_name\",\"preferred_name\",\"email\",\"phone\",\"country_code\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\",\"merged_into_id\",\"work_email\",\"work_phone\" FROM hr_people) p \
         ON p.company_id=a.company_id AND p.user_id=a.user_id AND p.merged_into_id IS NULL \
         WHERE a.company_id=$1 AND a.revoked_at IS NULL \
         AND iam_assignment_active(a.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
         AND iam_principal_active(a.user_id,a.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
         AND a.valid_from<=$2 AND a.valid_until>$3",
    )
    .bind(&scope.company)
    .bind(now_ms)
    .bind(now_ms)
    .fetch_all(&mut *connection)
    .await?
    {
        let user_id = text_of(&row, "user_id");
        let legal_name = text_of(&row, "legal_name");
        // Retained roster-miss naming (`readFlow` members arm): the
        // actor themselves take `actor.name` when carried; every
        // other member takes their legal name.
        let name = if user_id == actor.user_id {
            match &actor.display_name {
                Some(display_name) => display_name.clone(),
                None => {
                    if legal_name.is_empty() {
                        user_id.clone()
                    } else {
                        legal_name
                    }
                }
            }
        } else if legal_name.is_empty() {
            user_id.clone()
        } else {
            legal_name
        };
        known_people
            .entry(user_id)
            .or_insert((name, "Company".to_owned(), None));
    }
    let known: HashSet<String> = known_people.keys().cloned().collect();

    let mut inputs = DefinitionInputs::default();
    match kind {
        FlowKind::StaffTask | FlowKind::Leave | FlowKind::Expense => {
            let approval_kind = match kind {
                FlowKind::StaffTask => "task",
                FlowKind::Leave => "leave",
                _ => "expense",
            };
            let instance = sqlx::query(
                "SELECT * FROM approval_instances WHERE company_id=$1 AND record_type=$2 \
                 AND record_id=$3 ORDER BY insertion_order DESC LIMIT 1",
            )
            .bind(&scope.company)
            .bind(approval_kind)
            .bind(id)
            .fetch_optional(&mut *connection)
            .await?;
            let mut instance_state = String::new();
            if let Some(instance) = instance {
                instance_state = instance
                    .try_get::<Option<String>, _>("state")
                    .ok()
                    .flatten()
                    .unwrap_or_default();
                inputs.has_instance = true;
                inputs.instance_phase = instance
                    .try_get::<Option<String>, _>("phase")
                    .unwrap_or_default();
                inputs.instance_current_step = instance
                    .try_get::<Option<i64>, _>("current_step")
                    .ok()
                    .flatten();
                inputs.instance_blocked_reason = instance
                    .try_get::<Option<String>, _>("blocked_reason")
                    .ok()
                    .flatten();
                let instance_id = text_of(&instance, "id");
                let steps = sqlx::query(
                    "SELECT * FROM approval_steps WHERE instance_id=$1 ORDER BY ordinal",
                )
                .bind(&instance_id)
                .fetch_all(&mut *connection)
                .await?;
                for step in &steps {
                    let snapshot = text_of(step, "route_snapshot_json");
                    let (has_department_policy, personal_approver, snapshot_spending_policy) =
                        if snapshot.is_empty() {
                            (false, false, false)
                        } else {
                            let parsed: serde_json::Value = serde_json::from_str(&snapshot)
                                .map_err(|_| flow_document_invalid())?;
                            let object = parsed.as_object();
                            let department_policy = object.is_some_and(|object| {
                                object.contains_key("departmentPolicyVersion")
                            });
                            let appointed = object
                                .and_then(|object| object.get("appointedPersonId"))
                                .is_some_and(|value| match value {
                                    serde_json::Value::String(text) => !text.is_empty(),
                                    serde_json::Value::Bool(flag) => *flag,
                                    serde_json::Value::Number(number) => {
                                        number.as_f64().is_some_and(|number| number != 0.0)
                                    }
                                    serde_json::Value::Array(_) | serde_json::Value::Object(_) => {
                                        true
                                    }
                                    serde_json::Value::Null => false,
                                });
                            let spending_policy = object
                                .and_then(|object| object.get("spendingPolicy"))
                                .is_some_and(|value| match value {
                                    serde_json::Value::Bool(flag) => *flag,
                                    serde_json::Value::Number(number) => {
                                        number.as_f64().is_some_and(|number| number != 0.0)
                                    }
                                    serde_json::Value::String(text) => !text.is_empty(),
                                    serde_json::Value::Null => false,
                                    _ => true,
                                });
                            (
                                department_policy,
                                department_policy || appointed,
                                spending_policy,
                            )
                        };
                    inputs.approval_steps.push(ApprovalStepFact {
                        stage: step.try_get::<Option<String>, _>("stage").ok().flatten(),
                        ordinal: step
                            .try_get::<Option<i64>, _>("ordinal")
                            .ok()
                            .flatten()
                            .unwrap_or(0),
                        approver_user_id: text_of(step, "approver_user_id"),
                        state: text_of(step, "state"),
                        authority: step
                            .try_get::<Option<String>, _>("authority")
                            .ok()
                            .flatten(),
                        has_approver_pool: !text_of(step, "approver_pool_json").is_empty(),
                        snapshot_spending_policy,
                        has_department_policy,
                        personal_approver,
                    });
                }
            }
            if matches!(kind, FlowKind::Leave | FlowKind::Expense)
                && inputs.has_instance
                && instance_state == "pending"
                && inputs.approval_steps.is_empty()
            {
                return Err(flow_document_invalid().into());
            }
            if kind == FlowKind::StaffTask {
                inputs.delegation_user_id = sqlx::query_scalar::<_, String>(
                    "SELECT delegate_user_id FROM staff_task_delegations WHERE company_id=$1 \
                 AND task_id=$2 AND status='active' \
                 AND starts_at<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint \
                 AND expires_at>floor(extract(epoch FROM clock_timestamp())*1000)::bigint \
                 ORDER BY created_at DESC,id DESC LIMIT 1",
                )
                .bind(&scope.company)
                .bind(id)
                .fetch_optional(&mut *connection)
                .await?;
            }
            if kind == FlowKind::Leave && inputs.approval_steps.is_empty() {
                let owner = first_truthy_field(
                    &row,
                    &[
                        "requester_user_id",
                        "claimant_user_id",
                        "creator_user_id",
                        "created_by",
                    ],
                );
                inputs.leave_route_steps =
                    people_request_route(connection, &scope.company, owner, now.get()).await?;
            }
            if kind == FlowKind::Expense {
                let port = expense_facts.ok_or_else(flow_kind_unavailable)?;
                if inputs.approval_steps.is_empty() {
                    let owner = first_truthy_field(
                        &row,
                        &[
                            "requester_user_id",
                            "claimant_user_id",
                            "creator_user_id",
                            "created_by",
                        ],
                    )
                    .to_owned();
                    let excluded_entry =
                        first_truthy_field(&row, &["prepared_by", "created_by"]).to_owned();
                    let excluded = [excluded_entry.as_str()];
                    inputs.expense_route = Some(
                        port.expense_route(
                            connection,
                            actor,
                            &ExpenseRouteInput {
                                company: &scope.company,
                                owner_user_id: &owner,
                                excluded: &excluded,
                                payment: field(&row, "request_kind") == "payment",
                                now,
                            },
                        )
                        .await?,
                    );
                }
                if inputs.has_instance {
                    for step in &inputs.approval_steps.clone() {
                        if step.has_approver_pool {
                            let candidates = port
                                .expense_pool_candidates(connection, actor, id, step.ordinal, now)
                                .await?;
                            inputs
                                .expense_pool_candidates
                                .insert(step.ordinal, candidates);
                        }
                    }
                }
                if inputs
                    .approval_steps
                    .iter()
                    .any(|step| step.snapshot_spending_policy)
                {
                    inputs.expense_spending_finance = port
                        .expense_spending_users(
                            connection,
                            actor,
                            scope.branch.as_deref(),
                            scope.department.as_deref(),
                            "finance_approver",
                            now,
                        )
                        .await?;
                    inputs.expense_spending_treasury = port
                        .expense_spending_users(
                            connection,
                            actor,
                            scope.branch.as_deref(),
                            scope.department.as_deref(),
                            "treasury",
                            now,
                        )
                        .await?;
                }
                let journal_id = field(&row, "journal_id");
                if !journal_id.is_empty() {
                    inputs.expense_journal_posted_by = sqlx::query_scalar::<_, Option<String>>(
                        "SELECT posted_by FROM finance_journals WHERE id=$1 AND company_id=$2",
                    )
                    .bind(journal_id)
                    .bind(&scope.company)
                    .fetch_optional(&mut *connection)
                    .await?
                    .flatten();
                }
            }
        }
        FlowKind::Payroll => {
            let batch = sqlx::query(
                "SELECT id,status,created_by FROM hr_payment_batches WHERE company_id=$1 \
                 AND source_type='payroll' AND source_id=$2 AND status<>'cancelled' \
                 ORDER BY created_at DESC,id DESC LIMIT 1",
            )
            .bind(&scope.company)
            .bind(id)
            .fetch_optional(&mut *connection)
            .await?;
            if let Some(batch) = batch {
                inputs.payment_batch_status =
                    batch.try_get::<Option<String>, _>("status").ok().flatten();
                inputs.payment_batch_created_by = batch
                    .try_get::<Option<String>, _>("created_by")
                    .ok()
                    .flatten();
            }
            let submitted_by = field(&row, "submitted_by");
            if !submitted_by.is_empty() {
                inputs.submitted_identity_ids = identity_ids(
                    connection,
                    &scope.company,
                    std::slice::from_ref(&submitted_by.to_owned()),
                )
                .await?;
            }
        }
        FlowKind::Request => {
            if field(&row, "kind") != "service" {
                let port = request_facts.ok_or_else(flow_kind_unavailable)?;
                let approval = parse_request_approval(field(&row, "approval_json"))?;
                let owner = first_truthy_field(
                    &row,
                    &[
                        "requester_user_id",
                        "claimant_user_id",
                        "creator_user_id",
                        "created_by",
                    ],
                )
                .to_owned();
                let excluded_entry = field(&row, "created_by").to_owned();
                let excluded = [excluded_entry.as_str()];
                if approval.route_steps.is_none() && field(&row, "kind") == "purchase" {
                    inputs.request_fresh_route = Some(
                        port.request_purchase_route(
                            connection,
                            actor,
                            &scope.company,
                            &owner,
                            &excluded,
                            now,
                        )
                        .await?,
                    );
                }
                let use_purchase = approval.strict || inputs.request_fresh_route.is_some();
                if use_purchase {
                    let route_steps: Vec<RequestRouteStepFact> = match &approval.route_steps {
                        Some(saved) => saved.clone(),
                        None => inputs
                            .request_fresh_route
                            .as_ref()
                            .map(|fresh| {
                                fresh
                                    .steps
                                    .iter()
                                    .map(|step| RequestRouteStepFact {
                                        stage: step.stage.clone(),
                                        user_id: Some(step.user_id.clone()),
                                        candidate_user_ids: step.candidate_user_ids.clone(),
                                        required_role: step.required_role.clone(),
                                        snapshot_department_policy: step.snapshot_department_policy,
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                    };
                    let mut pools = std::collections::BTreeMap::new();
                    for (index, step) in route_steps.iter().enumerate() {
                        if approval
                            .decisions
                            .iter()
                            .any(|decision| decision.stage == step.stage)
                        {
                            continue;
                        }
                        let prior: Vec<&str> = approval
                            .decisions
                            .iter()
                            .filter(|decision| {
                                route_steps
                                    .iter()
                                    .position(|candidate| candidate.stage == decision.stage)
                                    .is_some_and(|position| position < index)
                            })
                            .map(|decision| decision.user_id.as_str())
                            .collect();
                        let candidates = port
                            .request_spending_step_candidates(
                                connection,
                                actor,
                                &RequestSpendingStepInput {
                                    branch_id: scope.branch.as_deref(),
                                    department_id: scope.department.as_deref(),
                                    owner: &owner,
                                    preparers: &excluded,
                                    step,
                                    decisions: &prior,
                                    now,
                                },
                            )
                            .await?;
                        pools.insert(index, candidates);
                    }
                    inputs.request_step_pools = pools;
                } else {
                    inputs.request_department_route = Some(
                        port.request_department_route(
                            connection,
                            actor,
                            &scope.company,
                            &owner,
                            &excluded,
                            now,
                        )
                        .await?,
                    );
                }
                inputs.request_approval = Some(approval);
            }
            let (handlers, leads, team_name) = request_handlers(connection, &scope, &row).await?;
            inputs.handler_ids = handlers;
            inputs.lead_ids = leads;
            inputs.request_team_name = team_name;
        }
        FlowKind::Order => {
            let port = order_facts.ok_or_else(flow_kind_unavailable)?;
            let Some(facts) = port.order_facts(connection, actor, id, now).await? else {
                return Err(flow_not_found().into());
            };
            inputs.order_has_service_lines = facts.has_service_lines;
            inputs.order_pending = facts.fulfillment_pending;
            inputs.order_ready = facts.fulfillment_ready;
            inputs.order_stock_gl = facts.fulfillment_stock_gl;
        }
        FlowKind::Journal => {
            let source_type = field(&row, "source_type");
            if source_type == "goods_receipt" || source_type == "delivery" {
                let source_id = field(&row, "source_id");
                let order_id: Option<String> = if source_id.is_empty() {
                    None
                } else {
                    sqlx::query_scalar::<_, String>(
                        "SELECT order_id FROM commerce_fulfillments WHERE id=$1",
                    )
                    .bind(source_id)
                    .fetch_optional(&mut *connection)
                    .await?
                };
                if let Some(order_id) = order_id {
                    inputs.journal_source_primary = order_stock_gl_primary(
                        connection,
                        &scope.company,
                        &order_id,
                        now.get(),
                        &known,
                    )
                    .await?;
                }
            }
        }
        FlowKind::Invoice => {
            let port = invoice_facts.ok_or_else(flow_kind_unavailable)?;
            if field(&row, "source_type") == "commerce_fulfillment" {
                let source_id = field(&row, "source_id");
                let request = port
                    .invoice_request(
                        connection,
                        actor,
                        if source_id.is_empty() {
                            None
                        } else {
                            Some(source_id)
                        },
                        now,
                    )
                    .await?;
                if let Some(request) = request {
                    inputs.invoice_requester_user_id = Some(request.requester_user_id.clone());
                    inputs.invoice_request_created_by = Some(request.created_by.clone());
                    let (strict, decisions) =
                        parse_invoice_approval(request.approval_json.as_deref())?;
                    inputs.invoice_strict = strict;
                    inputs.invoice_decision_user_ids = decisions;
                }
            }
            let journal_id = field(&row, "journal_id");
            if !journal_id.is_empty() {
                inputs.invoice_journal_posted_by = port
                    .invoice_journal_posted_by(connection, actor, journal_id, now)
                    .await?;
            }
            if inputs.invoice_strict {
                inputs.invoice_spending_accountants = port
                    .invoice_spending_users(
                        connection,
                        actor,
                        scope.branch.as_deref(),
                        scope.department.as_deref(),
                        "finance_approver",
                        now,
                    )
                    .await?;
            }
            if field(&row, "kind") == "payable" {
                inputs.invoice_spending_treasurers = port
                    .invoice_spending_users(
                        connection,
                        actor,
                        scope.branch.as_deref(),
                        scope.department.as_deref(),
                        "treasury",
                        now,
                    )
                    .await?;
            }
            inputs.invoice_outstanding_minor =
                Some(field(&row, "outstanding_minor").trim().parse().unwrap_or(0));
        }
        _ => {}
    }

    // Retained target-scope override for the Inventory kinds: stock
    // counts pool company-wide, transfers pool at the target branch.
    let (roles_needed, role_scope): (&[&str], Scope) = match kind {
        FlowKind::Payroll => (
            &[
                "payroll_preparer",
                "hr_admin",
                "payroll_approver",
                "people_manager",
                "finance_approver",
                "holding_owner",
                "treasury",
            ],
            scope.clone(),
        ),
        FlowKind::Record => (&["people_manager", "holding_owner"], scope.clone()),
        FlowKind::Journal => (&["finance_approver", "holding_owner"], scope.clone()),
        FlowKind::Expense => (&["finance_approver", "treasury"], scope.clone()),
        FlowKind::Invoice => (
            &["finance_approver", "holding_owner", "treasury"],
            scope.clone(),
        ),
        FlowKind::Order => (
            &[
                "purchasing_manager",
                "sales_manager",
                "sales_operator",
                "warehouse_manager",
                "operations_manager",
                "finance_approver",
                "finance_preparer",
                "holding_owner",
            ],
            scope.clone(),
        ),
        FlowKind::StockCount => (
            &["finance_approver", "holding_owner"],
            Scope {
                company: scope.company.clone(),
                branch: None,
                department: None,
            },
        ),
        FlowKind::Transfer => {
            let target = field(&row, "target_branch_id");
            (
                &[
                    "warehouse_manager",
                    "operations_manager",
                    "finance_approver",
                    "holding_owner",
                ],
                Scope {
                    company: scope.company.clone(),
                    branch: if target.is_empty() {
                        None
                    } else {
                        Some(target.to_owned())
                    },
                    department: None,
                },
            )
        }
        _ => (&[], scope.clone()),
    };
    for role in roles_needed {
        let users = role_users(connection, &role_scope, role, now.get()).await?;
        inputs.role_pools.insert((*role).to_owned(), users);
    }

    let resolved = definitions(kind, &row, &inputs)?;

    // Saved route primaries and defaults revision, mirroring readFlow's
    // non-shared path (one transaction client, no policy snapshot).
    let route = sqlx::query(
        "SELECT steps_json,defaults_revision,version FROM flow_routes \
         WHERE company_id=$1 AND kind=$2 AND record_id=$3",
    )
    .bind(&scope.company)
    .bind(kind.as_str())
    .bind(id)
    .fetch_optional(&mut *connection)
    .await?;
    let (saved_json, defaults_revision, route_version) = match &route {
        Some(route) => (
            text_of(route, "steps_json"),
            route
                .try_get::<Option<i64>, _>("defaults_revision")
                .ok()
                .flatten()
                .unwrap_or(0),
            route
                .try_get::<Option<i64>, _>("version")
                .ok()
                .flatten()
                .unwrap_or(0),
        ),
        None => {
            let revision: i64 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(revision),0) FROM flow_defaults WHERE company_id=$1",
            )
            .bind(&scope.company)
            .fetch_one(&mut *connection)
            .await?;
            (String::new(), revision, 0)
        }
    };
    let saved_primaries = saved_primaries(&saved_json)?;
    let defaults = sqlx::query(
        "SELECT revision,step_key,primary_user_id FROM flow_defaults WHERE company_id=$1 \
         AND kind=$2 AND (branch_id IS NULL OR branch_id=$3) \
         AND (department_id IS NULL OR department_id=$4) AND revision<=$5 \
         ORDER BY CASE WHEN department_id IS NOT NULL THEN 3 WHEN branch_id IS NOT NULL THEN 2 ELSE 1 END DESC,revision DESC",
    )
    .bind(&scope.company)
    .bind(kind.as_str())
    .bind(&scope.branch)
    .bind(&scope.department)
    .bind(defaults_revision)
    .fetch_all(&mut *connection)
    .await?;
    let configured: Vec<(String, String)> = defaults
        .iter()
        .map(|row| (text_of(row, "step_key"), text_of(row, "primary_user_id")))
        .collect();

    let mut identity_lookup: Vec<String> = Vec::new();
    for step in &resolved.steps {
        for candidate in step.ids.iter().chain(step.preferred.iter()) {
            if !identity_lookup.contains(candidate) {
                identity_lookup.push(candidate.clone());
            }
        }
    }
    for primary in saved_primaries
        .values()
        .flatten()
        .chain(configured.iter().map(|(_, id)| id))
    {
        if !identity_lookup.contains(primary) {
            identity_lookup.push(primary.clone());
        }
    }
    let identities = principals(connection, &scope.company, &identity_lookup).await?;

    let mut has_current = false;
    let mut current_blocker: Option<String> = None;
    // Enriched-fact capture for the current step (parallel producer;
    // the routing facts below are unchanged).
    let mut current_key: Option<String> = None;
    let mut current_action: Option<String> = None;
    let mut current_role: Option<String> = None;
    let mut current_allowed_roles: Vec<String> = Vec::new();
    let mut current_step_team_name: Option<String> = None;
    let mut current_primary: Option<crate::domain::flow_work::EnrichedPrimary> = None;
    let mut current_primary_team_name: Option<String> = None;
    let mut step_facts: Vec<crate::domain::flow_resolution::OrderFlowStepFact> = Vec::new();
    // Every step's primary is derived (the enriched v2 fact carries
    // all of them); the routing facts only consume the current step,
    // so their derivation is unchanged.
    let mut step_primary_user_ids: Vec<String> = Vec::new();
    for step in &resolved.steps {
        let is_current = !resolved.terminal && step.key == resolved.current;
        let mut candidates: Vec<String> = Vec::new();
        for candidate in &step.ids {
            let principal = identities.get(candidate).unwrap_or(candidate);
            if known.contains(principal.as_str())
                && !candidates.iter().any(|seen| seen == principal)
            {
                candidates.push(principal.clone());
            }
        }
        // Retained `readFlow` authoritative set (flow-routing.ts:546):
        // leave/staff_task/journal kinds, personal-approver steps,
        // and the request in_progress step take their definition
        // preferred primary over any saved route primary.
        let authoritative = if kind == FlowKind::Leave
            || kind == FlowKind::StaffTask
            || kind == FlowKind::Journal
            || step.role == "personal_approver"
            || (kind == FlowKind::Request && step.key == "in_progress")
        {
            step.preferred.clone()
        } else {
            None
        };
        let selected = authoritative
            .or_else(|| saved_primaries.get(&step.key).cloned().flatten())
            .or_else(|| step.preferred.clone())
            .or_else(|| {
                configured
                    .iter()
                    .find(|(step_key, _)| step_key == &step.key)
                    .map(|(_, primary)| primary.clone())
            })
            .or_else(|| {
                if candidates.len() == 1 {
                    Some(candidates[0].clone())
                } else {
                    None
                }
            });
        let selected_principal = match selected.as_deref() {
            Some(selected) if !selected.is_empty() => Some(
                identities
                    .get(selected)
                    .map(String::as_str)
                    .unwrap_or(selected),
            ),
            _ => None,
        };
        let has_primary = selected_principal
            .is_some_and(|principal| candidates.iter().any(|candidate| candidate == principal));
        let blocker = step_blocker(
            step.blocker.as_deref(),
            has_primary,
            selected.as_deref(),
            candidates.len(),
        );
        if has_primary && let Some(principal) = selected_principal {
            step_primary_user_ids.push(principal.to_owned());
        }
        if want_steps {
            // Retained `FlowStep.primary` rule: the selected user is
            // the primary only when they are among the step's
            // candidates; a saved/configured selection outside the
            // candidate pool resolves to null, which is also what
            // drives the step blocker above.
            let primary_team_name = if has_primary {
                selected_principal.and_then(|principal| {
                    known_people.get(principal).map(|(_, team, _)| team.clone())
                })
            } else {
                None
            };
            step_facts.push(crate::domain::flow_resolution::OrderFlowStepFact {
                key: step.key.clone(),
                primary_user_id: if has_primary {
                    selected_principal.map(str::to_owned)
                } else {
                    None
                },
                primary_name: None,
                blocker: blocker.clone(),
                action: step.action.clone(),
                role: step.role.clone(),
                allowed_roles: step.allowed_roles.clone(),
                team_name: crate::domain::flow_resolution::resolve_team_name(
                    step.team_name.as_deref(),
                    primary_team_name.as_deref(),
                    &step.role,
                ),
                candidates: candidates
                    .iter()
                    .filter_map(|principal| {
                        known_people.get(principal).map(|(name, team, team_id)| {
                            crate::domain::flow_resolution::FlowCandidateFact {
                                user_id: principal.clone(),
                                name: name.clone(),
                                team_id: team_id.clone(),
                                team_name: team.clone(),
                            }
                        })
                    })
                    .collect(),
                // Filled by the status post-pass after the history
                // read (`current`/`recorded`/`upcoming`).
                status: "upcoming".to_owned(),
            });
        }
        if is_current {
            has_current = true;
            current_blocker = blocker;
            current_key = Some(step.key.clone());
            current_action = Some(step.action.clone());
            current_role = Some(step.role.clone());
            current_allowed_roles = step.allowed_roles.clone();
            current_step_team_name = step.team_name.clone();
            if has_primary && let Some(principal) = selected_principal {
                let (name, team, _) = known_people
                    .get(principal)
                    .cloned()
                    .unwrap_or_else(|| (principal.to_owned(), "Company".to_owned(), None));
                current_primary = Some(crate::domain::flow_work::EnrichedPrimary {
                    user_id: principal.to_owned(),
                    name,
                });
                current_primary_team_name = Some(team);
            }
        }
    }
    // Retained per-record history read (registered plan
    // `wf_native_flow_events_record_history`, one extra column —
    // `actor_user_id` rides along for v2 callers). Enriched and
    // step (view) calls read it; routing calls keep the skipped
    // read. The full retained row rides along for the FlowView
    // history projection; the name/id vectors keep their exact
    // enriched-consumer shape.
    let (mut history_actor_names, mut history_actor_user_ids) = (Vec::new(), Vec::new());
    let mut history_facts: Vec<crate::domain::flow_work::FlowHistoryFact> = Vec::new();
    if want_history || want_steps {
        for row in sqlx::query(
            "SELECT action,actor_name,actor_user_id,created_at,reason,step_key FROM flow_events \
             WHERE company_id=$1 AND kind=$2 AND record_id=$3 ORDER BY created_at,id",
        )
        .bind(&scope.company)
        .bind(kind.as_str())
        .bind(id)
        .fetch_all(&mut *connection)
        .await?
        {
            history_actor_names.push(text_of(&row, "actor_name"));
            history_actor_user_ids.push(text_of(&row, "actor_user_id"));
            history_facts.push(crate::domain::flow_work::FlowHistoryFact {
                action: text_of(&row, "action"),
                actor_name: text_of(&row, "actor_name"),
                at: row.try_get::<Option<i64>, _>("created_at").ok().flatten(),
                reason: row.try_get::<Option<String>, _>("reason").ok().flatten(),
                step: row.try_get::<Option<String>, _>("step_key").ok().flatten(),
            });
        }
    }
    if want_steps {
        // Retained step status derivation: `current` for the
        // current step of a non-terminal flow; else `recorded`
        // when history shows the step acted on (action other
        // than assign/configure) or a saved approval step for it
        // is approved; else `upcoming`.
        for step in &mut step_facts {
            step.status = if !resolved.terminal && step.key == resolved.current {
                "current".to_owned()
            } else if history_facts.iter().any(|entry| {
                entry.step.as_deref() == Some(step.key.as_str())
                    && entry.action != "assign"
                    && entry.action != "configure"
            }) || inputs.approval_steps.iter().any(|saved| {
                (saved.stage.as_deref() == Some(step.key.as_str())
                    || format!("approval_{}", saved.ordinal) == step.key)
                    && saved.state == "approved"
            }) {
                "recorded".to_owned()
            } else {
                "upcoming".to_owned()
            };
        }
    }
    if want_steps {
        // Display names for selected primaries (retained FlowView
        // step primary name): one company-scoped legal-name lookup.
        let primary_ids: Vec<String> = step_facts
            .iter()
            .filter_map(|step| step.primary_user_id.clone())
            .collect();
        if !primary_ids.is_empty() {
            let names: Vec<(String, String)> = sqlx::query_as(
                "SELECT user_id,legal_name FROM hr_people \
                 WHERE company_id=$1 AND user_id=ANY($2) AND merged_into_id IS NULL",
            )
            .bind(&scope.company)
            .bind(&primary_ids)
            .fetch_all(&mut *connection)
            .await?;
            let by_id: std::collections::HashMap<&str, &str> = names
                .iter()
                .map(|(user, name)| (user.as_str(), name.as_str()))
                .collect();
            for step in &mut step_facts {
                if let Some(primary) = step.primary_user_id.as_deref() {
                    step.primary_name = by_id.get(primary).map(|name| name.to_string());
                }
            }
        }
    }

    let view_state = if kind == FlowKind::Expense {
        // Retained expense decoration reads `view.state`, which for
        // expense is the row status, never the workflow stage.
        field(&row, "status")
    } else {
        ["workflow_stage", "state", "status"]
            .iter()
            .map(|name| field(&row, name))
            .find(|value| !value.is_empty())
            .unwrap_or("")
    };
    // Retained `flow.state` (`readFlow`): expense reads the row
    // status verbatim; every other kind takes the first truthy of
    // row state/status. Distinct from `view_state` above, which
    // additionally prefers workflow_stage for the decoration
    // purpose derivation.
    let flow_state = if kind == FlowKind::Expense {
        field(&row, "status").to_owned()
    } else {
        let state = field(&row, "state");
        if state.is_empty() {
            field(&row, "status").to_owned()
        } else {
            state.to_owned()
        }
    };
    let manage_blocked = if kind == FlowKind::Payroll {
        // Retained decoration order: the purchased-access read runs
        // after derivation, so a missing record 404s first and a
        // history refusal throws over the resolved fact.
        let guard = workforce_guard.ok_or_else(flow_kind_unavailable)?;
        let payroll_access = guard.payroll_access(connection, actor, id, now).await?;
        if payroll_history_denied(payroll_access.as_ref()) {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PACKAGE_REQUIRED",
                "A Payroll purchase or retained history is required.",
            )
            .into());
        }
        payroll_manage_blocked(payroll_access.as_ref())
    } else if kind == FlowKind::Invoice {
        false
    } else if kind == FlowKind::Order {
        commerce_decoration_manage_blocked(access.as_ref(), field(&row, "kind"), view_state)
    } else {
        decoration_manage_blocked(access.as_ref(), view_state)
    };
    let view_blocker = flow_blocker(
        resolved.terminal,
        field(&row, "blocked_reason"),
        current_blocker.as_deref(),
        has_current,
    );
    // Route blocked reason, distinct from the view blocker:
    // persisted instance reason first (retained approvalView
    // precedence), then a fresh route consumed by this read
    // (expense / non-service request with no saved route).
    let route_blocked_reason = inputs
        .instance_blocked_reason
        .clone()
        .or_else(|| match kind {
            FlowKind::Expense => inputs
                .expense_route
                .as_ref()
                .and_then(|route| route.blocked_reason.clone()),
            FlowKind::Request => inputs
                .request_fresh_route
                .as_ref()
                .and_then(|route| route.blocked_reason.clone()),
            _ => None,
        });
    let enriched = {
        let primary_id = current_primary.as_ref().map(|p| p.user_id.as_str());
        crate::domain::flow_work::EnrichedFlowFact {
            can_act: has_current
                && crate::domain::flow_resolution::flow_can_act(
                    actor,
                    primary_id,
                    current_role.as_deref().unwrap_or(""),
                    &current_allowed_roles,
                    view_blocker.as_deref(),
                    manage_blocked,
                ),
            has_current,
            current_action: if has_current { current_action } else { None },
            current_team_name: if has_current {
                Some(crate::domain::flow_resolution::resolve_team_name(
                    current_step_team_name.as_deref(),
                    current_primary_team_name.as_deref(),
                    current_role.as_deref().unwrap_or(""),
                ))
            } else {
                None
            },
            current_primary: if has_current { current_primary } else { None },
            blocker: view_blocker.clone(),
            step_primary_user_ids,
            history_actor_names: std::mem::take(&mut history_actor_names),
            history_actor_user_ids: std::mem::take(&mut history_actor_user_ids),
            // Pre-authority value; the enriched batch ANDs the live
            // `companyAuthority` fact (see `EnrichedFlowFact`).
            can_manage: !manage_blocked,
            current_key,
            state: Some(flow_state),
            route_blocked_reason,
        }
    };
    Ok((
        ResolvedFlowFact {
            has_current,
            blocker: view_blocker,
            manage_blocked,
        },
        step_facts,
        enriched,
        crate::domain::flow_work::FlowViewFacts {
            record_version: field(&row, "version").parse().unwrap_or(0),
            route_version,
            defaults_revision,
            history: history_facts,
        },
    ))
}

/// Behaviour-identical wrapper: the shared document resolution
/// without per-step facts (existing routing consumers unchanged).
#[allow(clippy::too_many_arguments)]
async fn resolve_document(
    connection: &mut PgConnection,
    actor: &FlowResolutionActor,
    kind: FlowKind,
    id: &str,
    now: TimestampMillis,
    inventory_guard: Option<&dyn InventoryFlowPurchaseGuard>,
    workforce_guard: Option<&dyn WorkforceFlowPurchaseGuard>,
    journal_guard: Option<&dyn JournalFlowGuard>,
    order_guard: Option<&dyn CommerceFlowPurchaseGuard>,
    order_facts: Option<&dyn CommerceOrderFlowFactsPort>,
    invoice_guard: Option<&dyn InvoiceFlowGuard>,
    invoice_facts: Option<&dyn InvoiceFlowFactsPort>,
    expense_guard: Option<&dyn ExpenseFlowGuard>,
    expense_facts: Option<&dyn ExpenseFlowFactsPort>,
    request_facts: Option<&dyn RequestFlowFactsPort>,
    marked_authority: Option<&dyn MarkedCountAuthorityPort>,
) -> TxResult<ResolvedFlowFact> {
    Ok(resolve_document_inner(
        connection,
        actor,
        kind,
        id,
        now,
        DocPorts {
            inventory_guard,
            workforce_guard,
            journal_guard,
            order_guard,
            order_facts,
            invoice_guard,
            invoice_facts,
            expense_guard,
            expense_facts,
            request_facts,
            marked_authority,
        },
        DocFlags {
            steps: false,
            history: false,
        },
    )
    .await?
    .0)
}

/// Enriched twin of [`resolve_document`]: the same shared read,
/// returning the parallel enriched fact (existing routing consumers
/// unchanged).
#[allow(clippy::too_many_arguments)]
async fn resolve_document_enriched(
    connection: &mut PgConnection,
    actor: &FlowResolutionActor,
    kind: FlowKind,
    id: &str,
    now: TimestampMillis,
    inventory_guard: Option<&dyn InventoryFlowPurchaseGuard>,
    workforce_guard: Option<&dyn WorkforceFlowPurchaseGuard>,
    journal_guard: Option<&dyn JournalFlowGuard>,
    order_guard: Option<&dyn CommerceFlowPurchaseGuard>,
    order_facts: Option<&dyn CommerceOrderFlowFactsPort>,
    invoice_guard: Option<&dyn InvoiceFlowGuard>,
    invoice_facts: Option<&dyn InvoiceFlowFactsPort>,
    expense_guard: Option<&dyn ExpenseFlowGuard>,
    expense_facts: Option<&dyn ExpenseFlowFactsPort>,
    request_facts: Option<&dyn RequestFlowFactsPort>,
    marked_authority: Option<&dyn MarkedCountAuthorityPort>,
) -> TxResult<crate::domain::flow_work::EnrichedFlowFact> {
    Ok(resolve_document_inner(
        connection,
        actor,
        kind,
        id,
        now,
        DocPorts {
            inventory_guard,
            workforce_guard,
            journal_guard,
            order_guard,
            order_facts,
            invoice_guard,
            invoice_facts,
            expense_guard,
            expense_facts,
            request_facts,
            marked_authority,
        },
        DocFlags {
            steps: false,
            history: true,
        },
    )
    .await?
    .2)
}

/// View twin of [`resolve_document_enriched`]: the same shared
/// read with steps and history, returning the enriched fact,
/// every defined step and the FlowView scalar facts — the full
/// retained `FlowView` inputs (existing consumers unchanged).
#[allow(clippy::too_many_arguments)]
async fn resolve_document_view(
    connection: &mut PgConnection,
    actor: &FlowResolutionActor,
    kind: FlowKind,
    id: &str,
    now: TimestampMillis,
    inventory_guard: Option<&dyn InventoryFlowPurchaseGuard>,
    workforce_guard: Option<&dyn WorkforceFlowPurchaseGuard>,
    journal_guard: Option<&dyn JournalFlowGuard>,
    order_guard: Option<&dyn CommerceFlowPurchaseGuard>,
    order_facts: Option<&dyn CommerceOrderFlowFactsPort>,
    invoice_guard: Option<&dyn InvoiceFlowGuard>,
    invoice_facts: Option<&dyn InvoiceFlowFactsPort>,
    expense_guard: Option<&dyn ExpenseFlowGuard>,
    expense_facts: Option<&dyn ExpenseFlowFactsPort>,
    request_facts: Option<&dyn RequestFlowFactsPort>,
    marked_authority: Option<&dyn MarkedCountAuthorityPort>,
) -> TxResult<(
    crate::domain::flow_work::EnrichedFlowFact,
    Vec<crate::domain::flow_resolution::OrderFlowStepFact>,
    crate::domain::flow_work::FlowViewFacts,
)> {
    let (_, steps, enriched, view) = resolve_document_inner(
        connection,
        actor,
        kind,
        id,
        now,
        DocPorts {
            inventory_guard,
            workforce_guard,
            journal_guard,
            order_guard,
            order_facts,
            invoice_guard,
            invoice_facts,
            expense_guard,
            expense_facts,
            request_facts,
            marked_authority,
        },
        DocFlags {
            steps: true,
            history: true,
        },
    )
    .await?;
    Ok((enriched, steps, view))
}

/// Bounded linked-order resolution for a journal's stock-GL primary:
/// TS `definitions("journal")` recurses into the full order
/// `resolveFlow` and reads the `stock_gl` step's primary. That
/// primary depends only on the order's `stock_gl` step selection
/// (independent finance/holder pool at the order scope, saved route
/// primary, configured default, single-candidate fallback), which is
/// derived here directly — depth one by construction, so journal →
/// order can never cycle back. A missing order propagates
/// `FLOW_NOT_FOUND` exactly like the retained recursive read.
async fn order_stock_gl_primary(
    connection: &mut PgConnection,
    company: &str,
    order_id: &str,
    now_ms: i64,
    known: &HashSet<String>,
) -> TxResult<Option<String>> {
    let Some(order) = sqlx::query("SELECT * FROM commerce_orders WHERE company_id=$1 AND id=$2")
        .bind(company)
        .bind(order_id)
        .fetch_optional(&mut *connection)
        .await?
    else {
        return Err(flow_not_found().into());
    };
    let order_fields = row_fields(&order);
    let order_scope = scope_for(&order_fields);
    let owner = first_truthy_field(
        &order_fields,
        &[
            "requester_user_id",
            "claimant_user_id",
            "creator_user_id",
            "created_by",
        ],
    )
    .to_owned();
    let excluded: HashSet<&str> = [
        owner.as_str(),
        field(&order_fields, "created_by"),
        field(&order_fields, "prepared_by"),
    ]
    .into_iter()
    .collect();
    let mut ids: Vec<String> = Vec::new();
    for role in ["finance_approver", "holding_owner"] {
        for user in role_users(connection, &order_scope, role, now_ms).await? {
            if !ids.contains(&user) && !excluded.contains(user.as_str()) {
                ids.push(user);
            }
        }
    }
    let route = sqlx::query(
        "SELECT steps_json,defaults_revision FROM flow_routes \
         WHERE company_id=$1 AND kind='order' AND record_id=$2",
    )
    .bind(company)
    .bind(order_id)
    .fetch_optional(&mut *connection)
    .await?;
    let (saved_json, defaults_revision) = match &route {
        Some(route) => (
            text_of(route, "steps_json"),
            route
                .try_get::<Option<i64>, _>("defaults_revision")
                .ok()
                .flatten()
                .unwrap_or(0),
        ),
        None => {
            let revision: i64 = sqlx::query_scalar(
                "SELECT COALESCE(MAX(revision),0) FROM flow_defaults WHERE company_id=$1",
            )
            .bind(company)
            .fetch_one(&mut *connection)
            .await?;
            (String::new(), revision)
        }
    };
    let saved = saved_primaries(&saved_json)?.remove("stock_gl").flatten();
    let configured: Option<String> = sqlx::query_scalar::<_, String>(
        "SELECT primary_user_id FROM flow_defaults WHERE company_id=$1 AND kind='order' \
         AND step_key='stock_gl' AND (branch_id IS NULL OR branch_id=$2) \
         AND (department_id IS NULL OR department_id=$3) AND revision<=$4 \
         ORDER BY CASE WHEN department_id IS NOT NULL THEN 3 WHEN branch_id IS NOT NULL THEN 2 ELSE 1 END DESC,revision DESC LIMIT 1",
    )
    .bind(company)
    .bind(&order_scope.branch)
    .bind(&order_scope.department)
    .bind(defaults_revision)
    .fetch_optional(&mut *connection)
    .await?;
    let mut lookup: Vec<String> = ids.clone();
    for extra in saved.iter().chain(configured.iter()) {
        if !lookup.contains(extra) {
            lookup.push(extra.clone());
        }
    }
    let identities = principals(connection, company, &lookup).await?;
    let mut candidates: Vec<String> = Vec::new();
    for candidate in &ids {
        let principal = identities.get(candidate).unwrap_or(candidate);
        if known.contains(principal) && !candidates.iter().any(|seen| seen == principal) {
            candidates.push(principal.clone());
        }
    }
    let selected = saved
        .or(configured)
        .or_else(|| {
            if candidates.len() == 1 {
                Some(candidates[0].clone())
            } else {
                None
            }
        })
        .filter(|selected| !selected.is_empty());
    let Some(selected) = selected else {
        return Ok(None);
    };
    let principal = identities
        .get(&selected)
        .map(String::as_str)
        .unwrap_or(selected.as_str());
    Ok(candidates
        .into_iter()
        .find(|candidate| candidate == principal))
}

fn saved_primaries(steps_json: &str) -> TxResult<HashMap<String, Option<String>>> {
    let mut primaries = HashMap::new();
    if steps_json.is_empty() {
        return Ok(primaries);
    }
    let parsed: serde_json::Value =
        serde_json::from_str(steps_json).map_err(|_| flow_document_invalid())?;
    let object = parsed.as_object().ok_or_else(flow_document_invalid)?;
    for (key, step) in object {
        let primary = match step.get("primaryUserId") {
            None | Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(value)) => Some(value.clone()),
            Some(_) => return Err(flow_document_invalid().into()),
        };
        primaries.insert(key.clone(), primary);
    }
    Ok(primaries)
}

/// `expenseRoleUsers(scope, role)` via the native role-users plan.
async fn role_users(
    connection: &mut PgConnection,
    scope: &Scope,
    role: &str,
    now: i64,
) -> TxResult<Vec<String>> {
    Ok(sqlx::query_scalar::<_, String>(SQL_WORKFLOW_ROLE_USERS)
        .bind(&scope.company)
        .bind(now)
        .bind(now)
        .bind(&scope.company)
        .bind(role)
        .bind(role)
        .bind(now)
        .bind(now)
        .bind(&scope.branch)
        .bind(&scope.department)
        .bind(&scope.branch)
        .bind(&scope.branch)
        .bind(&scope.department)
        .bind(&scope.department)
        .fetch_all(&mut *connection)
        .await?)
}

/// `personIdentityIds`: every linked identity of the given users.
async fn identity_ids(
    connection: &mut PgConnection,
    company: &str,
    ids: &[String],
) -> TxResult<Vec<String>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    Ok(sqlx::query_scalar::<_, String>(
        "SELECT DISTINCT linked.user_id FROM iam_members original \
         JOIN iam_members linked ON linked.company_id=original.company_id \
         AND linked.person_id=original.person_id \
         WHERE original.company_id=$1 AND original.user_id=ANY($2)",
    )
    .bind(company)
    .bind(ids)
    .fetch_all(connection)
    .await?)
}

/// `currentPersonPrincipals`: superseded original -> active successor.
async fn principals(
    connection: &mut PgConnection,
    company: &str,
    ids: &[String],
) -> TxResult<HashMap<String, String>> {
    let mut map = HashMap::new();
    if ids.is_empty() {
        return Ok(map);
    }
    let rows = sqlx::query(
        "SELECT original.user_id original_id,linked.user_id current_id FROM iam_members original \
         JOIN iam_members linked ON linked.company_id=original.company_id \
         AND linked.person_id=original.person_id AND linked.status='active' \
         WHERE original.company_id=$1 AND original.status='superseded' AND original.user_id=ANY($2)",
    )
    .bind(company)
    .bind(ids)
    .fetch_all(connection)
    .await?;
    for row in rows {
        map.insert(text_of(&row, "original_id"), text_of(&row, "current_id"));
    }
    Ok(map)
}

/// Service-request team resolution (`resolveServiceTeam` + `teamHandlers`):
/// the first coverage team (department, then branch, then holding order)
/// with a lead wins when the row names no team; handlers are the named
/// members mapped to current principals and gated by active scoped
/// service membership.
async fn request_handlers(
    connection: &mut PgConnection,
    scope: &Scope,
    row: &BTreeMap<String, String>,
) -> TxResult<(Vec<String>, Vec<String>, Option<String>)> {
    let mut team_id = field(row, "team_id").to_owned();
    if team_id.is_empty() {
        let teams: Vec<String> = sqlx::query_scalar::<_, String>(
            "SELECT t.id FROM service_team_coverage c \
             JOIN service_teams t ON t.id=c.team_id AND t.company_id=c.company_id \
             WHERE c.company_id=$1 AND c.category=$2 AND t.active=1 \
             AND ((c.scope_kind='holding' AND c.scope_node_id=$3) \
               OR (c.scope_kind='branch' AND c.scope_node_id=$4) \
               OR (c.scope_kind='department' AND c.scope_node_id=$5)) \
             ORDER BY CASE c.scope_kind WHEN 'department' THEN 3 WHEN 'branch' THEN 2 ELSE 1 END DESC,t.id",
        )
        .bind(&scope.company)
        .bind(field(row, "category"))
        .bind(&scope.company)
        .bind(&scope.branch)
        .bind(&scope.department)
        .fetch_all(&mut *connection)
        .await?;
        if let Some(first) = teams.first() {
            let handlers = team_handlers(connection, scope, first).await?;
            if handlers
                .iter()
                .any(|(_, responsibility)| responsibility == "lead")
            {
                team_id = first.clone();
            }
        }
    }
    if team_id.is_empty() {
        return Ok((Vec::new(), Vec::new(), None));
    }
    // Retained `readDefinitionsTeam` display name for the two team
    // steps' `teamName`.
    let team_name: Option<String> =
        sqlx::query_scalar("SELECT name FROM service_teams WHERE company_id=$1 AND id=$2")
            .bind(&scope.company)
            .bind(&team_id)
            .fetch_optional(&mut *connection)
            .await?;
    let handlers = team_handlers(connection, scope, &team_id).await?;
    let handler_ids = handlers.iter().map(|(user, _)| user.clone()).collect();
    let lead_ids = handlers
        .into_iter()
        .filter(|(_, responsibility)| responsibility == "lead")
        .map(|(user, _)| user)
        .collect();
    Ok((handler_ids, lead_ids, team_name))
}

async fn team_handlers(
    connection: &mut PgConnection,
    scope: &Scope,
    team_id: &str,
) -> TxResult<Vec<(String, String)>> {
    let members = sqlx::query(
        "SELECT m.user_id,m.responsibility FROM service_team_members m \
         JOIN service_teams t ON t.id=m.team_id AND t.company_id=m.company_id \
         WHERE t.id=$1 AND t.company_id=$2 AND t.active=1 ORDER BY m.user_id",
    )
    .bind(team_id)
    .bind(&scope.company)
    .fetch_all(&mut *connection)
    .await?;
    let raw: Vec<(String, String)> = members
        .iter()
        .map(|row| (text_of(row, "user_id"), text_of(row, "responsibility")))
        .collect();
    let member_ids: Vec<String> = raw.iter().map(|(user, _)| user.clone()).collect();
    let identities = principals(connection, &scope.company, &member_ids).await?;
    let mut unique: Vec<(String, String)> = Vec::new();
    for (user, responsibility) in raw {
        let principal = identities.get(&user).cloned().unwrap_or(user);
        if let Some(existing) = unique.iter_mut().find(|(seen, _)| seen == &principal) {
            existing.1 = responsibility;
        } else {
            unique.push((principal, responsibility));
        }
    }
    let mut eligible = Vec::new();
    for (user, responsibility) in unique {
        let member: Option<i32> = sqlx::query_scalar(
            "SELECT 1 WHERE EXISTS(SELECT 1 FROM assignments a WHERE a.company_id=$1 AND a.user_id=$2 \
             AND a.revoked_at IS NULL \
             AND a.valid_from<=floor(extract(epoch FROM clock_timestamp())*1000)::bigint \
             AND a.valid_until>floor(extract(epoch FROM clock_timestamp())*1000)::bigint \
             AND (a.scope_kind='holding' OR (a.scope_kind='branch' AND a.scope_node_id=$3) \
               OR (a.scope_kind='department' AND a.scope_node_id=$4)))",
        )
        .bind(&scope.company)
        .bind(&user)
        .bind(&scope.branch)
        .bind(&scope.department)
        .fetch_optional(&mut *connection)
        .await?;
        if member.is_some() {
            eligible.push((user, responsibility));
        }
    }
    Ok(eligible)
}

fn route_conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn staff_fact(row: &sqlx::postgres::PgRow) -> StaffPersonFact {
    let top_level = row
        .try_get::<Option<bool>, _>("self_service_top_level")
        .ok()
        .flatten()
        .unwrap_or_else(|| {
            matches!(
                text_of(row, "self_service_top_level").as_str(),
                "true" | "1"
            )
        });
    let optional = |name: &str| {
        let value = text_of(row, name);
        if value.is_empty() { None } else { Some(value) }
    };
    StaffPersonFact {
        person_id: text_of(row, "person_id"),
        user_id: text_of(row, "user_id"),
        manager_person_id: optional("manager_person_id"),
        branch_id: optional("branch_id"),
        department_id: optional("department_id"),
        self_service_top_level: top_level,
    }
}

async fn eligible_role_users(
    connection: &mut PgConnection,
    company: &str,
    branch: Option<&str>,
    department: Option<&str>,
    role: &str,
    now: i64,
) -> TxResult<Vec<String>> {
    Ok(sqlx::query_scalar::<_, String>(SQL_ELIGIBLE_ROLE_USERS)
        .bind(company)
        .bind(role)
        .bind(now)
        .bind(now)
        .bind(role)
        .bind(branch)
        .bind(department)
        .fetch_all(&mut *connection)
        .await?)
}

/// Exact port of the leave branch of `peopleRequestRoute`
/// (operations staff-policy): the requester's manager from the
/// reporting chain (or the company owner for confirmed top-level
/// staff), then an independent HR approver. Route failures are the
/// retained 409s and propagate out of flow resolution unchanged.
async fn people_request_route(
    connection: &mut PgConnection,
    company: &str,
    owner_user_id: &str,
    now: i64,
) -> TxResult<Vec<LeaveRouteStep>> {
    let staff_rows = sqlx::query(SQL_STAFF_ACTIVE_PERSON)
        .bind(company)
        .bind(now)
        .bind(now)
        .bind(owner_user_id)
        .fetch_all(&mut *connection)
        .await?;
    if staff_rows.len() > 1 {
        return Err(route_conflict(
            "STAFF_LINK_REQUIRED",
            "Multiple active engagements need correction before this action.",
        )
        .into());
    }
    let Some(staff_row) = staff_rows.first() else {
        return Err(route_conflict(
            "STAFF_LINK_REQUIRED",
            "An active employee or contractor engagement and account are required in this company.",
        )
        .into());
    };
    let staff = staff_fact(staff_row);
    let people_rows = sqlx::query(SQL_STAFF_PEOPLE)
        .bind(company)
        .bind(now)
        .bind(now)
        .bind(Option::<String>::None)
        .bind(Option::<String>::None)
        .bind(Option::<String>::None)
        .bind(Option::<String>::None)
        .bind(Option::<String>::None)
        .fetch_all(&mut *connection)
        .await?;
    let people: Vec<StaffPersonFact> = people_rows.iter().map(staff_fact).collect();
    let chain = reporting_chain(&people, &staff.person_id)?;
    let mut forbidden: std::collections::HashSet<String> =
        [owner_user_id.to_owned(), staff.user_id.clone()]
            .into_iter()
            .collect();
    let (manager, authority) = match chain.first() {
        Some(manager) => (manager.clone(), "named"),
        None => {
            if !staff.self_service_top_level {
                return Err(route_conflict(
                    "MANAGER_REQUIRED",
                    "Ask HR to set your reporting manager, or explicitly confirm a top-level engagement in People settings.",
                )
                .into());
            }
            let owners = eligible_role_users(
                connection,
                company,
                staff.branch_id.as_deref(),
                staff.department_id.as_deref(),
                "holding_owner",
                now,
            )
            .await?;
            let owner = owners.iter().find(|id| {
                !forbidden.contains(*id)
                    && people
                        .iter()
                        .filter(|person| &person.user_id == *id)
                        .count()
                        == 1
            });
            let Some(owner) = owner else {
                return Err(route_conflict(
                    "OWNER_REQUIRED",
                    "Configure an independent company owner for this top-level staff member.",
                )
                .into());
            };
            let manager = people
                .iter()
                .find(|person| &person.user_id == owner)
                .expect("eligible owner came from the people roster")
                .clone();
            (manager, "holding_owner")
        }
    };
    if forbidden.contains(&manager.user_id) {
        return Err(route_conflict(
            "SELF_APPROVAL",
            "An independent reporting manager is required.",
        )
        .into());
    }
    if authority == "named" {
        let allowed: Option<i32> = sqlx::query_scalar(SQL_STAFF_REQUEST_ROUTE)
            .bind(&manager.user_id)
            .bind(company)
            .bind(now)
            .bind(now)
            .bind(now)
            .bind(staff.branch_id.as_deref())
            .bind(staff.department_id.as_deref())
            .fetch_optional(&mut *connection)
            .await?;
        if allowed.is_none() {
            return Err(route_conflict(
                "MANAGER_AUTHORITY_REQUIRED",
                "Ask HR to give the reporting manager approval authority for your Company scope.",
            )
            .into());
        }
    }
    forbidden.insert(manager.user_id.clone());
    let hr_users = eligible_role_users(
        connection,
        company,
        staff.branch_id.as_deref(),
        staff.department_id.as_deref(),
        "hr_admin",
        now,
    )
    .await?;
    let hr_user = hr_users.iter().find(|id| {
        !forbidden.contains(*id)
            && people
                .iter()
                .filter(|person| &person.user_id == *id)
                .count()
                == 1
    });
    let Some(hr_user) = hr_user else {
        return Err(route_conflict(
            "HR_APPROVER_REQUIRED",
            "Configure an eligible HR reviewer independent of the requester and reporting manager.",
        )
        .into());
    };
    Ok(vec![
        LeaveRouteStep {
            authority: authority.to_owned(),
            user_id: manager.user_id,
        },
        LeaveRouteStep {
            authority: "hr_admin".to_owned(),
            user_id: hr_user.clone(),
        },
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flow_view_value_assembles_the_retained_shape() {
        use crate::domain::flow_resolution::{FlowCandidateFact, OrderFlowStepFact};
        use crate::domain::flow_work::{EnrichedFlowFact, FlowHistoryFact, FlowViewFacts};
        let candidate = |user_id: &str| FlowCandidateFact {
            user_id: user_id.into(),
            name: format!("Person {user_id}"),
            team_id: Some("dept-1".into()),
            team_name: "People".into(),
        };
        let step = |key: &str, status: &str, primary: Option<&str>| OrderFlowStepFact {
            key: key.into(),
            primary_user_id: primary.map(str::to_owned),
            primary_name: None,
            blocker: None,
            action: format!("Act {key}"),
            role: "reviewer".into(),
            allowed_roles: vec!["reviewer".into()],
            team_name: "People".into(),
            candidates: vec![candidate("u1"), candidate("u2")],
            status: status.into(),
        };
        let fact = EnrichedFlowFact {
            can_act: true,
            has_current: true,
            current_action: Some("Act in_progress".into()),
            current_team_name: Some("People".into()),
            current_primary: None,
            blocker: None,
            step_primary_user_ids: vec!["u1".into()],
            history_actor_names: Vec::new(),
            history_actor_user_ids: Vec::new(),
            can_manage: true,
            current_key: Some("in_progress".into()),
            state: Some("draft".into()),
            route_blocked_reason: None,
        };
        let view = FlowViewFacts {
            record_version: 5,
            route_version: 3,
            defaults_revision: 9,
            history: vec![FlowHistoryFact {
                action: "submit".into(),
                actor_name: "Ann".into(),
                at: Some(42),
                reason: None,
                step: Some("draft_step".into()),
            }],
        };
        let steps = vec![
            step("draft_step", "recorded", Some("u9")),
            step("in_progress", "current", Some("u1")),
            step("confirm", "upcoming", None),
        ];
        let value = flow_view_value(FlowKind::Request, "req-1", &fact, &steps, &view);
        assert_eq!(value["kind"], "request");
        assert_eq!(value["recordId"], "req-1");
        assert_eq!(value["recordVersion"], 5);
        assert_eq!(value["version"], 3);
        assert_eq!(value["defaultsRevision"], 9);
        assert_eq!(value["state"], "draft");
        assert_eq!(value["canAct"], true);
        assert_eq!(value["canManage"], true);
        assert_eq!(value["blocker"], serde_json::Value::Null);
        // Primary resolves through the candidate pool only.
        assert_eq!(value["steps"][0]["primary"], serde_json::Value::Null);
        assert_eq!(value["steps"][1]["primary"]["userId"], "u1");
        assert_eq!(value["steps"][1]["primary"]["teamId"], "dept-1");
        assert_eq!(value["steps"][1]["candidates"][1]["name"], "Person u2");
        assert_eq!(value["steps"][1]["allowedRoles"][0], "reviewer");
        // Request `next`: in_progress -> confirm (retained special case).
        assert_eq!(value["current"]["key"], "in_progress");
        assert_eq!(value["next"]["key"], "confirm");
        assert_eq!(value["history"][0]["action"], "submit");
        assert_eq!(value["history"][0]["at"], 42);
        assert_eq!(value["history"][0]["reason"], serde_json::Value::Null);
        assert_eq!(value["history"][0]["step"], "draft_step");
    }
    use crate::domain::flow_resolution::{
        ExpenseRouteFact, InvoiceRequestFact, MarkedCountKind, OrderFlowFacts,
    };
    use crate::domain::routing_attention::FlowKind;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, load_migrations, migrate_database,
    };
    use erpx_platform_shared_server::public::FailureKind;
    use sqlx::Connection;
    use std::sync::Mutex;

    const NOW: i64 = 1_700_000_000_000;

    fn now() -> TimestampMillis {
        TimestampMillis::new(NOW)
    }

    fn actor(assignment_id: &str) -> FlowResolutionActor {
        FlowResolutionActor {
            user_id: "owner-user".into(),
            company_id: "company".into(),
            assignment_id: assignment_id.into(),
            role: "owner".into(),
            branch_id: None,
            department_id: None,
            has_inventory_read: true,
            has_commerce_read: true,
            has_leave_evidence_read: false,
            has_authority_context: false,
            session_id: None,
            authority_revision: None,
            assignment_version: None,
            role_revision: None,
            identity_version: None,
            emergency_until: None,
            hr_appointment_version: None,
            permissions: None,
            display_name: None,
        }
    }

    async fn setup(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','owner','Owner',true,1,'active'),\
             ('*','viewer','Viewer',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','owner',1,'[\"organization.manage\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0),\
             ('*','viewer',1,'[\"organization.read\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-holding','owner-user','owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-branch','owner-user','owner','[]','company','branch-1',0,9000000000000,NULL,1,'branch','branch-1',NULL,'manual',NULL),\
             ('a-viewer','viewer-user','viewer','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-expired','owner-user','owner','[]','company',NULL,0,1,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-revoked','owner-user','owner','[]','company',NULL,0,9000000000000,1,1,'holding',NULL,NULL,'manual',NULL);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    /// Scripted per-item resolver: `exp-1` resolves blocked, `leave-1`
    /// is refused, anything else is not found.
    struct FakeResolver {
        seen: Mutex<Vec<(String, String)>>,
    }

    impl FlowItemResolver for FakeResolver {
        fn resolve_flow_item<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            kind: FlowKind,
            id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, crate::domain::flow_resolution::ResolvedFlowFact, BusinessError>
        {
            self.seen
                .lock()
                .unwrap()
                .push((kind.as_str().to_owned(), id.to_owned()));
            let result = match (kind, id) {
                (FlowKind::Expense, "exp-1") => {
                    Ok(crate::domain::flow_resolution::ResolvedFlowFact {
                        has_current: true,
                        blocker: Some("No eligible staff member.".into()),
                        manage_blocked: false,
                    })
                }
                (FlowKind::Leave, "leave-1") => {
                    Err(
                        BusinessError::new(FailureKind::Forbidden, "PURCHASE_REQUIRED", "Refused.")
                            .into(),
                    )
                }
                _ => Err(
                    BusinessError::new(FailureKind::NotFound, "FLOW_NOT_FOUND", "Missing.").into(),
                ),
            };
            Box::pin(async move { result })
        }
    }

    #[tokio::test]
    async fn pg_company_authority_and_batch_alignment() {
        // DB-gated like the other native suites: absent locally, the
        // fixture's administrator URL filters this test out.
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let authority = PgCompanyAuthority;

            // Default organization.manage: active holding-scope owner
            // assignment only. Branch scope, a non-managing role, an
            // expired window, a revoked assignment and a foreign
            // assignment id all resolve false, never an error.
            for (assignment_id, expected) in [
                ("a-holding", true),
                ("a-branch", false),
                ("a-viewer", false),
                ("a-expired", false),
                ("a-revoked", false),
                ("a-missing", false),
            ] {
                let held = authority
                    .company_authority(&mut transaction, &actor(assignment_id), now())
                    .await
                    .unwrap();
                assert_eq!(held, expected, "{assignment_id}");
            }

            let probe = PgFlowRouting::new(FakeResolver {
                seen: Mutex::new(Vec::new()),
            });
            let items = vec![
                FlowResolutionRef {
                    flow_kind: "expense".into(),
                    id: "exp-1".into(),
                },
                FlowResolutionRef {
                    flow_kind: "leave".into(),
                    id: "leave-1".into(),
                },
                FlowResolutionRef {
                    flow_kind: "landed_cost".into(),
                    id: "landed-1".into(),
                },
                FlowResolutionRef {
                    flow_kind: "order".into(),
                    id: "order-1".into(),
                },
            ];
            let facts = probe
                .resolve_batch(&mut transaction, &actor("a-holding"), &items, now())
                .await
                .unwrap();
            assert_eq!(
                facts,
                vec![
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: Some("No eligible staff member.".into()),
                    }),
                    None,
                    None,
                    None,
                ]
            );
            assert_eq!(
                probe.resolver().seen.lock().unwrap().clone(),
                vec![
                    ("expense".to_owned(), "exp-1".to_owned()),
                    ("leave".to_owned(), "leave-1".to_owned()),
                    ("order".to_owned(), "order-1".to_owned()),
                ],
                "unknown kinds never reach the resolver"
            );

            // A non-manager actor still resolves flows, with
            // can_manage=false attached (never a manager refusal).
            let facts = probe
                .resolve_batch(&mut transaction, &actor("a-branch"), &items[..1], now())
                .await
                .unwrap();
            assert_eq!(
                facts,
                vec![Some(RoutingFlowFact {
                    can_manage: false,
                    has_current: true,
                    blocker: Some("No eligible staff member.".into()),
                })]
            );
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    async fn setup_flow(pool: &DatabasePool) {
        let root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
        let files = load_migrations(&root, MigrationTrack::HoldingWrite)
            .await
            .unwrap();
        migrate_database(pool, MigrationTrack::HoldingWrite, &files)
            .await
            .unwrap();
        sqlx::raw_sql(
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
             ('*','owner','Owner',true,1,'active'),\
             ('*','prep-role','Preparer',true,1,'active'),\
             ('*','mgr-role','Manager',true,1,'active'),\
             ('*','fin-role','Finance',true,1,'active');\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
             ('*','owner',1,'[\"organization.manage\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0),\
             ('*','prep-role',1,'[\"workflow.payroll_preparer\",\"workflow.hr_admin\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0),\
             ('*','mgr-role',1,'[\"workflow.payroll_approver\",\"workflow.people_manager\",\"workflow.treasury\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0),\
             ('*','fin-role',1,'[\"workflow.finance_approver\"]','[]','[\"holding\",\"branch\",\"department\"]','system',0);\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at) VALUES \
             ('p-owner','owner-user','company','Owner User','TH','active',1,'system',0,0),\
             ('p-prep','prep-user','company','Prep User','TH','active',1,'system',0,0),\
             ('p-assignee','assignee-user','company','Assignee User','TH','active',1,'system',0,0),\
             ('p-creator','creator-user','company','Creator User','TH','active',1,'system',0,0),\
             ('p-mgr','mgr-user','company','Manager User','TH','active',1,'system',0,0),\
             ('p-fin','fin-user','company','Finance User','TH','active',1,'system',0,0),\
             ('p-fin2','fin2-user','company','Finance Two','TH','active',1,'system',0,0),\
             ('p-fin3','fin3-user','company','Finance Three','TH','active',1,'system',0,0);\
             INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at) VALUES \
             ('e-owner','p-owner','company','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'system',0,0),\
             ('e-prep','p-prep','company','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'system',0,0),\
             ('e-assignee','p-assignee','company','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'system',0,0),\
             ('e-creator','p-creator','company','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'system',0,0),\
             ('e-mgr','p-mgr','company','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'system',0,0),\
             ('e-fin','p-fin','company','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'system',0,0),\
             ('e-fin2','p-fin2','company','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'system',0,0),\
             ('e-fin3','p-fin3','company','employee','salaried','active','2000-01-01','2999-12-31','Staff','THB',1,'system',0,0);\
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
             ('a-owner','owner-user','owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-prep','prep-user','prep-role','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-assignee','assignee-user','owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-creator','creator-user','owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-mgr','mgr-user','mgr-role','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-fin','fin-user','fin-role','[]','company','branch-2',0,9000000000000,NULL,1,'branch','branch-2',NULL,'manual',NULL),\
             ('a-fin2','fin2-user','fin-role','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-fin3','fin3-user','fin-role','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL),\
             ('a-solo','solo-user','owner','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL);\
             INSERT INTO staff_tasks(id,company_id,title,creator_user_id,assignee_user_id,due_at,state,blocked_reason,start_approvers_json,created_at,updated_at) VALUES \
             ('task-ready','company','Ready task','creator-user','assignee-user',1,'ready',NULL,'[]',1,1),\
             ('task-solo','company','Solo task','creator-user','solo-user',1,'ready',NULL,'[]',1,1),\
             ('task-ghost','company','Ghost task','creator-user','ghost-user',1,'ready',NULL,'[]',1,1),\
             ('task-completed','company','Done task','creator-user','assignee-user',1,'completed',NULL,'[]',1,1),\
             ('task-blocked','company','Held task','creator-user','assignee-user',1,'ready','Vendor hold.','[]',1,1),\
             ('task-start','company','Start task','creator-user','assignee-user',1,'start_approval',NULL,'[\"mgr-user\"]',1,1),\
             ('task-blocked-instance','company','Blocked instance task','creator-user','assignee-user',1,'start_approval',NULL,'[\"mgr-user\"]',1,1);\
             INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,state,current_step,blocked_reason,created_at,updated_at) VALUES \
             ('inst-task-blocked','company','task','task-blocked-instance','start',1,'creator-user','blocked',0,'No eligible approver.',1,1);\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,stage,approver_pool_json,route_snapshot_json) VALUES \
             ('step-tb','inst-task-blocked',0,'mgr-user','named','pending',NULL,NULL,NULL);\
             INSERT INTO flow_events(id,command_id,company_id,kind,record_id,step_key,action,actor_user_id,actor_name,reason,record_version,created_at) VALUES \
             ('ev-task-1','cmd-task-1','company','staff_task','task-ready','work','assign','owner-user','owner-user','',1,10),\
             ('ev-task-2','cmd-task-2','company','staff_task','task-ready','work','start','assignee-user','Assignee User','Started',1,11);\
             INSERT INTO hr_pay_groups(id,company_id,name,country_code,currency,frequency,created_by,created_at,updated_at) VALUES \
             ('pg-1','company','Monthly','TH','THB','monthly','system',0,0),\
             ('pg-empty','empty-co','Monthly','TH','THB','monthly','system',0,0);\
             INSERT INTO hr_payroll_runs(id,company_id,pay_group_id,period_start,period_end,pay_date,currency,status,mode,version,created_by,created_at,updated_at) VALUES \
             ('run-preview','company','pg-1','2026-01-01','2026-01-31','2026-02-05','THB','preview','preview',1,'creator-user',1,1),\
             ('run-empty','empty-co','pg-empty','2026-01-01','2026-01-31','2026-02-05','THB','draft','preview',1,'creator-user',1,1);\
             INSERT INTO workspace_records(module_id,id,section_id,title,fields_json,company_id,status,version,created_by,updated_by,created_at,updated_at) VALUES \
             ('mod-1','rec-in-review','sec-1','Record','{}','company','in_review',1,'creator-user','creator-user',1,1),\
             ('mod-1','rec-completed','sec-1','Record','{}','company','completed',1,'creator-user','creator-user',1,1),\
             ('mod-1','rec-empty','sec-1','Record','{}','empty-co','in_review',1,'creator-user','creator-user',1,1);\
             INSERT INTO service_teams(id,company_id,name,active,version,created_by,created_at,updated_at) VALUES \
             ('team-1','company','Facilities',1,1,'system',0,0);\
             INSERT INTO service_team_members(company_id,team_id,user_id,responsibility) VALUES \
             ('company','team-1','mgr-user','lead'),\
             ('company','team-1','prep-user','member');\
             INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,branch_id) VALUES \
             ('company','company','main-company','Company','company',NULL),\
             ('branch-1','branch','main','Main branch','company','branch-1'),\
             ('branch-2','branch','target','Target branch','company','branch-2');\
             UPDATE hr_engagements SET manager_person_id='p-mgr' WHERE id='e-owner';\
             INSERT INTO employees(id,company_id,branch_id,display_name,created_at) VALUES \
             ('emp-1','company','branch-1','Employee One',1);\
             INSERT INTO leave_requests(id,number,employee_id,person_id,engagement_id,company_id,branch_id,start_date,days,state,created_by,created_at,updated_at) VALUES \
             ('leave-pending','L1','emp-1','p-owner','e-owner','company','branch-1','2026-02-01',2,'pending_approval','owner-user',1,1),\
             ('leave-approved','L2','emp-1','p-owner','e-owner','company','branch-1','2026-02-01',2,'approved','owner-user',1,1),\
             ('leave-rejected','L3','emp-1','p-owner','e-owner','company','branch-1','2026-02-01',2,'rejected','owner-user',1,1),\
             ('leave-denied','L4','emp-1','p-owner','e-owner','company','branch-1','2026-02-01',2,'pending_approval','owner-user',1,1),\
             ('leave-decorated','L5','emp-1','p-owner','e-owner','company','branch-1','2026-02-01',2,'pending_approval','owner-user',1,1),\
             ('leave-instance','L6','emp-1','p-fin','e-fin','company','branch-1','2026-02-01',2,'pending_approval','fin-user',1,1),\
             ('leave-no-manager','L7','emp-1','p-fin','e-fin','company','branch-1','2026-02-01',2,'pending_approval','fin-user',1,1),\
             ('leave-saved-primary','L8','emp-1','p-fin','e-fin','company','branch-1','2026-02-01',2,'pending_approval','fin-user',1,1);\
             INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,state,current_step,created_at,updated_at) VALUES \
             ('inst-leave-1','company','leave','leave-instance','request',1,'fin-user','pending',1,1,1),\
             ('inst-leave-2','company','leave','leave-saved-primary','request',1,'fin-user','pending',0,1,1);\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,stage) VALUES \
             ('step-l1','inst-leave-1',0,'mgr-user','named','approved','department_approval'),\
             ('step-l2','inst-leave-1',1,'fin-user','hr_admin','pending','hr_approval'),\
             ('step-l3','inst-leave-2',0,'mgr-user','named','pending',NULL);\
             INSERT INTO leave_requests(id,number,employee_id,person_id,engagement_id,company_id,branch_id,start_date,days,state,created_by,created_at,updated_at) VALUES \
             ('leave-blocked-instance','L9','emp-1','p-fin','e-fin','company','branch-1','2026-02-01',2,'pending_approval','fin-user',1,1);\
             INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,state,current_step,blocked_reason,created_at,updated_at) VALUES \
             ('inst-leave-blocked','company','leave','leave-blocked-instance','request',1,'fin-user','blocked',0,'Ask HR to set your reporting manager.',1,1);\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,stage) VALUES \
             ('step-lb','inst-leave-blocked',0,'mgr-user','named','pending',NULL);\
             INSERT INTO leave_requests(id,number,employee_id,person_id,engagement_id,company_id,branch_id,start_date,days,state,created_by,created_at,updated_at) VALUES \
             ('leave-stepless','L10','emp-1','p-fin','e-fin','company','branch-1','2026-02-01',2,'pending_approval','fin-user',1,1);\
             INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,state,current_step,created_at,updated_at) VALUES \
             ('inst-leave-stepless','company','leave','leave-stepless','request',1,'fin-user','pending',0,1,1);\
             INSERT INTO leave_requests(id,number,employee_id,person_id,engagement_id,company_id,branch_id,start_date,days,state,created_by,created_at,updated_at) VALUES \
             ('leave-approved-stepless','L11','emp-1','p-owner','e-owner','company','branch-1','2026-02-01',2,'approved','owner-user',1,1),\
             ('leave-blocked-stepless','L12','emp-1','p-owner','e-owner','company','branch-1','2026-02-01',2,'pending_approval','owner-user',1,1);\
             INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,state,current_step,created_at,updated_at) VALUES \
             ('inst-leave-approved-stepless','company','leave','leave-approved-stepless','request',1,'owner-user','approved',0,1,1);\
             INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,state,current_step,blocked_reason,created_at,updated_at) VALUES \
             ('inst-leave-blocked-stepless','company','leave','leave-blocked-stepless','request',1,'owner-user','blocked',0,'Ask HR to set your reporting manager.',1,1);\
             INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name) VALUES \
             ('wh-1','company','branch-1','WH1','Source warehouse'),\
             ('wh-2','company','branch-2','WH2','Target warehouse');\
             INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,created_by,prepared_by,created_at,updated_at) VALUES \
             ('count-draft','company','branch-1','wh-1','C1','2026-01-01','Audit','draft','creator-user','creator-user',1,1),\
             ('count-draft2','company','branch-1','wh-1','C2','2026-01-01','Audit','draft','creator-user','creator-user',1,1),\
             ('count-submitted','company','branch-1','wh-1','C3','2026-01-01','Audit','submitted','creator-user','creator-user',1,1),\
             ('count-posted','company','branch-1','wh-1','C4','2026-01-01','Audit','posted','creator-user','creator-user',1,1),\
             ('count-denied','company','branch-1','wh-1','C5','2026-01-01','Audit','draft','creator-user','creator-user',1,1),\
             ('count-marked','company','branch-1','wh-1','C6','2026-01-01','Audit','draft','creator-user','creator-user',1,1);\
             INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,total_value_minor,created_by,prepared_by,created_at,updated_at) VALUES \
             ('transfer-draft','company','wh-1','wh-2','branch-1','branch-2',1,1,'T1','2026-01-02','Restock','draft',0,'creator-user','creator-user',1,1),\
             ('transfer-submitted','company','wh-1','wh-2','branch-1','branch-2',1,1,'T2','2026-01-02','Restock','submitted',0,'creator-user','creator-user',1,1);\
             INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) VALUES \
             ('chart-1','company','Main chart','THB','system',0,0);\
             INSERT INTO finance_periods(id,company_id,name,start_date,end_date,created_at) VALUES \
             ('period-1','company','2026-01','2026-01-01','2026-01-31',1);\
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) VALUES \
             ('party-1','company','supplier','SUP1','Supplier One','THB',1,1);\
             INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,status,created_by,created_at,updated_at) VALUES \
             ('journal-manual','company','chart-1','period-1','J1','2026-01-15','THB','manual','draft','creator-user',1,1),\
             ('journal-review','company','chart-1','period-1','J2','2026-01-15','THB','manual','in_review','creator-user',1,1),\
             ('journal-posted','company','chart-1','period-1','J3','2026-01-15','THB','manual','posted','creator-user',1,1),\
             ('journal-delivery','company','chart-1','period-1','J4','2026-01-15','THB','delivery','draft','creator-user',1,1),\
             ('journal-field','company','chart-1','period-1','J5','2026-01-15','THB','field_service_parts','draft','creator-user',1,1);\
             UPDATE finance_journals SET source_id='ful-1' WHERE id='journal-delivery';\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,parent_id,currency,created_at,updated_at) VALUES \
             ('acct-ar','chart-1','company','1100','Receivables','asset',NULL,'THB',0,0),\
             ('acct-rev','chart-1','company','4000','Revenue','revenue',NULL,'THB',0,0),\
             ('acct-cash','chart-1','company','1000','Cash','asset',NULL,'THB',0,0);\
             INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,subtotal_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,source_type,source_id,status,journal_id,version,created_by,approved_by,created_at,updated_at) VALUES \
             ('invoice-draft','company','party-1','receivable','INV-D','2026-01-10','2026-02-10','THB',10000,10000,10000,'acct-ar','acct-rev','manual',NULL,'draft',NULL,1,'creator-user',NULL,1,1),\
             ('invoice-review','company','party-1','receivable','INV-R','2026-01-10','2026-02-10','THB',10000,10000,10000,'acct-ar','acct-rev','manual',NULL,'in_review',NULL,1,'creator-user',NULL,1,1),\
             ('invoice-partial','company','party-1','receivable','INV-P','2026-01-10','2026-02-10','THB',10000,10000,5000,'acct-ar','acct-rev','manual',NULL,'partially_paid','journal-manual',1,'creator-user',NULL,1,1),\
             ('invoice-journal-excluded','company','party-1','receivable','INV-J','2026-01-10','2026-02-10','THB',10000,10000,5000,'acct-ar','acct-rev','manual',NULL,'partially_paid','journal-review',1,'creator-user',NULL,1,1),\
             ('invoice-strict','company','party-1','receivable','INV-S','2026-01-10','2026-02-10','THB',10000,10000,5000,'acct-ar','acct-rev','commerce_fulfillment','ful-strict','partially_paid',NULL,1,'creator-user',NULL,1,1),\
             ('invoice-payable','company','party-1','payable','INV-Y','2026-01-10','2026-02-10','THB',3000,3000,3000,'acct-rev','acct-cash','manual',NULL,'posted',NULL,1,'creator-user',NULL,1,1),\
             ('invoice-posted-open','company','party-1','receivable','INV-O','2026-01-10','2026-02-10','THB',7000,7000,7000,'acct-ar','acct-rev','manual',NULL,'posted','journal-manual',1,'creator-user',NULL,1,1),\
             ('invoice-posted-zero','company','party-1','receivable','INV-Z','2026-01-10','2026-02-10','THB',7000,7000,0,'acct-ar','acct-rev','manual',NULL,'posted',NULL,1,'creator-user',NULL,1,1),\
             ('invoice-paid','company','party-1','receivable','INV-PD','2026-01-10','2026-02-10','THB',7000,7000,0,'acct-ar','acct-rev','manual',NULL,'paid',NULL,1,'creator-user',NULL,1,1),\
             ('invoice-voided','company','party-1','receivable','INV-V','2026-01-10','2026-02-10','THB',7000,7000,0,'acct-ar','acct-rev','manual',NULL,'voided',NULL,1,'creator-user',NULL,1,1),\
             ('invoice-field','company','party-1','receivable','INV-F','2026-01-10','2026-02-10','THB',10000,10000,10000,'acct-ar','acct-rev','field_service','order-9','draft',NULL,1,'creator-user',NULL,1,1);
             INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES \
             ('order-1','company','branch-1','purchase','PO1','party-1','wh-1','THB','2026-01-01','2026-01-10','fulfilled',0,0,'creator-user',1,1);\
             INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at) VALUES \
             ('ful-1','order-1','F1','2026-01-05','creator-user',1);\
             INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,created_by,created_at,updated_at) VALUES \
             ('order-fsg','company','branch-1','purchase','PO2','party-1','wh-1','THB','2026-01-01','2026-01-10','fulfilled',0,0,'creator-user',1,1),\
             ('order-inv','company','branch-1','purchase','PO3','party-1','wh-1','THB','2026-01-01','2026-01-10','fulfilled',0,0,'creator-user',1,1),\
             ('order-plain','company','branch-1','purchase','PO4','party-1','wh-1','THB','2026-01-01','2026-01-10','fulfilled',0,0,'creator-user',1,1),\
             ('order-partial','company','branch-1','sales','SO1','party-1','wh-1','THB','2026-01-01','2026-01-10','partially_fulfilled',0,0,'creator-user',1,1),\
             ('order-converted','company','branch-1','sales','SO2','party-1','wh-1','THB','2026-01-01','2026-01-10','converted',0,0,'creator-user',1,1),\
             ('order-draft','company','branch-1','purchase','PO5','party-1','wh-1','THB','2026-01-01','2026-01-10','draft',0,0,'creator-user',1,1),\
             ('order-quote','company','branch-1','quote','Q1','party-1','wh-1','THB','2026-01-01','2026-01-10','confirmed',0,0,'creator-user',1,1),\
             ('order-denied','company','branch-1','purchase','PO6','party-1','wh-1','THB','2026-01-01','2026-01-10','draft',0,0,'creator-user',1,1),\
             ('order-nofacts','company','branch-1','purchase','PO7','party-1','wh-1','THB','2026-01-01','2026-01-10','draft',0,0,'creator-user',1,1);\
             INSERT INTO flow_routes(company_id,kind,record_id,version,defaults_revision,steps_json,created_at) VALUES \
             ('company','order','order-1',1,0,'{\"stock_gl\":{\"primaryUserId\":\"fin3-user\",\"teamName\":\"Company\",\"defaultRevision\":0}}',1),\
             ('company','leave','leave-saved-primary',1,0,'{\"approval_0\":{\"primaryUserId\":\"prep-user\",\"teamName\":\"Company\",\"defaultRevision\":0}}',1),\
             ('company','journal','journal-delivery',1,0,'{\"draft\":{\"primaryUserId\":\"fin-user\",\"teamName\":\"Company\",\"defaultRevision\":0}}',1);\
             INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id) VALUES \
             ('dept-1','department','ops','Operations','branch-1','company','branch-1');\
             INSERT INTO finance_accounts(id,chart_id,company_id,code,name,category,created_at,updated_at) VALUES \
             ('acct-1','chart-1','company','1','Cash','asset',1,1);\
             INSERT INTO finance_expenses(id,company_id,status,workflow_version,workflow_stage,created_by,prepared_by,created_at,updated_at) VALUES \
             ('exp-pending','company','in_review',1,'draft','owner-user','creator-user',1,1),\
             ('exp-instance','company','approved',1,'draft','owner-user','creator-user',1,1),\
             ('exp-denied','company','draft',1,'draft','owner-user','creator-user',1,1),\
             ('exp-decorated','company','in_review',1,'draft','owner-user','creator-user',1,1);\
             UPDATE finance_expenses SET approved_by='fin2-user' WHERE id='exp-instance';\
             INSERT INTO finance_expenses(id,company_id,employee_id,expense_date,merchant,currency,amount_minor,category_account_id,status,created_by,created_at,updated_at,branch_id,department_id,engagement_id,business_purpose,receipt_reference,claimant_user_id,workflow_version,workflow_stage) VALUES \
             ('exp-pool','company','emp-1','2026-01-10','Vendor','THB',100,'acct-1','in_review','owner-user',1,1,'branch-1','dept-1','e-owner','Travel costs','R1','owner-user',2,'accounts_review');\
             INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,state,current_step,created_at,updated_at) VALUES \
             ('inst-exp-1','company','expense','exp-instance','request',1,'owner-user','pending',0,1,1),\
             ('inst-exp-2','company','expense','exp-pool','request',1,'owner-user','pending',1,1,1);\
             INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state,stage,approver_pool_json,route_snapshot_json) VALUES \
             ('step-e1','inst-exp-1',0,'mgr-user','department','approved','department_approval',NULL,'{}'),\
             ('step-e2','inst-exp-1',1,'prep-user','named','pending','accounts_review','[\"prep-user\"]','{}'),\
             ('step-e3','inst-exp-2',0,'mgr-user','department','approved','department_approval',NULL,'{}'),\
             ('step-e4','inst-exp-2',1,'prep-user','named','pending','accounts_review','[\"prep-user\"]','{}');\
             INSERT INTO finance_expenses(id,company_id,status,workflow_version,workflow_stage,created_by,prepared_by,created_at,updated_at) VALUES \
             ('exp-stepless','company','in_review',1,'draft','owner-user','creator-user',1,1);\
             INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,state,current_step,created_at,updated_at) VALUES \
             ('inst-exp-stepless','company','expense','exp-stepless','request',1,'owner-user','pending',0,1,1);\
             INSERT INTO finance_expenses(id,company_id,status,workflow_version,workflow_stage,created_by,prepared_by,created_at,updated_at) VALUES \
             ('exp-approved-stepless','company','approved',1,'draft','owner-user','creator-user',1,1),\
             ('exp-blocked-stepless','company','in_review',1,'draft','owner-user','creator-user',1,1);\
             INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,state,current_step,created_at,updated_at) VALUES \
             ('inst-exp-approved-stepless','company','expense','exp-approved-stepless','request',1,'owner-user','approved',0,1,1);\
             INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,state,current_step,blocked_reason,created_at,updated_at) VALUES \
             ('inst-exp-blocked-stepless','company','expense','exp-blocked-stepless','request',1,'owner-user','blocked',0,'No eligible department manager.',1,1);\
             INSERT INTO employee_requests(id,company_id,kind,category,title,requester_user_id,created_by,state,team_id,assignee_user_id,approval_json,created_at,updated_at) VALUES \
             ('req-purchase','company','purchase','it','Laptops','owner-user','creator-user','awaiting_approval',NULL,NULL,'{}',1,1),\
             ('req-saved','company','equipment','it','Laptop','owner-user','creator-user','awaiting_approval',NULL,NULL,'{\"route\":{\"steps\":[{\"stage\":\"department_approval\",\"userId\":\"mgr-user\",\"snapshot\":{\"departmentPolicyVersion\":1}},{\"stage\":\"accounts_review\",\"userId\":\"prep-user\",\"snapshot\":{\"spendingPolicy\":1}}]},\"decisions\":[{\"stage\":\"department_approval\",\"userId\":\"mgr-user\"}],\"currentStep\":1}',1,1),\
             ('req-department','company','equipment','it','Laptop','owner-user','creator-user','awaiting_approval',NULL,NULL,'{\"pool\":[\"prep-user\"]}',1,1),\
             ('req-denied','company','purchase','it','Laptop','owner-user','denied-creator','awaiting_approval',NULL,NULL,'{}',1,1);\
             INSERT INTO employee_requests(id,company_id,kind,category,title,requester_user_id,created_by,state,team_id,assignee_user_id,created_at,updated_at) VALUES \
             ('req-queued','company','service','facilities','Fix sink','owner-user','creator-user','queued',NULL,NULL,1,1),\
             ('req-progress','company','service','facilities','Fix sink','owner-user','creator-user','in_progress','team-1','mgr-user',1,1),\
             ('req-blocked','company','service','facilities','Fix sink','owner-user','creator-user','blocked',NULL,NULL,1,1),\
             ('req-equipment','company','equipment','it','Laptop','owner-user','creator-user','draft',NULL,NULL,1,1);",
        )
        .execute(pool.raw())
        .await
        .unwrap();
    }

    #[tokio::test]
    async fn pg_unguarded_flow_resolver_derivation() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup_flow(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let resolver = PgUnguardedFlowResolver;
            async fn resolve_one(
                resolver: &PgUnguardedFlowResolver,
                connection: &mut PgConnection,
                kind: FlowKind,
                id: &str,
            ) -> TxResult<crate::domain::flow_resolution::ResolvedFlowFact> {
                resolver
                    .resolve_flow_item(connection, &actor("a-owner"), kind, id, now())
                    .await
            }

            // staff_task: ready with a known assignee clears the blocker.
            let fact = resolve_one(
                &resolver,
                &mut transaction,
                FlowKind::StaffTask,
                "task-ready",
            )
            .await
            .unwrap();
            assert_eq!(
                fact,
                crate::domain::flow_resolution::ResolvedFlowFact {
                    has_current: true,
                    blocker: None,
                    manage_blocked: false,
                }
            );
            // Unknown assignee: authoritative preferred is ineligible.
            let fact = resolve_one(
                &resolver,
                &mut transaction,
                FlowKind::StaffTask,
                "task-ghost",
            )
            .await
            .unwrap();
            assert!(fact.has_current);
            assert_eq!(
                fact.blocker.as_deref(),
                Some(crate::domain::flow_resolution::BLOCKER_INELIGIBLE_PRIMARY)
            );
            // Terminal: no current, no blocker.
            let fact = resolve_one(
                &resolver,
                &mut transaction,
                FlowKind::StaffTask,
                "task-completed",
            )
            .await
            .unwrap();
            assert_eq!(
                fact,
                crate::domain::flow_resolution::ResolvedFlowFact {
                    has_current: false,
                    blocker: None,
                    manage_blocked: false,
                }
            );
            // Enriched producer over the same seeded tasks: current
            // action/team/primary naming and view canAct.
            let enriched = resolver
                .resolve_enriched_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::StaffTask,
                    "task-ready",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                enriched,
                crate::domain::flow_work::EnrichedFlowFact {
                    can_act: false,
                    has_current: true,
                    current_action: Some("Start / complete assigned work".into()),
                    current_team_name: Some("Company".into()),
                    current_primary: Some(crate::domain::flow_work::EnrichedPrimary {
                        user_id: "assignee-user".into(),
                        name: "Assignee User".into(),
                    }),
                    blocker: None,
                    step_primary_user_ids: vec!["creator-user".into(), "assignee-user".into()],
                    history_actor_names: vec!["owner-user".into(), "Assignee User".into()],
                    history_actor_user_ids: vec!["owner-user".into(), "assignee-user".into()],
                    can_manage: true,
                    current_key: Some("work".into()),
                    state: Some("ready".into()),
                    route_blocked_reason: None,
                }
            );
            // v2 gate inputs over the same fact: participant via a
            // non-current step primary (creator), via the retained
            // history name bind (owner-user), and not at all for a
            // stranger; assignee participates by step, never by name.
            use crate::domain::flow_work::{flow_participant, other_flow_admits};
            assert!(flow_participant(&enriched, "creator-user"));
            assert!(flow_participant(&enriched, "owner-user"));
            assert!(!flow_participant(&enriched, "stranger"));
            assert!(other_flow_admits(false, &enriched, "assignee-user"));
            // The assignee acting on their own current step can act
            // (identity-participation role, no declared allowedRoles).
            let assignee_actor = FlowResolutionActor {
                user_id: "assignee-user".into(),
                ..actor("a-assignee")
            };
            let enriched = resolver
                .resolve_enriched_item(
                    &mut transaction,
                    &assignee_actor,
                    FlowKind::StaffTask,
                    "task-ready",
                    now(),
                )
                .await
                .unwrap();
            assert!(enriched.can_act);
            // Roster-less self member: solo-user has an assignment
            // (member roster) but no hr_people row. With a display
            // name the retained actor.name arm names the primary;
            // without one the legal-name fallback (user id) stands.
            let solo_actor = FlowResolutionActor {
                user_id: "solo-user".into(),
                ..actor("a-solo")
            };
            let enriched = resolver
                .resolve_enriched_item(
                    &mut transaction,
                    &solo_actor,
                    FlowKind::StaffTask,
                    "task-solo",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                enriched.current_primary,
                Some(crate::domain::flow_work::EnrichedPrimary {
                    user_id: "solo-user".into(),
                    name: "solo-user".into(),
                })
            );
            assert!(enriched.can_act);
            let solo_named = solo_actor.clone().with_display_name("Solo Display".into());
            let enriched = resolver
                .resolve_enriched_item(
                    &mut transaction,
                    &solo_named,
                    FlowKind::StaffTask,
                    "task-solo",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                enriched.current_primary,
                Some(crate::domain::flow_work::EnrichedPrimary {
                    user_id: "solo-user".into(),
                    name: "Solo Display".into(),
                })
            );
            assert!(enriched.can_act);
            // Persisted instance blocked_reason surfaces as the route
            // reason (distinct from the view blocker, which stays clear).
            let enriched = resolver
                .resolve_enriched_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::StaffTask,
                    "task-blocked-instance",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                enriched.route_blocked_reason.as_deref(),
                Some("No eligible approver.")
            );
            assert_eq!(enriched.blocker, None);
            assert_eq!(enriched.current_key.as_deref(), Some("start_0"));
            // Unknown assignee: no primary, ineligible blocker, and the
            // team falls back to the spaced role name.
            let enriched = resolver
                .resolve_enriched_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::StaffTask,
                    "task-ghost",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(enriched.current_primary, None);
            assert_eq!(
                enriched.blocker.as_deref(),
                Some(crate::domain::flow_resolution::BLOCKER_INELIGIBLE_PRIMARY)
            );
            assert_eq!(enriched.current_team_name.as_deref(), Some("assignee"));
            assert!(!enriched.can_act);
            // Terminal: no current fields at all.
            let enriched = resolver
                .resolve_enriched_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::StaffTask,
                    "task-completed",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                enriched,
                crate::domain::flow_work::EnrichedFlowFact {
                    can_act: false,
                    has_current: false,
                    current_action: None,
                    current_team_name: None,
                    current_primary: None,
                    blocker: None,
                    step_primary_user_ids: vec!["creator-user".into(), "assignee-user".into()],
                    history_actor_names: Vec::new(),
                    history_actor_user_ids: Vec::new(),
                    can_manage: true,
                    current_key: None,
                    state: Some("completed".into()),
                    route_blocked_reason: None,
                }
            );
            // blocked_reason overrides the step derivation verbatim.
            let fact = resolve_one(
                &resolver,
                &mut transaction,
                FlowKind::StaffTask,
                "task-blocked",
            )
            .await
            .unwrap();
            assert_eq!(fact.blocker.as_deref(), Some("Vendor hold."));
            // start_approval with a seeded approver resolves its step.
            let fact = resolve_one(
                &resolver,
                &mut transaction,
                FlowKind::StaffTask,
                "task-start",
            )
            .await
            .unwrap();
            assert_eq!(
                fact,
                crate::domain::flow_resolution::ResolvedFlowFact {
                    has_current: true,
                    blocker: None,
                    manage_blocked: false,
                }
            );
            // Unknown record and wrong company are per-item NotFound.
            let error = resolve_one(
                &resolver,
                &mut transaction,
                FlowKind::StaffTask,
                "task-missing",
            )
            .await
            .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::NotFound);
                    assert_eq!(error.code, "FLOW_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            let other = FlowResolutionActor {
                company_id: "other-co".into(),
                ..actor("a-owner")
            };
            let error = resolver
                .resolve_flow_item(
                    &mut transaction,
                    &other,
                    FlowKind::StaffTask,
                    "task-ready",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => assert_eq!(error.code, "FLOW_NOT_FOUND"),
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            // Guarded kinds refuse loudly instead of fabricating facts.
            let error = resolve_one(&resolver, &mut transaction, FlowKind::Expense, "exp-1")
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Unavailable);
                    assert_eq!(error.code, "FLOW_KIND_NOT_IN_THIS_RESOLVER");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // payroll: seeded preparer is the sole candidate; an empty
            // company has no eligible staff at all.
            let payroll_resolver = PgPayrollFlowResolver::new(FakeWorkforceGuard::default());
            let fact = payroll_resolver
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Payroll,
                    "run-preview",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                fact,
                crate::domain::flow_resolution::ResolvedFlowFact {
                    has_current: true,
                    blocker: None,
                    manage_blocked: false,
                }
            );
            // Enriched v3: payroll state falls back state->status,
            // and the current key is the preview step verbatim.
            let enriched = payroll_resolver
                .resolve_enriched_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Payroll,
                    "run-preview",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(enriched.state.as_deref(), Some("preview"));
            assert_eq!(enriched.current_key.as_deref(), Some("preview"));
            let empty_actor = FlowResolutionActor {
                company_id: "empty-co".into(),
                ..actor("a-owner")
            };
            let fact = payroll_resolver
                .resolve_flow_item(
                    &mut transaction,
                    &empty_actor,
                    FlowKind::Payroll,
                    "run-empty",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(
                fact.blocker.as_deref(),
                Some(crate::domain::flow_resolution::BLOCKER_NO_ELIGIBLE)
            );

            // record: manager pool resolves; completed is terminal;
            // empty company has no eligible approver.
            let fact = resolve_one(
                &resolver,
                &mut transaction,
                FlowKind::Record,
                "rec-in-review",
            )
            .await
            .unwrap();
            assert_eq!(
                fact,
                crate::domain::flow_resolution::ResolvedFlowFact {
                    has_current: true,
                    blocker: None,
                    manage_blocked: false,
                }
            );
            let fact = resolve_one(
                &resolver,
                &mut transaction,
                FlowKind::Record,
                "rec-completed",
            )
            .await
            .unwrap();
            assert!(!fact.has_current);
            assert_eq!(fact.blocker, None);
            let fact = resolver
                .resolve_flow_item(
                    &mut transaction,
                    &empty_actor,
                    FlowKind::Record,
                    "rec-empty",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                fact.blocker.as_deref(),
                Some(crate::domain::flow_resolution::BLOCKER_NO_ELIGIBLE)
            );

            // request (service): queued without a team has no eligible
            // staff; a teamed in-progress request resolves to its
            // assignee; blocked has no matching step (repair).
            let request_resolver = PgRequestFlowResolver::new(FakeRequestFacts::default());
            let fact = request_resolver
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Request,
                    "req-queued",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(
                fact.blocker.as_deref(),
                Some(crate::domain::flow_resolution::BLOCKER_NO_ELIGIBLE)
            );
            let fact = request_resolver
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Request,
                    "req-progress",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                fact,
                crate::domain::flow_resolution::ResolvedFlowFact {
                    has_current: true,
                    blocker: None,
                    manage_blocked: false,
                }
            );
            let fact = request_resolver
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Request,
                    "req-blocked",
                    now(),
                )
                .await
                .unwrap();
            assert!(!fact.has_current);
            assert_eq!(
                fact.blocker.as_deref(),
                Some(crate::domain::flow_resolution::BLOCKER_REPAIR)
            );
            // Non-service requests resolve through the department
            // fallback (empty default route): draft step still current.
            let fact = request_resolver
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Request,
                    "req-equipment",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(fact.blocker, None);

            // Batch alignment over the real resolver + authority read.
            let probe = PgFlowRouting::new(PgUnguardedFlowResolver);
            let items = vec![
                FlowResolutionRef {
                    flow_kind: "staff_task".into(),
                    id: "task-ready".into(),
                },
                FlowResolutionRef {
                    flow_kind: "staff_task".into(),
                    id: "task-missing".into(),
                },
                FlowResolutionRef {
                    flow_kind: "landed_cost".into(),
                    id: "landed-1".into(),
                },
            ];
            let facts = probe
                .resolve_batch(&mut transaction, &actor("a-owner"), &items, now())
                .await
                .unwrap();
            assert_eq!(
                facts,
                vec![
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: None,
                    }),
                    None,
                    None,
                ]
            );
            // Enriched batch alignment over the real resolver: same
            // refs, aligned enriched facts, authority-finalized.
            let enriched_probe = PgEnrichedFlowRouting::new(PgUnguardedFlowResolver);
            let enriched_facts = enriched_probe
                .resolve_enriched_batch(&mut transaction, &actor("a-owner"), &items, now())
                .await
                .unwrap();
            assert_eq!(enriched_facts.len(), 3);
            assert!(enriched_facts[0].as_ref().is_some_and(|fact| {
                fact.has_current
                    && fact.current_action.as_deref() == Some("Start / complete assigned work")
            }));
            assert_eq!(enriched_facts[1], None);
            assert_eq!(enriched_facts[2], None);
            // Direct finalized resolve equals the batch-of-one, and a
            // branch-scoped assignment (no company authority) zeroes
            // can_manage where the pre-authority direct read does not.
            let one = enriched_probe
                .resolve_enriched_one(&mut transaction, &actor("a-owner"), &items[0], now())
                .await
                .unwrap();
            assert_eq!(one, enriched_facts[0]);
            assert!(one.as_ref().unwrap().can_manage);
            let branch_one = enriched_probe
                .resolve_enriched_one(&mut transaction, &actor("a-branch"), &items[0], now())
                .await
                .unwrap();
            assert!(!branch_one.as_ref().unwrap().can_manage);
            let direct = resolver
                .resolve_enriched_item(
                    &mut transaction,
                    &actor("a-branch"),
                    FlowKind::StaffTask,
                    "task-ready",
                    now(),
                )
                .await
                .unwrap();
            assert!(direct.can_manage, "pre-authority upper bound stays true");
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    fn granted() -> Option<PurchasedAccess> {
        Some(crate::domain::flow_resolution::PurchasedAccess {
            new_work: true,
            settle_existing: true,
            history: true,
        })
    }

    /// Scripted Inventory purchase guard keyed by `(is_count, id)`;
    /// unscripted items are granted. Records every call.
    #[derive(Clone)]
    enum GuardScript {
        Access(Option<PurchasedAccess>),
        Business(FailureKind, &'static str, &'static str),
    }

    impl GuardScript {
        fn resolve(&self) -> Result<Option<PurchasedAccess>, PgTransactionError<BusinessError>> {
            match self {
                GuardScript::Access(access) => Ok(*access),
                GuardScript::Business(kind, code, message) => {
                    Err(BusinessError::new(*kind, code, message).into())
                }
            }
        }
    }

    #[derive(Default)]
    struct FakeInventoryGuard {
        scripted: std::collections::HashMap<(bool, String), GuardScript>,
        marked: std::collections::HashMap<String, MarkedCountKind>,
        calls: Mutex<Vec<(bool, String)>>,
    }

    impl FakeInventoryGuard {
        fn script(mut self, is_count: bool, id: &str, result: GuardScript) -> Self {
            self.scripted.insert((is_count, id.to_owned()), result);
            self
        }

        fn marked(mut self, id: &str, kind: MarkedCountKind) -> Self {
            self.marked.insert(id.to_owned(), kind);
            self
        }

        fn answer(
            &self,
            is_count: bool,
            id: &str,
        ) -> Result<Option<PurchasedAccess>, PgTransactionError<BusinessError>> {
            self.scripted
                .get(&(is_count, id.to_owned()))
                .cloned()
                .unwrap_or_else(|| GuardScript::Access(granted()))
                .resolve()
        }
    }

    /// Scripted marked-count authority keyed by kind; unscripted
    /// kinds are allowed.
    #[derive(Default)]
    struct FakeMarkedAuthority {
        scripted: std::collections::HashMap<
            MarkedCountKind,
            Result<(), (FailureKind, &'static str, &'static str)>,
        >,
        calls: Mutex<Vec<MarkedCountKind>>,
    }

    impl FakeMarkedAuthority {
        fn deny(
            mut self,
            kind: MarkedCountKind,
            code: &'static str,
            message: &'static str,
        ) -> Self {
            self.scripted
                .insert(kind, Err((FailureKind::Forbidden, code, message)));
            self
        }
    }

    impl MarkedCountAuthorityPort for FakeMarkedAuthority {
        fn require_marked_authority<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            kind: MarkedCountKind,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            self.calls.lock().unwrap().push(kind);
            let result = self.scripted.get(&kind).cloned().unwrap_or(Ok(())).map_err(
                |(failure, code, message)| {
                    PgTransactionError::Business(BusinessError::new(failure, code, message))
                },
            );
            Box::pin(async move { result })
        }
    }

    impl InventoryFlowPurchaseGuard for FakeInventoryGuard {
        fn count_access<'a>(
            &'a self,
            connection: &'a mut PgConnection,
            actor: &'a FlowResolutionActor,
            id: &'a str,
            authority: &'a dyn MarkedCountAuthorityPort,
            now: TimestampMillis,
        ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError> {
            self.calls.lock().unwrap().push((true, id.to_owned()));
            let marked = self.marked.get(id).copied();
            let scripted = self.scripted.clone();
            Box::pin(async move {
                if let Some(kind) = marked {
                    authority
                        .require_marked_authority(connection, actor, kind, now)
                        .await?;
                }
                scripted
                    .get(&(true, id.to_owned()))
                    .cloned()
                    .unwrap_or_else(|| GuardScript::Access(granted()))
                    .resolve()
            })
        }

        fn transfer_access<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError> {
            self.calls.lock().unwrap().push((false, id.to_owned()));
            let result = self.answer(false, id);
            Box::pin(async move { result })
        }
    }

    /// Scripted workforce guard keyed by leave id; unscripted items
    /// are granted.
    #[derive(Default)]
    struct FakeWorkforceGuard {
        scripted: std::collections::HashMap<String, GuardScript>,
        calls: Mutex<Vec<String>>,
    }

    impl FakeWorkforceGuard {
        fn script(mut self, id: &str, result: GuardScript) -> Self {
            self.scripted.insert(id.to_owned(), result);
            self
        }
    }

    impl WorkforceFlowPurchaseGuard for FakeWorkforceGuard {
        fn payroll_access<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError> {
            self.calls.lock().unwrap().push(id.to_owned());
            let result = self
                .scripted
                .get(id)
                .cloned()
                .unwrap_or_else(|| GuardScript::Access(granted()))
                .resolve();
            Box::pin(async move { result })
        }

        fn leave_access<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError> {
            self.calls.lock().unwrap().push(id.to_owned());
            let result = self
                .scripted
                .get(id)
                .cloned()
                .unwrap_or_else(|| GuardScript::Access(granted()))
                .resolve();
            Box::pin(async move { result })
        }
    }

    #[tokio::test]
    async fn pg_inventory_flow_resolver_derivation() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup_flow(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let settle_denied = crate::domain::flow_resolution::PurchasedAccess {
                new_work: true,
                settle_existing: false,
                history: true,
            };
            let guard = FakeInventoryGuard::default()
                .script(
                    true,
                    "count-draft2",
                    GuardScript::Access(Some(settle_denied)),
                )
                .script(
                    true,
                    "count-submitted",
                    GuardScript::Access(Some(settle_denied)),
                )
                .script(
                    true,
                    "count-denied",
                    GuardScript::Business(
                        FailureKind::Forbidden,
                        "PACKAGE_REQUIRED",
                        "Stock counts require the Supply purchase or retained history.",
                    ),
                )
                .script(
                    false,
                    "transfer-x",
                    GuardScript::Business(
                        FailureKind::NotFound,
                        "TRANSFER_NOT_FOUND",
                        "This warehouse movement is unavailable in the current workspace.",
                    ),
                );
            let inventory = PgInventoryFlowResolver::new(guard);
            let combined = PgCombinedFlowResolver::new(PgCombinedFlowResolvers {
                inventory: PgInventoryFlowResolver::new(
                    FakeInventoryGuard::default()
                        .script(
                            true,
                            "count-draft2",
                            GuardScript::Access(Some(settle_denied)),
                        )
                        .script(
                            true,
                            "count-submitted",
                            GuardScript::Access(Some(settle_denied)),
                        )
                        .script(
                            true,
                            "count-denied",
                            GuardScript::Business(
                                FailureKind::Forbidden,
                                "PACKAGE_REQUIRED",
                                "Stock counts require the Supply purchase or retained history.",
                            ),
                        ),
                ),
                leave: PgLeaveFlowResolver::new(FakeWorkforceGuard::default()),
                journal: PgJournalFlowResolver::new(FakeJournalGuard::default()),
                order: PgOrderFlowResolver::new(
                    FakeCommerceGuard::default(),
                    FakeCommerceFacts::default(),
                ),
                invoice: PgInvoiceFlowResolver::new(
                    FakeInvoiceGuard::default(),
                    FakeInvoiceFacts::default(),
                ),
                expense: PgExpenseFlowResolver::new(
                    FakeExpenseGuard::default(),
                    FakeExpenseFacts::default(),
                ),
                payroll: PgPayrollFlowResolver::new(FakeWorkforceGuard::default()),
                request: PgRequestFlowResolver::new(FakeRequestFacts::default()),
            });

            // Draft count: granted guard, owner primary, no block.
            let fact = inventory
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::StockCount,
                    "count-draft",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                fact,
                crate::domain::flow_resolution::ResolvedFlowFact {
                    has_current: true,
                    blocker: None,
                    manage_blocked: false,
                }
            );
            // Draft decoration uses newWork: settle denial does not block.
            let fact = inventory
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::StockCount,
                    "count-draft2",
                    now(),
                )
                .await
                .unwrap();
            assert!(!fact.manage_blocked);
            assert_eq!(fact.blocker, None);
            // Submitted: company-wide target scope pools multiple
            // finance candidates with no selection, and settle denial
            // blocks management through the decoration.
            let fact = inventory
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::StockCount,
                    "count-submitted",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(
                fact.blocker.as_deref(),
                Some(crate::domain::flow_resolution::BLOCKER_SELECT_PRIMARY)
            );
            assert!(fact.manage_blocked);
            // Posted is terminal.
            let fact = inventory
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::StockCount,
                    "count-posted",
                    now(),
                )
                .await
                .unwrap();
            assert!(!fact.has_current);
            assert_eq!(fact.blocker, None);
            // Guard denial propagates as Forbidden at resolver level.
            let error = inventory
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::StockCount,
                    "count-denied",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "PACKAGE_REQUIRED");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            // Transfer submitted pools through the target-branch
            // scope (multiple finance candidates, no selection).
            let fact = inventory
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Transfer,
                    "transfer-submitted",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                fact,
                crate::domain::flow_resolution::ResolvedFlowFact {
                    has_current: true,
                    blocker: Some(
                        crate::domain::flow_resolution::BLOCKER_SELECT_PRIMARY.to_owned()
                    ),
                    manage_blocked: false,
                }
            );
            let fact = inventory
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Transfer,
                    "transfer-draft",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(fact.blocker, None);
            // Guard NotFound propagates at resolver level.
            let error = inventory
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Transfer,
                    "transfer-x",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::NotFound);
                    assert_eq!(error.code, "TRANSFER_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            // Each sibling refuses the other's kinds loudly.
            for (resolver_rejects, kind) in
                [(true, FlowKind::StockCount), (true, FlowKind::Transfer)]
            {
                assert!(resolver_rejects);
                let error = PgUnguardedFlowResolver
                    .resolve_flow_item(
                        &mut transaction,
                        &actor("a-owner"),
                        kind,
                        "count-draft",
                        now(),
                    )
                    .await
                    .unwrap_err();
                match error {
                    PgTransactionError::Business(error) => {
                        assert_eq!(error.code, "FLOW_KIND_NOT_IN_THIS_RESOLVER")
                    }
                    PgTransactionError::Persistence(_) => {
                        panic!("business error must stay business")
                    }
                }
            }
            let error = inventory
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::StaffTask,
                    "task-ready",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "FLOW_KIND_NOT_IN_THIS_RESOLVER")
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Batch alignment through the combined resolver: guard
            // denial and the decoration-blocked fact stay aligned.
            let probe = PgFlowRouting::new(combined);
            let items = vec![
                FlowResolutionRef {
                    flow_kind: "stock_count".into(),
                    id: "count-draft".into(),
                },
                FlowResolutionRef {
                    flow_kind: "stock_count".into(),
                    id: "count-denied".into(),
                },
                FlowResolutionRef {
                    flow_kind: "transfer".into(),
                    id: "transfer-submitted".into(),
                },
                FlowResolutionRef {
                    flow_kind: "stock_count".into(),
                    id: "count-submitted".into(),
                },
                FlowResolutionRef {
                    flow_kind: "staff_task".into(),
                    id: "task-ready".into(),
                },
                FlowResolutionRef {
                    flow_kind: "landed_cost".into(),
                    id: "landed-1".into(),
                },
            ];
            let facts = probe
                .resolve_batch(&mut transaction, &actor("a-owner"), &items, now())
                .await
                .unwrap();
            assert_eq!(
                facts,
                vec![
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: None,
                    }),
                    None,
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: Some(
                            crate::domain::flow_resolution::BLOCKER_SELECT_PRIMARY.into(),
                        ),
                    }),
                    Some(RoutingFlowFact {
                        can_manage: false,
                        has_current: true,
                        blocker: Some(
                            crate::domain::flow_resolution::BLOCKER_SELECT_PRIMARY.into(),
                        ),
                    }),
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: None,
                    }),
                    None,
                ]
            );
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    /// Scripted journal guard keyed by journal id; unscripted
    /// journals pass.
    #[derive(Default)]
    struct FakeJournalGuard {
        scripted: std::collections::HashMap<String, (FailureKind, &'static str, &'static str)>,
        calls: Mutex<Vec<String>>,
    }

    impl FakeJournalGuard {
        fn script(
            mut self,
            id: &str,
            kind: FailureKind,
            code: &'static str,
            message: &'static str,
        ) -> Self {
            self.scripted.insert(id.to_owned(), (kind, code, message));
            self
        }
    }

    impl JournalFlowGuard for FakeJournalGuard {
        fn journal_guard<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, (), BusinessError> {
            self.calls.lock().unwrap().push(id.to_owned());
            let scripted = self.scripted.get(id).cloned();
            Box::pin(async move {
                match scripted {
                    Some((kind, code, message)) => {
                        Err(BusinessError::new(kind, code, message).into())
                    }
                    None => Ok(()),
                }
            })
        }
    }

    /// Scripted Commerce purchase guard keyed by order id;
    /// unscripted orders are granted.
    #[derive(Default)]
    struct FakeCommerceGuard {
        scripted: std::collections::HashMap<String, GuardScript>,
        calls: Mutex<Vec<String>>,
    }

    impl FakeCommerceGuard {
        fn script(mut self, id: &str, result: GuardScript) -> Self {
            self.scripted.insert(id.to_owned(), result);
            self
        }
    }

    impl CommerceFlowPurchaseGuard for FakeCommerceGuard {
        fn order_access<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError> {
            self.calls.lock().unwrap().push(id.to_owned());
            let result = self
                .scripted
                .get(id)
                .cloned()
                .unwrap_or_else(|| GuardScript::Access(granted()))
                .resolve();
            Box::pin(async move { result })
        }
    }

    /// Scripted Commerce facts port keyed by order id; unscripted
    /// orders report no witnesses. `None` scripts mirror the
    /// commerce absent-record arm.
    #[derive(Default)]
    struct FakeCommerceFacts {
        scripted: std::collections::HashMap<String, Option<OrderFlowFacts>>,
    }

    impl FakeCommerceFacts {
        fn script(mut self, id: &str, facts: Option<OrderFlowFacts>) -> Self {
            self.scripted.insert(id.to_owned(), facts);
            self
        }
    }

    impl CommerceOrderFlowFactsPort for FakeCommerceFacts {
        fn order_facts<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Option<OrderFlowFacts>, BusinessError> {
            let facts = self.scripted.get(id).cloned().unwrap_or({
                Some(OrderFlowFacts {
                    has_service_lines: true,
                    fulfillment_pending: false,
                    fulfillment_ready: false,
                    fulfillment_stock_gl: false,
                })
            });
            Box::pin(async move { Ok(facts) })
        }
    }

    /// Scripted legacy-invoice fence keyed by invoice id; unscripted
    /// invoices pass granted.
    #[derive(Default)]
    struct FakeInvoiceGuard {
        scripted: std::collections::HashMap<String, GuardScript>,
        calls: Mutex<Vec<String>>,
    }

    impl FakeInvoiceGuard {
        fn script(mut self, id: &str, result: GuardScript) -> Self {
            self.scripted.insert(id.to_owned(), result);
            self
        }
    }

    impl InvoiceFlowGuard for FakeInvoiceGuard {
        fn invoice_access<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError> {
            self.calls.lock().unwrap().push(id.to_owned());
            let result = self
                .scripted
                .get(id)
                .cloned()
                .unwrap_or_else(|| GuardScript::Access(granted()))
                .resolve();
            Box::pin(async move { result })
        }
    }

    /// Scripted invoice facts port: linked requests by source id,
    /// journal posters by journal id, spending pools by role.
    /// Unscripted reads mirror the owner misses (`None` / empty).
    #[derive(Default)]
    struct FakeInvoiceFacts {
        requests: std::collections::HashMap<String, Option<InvoiceRequestFact>>,
        journal_posted_by: std::collections::HashMap<String, Option<String>>,
        spending: std::collections::HashMap<String, Vec<String>>,
        calls: Mutex<Vec<String>>,
    }

    impl FakeInvoiceFacts {
        fn request(mut self, source_id: &str, fact: Option<InvoiceRequestFact>) -> Self {
            self.requests.insert(source_id.to_owned(), fact);
            self
        }

        fn journal(mut self, journal_id: &str, posted_by: Option<String>) -> Self {
            self.journal_posted_by
                .insert(journal_id.to_owned(), posted_by);
            self
        }

        fn spending(mut self, role: &str, users: Vec<String>) -> Self {
            self.spending.insert(role.to_owned(), users);
            self
        }
    }

    impl InvoiceFlowFactsPort for FakeInvoiceFacts {
        fn invoice_request<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            source_id: Option<&'a str>,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Option<InvoiceRequestFact>, BusinessError> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("request:{}", source_id.unwrap_or("")));
            let fact = self
                .requests
                .get(source_id.unwrap_or(""))
                .cloned()
                .unwrap_or(None);
            Box::pin(async move { Ok(fact) })
        }

        fn invoice_journal_posted_by<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            journal_id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Option<String>, BusinessError> {
            self.calls
                .lock()
                .unwrap()
                .push(format!("journal:{journal_id}"));
            let posted_by = self
                .journal_posted_by
                .get(journal_id)
                .cloned()
                .unwrap_or(None);
            Box::pin(async move { Ok(posted_by) })
        }

        fn invoice_spending_users<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            _branch_id: Option<&'a str>,
            _department_id: Option<&'a str>,
            role: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
            self.calls.lock().unwrap().push(format!("spending:{role}"));
            let users = self.spending.get(role).cloned().unwrap_or_default();
            Box::pin(async move { Ok(users) })
        }
    }

    /// Scripted expense purchase guard keyed by expense id;
    /// unscripted expenses are granted.
    #[derive(Default)]
    struct FakeExpenseGuard {
        scripted: std::collections::HashMap<String, GuardScript>,
        calls: Mutex<Vec<String>>,
    }

    impl FakeExpenseGuard {
        fn script(mut self, id: &str, result: GuardScript) -> Self {
            self.scripted.insert(id.to_owned(), result);
            self
        }
    }

    impl ExpenseFlowGuard for FakeExpenseGuard {
        fn expense_access<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            id: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Option<PurchasedAccess>, BusinessError> {
            self.calls.lock().unwrap().push(id.to_owned());
            let result = self
                .scripted
                .get(id)
                .cloned()
                .unwrap_or_else(|| GuardScript::Access(granted()))
                .resolve();
            Box::pin(async move { result })
        }
    }

    /// Scripted expense route-stack facts port: fresh routes and
    /// pool candidates keyed by record id / ordinal, spending pools
    /// by role.
    #[derive(Default)]
    struct FakeExpenseFacts {
        routes: std::collections::HashMap<String, ExpenseRouteFact>,
        pools: std::collections::HashMap<(String, i64), Vec<String>>,
        spending: std::collections::HashMap<String, Vec<String>>,
    }

    impl FakeExpenseFacts {
        fn route(mut self, id: &str, fact: ExpenseRouteFact) -> Self {
            self.routes.insert(id.to_owned(), fact);
            self
        }
        fn pool(mut self, id: &str, ordinal: i64, users: Vec<String>) -> Self {
            self.pools.insert((id.to_owned(), ordinal), users);
            self
        }
    }

    impl ExpenseFlowFactsPort for FakeExpenseFacts {
        fn expense_route<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            input: &'a ExpenseRouteInput<'a>,
        ) -> PgWorkFuture<'a, ExpenseRouteFact, BusinessError> {
            let fact = self
                .routes
                .get(input.owner_user_id)
                .cloned()
                .unwrap_or_default();
            Box::pin(async move { Ok(fact) })
        }

        fn expense_pool_candidates<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            record_id: &'a str,
            ordinal: i64,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
            let users = self
                .pools
                .get(&(record_id.to_owned(), ordinal))
                .cloned()
                .unwrap_or_default();
            Box::pin(async move { Ok(users) })
        }

        fn expense_spending_users<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            _branch: Option<&'a str>,
            _department: Option<&'a str>,
            role: &'a str,
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
            let users = self.spending.get(role).cloned().unwrap_or_default();
            Box::pin(async move { Ok(users) })
        }
    }

    /// Scripted request facts port: fresh purchase routes keyed by
    /// excluded[0], one department route, step pools keyed by stage.
    #[derive(Default)]
    struct FakeRequestFacts {
        purchase: std::collections::HashMap<
            String,
            Result<ExpenseRouteFact, (FailureKind, &'static str, &'static str)>,
        >,
        department: ExpenseRouteFact,
        pools: std::collections::HashMap<String, Vec<String>>,
        calls: Mutex<Vec<String>>,
    }

    impl FakeRequestFacts {
        fn purchase(mut self, excluded0: &str, fact: ExpenseRouteFact) -> Self {
            self.purchase.insert(excluded0.to_owned(), Ok(fact));
            self
        }
        fn purchase_denied(mut self, excluded0: &str) -> Self {
            self.purchase.insert(
                excluded0.to_owned(),
                Err((
                    FailureKind::Forbidden,
                    "PACKAGE_REQUIRED",
                    "This package does not permit the requested work.",
                )),
            );
            self
        }
        fn department(mut self, fact: ExpenseRouteFact) -> Self {
            self.department = fact;
            self
        }
        fn pool(mut self, stage: &str, users: Vec<String>) -> Self {
            self.pools.insert(stage.to_owned(), users);
            self
        }
    }

    impl RequestFlowFactsPort for FakeRequestFacts {
        fn request_purchase_route<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            _company: &'a str,
            _owner: &'a str,
            excluded: &'a [&'a str],
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, ExpenseRouteFact, BusinessError> {
            self.calls.lock().unwrap().push("purchase".into());
            let key = excluded.first().copied().unwrap_or_default().to_owned();
            let result = match self.purchase.get(&key) {
                Some(Ok(fact)) => Ok(fact.clone()),
                Some(Err((kind, code, message))) => Err(BusinessError::new(*kind, code, message)),
                None => Ok(ExpenseRouteFact::default()),
            };
            Box::pin(async move { result.map_err(PgTransactionError::from) })
        }

        fn request_department_route<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            _company: &'a str,
            _owner: &'a str,
            _excluded: &'a [&'a str],
            _now: TimestampMillis,
        ) -> PgWorkFuture<'a, ExpenseRouteFact, BusinessError> {
            self.calls.lock().unwrap().push("department".into());
            let fact = self.department.clone();
            Box::pin(async move { Ok(fact) })
        }

        fn request_spending_step_candidates<'a>(
            &'a self,
            _connection: &'a mut PgConnection,
            _actor: &'a FlowResolutionActor,
            input: &'a RequestSpendingStepInput<'a>,
        ) -> PgWorkFuture<'a, Vec<String>, BusinessError> {
            let step = input.step;
            self.calls.lock().unwrap().push(format!(
                "candidates:{}",
                step.stage.as_deref().unwrap_or("")
            ));
            let users = step
                .stage
                .as_deref()
                .and_then(|stage| self.pools.get(stage))
                .cloned()
                .unwrap_or_default();
            Box::pin(async move { Ok(users) })
        }
    }

    #[tokio::test]
    async fn pg_leave_flow_resolver_derivation() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup_flow(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let settle_denied = crate::domain::flow_resolution::PurchasedAccess {
                new_work: true,
                settle_existing: false,
                history: true,
            };
            let guard = FakeWorkforceGuard::default()
                .script(
                    "leave-denied",
                    GuardScript::Business(
                        FailureKind::Forbidden,
                        "PACKAGE_REQUIRED",
                        "This package does not permit the requested work.",
                    ),
                )
                .script("leave-decorated", GuardScript::Access(Some(settle_denied)));
            let leave = PgLeaveFlowResolver::new(guard);
            let combined = PgCombinedFlowResolver::new(PgCombinedFlowResolvers {
                inventory: PgInventoryFlowResolver::new(FakeInventoryGuard::default()),
                leave: PgLeaveFlowResolver::new(
                    FakeWorkforceGuard::default()
                        .script(
                            "leave-denied",
                            GuardScript::Business(
                                FailureKind::Forbidden,
                                "PACKAGE_REQUIRED",
                                "This package does not permit the requested work.",
                            ),
                        )
                        .script("leave-decorated", GuardScript::Access(Some(settle_denied))),
                ),
                journal: PgJournalFlowResolver::new(FakeJournalGuard::default()),
                order: PgOrderFlowResolver::new(
                    FakeCommerceGuard::default(),
                    FakeCommerceFacts::default(),
                ),
                invoice: PgInvoiceFlowResolver::new(
                    FakeInvoiceGuard::default(),
                    FakeInvoiceFacts::default(),
                ),
                expense: PgExpenseFlowResolver::new(
                    FakeExpenseGuard::default(),
                    FakeExpenseFacts::default(),
                ),
                payroll: PgPayrollFlowResolver::new(FakeWorkforceGuard::default()),
                request: PgRequestFlowResolver::new(FakeRequestFacts::default()),
            });

            // Route-derived steps: owner -> mgr (named) -> prep (hr).
            let fact = leave
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Leave,
                    "leave-pending",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                fact,
                crate::domain::flow_resolution::ResolvedFlowFact {
                    has_current: true,
                    blocker: None,
                    manage_blocked: false,
                }
            );
            // Approved is terminal; rejected remaps to the draft step.
            let fact = leave
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Leave,
                    "leave-approved",
                    now(),
                )
                .await
                .unwrap();
            assert!(!fact.has_current);
            assert_eq!(fact.blocker, None);
            let fact = leave
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Leave,
                    "leave-rejected",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(fact.blocker, None);
            // Saved instance steps win: the fin-user requester has no
            // manager, so deriving a route would fail MANAGER_REQUIRED.
            let fact = leave
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Leave,
                    "leave-instance",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                fact,
                crate::domain::flow_resolution::ResolvedFlowFact {
                    has_current: true,
                    blocker: None,
                    manage_blocked: false,
                }
            );
            // Authoritative selection (leave): the saved approval
            // step's approver (preferred) beats the saved route
            // primary (prep-user, not a candidate here) — a saved-first
            // selection would resolve the ineligible-primary blocker.
            let fact = leave
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Leave,
                    "leave-saved-primary",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                fact,
                crate::domain::flow_resolution::ResolvedFlowFact {
                    has_current: true,
                    blocker: None,
                    manage_blocked: false,
                }
            );
            let enriched = leave
                .resolve_enriched_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Leave,
                    "leave-saved-primary",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                enriched
                    .current_primary
                    .as_ref()
                    .map(|p| p.user_id.as_str()),
                Some("mgr-user")
            );
            assert!(
                enriched
                    .step_primary_user_ids
                    .iter()
                    .any(|id| id == "mgr-user")
            );
            assert!(
                !enriched
                    .step_primary_user_ids
                    .iter()
                    .any(|id| id == "prep-user")
            );
            // Persisted instance blocked_reason (legacy-init route
            // reason) surfaces verbatim, ahead of any fresh-route fact.
            let enriched = leave
                .resolve_enriched_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Leave,
                    "leave-blocked-instance",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                enriched.route_blocked_reason.as_deref(),
                Some("Ask HR to set your reporting manager.")
            );
            assert_eq!(enriched.blocker, None);
            // No manager and not top-level: route failure propagates.
            let error = leave
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Leave,
                    "leave-no-manager",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Conflict);
                    assert_eq!(error.code, "MANAGER_REQUIRED");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            let error = leave
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Leave,
                    "leave-stepless",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Unavailable);
                    assert_eq!(error.code, "FLOW_DOCUMENT_INVALID");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            let fact = leave
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Leave,
                    "leave-approved-stepless",
                    now(),
                )
                .await
                .unwrap();
            assert!(!fact.has_current);
            assert_eq!(fact.blocker, None);
            let enriched = leave
                .resolve_enriched_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Leave,
                    "leave-blocked-stepless",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                enriched.route_blocked_reason.as_deref(),
                Some("Ask HR to set your reporting manager.")
            );
            // Guard denial propagates as Forbidden at resolver level.
            let error = leave
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Leave,
                    "leave-denied",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "PACKAGE_REQUIRED");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            // Decoration: settle denial blocks management only.
            let fact = leave
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Leave,
                    "leave-decorated",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(fact.blocker, None);
            assert!(fact.manage_blocked);
            // Unknown leave record is the document 404.
            let error = leave
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Leave,
                    "leave-missing",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "FLOW_NOT_FOUND")
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            // Sibling resolvers refuse leave loudly.
            let error = PgUnguardedFlowResolver
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Leave,
                    "leave-pending",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "FLOW_KIND_NOT_IN_THIS_RESOLVER")
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Batch alignment through the combined resolver.
            let probe = PgFlowRouting::new(combined);
            let items = vec![
                FlowResolutionRef {
                    flow_kind: "leave".into(),
                    id: "leave-pending".into(),
                },
                FlowResolutionRef {
                    flow_kind: "leave".into(),
                    id: "leave-denied".into(),
                },
                FlowResolutionRef {
                    flow_kind: "leave".into(),
                    id: "leave-decorated".into(),
                },
                FlowResolutionRef {
                    flow_kind: "staff_task".into(),
                    id: "task-ready".into(),
                },
                FlowResolutionRef {
                    flow_kind: "landed_cost".into(),
                    id: "landed-1".into(),
                },
            ];
            let facts = probe
                .resolve_batch(&mut transaction, &actor("a-owner"), &items, now())
                .await
                .unwrap();
            assert_eq!(
                facts,
                vec![
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: None,
                    }),
                    None,
                    Some(RoutingFlowFact {
                        can_manage: false,
                        has_current: true,
                        blocker: None,
                    }),
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: None,
                    }),
                    None,
                ]
            );
            // Expense now resolves through the combined dispatch: a
            // missing expense is the per-item FLOW_NOT_FOUND skip.
            let items = vec![FlowResolutionRef {
                flow_kind: "expense".into(),
                id: "exp-1".into(),
            }];
            let facts = probe
                .resolve_batch(&mut transaction, &actor("a-owner"), &items, now())
                .await
                .unwrap();
            assert_eq!(facts, vec![None]);
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn pg_journal_flow_resolver_derivation() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup_flow(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let guard = FakeJournalGuard::default().script(
                "journal-field",
                FailureKind::Unavailable,
                "NATIVE_FIELD_JOURNAL_FLOW_REQUIRED",
                "Use the native Field journal workflow.",
            );
            let journal = PgJournalFlowResolver::new(guard);
            let combined = PgCombinedFlowResolver::new(PgCombinedFlowResolvers {
                inventory: PgInventoryFlowResolver::new(FakeInventoryGuard::default()),
                leave: PgLeaveFlowResolver::new(FakeWorkforceGuard::default()),
                journal: PgJournalFlowResolver::new(FakeJournalGuard::default().script(
                    "journal-field",
                    FailureKind::Unavailable,
                    "NATIVE_FIELD_JOURNAL_FLOW_REQUIRED",
                    "Use the native Field journal workflow.",
                )),
                order: PgOrderFlowResolver::new(
                    FakeCommerceGuard::default(),
                    FakeCommerceFacts::default(),
                ),
                invoice: PgInvoiceFlowResolver::new(
                    FakeInvoiceGuard::default(),
                    FakeInvoiceFacts::default(),
                ),
                expense: PgExpenseFlowResolver::new(
                    FakeExpenseGuard::default(),
                    FakeExpenseFacts::default(),
                ),
                payroll: PgPayrollFlowResolver::new(FakeWorkforceGuard::default()),
                request: PgRequestFlowResolver::new(FakeRequestFacts::default()),
            });

            // Manual journal: two finance candidates, no saved
            // primary -> select-primary blocker.
            let fact = journal
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Journal,
                    "journal-manual",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(
                fact.blocker.as_deref(),
                Some(crate::domain::flow_resolution::BLOCKER_SELECT_PRIMARY)
            );
            assert!(!fact.manage_blocked);
            // Delivery journal: the linked order's saved stock-GL
            // primary (fin3-user) is preferred into the draft step.
            let fact = journal
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Journal,
                    "journal-delivery",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                fact,
                crate::domain::flow_resolution::ResolvedFlowFact {
                    has_current: true,
                    blocker: None,
                    manage_blocked: false,
                }
            );
            // Authoritative selection (journal): the linked order's
            // stock-GL primary (preferred, fin3-user) beats the
            // journal's saved route primary (fin-user) — pin both
            // the routing fact and the enriched primary.
            let enriched = journal
                .resolve_enriched_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Journal,
                    "journal-delivery",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                enriched
                    .current_primary
                    .as_ref()
                    .map(|p| p.user_id.as_str()),
                Some("fin3-user")
            );
            // in_review remaps to the draft step; posted is terminal.
            let fact = journal
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Journal,
                    "journal-review",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(
                fact.blocker.as_deref(),
                Some(crate::domain::flow_resolution::BLOCKER_SELECT_PRIMARY)
            );
            let fact = journal
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Journal,
                    "journal-posted",
                    now(),
                )
                .await
                .unwrap();
            assert!(!fact.has_current);
            assert_eq!(fact.blocker, None);
            // Legacy fence refusal is Unavailable (whole-read failure).
            let error = journal
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Journal,
                    "journal-field",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Unavailable);
                    assert_eq!(error.code, "NATIVE_FIELD_JOURNAL_FLOW_REQUIRED");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            // Missing journal is the document 404 after the fence passes.
            let error = journal
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Journal,
                    "journal-missing",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "FLOW_NOT_FOUND")
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            // Sibling resolvers refuse journal loudly.
            let error = PgUnguardedFlowResolver
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Journal,
                    "journal-manual",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "FLOW_KIND_NOT_IN_THIS_RESOLVER")
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Batch alignment through the combined resolver.
            let probe = PgFlowRouting::new(combined);
            let items = vec![
                FlowResolutionRef {
                    flow_kind: "journal".into(),
                    id: "journal-delivery".into(),
                },
                FlowResolutionRef {
                    flow_kind: "journal".into(),
                    id: "journal-manual".into(),
                },
                FlowResolutionRef {
                    flow_kind: "leave".into(),
                    id: "leave-pending".into(),
                },
                FlowResolutionRef {
                    flow_kind: "landed_cost".into(),
                    id: "landed-1".into(),
                },
            ];
            let facts = probe
                .resolve_batch(&mut transaction, &actor("a-owner"), &items, now())
                .await
                .unwrap();
            assert_eq!(
                facts,
                vec![
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: None,
                    }),
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: Some(
                            crate::domain::flow_resolution::BLOCKER_SELECT_PRIMARY.into()
                        ),
                    }),
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: None,
                    }),
                    None,
                ]
            );
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn pg_invoice_flow_resolver_derivation() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup_flow(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let make_invoice = || {
                PgInvoiceFlowResolver::new(
                    FakeInvoiceGuard::default()
                        .script(
                            "invoice-field",
                            GuardScript::Business(
                                FailureKind::Unavailable,
                                "NATIVE_SERVICE_INVOICE_FLOW_REQUIRED",
                                "Use the native Field invoice workflow.",
                            ),
                        )
                        .script(
                            "invoice-draft",
                            GuardScript::Access(Some(PurchasedAccess {
                                new_work: false,
                                settle_existing: false,
                                history: false,
                            })),
                        ),
                    FakeInvoiceFacts::default()
                        .request(
                            "ful-strict",
                            Some(InvoiceRequestFact {
                                requester_user_id: "req-user".into(),
                                created_by: "req-creator".into(),
                                approval_json: Some(
                                    "{\"route\":{\"steps\":[{\"snapshot\":{\"spendingPolicy\":1}}]},\
                                     \"decisions\":[{\"userId\":\"mgr-user\"}]}"
                                        .to_owned(),
                                ),
                            }),
                        )
                        .journal("journal-review", Some("mgr-user".into()))
                        .spending(
                            "finance_approver",
                            vec![
                                "creator-user".to_owned(),
                                "req-user".to_owned(),
                                "req-creator".to_owned(),
                                "fin2-user".to_owned(),
                            ],
                        ),
                )
            };
            let invoice = make_invoice();
            let combined = PgCombinedFlowResolver::new(PgCombinedFlowResolvers {
                inventory: PgInventoryFlowResolver::new(FakeInventoryGuard::default()),
                leave: PgLeaveFlowResolver::new(FakeWorkforceGuard::default()),
                journal: PgJournalFlowResolver::new(FakeJournalGuard::default()),
                order: PgOrderFlowResolver::new(
                    FakeCommerceGuard::default(),
                    FakeCommerceFacts::default(),
                ),
                invoice: make_invoice(),
                expense: PgExpenseFlowResolver::new(
                    FakeExpenseGuard::default(),
                    FakeExpenseFacts::default(),
                ),
                payroll: PgPayrollFlowResolver::new(FakeWorkforceGuard::default()),
                request: PgRequestFlowResolver::new(FakeRequestFacts::default()),
            });

            // Non-strict draft: independent finance pool has two
            // candidates and no selection; a fully denied access fact
            // never blocks management (no invoice decoration).
            let fact = invoice
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Invoice,
                    "invoice-draft",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(
                fact.blocker.as_deref(),
                Some(crate::domain::flow_resolution::BLOCKER_SELECT_PRIMARY)
            );
            assert!(!fact.manage_blocked);
            // in_review remaps to the draft step.
            let fact = invoice
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Invoice,
                    "invoice-review",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(
                fact.blocker.as_deref(),
                Some(crate::domain::flow_resolution::BLOCKER_SELECT_PRIMARY)
            );
            // partially_paid remaps to the posted step; the sole
            // treasury candidate resolves it.
            let fact = invoice
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Invoice,
                    "invoice-partial",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                fact,
                crate::domain::flow_resolution::ResolvedFlowFact {
                    has_current: true,
                    blocker: None,
                    manage_blocked: false,
                }
            );
            // The linked journal's poster is an excluded payer.
            let fact = invoice
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Invoice,
                    "invoice-journal-excluded",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(
                fact.blocker.as_deref(),
                Some(crate::domain::flow_resolution::BLOCKER_NO_ELIGIBLE)
            );
            // Strict snapshot: spending pool is consulted and the
            // saved decision maker is excluded from payers, leaving
            // the posted step empty.
            let fact = invoice
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Invoice,
                    "invoice-strict",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(
                fact.blocker.as_deref(),
                Some(crate::domain::flow_resolution::BLOCKER_NO_ELIGIBLE)
            );
            assert!(
                invoice
                    .facts()
                    .calls
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|call| call == "request:ful-strict")
            );
            assert!(
                invoice
                    .facts()
                    .calls
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|call| call == "spending:finance_approver")
            );
            // Payable always pools through spendingUsers: the empty
            // scripted treasury pool leaves no eligible payer where
            // the role pool would have resolved mgr-user.
            let fact = invoice
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Invoice,
                    "invoice-payable",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(
                fact.blocker.as_deref(),
                Some(crate::domain::flow_resolution::BLOCKER_NO_ELIGIBLE)
            );
            assert!(
                invoice
                    .facts()
                    .calls
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|call| call == "spending:treasury")
            );
            // Posted with a balance is current; paid, voided and
            // posted-with-zero-outstanding are terminal.
            let fact = invoice
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Invoice,
                    "invoice-posted-open",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(fact.blocker, None);
            for id in ["invoice-paid", "invoice-voided", "invoice-posted-zero"] {
                let fact = invoice
                    .resolve_flow_item(
                        &mut transaction,
                        &actor("a-owner"),
                        FlowKind::Invoice,
                        id,
                        now(),
                    )
                    .await
                    .unwrap();
                assert!(!fact.has_current, "{id}");
                assert_eq!(fact.blocker, None, "{id}");
            }
            // Legacy fence refusal is Unavailable (503-class, fails
            // the batch); a missing invoice is the document 404.
            let error = invoice
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Invoice,
                    "invoice-field",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Unavailable);
                    assert_eq!(error.code, "NATIVE_SERVICE_INVOICE_FLOW_REQUIRED");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            let error = invoice
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Invoice,
                    "invoice-missing",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::NotFound);
                    assert_eq!(error.code, "FLOW_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            // Sibling resolvers refuse invoice loudly.
            for error in [
                PgUnguardedFlowResolver
                    .resolve_flow_item(
                        &mut transaction,
                        &actor("a-owner"),
                        FlowKind::Invoice,
                        "invoice-draft",
                        now(),
                    )
                    .await
                    .unwrap_err(),
                invoice
                    .resolve_flow_item(
                        &mut transaction,
                        &actor("a-owner"),
                        FlowKind::Order,
                        "order-1",
                        now(),
                    )
                    .await
                    .unwrap_err(),
            ] {
                match error {
                    PgTransactionError::Business(error) => {
                        assert_eq!(error.code, "FLOW_KIND_NOT_IN_THIS_RESOLVER")
                    }
                    PgTransactionError::Persistence(_) => {
                        panic!("business error must stay business")
                    }
                }
            }

            // Batch alignment through the combined resolver: the
            // missing invoice and unknown kind skip, facts align.
            let probe = PgFlowRouting::new(combined);
            let items = vec![
                FlowResolutionRef {
                    flow_kind: "invoice".into(),
                    id: "invoice-review".into(),
                },
                FlowResolutionRef {
                    flow_kind: "invoice".into(),
                    id: "invoice-missing".into(),
                },
                FlowResolutionRef {
                    flow_kind: "invoice".into(),
                    id: "invoice-partial".into(),
                },
                FlowResolutionRef {
                    flow_kind: "landed_cost".into(),
                    id: "landed-1".into(),
                },
            ];
            let facts = probe
                .resolve_batch(&mut transaction, &actor("a-owner"), &items, now())
                .await
                .unwrap();
            assert_eq!(
                facts,
                vec![
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: Some(
                            crate::domain::flow_resolution::BLOCKER_SELECT_PRIMARY.into()
                        ),
                    }),
                    None,
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: None,
                    }),
                    None,
                ]
            );
            // The fence refusal fails the whole batch unchanged.
            let items = vec![
                FlowResolutionRef {
                    flow_kind: "invoice".into(),
                    id: "invoice-draft".into(),
                },
                FlowResolutionRef {
                    flow_kind: "invoice".into(),
                    id: "invoice-field".into(),
                },
            ];
            let error = probe
                .resolve_batch(&mut transaction, &actor("a-owner"), &items, now())
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Unavailable);
                    assert_eq!(error.code, "NATIVE_SERVICE_INVOICE_FLOW_REQUIRED");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn pg_order_flow_resolver_derivation() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup_flow(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let facts = |facts: OrderFlowFacts| Some(facts);
            let make_guard = || {
                FakeCommerceGuard::default()
                    .script(
                        "order-denied",
                        GuardScript::Business(
                            FailureKind::Forbidden,
                            "PACKAGE_REQUIRED",
                            "This package does not permit the requested work.",
                        ),
                    )
                    .script(
                        "order-draft",
                        GuardScript::Access(Some(PurchasedAccess {
                            new_work: false,
                            settle_existing: true,
                            history: true,
                        })),
                    )
                    .script(
                        "order-quote",
                        GuardScript::Access(Some(PurchasedAccess {
                            new_work: true,
                            settle_existing: false,
                            history: true,
                        })),
                    )
            };
            let make_facts = || {
                FakeCommerceFacts::default()
                    .script(
                        "order-fsg",
                        facts(OrderFlowFacts {
                            has_service_lines: true,
                            fulfillment_pending: true,
                            fulfillment_ready: false,
                            fulfillment_stock_gl: true,
                        }),
                    )
                    .script(
                        "order-inv",
                        facts(OrderFlowFacts {
                            has_service_lines: true,
                            fulfillment_pending: true,
                            fulfillment_ready: false,
                            fulfillment_stock_gl: false,
                        }),
                    )
                    .script(
                        "order-plain",
                        facts(OrderFlowFacts {
                            has_service_lines: false,
                            fulfillment_pending: false,
                            fulfillment_ready: false,
                            fulfillment_stock_gl: false,
                        }),
                    )
                    .script("order-nofacts", None)
            };
            let order = PgOrderFlowResolver::new(make_guard(), make_facts());
            let combined = PgCombinedFlowResolver::new(PgCombinedFlowResolvers {
                inventory: PgInventoryFlowResolver::new(FakeInventoryGuard::default()),
                leave: PgLeaveFlowResolver::new(FakeWorkforceGuard::default()),
                journal: PgJournalFlowResolver::new(FakeJournalGuard::default()),
                order: PgOrderFlowResolver::new(make_guard(), make_facts()),
                invoice: PgInvoiceFlowResolver::new(
                    FakeInvoiceGuard::default(),
                    FakeInvoiceFacts::default(),
                ),
                expense: PgExpenseFlowResolver::new(
                    FakeExpenseGuard::default(),
                    FakeExpenseFacts::default(),
                ),
                payroll: PgPayrollFlowResolver::new(FakeWorkforceGuard::default()),
                request: PgRequestFlowResolver::new(FakeRequestFacts::default()),
            });

            // Fulfilled + stock-GL witness remaps to stock_gl.
            let fact = order
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Order,
                    "order-fsg",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(
                fact.blocker.as_deref(),
                Some(crate::domain::flow_resolution::BLOCKER_SELECT_PRIMARY)
            );
            // Fulfilled + pending (not ready): invoicing step with the
            // retained supplier-matching definition blocker.
            let fact = order
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Order,
                    "order-inv",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(
                fact.blocker.as_deref(),
                Some("Supplier invoice matching requires independent review or supplier correction before AP preparation.")
            );
            // Fulfilled with no witnesses and converted are terminal.
            for id in ["order-plain", "order-converted"] {
                let fact = order
                    .resolve_flow_item(
                        &mut transaction,
                        &actor("a-owner"),
                        FlowKind::Order,
                        id,
                        now(),
                    )
                    .await
                    .unwrap();
                assert!(!fact.has_current, "{id}");
                assert_eq!(fact.blocker, None, "{id}");
            }
            // Partially fulfilled remaps to confirmed (empty pool).
            let fact = order
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Order,
                    "order-partial",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(
                fact.blocker.as_deref(),
                Some(crate::domain::flow_resolution::BLOCKER_NO_ELIGIBLE)
            );
            // Decoration: draft needs newWork (denied here); a
            // confirmed quote uses newWork (granted here).
            let fact = order
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Order,
                    "order-draft",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.manage_blocked);
            assert_eq!(fact.blocker, None);
            let fact = order
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Order,
                    "order-quote",
                    now(),
                )
                .await
                .unwrap();
            assert!(!fact.manage_blocked);
            // Guard denial propagates Forbidden at resolver level;
            // absent facts resolve as FLOW_NOT_FOUND.
            let error = order
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Order,
                    "order-denied",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "PACKAGE_REQUIRED");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            let error = order
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Order,
                    "order-nofacts",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::NotFound);
                    assert_eq!(error.code, "FLOW_NOT_FOUND");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            // Sibling resolvers refuse order loudly.
            let error = PgUnguardedFlowResolver
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Order,
                    "order-fsg",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "FLOW_KIND_NOT_IN_THIS_RESOLVER")
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Batch alignment through the combined resolver.
            let probe = PgFlowRouting::new(combined);
            let items = vec![
                FlowResolutionRef {
                    flow_kind: "order".into(),
                    id: "order-fsg".into(),
                },
                FlowResolutionRef {
                    flow_kind: "order".into(),
                    id: "order-denied".into(),
                },
                FlowResolutionRef {
                    flow_kind: "order".into(),
                    id: "order-draft".into(),
                },
                FlowResolutionRef {
                    flow_kind: "journal".into(),
                    id: "journal-manual".into(),
                },
                FlowResolutionRef {
                    flow_kind: "landed_cost".into(),
                    id: "landed-1".into(),
                },
            ];
            let facts = probe
                .resolve_batch(&mut transaction, &actor("a-owner"), &items, now())
                .await
                .unwrap();
            assert_eq!(
                facts,
                vec![
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: Some(
                            crate::domain::flow_resolution::BLOCKER_SELECT_PRIMARY.into()
                        ),
                    }),
                    None,
                    Some(RoutingFlowFact {
                        can_manage: false,
                        has_current: true,
                        blocker: None,
                    }),
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: Some(
                            crate::domain::flow_resolution::BLOCKER_SELECT_PRIMARY.into()
                        ),
                    }),
                    None,
                ]
            );
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn pg_order_flow_resolver_steps_expose_invoicing_primary() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup_flow(&pool).await;
            // A finance-preparer pool member for the invoicing step.
            sqlx::raw_sql(
                "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES \
                 ('*','prep-fin-role','Finance Preparer',true,1,'active');\
                 INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES \
                 ('*','prep-fin-role',1,'[\"workflow.finance_preparer\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);\
                 INSERT INTO assignments(id,user_id,role,modules_json,company_id,branch_id,valid_from,valid_until,revoked_at,version,scope_kind,scope_node_id,parent_id,source,source_id) VALUES \
                 ('a-prep-fin','prep-user','prep-fin-role','[]','company',NULL,0,9000000000000,NULL,1,'holding',NULL,NULL,'manual',NULL)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            // Remove the seeded finance_approver pool member so the
            // preparer is the invoicing step's single candidate.
            sqlx::query("DELETE FROM assignments WHERE id IN ('a-fin','a-fin2','a-fin3')")
                .execute(&mut *transaction)
                .await
                .unwrap();
            let guard = FakeCommerceGuard::default().script(
                "order-denied",
                GuardScript::Business(
                    FailureKind::Forbidden,
                    "PACKAGE_REQUIRED",
                    "This package does not permit the requested work.",
                ),
            );
            let facts = FakeCommerceFacts::default().script(
                "order-inv",
                Some(OrderFlowFacts {
                    has_service_lines: true,
                    fulfillment_pending: true,
                    fulfillment_ready: false,
                    fulfillment_stock_gl: false,
                }),
            );
            let order = PgOrderFlowResolver::new(guard, facts);

            // Invoicing step: selected preparer primary + display
            // name, supplier-matching definition blocker preserved.
            let steps = order
                .resolve_order_steps(&mut transaction, &actor("a-owner"), "order-inv", now())
                .await
                .unwrap()
                .expect("order steps");
            let invoicing = steps
                .iter()
                .find(|step| step.key == "invoicing")
                .expect("invoicing step");
            assert_eq!(invoicing.primary_user_id.as_deref(), Some("prep-user"));
            assert_eq!(invoicing.primary_name.as_deref(), Some("Prep User"));
            assert_eq!(
                invoicing.blocker.as_deref(),
                Some("Supplier invoice matching requires independent review or supplier correction before AP preparation.")
            );

            // Non-candidate saved primary resolves to null (retained
            // FlowStep.primary rule): a saved route primary naming
            // mgr-user (known staff, not an invoicing candidate)
            // yields no primary and no display name, while the
            // definition blocker is preserved.
            sqlx::query(
                "INSERT INTO flow_routes(company_id,kind,record_id,version,defaults_revision,steps_json,created_at) VALUES \
                 ('company','order','order-inv',1,0,'{\"invoicing\":{\"primaryUserId\":\"mgr-user\",\"teamName\":\"Company\",\"defaultRevision\":0}}',1)",
            )
            .execute(&mut *transaction)
            .await
            .unwrap();
            let steps = order
                .resolve_order_steps(&mut transaction, &actor("a-owner"), "order-inv", now())
                .await
                .unwrap()
                .expect("order steps");
            let invoicing = steps
                .iter()
                .find(|step| step.key == "invoicing")
                .expect("invoicing step");
            assert_eq!(invoicing.primary_user_id, None);
            assert_eq!(invoicing.primary_name, None);
            assert_eq!(
                invoicing.blocker.as_deref(),
                Some("Supplier invoice matching requires independent review or supplier correction before AP preparation.")
            );

            // Absent order resolves to None, not an error.
            assert!(
                order
                    .resolve_order_steps(&mut transaction, &actor("a-owner"), "order-missing", now())
                    .await
                    .unwrap()
                    .is_none()
            );
            // Guard refusal propagates identically to resolve_flow_item.
            let error = order
                .resolve_order_steps(&mut transaction, &actor("a-owner"), "order-denied", now())
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "PACKAGE_REQUIRED");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn pg_expense_flow_resolver_derivation() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup_flow(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let make_guard = || {
                FakeExpenseGuard::default()
                    .script(
                        "exp-denied",
                        GuardScript::Business(
                            FailureKind::Forbidden,
                            "PACKAGE_REQUIRED",
                            "This package does not permit the requested work.",
                        ),
                    )
                    .script(
                        "exp-decorated",
                        GuardScript::Access(Some(PurchasedAccess {
                            new_work: true,
                            settle_existing: false,
                            history: true,
                        })),
                    )
            };
            let make_facts = || {
                let step = |stage: &str, user: &str, candidates: Vec<&str>, policy: bool| {
                    crate::domain::flow_resolution::ExpenseRouteStepFact {
                        required_role: None,
                        user_id: user.into(),
                        authority: "named".into(),
                        candidate_user_ids: candidates.into_iter().map(str::to_owned).collect(),
                        stage: Some(stage.into()),
                        snapshot_department_policy: policy,
                    }
                };
                FakeExpenseFacts::default()
                    .route(
                        "owner-user",
                        crate::domain::flow_resolution::ExpenseRouteFact {
                            steps: vec![
                                step("department_approval", "mgr-user", vec!["mgr-user"], true),
                                step("accounts_review", "prep-user", vec!["prep-user"], false),
                                step(
                                    "accounts_approval",
                                    "fin2-user",
                                    vec!["fin2-user", "fin3-user"],
                                    false,
                                ),
                            ],
                            blocked_reason: None,
                        },
                    )
                    .pool("exp-pool", 1, vec!["prep-user".into()])
            };
            let expense = PgExpenseFlowResolver::new(make_guard(), make_facts());
            let combined = PgCombinedFlowResolver::new(PgCombinedFlowResolvers {
                inventory: PgInventoryFlowResolver::new(FakeInventoryGuard::default()),
                leave: PgLeaveFlowResolver::new(FakeWorkforceGuard::default()),
                journal: PgJournalFlowResolver::new(FakeJournalGuard::default()),
                order: PgOrderFlowResolver::new(
                    FakeCommerceGuard::default(),
                    FakeCommerceFacts::default(),
                ),
                invoice: PgInvoiceFlowResolver::new(
                    FakeInvoiceGuard::default(),
                    FakeInvoiceFacts::default(),
                ),
                expense: PgExpenseFlowResolver::new(make_guard(), make_facts()),
                payroll: PgPayrollFlowResolver::new(FakeWorkforceGuard::default()),
                request: PgRequestFlowResolver::new(FakeRequestFacts::default()),
            });

            // Fresh route policy department (v1 in_review remap).
            let fact = expense
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Expense,
                    "exp-pending",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                fact,
                crate::domain::flow_resolution::ResolvedFlowFact {
                    has_current: true,
                    blocker: None,
                    manage_blocked: false,
                }
            );
            // Enriched v3: expense `flow.state` is the row status
            // (in_review), never the workflow_stage (draft).
            let enriched = expense
                .resolve_enriched_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Expense,
                    "exp-pending",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(enriched.state.as_deref(), Some("in_review"));
            assert!(enriched.has_current && enriched.current_key.is_some());
            // Route blockedReason is distinct from the view blocker:
            // a fresh route carrying steps AND a blocked reason
            // surfaces the reason here while the view stays unblocked.
            assert_eq!(enriched.route_blocked_reason, None);
            let blocked_route_resolver = PgExpenseFlowResolver::new(
                make_guard(),
                FakeExpenseFacts::default().route(
                    "owner-user",
                    crate::domain::flow_resolution::ExpenseRouteFact {
                        steps: vec![crate::domain::flow_resolution::ExpenseRouteStepFact {
                            user_id: "mgr-user".into(),
                            authority: "named".into(),
                            candidate_user_ids: vec!["mgr-user".into()],
                            required_role: None,
                            stage: Some("department_approval".into()),
                            snapshot_department_policy: true,
                        }],
                        blocked_reason: Some("No eligible department manager.".into()),
                    },
                ),
            );
            let enriched = blocked_route_resolver
                .resolve_enriched_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Expense,
                    "exp-pending",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                enriched.route_blocked_reason.as_deref(),
                Some("No eligible department manager.")
            );
            assert_eq!(enriched.blocker, None);
            // Saved instance: v1 approved remaps to gl_posting, whose
            // preferred approver is seeded.
            let fact = expense
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Expense,
                    "exp-instance",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(fact.blocker, None);
            // Saved pool candidates revalidate the accounts step.
            let fact = expense
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Expense,
                    "exp-pool",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(fact.blocker, None);
            // Decoration reads the row status (in_review), not the
            // workflow stage (draft): settle denial blocks manage.
            let fact = expense
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Expense,
                    "exp-decorated",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert!(fact.manage_blocked);
            // Guard denial propagates Forbidden at resolver level.
            let error = expense
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Expense,
                    "exp-denied",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "PACKAGE_REQUIRED");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            let error = expense
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Expense,
                    "exp-stepless",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Unavailable);
                    assert_eq!(error.code, "FLOW_DOCUMENT_INVALID");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            let enriched = expense
                .resolve_enriched_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Expense,
                    "exp-approved-stepless",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(enriched.state.as_deref(), Some("approved"));
            assert_eq!(enriched.route_blocked_reason, None);
            let enriched = expense
                .resolve_enriched_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Expense,
                    "exp-blocked-stepless",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                enriched.route_blocked_reason.as_deref(),
                Some("No eligible department manager.")
            );
            // Missing expense is the document 404 after the guard passes.
            let error = expense
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Expense,
                    "exp-missing",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "FLOW_NOT_FOUND")
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            // Sibling resolvers refuse expense loudly.
            let error = PgUnguardedFlowResolver
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Expense,
                    "exp-pending",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "FLOW_KIND_NOT_IN_THIS_RESOLVER")
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Batch alignment through the combined resolver.
            let probe = PgFlowRouting::new(combined);
            let items = vec![
                FlowResolutionRef {
                    flow_kind: "expense".into(),
                    id: "exp-pending".into(),
                },
                FlowResolutionRef {
                    flow_kind: "expense".into(),
                    id: "exp-denied".into(),
                },
                FlowResolutionRef {
                    flow_kind: "expense".into(),
                    id: "exp-decorated".into(),
                },
                FlowResolutionRef {
                    flow_kind: "leave".into(),
                    id: "leave-pending".into(),
                },
                FlowResolutionRef {
                    flow_kind: "landed_cost".into(),
                    id: "landed-1".into(),
                },
            ];
            let facts = probe
                .resolve_batch(&mut transaction, &actor("a-owner"), &items, now())
                .await
                .unwrap();
            assert_eq!(
                facts,
                vec![
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: None,
                    }),
                    None,
                    Some(RoutingFlowFact {
                        can_manage: false,
                        has_current: true,
                        blocker: None,
                    }),
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: None,
                    }),
                    None,
                ]
            );
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn pg_payroll_decoration_refusal() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup_flow(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let make_guard = |settle: bool, history: bool| {
                FakeWorkforceGuard::default().script(
                    "run-preview",
                    GuardScript::Access(Some(PurchasedAccess {
                        new_work: true,
                        settle_existing: settle,
                        history,
                    })),
                )
            };

            // Granted history without settle-existing: fact present,
            // management blocked, current/blocker unchanged.
            let settle_denied = PgPayrollFlowResolver::new(make_guard(false, true));
            let fact = settle_denied
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Payroll,
                    "run-preview",
                    now(),
                )
                .await
                .unwrap();
            assert!(fact.has_current);
            assert_eq!(fact.blocker, None);
            assert!(fact.manage_blocked);

            // Enforced without history: the whole read is refused.
            let history_denied = PgPayrollFlowResolver::new(make_guard(true, false));
            let error = history_denied
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Payroll,
                    "run-preview",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "PACKAGE_REQUIRED");
                    assert_eq!(
                        error.message,
                        "A Payroll purchase or retained history is required."
                    );
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Disabled (None fact) admits unchanged.
            let disabled = PgPayrollFlowResolver::new(
                FakeWorkforceGuard::default().script("run-preview", GuardScript::Access(None)),
            );
            let fact = disabled
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Payroll,
                    "run-preview",
                    now(),
                )
                .await
                .unwrap();
            assert!(!fact.manage_blocked);
            assert_eq!(fact.blocker, None);

            // Batch alignment: settle denial zeroes can_manage only.
            let combined = PgCombinedFlowResolver::new(PgCombinedFlowResolvers {
                inventory: PgInventoryFlowResolver::new(FakeInventoryGuard::default()),
                leave: PgLeaveFlowResolver::new(FakeWorkforceGuard::default()),
                journal: PgJournalFlowResolver::new(FakeJournalGuard::default()),
                order: PgOrderFlowResolver::new(
                    FakeCommerceGuard::default(),
                    FakeCommerceFacts::default(),
                ),
                invoice: PgInvoiceFlowResolver::new(
                    FakeInvoiceGuard::default(),
                    FakeInvoiceFacts::default(),
                ),
                expense: PgExpenseFlowResolver::new(
                    FakeExpenseGuard::default(),
                    FakeExpenseFacts::default(),
                ),
                payroll: PgPayrollFlowResolver::new(make_guard(false, true)),
                request: PgRequestFlowResolver::new(FakeRequestFacts::default()),
            });
            let probe = PgFlowRouting::new(combined);
            let items = vec![
                FlowResolutionRef {
                    flow_kind: "payroll".into(),
                    id: "run-preview".into(),
                },
                FlowResolutionRef {
                    flow_kind: "leave".into(),
                    id: "leave-pending".into(),
                },
                FlowResolutionRef {
                    flow_kind: "landed_cost".into(),
                    id: "landed-1".into(),
                },
            ];
            let facts = probe
                .resolve_batch(&mut transaction, &actor("a-owner"), &items, now())
                .await
                .unwrap();
            assert_eq!(
                facts,
                vec![
                    Some(RoutingFlowFact {
                        can_manage: false,
                        has_current: true,
                        blocker: None,
                    }),
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: None,
                    }),
                    None,
                ]
            );
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn pg_request_flow_resolver_derivation() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup_flow(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            let route_step = |stage: &str, user: &str, candidates: Vec<&str>| {
                crate::domain::flow_resolution::ExpenseRouteStepFact {
                    user_id: user.into(),
                    authority: "named".into(),
                    candidate_user_ids: candidates.into_iter().map(str::to_owned).collect(),
                    required_role: Some("people_manager".into()),
                    stage: Some(stage.into()),
                    snapshot_department_policy: false,
                }
            };
            let make_facts = || {
                FakeRequestFacts::default()
                    .purchase(
                        "creator-user",
                        crate::domain::flow_resolution::ExpenseRouteFact {
                            steps: vec![
                                route_step("department_approval", "mgr-user", vec!["mgr-user"]),
                                route_step("accounts_review", "prep-user", vec!["prep-user"]),
                            ],
                            blocked_reason: None,
                        },
                    )
                    .purchase_denied("denied-creator")
                    .department(crate::domain::flow_resolution::ExpenseRouteFact {
                        steps: vec![route_step(
                            "department_approval",
                            "mgr-user",
                            vec!["mgr-user", "prep-user"],
                        )],
                        blocked_reason: None,
                    })
                    .pool("department_approval", vec!["mgr-user".into()])
                    .pool("accounts_review", vec!["prep-user".into()])
            };
            let request = PgRequestFlowResolver::new(make_facts());
            let combined = PgCombinedFlowResolver::new(PgCombinedFlowResolvers {
                inventory: PgInventoryFlowResolver::new(FakeInventoryGuard::default()),
                leave: PgLeaveFlowResolver::new(FakeWorkforceGuard::default()),
                journal: PgJournalFlowResolver::new(FakeJournalGuard::default()),
                order: PgOrderFlowResolver::new(
                    FakeCommerceGuard::default(),
                    FakeCommerceFacts::default(),
                ),
                invoice: PgInvoiceFlowResolver::new(
                    FakeInvoiceGuard::default(),
                    FakeInvoiceFacts::default(),
                ),
                expense: PgExpenseFlowResolver::new(
                    FakeExpenseGuard::default(),
                    FakeExpenseFacts::default(),
                ),
                payroll: PgPayrollFlowResolver::new(FakeWorkforceGuard::default()),
                request: PgRequestFlowResolver::new(make_facts()),
            });

            // Fresh purchase route: awaiting_approval remaps to the
            // first purchase step by stage name.
            let fact = request
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Request,
                    "req-purchase",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                fact,
                crate::domain::flow_resolution::ResolvedFlowFact {
                    has_current: true,
                    blocker: None,
                    manage_blocked: false,
                }
            );
            // Saved route: decision wins on step 0, pool port fills
            // step 1, policy keys are positional, currentStep=1.
            let fact = request
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Request,
                    "req-saved",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                fact,
                crate::domain::flow_resolution::ResolvedFlowFact {
                    has_current: true,
                    blocker: None,
                    manage_blocked: false,
                }
            );
            // Department-only fallback: approval pool filters the
            // department route's first-step candidates to prep-user.
            let fact = request
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Request,
                    "req-department",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                fact,
                crate::domain::flow_resolution::ResolvedFlowFact {
                    has_current: true,
                    blocker: None,
                    manage_blocked: false,
                }
            );
            // Fresh-route denial propagates Forbidden at resolver level.
            let error = request
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Request,
                    "req-denied",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "PACKAGE_REQUIRED");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            // Sibling resolvers refuse request loudly.
            let error = PgUnguardedFlowResolver
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::Request,
                    "req-purchase",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.code, "FLOW_KIND_NOT_IN_THIS_RESOLVER")
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }

            // Batch alignment through the combined resolver.
            let probe = PgFlowRouting::new(combined);
            let items = vec![
                FlowResolutionRef {
                    flow_kind: "request".into(),
                    id: "req-purchase".into(),
                },
                FlowResolutionRef {
                    flow_kind: "request".into(),
                    id: "req-denied".into(),
                },
                FlowResolutionRef {
                    flow_kind: "request".into(),
                    id: "req-saved".into(),
                },
                FlowResolutionRef {
                    flow_kind: "landed_cost".into(),
                    id: "landed-1".into(),
                },
            ];
            let facts = probe
                .resolve_batch(&mut transaction, &actor("a-owner"), &items, now())
                .await
                .unwrap();
            assert_eq!(
                facts,
                vec![
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: None,
                    }),
                    None,
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: None,
                    }),
                    None,
                ]
            );
            transaction.rollback().await.unwrap();
        })
        .await;
    }

    #[tokio::test]
    async fn pg_marked_count_derivation() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        crate::pg_fixture::with_database(2, |pool| async move {
            setup_flow(&pool).await;
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut transaction = connection.begin().await.unwrap();
            // Deferred reciprocal-source triggers only fire at commit;
            // this transaction rolls back, so the marker receipt is
            // visible without a full initial-count fixture.
            sqlx::query(
                "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at) \
                 VALUES ('cmd-marked','inventory.count.create','creator-user','hash','count-marked','{\"_initialPhysicalStockCount\":{}}',1)",
            )
            .execute(&mut *transaction)
            .await
            .unwrap();

            let marked_guard = || {
                FakeInventoryGuard::default().marked("count-marked", MarkedCountKind::Initial)
            };
            // Authority allowed: the marked count resolves like any draft.
            let allowed = PgInventoryFlowResolver::with_authority(
                marked_guard(),
                FakeMarkedAuthority::default(),
            );
            let fact = allowed
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::StockCount,
                    "count-marked",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(
                fact,
                crate::domain::flow_resolution::ResolvedFlowFact {
                    has_current: true,
                    blocker: None,
                    manage_blocked: false,
                }
            );
            // Authority denied: the refusal propagates as Forbidden.
            let denied = PgInventoryFlowResolver::with_authority(
                marked_guard(),
                FakeMarkedAuthority::default().deny(
                    MarkedCountKind::Initial,
                    "INVENTORY_SCOPE_REQUIRED",
                    "Use a current Company or Branch Stock assignment.",
                ),
            );
            let error = denied
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::StockCount,
                    "count-marked",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Forbidden);
                    assert_eq!(error.code, "INVENTORY_SCOPE_REQUIRED");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            // Unbound authority (the `()` default) refuses loudly.
            let unbound = PgInventoryFlowResolver::new(marked_guard());
            let error = unbound
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::StockCount,
                    "count-marked",
                    now(),
                )
                .await
                .unwrap_err();
            match error {
                PgTransactionError::Business(error) => {
                    assert_eq!(error.kind, FailureKind::Unavailable);
                    assert_eq!(error.code, "FLOW_COUNT_MARKED_PORT_UNAVAILABLE");
                }
                PgTransactionError::Persistence(_) => panic!("business error must stay business"),
            }
            // Unmarked counts never consult the authority port.
            let fact = denied
                .resolve_flow_item(
                    &mut transaction,
                    &actor("a-owner"),
                    FlowKind::StockCount,
                    "count-draft",
                    now(),
                )
                .await
                .unwrap();
            assert_eq!(fact.blocker, None);

            // Batch alignment with the authority bound.
            let combined = PgCombinedFlowResolver::new(PgCombinedFlowResolvers {
                inventory: PgInventoryFlowResolver::with_authority(
                    marked_guard(),
                    FakeMarkedAuthority::default(),
                ),
                leave: PgLeaveFlowResolver::new(FakeWorkforceGuard::default()),
                journal: PgJournalFlowResolver::new(FakeJournalGuard::default()),
                order: PgOrderFlowResolver::new(
                    FakeCommerceGuard::default(),
                    FakeCommerceFacts::default(),
                ),
                invoice: PgInvoiceFlowResolver::new(
                    FakeInvoiceGuard::default(),
                    FakeInvoiceFacts::default(),
                ),
                expense: PgExpenseFlowResolver::new(
                    FakeExpenseGuard::default(),
                    FakeExpenseFacts::default(),
                ),
                payroll: PgPayrollFlowResolver::new(FakeWorkforceGuard::default()),
                request: PgRequestFlowResolver::new(FakeRequestFacts::default()),
            });
            let probe = PgFlowRouting::new(combined);
            let items = vec![
                FlowResolutionRef {
                    flow_kind: "stock_count".into(),
                    id: "count-marked".into(),
                },
                FlowResolutionRef {
                    flow_kind: "stock_count".into(),
                    id: "count-draft".into(),
                },
                FlowResolutionRef {
                    flow_kind: "landed_cost".into(),
                    id: "landed-1".into(),
                },
            ];
            let facts = probe
                .resolve_batch(&mut transaction, &actor("a-owner"), &items, now())
                .await
                .unwrap();
            assert_eq!(
                facts,
                vec![
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: None,
                    }),
                    Some(RoutingFlowFact {
                        can_manage: true,
                        has_current: true,
                        blocker: None,
                    }),
                    None,
                ]
            );
            transaction.rollback().await.unwrap();
        })
        .await;
    }
}
