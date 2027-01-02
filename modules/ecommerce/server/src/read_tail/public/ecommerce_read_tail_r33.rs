//! Native-owned Ecommerce read-tail r33 statement contract consumed by the
//! purchase-boundary scope reads and guards. The caller supplies only a
//! closed kind, positional binds and named runtime-owned fragment fills; no
//! SQL or relation name crosses this boundary, and no TypeScript SQL
//! duplicate remains.
pub use crate::read_tail::adapters::ecommerce_read_tail_r33::{
    ECOMMERCE_READ_TAIL_R33_SOURCES_JSON, GD_FILE_AUTHORITY, GD_FILE_MODULE, GD_FILE_REVIEW,
    RD_FILE_ALLOWED, RD_FILE_REVIEWER, RD_PACKAGE_OBLIGATIONS, RD_PURCHASE_MODULE_ASSIGNMENT,
    RD_PURCHASE_RECEIPT, RD_PURCHASE_RELEASE, TOKEN_ASSIGNMENT_COMMERCE_APPROVE,
    TOKEN_ASSIGNMENT_COMMERCE_SALES, TOKEN_ASSIGNMENT_RECORDS_REVIEW, TOKEN_COMMERCE_DELIVERIES,
    TOKEN_COMMERCE_ORDERS, TOKEN_COMMERCE_PRODUCTS, TOKEN_COMMERCE_RETURNS,
    TOKEN_COMMERCE_WAREHOUSES, TOKEN_FEATURE_PREDICATE, TOKEN_FINANCE_PARTIES,
    ecommerce_read_tail_r33_sources, is_guard, is_read, plan,
};
