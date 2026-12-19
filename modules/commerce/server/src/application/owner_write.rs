//! Native Commerce owner-write executor use case.
//! The caller owns one serializable Holding transaction; the owner adapter
//! holds all SQL. Receipt/audit/outbox are written in the same unit.
use crate::domain::owner_write::{
    OWNER_WRITE_OPERATION, OwnerWrite, company_positions, parse_owner_write,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, TimestampMillis};
use serde_json::Value;
use sqlx::PgConnection;
use std::future::Future;
use std::pin::Pin;

pub type OwnerWriteFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OwnerWriteActor {
    pub user_id: String,
    pub company_id: String,
    pub commerce: bool,
}

fn valid_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
}

impl OwnerWriteActor {
    pub fn new(user_id: &str, company_id: &str, commerce: bool) -> Self {
        Self {
            user_id: user_id.to_owned(),
            company_id: company_id.to_owned(),
            commerce,
        }
    }
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_id(&self.user_id) || !valid_id(&self.company_id) {
            return Err(BusinessError::new(
                FailureKind::Unauthenticated,
                "COMMERCE_OWNER_WRITE_SESSION_REQUIRED",
                "Use a current Commerce work session.",
            ));
        }
        if !self.commerce {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct StoredReceipt {
    pub request_hash: String,
    pub result: Option<Value>,
}
#[derive(Clone, Debug)]
pub struct LedgerEntry<'a> {
    pub key: &'a str,
    pub command_id: String,
    pub operation: &'a str,
    pub record_type: &'static str,
    pub record_id: &'a str,
    pub actor_id: &'a str,
    pub request_hash: &'a str,
    pub result: &'a Value,
    pub authority: Option<&'a Value>,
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

fn identity(actor: &OwnerWriteActor, input: &Value) -> String {
    serde_json::json!({
        "operation": OWNER_WRITE_OPERATION,
        "actorId": actor.user_id,
        "companyId": actor.company_id,
        "input": input,
    })
    .to_string()
}
fn command_key(key: Option<&CommandKey>) -> Result<&CommandKey, BusinessError> {
    key.ok_or_else(|| {
        BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
    })
}

pub async fn execute_owner_write<R: OwnerWriteRepository>(
    actor: &OwnerWriteActor,
    raw: &Value,
    key: Option<&CommandKey>,
    repository: &mut R,
    now: TimestampMillis,
) -> Result<Value, R::Error> {
    actor.validate().map_err(R::Error::from)?;
    let key = command_key(key).map_err(R::Error::from)?;
    let mut write = parse_owner_write(raw).map_err(R::Error::from)?;
    for position in company_positions(write.kind) {
        if let Some(slot) = write.values.get_mut(*position) {
            *slot = Value::String(actor.company_id.clone());
        }
    }
    repository.lock_command(key.as_str()).await?;
    let canonical = serde_json::json!({
        "kind": write.kind,
        "recordId": write.record_id,
        "values": write.values,
    });
    let request_hash = repository
        .request_hash(&identity(actor, &canonical))
        .await?;
    if let Some(receipt) = repository.receipt(key.as_str()).await? {
        if receipt.request_hash != request_hash {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "IDEMPOTENCY_CONFLICT",
                "This command was already used for a different Commerce write.",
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
    let authority = serde_json::json!({"companyId": actor.company_id});
    repository
        .ledger(&LedgerEntry {
            key: key.as_str(),
            command_id: format!("owner-write:{}", key.as_str()),
            operation: OWNER_WRITE_OPERATION,
            record_type: write.record_type,
            record_id: &write.record_id,
            actor_id: &actor.user_id,
            request_hash: &request_hash,
            result: &result,
            authority: Some(&authority),
            now: now.get(),
        })
        .await?;
    repository.apply(&write).await?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn command_key_is_required() {
        assert!(command_key(None).is_err());
        let key = CommandKey::new("commerce-owner-key-1").unwrap();
        assert!(command_key(Some(&key)).is_ok());
    }

    #[test]
    fn actor_requires_validated_commerce_context() {
        assert!(OwnerWriteActor::new("user-1", "company-1", true).validate().is_ok());
        let denied = OwnerWriteActor::new("user-1", "company-1", false).validate().unwrap_err();
        assert_eq!(denied.kind, FailureKind::Forbidden);
        assert_eq!(denied.code, "PERMISSION_REQUIRED");
        for actor in [
            OwnerWriteActor::new("", "company-1", true),
            OwnerWriteActor::new("user-1", "", true),
            OwnerWriteActor::new("bad\nid", "company-1", true),
            OwnerWriteActor::new("user-1", &"c".repeat(201), true),
        ] {
            let error = actor.validate().unwrap_err();
            assert_eq!(error.kind, FailureKind::Unauthenticated);
            assert_eq!(error.code, "COMMERCE_OWNER_WRITE_SESSION_REQUIRED");
        }
    }
}
