//! Native owner slice for the landed-cost options and for-order
//! GET reads.
//!
//! `application` owns the retained gate order and SQL binds;
//! `postgres` owns the Finance options port statements;
//! `http` owns only transport (registered targets + `{data}` envelope).
//! Composition owns the mount, the account proof, actor projection,
//! enforcement mode and every port binding. The retained TypeScript
//! presenter chains stay live until composition mounts this router
//! behind a gateway entry.

pub mod application;
pub mod backend;
pub mod domain;
pub mod http;
pub mod postgres;

pub use application::{
    LandedCostOptionsData, LandedOptionsActor, LandedOptionsFinancePort,
    UnavailableLandedOptionsFinancePort, read_landed_cost_options_pg,
    read_landed_costs_for_order_pg,
};
pub use backend::{
    LandedOptionsActorFuture, LandedOptionsActorPort, LocalLandedOptionsBackend,
    SystemLandedOptionsClock, UnavailableLandedOptionsActorPort,
    UnavailableLandedOptionsPurchasePort,
};
pub use domain::{
    BLOCKER_MESSAGE, FOR_ORDER_PATH, OPTIONS_PATH, access_changed_closed, access_changed_stale,
    finance_scope_required, package_required, permission_required, posted_receipt_required,
    unavailable, valid_id, valid_slug,
};
pub use http::{
    InventoryLandedOptionsHttpBackend, LandedForOrderHttpFuture, LandedForOrderHttpRequest,
    LandedOptionsHttpFuture, LandedOptionsHttpRequest, LandedOptionsTarget, router,
};
#[allow(unused_imports)]
pub use postgres::{
    CREDIT_ACCOUNTS_KIND, POSTED_RECEIPT_KIND, PgLandedOptionsFinancePort, SQL_CREDIT_ACCOUNTS,
    SQL_POSTED_RECEIPT, credit_accounts_statement, posted_receipt_statement,
};
