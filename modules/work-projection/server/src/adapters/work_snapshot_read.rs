//! Native Work Projection snapshot composition.
//!
//! This adapter reads only owner public contracts on the caller's retained
//! serializable Holding transaction. Sources without a native owner read are
//! reported as unavailable; they are never replaced by an empty list.
use crate::adapters::other_flow_work::{
    OtherFlowKind, OtherFlowResolved, OtherFlowWorkActor, OtherFlowWorkProbe, OtherFlowWorkRow,
    other_flow_work,
};
use crate::adapters::work_snapshot_sources::{
    BenefitWorkRows, CrmWorkPresentationRow, CustomerAccessAuthority, CustomerAccessWorkRows,
    CustomerDuplicateAuthority, CustomerFollowupWorkPresentationRow, CustomerIdentityAuthority,
    EmployeeRequestWorkPresentationRow, ExpenseWorkAuthority, ExpenseWorkRow,
    FieldFinancialWorkRows, FinanceExpansionWorkRows, LandedCostWorkPresentationRow, LeaveWorkRow,
    LegalWorkAuthority, LegalWorkRows, ManufacturingWorkPresentationRow,
    OvertimeWorkPresentationRow, PeopleLifecycleWorkPresentationRow, PmsWorkRows, PosWorkRows,
    ProjectHandoffWorkPresentationRow, QualityAlertAuthority, QualityAlertWorkRow,
    QualityWorkAuthority, RefundWorkRows, RetirementWorkPresentationRow, RfqWorkPresentationRow,
    StaffTaskWorkRow, StockCountWorkAuthority, StockCountWorkRow, SupplierBatchWorkPresentationRow,
    SupplierBillWorkRows, SupplierPromiseWorkPresentationRow, SupportAlertAuthority,
    SupportAlertWorkRows, TalentWorkPresentationRow, TransferWorkAuthority, TransferWorkRow,
    TransitWorkPresentationRow, approval_items, benefit_election_items, collaboration_action_items,
    company_business_acceptance_items, crm_items, customer_access_items, customer_duplicate_items,
    customer_followup_items, customer_identity_items, department_override_items,
    employee_request_items, expense_items, field_financial_work_items, field_service_items,
    finance_expansion_items, landed_cost_items, learning_assignment_items, leave_items,
    legal_items, maintenance_items, manufacturing_items, marketing_candidate_items,
    operation_exception_items, organization_workspace_change_items, overtime_items,
    people_lifecycle_items, pms_items, pos_items, preventive_plan_items, project_handoff_items,
    quality_alert_items, quality_hold_items, redact_benefit_items, redact_customer_access_items,
    refund_items, retirement_items, rfq_items, staff_task_items, stock_count_items,
    supplier_batch_items, supplier_bill_items, supplier_promise_items, support_alert_items,
    support_incident_items, support_policy_items, support_session_items, support_ticket_items,
    talent_items, transfer_items, transit_items,
};
use crate::domain::work_card_availability::{WorkItemFact, WorkQueue, merge_work_items};
use erpx_collaboration_server::public::collaboration_work::ActionWork;
use erpx_commercial_server::public::asset_package_mode::{
    ResolvedPackageEnvironment, resolve_assets_package_mode,
};
use erpx_commercial_server::public::capability_decision::{
    PgCapabilityDecisionReader, PurchasedAccess,
};
use erpx_commercial_server::public::purchases::{
    PackageEnforcementMode, current_package_catalogue,
};
use erpx_customer_authority_server::public::duplicates::DuplicateReviewRow;
use erpx_customer_authority_server::public::identity::IdentityChangeRow;
use erpx_field_service_server::public::field_financial_work::FieldFinancialWorkActor;
use erpx_field_service_server::public::work::FieldServiceWorkItem;
use erpx_finance_server::public::finance_expansion_work::FinanceExpansionWorkActor;
use erpx_finance_server::public::refund_work::RefundWorkActor;
use erpx_finance_server::public::supplier_bill_work::SupplierBillWorkActor;
use erpx_identity_access_server::public::command_metadata::project_command_iam;
use erpx_identity_access_server::public::effective_authority::AuthorizedWorkContext;
use erpx_identity_access_server::public::work_context::WorkScopeKind;
use erpx_learning_server::public::learning::AssignmentRow;
use erpx_maintenance_server::public::read::{
    MaintenanceProjectionMode, read_maintenance_plans, read_maintenance_workspace,
};
use erpx_marketing_server::public::lead_candidate::MarketingLeadCandidateRow;
use erpx_operations_server::public::field_exceptions::ExceptionWork;
use erpx_organization_server::public::company_business_acceptance_work::{
    CompanyBusinessAcceptanceWorkActor, read_company_business_acceptance_work_rows,
};
use erpx_organization_server::public::department_override_work::DepartmentOverrideWorkRow;
use erpx_organization_server::public::organization_nodes::{
    ChangeFilters, OrganizationAuthority, OrganizationCommand, OrganizationCommandActor,
    PgOrganizationNodes, read_workspace,
};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::{BusinessError, FailureKind, TimestampMillis};
use erpx_quality_server::public::quality_read::QualityHold;
use erpx_support_server::public::incident::IncidentWorkItem;
use erpx_support_server::public::session::SessionWorkItem;
use erpx_support_server::public::sla_policy_read::SlaPolicyWorkItem;
use erpx_support_server::public::ticket::TicketWorkItem;
use erpx_workflow_server::public::approval_oversight::{
    ApprovalOversightActor, PgApprovalOversight, approval_queue,
};
use erpx_workflow_server::public::commands::CommandJson;
use erpx_workflow_server::public::flow_work::{
    EnrichCategory, EnrichQueue, EnrichedFlowFact, WorkEnrichItem, decorate_batch, work_flow_kind,
};
use sqlx::PgConnection;

type Error = PgTransactionError<BusinessError>;

/// A temporarily unavailable owner read is an explicit source gap: the shared
/// navigation must not fail eagerly, but it must never publish a complete-looking
/// empty snapshot either. Tenant, permission and stale-context errors still fail
/// the whole read so every owner's own scope fence remains authoritative.
fn source_unavailable(error: &Error) -> bool {
    match error {
        PgTransactionError::Business(error) => error.kind == FailureKind::Unavailable,
        PgTransactionError::Persistence(_) => true,
    }
}

/// Sources whose TypeScript work readers have no native owner public read yet.
/// They are explicit gaps, not empty results.
const UNAVAILABLE_SOURCES: &[&str] = &["otherFlowWork"];

/// One native snapshot plus the sources that could not be read natively.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NativeWorkSnapshot {
    pub items: Vec<WorkItemFact>,
    pub unavailable_sources: Vec<&'static str>,
}

/// Retained TypeScript job labels for the five domain sources
/// (`application/work-items.ts`). Unlike the `WorkSource` names above, these
/// jobs have no union name: their unavailable label in the retained snapshot
/// is the job label, and the Work cards key on it
/// (`ui/src/lib/work-cards.ts` `sources`).
pub const EXPENSE_WORK_LABEL: &str = "Expense claims";
pub const STOCK_COUNT_WORK_LABEL: &str = "Stock counts";
pub const TRANSFER_WORK_LABEL: &str = "Warehouse transfers";
pub const STAFF_TASK_WORK_LABEL: &str = "Tasks";
pub const LEAVE_WORK_LABEL: &str = "Leave requests";

/// Whether one domain job is constructed for this actor, mirroring the
/// retained job construction: `stock_count`, `transfer` and `leave` are
/// skipped for beta actors, and every source requires its production module
/// (`people_payroll`, `inventory`, `operations`). The retained production
/// pass applies the module filter only in production; this native snapshot
/// applies the same unconditional module gate its Maintenance source already
/// uses, so an actor without the module never pays for — or is degraded by —
/// that owner's read. A skipped source is absent, never unavailable.
fn domain_source_applicable(
    beta: bool,
    modules: &[String],
    module: &str,
    beta_skips: bool,
) -> bool {
    (!beta || !beta_skips) && modules.iter().any(|enabled| enabled == module)
}

/// Additive snapshot inputs. `tenant_enabled_modules` is the retained
/// production module filter's tenant set (`enabledModules(actor)` in
/// `work-items.ts`): when supplied, production applicability (the
/// unavailable-label computation and the field-financial/other-flow
/// job gates) consumes it instead of the actor's effective modules.
/// `None` preserves today's behavior exactly (actor modules), so
/// existing bindings need no change.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WorkSnapshotOptions<'a> {
    pub tenant_enabled_modules: Option<&'a [String]>,
}

/// Field-financial job gate, mirroring the retained construction:
/// both finance permissions, behind the production `finance`
/// module. With a tenant set supplied, production applicability is
/// the tenant set (beta actors load when the tenant enables
/// finance); without one, today's actor-module gate is preserved.
fn field_financial_applicable(
    beta: bool,
    actor_modules: &[String],
    tenant_modules: Option<&[String]>,
    has_finance_read: bool,
    has_module_finance_read: bool,
) -> bool {
    let production = match tenant_modules {
        Some(tenant) => tenant.iter().any(|enabled| enabled == "finance"),
        None => domain_source_applicable(beta, actor_modules, "finance", false),
    };
    production && has_finance_read && has_module_finance_read
}

/// Retained construction of `departmentOverrideWork`, exactly: the TS
/// job is built unconditionally (no beta skip, `work-items.ts`), but
/// the retained production module map has **no** `Department overrides`
/// entry, so the production pass always splices the job out
/// (`sources[label] ?? []` matches no enabled module). This native
/// snapshot mirrors the retained *production* gating — the same
/// policy `domain_source_applicable` documents for module gates — so
/// the probe is never consulted and the source is absent (never
/// unavailable) here. The retained development construction (job
/// loaded) is intentionally not reproduced.
fn department_override_applicable() -> bool {
    false
}

/// The domain labels an unbound probe leaves unavailable, in retained job
/// order. A bound probe leaves no label gap: a bound source that fails to
/// read degrades by its exact label instead (see `source_unavailable`).
fn domain_unavailable_labels(
    beta: bool,
    modules: &[String],
    probe_bound: bool,
) -> Vec<&'static str> {
    if probe_bound {
        return Vec::new();
    }
    let mut labels = Vec::new();
    if domain_source_applicable(beta, modules, "people_payroll", false) {
        labels.push(EXPENSE_WORK_LABEL);
    }
    if domain_source_applicable(beta, modules, "inventory", true) {
        labels.push(STOCK_COUNT_WORK_LABEL);
        labels.push(TRANSFER_WORK_LABEL);
    }
    if domain_source_applicable(beta, modules, "operations", false) {
        labels.push(STAFF_TASK_WORK_LABEL);
    }
    if domain_source_applicable(beta, modules, "people_payroll", true) {
        labels.push(LEAVE_WORK_LABEL);
    }
    labels
}

/// Retained `WorkSource` readers composed through [`DomainWorkProbe`]
/// (F4 batches 1–3 plus Legal and the Support SLA sources), in retained job
/// order: `(source name, production module, beta skips the job)`. Their
/// unavailable identity is the `WorkSource` name itself, unlike the F3
/// domain labels. `legalWork` is the one probe source the retained job
/// construction never beta-skips; Support alert/policy jobs are skipped
/// for beta actors like the other Support sources.
const PROBE_WORK_SOURCES: &[(&str, &str, bool)] = &[
    ("financeExpansionWork", "finance", true),
    ("legalWork", "legal", false),
    ("overtimeWork", "people_payroll", true),
    ("pmsWork", "pms", true),
    ("employeeRequestWork", "people_payroll", false),
    // No retained production module: the production pass always splices
    // this job out, so the empty module means never applicable (and
    // never an unbound-probe gap) in the native snapshot. See
    // `department_override_applicable`.
    ("departmentOverrideWork", "", false),
    ("retirementWork", "people_payroll", true),
    ("peopleLifecycleWork", "identity_access", true),
    ("posWork", "pos", true),
    ("crmWork", "crm", true),
    ("supportAlertWork", "support", true),
    ("incidentWork", "support", true),
    ("supportPolicyWork", "support", true),
    ("supportWork", "support", true),
    ("supportSessionWork", "support", true),
    ("projectHandoffWork", "projects", true),
    ("fieldServiceWork", "field_service", true),
    ("collaborationActionWork", "collaboration", true),
    ("operationsExceptionWork", "operations", true),
    ("learningWork", "learning", true),
    ("benefitWork", "benefits", true),
    ("talentWork", "talent", true),
    ("marketingWork", "marketing", true),
    ("manufacturingWork", "manufacturing", true),
    ("customerAccessWork", "customer_authority", true),
    ("customerDuplicateWork", "customer_authority", true),
    ("customerIdentityWork", "customer_authority", true),
    ("customerFollowupWork", "crm", true),
    ("supplierBillWork", "procurement", true),
    ("landedCostWork", "inventory", true),
    ("rfqWork", "procurement", true),
    ("supplierPromiseWork", "procurement", true),
    ("transitWork", "inventory", true),
    ("qualityWork", "quality", true),
    ("qualityAlertWork", "quality", true),
    ("supplierBatchWork", "procurement", true),
    ("refundWork", "sales", true),
    ("fieldFinancialWork", "finance", false),
];

/// The probe-composed source names an unbound probe leaves unavailable:
/// exactly the applicable ones. A bound probe leaves no registry gap; a
/// failed read degrades by its exact name instead.
fn probe_work_unavailable_labels(
    beta: bool,
    modules: &[String],
    probe_bound: bool,
) -> Vec<&'static str> {
    if probe_bound {
        return Vec::new();
    }
    PROBE_WORK_SOURCES
        .iter()
        .filter(|(_, module, beta_skips)| {
            domain_source_applicable(beta, modules, module, *beta_skips)
        })
        .map(|(name, _, _)| *name)
        .collect()
}

/// Applies the snapshot degradation policy to one bound probe read: rows on
/// success, an exact-label degradation on owner unavailability, and a
/// fail-closed error for every other failure (the binding contract maps
/// owner 403/404 refusals to empty rows before they reach here).
async fn probe_rows<T, Fut>(
    call: Fut,
    label: &'static str,
    degraded_sources: &mut Vec<&'static str>,
) -> Result<Vec<T>, Error>
where
    Fut: std::future::Future<Output = Result<Vec<T>, Error>>,
{
    match call.await {
        Ok(rows) => Ok(rows),
        Err(error) if source_unavailable(&error) => {
            degraded_sources.push(label);
            Ok(Vec::new())
        }
        Err(error) => Err(error),
    }
}

/// Cross-owner domain reads bound by composition on the caller's own Holding
/// connection, analogous to `ExpenseCreationProbe` /
/// `RoutingAttentionProbe`. Work Projection owns applicability, the
/// inclusion filters and the fact mapping (`work_snapshot_sources`); the
/// binding owns only the owner reads (People expense/leave, Inventory
/// counts/transfers, Operations staff tasks, and the F4 owners: Support
/// tickets/incidents/sessions/SLA alerts/SLA policies, Field Service,
/// Learning, Benefits, Marketing, Customer Authority duplicates, Quality
/// holds/alerts, Legal records/tasks/approvals) and their purchase axes.
///
/// Exact contract: return the owner-visible rows for the selected context.
/// An owner refusal the retained TypeScript adapters skip (403/404, e.g. a
/// count list the actor cannot read) must arrive as an empty row list, not
/// an error. Any other error keeps this module's snapshot policy: an
/// unavailable/persistence failure degrades only that source by its label,
/// while a tenant/permission failure fails the whole read closed.
/// Exact owner-unavailability error a default (unbound) probe method
/// returns, so the snapshot degrades the source by its label instead of
/// publishing a fake-empty success. Failure kind `Unavailable`, code
/// `WORK_PROJECTION_SOURCE_UNBOUND`.
fn unbound_work_source<'a, T>() -> PgWorkFuture<'a, T, BusinessError> {
    Box::pin(async {
        Err(PgTransactionError::Business(BusinessError::new(
            FailureKind::Unavailable,
            "WORK_PROJECTION_SOURCE_UNBOUND",
            "The Work Projection probe is not bound for this source.",
        )))
    })
}

pub trait DomainWorkProbe: Send + Sync {
    fn expense_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<ExpenseWorkRow>, BusinessError>;
    fn stock_count_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<StockCountWorkRow>, BusinessError>;
    fn transfer_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<TransferWorkRow>, BusinessError>;
    fn staff_task_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<StaffTaskWorkRow>, BusinessError>;
    fn leave_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<LeaveWorkRow>, BusinessError>;
    fn support_ticket_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<TicketWorkItem>, BusinessError>;
    fn support_incident_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<IncidentWorkItem>, BusinessError>;
    fn support_session_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<SessionWorkItem>, BusinessError>;
    fn field_service_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<FieldServiceWorkItem>, BusinessError>;
    fn learning_assignment_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<AssignmentRow>, BusinessError>;
    fn benefit_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, BenefitWorkRows, BusinessError>;
    fn marketing_candidate_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<MarketingLeadCandidateRow>, BusinessError>;
    fn customer_duplicate_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<DuplicateReviewRow>, BusinessError>;
    fn quality_hold_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<QualityHold>, BusinessError>;
    fn collaboration_action_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<ActionWork>, BusinessError>;
    fn operations_exception_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<ExceptionWork>, BusinessError>;
    fn customer_access_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, CustomerAccessWorkRows, BusinessError>;
    fn customer_identity_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<IdentityChangeRow>, BusinessError>;
    fn quality_alert_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<QualityAlertWorkRow>, BusinessError>;
    fn legal_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, LegalWorkRows, BusinessError>;
    fn support_alert_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, SupportAlertWorkRows, BusinessError>;
    fn support_policy_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        current: &'a AuthorizedWorkContext,
        now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<SlaPolicyWorkItem>, BusinessError>;
    /// `financeExpansionWork` read. Default: unbound (degrades by label);
    /// a binding resolves the Finance expansion bundle + aggregate
    /// purchase fact on the caller's connection and returns them in
    /// [`FinanceExpansionWorkRows`].
    fn finance_expansion_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, FinanceExpansionWorkRows, BusinessError> {
        unbound_work_source()
    }
    /// `overtimeWork` read. Default: unbound (degrades by label); a
    /// binding resolves the `people.workforce` purchase fact and the
    /// per-row approval facts on the caller's connection and returns
    /// the already-presented rows in [`OvertimeWorkPresentationRow`]
    /// transport shape (see `work_snapshot_sources`).
    fn overtime_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<OvertimeWorkPresentationRow>, BusinessError> {
        unbound_work_source()
    }
    /// `supplierBillWork` read. Default: unbound (degrades by label); a
    /// binding resolves the aggregate purchase access and one retained
    /// invoicing-step flow fact per distinct order on the caller's
    /// connection and returns the pairs in [`SupplierBillWorkRows`].
    fn supplier_bill_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, SupplierBillWorkRows, BusinessError> {
        unbound_work_source()
    }
    /// `refundWork` read. Default: unbound (degrades by label); a
    /// binding resolves the aggregate purchase access and one retained
    /// source purchase fact per obligation on the caller's connection
    /// and returns the pairs in [`RefundWorkRows`].
    fn refund_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, RefundWorkRows, BusinessError> {
        unbound_work_source()
    }
    /// `posWork` read. Default: unbound (degrades by label); a binding
    /// applies the POS owner presentation + history gate, appends the
    /// pool-backed room-charge-reversal rows (see `PosWorkRows`), and
    /// applies the combined settle-existing drain overlay before
    /// returning already-presented transport rows.
    fn pos_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, PosWorkRows, BusinessError> {
        unbound_work_source()
    }
    /// `projectHandoffWork` read. Default: unbound (degrades by label);
    /// a binding resolves the current-authority witness and
    /// `projects.handover` purchase on the caller's connection,
    /// applies the retained presentation + purchase overlay, and
    /// returns already-presented transport rows.
    fn project_handoff_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<ProjectHandoffWorkPresentationRow>, BusinessError> {
        unbound_work_source()
    }
    /// `talentWork` read. Default: unbound (degrades by label); a
    /// binding resolves the `recruit.applications` purchase and the
    /// retained `recruit.candidates` history checks (denials = empty
    /// rows), applies `talent_work_items`, and returns
    /// already-presented transport rows.
    fn talent_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<TalentWorkPresentationRow>, BusinessError> {
        unbound_work_source()
    }
    /// `manufacturingWork` read. Default: unbound (degrades by label);
    /// a binding resolves the two-stage `manufacturing.execution`
    /// purchase snapshot on the caller's connection, applies
    /// `manufacturing_work_items`, and returns already-presented
    /// transport rows.
    fn manufacturing_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<ManufacturingWorkPresentationRow>, BusinessError> {
        unbound_work_source()
    }
    /// `landedCostWork` read. Default: unbound (degrades by label); a
    /// binding resolves the `landedCostSourceAccess` axes on the
    /// caller's connection, applies `landed_cost_work_item` per row,
    /// and returns already-presented transport rows.
    fn landed_cost_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<LandedCostWorkPresentationRow>, BusinessError> {
        unbound_work_source()
    }
    /// `pmsWork` read. Default: unbound (degrades by label); a binding
    /// applies the retained PMS presentation, appends the POS
    /// room-charge rows (`stage == "pms"`), and returns them with the
    /// resolved `pms.front-desk` purchase axes in [`PmsWorkRows`] for
    /// the WP-side history-skip / settle-existing drain overlay.
    fn pms_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, PmsWorkRows, BusinessError> {
        unbound_work_source()
    }
    /// `employeeRequestWork` read. Default: unbound (degrades by
    /// label); a binding enumerates candidates via the retained list
    /// binds, runs `requestAccess` per candidate (dropping NOT_FOUND,
    /// propagating other failures), reads the facts batch, applies
    /// `employee_request_work_item`, and returns already-presented
    /// transport rows.
    fn employee_request_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<EmployeeRequestWorkPresentationRow>, BusinessError> {
        unbound_work_source()
    }
    /// `departmentOverrideWork` read. Default: unbound (degrades by
    /// label). The native snapshot never consults this method (see
    /// `department_override_applicable`): the retained production pass
    /// always splices the job out, so no binding is expected today;
    /// the method exists so a future applicable binding needs no WP
    /// surface change. A binding would supply roster person facts,
    /// Records pending rows and the Identity people-manager fact to
    /// `read_department_override_work_rows` and return owner rows.
    fn department_override_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<DepartmentOverrideWorkRow>, BusinessError> {
        unbound_work_source()
    }
    /// `fieldFinancialWork` read. Default: unbound (degrades by
    /// label); a binding acquires the Field finance locks, enumerates
    /// candidates, runs the per-row invoice-history / journal-flow
    /// owner reads on the same connection (per-row Forbidden/NotFound
    /// = skip the row; other failures propagate), and returns
    /// `(row, record, flow)` triples in [`FieldFinancialWorkRows`].
    /// WP applies the owner presentation mapper; its Conflict
    /// failures propagate fail-closed, never degraded.
    fn field_financial_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, FieldFinancialWorkRows, BusinessError> {
        unbound_work_source()
    }
    /// `crmWork` read. Default: unbound (degrades by label); a binding
    /// resolves the `sales.crm` purchase + retained current-authority
    /// fact, runs the owner read, applies the drain, executes the
    /// binding-side analytics work-filter plan variant, finishes with
    /// `filter_crm_work_entries`, and returns already-presented
    /// transport rows.
    fn crm_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<CrmWorkPresentationRow>, BusinessError> {
        unbound_work_source()
    }
    /// `customerFollowupWork` read. Default: unbound (degrades by
    /// label); a binding constructs `PgCustomerFollowupWork` with the
    /// commerce enforcement mode, calls `customer_followup_work`
    /// (purchase/filter resolved owner-side), and returns the
    /// presented items verbatim as transport rows.
    fn customer_followup_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<CustomerFollowupWorkPresentationRow>, BusinessError> {
        unbound_work_source()
    }
    /// `transitWork` read. Default: unbound (degrades by label); a
    /// binding resolves the `transferSourceAccess` axes, reads the
    /// owner rows, applies `transit_work_item`, and returns
    /// already-presented transport rows.
    fn transit_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<TransitWorkPresentationRow>, BusinessError> {
        unbound_work_source()
    }
    /// `rfqWork` read. Default: unbound (degrades by label); a
    /// binding resolves the `supply.purchasing` purchase + current
    /// `commerce.read` authority, reads the owner rows, applies
    /// `rfq_work_items` (history gate + new-work drain; drained rows
    /// keep their base `actionKind`/`relationships` exactly), and
    /// returns already-presented transport rows.
    fn rfq_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<RfqWorkPresentationRow>, BusinessError> {
        unbound_work_source()
    }
    /// `supplierPromiseWork` read. Default: unbound (degrades by
    /// label); a binding resolves the same purchase + authority,
    /// reads the owner promise rows, applies
    /// `supplier_promise_work_items` (history gate + settle-existing
    /// drain; retained items carry no action kind), and returns
    /// already-presented transport rows.
    fn supplier_promise_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<SupplierPromiseWorkPresentationRow>, BusinessError> {
        unbound_work_source()
    }
    /// `retirementWork` read. Default: unbound (degrades by label); a
    /// binding reads the owner presented items on the caller
    /// transaction and applies the enforced people-lifecycle filter
    /// stage when forced, returning already-presented transport rows.
    fn retirement_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<RetirementWorkPresentationRow>, BusinessError> {
        unbound_work_source()
    }
    /// `peopleLifecycleWork` read. Default: unbound (degrades by
    /// label); a binding projects the actor (scope + permissions),
    /// binds `PeopleLifecycleReviewPort` to the Identity
    /// `pc_lifecycle_work_reviews` plan execution on the same
    /// connection, reads items, applies the enforced people-work
    /// purchase filter stage (`peopleWorkSourceAccess` equivalent;
    /// `None` in disabled/shadow mode), and returns
    /// already-presented transport rows.
    fn people_lifecycle_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<PeopleLifecycleWorkPresentationRow>, BusinessError> {
        unbound_work_source()
    }
    /// `supplierBatchWork` read. Default: unbound (degrades by
    /// label); a binding resolves the aggregate purchase fact +
    /// source-only flag, reads the owner rows, applies
    /// `supplier_batch_work_items` (history gate + settle drain),
    /// and returns already-presented transport rows.
    fn supplier_batch_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
    ) -> PgWorkFuture<'a, Vec<SupplierBatchWorkPresentationRow>, BusinessError> {
        unbound_work_source()
    }
    /// `otherFlowWork` owner rows for one kind (reference rows in
    /// reference mode). Default: unbound (degrades by label); a
    /// binding executes the registered owner work-rows plans
    /// verbatim on the same connection and returns typed rows. A
    /// 403/404 owner refusal arrives as an error and the source
    /// skips only that kind.
    fn other_flow_rows<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
        _kind: OtherFlowKind,
        _reference: bool,
    ) -> PgWorkFuture<'a, Vec<OtherFlowWorkRow>, BusinessError> {
        unbound_work_source()
    }
    /// `otherFlowWork` enriched flow facts aligned with `refs`.
    /// Default: unbound (degrades by label); a binding resolves via
    /// the Workflow enriched producer on the same connection.
    fn other_flow_facts<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
        _refs: &'a [(OtherFlowKind, String)],
    ) -> PgWorkFuture<'a, Vec<OtherFlowResolved>, BusinessError> {
        unbound_work_source()
    }
    /// Reference-mode per-row owner access read. Default: unbound;
    /// a binding runs the retained owner detail read for the kind.
    /// Only consulted in reference mode, which the snapshot never
    /// requests.
    fn other_flow_require_access<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _kind: OtherFlowKind,
        _id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        unbound_work_source()
    }
    /// Enriched flow facts for decoration, aligned with `refs`
    /// (`(flow kind, record id)` per retained `resolveFlow` call).
    /// Default: every ref unresolved (`None`), so decoration is a
    /// no-op and the snapshot shape is unchanged today; a binding
    /// resolves via the Workflow enriched producer on the same
    /// connection. A 403/404 batch refusal arrives as an error and
    /// the assembly keeps every item undecorated.
    fn enriched_flow_facts<'a>(
        &'a self,
        _connection: &'a mut PgConnection,
        _current: &'a AuthorizedWorkContext,
        _now: TimestampMillis,
        refs: &'a [(String, String)],
    ) -> PgWorkFuture<'a, Vec<Option<EnrichedFlowFact>>, BusinessError> {
        Box::pin(async move { Ok(vec![None; refs.len()]) })
    }
}

/// Adapter presenting a bound [`DomainWorkProbe`] as the
/// [`OtherFlowWorkProbe`] the `otherFlowWork` source consumes: the
/// retained context rides along for the probe methods while the
/// plain actor projection drives the source gates.
struct DomainOtherFlowProbe<'a> {
    probe: &'a dyn DomainWorkProbe,
    current: &'a AuthorizedWorkContext,
}

impl OtherFlowWorkProbe for DomainOtherFlowProbe<'_> {
    fn other_flow_rows<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        _actor: &'a OtherFlowWorkActor,
        now: TimestampMillis,
        kind: OtherFlowKind,
        reference: bool,
    ) -> PgWorkFuture<'a, Vec<OtherFlowWorkRow>, BusinessError> {
        self.probe
            .other_flow_rows(connection, self.current, now, kind, reference)
    }

    fn other_flow_facts<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        _actor: &'a OtherFlowWorkActor,
        now: TimestampMillis,
        refs: &'a [(OtherFlowKind, String)],
    ) -> PgWorkFuture<'a, Vec<OtherFlowResolved>, BusinessError> {
        self.probe
            .other_flow_facts(connection, self.current, now, refs)
    }

    fn other_flow_require_access<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        _actor: &'a OtherFlowWorkActor,
        kind: OtherFlowKind,
        id: &'a str,
    ) -> PgWorkFuture<'a, (), BusinessError> {
        self.probe
            .other_flow_require_access(connection, self.current, kind, id)
    }
}

/// Project the sealed authorized context onto the plain facts the
/// `otherFlowWork` source gates bind (the `approval_actor` pattern).
fn other_flow_actor(current: &AuthorizedWorkContext) -> OtherFlowWorkActor {
    let workspace = current.selection().workspace();
    let assignment = current.selection().assignment();
    OtherFlowWorkActor {
        holding_id: current.holding_id().as_str().to_owned(),
        company_id: workspace.company_id.as_str().to_owned(),
        user_id: current.user_id().as_str().to_owned(),
        branch_id: workspace
            .branch_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        department_id: workspace
            .department_id
            .as_ref()
            .map(|id| id.as_str().to_owned()),
        role: assignment.role.clone(),
        beta: current.beta(),
    }
}

/// Report each unavailable label once, first occurrence wins. The
/// retained static gap entry for `otherFlowWork` coexists with its
/// degraded label while the binding checklist is incomplete; the
/// assembly must still report the label exactly once.
/// Every label the assembly can report, in retained job order
/// (`work-items.ts` push order). Domain jobs report their display
/// labels; probe/direct jobs report their `WorkSource` names, as
/// landed. `departmentOverrideWork` keeps its retained slot even
/// though production gating never emits it.
const RETAINED_LABEL_ORDER: &[&str] = &[
    "financeExpansionWork",
    "legalWork",
    "overtimeWork",
    "pmsWork",
    EXPENSE_WORK_LABEL,
    STOCK_COUNT_WORK_LABEL,
    TRANSFER_WORK_LABEL,
    STAFF_TASK_WORK_LABEL,
    LEAVE_WORK_LABEL,
    "employeeRequestWork",
    "departmentOverrideWork",
    "retirementWork",
    "peopleLifecycleWork",
    "organizationChangeWork",
    "companyBusinessAcceptanceWork",
    "posWork",
    "crmWork",
    "supportAlertWork",
    "incidentWork",
    "supportPolicyWork",
    "supportWork",
    "supportSessionWork",
    "maintenanceWork",
    "preventivePlanWork",
    "projectHandoffWork",
    "fieldServiceWork",
    "collaborationActionWork",
    "operationsExceptionWork",
    "learningWork",
    "benefitWork",
    "talentWork",
    "marketingWork",
    "manufacturingWork",
    "customerAccessWork",
    "customerDuplicateWork",
    "customerIdentityWork",
    "customerFollowupWork",
    "supplierBillWork",
    "landedCostWork",
    "rfqWork",
    "supplierPromiseWork",
    "transitWork",
    "qualityWork",
    "qualityAlertWork",
    "supplierBatchWork",
    "refundWork",
    "otherFlowWork",
    "fieldFinancialWork",
];

/// Order assembled unavailable labels by retained job index (the
/// retained snapshot reports gaps in job order). Unknown labels
/// keep their relative order after every registered label; the
/// sort is stable, so equal keys (unknowns) never shuffle.
fn order_unavailable_labels(sources: Vec<&'static str>) -> Vec<&'static str> {
    let mut sources = sources;
    sources.sort_by_key(|label| {
        RETAINED_LABEL_ORDER
            .iter()
            .position(|known| known == label)
            .unwrap_or(usize::MAX)
    });
    sources
}

fn dedupe_unavailable_labels(sources: Vec<&'static str>) -> Vec<&'static str> {
    let mut seen = std::collections::BTreeSet::new();
    sources
        .into_iter()
        .filter(|source| seen.insert(*source))
        .collect()
}

/// Flow-resolution refs for decoration, in item order: one
/// `(work_flow_kind(kind), source_id ?? id)` per non-exempt item.
/// Exempt kinds resolve nothing and keep their facts `None`.
fn enrichment_refs(items: &[WorkItemFact]) -> Vec<(String, String)> {
    items
        .iter()
        .filter_map(|item| {
            work_flow_kind(&item.kind).map(|kind| {
                (
                    kind,
                    item.source_id.clone().unwrap_or_else(|| item.id.clone()),
                )
            })
        })
        .collect()
}

/// Realign probe facts (non-exempt refs only) onto every item;
/// exempt and short positions stay `None` (undecorated).
fn align_enrichment_facts(
    items: &[WorkItemFact],
    facts: &[Option<EnrichedFlowFact>],
) -> Vec<Option<EnrichedFlowFact>> {
    let mut facts = facts.iter().cloned();
    items
        .iter()
        .map(|item| {
            if work_flow_kind(&item.kind).is_some() {
                facts.next().unwrap_or(None)
            } else {
                None
            }
        })
        .collect()
}

fn enrich_item_of(item: &WorkItemFact) -> WorkEnrichItem {
    let presentation = item.presentation.as_ref();
    let vacant = |value: &str| (!value.is_empty()).then(|| value.to_owned());
    WorkEnrichItem {
        kind: item.kind.clone(),
        record_id: item.source_id.clone().unwrap_or_else(|| item.id.clone()),
        queue: match item.queue {
            WorkQueue::Todo => EnrichQueue::Todo,
            WorkQueue::Waiting => EnrichQueue::Waiting,
            WorkQueue::Completed => EnrichQueue::Completed,
        },
        can_act: item.can_act,
        category: match item.category.as_deref() {
            Some("setup") => Some(EnrichCategory::Setup),
            Some("operational") => Some(EnrichCategory::Operational),
            _ => None,
        },
        setup_reason: item.setup_reason.clone(),
        next_action: presentation.and_then(|p| vacant(&p.next_action)),
        responsible_queue: presentation.and_then(|p| vacant(&p.responsible_queue)),
        blocker: presentation.and_then(|p| p.blocker.clone()),
        relationships: item.relationships.clone(),
    }
}

fn apply_decorated(item: &WorkItemFact, decorated: &WorkEnrichItem) -> WorkItemFact {
    let mut item = item.clone();
    item.queue = match decorated.queue {
        EnrichQueue::Todo => WorkQueue::Todo,
        EnrichQueue::Waiting => WorkQueue::Waiting,
        EnrichQueue::Completed => WorkQueue::Completed,
    };
    item.can_act = decorated.can_act;
    item.category = decorated
        .category
        .map(|category| category.as_str().to_owned());
    item.setup_reason = decorated.setup_reason.clone();
    item.relationships = decorated.relationships.clone();
    if let Some(presentation) = item.presentation.as_mut() {
        presentation.next_action = decorated.next_action.clone().unwrap_or_default();
        presentation.responsible_queue = decorated.responsible_queue.clone().unwrap_or_default();
        presentation.blocker = decorated.blocker.clone();
    }
    item
}

/// Apply the retained enrichment decoration to assembled snapshot
/// items (the retained per-job `ports.enrich` point, composed here
/// at assembly). Exempt kinds and `None` facts pass through
/// undecorated exactly (producer contract); a short fact slice
/// leaves the tail undecorated.
fn decorate_snapshot_items(
    items: &[WorkItemFact],
    facts: &[Option<EnrichedFlowFact>],
    actor_user_id: &str,
) -> Vec<WorkItemFact> {
    let enrich_items: Vec<WorkEnrichItem> = items.iter().map(enrich_item_of).collect();
    let decorated = decorate_batch(actor_user_id, &enrich_items, facts);
    items
        .iter()
        .zip(decorated.iter())
        .map(|(item, decorated)| apply_decorated(item, decorated))
        .collect()
}

fn approval_actor(current: &AuthorizedWorkContext) -> ApprovalOversightActor {
    let workspace = current.selection().workspace();
    let assignment = current.selection().assignment();
    ApprovalOversightActor {
        user_id: current.user_id().clone(),
        holding_id: current.holding_id().clone(),
        company_id: workspace.company_id.clone(),
        branch_id: workspace.branch_id.clone(),
        department_id: workspace.department_id.clone(),
        assignment_id: assignment.id.clone(),
        scope_kind: match assignment.scope_kind {
            WorkScopeKind::Holding => "holding",
            WorkScopeKind::Branch => "branch",
            WorkScopeKind::Department => "department",
        }
        .to_owned(),
        permissions: current
            .command_iam_metadata()
            .permissions.to_vec(),
    }
}

fn maintenance_mode(access: &PurchasedAccess) -> MaintenanceProjectionMode {
    MaintenanceProjectionMode {
        history: access.history,
        new_work: access.new_work,
        settle_existing: access.settle_existing,
    }
}

async fn maintenance_projection_modes(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    now: TimestampMillis,
) -> Result<(MaintenanceProjectionMode, MaintenanceProjectionMode), Error> {
    let raw_mode = std::env::var_os("ERPX_ASSETS_PACKAGE_ENFORCEMENT");
    let mode = resolve_assets_package_mode(
        raw_mode
            .as_deref()
            .map(|value| value.to_str().unwrap_or("")),
        || {
            Ok(ResolvedPackageEnvironment::from_trusted_runtime(
                std::env::var("ERPX_ENVIRONMENT").unwrap_or_default(),
            ))
        },
    )?;
    if mode == PackageEnforcementMode::Disabled {
        return Ok((
            MaintenanceProjectionMode::default(),
            MaintenanceProjectionMode::default(),
        ));
    }
    let catalogue = current_package_catalogue()?;
    let company_id = current.selection().workspace().company_id.clone();
    let capabilities = ["assets.maintenance", "assets.preventive"]
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<String>>();
    let mut reader = PgCapabilityDecisionReader::new(company_id, connection, &catalogue);
    let accesses = reader.accesses(&capabilities, mode, now).await?;
    let missing = || {
        PgTransactionError::Business(BusinessError::new(
            FailureKind::Unavailable,
            "WORK_PROJECTION_MAINTENANCE_ACCESS_MISSING",
            "The maintenance package access was not resolved.",
        ))
    };
    let maintenance = accesses
        .get("assets.maintenance")
        .map(maintenance_mode)
        .ok_or_else(missing)?;
    let preventive = accesses
        .get("assets.preventive")
        .map(maintenance_mode)
        .ok_or_else(missing)?;
    Ok((maintenance, preventive))
}

/// Compose the native snapshot from current owner public reads.
///
/// The caller must already hold the retained serializable Holding transaction.
/// The function opens no transaction, reads no HTTP request and grants no
/// authority; each owner read rechecks the selected context and its own scope.
pub async fn read_native_work_snapshot(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    now: TimestampMillis,
) -> Result<NativeWorkSnapshot, Error> {
    read_native_work_snapshot_with_domain_probe(connection, current, now, None).await
}

/// Same composition with the composition-bound domain probe applied. When no
/// probe is bound, every applicable domain source stays an explicit label
/// gap (never an empty successful read); when bound, inapplicable sources
/// (beta/module) are not read at all and read failures degrade by label.
pub async fn read_native_work_snapshot_with_domain_probe(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    now: TimestampMillis,
    probe: Option<&dyn DomainWorkProbe>,
) -> Result<NativeWorkSnapshot, Error> {
    read_native_work_snapshot_with_options(
        connection,
        current,
        now,
        probe,
        WorkSnapshotOptions::default(),
    )
    .await
}

/// Same composition with additive snapshot options. The tenant
/// module set, when supplied, drives production applicability for
/// the unavailable-label computation and the field-financial /
/// other-flow job gates; per-source actor semantics (beta
/// construction, module gates on owner reads) are unchanged.
pub async fn read_native_work_snapshot_with_options(
    connection: &mut PgConnection,
    current: &AuthorizedWorkContext,
    now: TimestampMillis,
    probe: Option<&dyn DomainWorkProbe>,
    options: WorkSnapshotOptions<'_>,
) -> Result<NativeWorkSnapshot, Error> {
    let actor = approval_actor(current);
    let mut degraded_sources: Vec<&'static str> = Vec::new();
    let approvals = if actor.has("organization.manage")
        && actor.scope_kind == "holding"
        && actor.branch_id.is_none()
        && actor.department_id.is_none()
    {
        let mut repository = PgApprovalOversight::new(connection);
        match approval_queue(&mut repository, &actor, now.get()).await {
            Ok(queue) => queue.approvals,
            // `otherFlowWork` is already in the explicit gap list: the native
            // snapshot never claims the Workflow enrichment source.
            Err(error) if source_unavailable(&error) => Vec::new(),
            Err(error) => return Err(error),
        }
    } else {
        Vec::new()
    };
    let mut items = approval_items(&approvals);

    if !current.beta()
        && current
            .modules()
            .iter()
            .any(|module| module == "maintenance")
        && current.has_permission("records.read")
    {
        let (maintenance_mode, preventive_mode) =
            match maintenance_projection_modes(&mut *connection, current, now).await {
                Ok(modes) => (Some(modes.0), Some(modes.1)),
                Err(error) if source_unavailable(&error) => {
                    degraded_sources.push("maintenanceWork");
                    degraded_sources.push("preventivePlanWork");
                    (None, None)
                }
                Err(error) => return Err(error),
            };
        let workspace = match maintenance_mode {
            Some(mode) if mode.history => {
                match read_maintenance_workspace(&mut *connection, current, now).await {
                    Ok(workspace) => Some((workspace, mode)),
                    Err(error) if source_unavailable(&error) => {
                        degraded_sources.push("maintenanceWork");
                        None
                    }
                    Err(error) => return Err(error),
                }
            }
            _ => None,
        };
        let plans = match preventive_mode {
            Some(mode) if mode.history => {
                match read_maintenance_plans(&mut *connection, current, now).await {
                    Ok(plans) => Some((plans, mode)),
                    Err(error) if source_unavailable(&error) => {
                        degraded_sources.push("preventivePlanWork");
                        None
                    }
                    Err(error) => return Err(error),
                }
            }
            _ => None,
        };
        if let Some((workspace, mode)) = workspace {
            items.extend(maintenance_items(
                &workspace.items,
                current.user_id().as_str(),
                current.has_permission("records.review"),
                mode,
            ));
        }
        if let Some((plans, mode)) = plans {
            items.extend(preventive_plan_items(
                &plans,
                current.user_id().as_str(),
                current.has_permission("records.write"),
                current.has_permission("records.review"),
                now.get(),
                mode,
            ));
        }
    }

    if current.has_permission("organization.manage")
        && current.selection().assignment().scope_kind == WorkScopeKind::Holding
        && current.selection().workspace().branch_id.is_none()
        && current.selection().workspace().department_id.is_none()
    {
        let selected = current.selection();
        let workspace = selected.workspace();
        let assignment = selected.assignment();
        let actor = OrganizationCommandActor {
            holding_id: current.holding_id().clone(),
            command: OrganizationCommand {
                user_id: current.user_id().clone(),
                assignment_id: assignment.id.clone(),
                role: assignment.role.clone(),
                company_id: workspace.company_id.clone(),
                branch_id: workspace
                    .branch_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                department_id: workspace
                    .department_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
                authority: Some(OrganizationAuthority {
                    session_id: current.session_id().as_str().to_owned(),
                    revision: selected.revision(),
                    assignment_version: assignment.version,
                }),
                iam_json: CommandJson::from_serializable(&project_command_iam(current)?)
                    .map_err(PgTransactionError::Business)?
                    .as_str()
                    .to_owned(),
                assignment_scope_kind: match assignment.scope_kind {
                    WorkScopeKind::Holding => "holding",
                    WorkScopeKind::Branch => "branch",
                    WorkScopeKind::Department => "department",
                }
                .to_owned(),
                assignment_scope_node_id: assignment
                    .scope_node_id
                    .as_ref()
                    .map(|id| id.as_str().to_owned()),
            },
            modules: current.modules().to_vec(),
            permissions: current.command_iam_metadata().permissions.clone(),
        };
        let mut repository = PgOrganizationNodes::new(&mut *connection);
        let workspace =
            match read_workspace(&mut repository, &actor, &ChangeFilters::default()).await {
                Ok(workspace) => Some(workspace),
                Err(error) if source_unavailable(&error) => {
                    degraded_sources.push("organizationChangeWork");
                    None
                }
                Err(error) => return Err(error),
            };
        if let Some(workspace) = workspace {
            items.extend(organization_workspace_change_items(
                &workspace.node_changes,
                current.user_id().as_str(),
                current.selection().workspace().company_id.as_str(),
            ));
        }
    }

    // Retained job construction: built only for non-beta actors behind
    // the production `organization` module gate. When not applicable the
    // source is absent, never unavailable; the owner port itself denies
    // to empty for beta/branch/department/non-Holding/no-manage actors.
    if domain_source_applicable(current.beta(), current.modules(), "organization", true) {
        let selected = current.selection();
        let workspace = selected.workspace();
        let assignment = selected.assignment();
        let actor = CompanyBusinessAcceptanceWorkActor {
            user_id: current.user_id().as_str().to_owned(),
            company_id: workspace.company_id.as_str().to_owned(),
            assignment_id: assignment.id.as_str().to_owned(),
            branch_id: workspace
                .branch_id
                .as_ref()
                .map(|id| id.as_str().to_owned()),
            department_id: workspace
                .department_id
                .as_ref()
                .map(|id| id.as_str().to_owned()),
            scope_kind: match assignment.scope_kind {
                WorkScopeKind::Holding => "holding",
                WorkScopeKind::Branch => "branch",
                WorkScopeKind::Department => "department",
            }
            .to_owned(),
            beta: current.beta(),
            has_organization_manage: current.has_permission("organization.manage"),
            person_user_ids: current
                .command_iam_metadata()
                .person_user_ids
                .iter()
                .map(|id| id.as_str().to_owned())
                .collect(),
        };
        match read_company_business_acceptance_work_rows(&mut *connection, &actor, now.get()).await
        {
            Ok(rows) => items.extend(company_business_acceptance_items(&rows, &actor)),
            Err(error) if source_unavailable(&error) => {
                degraded_sources.push("companyBusinessAcceptanceWork");
            }
            Err(error) => return Err(error),
        }
    }

    if let Some(probe) = probe {
        let workspace = current.selection().workspace();
        let branch_id = workspace.branch_id.as_ref().map(|id| id.as_str());
        let department_id = workspace.department_id.as_ref().map(|id| id.as_str());
        let actor_user_id = current.user_id().as_str();
        let beta = current.beta();
        let modules = current.modules();
        let same_person = |id: &str| current.same_person_user_raw(id);
        let person_user_ids: Vec<String> = current
            .command_iam_metadata()
            .person_user_ids
            .iter()
            .map(|id| id.as_str().to_owned())
            .collect();
        if domain_source_applicable(beta, modules, "people_payroll", false) {
            match probe.expense_rows(connection, current, now).await {
                Ok(rows) => {
                    items.extend(expense_items(
                        &rows,
                        &ExpenseWorkAuthority {
                            actor_user_id,
                            can_post_expenses: current.has_permission("expense.approve"),
                            can_pay: current.has_permission("finance.pay"),
                            can_manage_iam: current.has_permission("iam.manage"),
                            finance_scope: branch_id.is_none() && department_id.is_none(),
                            same_person: &same_person,
                        },
                    ));
                }
                Err(error) if source_unavailable(&error) => {
                    degraded_sources.push(EXPENSE_WORK_LABEL);
                }
                Err(error) => return Err(error),
            }
        }
        // The retained domain port gates both Inventory lists on
        // `canReadCounts` (no department scope + `inventory.read`); without
        // it the sources read empty, they do not degrade.
        let can_read_counts = department_id.is_none() && current.has_permission("inventory.read");
        if can_read_counts && domain_source_applicable(beta, modules, "inventory", true) {
            match probe.stock_count_rows(connection, current, now).await {
                Ok(rows) => {
                    items.extend(stock_count_items(
                        &rows,
                        &StockCountWorkAuthority {
                            actor_user_id,
                            can_prepare: department_id.is_none()
                                && current.has_permission("inventory.prepare"),
                            can_approve: department_id.is_none()
                                && branch_id.is_none()
                                && current.has_permission("inventory.approve"),
                            same_person: &same_person,
                        },
                    ));
                }
                Err(error) if source_unavailable(&error) => {
                    degraded_sources.push(STOCK_COUNT_WORK_LABEL);
                }
                Err(error) => return Err(error),
            }
            match probe.transfer_rows(connection, current, now).await {
                Ok(rows) => {
                    items.extend(transfer_items(
                        &rows,
                        &TransferWorkAuthority {
                            actor_user_id,
                            branch_id,
                            can_prepare: department_id.is_none()
                                && current.has_permission("inventory.prepare"),
                            can_review: department_id.is_none()
                                && current.has_permission("inventory.transfer.review"),
                            same_person: &same_person,
                        },
                    ));
                }
                Err(error) if source_unavailable(&error) => {
                    degraded_sources.push(TRANSFER_WORK_LABEL);
                }
                Err(error) => return Err(error),
            }
        }
        if domain_source_applicable(beta, modules, "operations", false) {
            match probe.staff_task_rows(connection, current, now).await {
                Ok(rows) => items.extend(staff_task_items(&rows, actor_user_id)),
                Err(error) if source_unavailable(&error) => {
                    degraded_sources.push(STAFF_TASK_WORK_LABEL);
                }
                Err(error) => return Err(error),
            }
        }
        if domain_source_applicable(beta, modules, "people_payroll", true) {
            match probe.leave_rows(connection, current, now).await {
                Ok(rows) => items.extend(leave_items(&rows, actor_user_id)),
                Err(error) if source_unavailable(&error) => {
                    degraded_sources.push(LEAVE_WORK_LABEL);
                }
                Err(error) => return Err(error),
            }
        }

        if domain_source_applicable(beta, modules, "finance", true) {
            match probe.finance_expansion_rows(connection, current, now).await {
                Ok(work) => {
                    let assignment = current.selection().assignment();
                    let actor = FinanceExpansionWorkActor {
                        user_id: actor_user_id.to_owned(),
                        company_id: workspace.company_id.as_str().to_owned(),
                        scope_kind: match assignment.scope_kind {
                            WorkScopeKind::Holding => "holding",
                            WorkScopeKind::Branch => "branch",
                            WorkScopeKind::Department => "department",
                        }
                        .to_owned(),
                        person_user_ids: person_user_ids.clone(),
                        has_finance_read: current.has_permission("finance.read"),
                        has_finance_write: current.has_permission("finance.write"),
                        has_finance_approve: current.has_permission("finance.approve"),
                    };
                    items.extend(finance_expansion_items(&work, &actor));
                }
                Err(error) if source_unavailable(&error) => {
                    degraded_sources.push("financeExpansionWork");
                }
                Err(error) => return Err(error),
            }
        }
        if domain_source_applicable(beta, modules, "legal", false) {
            match probe.legal_rows(connection, current, now).await {
                Ok(work) => {
                    items.extend(legal_items(
                        &work,
                        actor_user_id,
                        &LegalWorkAuthority {
                            can_read: current.has_permission("legal.read"),
                            can_edit: current.has_permission("legal.edit"),
                            can_approve: current.has_permission("legal.approve"),
                        },
                    ));
                }
                Err(error) if source_unavailable(&error) => {
                    degraded_sources.push("legalWork");
                }
                Err(error) => return Err(error),
            }
        }
        if domain_source_applicable(beta, modules, "people_payroll", true) {
            let rows = probe_rows(
                probe.overtime_rows(connection, current, now),
                "overtimeWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(overtime_items(&rows));
        }
        if domain_source_applicable(beta, modules, "pms", true) {
            match probe.pms_rows(connection, current, now).await {
                Ok(work) => items.extend(pms_items(&work)),
                Err(error) if source_unavailable(&error) => {
                    degraded_sources.push("pmsWork");
                }
                Err(error) => return Err(error),
            }
        }
        if domain_source_applicable(beta, modules, "people_payroll", false) {
            let rows = probe_rows(
                probe.employee_request_rows(connection, current, now),
                "employeeRequestWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(employee_request_items(&rows));
        }
        // Never consulted in the native snapshot: retained production
        // construction always splices this job out (see
        // `department_override_applicable`).
        if department_override_applicable() {
            let rows = probe_rows(
                probe.department_override_rows(connection, current, now),
                "departmentOverrideWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(department_override_items(&rows));
        }
        if domain_source_applicable(beta, modules, "people_payroll", true) {
            let rows = probe_rows(
                probe.retirement_rows(connection, current, now),
                "retirementWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(retirement_items(&rows));
        }
        if domain_source_applicable(beta, modules, "identity_access", true) {
            let rows = probe_rows(
                probe.people_lifecycle_rows(connection, current, now),
                "peopleLifecycleWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(people_lifecycle_items(&rows));
        }
        if domain_source_applicable(beta, modules, "pos", true) {
            match probe.pos_rows(connection, current, now).await {
                Ok(work) => items.extend(pos_items(&work)),
                Err(error) if source_unavailable(&error) => {
                    degraded_sources.push("posWork");
                }
                Err(error) => return Err(error),
            }
        }
        if domain_source_applicable(beta, modules, "crm", true) {
            let rows = probe_rows(
                probe.crm_rows(connection, current, now),
                "crmWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(crm_items(&rows));
        }
        if domain_source_applicable(beta, modules, "support", true) {
            let tickets = probe_rows(
                probe.support_ticket_rows(connection, current, now),
                "supportWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(support_ticket_items(&tickets));
            let incidents = probe_rows(
                probe.support_incident_rows(connection, current, now),
                "incidentWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(support_incident_items(&incidents));
            let sessions = probe_rows(
                probe.support_session_rows(connection, current, now),
                "supportSessionWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(support_session_items(&sessions));
            match probe.support_alert_rows(connection, current, now).await {
                Ok(work) => {
                    items.extend(support_alert_items(
                        &work,
                        &SupportAlertAuthority {
                            can_read: current.has_permission("support.read"),
                            can_manage: current.has_permission("support.manage"),
                        },
                    ));
                }
                Err(error) if source_unavailable(&error) => {
                    degraded_sources.push("supportAlertWork");
                }
                Err(error) => return Err(error),
            }
            let policies = probe_rows(
                probe.support_policy_rows(connection, current, now),
                "supportPolicyWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(support_policy_items(&policies));
        }
        if domain_source_applicable(beta, modules, "projects", true) {
            let rows = probe_rows(
                probe.project_handoff_rows(connection, current, now),
                "projectHandoffWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(project_handoff_items(&rows));
        }
        if domain_source_applicable(beta, modules, "field_service", true) {
            let rows = probe_rows(
                probe.field_service_rows(connection, current, now),
                "fieldServiceWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(field_service_items(&rows));
        }
        // The retained Collaboration, Operations-exception, Learning and
        // Marketing owner reads return an empty queue without
        // `records.read`; the bound probe is not consulted for them.
        let can_read_records = current.has_permission("records.read");
        if can_read_records && domain_source_applicable(beta, modules, "collaboration", true) {
            let rows = probe_rows(
                probe.collaboration_action_rows(connection, current, now),
                "collaborationActionWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(collaboration_action_items(&rows));
        }
        if can_read_records && domain_source_applicable(beta, modules, "operations", true) {
            let rows = probe_rows(
                probe.operations_exception_rows(connection, current, now),
                "operationsExceptionWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(operation_exception_items(&rows));
        }
        if can_read_records && domain_source_applicable(beta, modules, "learning", true) {
            let rows = probe_rows(
                probe.learning_assignment_rows(connection, current, now),
                "learningWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(learning_assignment_items(
                &rows,
                actor_user_id,
                current.has_permission("records.review"),
            ));
        }
        if domain_source_applicable(beta, modules, "benefits", true) {
            match probe.benefit_rows(connection, current, now).await {
                Ok(work) => {
                    let actor_person_id = current
                        .person_id()
                        .map(|id| id.as_str())
                        .unwrap_or_default();
                    let mut facts = benefit_election_items(
                        &work.rows,
                        actor_person_id,
                        actor_user_id,
                        current.has_permission("benefits.review"),
                    );
                    redact_benefit_items(&mut facts, work.settle_existing);
                    items.extend(facts);
                }
                Err(error) if source_unavailable(&error) => {
                    degraded_sources.push("benefitWork");
                }
                Err(error) => return Err(error),
            }
        }
        if domain_source_applicable(beta, modules, "talent", true) {
            let rows = probe_rows(
                probe.talent_rows(connection, current, now),
                "talentWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(talent_items(&rows));
        }
        if can_read_records && domain_source_applicable(beta, modules, "marketing", true) {
            let rows = probe_rows(
                probe.marketing_candidate_rows(connection, current, now),
                "marketingWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(marketing_candidate_items(&rows, actor_user_id));
        }
        if domain_source_applicable(beta, modules, "manufacturing", true) {
            let rows = probe_rows(
                probe.manufacturing_rows(connection, current, now),
                "manufacturingWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(manufacturing_items(&rows));
        }
        if domain_source_applicable(beta, modules, "crm", true) {
            let rows = probe_rows(
                probe.customer_followup_rows(connection, current, now),
                "customerFollowupWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(customer_followup_items(&rows));
        }
        if domain_source_applicable(beta, modules, "customer_authority", true) {
            match probe.customer_access_rows(connection, current, now).await {
                Ok(work) => {
                    let mut facts = customer_access_items(
                        &work.rows,
                        actor_user_id,
                        &CustomerAccessAuthority {
                            can_read: current.has_permission("commerce.read"),
                            can_sales: current.has_permission("commerce.sales"),
                            can_approve: current.has_permission("commerce.approve"),
                        },
                        now.get(),
                    );
                    redact_customer_access_items(&mut facts, work.purchase_new_work);
                    items.extend(facts);
                }
                Err(error) if source_unavailable(&error) => {
                    degraded_sources.push("customerAccessWork");
                }
                Err(error) => return Err(error),
            }
            let rows = probe_rows(
                probe.customer_duplicate_rows(connection, current, now),
                "customerDuplicateWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(customer_duplicate_items(
                &rows,
                actor_user_id,
                &CustomerDuplicateAuthority {
                    can_read: current.has_permission("commerce.read"),
                    can_sales: current.has_permission("commerce.sales"),
                    can_approve: current.has_permission("commerce.approve"),
                },
            ));
            let rows = probe_rows(
                probe.customer_identity_rows(connection, current, now),
                "customerIdentityWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(customer_identity_items(
                &rows,
                actor_user_id,
                &CustomerIdentityAuthority {
                    can_read: current.has_permission("commerce.read"),
                    can_sales: current.has_permission("commerce.sales"),
                    can_approve: current.has_permission("commerce.approve"),
                },
            ));
        }
        if domain_source_applicable(beta, modules, "procurement", true) {
            match probe.supplier_bill_rows(connection, current, now).await {
                Ok(work) => {
                    let actor = SupplierBillWorkActor {
                        user_id: actor_user_id.to_owned(),
                        company_id: workspace.company_id.as_str().to_owned(),
                        branch_id: branch_id.map(str::to_owned),
                        department_id: department_id.map(str::to_owned),
                        person_user_ids: person_user_ids.clone(),
                        has_finance_read: current.has_permission("finance.read"),
                        has_finance_write: current.has_permission("finance.write"),
                        has_finance_approve: current.has_permission("finance.approve"),
                        has_commerce_read: current.has_permission("commerce.read"),
                    };
                    items.extend(supplier_bill_items(&work, &actor));
                }
                Err(error) if source_unavailable(&error) => {
                    degraded_sources.push("supplierBillWork");
                }
                Err(error) => return Err(error),
            }
        }
        if domain_source_applicable(beta, modules, "inventory", true) {
            let rows = probe_rows(
                probe.landed_cost_rows(connection, current, now),
                "landedCostWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(landed_cost_items(&rows));
        }
        if domain_source_applicable(beta, modules, "procurement", true) {
            let rows = probe_rows(
                probe.rfq_rows(connection, current, now),
                "rfqWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(rfq_items(&rows));
            let rows = probe_rows(
                probe.supplier_promise_rows(connection, current, now),
                "supplierPromiseWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(supplier_promise_items(&rows));
        }
        if domain_source_applicable(beta, modules, "inventory", true) {
            let rows = probe_rows(
                probe.transit_rows(connection, current, now),
                "transitWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(transit_items(&rows));
        }
        if domain_source_applicable(beta, modules, "quality", true) {
            let rows = probe_rows(
                probe.quality_hold_rows(connection, current, now),
                "qualityWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(quality_hold_items(
                &rows,
                &QualityWorkAuthority {
                    can_read: current.has_permission("quality.read"),
                    department_scope: department_id.is_some(),
                    can_inspect: current.has_permission("quality.inspect"),
                    can_release: current.has_permission("quality.release"),
                    same_person: &same_person,
                },
            ));
            let rows = probe_rows(
                probe.quality_alert_rows(connection, current, now),
                "qualityAlertWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(quality_alert_items(
                &rows,
                &QualityAlertAuthority {
                    can_read: current.has_permission("quality.read"),
                    department_scope: department_id.is_some(),
                    can_inspect: current.has_permission("quality.inspect"),
                    can_release: current.has_permission("quality.release"),
                },
            ));
        }
        if domain_source_applicable(beta, modules, "procurement", true) {
            let rows = probe_rows(
                probe.supplier_batch_rows(connection, current, now),
                "supplierBatchWork",
                &mut degraded_sources,
            )
            .await?;
            items.extend(supplier_batch_items(&rows));
        }
        if domain_source_applicable(beta, modules, "sales", true) {
            match probe.refund_rows(connection, current, now).await {
                Ok(work) => {
                    let actor = RefundWorkActor {
                        user_id: actor_user_id.to_owned(),
                        company_id: workspace.company_id.as_str().to_owned(),
                        branch_id: branch_id.map(str::to_owned),
                        department_id: department_id.map(str::to_owned),
                        person_user_ids: person_user_ids.clone(),
                        has_finance_read: current.has_permission("finance.read"),
                        has_finance_approve: current.has_permission("finance.approve"),
                        has_finance_pay: current.has_permission("finance.pay"),
                    };
                    items.extend(refund_items(&work, &actor));
                }
                Err(error) if source_unavailable(&error) => {
                    degraded_sources.push("refundWork");
                }
                Err(error) => return Err(error),
            }
        }
        // Retained job gate: built for any actor with no module gate;
        // beta is handled inside the source before any read. The
        // static `otherFlowWork` gap entry remains until composition
        // binds every kind plus the producer current-key/state
        // projection; the assembly dedupe keeps the label single
        // meanwhile (bound success still reports the static entry).
        // With a tenant set supplied, the retained production splice
        // (`Commercial and financial workflows: finance`) applies.
        if options
            .tenant_enabled_modules
            .is_none_or(|tenant| tenant.iter().any(|module| module == "finance"))
        {
            let adapter = DomainOtherFlowProbe { probe, current };
            match other_flow_work(connection, &adapter, &other_flow_actor(current), now, false)
                .await
            {
                Ok(facts) => items.extend(facts),
                Err(error) if source_unavailable(&error) => {
                    degraded_sources.push("otherFlowWork");
                }
                Err(error) => return Err(error),
            }
        }
        // Retained job gate: built for any actor (beta included) holding
        // both `finance.read` and `module.finance.read`, behind the
        // production `finance` module. Owner mapper Conflicts propagate
        // fail-closed below; they are never degraded to an empty source.
        if field_financial_applicable(
            beta,
            modules,
            options.tenant_enabled_modules,
            current.has_permission("finance.read"),
            current.has_permission("module.finance.read"),
        ) {
            match probe.field_financial_rows(connection, current, now).await {
                Ok(work) => {
                    let actor = FieldFinancialWorkActor {
                        user_id: actor_user_id.to_owned(),
                        company_id: workspace.company_id.as_str().to_owned(),
                        branch_id: branch_id.map(str::to_owned),
                        department_id: department_id.map(str::to_owned),
                        has_finance_read: current.has_permission("finance.read"),
                        has_module_finance_read: current.has_permission("module.finance.read"),
                    };
                    let facts = field_financial_work_items(&work, &actor)
                        .map_err(PgTransactionError::Business)?;
                    items.extend(facts);
                }
                Err(error) if source_unavailable(&error) => {
                    degraded_sources.push("fieldFinancialWork");
                }
                Err(error) => return Err(error),
            }
        }

        // Retained per-job enrichment point, composed at assembly:
        // resolve one enriched fact per non-exempt item and apply
        // the Workflow decoration. Unbound/unresolved facts keep
        // every item undecorated (behavior unchanged); a 403/404
        // batch refusal does the same. Other failures fail closed.
        {
            let refs = enrichment_refs(&items);
            if !refs.is_empty() {
                let facts = match probe
                    .enriched_flow_facts(connection, current, now, &refs)
                    .await
                {
                    Ok(facts) => facts,
                    Err(PgTransactionError::Business(error))
                        if matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound) =>
                    {
                        vec![None; refs.len()]
                    }
                    Err(error) => return Err(error),
                };
                let facts = align_enrichment_facts(&items, &facts);
                items = decorate_snapshot_items(&items, &facts, current.user_id().as_str());
            }
        }
    }

    let mut unavailable_sources = UNAVAILABLE_SOURCES.to_vec();
    unavailable_sources.retain(|source| {
        !matches!(
            *source,
            "maintenanceWork"
                | "preventivePlanWork"
                | "organizationChangeWork"
                | "companyBusinessAcceptanceWork"
                | "financeExpansionWork"
                | "overtimeWork"
                | "supplierBillWork"
                | "refundWork"
                | "posWork"
                | "projectHandoffWork"
                | "talentWork"
                | "manufacturingWork"
                | "landedCostWork"
                | "pmsWork"
                | "employeeRequestWork"
                | "departmentOverrideWork"
                | "fieldFinancialWork"
                | "crmWork"
                | "customerFollowupWork"
                | "transitWork"
                | "rfqWork"
                | "supplierPromiseWork"
                | "retirementWork"
                | "supplierBatchWork"
                | "peopleLifecycleWork"
        )
    });
    // Production applicability consumes the tenant set when supplied
    // (retained production filter); otherwise today's actor-module
    // behavior is preserved exactly.
    let label_modules: &[String] = options
        .tenant_enabled_modules
        .unwrap_or_else(|| current.modules());
    unavailable_sources.extend(domain_unavailable_labels(
        current.beta(),
        label_modules,
        probe.is_some(),
    ));
    unavailable_sources.extend(probe_work_unavailable_labels(
        current.beta(),
        label_modules,
        probe.is_some(),
    ));
    // Read failures stay visible as the exact source gap. The caller renders an
    // unknown Work count and an incomplete attention list from these labels; it
    // never renders the successful empty snapshot a failure would otherwise fake.
    unavailable_sources.extend(degraded_sources);
    let unavailable_sources =
        order_unavailable_labels(dedupe_unavailable_labels(unavailable_sources));
    // The retained snapshot returns `mergeWorkItems(rows)`; compose the same
    // duplicate/quality-alert merge before handing facts to any consumer.
    Ok(NativeWorkSnapshot {
        items: merge_work_items(&items),
        unavailable_sources,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_owner_unavailability_degrades_and_tenant_failures_still_fail_closed() {
        let down = BusinessError::new(FailureKind::Unavailable, "OWNER_DOWN", "owner down");
        assert!(source_unavailable(&PgTransactionError::Business(down)));
        assert!(source_unavailable(&PgTransactionError::Persistence(
            sqlx::Error::PoolClosed.into()
        )));
        for kind in [
            FailureKind::Unauthenticated,
            FailureKind::Forbidden,
            FailureKind::NotFound,
            FailureKind::Conflict,
            FailureKind::InvalidInput,
        ] {
            let error = BusinessError::new(kind, "TENANT_FAILURE", "tenant failure");
            assert!(!source_unavailable(&PgTransactionError::Business(error)));
        }
    }

    #[test]
    fn maintenance_modes_keep_each_capability_axes_independent() {
        use erpx_commercial_server::public::capability_decision::PurchasedAccessCodes;
        use erpx_commercial_server::public::purchases::PackageDecisionCode;
        let access = |history: bool, new_work: bool, settle_existing: bool| PurchasedAccess {
            history,
            new_work,
            settle_existing,
            revision: "rev".into(),
            codes: PurchasedAccessCodes {
                history: PackageDecisionCode::Granted,
                new_work: PackageDecisionCode::Granted,
                settle_existing: PackageDecisionCode::Granted,
            },
        };
        let maintenance = maintenance_mode(&access(true, true, false));
        let preventive = maintenance_mode(&access(false, false, true));
        assert_eq!(
            maintenance,
            MaintenanceProjectionMode {
                history: true,
                new_work: true,
                settle_existing: false,
            }
        );
        assert_eq!(
            preventive,
            MaintenanceProjectionMode {
                history: false,
                new_work: false,
                settle_existing: true,
            }
        );
    }

    /// The retained TypeScript work reader union. Composed sources are removed
    /// from the unavailable list; every other source must stay explicit.
    const ALL_SOURCES: &[&str] = &[
        "fieldFinancialWork",
        "financeExpansionWork",
        "legalWork",
        "organizationChangeWork",
        "companyBusinessAcceptanceWork",
        "posWork",
        "crmWork",
        "supportAlertWork",
        "incidentWork",
        "supportPolicyWork",
        "supportWork",
        "supportSessionWork",
        "maintenanceWork",
        "preventivePlanWork",
        "projectHandoffWork",
        "fieldServiceWork",
        "collaborationActionWork",
        "operationsExceptionWork",
        "learningWork",
        "benefitWork",
        "talentWork",
        "marketingWork",
        "manufacturingWork",
        "customerAccessWork",
        "customerDuplicateWork",
        "customerIdentityWork",
        "customerFollowupWork",
        "supplierBillWork",
        "landedCostWork",
        "rfqWork",
        "supplierPromiseWork",
        "transitWork",
        "qualityWork",
        "qualityAlertWork",
        "supplierBatchWork",
        "refundWork",
        "overtimeWork",
        "pmsWork",
        "employeeRequestWork",
        "departmentOverrideWork",
        "retirementWork",
        "peopleLifecycleWork",
        "otherFlowWork",
    ];

    #[test]
    fn unavailable_sources_are_exactly_the_non_composed_reader_union() {
        let expected = ALL_SOURCES
            .iter()
            .copied()
            .filter(|source| {
                !matches!(
                    *source,
                    "maintenanceWork"
                        | "preventivePlanWork"
                        | "organizationChangeWork"
                        | "companyBusinessAcceptanceWork"
                        | "financeExpansionWork"
                        | "overtimeWork"
                        | "supplierBillWork"
                        | "refundWork"
                        | "posWork"
                        | "projectHandoffWork"
                        | "talentWork"
                        | "manufacturingWork"
                        | "landedCostWork"
                        | "pmsWork"
                        | "employeeRequestWork"
                        | "departmentOverrideWork"
                        | "fieldFinancialWork"
                        | "crmWork"
                        | "customerFollowupWork"
                        | "transitWork"
                        | "rfqWork"
                        | "supplierPromiseWork"
                        | "retirementWork"
                        | "supplierBatchWork"
                        | "peopleLifecycleWork"
                        | "legalWork"
                        | "supportAlertWork"
                        | "supportPolicyWork"
                        | "incidentWork"
                        | "supportWork"
                        | "supportSessionWork"
                        | "fieldServiceWork"
                        | "collaborationActionWork"
                        | "operationsExceptionWork"
                        | "learningWork"
                        | "benefitWork"
                        | "marketingWork"
                        | "customerDuplicateWork"
                        | "customerAccessWork"
                        | "customerIdentityWork"
                        | "qualityWork"
                        | "qualityAlertWork"
                )
            })
            .collect::<Vec<_>>();
        assert_eq!(UNAVAILABLE_SOURCES, expected.as_slice());
        let mut unique = std::collections::BTreeSet::new();
        assert!(
            UNAVAILABLE_SOURCES
                .iter()
                .all(|source| unique.insert(*source))
        );
    }

    #[test]
    fn unavailable_labels_are_reported_once() {
        // Static gap entry plus a degraded duplicate collapses to one
        // report, first occurrence wins, order otherwise preserved.
        assert_eq!(
            dedupe_unavailable_labels(vec!["otherFlowWork", "supportWork", "otherFlowWork"]),
            vec!["otherFlowWork", "supportWork"]
        );
        assert_eq!(
            dedupe_unavailable_labels(vec!["supportWork", "otherFlowWork", "otherFlowWork"]),
            vec!["supportWork", "otherFlowWork"]
        );
        assert!(dedupe_unavailable_labels(Vec::new()).is_empty());
        assert_eq!(UNAVAILABLE_SOURCES, &["otherFlowWork"]);
    }

    fn snapshot_item(kind: &str, id: &str, source_id: Option<&str>) -> WorkItemFact {
        WorkItemFact {
            category: None,
            setup_reason: None,
            id: id.into(),
            kind: kind.into(),
            queue: WorkQueue::Todo,
            can_act: None,
            action_kind: None,
            relationships: vec!["assigned".into(), "approval".into(), "requested".into()],
            updated_at: 1,
            source_id: source_id.map(str::to_owned),
            presentation: Some(
                crate::domain::work_card_availability::WorkItemPresentation {
                    title: "Title".into(),
                    detail: "Detail".into(),
                    status: "submitted".into(),
                    due_at: None,
                    responsible_queue: String::new(),
                    next_action: String::new(),
                    blocker: None,
                },
            ),
            href: "/work".into(),
        }
    }

    fn flow_fact() -> EnrichedFlowFact {
        EnrichedFlowFact {
            can_act: false,
            has_current: true,
            current_action: Some("Review".into()),
            current_team_name: Some("Finance".into()),
            current_primary: Some(erpx_workflow_server::public::flow_work::EnrichedPrimary {
                user_id: "reviewer".into(),
                name: "Reviewer".into(),
            }),
            blocker: None,
            step_primary_user_ids: vec!["reviewer".into()],
            history_actor_names: Vec::new(),
            history_actor_user_ids: Vec::new(),
            can_manage: false,
            current_key: Some("in_review".into()),
            state: Some("submitted".into()),
            route_blocked_reason: None,
        }
    }

    #[test]
    fn decoration_applies_retained_field_table() {
        let items = vec![snapshot_item("order", "order-1", Some("order-1"))];
        let decorated = decorate_snapshot_items(&items, &[Some(flow_fact())], "owner");
        let item = &decorated[0];
        assert_eq!(item.queue, WorkQueue::Waiting);
        assert_eq!(item.can_act, Some(false));
        assert_eq!(item.relationships, vec!["requested".to_owned()]);
        assert_eq!(item.category.as_deref(), Some("operational"));
        assert_eq!(item.setup_reason, None);
        let presentation = item.presentation.as_ref().unwrap();
        assert_eq!(presentation.responsible_queue, "Finance / Reviewer");
        assert_eq!(presentation.next_action, "Review");
    }

    #[test]
    fn decoration_setup_category_and_none_passthrough() {
        let mut setup_fact = flow_fact();
        setup_fact.has_current = false;
        setup_fact.current_primary = None;
        setup_fact.blocker = Some("setup-reason".into());
        let items = vec![snapshot_item("invoice", "inv-1", None)];
        let decorated = decorate_snapshot_items(&items, &[Some(setup_fact)], "owner");
        assert_eq!(decorated[0].category.as_deref(), Some("setup"));
        assert_eq!(decorated[0].setup_reason.as_deref(), Some("setup-reason"));
        assert_eq!(decorated[0].queue, WorkQueue::Todo);

        let undecorated = decorate_snapshot_items(&items, &[None], "owner");
        assert_eq!(undecorated, items);
    }

    #[test]
    fn decoration_exempt_kinds_pass_through() {
        let items = vec![snapshot_item("legal", "legal-1", None)];
        let decorated = decorate_snapshot_items(&items, &[Some(flow_fact())], "owner");
        assert_eq!(decorated, items);
    }

    #[test]
    fn enrichment_refs_skip_exempt_and_prefer_source_id() {
        let items = vec![
            snapshot_item("order", "order:1", Some("order-1")),
            snapshot_item("legal", "legal-1", None),
            snapshot_item("invoice", "inv-1", None),
        ];
        assert_eq!(
            enrichment_refs(&items),
            vec![
                ("order".to_owned(), "order-1".to_owned()),
                ("invoice".to_owned(), "inv-1".to_owned()),
            ]
        );
        let aligned = align_enrichment_facts(&items, &[Some(flow_fact())]);
        assert!(aligned[0].is_some());
        assert!(aligned[1].is_none());
        assert!(aligned[2].is_none());
    }

    /// Unbound-probe labels follow the retained job order
    /// (`work-items.ts`): finance expansion, legal, overtime, hotel,
    /// employee requests, retirement, people lifecycle, then the
    /// beta-skipped run in customer-access → follow-up → supplier →
    /// quality → batch order, refunds, and field-financial last.
    /// Beta leaves only the never-beta-skipped probe sources.
    #[test]
    fn probe_unavailable_labels_follow_retained_job_order() {
        let all = modules(&[
            "finance",
            "legal",
            "people_payroll",
            "pms",
            "identity_access",
            "pos",
            "crm",
            "support",
            "projects",
            "field_service",
            "collaboration",
            "operations",
            "learning",
            "benefits",
            "talent",
            "marketing",
            "manufacturing",
            "customer_authority",
            "procurement",
            "inventory",
            "quality",
            "sales",
        ]);
        assert_eq!(
            probe_work_unavailable_labels(false, &all, false),
            vec![
                "financeExpansionWork",
                "legalWork",
                "overtimeWork",
                "pmsWork",
                "employeeRequestWork",
                "retirementWork",
                "peopleLifecycleWork",
                "posWork",
                "crmWork",
                "supportAlertWork",
                "incidentWork",
                "supportPolicyWork",
                "supportWork",
                "supportSessionWork",
                "projectHandoffWork",
                "fieldServiceWork",
                "collaborationActionWork",
                "operationsExceptionWork",
                "learningWork",
                "benefitWork",
                "talentWork",
                "marketingWork",
                "manufacturingWork",
                "customerAccessWork",
                "customerDuplicateWork",
                "customerIdentityWork",
                "customerFollowupWork",
                "supplierBillWork",
                "landedCostWork",
                "rfqWork",
                "supplierPromiseWork",
                "transitWork",
                "qualityWork",
                "qualityAlertWork",
                "supplierBatchWork",
                "refundWork",
                "fieldFinancialWork",
            ]
        );
        assert_eq!(
            probe_work_unavailable_labels(true, &all, false),
            vec!["legalWork", "employeeRequestWork", "fieldFinancialWork"]
        );
        assert!(probe_work_unavailable_labels(false, &all, true).is_empty());
    }

    #[test]
    fn unavailable_labels_order_by_retained_job_index() {
        // Shuffled collection (direct-block labels collected during
        // execution come first in the raw assembly) reorders to the
        // retained job index; unknown labels keep relative order last.
        let ordered = order_unavailable_labels(vec![
            "otherFlowWork",
            "maintenanceWork",
            "unknownB",
            "financeExpansionWork",
            EXPENSE_WORK_LABEL,
            "unknownA",
            "legalWork",
        ]);
        assert_eq!(
            ordered,
            vec![
                "financeExpansionWork",
                "legalWork",
                EXPENSE_WORK_LABEL,
                "maintenanceWork",
                "otherFlowWork",
                "unknownB",
                "unknownA",
            ]
        );
        // Already-ordered input is unchanged (stable, idempotent).
        assert_eq!(
            order_unavailable_labels(ordered.clone()),
            ordered,
            "ordering pass must be idempotent"
        );
    }

    #[test]
    fn multi_degrade_assembly_orders_direct_and_probe_labels() {
        // Mimics the assembly inputs on a multi-degrade snapshot:
        // static entry first, degraded direct-block labels pushed
        // during execution, probe labels, then the otherFlowWork
        // degraded push duplicating the static entry after dedupe.
        let assembled = order_unavailable_labels(dedupe_unavailable_labels(vec![
            "otherFlowWork",
            EXPENSE_WORK_LABEL,
            "legalWork",
            "maintenanceWork",
            "financeExpansionWork",
            "otherFlowWork",
            "preventivePlanWork",
        ]));
        assert_eq!(
            assembled,
            vec![
                "financeExpansionWork",
                "legalWork",
                EXPENSE_WORK_LABEL,
                "maintenanceWork",
                "preventivePlanWork",
                "otherFlowWork",
            ]
        );
    }

    #[test]
    fn field_financial_gate_consumes_tenant_set_when_supplied() {
        let tenant_finance = modules(&["finance"]);
        let tenant_empty: Vec<String> = Vec::new();
        let actor_finance = modules(&["finance"]);
        let actor_empty: Vec<String> = Vec::new();
        // Beta + tenant finance + both permissions: loads (the TS
        // production filter keeps the job; beta construction never
        // skipped field-financial).
        assert!(field_financial_applicable(
            true,
            &actor_empty,
            Some(&tenant_finance),
            true,
            true
        ));
        // Beta + tenant without finance: spliced out.
        assert!(!field_financial_applicable(
            true,
            &actor_empty,
            Some(&tenant_empty),
            true,
            true
        ));
        // Unset tenant preserves today's actor-module behavior:
        // beta actors (empty effective modules) skip, non-beta loads.
        assert!(field_financial_applicable(
            false,
            &actor_finance,
            None,
            true,
            true
        ));
        assert!(!field_financial_applicable(
            true,
            &actor_empty,
            None,
            true,
            true
        ));
        // Either permission missing denies in every mode.
        assert!(!field_financial_applicable(
            true,
            &actor_empty,
            Some(&tenant_finance),
            false,
            true
        ));
        assert!(!field_financial_applicable(
            true,
            &actor_empty,
            Some(&tenant_finance),
            true,
            false
        ));
        // Label side: beta + tenant finance surfaces the field-
        // financial gap when unbound; beta + empty tenant does not.
        assert!(
            probe_work_unavailable_labels(true, &tenant_finance, false)
                .contains(&"fieldFinancialWork")
        );
        assert!(
            !probe_work_unavailable_labels(true, &tenant_empty, false)
                .contains(&"fieldFinancialWork")
        );
    }
    fn modules(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn domain_applicability_mirrors_beta_and_module_job_construction() {
        let all = modules(&["people_payroll", "inventory", "operations"]);
        // Non-beta: every domain job is constructed.
        assert!(domain_source_applicable(
            false,
            &all,
            "people_payroll",
            false
        ));
        assert!(domain_source_applicable(false, &all, "inventory", true));
        assert!(domain_source_applicable(false, &all, "operations", false));
        assert!(domain_source_applicable(
            false,
            &all,
            "people_payroll",
            true
        ));
        // Beta: expense and staff tasks remain; stock_count, transfer and
        // leave jobs are skipped entirely (absent, not unavailable).
        assert!(domain_source_applicable(
            true,
            &all,
            "people_payroll",
            false
        ));
        assert!(!domain_source_applicable(true, &all, "inventory", true));
        assert!(domain_source_applicable(true, &all, "operations", false));
        assert!(!domain_source_applicable(
            true,
            &all,
            "people_payroll",
            true
        ));
        // A disabled module constructs no job for its sources.
        let partial = modules(&["people_payroll"]);
        assert!(!domain_source_applicable(
            false,
            &partial,
            "inventory",
            true
        ));
        assert!(!domain_source_applicable(
            false,
            &partial,
            "operations",
            false
        ));
        assert!(domain_source_applicable(
            false,
            &partial,
            "people_payroll",
            false
        ));
    }

    #[test]
    fn unbound_domain_probe_leaves_only_applicable_labels_unavailable() {
        let all = modules(&["people_payroll", "inventory", "operations"]);
        assert_eq!(
            domain_unavailable_labels(false, &all, false),
            vec![
                EXPENSE_WORK_LABEL,
                STOCK_COUNT_WORK_LABEL,
                TRANSFER_WORK_LABEL,
                STAFF_TASK_WORK_LABEL,
                LEAVE_WORK_LABEL,
            ]
        );
        // Beta actors never carry the skipped jobs as gaps.
        assert_eq!(
            domain_unavailable_labels(true, &all, false),
            vec![EXPENSE_WORK_LABEL, STAFF_TASK_WORK_LABEL]
        );
        // Missing modules leave no gap for their sources.
        assert_eq!(
            domain_unavailable_labels(false, &modules(&["people_payroll"]), false),
            vec![EXPENSE_WORK_LABEL, LEAVE_WORK_LABEL]
        );
        assert!(domain_unavailable_labels(false, &[], false).is_empty());
        // A bound probe closes every label gap; failures degrade by label
        // through the existing degraded-source path instead.
        assert!(domain_unavailable_labels(false, &all, true).is_empty());
        // Domain labels never collide with the WorkSource gap list.
        for label in domain_unavailable_labels(false, &all, false) {
            assert!(!UNAVAILABLE_SOURCES.contains(&label), "{label}");
        }
    }

    #[test]
    fn unbound_probe_leaves_only_applicable_work_sources_unavailable() {
        let all = modules(&[
            "finance",
            "legal",
            "people_payroll",
            "support",
            "field_service",
            "collaboration",
            "operations",
            "learning",
            "benefits",
            "marketing",
            "customer_authority",
            "procurement",
            "inventory",
            "quality",
            "sales",
            "pos",
            "projects",
            "talent",
            "manufacturing",
            "pms",
            "crm",
            "identity_access",
        ]);
        assert_eq!(
            probe_work_unavailable_labels(false, &all, false),
            vec![
                "financeExpansionWork",
                "legalWork",
                "overtimeWork",
                "pmsWork",
                "employeeRequestWork",
                "retirementWork",
                "peopleLifecycleWork",
                "posWork",
                "crmWork",
                "supportAlertWork",
                "incidentWork",
                "supportPolicyWork",
                "supportWork",
                "supportSessionWork",
                "projectHandoffWork",
                "fieldServiceWork",
                "collaborationActionWork",
                "operationsExceptionWork",
                "learningWork",
                "benefitWork",
                "talentWork",
                "marketingWork",
                "manufacturingWork",
                "customerAccessWork",
                "customerDuplicateWork",
                "customerIdentityWork",
                "customerFollowupWork",
                "supplierBillWork",
                "landedCostWork",
                "rfqWork",
                "supplierPromiseWork",
                "transitWork",
                "qualityWork",
                "qualityAlertWork",
                "supplierBatchWork",
                "refundWork",
                "fieldFinancialWork",
            ]
        );
        // Department overrides never appear: retained production has no
        // module entry for it, so it is absent (never a gap) here.
        assert!(
            !probe_work_unavailable_labels(false, &all, false).contains(&"departmentOverrideWork")
        );
        // Every F4 job except Legal, employee requests and field
        // financial work is skipped for beta actors: absent, not gaps.
        // The retained Legal job is constructed for beta actors too, as
        // are the two retained no-beta-skip jobs.
        assert_eq!(
            probe_work_unavailable_labels(true, &all, false),
            vec!["legalWork", "employeeRequestWork", "fieldFinancialWork"]
        );
        assert_eq!(
            probe_work_unavailable_labels(false, &modules(&["legal", "support"]), false),
            vec![
                "legalWork",
                "supportAlertWork",
                "incidentWork",
                "supportPolicyWork",
                "supportWork",
                "supportSessionWork",
            ]
        );
        // Disabled modules leave no gap for their sources.
        assert_eq!(
            probe_work_unavailable_labels(false, &modules(&["quality"]), false),
            vec!["qualityWork", "qualityAlertWork"]
        );
        assert!(probe_work_unavailable_labels(false, &[], false).is_empty());
        assert!(probe_work_unavailable_labels(false, &all, true).is_empty());
        // Registry names never sit in the static gap list any more.
        for name in probe_work_unavailable_labels(false, &all, false) {
            assert!(!UNAVAILABLE_SOURCES.contains(&name), "{name}");
        }
    }

    #[test]
    fn company_business_acceptance_applicability_mirrors_retained_job_construction() {
        // Retained: built only for non-beta actors behind the production
        // `organization` module gate. Not applicable = absent, never
        // unavailable (the static gap list no longer carries the source;
        // a degraded applicable read surfaces once via degraded_sources).
        let org = modules(&["organization"]);
        assert!(domain_source_applicable(false, &org, "organization", true));
        assert!(!domain_source_applicable(true, &org, "organization", true));
        assert!(!domain_source_applicable(
            false,
            &modules(&["finance"]),
            "organization",
            true
        ));
        assert!(!UNAVAILABLE_SOURCES.contains(&"companyBusinessAcceptanceWork"));
    }

    #[test]
    fn four_new_probe_sources_follow_retained_gates_and_labels() {
        // Retained job construction: refundWork behind `sales`,
        // supplierBillWork behind `procurement`, financeExpansionWork
        // behind `finance`, overtimeWork behind `people_payroll`; all
        // four skipped for beta actors (absent, never unavailable).
        for (source, module) in [
            ("financeExpansionWork", "finance"),
            ("overtimeWork", "people_payroll"),
            ("supplierBillWork", "procurement"),
            ("refundWork", "sales"),
        ] {
            let enabled = modules(&[module]);
            assert!(
                domain_source_applicable(false, &enabled, module, true),
                "{source} applicable"
            );
            assert!(
                !domain_source_applicable(true, &enabled, module, true),
                "{source} beta-skipped"
            );
            assert!(
                !domain_source_applicable(false, &modules(&["legal"]), module, true),
                "{source} module-gated"
            );
            assert!(
                !UNAVAILABLE_SOURCES.contains(&source),
                "{source} composed (not in static gap list)"
            );
        }
        // Unbound applicable labels in retained registry order. The
        // same module set also enables employeeRequestWork
        // (`people_payroll`) and fieldFinancialWork (`finance`) from
        // the later fact-heavy slice.
        let enabled = modules(&["finance", "people_payroll", "procurement", "sales"]);
        assert_eq!(
            probe_work_unavailable_labels(false, &enabled, false),
            vec![
                "financeExpansionWork",
                "overtimeWork",
                "employeeRequestWork",
                "retirementWork",
                "supplierBillWork",
                "rfqWork",
                "supplierPromiseWork",
                "supplierBatchWork",
                "refundWork",
                "fieldFinancialWork"
            ]
        );
        // Beta: the four are all beta-skipped; only the later
        // no-beta-skip jobs on these modules remain as labels.
        assert_eq!(
            probe_work_unavailable_labels(true, &enabled, false),
            vec!["employeeRequestWork", "fieldFinancialWork"]
        );
        assert!(probe_work_unavailable_labels(false, &enabled, true).is_empty());
    }

    #[tokio::test]
    async fn default_probe_methods_degrade_by_label_never_fake_empty() {
        // The exact error every default probe method returns.
        match unbound_work_source::<i32>().await {
            Err(PgTransactionError::Business(error)) => {
                assert_eq!(error.kind, FailureKind::Unavailable);
                assert_eq!(error.code, "WORK_PROJECTION_SOURCE_UNBOUND");
            }
            other => panic!("expected business unavailability, got {other:?}"),
        }
        // Through the snapshot degradation path it becomes the exact
        // source label with empty rows, never a tenant failure.
        let mut degraded = Vec::new();
        let rows: Vec<i32> = probe_rows(unbound_work_source(), "refundWork", &mut degraded)
            .await
            .unwrap();
        assert!(rows.is_empty());
        assert_eq!(degraded, ["refundWork"]);
    }

    #[test]
    fn five_new_probe_sources_follow_retained_gates_and_labels() {
        // Retained job construction: posWork behind `pos`,
        // projectHandoffWork behind `projects`, talentWork behind
        // `talent`, manufacturingWork behind `manufacturing`,
        // landedCostWork behind `inventory`; all five beta-skipped.
        for (source, module) in [
            ("posWork", "pos"),
            ("projectHandoffWork", "projects"),
            ("talentWork", "talent"),
            ("manufacturingWork", "manufacturing"),
            ("landedCostWork", "inventory"),
        ] {
            let enabled = modules(&[module]);
            assert!(
                domain_source_applicable(false, &enabled, module, true),
                "{source} applicable"
            );
            assert!(
                !domain_source_applicable(true, &enabled, module, true),
                "{source} beta-skipped"
            );
            assert!(
                !domain_source_applicable(false, &modules(&["legal"]), module, true),
                "{source} module-gated"
            );
            assert!(
                !UNAVAILABLE_SOURCES.contains(&source),
                "{source} composed (not in static gap list)"
            );
        }
        // Unbound applicable labels in retained registry order.
        let enabled = modules(&["pos", "projects", "talent", "manufacturing", "inventory"]);
        assert_eq!(
            probe_work_unavailable_labels(false, &enabled, false),
            vec![
                "posWork",
                "projectHandoffWork",
                "talentWork",
                "manufacturingWork",
                "landedCostWork",
                "transitWork"
            ]
        );
        assert!(probe_work_unavailable_labels(true, &enabled, false).is_empty());
        assert!(probe_work_unavailable_labels(false, &enabled, true).is_empty());
    }

    #[test]
    fn four_fact_heavy_sources_follow_retained_gates() {
        // pmsWork: beta-skip, `pms` module.
        let pms = modules(&["pms"]);
        assert!(domain_source_applicable(false, &pms, "pms", true));
        assert!(!domain_source_applicable(true, &pms, "pms", true));
        assert!(!UNAVAILABLE_SOURCES.contains(&"pmsWork"));
        // employeeRequestWork: NO beta skip, `people_payroll` module.
        let payroll = modules(&["people_payroll"]);
        assert!(domain_source_applicable(
            false,
            &payroll,
            "people_payroll",
            false
        ));
        assert!(domain_source_applicable(
            true,
            &payroll,
            "people_payroll",
            false
        ));
        assert!(!UNAVAILABLE_SOURCES.contains(&"employeeRequestWork"));
        // departmentOverrideWork: retained production splices the job
        // out unconditionally (no production module entry), so the
        // native snapshot never consults it and never lists it.
        assert!(!department_override_applicable());
        assert!(
            !probe_work_unavailable_labels(false, &modules(&["organization"]), false)
                .contains(&"departmentOverrideWork")
        );
        assert!(!UNAVAILABLE_SOURCES.contains(&"departmentOverrideWork"));
        // fieldFinancialWork: NO beta skip, `finance` module (the
        // snapshot block additionally requires both finance
        // permissions; see the block docs).
        let finance = modules(&["finance"]);
        assert!(domain_source_applicable(false, &finance, "finance", false));
        assert!(domain_source_applicable(true, &finance, "finance", false));
        assert!(!domain_source_applicable(
            false,
            &modules(&["legal"]),
            "finance",
            false
        ));
        assert!(!UNAVAILABLE_SOURCES.contains(&"fieldFinancialWork"));
    }

    #[test]
    fn three_new_probe_sources_follow_retained_gates_and_supplier_batch_gap() {
        // crmWork and customerFollowupWork: beta-skip, `crm` module.
        // transitWork: beta-skip, `inventory` module. All composed:
        // absent from the static gap list, present as unbound labels.
        for (source, module) in [
            ("crmWork", "crm"),
            ("customerFollowupWork", "crm"),
            ("transitWork", "inventory"),
        ] {
            let enabled = modules(&[module]);
            assert!(
                domain_source_applicable(false, &enabled, module, true),
                "{source} applicable"
            );
            assert!(
                !domain_source_applicable(true, &enabled, module, true),
                "{source} beta-skipped"
            );
            assert!(
                !UNAVAILABLE_SOURCES.contains(&source),
                "{source} composed (not in static gap list)"
            );
        }
        assert_eq!(
            probe_work_unavailable_labels(false, &modules(&["crm", "inventory"]), false),
            vec![
                "crmWork",
                "customerFollowupWork",
                "landedCostWork",
                "transitWork"
            ]
        );
        // supplierBatchWork moved from the static gap list to the
        // probe surface when its Finance work-rows port landed:
        // composed (absent from UNAVAILABLE_SOURCES) and an
        // unbound-probe gap only via its exact registry label.
        assert!(!UNAVAILABLE_SOURCES.contains(&"supplierBatchWork"));
        assert!(
            probe_work_unavailable_labels(false, &modules(&["procurement"]), false)
                .contains(&"supplierBatchWork")
        );
    }

    #[test]
    fn procurement_sources_follow_retained_gates() {
        // Both: beta-skip, `procurement` module, rfqWork retained
        // before supplierPromiseWork. Composed: absent from the
        // static gap list; unbound-probe labels on the shared module
        // also carry supplierBillWork (same module, earlier job).
        for source in ["rfqWork", "supplierPromiseWork"] {
            let enabled = modules(&["procurement"]);
            assert!(domain_source_applicable(
                false,
                &enabled,
                "procurement",
                true
            ));
            assert!(!domain_source_applicable(
                true,
                &enabled,
                "procurement",
                true
            ));
            assert!(!UNAVAILABLE_SOURCES.contains(&source));
        }
        assert_eq!(
            probe_work_unavailable_labels(false, &modules(&["procurement"]), false),
            vec![
                "supplierBillWork",
                "rfqWork",
                "supplierPromiseWork",
                "supplierBatchWork"
            ]
        );
        assert!(probe_work_unavailable_labels(true, &modules(&["procurement"]), false).is_empty());
    }

    #[test]
    fn people_lifecycle_follows_retained_gate() {
        // Retained: beta-skip, production `identity_access` module,
        // right after retirementWork. Composed: absent from the
        // static gap list (only otherFlowWork remains there).
        let enabled = modules(&["identity_access"]);
        assert!(domain_source_applicable(
            false,
            &enabled,
            "identity_access",
            true
        ));
        assert!(!domain_source_applicable(
            true,
            &enabled,
            "identity_access",
            true
        ));
        assert!(!UNAVAILABLE_SOURCES.contains(&"peopleLifecycleWork"));
        assert_eq!(UNAVAILABLE_SOURCES, &["otherFlowWork"]);
        assert_eq!(
            probe_work_unavailable_labels(false, &enabled, false),
            vec!["peopleLifecycleWork"]
        );
        assert!(probe_work_unavailable_labels(true, &enabled, false).is_empty());
    }

    #[tokio::test]
    async fn bound_probe_rows_degrade_only_on_owner_unavailability() {
        // Fake probe futures (the F1/F2 resolve_* pattern): success rows
        // pass through, owner unavailability degrades by exact label with
        // empty rows, and tenant failures propagate unchanged.
        let mut degraded = Vec::new();
        let rows: Vec<i32> = probe_rows(async { Ok(vec![1, 2]) }, "supportWork", &mut degraded)
            .await
            .unwrap();
        assert_eq!(rows, [1, 2]);
        assert!(degraded.is_empty());
        let rows: Vec<i32> = probe_rows(
            async {
                Err(PgTransactionError::Business(BusinessError::new(
                    FailureKind::Unavailable,
                    "OWNER_DOWN",
                    "owner down",
                )))
            },
            "supportWork",
            &mut degraded,
        )
        .await
        .unwrap();
        assert!(rows.is_empty());
        assert_eq!(degraded, ["supportWork"]);
        let denied = probe_rows::<i32, _>(
            async {
                Err(PgTransactionError::Business(BusinessError::new(
                    FailureKind::Forbidden,
                    "TENANT_FAILURE",
                    "tenant failure",
                )))
            },
            "supportWork",
            &mut degraded,
        )
        .await
        .unwrap_err();
        match denied {
            PgTransactionError::Business(error) => assert_eq!(error.code, "TENANT_FAILURE"),
            PgTransactionError::Persistence(_) => panic!("tenant failure must stay business"),
        }
        assert_eq!(degraded, ["supportWork"], "failures must not degrade twice");
    }
}
