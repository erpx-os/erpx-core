//! Owner-local HTTP ingress for the native POS initial physical stock
//! subtree (`GET|POST .../pos/initial-physical-stock/{...path}`).
pub use crate::adapters::initial_physical_stock_http::{
    AssignFlowRequest, CreateRequest, FlowRequest, INITIAL_STOCK_BASE_PATH, INITIAL_STOCK_PATH,
    InitialStockHttpFuture, PosInitialStockHttpBackend, PosInitialStockHttpState,
    PosInitialStockHttpTarget, TransitionRequest, WorkspaceRequest,
    initial_physical_stock_accounting_locks, pos_initial_stock_router,
};
pub use crate::domain::initial_physical_stock::{
    Action, ActionInput, AllocationInput, BranchChoice, CAPABILITIES, CountReceipt, CreateInput,
    DecisionLine, FlowAssignReceipt, FlowInput, GetRoute, LotLine, MARKER, PROOF_KIND, PostRoute,
    ProductChoice, Proof, Readiness, Record, SOURCE_KIND, Selection, SelectionView, Unavailable,
    View, WarehouseChoice, classify_get, classify_post,
};
