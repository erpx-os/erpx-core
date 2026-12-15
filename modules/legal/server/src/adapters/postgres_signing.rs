//! PostgreSQL adapter for the native Legal signing commands.
//!
//! One caller-supplied serializable Holding transaction. Only the signer
//! view writes: the adapter re-checks the retained item guards and the
//! signing-envelope guard, records the signer view, and writes receipt,
//! audit, outbox, item version advance and event in that same unit. The
//! send/sign/decline refusals are application decisions with no writes.
use crate::application::signing::{
    LegalSigningPorts, SigningEnvelopeRow, SigningError, SigningFuture, SigningItemRow,
    execute_signing_command,
};
use crate::domain::{auxiliary::LegalAuxiliaryActor, legal_records::sha256_hex};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, FailureKind, IdentifierSource, RecordId,
};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

pub struct PgLegalSigning<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgLegalSigning<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    pub fn connection(&mut self) -> &mut PgConnection {
        self.connection
    }

    async fn ready(&mut self) -> Result<(), SigningError> {
        require_transaction(self.connection).await
    }
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn guard_failed() -> SigningError {
    conflict(
        "LEGAL_VERSION_CONFLICT",
        "The Legal record changed. Refresh before saving.",
    )
    .into()
}

fn short_hash(value: &str) -> String {
    sha256_hex(value.as_bytes())[..32].to_owned()
}

async fn require_transaction(connection: &mut PgConnection) -> Result<(), SigningError> {
    if !connection.is_in_transaction() {
        return Err(PersistenceError::new("LEGAL_OWNER_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *connection)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("LEGAL_SERIALIZABLE_TRANSACTION_REQUIRED").into());
    }
    Ok(())
}

async fn company_lock_sql(
    connection: &mut PgConnection,
    company: &str,
) -> Result<(), SigningError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("legal:{company}"))
        .execute(connection)
        .await?;
    Ok(())
}

impl LegalSigningPorts for PgLegalSigning<'_> {
    fn replay<'a>(
        &'a mut self,
        key: &'a CommandKey,
        request_hash: &'a str,
        _operation: &'a str,
        _aggregate: &'a str,
        _raw: &'a Value,
    ) -> SigningFuture<'a, Option<Value>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT request_hash,result_json FROM command_receipts WHERE command_id=$1 FOR UPDATE",
            )
            .bind(key.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else { return Ok(None) };
            let saved: String = row.try_get("request_hash")?;
            if saved != request_hash {
                return Err(conflict(
                    "IDEMPOTENCY_CONFLICT",
                    "This command key belongs to a different request.",
                )
                .into());
            }
            let raw: Option<String> = row.try_get("result_json")?;
            raw.and_then(|value| serde_json::from_str(&value).ok())
                .map(Some)
                .ok_or_else(|| {
                    conflict(
                        "IDEMPOTENCY_CONFLICT",
                        "The retained result is unavailable.",
                    )
                    .into()
                })
        })
    }

    fn item<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
    ) -> SigningFuture<'a, Option<SigningItemRow>> {
        Box::pin(async move {
            self.ready().await?;
            let sql = format!(
                "SELECT i.state,i.version::bigint version FROM legal_items i \
                 WHERE i.id=$5 AND {}",
                crate::domain::auxiliary::visibility_for(actor, "i")
            );
            let row = sqlx::query(AssertSqlSafe(sql.as_str()))
                .bind(actor.company_id.as_str())
                .bind(actor.branch_id.as_ref().map(|value| value.as_str()))
                .bind(actor.department_id.as_ref().map(|value| value.as_str()))
                .bind(actor.user_id.as_str())
                .bind(id)
                .fetch_optional(&mut *self.connection)
                .await?;
            let Some(row) = row else { return Ok(None) };
            Ok(Some(SigningItemRow {
                state: row.try_get("state")?,
                version: row.try_get("version")?,
            }))
        })
    }

    fn company_enabled<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
    ) -> SigningFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_settings WHERE company_id=$1 AND enabled=true)",
            )
            .bind(actor.company_id.as_str())
            .fetch_one(&mut *self.connection)
            .await
            .map_err(SigningError::from)
        })
    }

    fn envelope<'a>(
        &'a mut self,
        envelope_id: &'a str,
        item_id: &'a str,
        user_id: &'a str,
    ) -> SigningFuture<'a, Option<SigningEnvelopeRow>> {
        Box::pin(async move {
            self.ready().await?;
            // Retained `legal_rd_signing_envelope` read kind.
            let row = sqlx::query(
                "SELECT e.id,e.state,e.document_hash,e.expires_at::bigint expires_at, \
                 s.state signer_state \
                 FROM legal_envelopes e JOIN legal_signers s ON s.envelope_id=e.id \
                 WHERE e.id=$1 AND e.item_id=$2 AND s.user_id=$3",
            )
            .bind(envelope_id)
            .bind(item_id)
            .bind(user_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else { return Ok(None) };
            Ok(Some(SigningEnvelopeRow {
                id: row.try_get("id")?,
                state: row.try_get("state")?,
                signer_state: row.try_get("signer_state")?,
                document_hash: row.try_get("document_hash")?,
                expires_at: row.try_get("expires_at")?,
            }))
        })
    }

    fn guard_changes<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
        expected_version: i64,
    ) -> SigningFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // Retained guard order: files advisory, company advisory, then
            // (the PMS production-feature guard is composition-owned and not
            // replicated here), destruction, settings, visible-current.
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('legal-files',0))")
                .execute(&mut *self.connection)
                .await?;
            company_lock_sql(self.connection, actor.company_id.as_str()).await?;
            let destroyed = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_destructions WHERE item_id=$1 \
                 AND state IN ('executing','completed'))",
            )
            .bind(item_id)
            .fetch_one(&mut *self.connection)
            .await?;
            if destroyed {
                return Err(guard_failed());
            }
            let enabled = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_settings WHERE company_id=$1 AND enabled=true)",
            )
            .bind(actor.company_id.as_str())
            .fetch_one(&mut *self.connection)
            .await?;
            if !enabled {
                return Err(conflict(
                    "LEGAL_DISABLED",
                    "Legal is read-only until enabled for this Company.",
                )
                .into());
            }
            let sql = format!(
                "SELECT EXISTS(SELECT 1 FROM legal_items i WHERE i.id=$5 AND i.version=$6 \
                 AND {})",
                crate::domain::auxiliary::visibility_for(actor, "i")
            );
            let visible: bool = sqlx::query(AssertSqlSafe(sql.as_str()))
                .bind(actor.company_id.as_str())
                .bind(actor.branch_id.as_ref().map(|value| value.as_str()))
                .bind(actor.department_id.as_ref().map(|value| value.as_str()))
                .bind(actor.user_id.as_str())
                .bind(item_id)
                .bind(i32::try_from(expected_version).unwrap_or(i32::MAX))
                .fetch_one(&mut *self.connection)
                .await?
                .try_get(0)?;
            if !visible {
                return Err(guard_failed());
            }
            Ok(())
        })
    }

    fn envelope_guard<'a>(&'a mut self, envelope_id: &'a str, now: i64) -> SigningFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // Frozen `legal_guard_signing_envelope` condition.
            let current = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_envelopes \
                 WHERE id=$1 AND state='sent' AND expires_at>$2)",
            )
            .bind(envelope_id)
            .bind(now)
            .fetch_one(&mut *self.connection)
            .await?;
            if current { Ok(()) } else { Err(guard_failed()) }
        })
    }

    fn signer_view<'a>(
        &'a mut self,
        envelope_id: &'a str,
        user_id: &'a str,
        viewed_at: i64,
    ) -> SigningFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "UPDATE legal_signers SET viewed_at=$1 WHERE envelope_id=$2 AND user_id=$3",
            )
            .bind(viewed_at)
            .bind(envelope_id)
            .bind(user_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn commit<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        version: i64,
        expected_version: i64,
        event_id: &'a str,
        note: &'a str,
        result: Value,
        now: i64,
    ) -> SigningFuture<'a, Value> {
        Box::pin(async move {
            self.ready().await?;
            let authority = serde_json::to_string(&json!({
                "companyId": actor.company_id.as_str(),
                "branchId": actor.branch_id.as_ref().map(|value| value.as_str()),
                "departmentId": actor.department_id.as_ref().map(|value| value.as_str()),
                "role": actor.role,
                "userId": actor.user_id.as_str(),
                "assignmentId": actor.assignment_id.as_str(),
            }))
            .map_err(|_| {
                conflict(
                    "LEGAL_RECEIPT_UNAVAILABLE",
                    "The Legal command receipt is unavailable.",
                )
            })?;
            let inserted = sqlx::query(
                "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT (command_id) DO NOTHING",
            )
            .bind(key.as_str())
            .bind(operation)
            .bind(actor.user_id.as_str())
            .bind(request_hash)
            .bind(aggregate)
            .bind(result.to_string())
            .bind(now)
            .bind(&authority)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            if inserted != 1 {
                return Err(conflict(
                    "IDEMPOTENCY_CONFLICT",
                    "This command key belongs to a different request.",
                )
                .into());
            }
            sqlx::query(
                "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
                 VALUES($1,$2,$3,$4,$5,'legal',$6,$7,$5,$8,$9)",
            )
            .bind(format!("legal-audit-{}", short_hash(key.as_str())))
            .bind(key.as_str())
            .bind(actor.user_id.as_str())
            .bind(actor.assignment_id.as_str())
            .bind(operation)
            .bind(aggregate)
            .bind(version)
            .bind(now)
            .bind(&authority)
            .execute(&mut *self.connection)
            .await?;
            let payload = serde_json::to_string(&json!({
                "id": aggregate,
                "version": version,
                "companyId": actor.company_id.as_str(),
                "branchId": actor.branch_id.as_ref().map(|value| value.as_str()),
                "departmentId": actor.department_id.as_ref().map(|value| value.as_str()),
                "result": result,
            }))
            .map_err(|_| {
                conflict(
                    "LEGAL_RECEIPT_UNAVAILABLE",
                    "The Legal command outbox is unavailable.",
                )
            })?;
            sqlx::query(
                "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
                 VALUES($1,$2,$3,'legal',$4,$5,$6,$7)",
            )
            .bind(format!("legal-outbox-{}", short_hash(key.as_str())))
            .bind(key.as_str())
            .bind(operation)
            .bind(aggregate)
            .bind(version)
            .bind(payload)
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            // The retained view writes the item's current state back with
            // the version advance; the state value is unchanged, so the
            // compare-and-swap advance is the same net effect.
            let updated = sqlx::query(
                "UPDATE legal_items SET version=version+1,updated_at=$3 \
                 WHERE id=$1 AND version=$2",
            )
            .bind(aggregate)
            .bind(i32::try_from(expected_version).unwrap_or(i32::MAX))
            .bind(now)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            if updated != 1 {
                return Err(conflict(
                    "LEGAL_VERSION_CONFLICT",
                    "The Legal record changed. Refresh before saving.",
                )
                .into());
            }
            sqlx::query(
                "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(event_id)
            .bind(aggregate)
            .bind(operation)
            .bind(actor.user_id.as_str())
            .bind(note)
            .bind(i32::try_from(version).unwrap_or(i32::MAX))
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            Ok(result)
        })
    }
}

/// Composition entry point: one serializable Holding transaction, replay
/// first, then the owner rules, receipt/audit/outbox and persisted effects.
pub async fn execute_signing(
    pool: &DatabasePool,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    now: i64,
) -> Result<Value, SigningError> {
    let pool = pool.clone();
    let actor = actor.clone();
    let key = key.clone();
    let request_hash = request_hash.to_owned();
    let raw = raw.clone();
    PgUnitOfWork::new(pool)
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let key = key.clone();
            let request_hash = request_hash.clone();
            let raw = raw.clone();
            Box::pin(async move {
                let mut ports = PgLegalSigning::new(connection);
                let mut identifiers = CommandIdentifiers {
                    seed: format!("{}:{now}", key.as_str()),
                    counter: 0,
                };
                execute_signing_command(
                    &mut ports,
                    &actor,
                    &key,
                    &request_hash,
                    &raw,
                    &mut identifiers,
                    now,
                )
                .await
            })
        })
        .await
}

struct CommandIdentifiers {
    seed: String,
    counter: u64,
}

impl IdentifierSource for CommandIdentifiers {
    fn next(&mut self) -> RecordId {
        self.counter += 1;
        let digest = sha256_hex(format!("{}:{}", self.seed, self.counter).as_bytes());
        RecordId::new(format!("legal-event-{}", &digest[..40]))
            .unwrap_or_else(|_| unreachable!("derived identifier is valid"))
    }
}

/// Capture-free construction helper for composition. The connection must
/// already be inside the caller's serializable Legal/Holding transaction.
pub fn legal_signing(connection: &mut PgConnection) -> PgLegalSigning<'_> {
    PgLegalSigning::new(connection)
}

/// Map an owner error for the transport.
pub fn legal_signing_business_error(error: SigningError) -> BusinessError {
    match error {
        erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error) => {
            error
        }
        erpx_platform_runtime_server::public::postgres::PgTransactionError::Persistence(_) => {
            BusinessError::new(
                FailureKind::Unavailable,
                "LEGAL_UNAVAILABLE",
                "The Legal service is unavailable.",
            )
        }
    }
}
