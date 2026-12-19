use crate::adapters::native_command_sql::{NativeStatement, statement};
use crate::domain::native_command::{
    self, ActorScope, CommandPlan, NativeCommand, conflict, fingerprint,
};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;

pub type NativeCommandFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub const READ_PERMISSION: &str = "inventory.read";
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
        receipt: Option<Receipt>,
    }

    impl Fake {
        fn new(receipt: Option<Receipt>) -> Self {
            Self {
                seen: Mutex::new(Vec::new()),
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
}
