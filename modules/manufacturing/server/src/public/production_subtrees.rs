//! Public surface for the native Manufacturing production subtrees
//! (`initial-physical-stock/[[...path]]` and `posting-setup/[...path]`).
//!
//! Composition mounts the routers and supplies the backends: session and
//! Holding/Company scope resolution from the inbound headers, the owner
//! schemas and SQL (inventory count/master, commerce existing-mapping,
//! finance prerequisites), seed chaining, the native count/profile
//! forwards and replay/commit. Consumers never import adapter internals.
pub use crate::adapters::production_subtrees_http::{
    InitialStockBackend, InitialStockFuture, InitialStockHttpRequest, InitialStockHttpResponse,
    InitialStockTarget, PostingSubtreeBackend, PostingSubtreeFuture, PostingSubtreeHttpRequest,
    PostingSubtreeHttpResponse, PostingSubtreeTarget, initial_stock_router,
    posting_setup_subtree_router,
};
pub use crate::adapters::production_subtrees_postgres::{
    PgPostingSubtreeBackend, PurchaseFlags, SubtreeActor, SubtreePurchasePort, SubtreeSessionPort,
};
pub use crate::domain::production_subtrees::{
    CountAction, MasterKind, Selection, flow_query_invalid, initial_missing, parse_selection,
    posting_missing, profile_input, profile_invalid, selection_invalid,
};
