//! Native PMS command ledger use case.
//!
//! The business statement family is already executed by the owner's native
//! owner-write route; this use case commits the workflow-compatible command
//! receipt, audit and outbox on one owner unit. Replay and assertions remain in
//! the TypeScript caller. No transaction is opened here and no authority is
//! minted: composition supplies the current actor and the serializable unit.
use crate::domain::pms_command::{PmsCommandLedger, conflict, invalid};
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;

pub type PmsCommandFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

/// Owner persistence port for the command ledger. Every method runs on the
/// same caller-owned serializable unit as the already-executed owner writes.
pub trait PmsCommandRepository: Send {
    type Error: From<BusinessError> + Send;

    fn lock_command<'a>(&'a mut self, key: &'a str) -> PmsCommandFuture<'a, (), Self::Error>;
    fn request_hash<'a>(
        &'a mut self,
        key: &'a str,
    ) -> PmsCommandFuture<'a, Option<String>, Self::Error>;
    fn insert_receipt<'a>(
        &'a mut self,
        command: &'a PmsCommandLedger,
    ) -> PmsCommandFuture<'a, (), Self::Error>;
    fn audit<'a>(
        &'a mut self,
        command: &'a PmsCommandLedger,
    ) -> PmsCommandFuture<'a, (), Self::Error>;
    fn outbox<'a>(
        &'a mut self,
        command: &'a PmsCommandLedger,
    ) -> PmsCommandFuture<'a, (), Self::Error>;
}

/// Commit the command receipt and its audit/outbox evidence. A stored receipt
/// with a different fingerprint is a hard conflict; an identical receipt is a
/// replay and returns the stored result without writing anything again.
pub async fn commit<R: PmsCommandRepository>(
    command: &PmsCommandLedger,
    repository: &mut R,
) -> Result<Value, R::Error> {
    repository.lock_command(&command.key).await?;
    if let Some(stored) = repository.request_hash(&command.key).await? {
        if stored != command.request_hash {
            return Err(conflict().into());
        }
        return serde_json::from_str(&command.result_json).map_err(|_| R::Error::from(invalid()));
    }
    repository.insert_receipt(command).await?;
    repository.audit(command).await?;
    repository.outbox(command).await?;
    serde_json::from_str(&command.result_json).map_err(|_| R::Error::from(invalid()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::pms_command::PmsCommandLedger;
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Recorder {
        seen: Mutex<Vec<&'static str>>,
        stored: Option<String>,
    }

    impl PmsCommandRepository for Recorder {
        type Error = BusinessError;
        fn lock_command<'a>(&'a mut self, _: &'a str) -> PmsCommandFuture<'a, (), Self::Error> {
            self.seen.lock().unwrap().push("lock");
            Box::pin(async { Ok(()) })
        }
        fn request_hash<'a>(
            &'a mut self,
            _: &'a str,
        ) -> PmsCommandFuture<'a, Option<String>, Self::Error> {
            let stored = self.stored.clone();
            Box::pin(async move { Ok(stored) })
        }
        fn insert_receipt<'a>(
            &'a mut self,
            _: &'a PmsCommandLedger,
        ) -> PmsCommandFuture<'a, (), Self::Error> {
            self.seen.lock().unwrap().push("receipt");
            Box::pin(async { Ok(()) })
        }
        fn audit<'a>(
            &'a mut self,
            _: &'a PmsCommandLedger,
        ) -> PmsCommandFuture<'a, (), Self::Error> {
            self.seen.lock().unwrap().push("audit");
            Box::pin(async { Ok(()) })
        }
        fn outbox<'a>(
            &'a mut self,
            _: &'a PmsCommandLedger,
        ) -> PmsCommandFuture<'a, (), Self::Error> {
            self.seen.lock().unwrap().push("outbox");
            Box::pin(async { Ok(()) })
        }
    }

    fn command() -> PmsCommandLedger {
        PmsCommandLedger::parse(&json!({
            "key": "pms-command-0002",
            "operation": "pms.import.apply",
            "recordId": "batch-1",
            "requestHash": "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef",
            "version": 2,
            "result": {"id": "batch-1"},
            "userId": "user-1",
            "assignmentId": "assignment-1",
            "companyId": "company-1",
            "authority": {},
            "scope": {"companyId": "company-1"},
            "now": 1
        }))
        .unwrap()
    }

    #[tokio::test]
    async fn commits_receipt_audit_outbox_in_order() {
        let mut repo = Recorder::default();
        let result = commit(&command(), &mut repo).await.unwrap();
        assert_eq!(result, json!({"id": "batch-1"}));
        assert_eq!(
            *repo.seen.lock().unwrap(),
            ["lock", "receipt", "audit", "outbox"]
        );
    }

    #[tokio::test]
    async fn identical_receipt_replays_without_writes() {
        let mut repo = Recorder::default();
        repo.stored =
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".to_owned());
        commit(&command(), &mut repo).await.unwrap();
        assert_eq!(*repo.seen.lock().unwrap(), ["lock"]);
    }

    #[tokio::test]
    async fn foreign_receipt_conflicts() {
        let mut repo = Recorder::default();
        repo.stored =
            Some("ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff".to_owned());
        assert!(commit(&command(), &mut repo).await.is_err());
        assert_eq!(*repo.seen.lock().unwrap(), ["lock"]);
    }
}
