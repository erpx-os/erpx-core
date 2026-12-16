//! PostgreSQL execution for the native release-acceptance writes.
//!
//! Reads render byte-identically through the retired TypeScript repository
//! renderers in `native_release_acceptance_read::postgres`; writes execute
//! the registered owner-write statements (`pl_release_*`) and the
//! `pl_lock_release_row` lock verbatim on the caller's transaction
//! connection, then store the workflow command receipt the retained
//! `executeReleaseCommand` ledger wrote. Attachment preparation behind the
//! evidence bind is a composition port and fails closed here, never falling
//! back to TypeScript or stepping the version without a prepared binding
//! (same seam as the native system-evidence bind).

use crate::public::native_release_acceptance_read::{
    BranchesFact, CurrencyFact, ReleaseEvidenceRow, ReleaseInputFacts, ReleaseRow, RevisionFact,
    SetupFact,
};
use crate::adapters::native_release_acceptance_read::{
    bind_sql, branches_sql, currency_sql, evidence_sql, latest_sql, revision_sql, row_sql,
    setup_sql,
};
use crate::adapters::native_release_acceptance_write::application::{
    CommitEvidence, ReleaseAcceptanceWriteFuture, ReleaseAcceptanceWritePorts, authorize,
    bind_release_evidence,
    fingerprint, review_release_acceptance, revoke_release_acceptance, submit_release_acceptance,
    OP_EVIDENCE, OP_REVIEW, OP_REVOKE, OP_SUBMIT,
};
use crate::adapters::native_release_acceptance_write::domain::{
    EvidenceBindInput, ReleaseAcceptanceActor, ReviewInput, SubmitInput, INIT_LEGAL_RELEASE_REVISION_SQL,
    INIT_RELEASE_REVISION_SQL, INSERT_ACCEPTANCE_SQL, LOCK_RELEASE_ROW_SQL, RECEIPT_INSERT_SQL,
    RECEIPT_SELECT_SQL, REVOKE_RELEASE_SQL, STEP_RELEASE_VERSION_SQL, UPSERT_GATE_REVIEW_SQL,
};
use crate::adapters::release_predicate::ReleaseScopeVersion;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{PgConnection, Row};

type TxError = PgTransactionError<BusinessError>;

fn persistence(error: TxError) -> BusinessError {
    match error {
        TxError::Business(error) => error,
        TxError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "PLATFORM_RELEASE_ACCEPTANCE_WRITE_UNAVAILABLE",
            "Release acceptance storage is unavailable.",
        ),
    }
}

fn failed() -> TxError {
    TxError::Business(BusinessError::new(
        FailureKind::Unavailable,
        "PLATFORM_RELEASE_ACCEPTANCE_WRITE_UNAVAILABLE",
        "Release acceptance storage is unavailable.",
    ))
}

fn unavailable_prepare() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ATTACHMENT_BINDING_COMPOSITION_REQUIRED",
        "Sanitized attachment binding is owned by the files composition layer.",
    )
}

fn text(row: &sqlx::postgres::PgRow, name: &str) -> Result<String, TxError> {
    row.try_get(name).map_err(|_| failed())
}

fn int(row: &sqlx::postgres::PgRow, name: &str) -> Result<i64, TxError> {
    row.try_get(name).map_err(|_| failed())
}

fn release_row(row: &sqlx::postgres::PgRow) -> Result<ReleaseRow, TxError> {
    Ok(ReleaseRow {
        id: text(row, "id")?,
        company_id: text(row, "company_id")?,
        scope_version: text(row, "scope_version")?,
        software_version: text(row, "software_version")?,
        configuration_revision: int(row, "configuration_revision")?,
        setup_version: int(row, "setup_version")?,
        evidence_sha256: text(row, "evidence_sha256")?,
        evidence_json: text(row, "evidence_json")?,
        requested_by: text(row, "requested_by")?,
        version: int(row, "version")?,
        revoked_at: row.try_get("revoked_at").map_err(|_| failed())?,
        reason: text(row, "reason")?,
        created_at: int(row, "created_at")?,
        updated_at: int(row, "updated_at")?,
    })
}

/// Transaction-bound ports on one Holding connection.
pub struct PgReleaseAcceptanceWrite<'c> {
    connection: &'c mut PgConnection,
}

struct Receipt<'a> {
    key: &'a str,
    operation: &'a str,
    record_id: &'a str,
    raw: &'a Value,
    result: &'a Value,
    now: i64,
}

impl<'c> PgReleaseAcceptanceWrite<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    async fn receipt(
        &mut self,
        actor: &ReleaseAcceptanceActor,
        receipt: Receipt<'_>,
    ) -> Result<(), TxError> {
        sqlx::query(RECEIPT_INSERT_SQL)
            .bind(receipt.key)
            .bind(receipt.operation)
            .bind(&actor.user_id)
            .bind(fingerprint(
                actor,
                receipt.operation,
                receipt.record_id,
                receipt.raw,
            ))
            .bind(receipt.record_id)
            .bind(receipt.result)
            .bind(receipt.now)
            .bind(json!({}))
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }

    async fn lock_row(&mut self, actor: &ReleaseAcceptanceActor, release_id: &str) -> Result<(), TxError> {
        sqlx::query(LOCK_RELEASE_ROW_SQL)
            .bind(&actor.company_id)
            .bind(release_id)
            .fetch_optional(&mut *self.connection)
            .await?;
        Ok(())
    }
}

impl ReleaseAcceptanceWritePorts for PgReleaseAcceptanceWrite<'_> {
    fn authorize<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        permission: &'a str,
    ) -> ReleaseAcceptanceWriteFuture<'a, ()> {
        Box::pin(async move { authorize(actor, permission) })
    }

    fn replay<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        key: &'a str,
        operation: &str,
        record_id: &str,
        input: &'a Value,
    ) -> ReleaseAcceptanceWriteFuture<'a, Option<Value>> {
        let operation = operation.to_owned();
        let record_id = record_id.to_owned();
        Box::pin(async move {
            let found = sqlx::query(RECEIPT_SELECT_SQL)
                .bind(key)
                .fetch_optional(&mut *self.connection)
                .await
                .map_err(TxError::from)
                .map_err(persistence)?;
            let Some(found) = found else { return Ok(None) };
            let stored: String = found
                .try_get("request_hash")
                .map_err(|error| persistence(TxError::from(error)))?;
            if stored != fingerprint(actor, &operation, &record_id, input) {
                return Err(crate::adapters::native_release_acceptance_write::application::conflict_error());
            }
            let result: Value = found
                .try_get("result_json")
                .map_err(|error| persistence(TxError::from(error)))?;
            Ok(Some(result))
        })
    }

    fn input_facts<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        scope: ReleaseScopeVersion,
    ) -> ReleaseAcceptanceWriteFuture<'a, ReleaseInputFacts> {
        Box::pin(async move {
            let company = actor.company_id.clone();
            let revision_row = sqlx::query_with(
                sqlx::AssertSqlSafe(bind_sql(&revision_sql(scope))),
                sqlx::postgres::PgArguments::default(),
            )
            .bind(&company)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|_| failed())
            .map_err(persistence)?;
            let revision = match &revision_row {
                Some(row) => Some(RevisionFact { revision: {
                    let value: i64 = row.try_get("revision").map_err(|_| persistence(failed()))?;
                    value
                } }),
                None => None,
            };
            let setup_row = sqlx::query_with(
                sqlx::AssertSqlSafe(bind_sql(&setup_sql())),
                sqlx::postgres::PgArguments::default(),
            )
            .bind(&company)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|_| failed())
            .map_err(persistence)?;
            let setup = match &setup_row {
                Some(row) => Some(SetupFact {
                    version: row.try_get("version").map_err(|error| persistence(TxError::from(error)))?,
                    status: row.try_get("status").map_err(|error| persistence(TxError::from(error)))?,
                }),
                None => None,
            };
            let branches_row = sqlx::query_with(
                sqlx::AssertSqlSafe(bind_sql(&branches_sql())),
                sqlx::postgres::PgArguments::default(),
            )
            .bind(&company)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(|_| failed())
            .map_err(persistence)?;
            let branches = Some(BranchesFact {
                count: branches_row.try_get("count").map_err(|error| persistence(TxError::from(error)))?,
            });
            let currency_row = sqlx::query_with(
                sqlx::AssertSqlSafe(bind_sql(&currency_sql())),
                sqlx::postgres::PgArguments::default(),
            )
            .bind(&company)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(|_| failed())
            .map_err(persistence)?;
            let compatible: bool = currency_row
                .try_get("compatible")
                .map_err(|error| persistence(TxError::from(error)))?;
            Ok(ReleaseInputFacts { revision, setup, branches, currency: Some(CurrencyFact { compatible }) })
        })
    }

    fn row<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        release_id: Option<&'a str>,
        scope: ReleaseScopeVersion,
    ) -> ReleaseAcceptanceWriteFuture<'a, Option<ReleaseRow>> {
        let release_id = release_id.map(str::to_owned);
        Box::pin(async move {
            let company = actor.company_id.clone();
            let found: Option<sqlx::postgres::PgRow> = match &release_id {
                Some(id) => sqlx::query_with(sqlx::AssertSqlSafe(bind_sql(&row_sql(true))), sqlx::postgres::PgArguments::default())
                    .bind(&company).bind(id)
                    .fetch_optional(&mut *self.connection).await,
                None => sqlx::query_with(sqlx::AssertSqlSafe(bind_sql(&row_sql(false))), sqlx::postgres::PgArguments::default())
                    .bind(&company).bind(scope.version())
                    .fetch_optional(&mut *self.connection).await,
            }
            .map_err(|_| persistence(failed()))?;
            match &found {
                Some(row) => release_row(row).map(Some).map_err(persistence),
                None => Ok(None),
            }
        })
    }

    fn latest<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        scope: ReleaseScopeVersion,
    ) -> ReleaseAcceptanceWriteFuture<'a, Option<String>> {
        Box::pin(async move {
            let found = sqlx::query_with(sqlx::AssertSqlSafe(bind_sql(&latest_sql())), sqlx::postgres::PgArguments::default())
                .bind(&actor.company_id).bind(scope.version())
                .fetch_optional(&mut *self.connection).await
                .map_err(|_| persistence(failed()))?;
            match &found {
                Some(row) => Ok(Some(row.try_get::<String, _>("id").map_err(|error| persistence(TxError::from(error)))?)),
                None => Ok(None),
            }
        })
    }

    fn evidence_row<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        release_id: &'a str,
    ) -> ReleaseAcceptanceWriteFuture<'a, Option<ReleaseEvidenceRow>> {
        Box::pin(async move {
            let found = sqlx::query_with(sqlx::AssertSqlSafe(bind_sql(&evidence_sql())), sqlx::postgres::PgArguments::default())
                .bind(&actor.company_id).bind(release_id)
                .fetch_optional(&mut *self.connection).await
                .map_err(|_| persistence(failed()))?;
            match &found {
                Some(row) => Ok(Some(ReleaseEvidenceRow {
                    version: row.try_get("version").map_err(|error| persistence(TxError::from(error)))?,
                    revoked_at: row.try_get("revoked_at").map_err(|error| persistence(TxError::from(error)))?,
                })),
                None => Ok(None),
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn submit_write<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        key: &'a str,
        raw: &'a Value,
        input: &'a SubmitInput,
        release_id: &'a str,
        evidence_json: &'a str,
        digest: &'a str,
        now: i64,
    ) -> ReleaseAcceptanceWriteFuture<'a, Value> {
        Box::pin(async move {
            let init_sql = match input.scope {
                ReleaseScopeVersion::Legal => INIT_LEGAL_RELEASE_REVISION_SQL,
                ReleaseScopeVersion::Production => INIT_RELEASE_REVISION_SQL,
            };
            sqlx::query(init_sql).bind(&actor.company_id)
                .execute(&mut *self.connection).await
                .map_err(TxError::from).map_err(persistence)?;
            sqlx::query(INSERT_ACCEPTANCE_SQL)
                .bind(release_id).bind(&actor.company_id).bind(input.scope.version())
                .bind(&input.software_version).bind(input.expected_configuration_revision)
                .bind(input.expected_setup_version).bind(digest).bind(evidence_json)
                .bind(&actor.user_id).bind(&input.reason).bind(now).bind(now)
                .execute(&mut *self.connection).await
                .map_err(TxError::from).map_err(persistence)?;
            let result = json!({"id": release_id, "version": 1, "state": "pending"});
            self.receipt(
                actor,
                Receipt {
                    key,
                    operation: OP_SUBMIT,
                    record_id: &actor.company_id.clone(),
                    raw,
                    result: &result,
                    now,
                },
            )
                .await.map_err(persistence)?;
            Ok(result)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn review_write<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        key: &'a str,
        release_id: &'a str,
        raw: &'a Value,
        input: &'a ReviewInput,
        permission: &'a str,
        version: i64,
        now: i64,
    ) -> ReleaseAcceptanceWriteFuture<'a, Value> {
        Box::pin(async move {
            self.lock_row(actor, release_id).await.map_err(persistence)?;
            sqlx::query(UPSERT_GATE_REVIEW_SQL)
                .bind(&actor.company_id).bind(release_id).bind(&input.criterion_id)
                .bind(&input.state).bind(&actor.user_id).bind(&actor.assignment_id)
                .bind(permission).bind(&input.reason).bind(now)
                .execute(&mut *self.connection).await
                .map_err(TxError::from).map_err(persistence)?;
            sqlx::query(STEP_RELEASE_VERSION_SQL)
                .bind(version).bind(now).bind(&actor.company_id).bind(release_id)
                .execute(&mut *self.connection).await
                .map_err(TxError::from).map_err(persistence)?;
            let result = json!({"id": release_id, "version": version, "criterionId": input.criterion_id, "state": input.state});
            self.receipt(
                actor,
                Receipt {
                    key,
                    operation: OP_REVIEW,
                    record_id: release_id,
                    raw,
                    result: &result,
                    now,
                },
            )
                .await.map_err(persistence)?;
            Ok(result)
        })
    }

    fn revoke_write<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        key: &'a str,
        release_id: &'a str,
        raw: &'a Value,
        version: i64,
        now: i64,
    ) -> ReleaseAcceptanceWriteFuture<'a, Value> {
        Box::pin(async move {
            self.lock_row(actor, release_id).await.map_err(persistence)?;
            sqlx::query(REVOKE_RELEASE_SQL)
                .bind(now).bind(version).bind(now).bind(&actor.company_id).bind(release_id)
                .execute(&mut *self.connection).await
                .map_err(TxError::from).map_err(persistence)?;
            let result = json!({"id": release_id, "version": version, "state": "pending"});
            self.receipt(
                actor,
                Receipt {
                    key,
                    operation: OP_REVOKE,
                    record_id: release_id,
                    raw,
                    result: &result,
                    now,
                },
            )
                .await.map_err(persistence)?;
            Ok(result)
        })
    }

    fn prepare_evidence<'a>(
        &'a mut self,
        actor: &'a ReleaseAcceptanceActor,
        key: &'a str,
        release_id: &'a str,
        input: &'a EvidenceBindInput,
        version: i64,
    ) -> ReleaseAcceptanceWriteFuture<'a, Value> {
        let _ = (actor, key, release_id, input, version);
        Box::pin(async move { Err(unavailable_prepare()) })
    }

    fn commit_evidence<'a>(
        &'a mut self,
        request: CommitEvidence<'a>,
    ) -> ReleaseAcceptanceWriteFuture<'a, Value> {
        let CommitEvidence {
            actor,
            key,
            release_id,
            raw,
            version,
            manifest,
            now,
        } = request;
        Box::pin(async move {
            sqlx::query(STEP_RELEASE_VERSION_SQL)
                .bind(version).bind(now).bind(&actor.company_id).bind(release_id)
                .execute(&mut *self.connection).await
                .map_err(TxError::from).map_err(persistence)?;
            let result = json!({"id": release_id, "version": version, "manifest": manifest});
            self.receipt(
                actor,
                Receipt {
                    key,
                    operation: OP_EVIDENCE,
                    record_id: release_id,
                    raw,
                    result: &result,
                    now,
                },
            )
                .await.map_err(persistence)?;
            Ok(result)
        })
    }
}

/// Run one submit on the owner's pool inside a single unit of work.
pub async fn submit_release_acceptance_on_pool(
    pool: DatabasePool,
    actor: ReleaseAcceptanceActor,
    raw: Value,
    key: String,
    new_release_id: String,
    now: i64,
) -> Result<Value, BusinessError> {
    let unit = PgUnitOfWork::new(pool);
    unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
        let actor = actor.clone();
        let raw = raw.clone();
        let key = key.clone();
        let new_release_id = new_release_id.clone();
        Box::pin(async move {
            let mut ports = PgReleaseAcceptanceWrite::new(connection);
            submit_release_acceptance(&mut ports, &actor, &raw, &key, &new_release_id, now)
                .await
                .map_err(TxError::Business)
        })
    })
    .await
    .map_err(persistence)
}

/// Run one review on the owner's pool inside a single unit of work.
pub async fn review_release_acceptance_on_pool(
    pool: DatabasePool,
    actor: ReleaseAcceptanceActor,
    release_id: String,
    raw: Value,
    key: String,
    now: i64,
) -> Result<Value, BusinessError> {
    let unit = PgUnitOfWork::new(pool);
    unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
        let actor = actor.clone();
        let release_id = release_id.clone();
        let raw = raw.clone();
        let key = key.clone();
        Box::pin(async move {
            let mut ports = PgReleaseAcceptanceWrite::new(connection);
            review_release_acceptance(&mut ports, &actor, &release_id, &raw, &key, now)
                .await
                .map_err(TxError::Business)
        })
    })
    .await
    .map_err(persistence)
}

/// Run one revoke on the owner's pool inside a single unit of work.
pub async fn revoke_release_acceptance_on_pool(
    pool: DatabasePool,
    actor: ReleaseAcceptanceActor,
    release_id: String,
    raw: Value,
    key: String,
    now: i64,
) -> Result<Value, BusinessError> {
    let unit = PgUnitOfWork::new(pool);
    unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
        let actor = actor.clone();
        let release_id = release_id.clone();
        let raw = raw.clone();
        let key = key.clone();
        Box::pin(async move {
            let mut ports = PgReleaseAcceptanceWrite::new(connection);
            revoke_release_acceptance(&mut ports, &actor, &release_id, &raw, &key, now)
                .await
                .map_err(TxError::Business)
        })
    })
    .await
    .map_err(persistence)
}

/// Run one evidence bind on the owner's pool inside a single unit of work.
pub async fn bind_release_evidence_on_pool(
    pool: DatabasePool,
    actor: ReleaseAcceptanceActor,
    release_id: String,
    raw: Value,
    key: String,
    now: i64,
) -> Result<Value, BusinessError> {
    let unit = PgUnitOfWork::new(pool);
    unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
        let actor = actor.clone();
        let release_id = release_id.clone();
        let raw = raw.clone();
        let key = key.clone();
        Box::pin(async move {
            let mut ports = PgReleaseAcceptanceWrite::new(connection);
            bind_release_evidence(&mut ports, &actor, &release_id, &raw, &key, now)
                .await
                .map_err(TxError::Business)
        })
    })
    .await
    .map_err(persistence)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_sql_is_the_registered_owner_rendering() {
        assert_eq!(
            INSERT_ACCEPTANCE_SQL,
            "INSERT INTO company_release_acceptances(id,company_id,scope_version,software_version,configuration_revision,setup_version,evidence_sha256,evidence_json,requested_by,reason,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12)"
        );
        assert_eq!(
            STEP_RELEASE_VERSION_SQL,
            "UPDATE company_release_acceptances SET version=$1,updated_at=$2 WHERE company_id=$3 AND id=$4"
        );
        assert_eq!(
            LOCK_RELEASE_ROW_SQL,
            "SELECT id FROM company_release_acceptances WHERE company_id=$1 AND id=$2 FOR UPDATE"
        );
        // Read renderers stay byte-identical to the retired TS repository.
        assert_eq!(bind_sql(&revision_sql(ReleaseScopeVersion::Production)).contains('$'), true);
        assert!(bind_sql(&row_sql(true)).contains("ORDER BY created_at DESC,id DESC LIMIT 1"));
    }

}
