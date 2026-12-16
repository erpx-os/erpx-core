//! Native migration for the Ecommerce listing-detail read.
//!
//! Rust owns the closed r3 listing statement, the authorized Company scope
//! and the `{listing}` payload the retired TypeScript repository `listing`
//! read read for the listing row. The cart-line write keeps its own native
//! guard; this slice owns only the listing read.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{ListingDetailFuture, ListingDetailRead, read_listing_detail};
pub use domain::{
    ListingDetailScope, ListingRow, not_found, project, unavailable, valid_id, validate_scope,
};
pub use http::{ListingDetailTarget, router, router_for_holdings};
pub use postgres::{PgListingDetailRead, listing_detail_sql};
