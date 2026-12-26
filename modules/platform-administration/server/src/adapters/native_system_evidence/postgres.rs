//! PostgreSQL execution for the native system-evidence bind.
//!
//! Lock and advance execute the registered control-plan statements verbatim
//! (`pc_system_evidence_lock_*` / `pc_system_evidence_update_*`) on the
//! caller's transaction connection; replay and the receipt store execute
//! the workflow `command_receipts` ledger like the release writes. Files
//! attachment preparation behind the bind runs through the wired
//! [`SystemEvidenceFilesPrepare`] port on this connection; the default

use crate::adapters::native_system_evidence::application::{
    EvidencePrepare, StoredReplay, SystemEvidenceFuture, SystemEvidencePorts,
    authorize_company_with_mfa, authorize_permission, bind_system_evidence, fingerprint,
};
use crate::adapters::native_system_evidence::domain::{
    RECEIPT_INSERT_SQL, RECEIPT_SELECT_SQL, SystemEvidenceActor, SystemEvidenceTarget,
};
use crate::adapters::native_system_evidence::files::{
    FilesPrepareRequest, PgSystemEvidenceFilesPrepare, SystemEvidenceFilesPrepare,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{PgConnection, Row};
use std::sync::Arc;

pub fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SYSTEM_EVIDENCE_PERSISTENCE_UNAVAILABLE",
        "System evidence storage is unavailable.",
    )
}

fn stored_replay(
    operation: String,
    actor_id: String,
    record_id: String,
    request_hash: String,
    result: Value,
) -> Result<StoredReplay, BusinessError> {
    if operation.trim().is_empty()
        || actor_id.trim().is_empty()
        || record_id.trim().is_empty()
        || request_hash.trim().is_empty()
        || result.is_null()
    {
        return Err(unavailable());
    }
    Ok(StoredReplay {
        operation,
        actor_id,
        record_id,
        request_hash,
        result,
    })
}

/// Transaction-bound ports on one Holding connection.
pub struct PgSystemEvidenceBind<'c> {
    connection: &'c mut PgConnection,
    prepare_port: Arc<dyn SystemEvidenceFilesPrepare>,
}

impl<'c> PgSystemEvidenceBind<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self::with_prepare(connection, Arc::new(PgSystemEvidenceFilesPrepare))
    }

    pub fn with_prepare(
        connection: &'c mut PgConnection,
        prepare_port: Arc<dyn SystemEvidenceFilesPrepare>,
    ) -> Self {
        Self {
            connection,
            prepare_port,
        }
    }
}

impl SystemEvidencePorts for PgSystemEvidenceBind<'_> {
    fn authorize_company_with_mfa<'a>(
        &'a mut self,
        actor: &'a SystemEvidenceActor,
        now: i64,
    ) -> SystemEvidenceFuture<'a, ()> {
        Box::pin(async move { authorize_company_with_mfa(actor, now) })
    }

    fn authorize_permission<'a>(
        &'a mut self,
        actor: &'a SystemEvidenceActor,
        target: SystemEvidenceTarget,
    ) -> SystemEvidenceFuture<'a, ()> {
        Box::pin(async move { authorize_permission(actor, target) })
    }

    fn replay<'a>(
        &'a mut self,
        _actor: &'a SystemEvidenceActor,
        key: &'a str,
        _operation: &str,
        _record_id: &str,
        _payload: &'a Value,
    ) -> SystemEvidenceFuture<'a, Option<StoredReplay>> {
        Box::pin(async move {
            let found = sqlx::query(RECEIPT_SELECT_SQL)
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(persistence)?;
            let Some(found) = found else { return Ok(None) };
            stored_replay(
                found
                    .try_get("operation")
                    .map_err(|error| persistence(PgTransactionError::from(error)))?,
                found
                    .try_get("actor_id")
                    .map_err(|error| persistence(PgTransactionError::from(error)))?,
                found
                    .try_get("record_id")
                    .map_err(|error| persistence(PgTransactionError::from(error)))?,
                found
                    .try_get("request_hash")
                    .map_err(|error| persistence(PgTransactionError::from(error)))?,
                found
                    .try_get("result_json")
                    .map_err(|error| persistence(PgTransactionError::from(error)))?,
            )
            .map(Some)
        })
    }

    fn lock_target<'a>(
        &'a mut self,
        actor: &'a SystemEvidenceActor,
        target: SystemEvidenceTarget,
        id: &'a str,
    ) -> SystemEvidenceFuture<'a, Option<(i64, String)>> {
        Box::pin(async move {
            let row = sqlx::query(target.lock_sql())
                .bind(id)
                .bind(&actor.company_id)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(persistence)?;
            match row {
                Some(row) => Ok(Some((
                    row.try_get::<i64, _>("version")
                        .map_err(|error| persistence(PgTransactionError::from(error)))?,
                    row.try_get::<String, _>("status")
                        .map_err(|error| persistence(PgTransactionError::from(error)))?,
                ))),
                None => Ok(None),
            }
        })
    }

    fn prepare<'a>(
        &'a mut self,
        request: EvidencePrepare<'a>,
    ) -> SystemEvidenceFuture<'a, Value> {
        let EvidencePrepare {
            actor,
            target,
            id,
            input,
            version,
            key,
            now,
            ..
        } = request;
        let request = FilesPrepareRequest::new(actor, target, id, input, version, key, now);
        let port = self.prepare_port.clone();
        Box::pin(async move { port.prepare(&mut *self.connection, &request).await })
    }

    fn commit_prepared<'a>(&'a mut self, binding_id: &'a str) -> SystemEvidenceFuture<'a, ()> {
        let binding_id = binding_id.to_owned();
        let port = self.prepare_port.clone();
        Box::pin(async move {
            port.commit_prepared(&mut *self.connection, &binding_id)
                .await
        })
    }

    fn advance_target<'a>(
        &'a mut self,
        actor: &'a SystemEvidenceActor,
        target: SystemEvidenceTarget,
        id: &'a str,
        now: Option<i64>,
    ) -> SystemEvidenceFuture<'a, ()> {
        Box::pin(async move {
            let query = sqlx::query(target.advance_sql())
                .bind(id)
                .bind(&actor.company_id);
            let query = match now {
                Some(now) => query.bind(now),
                None => query,
            };
            query
                .execute(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(persistence)?;
            Ok(())
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn store_receipt<'a>(
        &'a mut self,
        actor: &'a SystemEvidenceActor,
        key: &'a str,
        operation: &str,
        record_id: &str,
        payload: &'a Value,
        result: &'a Value,
        now: i64,
    ) -> SystemEvidenceFuture<'a, ()> {
        let operation = operation.to_owned();
        let record_id = record_id.to_owned();
        Box::pin(async move {
            sqlx::query(RECEIPT_INSERT_SQL)
                .bind(key)
                .bind(&operation)
                .bind(&actor.user_id)
                .bind(fingerprint(actor, &operation, &record_id, payload))
                .bind(&record_id)
                .bind(result)
                .bind(now)
                .bind(serde_json::json!({}))
                .execute(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(persistence)?;
            Ok(())
        })
    }
}

/// Run one bind on the owner's pool inside a single unit of work.
pub async fn bind_system_evidence_on_pool(
    pool: DatabasePool,
    actor: SystemEvidenceActor,
    target: SystemEvidenceTarget,
    id: &str,
    raw: &Value,
    key: &str,
    now: i64,
) -> Result<Value, BusinessError> {
    bind_system_evidence_on_pool_with_prepare(SystemEvidenceBindOnPool {
        pool,
        actor,
        target,
        id,
        raw,
        key,
        now,
        prepare_port: Arc::new(PgSystemEvidenceFilesPrepare),
    })
    .await
}

pub struct SystemEvidenceBindOnPool<'a> {
    pub pool: DatabasePool,
    pub actor: SystemEvidenceActor,
    pub target: SystemEvidenceTarget,
    pub id: &'a str,
    pub raw: &'a Value,
    pub key: &'a str,
    pub now: i64,
    pub prepare_port: Arc<dyn SystemEvidenceFilesPrepare>,
}

/// Run one bind with the composition files-prepare port wired on the
/// transaction connection.
pub async fn bind_system_evidence_on_pool_with_prepare(
    args: SystemEvidenceBindOnPool<'_>,
) -> Result<Value, BusinessError> {
    let SystemEvidenceBindOnPool {
        pool,
        actor,
        target,
        id,
        raw,
        key,
        now,
        prepare_port,
    } = args;
    let unit = PgUnitOfWork::new(pool);
    let id = id.to_owned();
    let raw = raw.clone();
    let key = key.to_owned();
    unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
        let actor = actor.clone();
        let id = id.clone();
        let raw = raw.clone();
        let key = key.clone();
        let prepare_port = prepare_port.clone();
        Box::pin(async move {
            let mut ports = PgSystemEvidenceBind::with_prepare(connection, prepare_port);
            bind_system_evidence(&mut ports, &actor, target, &id, &raw, &key, now)
                .await
                .map_err(PgTransactionError::Business)
        })
    })
    .await
    .map_err(persistence)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn replay_preserves_persisted_identity_hash_and_result() {
        let replay = stored_replay(
            "iam_migration.evidence.bind".into(),
            "user-2".into(),
            "review-2".into(),
            "hash-1".into(),
            json!({"id": "review-2", "version": 4}),
        )
        .unwrap();
        assert_eq!(replay.operation, "iam_migration.evidence.bind");
        assert_eq!(replay.actor_id, "user-2");
        assert_eq!(replay.record_id, "review-2");
        assert_eq!(replay.request_hash, "hash-1");
        assert_eq!(replay.result, json!({"id": "review-2", "version": 4}));
    }

    #[test]
    fn replay_fails_closed_on_malformed_stored_receipt() {
        let stored = |operation: &str, actor_id: &str, record_id: &str, hash: &str, result: Value| {
            stored_replay(
                operation.into(),
                actor_id.into(),
                record_id.into(),
                hash.into(),
                result,
            )
        };
        for error in [
            stored("", "user-1", "review-1", "hash-1", json!({})).unwrap_err(),
            stored("iam_review.evidence.bind", "", "review-1", "hash-1", json!({}))
                .unwrap_err(),
            stored("iam_review.evidence.bind", "user-1", "", "hash-1", json!({}))
                .unwrap_err(),
            stored("iam_review.evidence.bind", "user-1", "review-1", "", json!({}))
                .unwrap_err(),
            stored(
                "iam_review.evidence.bind",
                "user-1",
                "review-1",
                "hash-1",
                Value::Null,
            )
            .unwrap_err(),
        ] {
            assert_eq!(error.code, "SYSTEM_EVIDENCE_PERSISTENCE_UNAVAILABLE");
            assert_eq!(error.kind, FailureKind::Unavailable);
        }
    }
}
