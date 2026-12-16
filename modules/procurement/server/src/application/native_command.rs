//! Application use case for the native Procurement command path.
use crate::adapters::native_command_sql::{NativeStatement, statement};
use crate::domain::native_command::{self, CommandPlan, NativeCommand, NativeLedgerCommand};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;

pub type NativeCommandFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Default)]
pub struct NativeCommandOutcome {
    pub kind: String,
    pub rows: u64,
}

pub trait NativeCommandRepository: Send {
    fn connection(&mut self) -> Option<&mut PgConnection>;
    fn execute<'a>(
        &'a mut self,
        sql: &'static str,
        values: Vec<serde_json::Value>,
        key: &'a str,
    ) -> NativeCommandFuture<'a, u64>;
}

pub fn admit(command: &NativeCommand) -> Result<&'static NativeStatement, BusinessError> {
    statement(&command.kind).ok_or_else(native_command::invalid)
}

pub fn plan<'a>(command: &'a NativeCommand) -> Result<CommandPlan<'a>, BusinessError> {
    command.plan(admit(command)?)
}

pub fn execute_native_command<'a, R: NativeCommandRepository>(
    command: &'a NativeCommand,
    key: &'a str,
    repository: &'a mut R,
) -> NativeCommandFuture<'a, NativeCommandOutcome> {
    Box::pin(async move {
        let admitted = admit(command)?;
        let checked = command.plan(admitted)?;
        let values = checked.values.to_vec();
        let rows = repository.execute(admitted.sql, values, key).await?;
        Ok(NativeCommandOutcome {
            kind: command.kind.clone(),
            rows,
        })
    })
}

/// Execute one ledger-bearing owner command: the primary statement and its
/// bounded follow-up family in order on the same caller-owned unit. Every kind
/// and bind arity is admitted before any I/O so a malformed family can never
/// leave a partially applied write. The receipt/audit/outbox ledger is written
/// by the composition caller under the same key.
pub fn execute_native_ledger_command<'a, R: NativeCommandRepository>(
    command: &'a NativeLedgerCommand,
    key: &'a str,
    repository: &'a mut R,
) -> NativeCommandFuture<'a, NativeCommandOutcome> {
    Box::pin(async move {
        // Validate the whole family before any I/O so no partial write is left.
        let admitted = admit(&command.command)?;
        command.command.plan(admitted)?;
        let values = command.command.values.clone();
        let mut admitted_followups = Vec::with_capacity(command.followups.len());
        for followup in &command.followups {
            let next = statement(&followup.kind).ok_or_else(native_command::invalid)?;
            if followup.values.len() != next.bind_count {
                return Err(native_command::invalid());
            }
            admitted_followups.push((next.sql, followup.values.clone()));
        }
        let mut rows = repository.execute(admitted.sql, values, key).await?;
        for (sql, next_values) in admitted_followups {
            rows += repository.execute(sql, next_values, key).await?;
        }
        Ok(NativeCommandOutcome {
            kind: command.command.kind.clone(),
            rows,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Counting(u64);
    impl NativeCommandRepository for Counting {
        fn connection(&mut self) -> Option<&mut PgConnection> {
            None
        }
        fn execute<'a>(
            &'a mut self,
            sql: &'static str,
            values: Vec<serde_json::Value>,
            _: &'a str,
        ) -> NativeCommandFuture<'a, u64> {
            assert!(sql.starts_with("INSERT") || sql.starts_with("UPDATE"));
            assert!(!values.is_empty());
            self.0 += 1;
            Box::pin(async { Ok(1) })
        }
    }

    fn ledger(values: serde_json::Value, followups: serde_json::Value) -> NativeLedgerCommand {
        NativeLedgerCommand::parse(&json!({
            "kind":"procurement_stmt_9",
            "values":values,
            "operation":"procurement.bill.decide",
            "recordId":"bill-1",
            "requestHash":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "result":{"status":"approved"},
            "authority":{"companyId":"co-1"},
            "statements":followups,
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn executes_ledger_family_in_order() {
        // stmt_9 UPDATE ... WHERE match_id=$1; stmt_10 UPDATE ... 6 binds.
        let command = ledger(
            json!(["bill-1"]),
            json!([{"kind":"procurement_stmt_10","values":["approved","u","ok",null,42,"bill-1"]}]),
        );
        let mut repo = Counting(0);
        let outcome = execute_native_ledger_command(&command, "key-0001", &mut repo)
            .await
            .unwrap();
        assert_eq!(outcome.rows, 2);
        assert_eq!(repo.0, 2);
    }

    #[tokio::test]
    async fn rejects_wrong_arity_before_any_io() {
        let command = ledger(
            json!(["bill-1"]),
            json!([{"kind":"procurement_stmt_10","values":["approved"]}]),
        );
        let mut repo = Counting(0);
        assert!(execute_native_ledger_command(&command, "key-0002", &mut repo)
            .await
            .is_err());
        assert_eq!(repo.0, 0);
    }
}
