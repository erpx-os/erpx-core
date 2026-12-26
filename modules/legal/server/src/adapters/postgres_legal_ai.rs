//! PostgreSQL adapter for the native Legal AI commands (`ai.generate`,
//! `ai.apply`).
//!
//! One caller-supplied serializable Holding transaction carries access,
//! guards, the proposal/document writes and the receipt/audit/outbox
//! commit. Access and replay delegate to the existing operations ports so
//! visibility, editor and receipt semantics stay single-sourced; the
//! AI-specific statements inline the retained plan templates
//! (`legal_rd_ops_proposed_ai`, `legal_rd_next_document_version`,
//! `legal_rd_settings_ai_enabled`, `legal_guard_ai_limit`,
//! `legal_ai_queue`, `legal_ai_document`, proposal accept, item advance).
use crate::{
    adapters::{
        postgres_operations::PgLegalOperations, postgres_operations_write::PgLegalOperationsWrite,
    },
    application::{
        legal_ai::{
            AI_QUEUE_OPERATION, LegalAiCommand, LegalAiPorts, ProposedAi,
            execute_ai_apply_command, execute_ai_queue_command, parse_ai_command,
        },
        operations::{LegalOperationsPorts, OperationsError, OperationsFuture},
        operations_write::LegalWriteOperationsPorts,
    },
    domain::{
        auxiliary::{LegalAuxiliaryActor, visibility_for},
        legal_records::LegalRecord,
        operations_write::EDIT_PERMISSION,
    },
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};

pub struct PgLegalAi<'c> {
    connection: &'c mut PgConnection,
    holding_slug: String,
    now: i64,
    edit: bool,
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "LEGAL_NOT_FOUND",
        "Legal record unavailable.",
    )
}

fn version_conflict() -> BusinessError {
    conflict(
        "LEGAL_VERSION_CONFLICT",
        "This record changed. Refresh before saving.",
    )
}

async fn require_transaction(connection: &mut PgConnection) -> Result<(), OperationsError> {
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

impl<'c> PgLegalAi<'c> {
    pub fn new(connection: &'c mut PgConnection, holding_slug: &str, now: i64) -> Self {
        Self {
            connection,
            holding_slug: holding_slug.to_owned(),
            now,
            edit: false,
        }
    }

    pub fn connection(&mut self) -> &mut PgConnection {
        self.connection
    }

    async fn ready(&mut self) -> Result<(), OperationsError> {
        require_transaction(self.connection).await
    }
}

impl LegalAiPorts for PgLegalAi<'_> {
    fn access<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        permission: &'a str,
    ) -> OperationsFuture<'a, LegalRecord> {
        Box::pin(async move {
            self.edit = permission == EDIT_PERMISSION;
            let mut write = PgLegalOperationsWrite::new(
                &mut *self.connection,
                actor,
                &self.holding_slug,
                self.now,
            );
            write.access(actor, id, permission).await
        })
    }

    fn replay<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        raw: &'a Value,
    ) -> OperationsFuture<'a, Option<Value>> {
        Box::pin(async move {
            let mut ops = PgLegalOperations::new(&mut *self.connection);
            ops.replay(actor, key, request_hash, operation, aggregate, raw)
                .await
        })
    }

    fn ai_enabled<'a>(&'a mut self, actor: &'a LegalAuxiliaryActor) -> OperationsFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_settings WHERE company_id=$1 AND ai_enabled AND enabled)",
            )
            .bind(actor.company_id.as_str())
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }

    fn proposed_ai<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        proposal_id: &'a str,
        item_id: &'a str,
    ) -> OperationsFuture<'a, Option<ProposedAi>> {
        Box::pin(async move {
            self.ready().await?;
            let row = sqlx::query(
                "SELECT source_version::bigint AS source_version,source_hash FROM legal_ai_proposals \
                 WHERE id=$1 AND item_id=$2 AND created_by=$3 AND state='proposed'",
            )
            .bind(proposal_id)
            .bind(item_id)
            .bind(actor.user_id.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            let proposed: Result<Option<ProposedAi>, sqlx::Error> = row
                .map(|row| {
                    Ok(ProposedAi {
                        source_version: row.try_get("source_version")?,
                        source_hash: row.try_get("source_hash")?,
                    })
                })
                .transpose();
            proposed.map_err(OperationsError::from)
        })
    }

    fn next_document_version<'a>(&'a mut self, item_id: &'a str) -> OperationsFuture<'a, i64> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar(
                "SELECT (coalesce(max(version),0)+1)::bigint FROM legal_documents WHERE item_id=$1",
            )
            .bind(item_id)
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }

    fn guard_changes<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        version: i64,
        _key: &'a CommandKey,
    ) -> OperationsFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("legal:{}", actor.company_id.as_str()))
                .execute(&mut *self.connection)
                .await?;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('legal-files',0))")
                .execute(&mut *self.connection)
                .await?;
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
            let frozen = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_destructions WHERE item_id=$1 AND state IN ('executing','completed'))",
            )
            .bind(id)
            .fetch_one(&mut *self.connection)
            .await?;
            if frozen {
                return Err(
                    conflict("LEGAL_SOURCE_CHANGED", "The Legal source is unavailable.").into(),
                );
            }
            let edit_sql = if self.edit {
                " AND EXISTS(SELECT 1 FROM legal_members em WHERE em.item_id=i.id AND em.user_id=$6 AND em.access='edit')"
            } else {
                ""
            };
            let sql = format!(
                "SELECT i.version::bigint FROM legal_items i WHERE i.id=$5 AND {}{edit_sql} FOR UPDATE",
                visibility_for(actor, "i")
            );
            let mut query = sqlx::query(AssertSqlSafe(sql.as_str()))
                .bind(actor.company_id.as_str())
                .bind(actor.branch_id.as_ref().map(|v| v.as_str()))
                .bind(actor.department_id.as_ref().map(|v| v.as_str()))
                .bind(actor.user_id.as_str())
                .bind(id);
            if self.edit {
                query = query.bind(actor.user_id.as_str());
            }
            let current: Option<i64> = query
                .fetch_optional(&mut *self.connection)
                .await?
                .map(|row| row.try_get(0))
                .transpose()?;
            let Some(current) = current else {
                return Err(not_found().into());
            };
            if current != version {
                return Err(version_conflict().into());
            }
            Ok(())
        })
    }

    fn require_ai_limit<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        _key: &'a CommandKey,
        since: i64,
    ) -> OperationsFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let limited = sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_ai_proposals p \
                 JOIN legal_items i ON i.id=p.item_id \
                 WHERE i.company_id=$1 AND p.created_at>$2 \
                 GROUP BY i.company_id HAVING count(*)>=10)",
            )
            .bind(actor.company_id.as_str())
            .bind(since)
            .fetch_one(&mut *self.connection)
            .await?;
            if limited {
                return Err(conflict(
                    "LEGAL_AI_LIMIT",
                    "Legal AI generation is rate limited. Try again shortly.",
                )
                .into());
            }
            Ok(())
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn queue_proposal<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        item_id: &'a str,
        version: i64,
        source_hash: &'a str,
        question: &'a str,
        now: i64,
    ) -> OperationsFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            // The drain worker rebuilds its actor facts from this JSON.
            // The auxiliary actor carries no session authority or module
            // list, so those fields stay empty exactly as a scope without
            // them; composition may widen this payload when it binds the
            // AI backend.
            let actor_json = serde_json::to_string(&serde_json::json!({
                "userId": actor.user_id.as_str(),
                "assignmentId": actor.assignment_id.as_str(),
                "holdingId": actor.holding_id.as_str(),
                "companyId": actor.company_id.as_str(),
                "branchId": actor.branch_id.as_ref().map(|v| v.as_str()),
                "departmentId": actor.department_id.as_ref().map(|v| v.as_str()),
                "role": actor.role,
                "permissions": actor.permissions,
            }))
            .unwrap_or_default();
            sqlx::query(
                "INSERT INTO legal_ai_proposals(id,item_id,source_version,source_hash,question,state,created_by,created_at,actor_json) \
                 VALUES($1,$2,$3,$4,$5,'queued',$6,$7,$8)",
            )
            .bind(key.as_str())
            .bind(item_id)
            .bind(i32::try_from(version).unwrap_or(i32::MAX))
            .bind(source_hash)
            .bind(question)
            .bind(actor.user_id.as_str())
            .bind(now)
            .bind(actor_json)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn reviewed_document<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        document_id: &'a str,
        item_id: &'a str,
        next: i64,
        name: &'a str,
        checksum: &'a str,
        bytes: i64,
        body: &'a str,
        now: i64,
    ) -> OperationsFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO legal_documents(id,item_id,version,name,media_type,checksum,bytes,body,created_by,created_at) \
                 VALUES($1,$2,$3,$4,'text/plain',$5,$6,$7,$8,$9)",
            )
            .bind(document_id)
            .bind(item_id)
            .bind(i32::try_from(next).unwrap_or(i32::MAX))
            .bind(name)
            .bind(checksum)
            .bind(bytes)
            .bind(body)
            .bind(actor.user_id.as_str())
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn accept_proposal<'a>(
        &'a mut self,
        proposal_json: &'a str,
        proposal_id: &'a str,
    ) -> OperationsFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "UPDATE legal_ai_proposals SET state='accepted',proposal=proposal||$1::jsonb WHERE id=$2 AND state='proposed'",
            )
            .bind(proposal_json)
            .bind(proposal_id)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn advance_item<'a>(
        &'a mut self,
        _: &'a LegalAuxiliaryActor,
        item_id: &'a str,
        now: i64,
    ) -> OperationsFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("UPDATE legal_items SET version=version+1,updated_at=$1 WHERE id=$2")
                .bind(now)
                .bind(item_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn event<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        event_id: &'a str,
        item_id: &'a str,
        action: &'a str,
        note: &'a str,
        version: i64,
        now: i64,
    ) -> OperationsFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) VALUES($1,$2,$3,$4,$5,$6,$7)",
            )
            .bind(event_id)
            .bind(item_id)
            .bind(action)
            .bind(actor.user_id.as_str())
            .bind(note)
            .bind(i32::try_from(version).unwrap_or(i32::MAX))
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn commit_receipt<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        version: i64,
        result: Value,
        now: i64,
    ) -> OperationsFuture<'a, Value> {
        Box::pin(async move {
            let mut ops = PgLegalOperations::new(&mut *self.connection);
            ops.commit(
                actor,
                key,
                request_hash,
                operation,
                aggregate,
                version,
                result,
                now,
            )
            .await
        })
    }
}

/// Composition entry point: one serializable Holding transaction runs the
/// parsed AI command (`ai.generate` queue or `ai.apply`).
pub async fn execute_ai(
    pool: &DatabasePool,
    actor: &LegalAuxiliaryActor,
    holding_slug: &str,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    now: i64,
) -> Result<Value, OperationsError> {
    let command = parse_ai_command(raw).map_err(OperationsError::from)?;
    let pool = pool.clone();
    let actor = actor.clone();
    let holding_slug = holding_slug.to_owned();
    let key = key.clone();
    let request_hash = request_hash.to_owned();
    let raw = raw.clone();
    PgUnitOfWork::new(pool)
        .run(TransactionOptions::default(), move |connection| {
            let actor = actor.clone();
            let holding_slug = holding_slug.clone();
            let key = key.clone();
            let request_hash = request_hash.clone();
            let raw = raw.clone();
            let command = command.clone();
            Box::pin(async move {
                let mut ports = PgLegalAi::new(connection, &holding_slug, now);
                match &command {
                    LegalAiCommand::Queue { id, .. } => {
                        let item =
                            ports.access(&actor, id, "legal.ai").await?;
                        match ports
                            .replay(
                                &actor,
                                &key,
                                &request_hash,
                                AI_QUEUE_OPERATION,
                                &item.id,
                                &raw,
                            )
                            .await?
                        {
                            Some(prior) => Ok(prior),
                            None => {
                                execute_ai_queue_command(
                                    &mut ports,
                                    &actor,
                                    &key,
                                    &request_hash,
                                    &command,
                                    now,
                                )
                                .await
                            }
                        }
                    }
                    LegalAiCommand::Apply { .. } => {
                        execute_ai_apply_command(
                            &mut ports,
                            &actor,
                            &key,
                            &request_hash,
                            &raw,
                            &command,
                            now,
                        )
                        .await
                    }
                }
            })
        })
        .await
}

/// Capture-free construction helper for composition.
pub fn legal_ai<'c>(
    connection: &'c mut PgConnection,
    holding_slug: &str,
    now: i64,
) -> PgLegalAi<'c> {
    PgLegalAi::new(connection, holding_slug, now)
}

/// Map an owner error for the transport.
pub fn legal_ai_business_error(error: OperationsError) -> BusinessError {
    match error {
        OperationsError::Business(error) => error,
        OperationsError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "LEGAL_UNAVAILABLE",
            "The Legal service is unavailable.",
        ),
    }
}
