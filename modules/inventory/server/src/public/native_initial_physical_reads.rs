//! Stable public export for the native Sales initial-physical
//! stock-count workspace/flow/seed owner slice. Composition mounts
//! `router` behind the gateway entry and chains the seed capture
//! into the native create/seed command; this crate never edits
//! composition.

pub use crate::adapters::native_initial_physical_reads::{
    CAPABILITIES, FLOW_PATH, FinanceFacts, InitialChoices, InitialFlowHttpRequest,
    InitialFlowReadPort, InitialHttpFuture, InitialPhysicalActor, InitialPhysicalReadTarget,
    InitialPhysicalSourcePort, InitialSeedHttpRequest, InitialSelection, InitialView,
    InitialWorkspaceHttpRequest, InventoryInitialPhysicalReadHttpBackend,
    PgInitialPhysicalSourcePort, RECORD_PATH, SQL_FINANCE_IMAGE, SQL_GOODS, SQL_OPEN_PERIODS,
    SQL_ORG_NODES, SQL_PRODUCT_ACTIVE, SQL_PRODUCTS_CHOICES, SQL_VARIANCE_CONFIG,
    SQL_WAREHOUSE_ACTIVE, SQL_WAREHOUSES_CHOICES, SeedInput, SeedProof, SelectionFacts,
    UnavailableInitialFlowReadPort, UnavailableInitialPhysicalHttpBackend,
    UnavailableInitialPhysicalSourcePort, WORKSPACE_PATH, assert_selection, build_seed,
    capture_initial_physical_seed_pg, context_changed, context_key, flow_query_invalid,
    minor_to_decimal, parse_seed_input, parse_selection_query, period_unavailable, prior_history,
    read_initial_physical_flow_pg, read_initial_physical_workspace_pg, record_flags,
    record_unavailable, route_not_found, router, selection_context_invalid, selection_image,
    selection_unavailable, setup_required, shape_record, shape_workspace, source_unavailable,
    unavailable, valid_id, valid_slug, variance_required,
};
