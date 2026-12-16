//! Application use case for the native Platform Administration release command
//! path. It admits every statement against the owner allow-list and arity fence
//! before any I/O, then executes the fixed family through an owner repository
//! port. The caller-owned serializable unit and the receipt/audit/outbox ledger
//! are bound by the Postgres adapter and are never opened or duplicated here.
use crate::adapters::owner_write_postgres::PgOwnerWrite;
use crate::domain::owner_write_registry::validate;
use crate::domain::release_command::ReleaseCommand;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;

pub type ReleaseCommandFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug, Default)]
pub struct ReleaseCommandOutcome {
    pub kind: String,
    pub statements: usize,
    pub rows: u64,
}

/// Owner repository port implemented by the Postgres adapter in this crate.
pub trait ReleaseCommandRepository: Send {
    fn connection(&mut self) -> Option<&mut PgConnection>;

    fn execute<'a>(
        &'a mut self,
        sql: &'static str,
        values: &'a [Value],
        key: &'a str,
    ) -> ReleaseCommandFuture<'a, u64>;
}

/// One admitted statement: owner SQL from the allow-list plus the caller's
/// positional values. No caller SQL ever reaches this structure.
#[derive(Clone, Debug)]
pub struct AdmittedStatement {
    pub sql: &'static str,
    pub values: Vec<Value>,
}

/// Resolve a kind to fixed owner SQL and validate exact bind arity.
pub fn admit_statement(kind: &str, values: &[Value]) -> Result<AdmittedStatement, BusinessError> {
    validate(kind, values.len())?;
    Ok(AdmittedStatement {
        sql: PgOwnerWrite::sql(kind)?,
        values: values.to_vec(),
    })
}

/// Validate the whole command family before any I/O so a malformed follow-up
/// cannot leave a partially applied statement sequence behind.
pub fn admit(command: &ReleaseCommand) -> Result<Vec<AdmittedStatement>, BusinessError> {
    let mut family = Vec::with_capacity(command.statements.len() + 1);
    family.push(admit_statement(&command.kind, &command.values)?);
    for followup in &command.statements {
        family.push(admit_statement(&followup.kind, &followup.values)?);
    }
    Ok(family)
}

/// Execute one admitted native release command on the caller's unit of work.
pub fn execute_release_command<'a, R: ReleaseCommandRepository>(
    command: &'a ReleaseCommand,
    key: &'a str,
    repository: &'a mut R,
) -> ReleaseCommandFuture<'a, ReleaseCommandOutcome> {
    Box::pin(async move {
        let family = admit(command)?;
        let mut rows = 0u64;
        for statement in &family {
            rows += repository
                .execute(statement.sql, &statement.values, key)
                .await?;
        }
        Ok(ReleaseCommandOutcome {
            kind: command.kind.clone(),
            statements: family.len(),
            rows,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::owner_write_registry::{PL_RELEASE_REVOKE, PL_RELEASE_VERSION_STEP};
    use crate::domain::release_command::MAX_STATEMENTS;
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorder {
        seen: Mutex<Vec<(String, usize)>>,
    }

    impl ReleaseCommandRepository for Recorder {
        fn connection(&mut self) -> Option<&mut PgConnection> {
            None
        }
        fn execute<'a>(
            &'a mut self,
            sql: &'static str,
            values: &'a [Value],
            _: &'a str,
        ) -> ReleaseCommandFuture<'a, u64> {
            self.seen
                .lock()
                .unwrap()
                .push((sql.to_owned(), values.len()));
            Box::pin(async { Ok(1) })
        }
    }

    fn command(raw: serde_json::Value) -> ReleaseCommand {
        ReleaseCommand::parse(&raw).unwrap()
    }

    fn base() -> serde_json::Value {
        json!({
            "kind": PL_RELEASE_REVOKE,
            "values":[1,2,3,"c-1","r-1"],
            "now":42,
            "operation":"release.acceptance.revoke",
            "recordId":"r-1",
            "requestHash":"0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "result":{"id":"r-1"},
            "authority":{"companyId":"c-1"}
        })
    }

    #[test]
    fn rejects_unknown_kind_before_io() {
        let mut raw = base();
        raw["kind"] = json!("not_a_real_kind");
        assert!(admit(&command(raw)).is_err());
    }

    #[test]
    fn rejects_wrong_arity_before_io() {
        let mut raw = base();
        raw["values"] = json!([1]);
        assert!(admit(&command(raw)).is_err());
        raw = base();
        raw["values"] = (0..66).map(|_| json!(1)).collect();
        assert!(ReleaseCommand::parse(&raw).is_err());
    }

    #[tokio::test]
    async fn executes_fixed_followup_family_in_order() {
        let mut raw = base();
        raw["statements"] = json!([{"kind": PL_RELEASE_VERSION_STEP, "values":[2,42,"c-1","r-1"]}]);
        let mut repo = Recorder::default();
        let outcome = execute_release_command(&command(raw), "key-0001", &mut repo)
            .await
            .unwrap();
        assert_eq!(outcome.statements, 2);
        assert_eq!(outcome.rows, 2);
        let seen = repo.seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        assert!(seen[0].0.contains("UPDATE company_release_acceptances"));
        assert!(seen[1].1 == 4);
    }

    #[tokio::test]
    async fn malformed_followup_is_rejected_before_any_execution() {
        let mut raw = base();
        raw["statements"] = json!([{"kind": PL_RELEASE_VERSION_STEP, "values":[1]}]);
        let mut repo = Recorder::default();
        assert!(execute_release_command(&command(raw), "key-0002", &mut repo)
            .await
            .is_err());
        assert!(repo.seen.lock().unwrap().is_empty());
    }

    #[test]
    fn statement_family_is_bounded() {
        assert!(MAX_STATEMENTS > 1);
    }
}
