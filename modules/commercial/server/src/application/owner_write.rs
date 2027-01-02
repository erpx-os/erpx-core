//! Native Commercial owner-write executor use case.
//!
//! The caller owns one serializable Holding transaction. Validates the closed
//! kind, replays an exact idempotency receipt and orders the owner write with
//! receipt/audit/outbox in the same unit. No other owner's business rows.
use crate::domain::owner_write::{OWNER_WRITE_OPERATION, OwnerWrite, invalid, parse_owner_write};
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, FailureKind, TimestampMillis,
};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;

pub type OwnerWriteFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct StoredReceipt {
    pub request_hash: String,
    pub result: Option<Value>,
}
#[derive(Clone, Debug)]
pub struct LedgerEntry<'a> {
    pub key: &'a str,
    pub operation: &'a str,
    pub record_type: &'static str,
    pub record_id: &'a str,
    pub actor_id: &'a str,
    pub request_hash: &'a str,
    pub result: &'a Value,
    pub now: i64,
}

pub trait OwnerWriteRepository: Send {
    type Error: From<BusinessError> + Send;
    fn connection(&mut self) -> Option<&mut PgConnection>;
    fn lock_command<'a>(&'a mut self, key: &'a str) -> OwnerWriteFuture<'a, (), Self::Error>;
    fn request_hash<'a>(
        &'a mut self,
        identity: &'a str,
    ) -> OwnerWriteFuture<'a, String, Self::Error>;
    fn receipt<'a>(
        &'a mut self,
        key: &'a str,
    ) -> OwnerWriteFuture<'a, Option<StoredReceipt>, Self::Error>;
    fn ledger<'a>(
        &'a mut self,
        entry: &'a LedgerEntry<'a>,
    ) -> OwnerWriteFuture<'a, (), Self::Error>;
    fn apply<'a>(&'a mut self, write: &'a OwnerWrite) -> OwnerWriteFuture<'a, (), Self::Error>;
}

#[derive(Serialize)]
struct CommandIdentity<'a> {
    operation: &'a str,
    actor_id: &'a str,
    input: &'a Value,
}

fn command_key(key: Option<&CommandKey>) -> Result<&CommandKey, BusinessError> {
    key.ok_or_else(|| {
        BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
    })
}

pub async fn execute_owner_write<R: OwnerWriteRepository>(
    actor_id: &str,
    raw: &Value,
    key: Option<&CommandKey>,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<Value, R::Error> {
    let key = command_key(key).map_err(R::Error::from)?;
    let write = parse_owner_write(raw).map_err(R::Error::from)?;
    repository.lock_command(key.as_str()).await?;
    let identity = serde_json::to_string(&CommandIdentity {
        operation: OWNER_WRITE_OPERATION,
        actor_id,
        input: raw,
    })
    .map_err(|_| R::Error::from(invalid()))?;
    let request_hash = repository.request_hash(&identity).await?;
    if let Some(receipt) = repository.receipt(key.as_str()).await? {
        if receipt.request_hash != request_hash {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "IDEMPOTENCY_CONFLICT",
                "This command was already used for a different Commercial write.",
            )
            .into());
        }
        return match receipt.result {
            Some(result) => Ok(result),
            None => Err(BusinessError::new(
                FailureKind::Conflict,
                "COMMAND_INCOMPLETE",
                "This command did not finish. Retry the same action.",
            )
            .into()),
        };
    }
    let result = serde_json::json!({ "id": write.record_id, "kind": write.kind });
    repository
        .ledger(&LedgerEntry {
            key: key.as_str(),
            operation: OWNER_WRITE_OPERATION,
            record_type: write.record_type,
            record_id: &write.record_id,
            actor_id,
            request_hash: &request_hash,
            result: &result,
            now: now.get(),
        })
        .await?;
    repository.apply(&write).await?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::owner_write::OwnerWrite;
    use std::collections::BTreeMap;

    #[test]
    fn command_key_is_required() {
        assert!(command_key(None).is_err());
        let key = CommandKey::new("commercial-owner-key-1").unwrap();
        assert!(command_key(Some(&key)).is_ok());
    }

    #[derive(Default)]
    struct Fake {
        receipts: BTreeMap<String, (String, Value)>,
        applied: Vec<String>,
        ledgers: usize,
    }

    impl OwnerWriteRepository for Fake {
        type Error = BusinessError;

        fn connection(&mut self) -> Option<&mut PgConnection> {
            None
        }

        fn lock_command<'a>(&'a mut self, _key: &'a str) -> OwnerWriteFuture<'a, (), Self::Error> {
            Box::pin(async move { Ok(()) })
        }

        fn request_hash<'a>(
            &'a mut self,
            identity: &'a str,
        ) -> OwnerWriteFuture<'a, String, Self::Error> {
            Box::pin(async move { Ok(identity.to_owned()) })
        }

        fn receipt<'a>(
            &'a mut self,
            key: &'a str,
        ) -> OwnerWriteFuture<'a, Option<StoredReceipt>, Self::Error> {
            Box::pin(async move {
                Ok(self.receipts.get(key).map(|(hash, result)| StoredReceipt {
                    request_hash: hash.clone(),
                    result: Some(result.clone()),
                }))
            })
        }

        fn ledger<'a>(
            &'a mut self,
            entry: &'a LedgerEntry<'a>,
        ) -> OwnerWriteFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.ledgers += 1;
                self.receipts.insert(
                    entry.key.to_owned(),
                    (entry.request_hash.to_owned(), entry.result.clone()),
                );
                Ok(())
            })
        }

        fn apply<'a>(&'a mut self, write: &'a OwnerWrite) -> OwnerWriteFuture<'a, (), Self::Error> {
            Box::pin(async move {
                self.applied.push(write.kind.to_owned());
                Ok(())
            })
        }
    }

    #[tokio::test]
    async fn executes_once_replays_receipt_and_conflicts_on_key_reuse() {
        let body = serde_json::json!({
            "kind": "review.evidence",
            "recordId": "company-1",
            "companyId": "company-1",
            "values": [
                "change-set-1", "company-1", "user-1", "assignment-1",
                "platform_admin", 2, "authority-rev-1", "catalogue-hash",
                "review-hash", 1000, 2000, "{\"source\":\"unit\"}"
            ],
        });
        let key = CommandKey::new("review-evidence-key-1").unwrap();
        let now = TimestampMillis::new(2000);
        let mut fake = Fake::default();
        let result = execute_owner_write("user-1", &body, Some(&key), &mut fake, now)
            .await
            .unwrap();
        assert_eq!(result, serde_json::json!({"id": "company-1", "kind": "review_evidence"}));
        assert_eq!(fake.applied, ["review_evidence"]);
        assert_eq!(fake.ledgers, 1);
        let replay = execute_owner_write("user-1", &body, Some(&key), &mut fake, now)
            .await
            .unwrap();
        assert_eq!(replay, result);
        assert_eq!(fake.applied.len(), 1);
        assert_eq!(fake.ledgers, 1);
        let mut changed = body.clone();
        changed["values"][8] = serde_json::json!("other-review-hash");
        let conflict = execute_owner_write("user-1", &changed, Some(&key), &mut fake, now)
            .await
            .unwrap_err();
        assert_eq!(conflict.code, "IDEMPOTENCY_CONFLICT");
        assert_eq!(fake.applied.len(), 1);
        let unknown = serde_json::json!({"kind": "bogus", "recordId": "x", "values": []});
        let missing = execute_owner_write("user-1", &body, None, &mut fake, now)
            .await
            .unwrap_err();
        assert_eq!(missing.code, "COMMAND_KEY_REQUIRED");
        let invalid = execute_owner_write("user-1", &unknown, Some(&key), &mut fake, now)
            .await
            .unwrap_err();
        assert_eq!(invalid.code, "COMMERCIAL_OWNER_WRITE_INVALID");
        assert_eq!(fake.applied.len(), 1);
    }
}
