use erpx_platform_shared_server::public::BusinessError;

pub use crate::adapters::native_command_postgres::PgNativeCommandRepository;
pub use crate::adapters::native_command_sql::{NativeStatement, NativeStatements, statement, supported};
pub use crate::native_command::application::{
    NativeCommandFuture, NativeCommandOutcome, NativeCommandRepository, StatementRegistry,
    execute_native_command,
};
pub use crate::domain::native_command::{
    CommandPlan, NativeCommand, StatementFacts, invalid, unavailable,
};

pub fn admit(command: &NativeCommand) -> Result<&'static NativeStatement, BusinessError> {
    statement(&command.kind).ok_or_else(invalid)
}

pub fn plan<'a>(command: &'a NativeCommand) -> Result<CommandPlan<'a>, BusinessError> {
    crate::native_command::application::plan(&NativeStatements, command)
}
