//! Stable public export for the native Sales initial-physical
//! stock-count workspace/flow/seed owner slice. Composition mounts
//! `router` behind the gateway entry and chains the seed capture
//! into the native create/seed command; this crate never edits
//! composition.

pub use crate::adapters::native_initial_physical_reads::{
    CAPABILITIES, FLOW_PATH, FinanceFacts, InitialChoices, InitialFlowHttpRequest,
    InitialFlowReadPort, InitialHttpFuture, InitialPhysicalActor, InitialPhysicalReadTarget,
    InitialPhysicalSourcePort, InitialSeedHttpRequest, InitialSelection, InitialView,
    InitialWorkspaceHttpRequest, InventoryInitialPhysicalReadHttpBackend, MfgInitialView,
    MfgSeedProof, POS_CAPABILITIES, PgInitialPhysicalSourcePort, PosInitialView, RECORD_PATH,
    SQL_FINANCE_IMAGE, SQL_GOODS, SQL_MFG_GOODS, SQL_MFG_STOCK_HISTORY, SQL_OPEN_PERIODS,
    SQL_ORG_NODES, SQL_POS_GOODS, SQL_PRODUCT_ACTIVE, SQL_PRODUCTS_CHOICES, SQL_VARIANCE_CONFIG,
    SQL_WAREHOUSE_ACTIVE, SQL_WAREHOUSES_CHOICES, SeedInput, SeedProof, SelectionFacts,
    UnavailableInitialFlowReadPort, UnavailableInitialPhysicalHttpBackend, WorkspacePorts,
    WorkspaceShape,
    UnavailableInitialPhysicalSourcePort, WORKSPACE_PATH, assert_selection, assert_selection_mfg,
    build_seed, build_seed_mfg, capture_initial_physical_seed_pg,
    capture_pos_initial_physical_seed_pg,
    capture_manufacturing_initial_physical_seed_pg, context_changed, context_key,
    flow_query_invalid, mfg_context_changed, mfg_prior_history, mfg_selection_unavailable,
    mfg_setup_required, minor_to_decimal, parse_seed_input, parse_selection_query,
    period_unavailable, prior_history, read_initial_physical_flow_pg,
    read_initial_physical_workspace_pg, read_manufacturing_initial_physical_flow_pg,
    read_manufacturing_initial_physical_workspace_pg, read_pos_initial_physical_flow_pg,
    read_pos_initial_physical_workspace_pg, record_flags, record_unavailable, route_not_found,
    router, selection_context_invalid, selection_image, selection_unavailable, setup_required,
    shape_record, shape_record_mfg, shape_record_pos, shape_workspace, shape_workspace_mfg,
    shape_workspace_pos, source_unavailable, unavailable, valid_id, valid_slug, variance_required,
};
