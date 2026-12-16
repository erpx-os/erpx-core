//! PostgreSQL execution for the native system-evidence bind.
//!
//! Lock and advance execute the registered control-plan statements verbatim
//! (`pc_system_evidence_lock_*` / `pc_system_evidence_update_*`) on the
//! caller's transaction connection; replay and the receipt store execute
//! the workflow `command_receipts` ledger like the release writes. Files
//! attachment preparation behind the bind runs through the wired
//! [`SystemEvidenceFilesPrepare`] port on this connection; the default
//! port fails closed, never falling back to TypeScript or advancing the
//! owner version without a prepared binding.

use crate::adapters::native_system_evidence::application::{
    EvidencePrepare, SystemEvidenceFuture, SystemEvidencePorts, authorize_company_with_mfa,
    authorize_permission, bind_system_evidence, fingerprint,
};
use crate::adapters::native_system_evidence::domain::{
    RECEIPT_INSERT_SQL, RECEIPT_SELECT_SQL, SystemEvidenceActor, SystemEvidenceTarget,
    idempotency_conflict,
};
use crate::adapters::native_system_evidence::files::{
    FilesPrepareRequest, SystemEvidenceFilesPrepare, UnavailableFilesPrepare,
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
        PgTransactionError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "SYSTEM_EVIDENCE_PERSISTENCE_UNAVAILABLE",
            "System evidence storage is unavailable.",
        ),
    }
}

/// Transaction-bound ports on one Holding connection.
pub struct PgSystemEvidenceBind<'c> {
    connection: &'c mut PgConnection,
    prepare_port: Arc<dyn SystemEvidenceFilesPrepare>,
}

impl<'c> PgSystemEvidenceBind<'c> {
    /// Fail-closed files port: the bind refuses at prepare.
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self::with_prepare(connection, Arc::new(UnavailableFilesPrepare))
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
        actor: &'a SystemEvidenceActor,
        key: &'a str,
        operation: &str,
        record_id: &str,
        payload: &'a Value,
    ) -> SystemEvidenceFuture<'a, Option<Value>> {
        let operation = operation.to_owned();
        let record_id = record_id.to_owned();
        Box::pin(async move {
            let found = sqlx::query(RECEIPT_SELECT_SQL)
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(PgTransactionError::from)
                .map_err(persistence)?;
            let Some(found) = found else { return Ok(None) };
            let stored: String = found
                .try_get("request_hash")
                .map_err(|error| persistence(PgTransactionError::from(error)))?;
            if stored != fingerprint(actor, &operation, &record_id, payload) {
                return Err(idempotency_conflict());
            }
            let result: Value = found
                .try_get("result_json")
                .map_err(|error| persistence(PgTransactionError::from(error)))?;
            Ok(Some(result))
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
            ..
        } = request;
        let request = FilesPrepareRequest::new(actor, target, id, input, version, key);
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
/// The default files port fails closed at prepare.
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
        prepare_port: Arc::new(UnavailableFilesPrepare),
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
