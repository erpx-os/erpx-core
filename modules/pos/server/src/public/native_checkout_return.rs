//! Public owner port for the native POS checkout-return page.
//!
//! Presentation only: no query string, callback flag or customer identity
//! establishes payment. The cashier polls the actual native provider source.

pub use crate::adapters::native_checkout_return::{
    checkout_return_router, router_with_targets, valid_slug, CheckoutReturnTarget,
    CHECKOUT_RETURN_HTML, CHECKOUT_RETURN_PATH, RETURN_CSP,
};
