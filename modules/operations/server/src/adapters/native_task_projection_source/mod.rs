//! Native task projection source read: owner-local SQL execution and axum
//! ingress for the task projection source route.
//!
//! This is the native successor of the TypeScript `native-operations-read`
//! `RD_TASK_PROJECTION_SOURCE` read. Unlike the former, which returned SQL text
//! for TypeScript to prepare and execute, this implementation executes the SQL
//! directly on the owner's Holding PostgreSQL pool and returns typed rows.
//!
//! No SQL is planned for, or returned to, TypeScript. The route is mounted as
//! part of the owner-local Operations router that composition already manages.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    TaskProjectionSourceRead, TaskProjectionSourceReadFuture, TaskProjectionSourceReadHandler,
};
pub use domain::TaskProjectionSourceRow;
pub use http::{router, router_for_holdings, router_with_reader, TaskProjectionSourceTarget};
pub use postgres::PgTaskProjectionSourceRead;
