//! Native Finance owner-write use case.
//!
//! The use case validates the typed kind and positional values against the
//! domain allow-list, admits canonical SQL through the owner port, and delegates
//! execution to the owner repository port on the caller-owned serializable unit.
//! It never accepts SQL text from a caller; a pure `build` helper remains for
//! tooling that must inspect an admitted statement without executing it.
use crate::domain::finance_owner_write::{
    OwnerStatement, OwnerWriteEnvelope, invalid, unsupported_kind, validate,
};
use erpx_platform_runtime_server::public::http_support::serde_json::Value;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;

/// Boxed future returned by the owner repository port.
pub type OwnerWriteFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Outcome of one executed owner command. Row data is intentionally absent:
/// retained native writes are command effects; reads stay on the query path.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct OwnerWriteOutcome {
    pub kind: String,
    pub rows: u64,
    /// The caller's application result when a receipt envelope was supplied.
    /// Absent for the retained generic `finance.owner.{kind}` callers.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
}

/// Owner repository port implemented by the Postgres adapter in this crate.
/// It receives an admitted statement and its full-parity positional payload;
/// it never sees raw SQL text from a caller.
pub trait OwnerWriteRepository: Send {
    /// Caller-owned transaction connection so the DML and the
    /// receipt/audit/outbox ledger share one unit. Fakes may return `None`.
    fn connection(&mut self) -> Option<&mut PgConnection>;

    /// Mutable receipt envelope. Callers set the workflow identity before the
    /// command; the adapter writes it in the same unit as the DML. The type is
    /// domain-local but its fields are public, so composition sets them by
    /// inference without importing owner internals.
    fn envelope_mut(&mut self) -> &mut OwnerWriteEnvelope;

    fn execute<'a>(
        &'a mut self,
        kind: &'a str,
        values: Vec<Value>,
        key: &'a str,
        now: i64,
    ) -> OwnerWriteFuture<'a, u64>;
}

/// Owner port supplying canonical SQL for an allow-listed kind.
pub trait OwnerStatementPort: Send + Sync {
    /// Canonical SQL for a kind and an exact positional value count. Returning
    /// `None` fails the command closed; no caller SQL is ever used.
    fn sql(&self, kind: &str, value_count: usize) -> Option<String>;
}

pub struct FinanceOwnerWrite<P: OwnerStatementPort> {
    port: P,
}

impl<P: OwnerStatementPort> FinanceOwnerWrite<P> {
    pub fn new(port: P) -> Self {
        Self { port }
    }

    /// Build the authoritative statement for one validated command.
    pub fn build(&self, kind: &str, values: Vec<Value>) -> Result<OwnerStatement, BusinessError> {
        validate(kind, &values)?;
        let sql = self
            .port
            .sql(kind, values.len())
            .ok_or_else(unsupported_kind)?;
        if sql.matches('?').count() != values.len() {
            return Err(invalid());
        }
        Ok(OwnerStatement {
            sql: sql.to_owned(),
            values,
        })
    }
}

/// Execute one admitted owner command on the caller's unit of work. Admission
/// (kind allow-list, bind arity, value bounds) happens before any I/O.
pub fn execute_command<'a, R: OwnerWriteRepository>(
    kind: &'a str,
    values: Vec<Value>,
    key: &'a str,
    now: i64,
    repository: &'a mut R,
) -> OwnerWriteFuture<'a, OwnerWriteOutcome> {
    Box::pin(async move {
        validate(kind, &values)?;
        let result = {
            let envelope = repository.envelope_mut();
            envelope.validate()?;
            envelope.result.clone()
        };
        let rows = repository.execute(kind, values, key, now).await?;
        Ok(OwnerWriteOutcome {
            kind: kind.to_owned(),
            rows,
            result,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::json;

    struct Port;
    impl OwnerStatementPort for Port {
        fn sql(&self, kind: &str, _value_count: usize) -> Option<String> {
            match kind {
                "two" => Some("UPDATE t SET a=? WHERE id=?".to_owned()),
                "zero" => Some("DELETE FROM t".to_owned()),
                _ => None,
            }
        }
    }

    #[test]
    fn builds_binds_in_order_and_rejects_unknown_kinds() {
        let use_case = FinanceOwnerWrite::new(Port);
        let built = use_case.build("two", vec![json!(7), json!("id")]).unwrap();
        assert_eq!(built.values, vec![json!(7), json!("id")]);
        assert!(use_case.build("zero", vec![]).is_ok());
        assert!(use_case.build("nope", vec![json!(1)]).is_err());
        assert!(use_case.build("two", vec![json!(1)]).is_err());
    }

    #[derive(Default)]
    struct FakeRepository {
        envelope: OwnerWriteEnvelope,
        executed: usize,
        seen: Option<(String, String, String)>,
    }

    impl OwnerWriteRepository for FakeRepository {
        fn connection(&mut self) -> Option<&mut PgConnection> {
            None
        }
        fn envelope_mut(&mut self) -> &mut OwnerWriteEnvelope {
            &mut self.envelope
        }
        fn execute<'a>(
            &'a mut self,
            _kind: &'a str,
            _values: Vec<Value>,
            key: &'a str,
            _now: i64,
        ) -> OwnerWriteFuture<'a, u64> {
            self.executed += 1;
            self.seen = Some((
                self.envelope.operation.clone().unwrap_or_default(),
                self.envelope.record_id.clone().unwrap_or_default(),
                key.to_owned(),
            ));
            Box::pin(async { Ok(1) })
        }
    }

    #[tokio::test]
    async fn envelope_is_validated_and_its_result_is_returned() {
        let mut repository = FakeRepository::default();
        repository.envelope = OwnerWriteEnvelope {
            operation: Some("money.preference.set".into()),
            record_id: Some("company:user".into()),
            request_hash: Some("a".repeat(64)),
            result: Some(json!({"currency": "THB"})),
            authority: Some(json!({"companyId": "company"})),
        };
        let outcome = execute_command("two", vec![json!(1), json!("id")], "caller-key", 1, &mut repository)
            .await
            .unwrap();
        assert_eq!(outcome.kind, "two");
        assert_eq!(outcome.rows, 1);
        assert_eq!(outcome.result, Some(json!({"currency": "THB"})));
        assert_eq!(repository.executed, 1);
        assert_eq!(
            repository.seen,
            Some((
                "money.preference.set".into(),
                "company:user".into(),
                "caller-key".into()
            ))
        );
    }

    #[tokio::test]
    async fn unbounded_envelope_is_rejected_before_execution() {
        let mut repository = FakeRepository::default();
        repository.envelope.result = Some(json!("x".repeat(64 * 1024 + 1)));
        assert!(
            execute_command("two", vec![json!(1), json!("id")], "caller-key", 1, &mut repository)
                .await
                .is_err()
        );
        assert_eq!(repository.executed, 0);
    }

    #[tokio::test]
    async fn generic_caller_has_no_result() {
        let mut repository = FakeRepository::default();
        let outcome = execute_command("zero", vec![], "caller-key", 1, &mut repository)
            .await
            .unwrap();
        assert_eq!(outcome.result, None);
        assert_eq!(outcome.rows, 1);
    }
}
