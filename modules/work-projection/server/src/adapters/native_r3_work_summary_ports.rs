//! Owner-side PostgreSQL binding for [`WorkSummaryPorts`] (R3, lane L14).
//!
//! Composition supplies the two pool/catalogue-bound probes
//! ([`DomainWorkProbe`], [`ExpenseCreationProbe`]) and the Workflow
//! combined-resolver guards (the `work_probe` guard types); everything
//! derivable from the sealed `AuthorizedWorkContext` plus this crate's
//! own PostgreSQL sources is implemented here:
//!
//! - `destinations`: the retained `navigationContext` +
//!   `workplaceNavigation().search` shortcut projection over
//!   [`shortcut_destination_ids`] facts (beta, department scope,
//!   commerce/inventory/finance/support/quality/records reads, active
//!   modules) with `executiveVisible` read by the retained SQL in
//!   `page_layouts_authority`, emitted in retained search order with
//!   the retained labels, post-legacy hrefs and catalogue objectives.
//!   `administrationAccess` sections/`canManageApprovals` gate no
//!   registered shortcut in the retained navigation (they gate only
//!   `administration-*`/`technology` items), so they are not consulted.
//!   The production `availableAppIds` rollout and the
//!   `ERPX_FINANCE_WORKSPACE_V2` switch are composition-injected facts
//!   (`None`/false exactly match non-production retained behaviour).
//! - `flow_views`: the Workflow combined resolver's full-view read
//!   (`resolve_flow_view`) per ref under a `FlowResolutionActor`
//!   projected from the sealed context exactly as composition's
//!   `work_probe::flow_resolution_actor` does; any refusal (including
//!   an unparseable kind) leaves that item undecorated.
//! - `command_actor`: the preference-SQL binds from the sealed
//!   context. The retained preference read binds only
//!   company/user/branch/department membership, so `iam` stays
//!   omitted and no extra permission gate applies.
//! - `inventory`: `canPrepareCounts`/`canPrepareTransfers` are both
//!   `!departmentId && hasPermission("inventory.prepare")` in the
//!   retained inventory domain.

use crate::adapters::native_r3_work_summary::WorkSummaryPorts;
use crate::adapters::page_layouts_authority::executive_visible;
use crate::adapters::work_capability_probes::{ExpenseCreationProbe, InventoryPreparation};
use crate::adapters::work_snapshot_read::DomainWorkProbe;
use crate::domain::destination_links::canonical_ui_href;
use crate::domain::native_r3_work_summary::FlowAttachRef;
use crate::domain::navigation_destinations::{NavigationShortcutFacts, shortcut_destination_ids};
use crate::domain::work_summary::WorkDestinationFact;
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_platform_runtime_server::public::postgres::PgWorkFuture;
use erpx_platform_shared_server::public::{BusinessError, TimestampMillis};
use erpx_workflow_server::public::commands::{CommandActor, CommandField, WorkAuthority};
use erpx_workflow_server::public::flow_http_impl::{FlowGuards, combined};
use erpx_workflow_server::public::flow_resolution::{
    CommerceFlowPurchaseGuard, CommerceOrderFlowFactsPort, ExpenseFlowFactsPort, ExpenseFlowGuard,
    FlowResolutionActor, InventoryFlowPurchaseGuard, InvoiceFlowFactsPort, InvoiceFlowGuard,
    JournalFlowGuard, MarkedCountAuthorityPort, PgCombinedFlowResolver, RequestFlowFactsPort,
    WorkforceFlowPurchaseGuard,
};
use erpx_workflow_server::public::routing_attention::FlowKind;
use serde_json::Value;
use sqlx::PgConnection;
use std::{collections::BTreeSet, sync::Arc};

/// One registered shortcut row: retained `workplaceNavigation` item
/// label/route (post `movedDestination` legacy rewrite), owning app
/// id for the production rollout splice, and the catalogue objective
/// `metadata()` attaches from the owning module destination.
struct ShortcutRow {
    id: &'static str,
    label: &'static str,
    route: &'static str,
    app: &'static str,
    objective: &'static str,
    /// Retained v2 finance label when it differs from v1.
    v2_label: Option<&'static str>,
    /// `finance-payments` exists only in the v2 finance catalogue.
    v2_only: bool,
}

const FINANCE_OBJECTIVE: &str = "Review evidence, post accounting and settle approved obligations.";

/// The 28 registered shortcuts in retained navigation search order
/// (app push order, then item order within each app).
const SHORTCUT_ROWS: &[ShortcutRow] = &[
    ShortcutRow {
        id: "executive-canvas",
        label: "AI Live Canvas",
        route: "executive",
        app: "executive",
        objective: FINANCE_OBJECTIVE,
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "operations-sales",
        label: "Sales orders",
        route: "sales?view=documents&type=sales",
        app: "sales",
        objective: "Turn demand into quotations, orders and verified fulfilment.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "operations-quotations",
        label: "Quotations",
        route: "sales?view=documents&type=quote",
        app: "sales",
        objective: "Turn demand into quotations, orders and verified fulfilment.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "operations-purchasing",
        label: "Purchase orders",
        route: "commerce?view=purchase",
        app: "procurement",
        objective: "Compare offers, order, track deliveries and match supplier invoices.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "procurement-rfqs",
        label: "Supplier quotation requests",
        route: "procurement-rfqs",
        app: "procurement",
        objective: "Compare offers, order, track deliveries and match supplier invoices.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "operations-stock",
        label: "Stock & movements",
        route: "commerce?view=stock",
        app: "inventory",
        objective: "Receive, issue, reserve, transfer and count stock.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "operations-transit",
        label: "Stock in transit",
        route: "stock-transit",
        app: "inventory",
        objective: "Receive, issue, reserve, transfer and count stock.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "customer-timeline",
        label: "Customers",
        route: "customers",
        app: "crm",
        objective: "Know whom to contact and move opportunities toward a sale.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "crm-pipeline",
        label: "Pipeline",
        route: "sales?view=pipeline",
        app: "crm",
        objective: "Know whom to contact and move opportunities toward a sale.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "customer-followups",
        label: "Follow-ups",
        route: "sales?view=today&kind=followups&owner=team&status=all",
        app: "crm",
        objective: "Know whom to contact and move opportunities toward a sale.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "support-cases",
        label: "Support cases",
        route: "customers?view=support",
        app: "support",
        objective: "Resolve customer problems with a responsible owner and service target.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "quality-holds",
        label: "Quality holds",
        route: "quality",
        app: "quality",
        objective: "Inspect, hold and independently release or dispose of stock.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "finance-receivables",
        label: "Receivables",
        route: "finance/invoices?kind=receivable&queue=open",
        app: "finance",
        objective: FINANCE_OBJECTIVE,
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "finance-payables",
        label: "Payables",
        route: "finance/invoices?kind=payable&queue=open",
        app: "finance",
        objective: FINANCE_OBJECTIVE,
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "finance-payments",
        label: "Payments",
        route: "finance/payments",
        app: "finance",
        objective: FINANCE_OBJECTIVE,
        v2_label: None,
        v2_only: true,
    },
    ShortcutRow {
        id: "finance-bank",
        label: "Cash & banking",
        route: "finance/bank",
        app: "finance",
        objective: FINANCE_OBJECTIVE,
        v2_label: Some("Bank reconciliation"),
        v2_only: false,
    },
    ShortcutRow {
        id: "finance-ledger",
        label: "Accounting",
        route: "finance/accounting",
        app: "finance",
        objective: FINANCE_OBJECTIVE,
        v2_label: Some("Journals"),
        v2_only: false,
    },
    ShortcutRow {
        id: "projects-list",
        label: "All projects",
        route: "projects",
        app: "projects",
        objective: "Coordinate related tasks, dependencies and handoffs.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "projects-routines",
        label: "Routine templates",
        route: "routine-templates",
        app: "projects",
        objective: "Coordinate related tasks, dependencies and handoffs.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "talent",
        label: "Talent",
        route: "talent",
        app: "talent",
        objective: "Recruit, review offers and hand selected candidates to onboarding.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "benefits",
        label: "Benefits administration",
        route: "benefits",
        app: "benefits",
        objective: "Manage plans, eligibility, enrollment and reviewed benefit elections.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "marketing",
        label: "Marketing",
        route: "marketing",
        app: "marketing",
        objective: "Publish campaigns and pass leads to sales with their source context.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "assets",
        label: "Assets",
        route: "assets",
        app: "assets",
        objective: "Track asset custody, location, condition and return.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "maintenance",
        label: "Maintenance",
        route: "assets?view=maintenance",
        app: "maintenance",
        objective: "Repair equipment and verify the result before closing work.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "field-service",
        label: "Field service",
        route: "field-service",
        app: "field_service",
        objective: "Dispatch technicians, verify service evidence and release billing.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "planning",
        label: "Planning",
        route: "planning",
        app: "planning",
        objective: "Review demand, capacity and shortages before releasing a production plan.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "manufacturing",
        label: "Manufacturing",
        route: "manufacturing",
        app: "manufacturing",
        objective: "Issue materials, record output and loss, inspect and hand off costs.",
        v2_label: None,
        v2_only: false,
    },
    ShortcutRow {
        id: "learning",
        label: "My learning & courses",
        route: "knowledge?view=learning&section=courses",
        app: "learning",
        objective: "Complete assigned courses and keep training results separate from reading guidance.",
        v2_label: None,
        v2_only: false,
    },
];

/// Projects the visible shortcut ids onto destination facts in
/// retained search order. `available_app_ids` is the production
/// rollout splice (`None` outside production, exactly as
/// `navigationContext` omits it there); `finance_workspace_v2` is
/// the `ERPX_FINANCE_WORKSPACE_V2=1` switch.
pub fn shortcut_destination_facts(
    visible: &[String],
    workspace_base: &str,
    available_app_ids: Option<&BTreeSet<String>>,
    finance_workspace_v2: bool,
) -> Vec<WorkDestinationFact> {
    let visible: BTreeSet<&str> = visible.iter().map(String::as_str).collect();
    SHORTCUT_ROWS
        .iter()
        .filter(|row| visible.contains(row.id))
        .filter(|row| !row.v2_only || finance_workspace_v2)
        .filter(|row| available_app_ids.is_none_or(|allowed| allowed.contains(row.app)))
        .map(|row| WorkDestinationFact {
            id: row.id.to_owned(),
            label: if finance_workspace_v2 {
                row.v2_label.unwrap_or(row.label)
            } else {
                row.label
            }
            .to_owned(),
            href: canonical_ui_href(&format!("{workspace_base}/{}", row.route)),
            objective: Some(row.objective.to_owned()),
        })
        .collect()
}

/// `canPrepareCounts`/`canPrepareTransfers`: both retained rules are
/// `!departmentId && hasPermission("inventory.prepare")`.
pub fn inventory_preparation(has_department: bool, has_prepare: bool) -> InventoryPreparation {
    let can = !has_department && has_prepare;
    InventoryPreparation {
        can_prepare_counts: can,
        can_prepare_transfers: can,
    }
}

/// The `FlowResolutionActor` projection of the sealed work context,
/// limb for limb as composition's `work_probe::flow_resolution_actor`.
pub fn work_summary_flow_resolution_actor(current: &AuthorizedWorkContext) -> FlowResolutionActor {
    let selected = current.selection();
    let workspace = selected.workspace();
    let assignment = selected.assignment();
    FlowResolutionActor {
        user_id: current.user_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        assignment_id: assignment.id.as_str().to_owned(),
        role: assignment.role.clone(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        has_inventory_read: current.has_permission("inventory.read"),
        has_commerce_read: current.has_permission("commerce.read"),
        has_leave_evidence_read: current.has_permission("leave.evidence.read"),
        // The snapshot context always carries an admitted authority
        // (selected revision + assignment version); workforce-only
        // version fields stay unset (order resolution never reads them).
        has_authority_context: true,
        // Evaluated permission ids projected from the authorized
        // context (`iam.permissions ?? permissions` retained shape).
        permissions: Some(current.command_iam_metadata().permissions.clone()),
        display_name: None,
        session_id: Some(current.session_id().as_str().to_owned()),
        authority_revision: Some(selected.revision()),
        assignment_version: Some(assignment.version),
        role_revision: None,
        identity_version: None,
        emergency_until: None,
        hr_appointment_version: None,
    }
}

/// Owner-side PostgreSQL [`WorkSummaryPorts`] binding. Composition
/// injects the pool-bound domain probe (`None` keeps every domain
/// source an explicit unavailable label), the catalogue-bound
/// Expense probe, and the Workflow combined-resolver guards.
pub struct PgWorkSummaryPorts<I, W, J, G, F, V, S, E, FE, RF, A> {
    domain_probe: Option<Arc<dyn DomainWorkProbe>>,
    expense_probe: Arc<dyn ExpenseCreationProbe>,
    available_app_ids: Option<BTreeSet<String>>,
    finance_workspace_v2: bool,
    combined: PgCombinedFlowResolver<I, W, J, G, F, V, S, E, FE, RF, A>,
}

impl<I, W, J, G, F, V, S, E, FE, RF, A> PgWorkSummaryPorts<I, W, J, G, F, V, S, E, FE, RF, A>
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
        domain_probe: Option<Arc<dyn DomainWorkProbe>>,
        expense_probe: Arc<dyn ExpenseCreationProbe>,
        guards: FlowGuards<I, W, J, G, F, V, S, E, FE, RF, A>,
        available_app_ids: Option<BTreeSet<String>>,
        finance_workspace_v2: bool,
    ) -> Self {
        Self {
            domain_probe,
            expense_probe,
            available_app_ids,
            finance_workspace_v2,
            combined: combined(guards),
        }
    }
}

impl<I, W, J, G, F, V, S, E, FE, RF, A> WorkSummaryPorts
    for PgWorkSummaryPorts<I, W, J, G, F, V, S, E, FE, RF, A>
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
    fn domain_probe(&self) -> Option<&dyn DomainWorkProbe> {
        self.domain_probe.as_deref()
    }

    fn expense_probe(&self) -> &dyn ExpenseCreationProbe {
        &*self.expense_probe
    }

    fn inventory(&self, current: &AuthorizedWorkContext) -> InventoryPreparation {
        let workspace = current.selection().workspace();
        inventory_preparation(
            workspace.department_id.is_some(),
            current.has_permission("inventory.prepare"),
        )
    }

    fn command_actor(
        &self,
        current: &AuthorizedWorkContext,
        _now: i64,
    ) -> Result<CommandActor, BusinessError> {
        let selected = current.selection();
        let workspace = selected.workspace();
        let assignment = selected.assignment();
        Ok(CommandActor {
            user_id: current.user_id().clone(),
            assignment_id: assignment.id.clone(),
            role: assignment.role.clone(),
            company_id: workspace.company_id.clone(),
            branch_id: workspace
                .branch_id
                .as_ref()
                .map(|value| CommandField::Value(value.as_str().into()))
                .unwrap_or(CommandField::Null),
            department_id: workspace
                .department_id
                .as_ref()
                .map(|value| CommandField::Value(value.as_str().into()))
                .unwrap_or(CommandField::Null),
            authority: CommandField::Value(WorkAuthority {
                session_id: current.session_id().as_str().into(),
                revision: selected.revision(),
                assignment_version: assignment.version,
            }),
            // The card-preference read binds only the membership
            // fields above; no IAM payload is consulted.
            iam: CommandField::Omitted,
            assignment_scope_kind: assignment.scope_kind.as_str().to_owned(),
            assignment_scope_node_id: assignment
                .scope_node_id
                .as_ref()
                .map(|value| value.as_str().into()),
        })
    }

    fn flow_views<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        refs: &'a [FlowAttachRef],
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<Option<Value>>, BusinessError> {
        Box::pin(async move {
            let actor = work_summary_flow_resolution_actor(current);
            let mut views = Vec::with_capacity(refs.len());
            for reference in refs {
                // Any refusal (guard, not-found, persistence) leaves
                // this item undecorated; the retained route drops
                // the whole source on a throw, which stays the
                // documented r15w04 (e)3 divergence.
                let view = match FlowKind::parse(&reference.kind) {
                    Some(kind) => self
                        .combined
                        .resolve_flow_view(connection, &actor, kind, &reference.id, now)
                        .await
                        .ok(),
                    None => None,
                };
                views.push(view);
            }
            Ok(views)
        })
    }

    fn destinations<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        workspace_base: &'a str,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<WorkDestinationFact>, BusinessError> {
        Box::pin(async move {
            let selected = current.selection();
            let workspace = selected.workspace();
            let assignment = selected.assignment();
            let scope_kind = if workspace.department_id.is_some() {
                "department"
            } else if workspace.branch_id.is_some() {
                "branch"
            } else {
                "holding"
            };
            // Retained `executiveVisible(write, actor)`: a refusal
            // fails the navigation read exactly like the retained
            // `Promise.all` in `getWorkCardProjection`.
            let executive = executive_visible(
                connection,
                workspace.company_id.as_str(),
                current.user_id().as_str(),
                &assignment.role,
                &current.command_iam_metadata().permissions,
                scope_kind,
                now.get(),
            )
            .await?;
            let facts = NavigationShortcutFacts {
                beta: current.beta(),
                scope_is_department: workspace.department_id.is_some(),
                executive_visible: executive,
                commerce_read: current.has_permission("commerce.read"),
                inventory_read: current.has_permission("inventory.read"),
                finance_read: current.has_permission("finance.read"),
                support_read: current.has_permission("support.read"),
                quality_read: current.has_permission("quality.read"),
                records_read: current.has_permission("records.read"),
                active_modules: current.modules(),
            };
            let visible = shortcut_destination_ids(&facts);
            Ok(shortcut_destination_facts(
                &visible,
                workspace_base,
                self.available_app_ids.as_ref(),
                self.finance_workspace_v2,
            ))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts<'a>(modules: &'a [String], executive_visible: bool) -> NavigationShortcutFacts<'a> {
        NavigationShortcutFacts {
            beta: false,
            scope_is_department: false,
            executive_visible,
            commerce_read: true,
            inventory_read: true,
            finance_read: true,
            support_read: true,
            quality_read: true,
            records_read: true,
            active_modules: modules,
        }
    }

    #[test]
    fn destinations_follow_retained_search_order() {
        let modules = vec![
            "assets".to_owned(),
            "maintenance".to_owned(),
            "field_service".to_owned(),
            "learning".to_owned(),
            "benefits".to_owned(),
            "talent".to_owned(),
            "marketing".to_owned(),
            "planning".to_owned(),
            "manufacturing".to_owned(),
        ];
        let visible = shortcut_destination_ids(&facts(&modules, true));
        let destinations = shortcut_destination_facts(&visible, "/holdings/acme", None, false);
        let ids: Vec<&str> = destinations.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "executive-canvas",
                "operations-sales",
                "operations-quotations",
                "operations-purchasing",
                "procurement-rfqs",
                "operations-stock",
                "operations-transit",
                "customer-timeline",
                "crm-pipeline",
                "customer-followups",
                "support-cases",
                "quality-holds",
                "finance-receivables",
                "finance-payables",
                "finance-bank",
                "finance-ledger",
                "projects-list",
                "projects-routines",
                "talent",
                "benefits",
                "marketing",
                "assets",
                "maintenance",
                "field-service",
                "planning",
                "manufacturing",
                "learning",
            ]
        );
        assert!(destinations.iter().all(|d| d.objective.is_some()));
        let pipeline = destinations
            .iter()
            .find(|d| d.id == "crm-pipeline")
            .unwrap();
        assert_eq!(pipeline.label, "Pipeline");
        assert!(pipeline.href.contains("/sales/pipeline"), "{}", pipeline.href);
        let maintenance = destinations.iter().find(|d| d.id == "maintenance").unwrap();
        assert!(
            maintenance.href.contains("/assets/maintenance"),
            "{}",
            maintenance.href
        );
    }

    #[test]
    fn finance_payments_is_v2_only_and_v2_relabels_bank_and_ledger() {
        let modules: Vec<String> = Vec::new();
        let visible = shortcut_destination_ids(&facts(&modules, false));
        let v1 = shortcut_destination_facts(&visible, "/holdings/acme", None, false);
        assert!(!v1.iter().any(|d| d.id == "finance-payments"));
        let bank = v1.iter().find(|d| d.id == "finance-bank").unwrap();
        assert_eq!(bank.label, "Cash & banking");
        let ledger = v1.iter().find(|d| d.id == "finance-ledger").unwrap();
        assert_eq!(ledger.label, "Accounting");
        let v2 = shortcut_destination_facts(&visible, "/holdings/acme", None, true);
        let ids: Vec<&str> = v2.iter().map(|d| d.id.as_str()).collect();
        let payables = ids.iter().position(|id| *id == "finance-payables").unwrap();
        let payments = ids.iter().position(|id| *id == "finance-payments").unwrap();
        let bank_at = ids.iter().position(|id| *id == "finance-bank").unwrap();
        assert_eq!((payables + 1, payments + 1), (payments, bank_at));
        assert_eq!(
            v2.iter().find(|d| d.id == "finance-bank").unwrap().label,
            "Bank reconciliation"
        );
        assert_eq!(
            v2.iter().find(|d| d.id == "finance-ledger").unwrap().label,
            "Journals"
        );
    }

    #[test]
    fn rollout_splice_drops_unadmitted_apps() {
        let modules: Vec<String> = Vec::new();
        let visible = shortcut_destination_ids(&facts(&modules, true));
        let allowed: BTreeSet<String> = ["finance", "executive"]
            .iter()
            .map(|id| (*id).to_owned())
            .collect();
        let destinations =
            shortcut_destination_facts(&visible, "/holdings/acme", Some(&allowed), false);
        let ids: Vec<&str> = destinations.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "executive-canvas",
                "finance-receivables",
                "finance-payables",
                "finance-bank",
                "finance-ledger",
            ]
        );
    }

    #[test]
    fn inventory_preparation_matches_retained_rules() {
        assert!(inventory_preparation(false, true).can_prepare_counts);
        assert!(inventory_preparation(false, true).can_prepare_transfers);
        assert!(!inventory_preparation(true, true).can_prepare_counts);
        assert!(!inventory_preparation(false, false).can_prepare_transfers);
    }
}
