use crate::domain::native_command::{CommandPlan, NativeCommand, StatementFacts, invalid};
use erpx_platform_shared_server::public::BusinessError;
use std::future::Future;
use std::pin::Pin;

pub type NativeCommandFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Default)]
pub struct NativeCommandOutcome {
    pub kind: String,
    pub rows: u64,
}

pub trait StatementRegistry: Send {
    fn statement(&self, kind: &str) -> Option<StatementFacts>;
}

pub trait NativeCommandRepository: Send {
    fn execute<'a>(
        &'a mut self,
        sql: &'static str,
        values: Vec<serde_json::Value>,
        key: &'a str,
    ) -> NativeCommandFuture<'a, u64>;
}

pub fn admit<R: StatementRegistry>(
    registry: &R,
    command: &NativeCommand,
) -> Result<StatementFacts, BusinessError> {
    registry.statement(&command.kind).ok_or_else(invalid)
}

pub fn plan<'a, R: StatementRegistry>(
    registry: &R,
    command: &'a NativeCommand,
) -> Result<CommandPlan<'a>, BusinessError> {
    command.plan(&admit(registry, command)?)
}

pub fn execute_native_command<'a, R: NativeCommandRepository + StatementRegistry>(
    command: &'a NativeCommand,
    key: &'a str,
    repository: &'a mut R,
) -> NativeCommandFuture<'a, NativeCommandOutcome> {
    Box::pin(async move {
        let admitted = admit(repository, command)?;
        let checked = command.plan(&admitted)?;
        let values = checked.values.to_vec();
        let rows = repository.execute(admitted.sql, values, key).await?;
        Ok(NativeCommandOutcome {
            kind: command.kind.clone(),
            rows,
        })
    })
}
