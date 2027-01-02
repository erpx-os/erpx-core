//! R3 native read for POS Initial Physical Stock count detail.
//! New uniquely named module; the lead owns the composition mount line.

pub mod application;
pub mod domain;
pub mod http;
pub mod postgres;

pub use application::{InitialStockDetailRead, envelope, read_detail, record};
pub use domain::{DetailQuery, DetailRow, READ_PATH};
pub use http::{
    DetailAuthorityFuture, DetailTarget, InitialStockDetailAuthority, router, router_for_holdings,
};
pub use postgres::PgInitialStockDetailRead;
