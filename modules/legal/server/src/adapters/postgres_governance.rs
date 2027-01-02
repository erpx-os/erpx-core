//! PostgreSQL adapter for the native Legal governance commands.
//!
//! One caller-supplied serializable Holding transaction. The adapter locks
//! the Company for form changes, re-checks the retained item guards
//! (advisory locks, settings enabled, no executing/completed destruction,
//! visible item at the expected version), and writes receipt, audit,
//! outbox, item version advance and event in that same unit. Statement SQL
//! mirrors the retained collaboration-owner statements exactly.
use crate::{
    application::governance::{
        GovernanceApprovedForm, GovernanceAuthorityRow, GovernanceError, GovernanceFormRow,
        GovernanceFuture, GovernanceItemRow, LegalGovernancePorts, execute_governance_command,
    },
    domain::{auxiliary::LegalAuxiliaryActor, legal_records::sha256_hex},
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, FailureKind, IdentifierSource, RecordId,
};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

pub struct PgLegalGovernance<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgLegalGovernance<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    pub fn connection(&mut self) -> &mut PgConnection {
        self.connection
    }

    async fn ready(&mut self) -> Result<(), GovernanceError> {
        require_transaction(self.connection).await
    }
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn guard_failed() -> GovernanceError {
    conflict(
        "LEGAL_VERSION_CONFLICT",
        "The Legal record changed. Refresh before saving.",
    )
    .into()
}

fn short_hash(value: &str) -> String {
    sha256_hex(value.as_bytes())[..32].to_owned()
}

async fn require_transaction(connection: &mut PgConnection) -> Result<(), GovernanceError> {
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
) -> Result<(), GovernanceError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("legal:{company}"))
        .execute(connection)
        .await?;
    Ok(())
}

impl LegalGovernancePorts for PgLegalGovernance<'_> {
    fn replay<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        _raw: &'a Value,
    ) -> GovernanceFuture<'a, Option<Value>> {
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
    ) -> GovernanceFuture<'a, Option<GovernanceItemRow>> {
        Box::pin(async move {
            self.ready().await?;
            let sql = format!(
                "SELECT i.state,i.kind,i.version::bigint version FROM legal_items i \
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
            Ok(Some(GovernanceItemRow {
                kind: row.try_get("kind")?,
                state: row.try_get("state")?,
                version: row.try_get("version")?,
            }))
        })
    }

    fn same_person<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        user_id: &'a str,
    ) -> GovernanceFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            let same: bool = sqlx::query_scalar("SELECT iam_same_person($1,$2,$3)")
                .bind(actor.user_id.as_str())
                .bind(user_id)
                .bind(actor.company_id.as_str())
                .fetch_one(&mut *self.connection)
                .await?;
            Ok(same)
        })
    }

    fn company_lock<'a>(&'a mut self, actor: &'a LegalAuxiliaryActor) -> GovernanceFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            company_lock_sql(self.connection, actor.company_id.as_str()).await
        })
    }

    fn guard_changes<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
        expected_version: i64,
        edit: bool,
    ) -> GovernanceFuture<'a, ()> {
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
            let edit_sql = if edit {
                " AND EXISTS(SELECT 1 FROM legal_members em WHERE em.item_id=i.id AND em.user_id=$7)"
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

    fn create_form<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a str,
        name: &'a str,
        fields_json: &'a str,
        sla_days: i64,
    ) -> GovernanceFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO legal_intake_forms(id,company_id,name,fields,sla_days,created_by) \
                 VALUES($1,$2,$3,$4::jsonb,$5,$6)",
            )
            .bind(key)
            .bind(actor.company_id.as_str())
            .bind(name)
            .bind(fields_json)
            .bind(i32::try_from(sla_days).unwrap_or(i32::MAX))
            .bind(actor.user_id.as_str())
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn form_row<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        form_id: &'a str,
    ) -> GovernanceFuture<'a, Option<GovernanceFormRow>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT created_by,state,version::bigint version FROM legal_intake_forms \
                 WHERE id=$1 AND company_id=$2",
            )
            .bind(form_id)
            .bind(actor.company_id.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else { return Ok(None) };
            Ok(Some(GovernanceFormRow {
                created_by: row.try_get("created_by")?,
                state: row.try_get("state")?,
                version: row.try_get("version")?,
            }))
        })
    }

    fn approve_form<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        form_id: &'a str,
        form_version: i64,
    ) -> GovernanceFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let updated = sqlx::query(
                "UPDATE legal_intake_forms SET state='approved',approved_by=$3,version=version+1 \
                 WHERE id=$1 AND company_id=$2 AND version=$4 AND state='draft'",
            )
            .bind(form_id)
            .bind(actor.company_id.as_str())
            .bind(actor.user_id.as_str())
            .bind(i32::try_from(form_version).unwrap_or(i32::MAX))
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            if updated != 1 {
                return Err(conflict("LEGAL_VERSION_CONFLICT", "Form changed. Refresh.").into());
            }
            Ok(())
        })
    }

    fn approved_form<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        form_id: &'a str,
    ) -> GovernanceFuture<'a, Option<GovernanceApprovedForm>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT fields::text fields,sla_days::bigint sla_days FROM legal_intake_forms \
                 WHERE id=$1 AND company_id=$2 AND state='approved'",
            )
            .bind(form_id)
            .bind(actor.company_id.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else { return Ok(None) };
            Ok(Some(GovernanceApprovedForm {
                fields: row.try_get("fields")?,
                sla_days: row.try_get("sla_days")?,
            }))
        })
    }

    fn escalation_member<'a>(
        &'a mut self,
        item_id: &'a str,
        user_id: &'a str,
    ) -> GovernanceFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_members WHERE item_id=$1 AND user_id=$2)",
            )
            .bind(item_id)
            .bind(user_id)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(GovernanceError::from)
        })
    }

    fn apply_intake<'a>(
        &'a mut self,
        form_id: &'a str,
        answers_json: &'a str,
        sla_days: i64,
        escalation_owner: Option<&'a str>,
        item_id: &'a str,
        now: i64,
    ) -> GovernanceFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "UPDATE legal_items SET intake_form_id=$1,intake_answers=$2::jsonb,\
                 sla_started_at=$3,\
                 sla_due_at=floor(extract(epoch FROM ((clock_timestamp() AT TIME ZONE timezone + ($4 || ' days')::interval) AT TIME ZONE timezone))*1000)::bigint,\
                 escalation_owner=$5 WHERE id=$6",
            )
            .bind(form_id)
            .bind(answers_json)
            .bind(now)
            .bind(sla_days.to_string())
            .bind(escalation_owner)
            .bind(item_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn authority_document<'a>(
        &'a mut self,
        document_id: &'a str,
        item_id: &'a str,
    ) -> GovernanceFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_documents WHERE id=$1 AND item_id=$2)",
            )
            .bind(document_id)
            .bind(item_id)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(GovernanceError::from)
        })
    }

    fn signer_access<'a>(
        &'a mut self,
        item_id: &'a str,
        user_id: &'a str,
        now: i64,
    ) -> GovernanceFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_members WHERE item_id=$1 AND user_id=$2 \
                 UNION ALL SELECT 1 FROM legal_shares WHERE item_id=$3 AND user_id=$4 \
                 AND revoked_at IS NULL AND expires_at>$5)",
            )
            .bind(item_id)
            .bind(user_id)
            .bind(item_id)
            .bind(user_id)
            .bind(now)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(GovernanceError::from)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_authority<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a str,
        item_id: &'a str,
        user_id: &'a str,
        document_id: &'a str,
        currency: &'a str,
        limit_minor: i64,
        valid_from: &'a str,
        valid_until: &'a str,
    ) -> GovernanceFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO legal_authorities(id,item_id,company_id,user_id,document_id,currency,\
                 limit_minor,valid_from,valid_until,state,created_by) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,'proposed',$10)",
            )
            .bind(key)
            .bind(item_id)
            .bind(actor.company_id.as_str())
            .bind(user_id)
            .bind(document_id)
            .bind(currency)
            .bind(limit_minor)
            .bind(valid_from)
            .bind(valid_until)
            .bind(actor.user_id.as_str())
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn authority_row<'a>(
        &'a mut self,
        authority_id: &'a str,
        item_id: &'a str,
    ) -> GovernanceFuture<'a, Option<GovernanceAuthorityRow>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT created_by,state,version::bigint version FROM legal_authorities \
                 WHERE id=$1 AND item_id=$2",
            )
            .bind(authority_id)
            .bind(item_id)
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else { return Ok(None) };
            Ok(Some(GovernanceAuthorityRow {
                created_by: row.try_get("created_by")?,
                state: row.try_get("state")?,
                version: row.try_get("version")?,
            }))
        })
    }

    fn decide_authority<'a>(
        &'a mut self,
        state: &'a str,
        approved_by: Option<&'a str>,
        authority_id: &'a str,
        authority_version: i64,
    ) -> GovernanceFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let updated = sqlx::query(
                "UPDATE legal_authorities SET state=$1,approved_by=$2,version=version+1 \
                 WHERE id=$3 AND version=$4",
            )
            .bind(state)
            .bind(approved_by)
            .bind(authority_id)
            .bind(i32::try_from(authority_version).unwrap_or(i32::MAX))
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            if updated != 1 {
                return Err(
                    conflict("LEGAL_VERSION_CONFLICT", "Authority changed. Refresh.").into(),
                );
            }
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
        expected_version: Option<i64>,
        item: Option<&'a str>,
        event_id: &'a str,
        note: &'a str,
        result: Value,
        now: i64,
    ) -> GovernanceFuture<'a, Value> {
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
            if let Some(item) = item {
                let expected = expected_version.ok_or_else(|| {
                    conflict(
                        "LEGAL_VERSION_CONFLICT",
                        "The Legal record changed. Refresh before saving.",
                    )
                })?;
                let updated = sqlx::query(
                    "UPDATE legal_items SET version=version+1,updated_at=$3 \
                     WHERE id=$1 AND version=$2",
                )
                .bind(item)
                .bind(i32::try_from(expected).unwrap_or(i32::MAX))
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
                .bind(item)
                .bind(operation)
                .bind(actor.user_id.as_str())
                .bind(note)
                .bind(i32::try_from(version).unwrap_or(i32::MAX))
                .bind(now)
                .execute(&mut *self.connection)
                .await?;
            }
            Ok(result)
        })
    }
}

/// Composition entry point: one serializable Holding transaction, replay
/// first, then the owner rules, receipt/audit/outbox and persisted effects.
pub async fn execute_governance(
    pool: &DatabasePool,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    now: i64,
) -> Result<Value, GovernanceError> {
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
                let mut ports = PgLegalGovernance::new(connection);
                let mut identifiers = CommandIdentifiers {
                    seed: format!("{}:{now}", key.as_str()),
                    counter: 0,
                };
                execute_governance_command(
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
pub fn legal_governance(connection: &mut PgConnection) -> PgLegalGovernance<'_> {
    PgLegalGovernance::new(connection)
}

/// Map an owner error for the transport.
pub fn legal_governance_business_error(error: GovernanceError) -> BusinessError {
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
