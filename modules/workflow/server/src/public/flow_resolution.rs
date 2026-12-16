//! Native workflow-owner flow-resolution port for routing attention.
//!
//! Composition binds a `WorkflowRoutingProbe` by supplying a
//! [`FlowItemResolver`] (per-kind purchase guard + flow read, still
//! owned by the domain crates) to [`PgFlowRouting`]; the workflow
//! adapter owns the live `companyAuthority` read and the exact batch
//! failure contract.
pub use crate::adapters::flow_resolution::{
    COMPANY_MANAGE_PERMISSION, PgCombinedFlowResolver, PgCombinedFlowResolvers, PgCompanyAuthority,
    PgEnrichedFlowRouting, PgExpenseFlowResolver, PgFlowRouting, PgInventoryFlowResolver,
    PgInvoiceFlowResolver, PgJournalFlowResolver, PgLeaveFlowResolver, PgOrderFlowResolver,
    PgPayrollFlowResolver, PgRequestFlowResolver, PgUnguardedFlowResolver, flow_view_value,
};
pub use crate::application::flow_resolution::{
    CommerceFlowPurchaseGuard, CommerceOrderFlowFactsPort, CompanyAuthorityReader,
    EnrichedFlowItemResolver, ExpenseFlowFactsPort, ExpenseFlowGuard, ExpenseRouteInput,
    FlowItemResolver, InventoryFlowPurchaseGuard, InvoiceFlowFactsPort, InvoiceFlowGuard,
    JournalFlowGuard, MarkedCountAuthorityPort, RequestFlowFactsPort, RequestSpendingStepInput,
    WorkforceFlowPurchaseGuard,
};
pub use crate::domain::flow_resolution::{
    ApprovalStepFact, DefinitionInputs, Definitions, ExpenseRouteFact, ExpenseRouteStepFact,
    FlowCandidateFact, FlowResolutionActor, FlowResolutionRef, InvoiceRequestFact, LeaveRouteStep,
    MarkedCountKind, OrderFlowFacts, OrderFlowStepFact, PurchaseGuard, PurchasedAccess,
    RequestApprovalFact, RequestDecisionFact, RequestRouteStepFact, ResolvedFlowFact,
    RoutingFlowFact, StaffPersonFact, StepDef, assemble, decoration_manage_blocked, definitions,
    flow_blocker, flow_can_act, flow_role_allowed, parse_invoice_approval, parse_request_approval,
    payroll_history_denied, payroll_manage_blocked, purchase_guard, reporting_chain,
    resolve_team_name, step_blocker, truthy,
};
pub use crate::domain::flow_resolution::{
    BLOCKER_INELIGIBLE_PRIMARY, BLOCKER_NO_ELIGIBLE, BLOCKER_REPAIR, BLOCKER_SELECT_PRIMARY,
};
