//! Public surface of the native people-payroll command slice for composition.
//! Composition owns the transaction, current actor and ledger; this crate owns
//! the domain, use case and the only SQL adapter.
pub use crate::adapters::native_command_postgres::PgNativeCommandRepository;
pub use crate::adapters::native_command_sql::{NativeStatement, statement, statement_count};
pub use crate::adapters::native_guard_sql::{
    NativeGuardStatement, PP_GUARD_BATCH_EXPORT_ITEM, PP_GUARD_BATCH_EXPORT_ITEMS,
    PP_GUARD_BATCH_EXPORT_VERSION, PP_GUARD_BATCH_PAYMENT_VERSION, PP_GUARD_BATCH_RETRY_ITEMS,
    PP_GUARD_BATCH_RETRY_VERSION, PP_GUARD_CONTRACTOR_BATCH_UNIQUE, PP_GUARD_POSTED_PAYROLL_SOURCE,
    guard_statement,
};
pub use crate::adapters::native_lock_sql::{
    NativeLockStatement, PP_LOCK_ASSESSMENT, PP_LOCK_COMPENSATION_DRAFT,
    PP_LOCK_COMPENSATION_ENGAGEMENT, PP_LOCK_DEFINITION, PP_LOCK_ENGAGEMENT,
    PP_LOCK_TABLE_LEGACY_ACCESS, lock_statement,
};
pub use crate::application::native_command::{
    NativeCommandFuture, NativeCommandOutcome, NativeCommandRepository, admit,
    execute_native_command, plan,
};
pub use crate::domain::native_command::{NativeCommand, context_invalid, invalid, unavailable};
