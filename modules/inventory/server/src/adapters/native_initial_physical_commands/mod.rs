//! Native owner slice for the Sales initial-physical stock-count
//! command tail behind the stock-counts catch-all: record Flow
//! assignment and record transitions (`submit`/`approve`/`post`/
//! `reject`/`cancel`).
//!
//! `domain` owns the retained TS schemas
//! (`initialPhysicalStockCountActionSchema` = strict
//! `countActionSchema`, `initialPhysicalStockCountFlowSchema`), the
//! route-level action-segment rule and the retained guard errors;
//! `application` owns the retained unit gates (marked authority,
//! source proof, enforced purchase purpose), the `post`
//! posting-source and finance-image guards, and the pure seed
//! chaining (`chain_seed_capture` / `require_seed_receipt`) the
//! composition seed backend forwards into the generic create;
//! `http` owns only transport (registered targets,
//! Origin/Idempotency-Key gates, `{data}` envelope). Composition
//! owns the mount, the account proof, actor projection, the
//! command-commit unit and the Workflow flow machinery — behind
//! `InventoryInitialPhysicalCommandHttpBackend` at the HTTP edge
//! and `InitialCommandTransitionPort` / `InitialCommandFlowPort`
//! inside the application unit. The retained TypeScript route
//! stays live until composition mounts this router behind a
//! gateway entry.

pub mod application;
pub mod domain;
pub mod http;

pub use application::{
    AssignCtx, InitialCommandFlowPort, InitialCommandTransitionPort, TransitionCtx,
    UnavailableInitialCommandFlowPort,
    UnavailableInitialCommandTransitionPort, action_operation, action_permission, action_purpose,
    assign_initial_physical_flow_pg, chain_seed_capture, flow_purpose,
    require_finance_image_unchanged, require_posting_source, require_proof_unchanged,
    require_seed_receipt, resolved_purpose, transition_initial_physical_pg,
};
pub use domain::FLOW_ASSIGN_PATH;
pub use domain::{
    ACTION_PATH, CountActionInput, FlowAssignInput, action_input_invalid, action_not_found,
    finance_image_changed, flow_assign_invalid, parse_count_action_input, parse_flow_assign_input,
    posting_source_changed, scoped_count_unavailable, seed_proof_invalid, seed_receipt_unavailable,
    source_changed_before_completion, unavailable,
};
pub use http::{
    InitialActionHttpFuture, InitialActionHttpRequest, InitialFlowAssignHttpRequest,
    InitialPhysicalCommandTarget, InventoryInitialPhysicalCommandHttpBackend,
    UnavailableInitialPhysicalCommandHttpBackend, router,
};
