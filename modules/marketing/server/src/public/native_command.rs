//! Public surface for the native marketing command stack.
pub use crate::adapters::native_command_postgres::PgNativeCommandRepository;
pub use crate::adapters::native_command_sql::{
    NativeStatement, NativeStatementCatalog, admit, execute_native_command, plan, statement,
    supported,
};
pub use crate::application::native_command::{
    NativeCommandFuture, NativeCommandOutcome, NativeCommandRepository, StatementCatalog,
    admit_with, execute_native_command_with, plan_with,
};
pub use crate::domain::native_command::{
    AdmittedStatement, NativeCommand, invalid, unavailable,
};
