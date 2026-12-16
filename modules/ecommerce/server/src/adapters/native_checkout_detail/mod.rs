//! Native migration for the Ecommerce checkout-detail read.
//!
//! Rust owns the closed r3 checkout-detail statement, the authorized
//! Company/branch/department scope and the `{checkout}` payload the
//! retired TypeScript `ecommerceDetail` repository emitted for the
//! checkout row. The Commerce sales order and detail links keep their
//! own owner reads.

mod application;
mod backend;
mod domain;
mod http;
mod postgres;

pub use application::{CheckoutDetailFuture, CheckoutDetailRead, read_checkout_detail};
pub use backend::{
    CheckoutDetailBackend, CheckoutDetailSessionPort, FailClosedCheckoutDetailSession,
    HeaderCheckoutDetailSession, LocalCheckoutDetailBackend, UnavailableCheckoutDetailRead,
};
pub use domain::{
    CheckoutDetailScope, CheckoutRow, not_found, project, unavailable, valid_id, validate_scope,
};
pub use http::{
    CheckoutDetailBackendTarget, CheckoutDetailTarget, router, router_for_backends,
    router_for_holdings,
};
pub use postgres::{PgCheckoutDetailRead, checkout_detail_sql};
