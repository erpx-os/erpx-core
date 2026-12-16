//! Public surface for the native Operations read execution successor.
//! The executing router lives in `adapters::native_operations_read_exec`;
//! this facade exposes its resolver and constructors so composition can
//! mount the route without importing adapter internals.
pub use crate::adapters::native_operations_read_exec::{
    OperationsReadExec, OperationsReadExecFuture, OperationsReadExecTarget, PgOperationsRead,
    PgOperationsReadExec, READ_EXECUTE_PATH, is_executable, resolve_read, router,
    router_for_holdings, router_with_reader, sql_with_dollar_binds,
};
