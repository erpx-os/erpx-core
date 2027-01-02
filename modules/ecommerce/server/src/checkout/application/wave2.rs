//! Native Ecommerce wave2 owner-write executor use case.
//!
//! The caller owns one serializable Holding transaction. This layer validates
//! the closed owner kind, replays an exact idempotency receipt, and orders the
//! owner write together with the command receipt, audit event and outbox event
//! in the same unit. It never opens a transaction and never touches another
//! owner's business rows.
use crate::shared::domain::actor::EcommerceActor;
use crate::cart::domain::cart::ValidatedCheckoutCreate;
use crate::checkout::domain::wave2::{OwnerWrite, WAVE2_OPERATION, invalid, parse_owner_write};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, FailureKind, TimestampMillis,
};
use serde::Serialize;
use serde_json::Value;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;

pub type MoneySnapshotFuture<'a> =
    Pin<Box<dyn Future<Output = Result<(), PgTransactionError<BusinessError>>> + Send + 'a>>;

/// Finance-owned money evidence port. Composition binds the Finance owner so
/// an E-commerce cart line and its quote snapshot commit in one transaction.
pub trait MoneySnapshotWriter: Send + Sync {
    fn insert<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        values: &'a [Value],
    ) -> MoneySnapshotFuture<'a>;
}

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

/// Owner repository port. The adapter is the only place allowed to hold SQL.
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
        BusinessError::invalid(
            "COMMAND_KEY_REQUIRED",
            "Use a valid Idempotency-Key for this action.",
        )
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
        operation: WAVE2_OPERATION,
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
                "This command was already used for a different E-commerce write.",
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
    let result = serde_json::json!({
        "id": write.record_id,
        "kind": write.kind,
    });
    persist_write(
        repository,
        actor_id,
        key,
        &write,
        &request_hash,
        &result,
        now,
    )
    .await?;
    Ok(result)
}

pub(crate) async fn persist_write<R: OwnerWriteRepository>(
    repository: &mut R,
    actor_id: &str,
    key: &CommandKey,
    write: &OwnerWrite,
    request_hash: &str,
    result: &Value,
    now: TimestampMillis,
) -> Result<(), R::Error> {
    repository
        .ledger(&LedgerEntry {
            key: key.as_str(),
            operation: WAVE2_OPERATION,
            record_type: write.record_type,
            record_id: &write.record_id,
            actor_id,
            request_hash,
            result,
            now: now.get(),
        })
        .await?;
    repository.apply(write).await
}

pub(crate) fn checkout_identity(actor: &EcommerceActor, input: &ValidatedCheckoutCreate) -> String {
    serde_json::json!({
        "operation": "ecommerce.checkout.create.v1",
        "holding": actor.holding_id.as_str(),
        "company": actor.company_id.as_str(),
        "branch": actor.branch_id.as_ref().map(|id| id.as_str()),
        "department": actor.department_id.as_ref().map(|id| id.as_str()),
        "assignment": actor.assignment_id.as_str(),
        "actor": actor.user_id.as_str(),
        "cartId": input.cart_id,
        "expectedVersion": input.expected_version,
        "orderDate": input.order_date,
        "dueDate": input.due_date,
    })
    .to_string()
}

pub(crate) fn checkout_owner_result(input: &ValidatedCheckoutCreate) -> Value {
    serde_json::json!({"id": input.id, "kind": "checkout_create"})
}

pub(crate) fn checkout_result(input: &ValidatedCheckoutCreate) -> Value {
    serde_json::json!({"id": input.id, "status": "submitted", "version": 1})
}

pub(crate) fn checkout_replay(
    input: &ValidatedCheckoutCreate,
    hash: &str,
    receipt: StoredReceipt,
) -> Result<Value, BusinessError> {
    if receipt.request_hash != hash {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command was already used for a different E-commerce write.",
        ));
    }
    receipt
        .result
        .filter(|value| *value == checkout_owner_result(input))
        .map(|_| checkout_result(input))
        .ok_or_else(|| {
            BusinessError::new(
                FailureKind::Conflict,
                "COMMAND_INCOMPLETE",
                "The stored checkout receipt could not be verified.",
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_key_is_required() {
        assert!(command_key(None).is_err());
        let key = CommandKey::new("ecommerce-wave2-key-1").unwrap();
        assert!(command_key(Some(&key)).is_ok());
    }

    #[test]
    fn checkout_replay_binds_original_intent_and_authorized_scope() {
        use erpx_platform_shared_server::public::{
            AssignmentId, CompanyId, HoldingId, RecordId, UserId,
        };
        let mut actor = EcommerceActor {
            user_id: UserId::new("user-1").unwrap(),
            holding_id: HoldingId::new("holding-1").unwrap(),
            company_id: CompanyId::new("company-1").unwrap(),
            branch_id: None,
            department_id: None,
            assignment_id: AssignmentId::new("assignment-1").unwrap(),
            role: None,
            authority_revision: None,
            assignment_version: None,
            permissions: vec!["commerce.read".into(), "commerce.sales".into()],
            modules: vec!["ecommerce".into()],
            expires_at: 200,
        };
        let input = ValidatedCheckoutCreate {
            id: "ecommerce-checkout-cart-1".into(),
            cart_id: "cart-1".into(),
            expected_version: 3,
            order_date: "2026-03-01".into(),
            due_date: "2026-03-05".into(),
        };
        let identity = checkout_identity(&actor, &input);
        actor.expires_at += 100;
        assert_eq!(identity, checkout_identity(&actor, &input));
        for changed in [
            ValidatedCheckoutCreate {
                expected_version: 4,
                ..input.clone()
            },
            ValidatedCheckoutCreate {
                order_date: "2026-03-02".into(),
                ..input.clone()
            },
            ValidatedCheckoutCreate {
                due_date: "2026-03-06".into(),
                ..input.clone()
            },
            ValidatedCheckoutCreate {
                cart_id: "cart-2".into(),
                ..input.clone()
            },
        ] {
            assert_ne!(identity, checkout_identity(&actor, &changed));
        }
        actor.branch_id = Some(RecordId::new("branch-1").unwrap());
        assert_ne!(identity, checkout_identity(&actor, &input));
        actor.branch_id = None;
        actor.user_id = UserId::new("user-2").unwrap();
        assert_ne!(identity, checkout_identity(&actor, &input));
        let receipt = StoredReceipt {
            request_hash: "original".into(),
            result: Some(checkout_owner_result(&input)),
        };
        assert_eq!(
            checkout_replay(&input, "original", receipt.clone()).unwrap(),
            checkout_result(&input)
        );
        assert!(checkout_replay(&input, "different", receipt.clone()).is_err());
        for result in [None, Some(serde_json::json!({"id":"other"}))] {
            assert!(
                checkout_replay(
                    &input,
                    "original",
                    StoredReceipt {
                        result,
                        ..receipt.clone()
                    }
                )
                .is_err()
            );
        }
    }
}
