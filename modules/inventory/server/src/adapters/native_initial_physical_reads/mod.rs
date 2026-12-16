//! Native owner slice for the Sales initial-physical stock-count
//! workspace/flow reads and seed capture.
//!
//! `application` owns the retained gate order and shaping;
//! `http` owns only transport (registered targets + `{data}`
//! envelope). Composition owns the mount, the account proof, actor
//! projection, and every source/flow port binding. The retained
//! TypeScript route stays live until composition mounts this router
//! behind a gateway entry and chains the seed capture into the
//! native generic create/seed command.

pub mod application;
pub mod domain;
pub mod http;
pub mod postgres;

pub use application::{
    FinanceFacts, InitialChoices, InitialFlowReadPort, InitialPhysicalSourcePort, SelectionFacts,
    UnavailableInitialFlowReadPort, UnavailableInitialPhysicalSourcePort, assert_selection,
    assert_selection_mfg, assert_selection_pos, build_seed, build_seed_mfg, build_seed_pos,
    capture_initial_physical_seed_pg, capture_manufacturing_initial_physical_seed_pg,
    capture_pos_initial_physical_seed_pg, read_initial_physical_flow_pg,
    read_initial_physical_workspace_pg, read_manufacturing_initial_physical_flow_pg,
    read_manufacturing_initial_physical_workspace_pg, read_pos_initial_physical_flow_pg,
    read_pos_initial_physical_workspace_pg, shape_record, shape_record_mfg, shape_record_pos,
    shape_workspace, shape_workspace_mfg, shape_workspace_pos,
};
pub use domain::{
    CAPABILITIES, FLOW_PATH, InitialPhysicalActor, InitialSelection, InitialView, MfgInitialView,
    MfgSeedProof, POS_CAPABILITIES, PosInitialView, PosSeedProof, RECORD_PATH, SeedInput,
    SeedProof, WORKSPACE_PATH, context_changed, context_key, flow_query_invalid,
    mfg_context_changed, mfg_prior_history, mfg_selection_unavailable, mfg_setup_required,
    minor_to_decimal, parse_seed_input, parse_selection_query, period_unavailable,
    pos_accounting_required, pos_context_changed, pos_prior_history, pos_schema_required,
    pos_selection_unavailable, pos_setup_required, prior_history, record_flags, record_unavailable,
    route_not_found, selection_context_invalid, selection_image, selection_unavailable,
    setup_required, source_unavailable, unavailable, valid_id, valid_slug, variance_required,
};
pub use http::{
    InitialFlowHttpRequest, InitialHttpFuture, InitialPhysicalReadTarget, InitialSeedHttpRequest,
    InitialWorkspaceHttpRequest, InventoryInitialPhysicalReadHttpBackend,
    UnavailableInitialPhysicalHttpBackend, router,
};
pub use postgres::{
    PgInitialPhysicalSourcePort, SQL_FINANCE_IMAGE, SQL_GOODS, SQL_MFG_GOODS,
    SQL_MFG_STOCK_HISTORY, SQL_OPEN_PERIODS, SQL_ORG_NODES, SQL_POS_GOODS, SQL_PRODUCT_ACTIVE,
    SQL_PRODUCTS_CHOICES, SQL_VARIANCE_CONFIG, SQL_WAREHOUSE_ACTIVE, SQL_WAREHOUSES_CHOICES,
};
