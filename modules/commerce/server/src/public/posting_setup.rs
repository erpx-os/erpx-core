//! Native Commerce posting setup owner reads/writes.
pub use crate::adapters::posting_setup::{
    current_mapping, initialize_manufacturing_posting_setup, initialize_posting_setup,
    initialize_sales_goods_posting_setup, posting_setup_view,
};
pub use crate::domain::posting_setup::{
    MANUFACTURING_OPERATION, POSTING_OPERATION, PostingSetupInput, SALES_GOODS_OPERATION,
    SalesGoodsPostingSetupInput, parse_posting_setup, parse_sales_goods_posting_setup,
};
