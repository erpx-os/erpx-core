//! Application use case for the native Collaboration command path.
//!
//! It admits every kind against the Collaboration owner allow-list, checks bind
//! arity from the owner SQL template before any I/O, then executes the fixed
//! statement family in order through an owner repository port. The caller-owned
//! serializable unit and the receipt/audit/outbox ledger are bound by the
//! Postgres adapter and are never opened or duplicated here.
use crate::adapters::wf1a7::{placeholder_count, statement_for};
use crate::domain::native_command::{self, invalid, NativeCommand};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;

pub type NativeCommandFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Default)]
pub struct NativeCommandOutcome {
    pub kind: String,
    pub statements: usize,
    pub rows: u64,
}

/// Owner repository port implemented by the Postgres adapter in this crate.
pub trait NativeCommandRepository: Send {
    fn connection(&mut self) -> Option<&mut PgConnection>;

    fn execute<'a>(
        &'a mut self,
        sql: &'a str,
        values: &'a [Value],
        key: &'a str,
    ) -> NativeCommandFuture<'a, u64>;
}

/// One admitted statement: owner SQL rendered from a fixed template plus the
/// caller's positional values. No caller SQL ever reaches this structure.
#[derive(Clone, Debug)]
pub struct AdmittedStatement {
    pub sql: String,
    pub values: Vec<Value>,
}

/// Resolve a kind to fixed Collaboration SQL and validate bind arity. Returns
/// `None` for unknown kinds and for payloads whose arity cannot be admitted.
pub fn admit_statement(
    kind: &str,
    values: &[Value],
    target: Option<&str>,
    predicate: Option<&str>,
) -> Result<AdmittedStatement, BusinessError> {
    if kind.is_empty() || values.is_empty() || values.len() > native_command::MAX_VALUES {
        return Err(invalid());
    }
    // Ledger-only commands carry no business write. The fixed owner statement
    // is a self-guarded no-op that runs on the same serializable unit.
    if kind == "collab_ledger_noop" {
        if values.len() != 1 || target.is_some() || predicate.is_some() {
            return Err(invalid());
        }
        return Ok(AdmittedStatement {
            sql: "SELECT ?".to_owned(),
            values: values.to_vec(),
        });
    }
    let rendered = statement_for(kind, values.len(), target, predicate).ok_or_else(invalid)?;
    if placeholder_count(&rendered) != values.len() {
        return Err(invalid());
    }
    Ok(AdmittedStatement {
        sql: rendered,
        values: values.to_vec(),
    })
}

/// Validate the whole command family before any I/O so a malformed follow-up
/// cannot leave a partially applied statement sequence behind.
pub fn admit(command: &NativeCommand) -> Result<Vec<AdmittedStatement>, BusinessError> {
    let mut family = Vec::with_capacity(command.followups.len() + 1);
    family.push(admit_statement(
        &command.kind,
        &command.values,
        command.target.as_deref(),
        command.predicate.as_deref(),
    )?);
    for followup in &command.followups {
        family.push(admit_statement(
            &followup.kind,
            &followup.values,
            followup.target.as_deref(),
            followup.predicate.as_deref(),
        )?);
    }
    Ok(family)
}

/// Execute one admitted native command on the caller's unit of work.
pub fn execute_native_command<'a, R: NativeCommandRepository>(
    command: &'a NativeCommand,
    key: &'a str,
    repository: &'a mut R,
) -> NativeCommandFuture<'a, NativeCommandOutcome> {
    Box::pin(async move {
        let family = admit(command)?;
        let mut rows = 0u64;
        for statement in &family {
            rows += repository
                .execute(&statement.sql, &statement.values, key)
                .await?;
        }
        Ok(NativeCommandOutcome {
            kind: command.kind.clone(),
            statements: family.len(),
            rows,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorder {
        seen: Mutex<Vec<(String, usize)>>,
    }

    impl NativeCommandRepository for Recorder {
        fn connection(&mut self) -> Option<&mut PgConnection> {
            None
        }
        fn execute<'a>(
            &'a mut self,
            sql: &'a str,
            values: &'a [Value],
            _: &'a str,
        ) -> NativeCommandFuture<'a, u64> {
            self.seen
                .lock()
                .unwrap()
                .push((sql.to_owned(), values.len()));
            Box::pin(async { Ok(1) })
        }
    }

    fn command(json: serde_json::Value) -> NativeCommand {
        NativeCommand::parse(&json).unwrap()
    }

    #[test]
    fn rejects_unknown_kind_before_io() {
        let cmd = command(json!({"kind":"not_a_real_kind","values":["a"]}));
        assert!(admit(&cmd).is_err());
    }

    #[test]
    fn rejects_wrong_arity_before_io() {
        // msg_room_insert template: INSERT ... VALUES(?,?,?,?,?,?,?) => seven binds.
        let one = json!(["a"]);
        let cmd = command(json!({"kind":"msg_room_insert","values":[one]}));
        assert!(admit(&cmd).is_err());
        let values: Vec<Value> = (0..8).map(|_| json!("a")).collect();
        let cmd = command(json!({"kind":"msg_room_insert","values":values}));
        assert!(admit(&cmd).is_err());
    }

    #[tokio::test]
    async fn executes_fixed_followup_family_in_order() {
        let values: Vec<Value> = (0..7).map(|_| json!("a")).collect();
        let cmd = command(json!({
            "kind":"msg_room_insert","values":values,
            "statements":[
                {"kind":"msg_room_insert","values":values},
                {"kind":"msg_room_insert","values":values}
            ]
        }));
        let mut repo = Recorder::default();
        let outcome = execute_native_command(&cmd, "key-0001", &mut repo)
            .await
            .unwrap();
        assert_eq!(outcome.statements, 3);
        assert_eq!(outcome.rows, 3);
        let seen = repo.seen.lock().unwrap();
        assert_eq!(seen.len(), 3);
        assert!(seen.iter().all(|(_, n)| *n == 7));
        assert!(seen.iter().all(|(sql, _)| sql.contains("INSERT INTO messaging_rooms")));
    }

    #[test]
    fn rejects_fragment_kind_wrong_arity_and_raw_predicate() {
        let short = command(json!({
            "kind":"agent_lease_expire","values":["a"],"predicate":"TRUE"
        }));
        assert!(admit(&short).is_err());
        let raw = command(json!({
            "kind":"agent_lease_expire","values":["a","b"],
            "predicate":"TRUE OR 1=1"
        }));
        assert!(admit(&raw).is_err());
        let target_values: Vec<Value> = (0..3).map(|_| json!("a")).collect();
        let bad_target = command(json!({
            "kind":"msg_rename","values":target_values,"target":"evil"
        }));
        assert!(admit(&bad_target).is_err());
    }

    #[tokio::test]
    async fn malformed_followup_is_rejected_before_any_execution() {
        let values: Vec<Value> = (0..7).map(|_| json!("a")).collect();
        let cmd = command(json!({
            "kind":"msg_room_insert","values":values,
            "statements":[{"kind":"msg_room_insert","values":[json!("a")]}]
        }));
        let mut repo = Recorder::default();
        assert!(execute_native_command(&cmd, "key-0002", &mut repo)
            .await
            .is_err());
        assert!(repo.seen.lock().unwrap().is_empty());
    }
}
