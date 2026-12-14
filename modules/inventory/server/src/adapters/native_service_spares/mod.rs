//! Native owner slice for the service-spares GET read.
//!
//! `application` owns the retained read order and SQL binds;
//! `postgres` owns the Commerce stock port statement;
//! `http` owns only transport (registered targets + `{data}` envelope).
//! Composition owns the mount, the account proof, actor projection
//! and every port binding. The retained TypeScript selector stays
//! live until composition mounts this router behind a gateway entry.

pub mod application;
pub mod domain;
pub mod http;
pub mod postgres;

pub use application::{
    ServiceSparesActor, ServiceSparesData, ServiceSparesStockPort,
    UnavailableServiceSparesStockPort, read_service_spares_pg,
};
pub use domain::{LIST_PATH, invalid_request, unavailable, valid_id, valid_slug};
pub use http::{
    InventoryServiceSparesHttpBackend, ServiceSparesHttpFuture, ServiceSparesHttpRequest,
    ServiceSparesTarget, router,
};
#[allow(unused_imports)]
pub use postgres::{
    PgServiceSparesStockPort, SQL_STOCK_AVAILABLE_ROWS, STOCK_KIND, stock_statement,
};
