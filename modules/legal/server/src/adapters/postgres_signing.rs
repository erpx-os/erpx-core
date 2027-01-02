//! PostgreSQL adapter for the native Legal signing commands.
//!
//! One caller-supplied serializable Holding transaction. The signer
//! view, sign and decline write: the adapter re-checks the retained item
//! guards and the signing-envelope guard, records the signer view,
//! signature or decline, completes the envelope once every signer has
//! signed, and writes receipt, audit, outbox, item version advance and
//! event in that same unit. The send refusal is an application decision
//! with no writes.
use crate::adapters::native_read_plan::{
    LEGAL_RD_PURCHASE_RELEASED_ITEM, LEGAL_RD_PURCHASE_RELEASED_ITEM_HOLDING_MANAGER,
    plan_legal_read,
};
use crate::application::auxiliary::LegalPurchaseControlsPort;
use crate::application::signing::{
    LegalSigningPorts, SigningEnvelopeRow, SigningError, SigningFuture, SigningItemRow,
    execute_signing_command,
};
use crate::domain::auxiliary::{
    AiHistoryPurchaseMode, LegalAuxiliaryActor, resolve_ai_history_purchase_mode,
};
use crate::domain::legal_records::sha256_hex;
use crate::domain::record_policy::legal_kind_capability;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, FailureKind, IdentifierSource, RecordId,
};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};
use std::sync::Arc;

pub struct PgLegalSigning<'c> {
    connection: &'c mut PgConnection,
    purchase_controls: Option<Arc<dyn LegalPurchaseControlsPort>>,
    purchase_mode: Option<AiHistoryPurchaseMode>,
    scheduled_feature_predicate: Option<String>,
    last_item_id: Option<String>,
}

impl<'c> PgLegalSigning<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self {
            connection,
            purchase_controls: None,
            purchase_mode: None,
            scheduled_feature_predicate: None,
            last_item_id: None,
        }
    }

    pub fn with_purchase_controls(
        mut self,
        controls: Arc<dyn LegalPurchaseControlsPort>,
    ) -> Self {
        self.purchase_controls = Some(controls);
        self
    }

    pub fn with_purchase_mode(mut self, mode: AiHistoryPurchaseMode) -> Self {
        self.purchase_mode = Some(mode);
        self
    }

    pub fn with_scheduled_feature_predicate(mut self, predicate: impl Into<String>) -> Self {
        self.scheduled_feature_predicate = Some(predicate.into());
        self
    }

    fn resolved_purchase_mode(&self) -> Result<AiHistoryPurchaseMode, SigningError> {
        match self.purchase_mode {
            Some(mode) => Ok(mode),
            None => resolve_ai_history_purchase_mode(
                std::env::var("ERPX_LEGAL_PACKAGE_ENFORCEMENT").ok().as_deref(),
                std::env::var("ERPX_ENVIRONMENT").ok().as_deref(),
            )
            .map_err(SigningError::from),
        }
    }

    async fn purchase_controls_value(
        &mut self,
        actor: &LegalAuxiliaryActor,
    ) -> Result<Option<Value>, SigningError> {
        if self.resolved_purchase_mode()? == AiHistoryPurchaseMode::Disabled {
            return Ok(None);
        }
        let controls = self.purchase_controls.clone().ok_or_else(purchases_unavailable)?;
        Ok(Some(controls.controls(&mut *self.connection, actor).await?))
    }

    async fn released(
        &mut self,
        actor: &LegalAuxiliaryActor,
        item_id: &str,
        holding_manager: bool,
    ) -> Result<bool, SigningError> {
        let scheduled = self
            .scheduled_feature_predicate
            .clone()
            .ok_or_else(purchases_unavailable)?;
        let kind = if holding_manager {
            LEGAL_RD_PURCHASE_RELEASED_ITEM_HOLDING_MANAGER
        } else {
            LEGAL_RD_PURCHASE_RELEASED_ITEM
        };
        let values = vec![
            Value::String(item_id.to_owned()),
            Value::String(actor.company_id.as_str().to_owned()),
            Value::String(scheduled),
        ];
        let planned = plan_legal_read(kind, &values).map_err(|_| purchases_unavailable())?;
        let sql = numbered(&planned.sql);
        let mut query = sqlx::query_scalar::<_, i32>(AssertSqlSafe(sql.as_str()));
        for value in &planned.values {
            query = match value {
                Value::String(text_value) => query.bind(text_value.as_str()),
                Value::Null => query.bind(None::<&str>),
                _ => return Err(purchases_unavailable()),
            };
        }
        Ok(query
            .fetch_optional(&mut *self.connection)
            .await?
            .is_some())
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

fn purchases_unavailable() -> SigningError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LEGAL_PURCHASES_UNAVAILABLE",
        "Legal purchase controls are unavailable in this runtime.",
    )
    .into()
}

fn feature_coming_soon() -> SigningError {
    BusinessError::new(
        FailureKind::Forbidden,
        "FEATURE_COMING_SOON",
        "Legal is unavailable for this Company.",
    )
    .into()
}

fn holding_manager(actor: &LegalAuxiliaryActor) -> bool {
    actor.branch_id.is_none()
        && actor.department_id.is_none()
        && actor.can("legal.manage")
}

fn event_action(operation: &str) -> &str {
    match operation {
        "legal.signing.view" => "signing.view",
        "legal.signing.sign" => "signing.sign",
        "legal.signing.decline" => "signing.decline",
        other => other,
    }
}

fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0_usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

fn require_purchase_history(
    controls: Option<&Value>,
    capabilities: &[&str],
) -> Result<(), BusinessError> {
    let Some(controls) = controls else {
        return Ok(());
    };
    let retained = capabilities.iter().all(|capability| {
        controls
            .get(*capability)
            .and_then(|entry| entry.get("history"))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    });
    if retained {
        Ok(())
    } else {
        Err(BusinessError::new(
            FailureKind::Forbidden,
            "PACKAGE_REQUIRED",
            "This Legal source requires its purchased capability or retained history.",
        ))
    }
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
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        _raw: &'a Value,
    ) -> SigningFuture<'a, Option<Value>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT operation,actor_id,record_id,request_hash,authority_json,result_json \
                 FROM command_receipts WHERE command_id=$1 FOR UPDATE",
            )
            .bind(key.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else { return Ok(None) };
            if !crate::adapters::postgres_operations::receipt_matches(
                &row,
                actor,
                request_hash,
                operation,
                aggregate,
            ) {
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
            self.last_item_id = Some(id.to_owned());
            let sql = format!(
                "SELECT i.kind,i.state,i.version::bigint version FROM legal_items i \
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
                kind: row.try_get("kind")?,
                state: row.try_get("state")?,
                version: row.try_get("version")?,
            }))
        })
    }

    fn require_purchased_read<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        kind: &'a str,
    ) -> SigningFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let mode = self.resolved_purchase_mode()?;
            if mode == AiHistoryPurchaseMode::Disabled {
                return Ok(());
            }
            let controls = self.purchase_controls_value(actor).await?;
            let capability = legal_kind_capability(kind)?;
            require_purchase_history(controls.as_ref(), &[capability])?;
            if mode == AiHistoryPurchaseMode::Enforced {
                let item_id = self.last_item_id.clone().ok_or_else(purchases_unavailable)?;
                if !self.released(actor, &item_id, holding_manager(actor)).await? {
                    return Err(feature_coming_soon());
                }
            }
            Ok(())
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

    fn signer_decline<'a>(
        &'a mut self,
        envelope_id: &'a str,
        user_id: &'a str,
        _declined_at: i64,
    ) -> SigningFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let declined = sqlx::query(
                "UPDATE legal_signers SET state='declined' \
                 WHERE envelope_id=$1 AND user_id=$2 AND state='pending'",
            )
            .bind(envelope_id)
            .bind(user_id)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            if declined != 1 {
                return Err(conflict(
                    "LEGAL_ENVELOPE_STATE",
                    "This envelope is no longer actionable.",
                )
                .into());
            }
            sqlx::query(
                "UPDATE legal_envelopes SET state='declined' WHERE id=$1 AND state='sent'",
            )
            .bind(envelope_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn signer_sign<'a>(
        &'a mut self,
        envelope_id: &'a str,
        user_id: &'a str,
        signed_at: i64,
    ) -> SigningFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let signed = sqlx::query(
                "UPDATE legal_signers SET state='signed',signed_at=$1 \
                 WHERE envelope_id=$2 AND user_id=$3 AND state='pending'",
            )
            .bind(signed_at)
            .bind(envelope_id)
            .bind(user_id)
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            if signed != 1 {
                return Err(conflict(
                    "LEGAL_ENVELOPE_STATE",
                    "This envelope is no longer actionable.",
                )
                .into());
            }
            sqlx::query(
                "UPDATE legal_envelopes SET state='completed' WHERE id=$1 AND state='sent' \
                 AND NOT EXISTS(SELECT 1 FROM legal_signers WHERE envelope_id=$1 AND state<>'signed')",
            )
            .bind(envelope_id)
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
            .bind(event_action(operation))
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
    execute_signing_with_purchase_controls(pool, actor, key, request_hash, raw, now, None, None)
        .await
}

pub async fn execute_signing_with_purchase_controls(
    pool: &DatabasePool,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    now: i64,
    purchase_controls: Option<Arc<dyn LegalPurchaseControlsPort>>,
    scheduled_feature_predicate: Option<String>,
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
            let purchase_controls = purchase_controls.clone();
            let scheduled_feature_predicate = scheduled_feature_predicate.clone();
            Box::pin(async move {
                let mut ports = PgLegalSigning::new(connection);
                if let Some(controls) = purchase_controls {
                    ports = ports.with_purchase_controls(controls);
                }
                if let Some(predicate) = scheduled_feature_predicate {
                    ports = ports.with_scheduled_feature_predicate(predicate);
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::{AssignmentId, CompanyId, HoldingId, UserId};

    fn actor(branch_id: Option<&str>, permissions: &[&str]) -> LegalAuxiliaryActor {
        LegalAuxiliaryActor {
            user_id: UserId::new("user-one").unwrap(),
            assignment_id: AssignmentId::new("assignment-one").unwrap(),
            holding_id: HoldingId::new("holding-one").unwrap(),
            company_id: CompanyId::new("company-one").unwrap(),
            branch_id: branch_id.map(|value| RecordId::new(value).unwrap()),
            department_id: None,
            role: "legal_manager".into(),
            permissions: permissions.iter().map(|value| (*value).to_owned()).collect(),
        }
    }

    #[test]
    fn event_action_maps_the_signing_operations() {
        assert_eq!(event_action("legal.signing.view"), "signing.view");
        assert_eq!(event_action("legal.signing.sign"), "signing.sign");
        assert_eq!(event_action("legal.signing.decline"), "signing.decline");
        assert_eq!(event_action("legal.other"), "legal.other");
    }

    #[test]
    fn purchase_history_requires_every_capability() {
        let controls = json!({"legal.contracts": {"history": true}});
        assert!(require_purchase_history(Some(&controls), &["legal.contracts"]).is_ok());
        let denied = require_purchase_history(Some(&controls), &["legal.matters"])
            .expect_err("missing capability");
        assert_eq!(denied.code, "PACKAGE_REQUIRED");
        let drained = json!({"legal.contracts": {"history": false}});
        assert_eq!(
            require_purchase_history(Some(&drained), &["legal.contracts"])
                .expect_err("drained history")
                .code,
            "PACKAGE_REQUIRED"
        );
        assert!(require_purchase_history(None, &["legal.contracts"]).is_ok());
    }

    #[test]
    fn holding_manager_needs_an_unscoped_manage_permission() {
        assert!(holding_manager(&actor(None, &["legal.manage"])));
        assert!(!holding_manager(&actor(Some("branch-one"), &["legal.manage"])));
        assert!(!holding_manager(&actor(None, &["legal.read"])));
    }

    #[test]
    fn signer_decline_guards_pending_and_declines_the_envelope() {
        let source = include_str!("postgres_signing.rs");
        let start = source.find("fn signer_decline<'a>(").expect("decline impl");
        let rest = &source[start..];
        let end = rest.find("fn signer_sign<'a>(").expect("sign impl");
        let decline = &rest[..end];
        assert!(decline.contains("AND state='pending'"));
        assert!(decline.contains("rows_affected()"));
        assert!(decline.contains("UPDATE legal_envelopes SET state='declined'"));
        assert!(decline.contains("AND state='sent'"));
    }

    #[test]
    fn numbered_renumbers_every_placeholder() {
        assert_eq!(numbered("a=? AND b=?"), "a=$1 AND b=$2");
        assert_eq!(numbered("no binds"), "no binds");
    }

    #[test]
    fn guard_changes_has_no_production_released_check() {
        let source = include_str!("postgres_signing.rs");
        let guard_start = source.find("fn guard_changes<'a>(").expect("guard impl");
        let guard_end = source[guard_start..]
            .find("fn envelope_guard<'a>(")
            .expect("envelope guard impl");
        let guard = &source[guard_start..guard_start + guard_end];
        assert!(!guard.contains("NODE_ENV"));
        assert!(!guard.contains("released("));
        assert!(!guard.contains("feature_coming_soon"));
        let files_at = guard.find("legal-files").expect("files lock");
        let company_at = guard.find("company_lock_sql").expect("company lock");
        let destroyed_at = guard.find("legal_destructions").expect("destruction check");
        let enabled_at = guard.find("legal_settings").expect("enabled check");
        let visible_at = guard.find("i.version=$6").expect("visible-current check");
        assert!(files_at < company_at && company_at < destroyed_at);
        assert!(destroyed_at < enabled_at && enabled_at < visible_at);
        let read_start = source
            .find("fn require_purchased_read<'a>(")
            .expect("purchased read impl");
        let read_end = source[read_start..]
            .find("fn company_enabled<'a>(")
            .expect("company enabled impl");
        let read = &source[read_start..read_start + read_end];
        assert!(read.contains("self.released(actor"));
        assert!(read.contains("feature_coming_soon"));
    }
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
