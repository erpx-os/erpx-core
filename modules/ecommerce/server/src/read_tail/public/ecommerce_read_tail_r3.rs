//! Native-owned Ecommerce read-tail r3 statement contract.
pub use crate::read_tail::adapters::ecommerce_read_tail_r3::{
    ECOMMERCE_READ_TAIL_R3_SOURCES_JSON, LOCK_CART, LOCK_CHECKOUT, LOCK_COMMERCE_PRODUCTS,
    LOCK_ECOMMERCE_SOURCES, LOCK_PACKAGE_SOURCES, NativePlanStatement, PlanCategory, RD_CART,
    RD_CART_LINES, RD_CHANNEL_REVIEW, RD_CHECKOUT_DETAIL, RD_LISTING, RD_LISTING_REVIEW,
    RD_SOURCE_CART, RD_SOURCE_CHANNEL, RD_SOURCE_CHECKOUT, RD_SOURCE_LISTING,
    ecommerce_read_tail_r3_sources, is_lock, is_read, plan,
};
