//! Public surface for the native crm command stack.
pub use crate::adapters::native_command_postgres::PgNativeCommandRepository;
pub use crate::adapters::native_command_sql::{admit, plan, statement, supported};
pub use crate::application::native_command::{
    NativeCommandFuture, NativeCommandOutcome, NativeCommandRepository,
    execute_native_command,
};
pub use crate::domain::native_command::{NativeCommand, NativeStatement, invalid, unavailable};
