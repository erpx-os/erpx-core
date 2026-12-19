//! Stable public export for the native Sales initial-physical
//! stock-count command tail (Flow assignment + transitions).
//! Composition mounts `router` behind the gateway entry and binds
//! `InventoryInitialPhysicalCommandHttpBackend`; this crate never
//! edits composition.

pub use crate::adapters::native_initial_physical_commands::{
    ACTION_PATH, AssignCtx, CountActionInput, FLOW_ASSIGN_PATH, FlowAssignInput,
    InitialActionHttpFuture, TransitionCtx,
    InitialActionHttpRequest, InitialCommandFlowPort, InitialCommandTransitionPort,
    InitialFlowAssignHttpRequest, InitialPhysicalCommandTarget,
    InventoryInitialPhysicalCommandHttpBackend, UnavailableInitialCommandFlowPort,
    UnavailableInitialCommandTransitionPort, UnavailableInitialPhysicalCommandHttpBackend,
    action_input_invalid, action_not_found, action_operation, action_permission, action_purpose,
    assign_initial_physical_flow_pg, chain_seed_capture, finance_image_changed,
    flow_assign_invalid, flow_purpose, parse_count_action_input, parse_flow_assign_input,
    posting_source_changed, require_finance_image_unchanged, require_posting_source,
    require_proof_unchanged, require_seed_receipt, resolved_purpose, router,
    scoped_count_unavailable, seed_proof_invalid, seed_receipt_unavailable,
    source_changed_before_completion, transition_initial_physical_pg, unavailable,
};
