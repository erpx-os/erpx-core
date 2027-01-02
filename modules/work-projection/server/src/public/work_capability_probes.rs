//! Native Work Projection capability probes.
pub use crate::adapters::work_capability_probes::{
    EXPENSE_CREATION_CAPABILITY, ExpenseCreationProbe, InventoryPreparation, PeopleEnforcementMode,
    PgRoutingAttentionProbe,
    ROUTING_EXEMPT_ITEM_KINDS, RoutingAttentionProbe, RoutingFlowFact, RoutingItemRef,
    WorkCapabilityScope, active_staff_roster_required, covered_team, expense_creation_available,
    expense_creation_available_with_mode, people_enforcement_mode_from,
    people_package_enforcement_mode, read_work_capabilities, resolve_expense_creation,
    resolve_routing_attention, retain_expense_creation, routing_attention_available,
    routing_attention_from_facts, routing_flow_kind, routing_item_refs, work_matches_routing,
};
