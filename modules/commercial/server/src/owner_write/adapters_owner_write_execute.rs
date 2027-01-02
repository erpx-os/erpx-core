use crate::adapters::owner_write_postgres::PgOwnerWrite;
use crate::application::owner_write::execute_owner_write;
use crate::domain::owner_write::invalid;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, TimestampMillis};
use serde_json::Value;

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCIAL_OWNER_WRITE_UNAVAILABLE",
        "The native Commercial service is unavailable.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub fn owner_write_scope(body: &Value) -> Result<String, BusinessError> {
    body.get("companyId")
        .and_then(Value::as_str)
        .or_else(|| body.get("holdingId").and_then(Value::as_str))
        .filter(|value| !value.is_empty() && value.chars().count() <= 200)
        .map(str::to_owned)
        .ok_or_else(unavailable)
}

pub fn require_actor(actor_id: &str) -> Result<(), BusinessError> {
    if actor_id.is_empty() || actor_id.chars().count() > 200 {
        return Err(invalid());
    }
    Ok(())
}

pub struct PgCommercialOwnerWriteExecutor {
    pool: DatabasePool,
}

impl PgCommercialOwnerWriteExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub async fn execute(
        &self,
        actor_id: &str,
        body: &Value,
        key: Option<&CommandKey>,
        now: TimestampMillis,
    ) -> Result<Value, BusinessError> {
        require_actor(actor_id)?;
        let scope = owner_write_scope(body)?;
        let actor_id = actor_id.to_owned();
        let body = body.clone();
        let key = key.cloned();
        PgUnitOfWork::new(self.pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let actor_id = actor_id.clone();
                let body = body.clone();
                let key = key.clone();
                let scope = scope.clone();
                Box::pin(async move {
                    let mut repository = PgOwnerWrite::new(&mut *connection, &scope);
                    execute_owner_write(&actor_id, &body, key.as_ref(), &mut repository, now)
                        .await
                })
            })
            .await
            .map_err(persistence)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scope_prefers_company_then_holding_with_scalar_bound() {
        assert_eq!(
            owner_write_scope(&json!({"companyId":"c1","holdingId":"h1"})).unwrap(),
            "c1"
        );
        assert_eq!(
            owner_write_scope(&json!({"holdingId":"h1"})).unwrap(),
            "h1"
        );
        assert_eq!(
            owner_write_scope(&json!({"companyId":"😀".repeat(200)})).unwrap(),
            "😀".repeat(200)
        );
        for body in [
            json!({}),
            json!({"companyId":""}),
            json!({"companyId":7}),
            json!({"companyId":"ก".repeat(201)}),
            json!({"holdingId":"😀".repeat(201)}),
        ] {
            let error = owner_write_scope(&body).unwrap_err();
            assert_eq!(error.code, "COMMERCIAL_OWNER_WRITE_UNAVAILABLE", "{body}");
            assert_eq!(error.kind, FailureKind::Unavailable, "{body}");
        }
    }

    #[test]
    fn actor_bound_counts_unicode_scalars() {
        assert!(require_actor("user-1").is_ok());
        assert!(require_actor(&"😀".repeat(200)).is_ok());
        assert!(require_actor(&"ก".repeat(201)).is_err());
        assert!(require_actor("").is_err());
    }
}
