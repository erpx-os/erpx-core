//! Public surface for the native Procurement command stack.
pub use crate::adapters::native_command_postgres::PgNativeCommandRepository;
pub use crate::adapters::native_command_sql::{NativeStatement, statement, supported};
pub use crate::application::native_command::{
    NativeCommandFuture, NativeCommandOutcome, NativeCommandRepository, admit,
    execute_native_command, execute_native_ledger_command, plan,
};
pub use crate::domain::native_command::{
    MAX_STATEMENTS, NativeCommand, NativeEnvelope, NativeFollowup, NativeLedgerCommand, invalid,
    unavailable,
};
