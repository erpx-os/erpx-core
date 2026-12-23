//! PostgreSQL adapter for the native Legal `reference.add` command.
//!
//! One caller-supplied serializable Holding transaction. The adapter
//! takes the retained item guards (advisory locks, settings enabled, no
//! executing/completed destruction, visible item at the expected version
//! with an editor membership), the reference-limit guard, and the
//! `legal_native_reference` insert, then writes receipt, audit, outbox,
//! the single item version advance and the `reference.added` event in
//! that same unit. Statement SQL mirrors the retained collaboration
//! statement kinds exactly. Target reads are cross-owner: composition
//! supplies them through [`LegalReferenceTargetReader`] on this
//! connection, and the port stays fail-closed until wired.
use crate::application::references::{
    LegalReferencePorts, ReferenceItemRow, ReferencesError, ReferencesFuture,
    execute_reference_add_command,
};
use crate::domain::{
    auxiliary::LegalAuxiliaryActor,
    legal_records::sha256_hex,
    legal_references::{LegalReferenceKind, REFERENCE_LIMIT, ReferenceTargetRow},
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, FailureKind, IdentifierSource, RecordId,
};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};
use std::sync::Arc;

/// Cross-owner reference-target reader, supplied by composition and run
/// on the Legal transaction connection, mirroring the retained target
/// ports (`legalPersonSource`, commerce `getOrder`, records request
/// detail, `readExpenseForLegal`).
pub trait LegalReferenceTargetReader: Send + Sync {
    fn target<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        actor: &'a LegalAuxiliaryActor,
        kind: LegalReferenceKind,
        id: &'a str,
    ) -> ReferencesFuture<'a, Option<ReferenceTargetRow>>;
}

pub struct PgLegalReferences<'c> {
    connection: &'c mut PgConnection,
    targets: Option<Arc<dyn LegalReferenceTargetReader>>,
}

impl<'c> PgLegalReferences<'c> {
    pub fn new(
        connection: &'c mut PgConnection,
        targets: Option<Arc<dyn LegalReferenceTargetReader>>,
    ) -> Self {
        Self {
            connection,
            targets,
        }
    }

    pub fn connection(&mut self) -> &mut PgConnection {
        self.connection
    }

    async fn ready(&mut self) -> Result<(), ReferencesError> {
        require_transaction(self.connection).await
    }
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn guard_failed() -> ReferencesError {
    conflict(
        "LEGAL_VERSION_CONFLICT",
        "The Legal record changed. Refresh before saving.",
    )
    .into()
}

fn disabled() -> BusinessError {
    conflict(
        "LEGAL_DISABLED",
        "Legal is read-only until enabled for this Company.",
    )
}

fn editor_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "LEGAL_EDITOR_REQUIRED",
        "An editor membership is required.",
    )
}

fn access_failure(enabled: bool, editor: bool) -> Option<BusinessError> {
    if !enabled {
        Some(disabled())
    } else if !editor {
        Some(editor_required())
    } else {
        None
    }
}

fn short_hash(value: &str) -> String {
    sha256_hex(value.as_bytes())[..32].to_owned()
}

async fn require_transaction(connection: &mut PgConnection) -> Result<(), ReferencesError> {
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
) -> Result<(), ReferencesError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("legal:{company}"))
        .execute(connection)
        .await?;
    Ok(())
}

impl LegalReferencePorts for PgLegalReferences<'_> {
    fn replay<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        _raw: &'a Value,
    ) -> ReferencesFuture<'a, Option<Value>> {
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
    ) -> ReferencesFuture<'a, Option<ReferenceItemRow>> {
        Box::pin(async move {
            self.ready().await?;
            let sql = format!(
                "SELECT i.version::bigint version FROM legal_items i \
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
            let version: i64 = row.try_get("version")?;
            let enabled = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_settings WHERE company_id=$1 AND enabled=true)",
            )
            .bind(actor.company_id.as_str())
            .fetch_one(&mut *self.connection)
            .await?;
            let editor = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_members WHERE item_id=$1 AND user_id=$2 AND access='edit')",
            )
            .bind(id)
            .bind(actor.user_id.as_str())
            .fetch_one(&mut *self.connection)
            .await?;
            if let Some(failure) = access_failure(enabled, editor) {
                return Err(failure.into());
            }
            Ok(Some(ReferenceItemRow { version }))
        })
    }

    fn guard_changes<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
        expected_version: i64,
        edit: bool,
    ) -> ReferencesFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // Retained guard order: files advisory, company advisory, then
            // the PMS production-feature guard (composition-owned and not
            // replicated here, as in the sibling law-corpus/governance
            // adapters; the retained preparation branch does not apply to
            // reference.add), destruction, settings, visible-current-edit.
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
                return Err(disabled().into());
            }
            let edit_sql = if edit {
                " AND EXISTS(SELECT 1 FROM legal_members em WHERE em.item_id=i.id AND em.user_id=$7 AND em.access='edit')"
            } else {
                ""
            };
            let sql = format!(
                "SELECT EXISTS(SELECT 1 FROM legal_items i WHERE i.id=$5 AND i.version=$6 \
                 AND {}{edit_sql})",
                crate::domain::auxiliary::visibility_for(actor, "i")
            );
            let mut query = sqlx::query(AssertSqlSafe(sql.as_str()))
                .bind(actor.company_id.as_str())
                .bind(actor.branch_id.as_ref().map(|value| value.as_str()))
                .bind(actor.department_id.as_ref().map(|value| value.as_str()))
                .bind(actor.user_id.as_str())
                .bind(item_id)
                .bind(i32::try_from(expected_version).unwrap_or(i32::MAX));
            if edit {
                query = query.bind(actor.user_id.as_str());
            }
            let visible: bool = query.fetch_one(&mut *self.connection).await?.try_get(0)?;
            if !visible {
                return Err(guard_failed());
            }
            Ok(())
        })
    }

    fn reference_limit_guard<'a>(&'a mut self, item_id: &'a str) -> ReferencesFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // Frozen `legal_guard_reference_limit` condition.
            let under_limit = sqlx::query_scalar::<_, bool>(
                "SELECT (SELECT count(*) FROM legal_native_references \
                 WHERE item_id=$1) < $2",
            )
            .bind(item_id)
            .bind(REFERENCE_LIMIT)
            .fetch_one(&mut *self.connection)
            .await?;
            if under_limit {
                Ok(())
            } else {
                Err(guard_failed())
            }
        })
    }

    fn target<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        kind: LegalReferenceKind,
        id: &'a str,
    ) -> ReferencesFuture<'a, Option<ReferenceTargetRow>> {
        Box::pin(async move {
            self.ready().await?;
            let Some(reader) = self.targets.as_ref() else {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "LEGAL_REFERENCE_TARGET_UNAVAILABLE",
                    "The Legal reference target service is unavailable.",
                )
                .into());
            };
            reader.target(self.connection, actor, kind, id).await
        })
    }

    fn add_reference<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
        target_kind: LegalReferenceKind,
        target_id: &'a str,
        now: i64,
    ) -> ReferencesFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // Retained `legal_native_reference` statement, verbatim.
            sqlx::query(
                "INSERT INTO legal_native_references(item_id,target_module,target_id,ordinal,created_by,created_at) \
                 VALUES($1,$2,$3,(SELECT coalesce(max(ordinal),-1)+1 FROM legal_native_references WHERE item_id=$4),$5,$6) \
                 ON CONFLICT DO NOTHING",
            )
            .bind(item_id)
            .bind(target_kind.as_str())
            .bind(target_id)
            .bind(item_id)
            .bind(actor.user_id.as_str())
            .bind(now)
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
        event_action: &'a str,
        note: &'a str,
        result: Value,
        now: i64,
    ) -> ReferencesFuture<'a, Value> {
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
            // The single retained advance (`legal_advance_record`), folded
            // into the commit compare-and-swap exactly like the sibling
            // law-corpus/governance adapters; no second bump.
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
            .bind(event_action)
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
/// first, then the owner rules, receipt/audit/outbox and persisted
/// effects. `targets` is the composition-owned cross-owner reader; until
/// composition wires it the target read fails closed.
pub async fn execute_references(
    pool: &DatabasePool,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    now: i64,
    targets: Option<Arc<dyn LegalReferenceTargetReader>>,
) -> Result<Value, ReferencesError> {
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
            let targets = targets.clone();
            Box::pin(async move {
                let mut ports = PgLegalReferences::new(connection, targets);
                let mut identifiers = CommandIdentifiers {
                    seed: format!("{}:{now}", key.as_str()),
                    counter: 0,
                };
                execute_reference_add_command(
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
pub fn legal_references(
    connection: &mut PgConnection,
    targets: Option<Arc<dyn LegalReferenceTargetReader>>,
) -> PgLegalReferences<'_> {
    PgLegalReferences::new(connection, targets)
}

/// Map an owner error for the transport.
pub fn legal_references_business_error(error: ReferencesError) -> BusinessError {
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

#[cfg(test)]
mod tests {
    use super::{FailureKind, access_failure};

    #[test]
    fn visible_item_access_fails_disabled_before_editor() {
        let disabled = access_failure(false, false).unwrap();
        assert_eq!(disabled.code, "LEGAL_DISABLED");
        assert_eq!(disabled.kind, FailureKind::Conflict);
        let disabled_editor = access_failure(false, true).unwrap();
        assert_eq!(disabled_editor.code, "LEGAL_DISABLED");
        let not_editor = access_failure(true, false).unwrap();
        assert_eq!(not_editor.code, "LEGAL_EDITOR_REQUIRED");
        assert_eq!(not_editor.kind, FailureKind::Forbidden);
        assert!(access_failure(true, true).is_none());
    }

    #[test]
    fn item_applies_enabled_and_editor_before_returning_visible() {
        let source = include_str!("postgres_references.rs");
        let item = source
            .find("fn item<'a>(")
            .expect("item impl");
        let segment = &source[item..];
        let enabled_at = segment.find("legal_settings").expect("enabled check");
        let editor_at = segment.find("access='edit'").expect("editor check");
        let failure_at = segment.find("access_failure(enabled, editor)").expect("access failure");
        let visible_at = segment.find("Ok(Some(ReferenceItemRow").expect("visible return");
        assert!(enabled_at < failure_at && editor_at < failure_at && failure_at < visible_at);
        let guard = segment.find("fn guard_changes<'a>(").expect("guard impl");
        assert!(visible_at < guard);
    }
}
