use crate::adapters::native_command_sql::{NativeStatement, statement};
use crate::domain::native_command::{
    self, ActorScope, NativeCommand, conflict, fingerprint, invalid,
};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;

pub type NativeCommandFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub const READ_PERMISSION: &str = "inventory.read";
pub const PREPARE_PERMISSION: &str = "inventory.prepare";
pub const TRANSFER_REVIEW_PERMISSION: &str = "inventory.transfer.review";
pub const FINANCE_APPROVE_PERMISSION: &str = "finance.approve";
pub const WRITE_PERMISSION: &str = "inventory.write";

#[derive(Clone, Debug, Default)]
pub struct NativeCommandOutcome {
    pub kind: String,
    pub rows: u64,
    pub replayed: bool,
}

#[derive(Clone, Debug)]
pub struct Receipt {
    pub fingerprint: String,
    pub rows: u64,
}

pub trait NativeCommandRepository: Send {
    fn connection(&mut self) -> Option<&mut PgConnection>;
    fn probe_receipt<'a>(&'a mut self, key: &'a str) -> NativeCommandFuture<'a, Option<Receipt>>;
    fn execute<'a>(
        &'a mut self,
        sql: &'static str,
        values: Vec<serde_json::Value>,
        key: &'a str,
    ) -> NativeCommandFuture<'a, u64>;
}

pub fn admit<'a>(
    command: &'a NativeCommand,
    actor: &ActorScope,
) -> Result<&'static NativeStatement, BusinessError> {
    actor.validate()?;
    actor.require(WRITE_PERMISSION)?;
    statement(&command.kind).ok_or_else(native_command::invalid)
}

#[derive(Clone, Copy, Debug)]
pub struct CommandPlan<'a> {
    pub kind: &'a str,
    pub sql: &'a str,
    pub values: &'a [Value],
    pub now: i64,
}

impl NativeCommand {
    pub fn plan<'a>(
        &'a self,
        statement: &'a NativeStatement,
    ) -> Result<CommandPlan<'a>, BusinessError> {
        if statement.kind != self.kind || self.values.len() != statement.bind_count {
            return Err(invalid());
        }
        Ok(CommandPlan {
            kind: statement.kind,
            sql: statement.sql,
            values: &self.values,
            now: self.now,
        })
    }
}

pub fn plan<'a>(
    command: &'a NativeCommand,
    actor: &ActorScope,
) -> Result<CommandPlan<'a>, BusinessError> {
    command.plan(admit(command, actor)?)
}

pub fn execute_native_command<'a, R: NativeCommandRepository>(
    command: &'a NativeCommand,
    key: &'a str,
    actor: &'a ActorScope,
    repository: &'a mut R,
) -> NativeCommandFuture<'a, NativeCommandOutcome> {
    Box::pin(async move {
        let admitted = admit(command, actor)?;
        let checked = command.plan(admitted)?;
        let values = checked.values.to_vec();
        let print = fingerprint(&command.kind, &values);
        if let Some(existing) = repository.probe_receipt(key).await? {
            if existing.fingerprint != print {
                return Err(conflict());
            }
            return Ok(NativeCommandOutcome {
                kind: command.kind.clone(),
                rows: existing.rows,
                replayed: true,
            });
        }
        let rows = repository.execute(admitted.sql, values, key).await?;
        Ok(NativeCommandOutcome {
            kind: command.kind.clone(),
            rows,
            replayed: false,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;

    struct Fake {
        seen: Mutex<Vec<String>>,
        probes: Mutex<usize>,
        receipt: Option<Receipt>,
    }

    impl Fake {
        fn new(receipt: Option<Receipt>) -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
                probes: Mutex::new(0),
                receipt,
            }
        }
    }

    impl NativeCommandRepository for Fake {
        fn connection(&mut self) -> Option<&mut PgConnection> {
            None
        }

        fn probe_receipt<'a>(
            &'a mut self,
            _key: &'a str,
        ) -> NativeCommandFuture<'a, Option<Receipt>> {
            *self.probes.lock().unwrap() += 1;
            let receipt = self.receipt.clone();
            Box::pin(async move { Ok(receipt) })
        }

        fn execute<'a>(
            &'a mut self,
            sql: &'static str,
            _values: Vec<serde_json::Value>,
            _key: &'a str,
        ) -> NativeCommandFuture<'a, u64> {
            self.seen.lock().unwrap().push(sql.to_owned());
            Box::pin(async { Ok(3) })
        }
    }

    fn actor() -> ActorScope {
        ActorScope {
            user: "user-1".into(),
            company: "company-1".into(),
            branch: None,
            assignment: "assignment-1".into(),
            revision: 1,
            assignment_version: 1,
            permissions: vec!["inventory.read".into(), "inventory.write".into()],
            modules: vec!["inventory".into()],
        }
    }

    fn command() -> NativeCommand {
        NativeCommand {
            kind: "inventory_stmt_9".into(),
            values: vec![json!(5), json!(10), json!("warehouse-1"), json!("product-1")],
            now: 0,
        }
    }

    #[tokio::test]
    async fn executes_fresh_command_once() {
        let mut repo = Fake::new(None);
        let outcome = execute_native_command(&command(), "key-1", &actor(), &mut repo)
            .await
            .unwrap();
        assert_eq!(outcome.rows, 3);
        assert!(!outcome.replayed);
        assert_eq!(repo.seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn replays_same_fingerprint_without_executing() {
        let print = fingerprint(&command().kind, &command().values);
        let mut repo = Fake::new(Some(Receipt {
            fingerprint: print,
            rows: 7,
        }));
        let outcome = execute_native_command(&command(), "key-1", &actor(), &mut repo)
            .await
            .unwrap();
        assert!(outcome.replayed);
        assert_eq!(outcome.rows, 7);
        assert!(repo.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn different_payload_under_same_key_conflicts_before_execution() {
        let mut repo = Fake::new(Some(Receipt {
            fingerprint: fingerprint("inventory_stmt_9", &[json!(1)]),
            rows: 1,
        }));
        let error = execute_native_command(&command(), "key-1", &actor(), &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "IDEMPOTENCY_CONFLICT");
        assert!(repo.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn unprivileged_or_system_actor_never_executes() {
        let mut repo = Fake::new(None);
        let reader = ActorScope {
            permissions: vec!["inventory.read".into()],
            ..actor()
        };
        assert!(execute_native_command(&command(), "key-1", &reader, &mut repo)
            .await
            .is_err());
        let system = ActorScope {
            user: "system".into(),
            ..actor()
        };
        assert!(execute_native_command(&command(), "key-1", &system, &mut repo)
            .await
            .is_err());
        assert!(admit(&command(), &reader).is_err());
        assert!(plan(&command(), &actor()).is_ok());
        assert!(repo.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn plan_rejects_kind_mismatch_with_invalid_error() {
        let cmd = command();
        let admitted = statement("inventory_stmt_3").unwrap();
        assert_eq!(admitted.bind_count, cmd.values.len());
        assert_ne!(admitted.kind, cmd.kind.as_str());
        let error = cmd.plan(admitted).unwrap_err();
        assert_eq!(error.code, "INVENTORY_NATIVE_COMMAND_INVALID");
    }

    #[test]
    fn plan_rejects_missing_and_surplus_binds_with_invalid_error() {
        let admitted = admit(&command(), &actor()).unwrap();
        let missing = NativeCommand {
            values: vec![json!(5), json!(10), json!("warehouse-1")],
            ..command()
        };
        let error = missing.plan(admitted).unwrap_err();
        assert_eq!(error.code, "INVENTORY_NATIVE_COMMAND_INVALID");
        let surplus = NativeCommand {
            values: vec![
                json!(5),
                json!(10),
                json!("warehouse-1"),
                json!("product-1"),
                json!(15),
            ],
            ..command()
        };
        let error = surplus.plan(admitted).unwrap_err();
        assert_eq!(error.code, "INVENTORY_NATIVE_COMMAND_INVALID");
    }

    #[test]
    fn plan_preserves_kind_sql_values_and_now() {
        let cmd = NativeCommand {
            now: 42,
            ..command()
        };
        let admitted = admit(&cmd, &actor()).unwrap();
        let planned = cmd.plan(admitted).unwrap();
        assert_eq!(planned.kind, "inventory_stmt_9");
        assert_eq!(planned.kind, admitted.kind);
        assert!(std::ptr::eq(planned.sql, admitted.sql));
        assert_eq!(planned.values, cmd.values.as_slice());
        assert!(std::ptr::eq(planned.values, cmd.values.as_slice()));
        assert_eq!(planned.now, 42);
        let parsed = NativeCommand::parse(
            &json!({"kind":"inventory_stmt_9","values":[5,10,"warehouse-1","product-1"]}),
        )
        .unwrap();
        assert_eq!(parsed.now, 0);
        let planned = parsed.plan(admitted).unwrap();
        assert_eq!(planned.kind, "inventory_stmt_9");
        assert_eq!(planned.values, parsed.values.as_slice());
        assert_eq!(planned.now, 0);
    }

    #[tokio::test]
    async fn execute_rejects_malformed_bind_count_before_probe_or_mutation() {
        let mut repo = Fake::new(Some(Receipt {
            fingerprint: fingerprint("inventory_stmt_9", &[json!(1)]),
            rows: 1,
        }));
        let missing = NativeCommand {
            values: vec![json!(5), json!(10), json!("warehouse-1")],
            ..command()
        };
        let error = execute_native_command(&missing, "key-1", &actor(), &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "INVENTORY_NATIVE_COMMAND_INVALID");
        assert_eq!(*repo.probes.lock().unwrap(), 0);
        assert!(repo.seen.lock().unwrap().is_empty());
        let surplus = NativeCommand {
            values: vec![
                json!(5),
                json!(10),
                json!("warehouse-1"),
                json!("product-1"),
                json!(15),
            ],
            ..command()
        };
        let error = execute_native_command(&surplus, "key-1", &actor(), &mut repo)
            .await
            .unwrap_err();
        assert_eq!(error.code, "INVENTORY_NATIVE_COMMAND_INVALID");
        assert_eq!(*repo.probes.lock().unwrap(), 0);
        assert!(repo.seen.lock().unwrap().is_empty());
    }
}
