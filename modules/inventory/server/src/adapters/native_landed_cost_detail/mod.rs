//! Native owner slice for the landed-cost detail GET read.
//!
//! `application` owns the retained gate order and SQL binds;
//! `http` owns only transport (registered targets + `{data}` envelope).
//! Composition owns the mount, the account proof, actor projection,
//! enforcement mode and the purchase-access binding. The retained
//! TypeScript route and adapter stay live until composition mounts this
//! router behind a gateway entry.

pub mod application;
pub mod domain;
pub mod http;

pub use application::{LandedCostDetail, LandedCostDetailActor, read_landed_cost_detail_pg};
pub use domain::{
    LANDED_COST_CAPABILITIES, READ_PATH, not_found, unavailable, valid_id, valid_slug,
};
pub use http::{
    InventoryLandedCostDetailHttpBackend, LandedCostDetailHttpFuture, LandedCostDetailHttpRequest,
    LandedCostDetailTarget, router,
};
