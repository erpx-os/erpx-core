//! Application use case for the native marketing command path.
use crate::native::domain::native_command::{self, AdmittedStatement, CommandPlan, NativeCommand};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;

pub type NativeCommandFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Result of one admitted statement. `rows` carries the actual RETURNING rows
/// (empty for statements without RETURNING) so callers can read returned values
/// such as the public-submission rate-limit count.
#[derive(Clone, Debug, Default)]
pub struct NativeCommandOutcome {
    pub kind: String,
    pub rows: Vec<Value>,
}

pub trait StatementCatalog: Send + Sync {
    fn admitted(&self, kind: &str) -> Option<AdmittedStatement>;
}

pub trait NativeCommandRepository: Send {
    fn execute<'a>(
        &'a mut self,
        sql: &'static str,
        values: Vec<serde_json::Value>,
        key: &'a str,
    ) -> NativeCommandFuture<'a, Vec<Value>>;
}

pub fn admit_with<C: StatementCatalog>(
    catalog: &C,
    command: &NativeCommand,
) -> Result<AdmittedStatement, BusinessError> {
    catalog.admitted(&command.kind).ok_or_else(native_command::invalid)
}
pub fn plan_with<'a, C: StatementCatalog>(
    catalog: &C,
    command: &'a NativeCommand,
) -> Result<CommandPlan<'a>, BusinessError> {
    command.plan(admit_with(catalog, command)?)
}

pub fn execute_native_command_with<'a, C: StatementCatalog, R: NativeCommandRepository>(
    catalog: &'a C,
    command: &'a NativeCommand,
    key: &'a str,
    repository: &'a mut R,
) -> NativeCommandFuture<'a, NativeCommandOutcome> {
    Box::pin(async move {
        let admitted = admit_with(catalog, command)?;
        let checked = command.plan(admitted)?;
        let values = checked.values.to_vec();
        let rows = repository.execute(admitted.sql, values, key).await?;
        Ok(NativeCommandOutcome {
            kind: command.kind.clone(),
            rows,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct OneStatement;
    impl StatementCatalog for OneStatement {
        fn admitted(&self, kind: &str) -> Option<AdmittedStatement> {
            (kind == "marketing_stmt_1").then_some(AdmittedStatement {
                kind: "marketing_stmt_1",
                sql: "SELECT $1",
                bind_count: 2,
                scope: "holding",
                int_binds: &[],
                company_bind: None,
            })
        }
    }

    struct ReturningRepository(Vec<Value>);
    impl NativeCommandRepository for ReturningRepository {
        fn execute<'a>(
            &'a mut self,
            _sql: &'static str,
            _values: Vec<Value>,
            _key: &'a str,
        ) -> NativeCommandFuture<'a, Vec<Value>> {
            let rows = self.0.clone();
            Box::pin(async move { Ok(rows) })
        }
    }

    #[tokio::test]
    async fn outcome_carries_statement_returning_rows() {
        let command = NativeCommand {
            kind: "marketing_stmt_1".to_owned(),
            values: vec![json!("rate-key"), json!(6)],
            now: 0,
        };
        let mut repository = ReturningRepository(vec![json!({"count": 6})]);
        let outcome = execute_native_command_with(&OneStatement, &command, "marketing-key", &mut repository)
            .await
            .expect("admitted statement executes");
        assert_eq!(outcome.kind, "marketing_stmt_1");
        assert_eq!(outcome.rows, vec![json!({"count": 6})]);
    }
}
