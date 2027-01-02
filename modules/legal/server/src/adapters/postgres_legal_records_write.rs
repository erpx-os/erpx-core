//! PostgreSQL adapter for the native Legal record writes (`settings`,
//! `create`, `update`).
//!
//! One caller-supplied serializable Holding transaction carries every
//! sub-command. Access and replay delegate to the existing operations
//! ports; creation delegates to `PgLegalOperationsWrite::create_record`;
//! hold expansion/notification reuse `PgLegalRecords::expand_and_notify`
//! with the composition-supplied notifier (the same port the records
//! command binds). The settings configure, record/subtype updates and
//! the update guards inline the retained repository statements.
use crate::{
    adapters::{
        postgres_legal_records::{LegalHoldNotifier, PgLegalRecords},
        postgres_operations::PgLegalOperations,
        postgres_operations_write::PgLegalOperationsWrite,
    },
    application::{
        legal_records_write::{
            LegalRecordsWritePorts, execute_records_write_command, parse_records_write_command,
        },
        operations::{LegalOperationsPorts, OperationsError, OperationsFuture},
        operations_write::LegalWriteOperationsPorts,
    },
    domain::{auxiliary::LegalAuxiliaryActor, legal_records::LegalRecord},
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use std::sync::Arc;

pub struct PgLegalRecordsWrite<'c> {
    connection: &'c mut PgConnection,
    holding_slug: String,
    notifier: Option<Arc<dyn LegalHoldNotifier>>,
    now: i64,
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn invalid_person() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "LEGAL_INVALID",
        "Choose an active person with access to this Company and record scope.",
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

impl<'c> PgLegalRecordsWrite<'c> {
    pub fn new(
        connection: &'c mut PgConnection,
        holding_slug: &str,
        notifier: Option<Arc<dyn LegalHoldNotifier>>,
        now: i64,
    ) -> Self {
        Self {
            connection,
            holding_slug: holding_slug.to_owned(),
            notifier,
            now,
        }
    }

    pub fn connection(&mut self) -> &mut PgConnection {
        self.connection
    }

    async fn ready(&mut self) -> Result<(), OperationsError> {
        require_transaction(self.connection).await
    }

    async fn eligible(
        &mut self,
        company: &str,
        user_id: &str,
        branch_id: Option<&str>,
        department_id: Option<&str>,
    ) -> Result<bool, OperationsError> {
        Ok(
            sqlx::query_scalar::<_, bool>("SELECT legal_person_eligible($1,$2,$3,$4,NULL)")
                .bind(company)
                .bind(user_id)
                .bind(branch_id)
                .bind(department_id)
                .fetch_one(&mut *self.connection)
                .await?,
        )
    }
}

impl LegalRecordsWritePorts for PgLegalRecordsWrite<'_> {
    fn access<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        permission: &'a str,
    ) -> OperationsFuture<'a, LegalRecord> {
        Box::pin(async move {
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

    fn enabled<'a>(&'a mut self, actor: &'a LegalAuxiliaryActor) -> OperationsFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_settings WHERE company_id=$1 AND enabled=true)",
            )
            .bind(actor.company_id.as_str())
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }

    fn eligible<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        user_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> OperationsFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            self.eligible(actor.company_id.as_str(), user_id, branch_id, department_id)
                .await
        })
    }

    fn manager_available<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
    ) -> OperationsFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            Ok(sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM (SELECT \"id\",\"user_id\",\"role\",\"modules_json\",\"company_id\",\"branch_id\",\"valid_from\",\"valid_until\",\"revoked_at\",\"version\",\"scope_kind\",\"scope_node_id\",\"parent_id\",\"source\",\"source_id\" FROM assignments) assignments \
                 WHERE company_id=$1 AND role='legal_manager' \
                   AND iam_assignment_active(id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) \
                   AND legal_person_eligible(company_id,user_id,$2,$3,'legal.review'))",
            )
            .bind(actor.company_id.as_str())
            .bind(actor.branch_id.as_ref().map(|v| v.as_str()))
            .bind(actor.department_id.as_ref().map(|v| v.as_str()))
            .fetch_one(&mut *self.connection)
            .await?)
        })
    }

    fn company_lock<'a>(&'a mut self, actor: &'a LegalAuxiliaryActor) -> OperationsFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("legal:{}", actor.company_id.as_str()))
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn configure_settings<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        enabled: bool,
        ai_enabled: bool,
        reminder_days_json: Option<&'a str>,
    ) -> OperationsFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO legal_settings(company_id,enabled,ai_enabled,reminder_days,version) \
                 VALUES($1,$2,$3,coalesce($4::jsonb,'[90,60,30,7,1]'::jsonb),1) \
                 ON CONFLICT(company_id) DO UPDATE SET \
                   enabled=EXCLUDED.enabled, \
                   ai_enabled=EXCLUDED.ai_enabled, \
                   reminder_days=coalesce($4::jsonb,legal_settings.reminder_days), \
                   version=legal_settings.version+1",
            )
            .bind(actor.company_id.as_str())
            .bind(enabled)
            .bind(ai_enabled)
            .bind(reminder_days_json)
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn create_record<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        item: &'a Value,
        now: i64,
    ) -> OperationsFuture<'a, Value> {
        Box::pin(async move {
            let mut write =
                PgLegalOperationsWrite::new(&mut *self.connection, actor, &self.holding_slug, now);
            write
                .create_record(actor, key, request_hash, item, now)
                .await
        })
    }

    fn guard_changes<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        version: i64,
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
                return Err(conflict(
                    "LEGAL_CONTENT_FROZEN",
                    "Document retention is in progress. Review or resume the preserved manifest before changing content.",
                )
                .into());
            }
            let current: Option<i64> = sqlx::query_scalar(
                "SELECT version::bigint FROM legal_items WHERE id=$1 AND company_id=$2 FOR UPDATE",
            )
            .bind(id)
            .bind(actor.company_id.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(current) = current else {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "LEGAL_NOT_FOUND",
                    "Legal record unavailable.",
                )
                .into());
            };
            if current != version {
                return Err(conflict(
                    "LEGAL_VERSION_CONFLICT",
                    "This record changed. Refresh before saving.",
                )
                .into());
            }
            Ok(())
        })
    }

    fn person_guard<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        user_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> OperationsFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            if !self
                .eligible(actor.company_id.as_str(), user_id, branch_id, department_id)
                .await?
            {
                return Err(invalid_person().into());
            }
            Ok(())
        })
    }

    fn update_record<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        item: &'a Value,
    ) -> OperationsFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let text = |field: &str| {
                item.get(field)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            let due_date = item
                .get("dueDate")
                .and_then(Value::as_str)
                .map(str::to_owned);
            sqlx::query(
                "UPDATE legal_items SET title=$1,description=$2,classification=$3,country=$4,\
                 jurisdiction=$5,language=$6,currency=$7,timezone=$8,priority=$9,due_date=$10,\
                 owner_id=$11 WHERE id=$12 AND company_id=$13",
            )
            .bind(text("title"))
            .bind(text("description"))
            .bind(text("classification"))
            .bind(text("country"))
            .bind(text("jurisdiction"))
            .bind(text("language"))
            .bind(text("currency"))
            .bind(text("timezone"))
            .bind(text("priority"))
            .bind(due_date)
            .bind(text("ownerId"))
            .bind(id)
            .bind(actor.company_id.as_str())
            .execute(&mut *self.connection)
            .await?;
            Ok(())
        })
    }

    fn update_subtype<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        kind: &'a str,
        id: &'a str,
        data_json: &'a str,
    ) -> OperationsFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let table = PgLegalOperationsWrite::subtype_table(kind).ok_or_else(|| {
                OperationsError::from(BusinessError::new(
                    FailureKind::InvalidInput,
                    "LEGAL_INVALID",
                    "Choose a record kind.",
                ))
            })?;
            // The table name comes exclusively from the closed match.
            let changed = sqlx::query(AssertSqlSafe(format!(
                "UPDATE {table} SET data=$1::jsonb WHERE item_id=$2 \
                 AND EXISTS(SELECT 1 FROM legal_items i WHERE i.id=$2 AND i.company_id=$3)"
            )))
            .bind(data_json)
            .bind(id)
            .bind(actor.company_id.as_str())
            .execute(&mut *self.connection)
            .await?
            .rows_affected();
            if changed != 1 {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "LEGAL_NOT_FOUND",
                    "Legal record unavailable.",
                )
                .into());
            }
            Ok(())
        })
    }

    fn retain_owner_membership<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        owner_id: &'a str,
    ) -> OperationsFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let owned: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM legal_items WHERE id=$1 AND company_id=$2)",
            )
            .bind(id)
            .bind(actor.company_id.as_str())
            .fetch_one(&mut *self.connection)
            .await?;
            if !owned {
                return Err(BusinessError::new(
                    FailureKind::NotFound,
                    "LEGAL_NOT_FOUND",
                    "Legal record unavailable.",
                )
                .into());
            }
            sqlx::query(
                "INSERT INTO legal_members VALUES($1,$2,'edit') \
                 ON CONFLICT(item_id,user_id) DO UPDATE SET access='edit'",
            )
                .bind(id)
                .bind(owner_id)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn advance_record<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        id: &'a str,
        state: &'a str,
        now: i64,
    ) -> OperationsFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "UPDATE legal_items SET state=$1,version=version+1,updated_at=$2 \
                 WHERE id=$3 AND company_id=$4",
            )
            .bind(state)
            .bind(now)
            .bind(id)
            .bind(actor.company_id.as_str())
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
                "INSERT INTO legal_events(id,item_id,action,actor_id,note,version,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7)",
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

    fn expand_hold_targets<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
    ) -> OperationsFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let company = actor.company_id.as_str().to_owned();
            let mut records = PgLegalRecords::with_now(
                &mut *self.connection,
                None,
                self.notifier.clone(),
                self.now,
            );
            records
                .expand_and_notify(&company)
                .await
                .map_err(|error| match error {
                    crate::adapters::legal_records_use_cases::LegalRecordsError::Business(
                        business,
                    ) => OperationsError::from(business),
                    crate::adapters::legal_records_use_cases::LegalRecordsError::Persistence(
                        persistence,
                    ) => OperationsError::from(persistence),
                })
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

/// Composition entry point: one serializable Holding transaction runs
/// the parsed record-write command (`settings`, `create` or `update`).
/// `notifier` is the same collaboration hold notifier the records
/// command binds; without it, update fails closed when new hold
/// notices arise, exactly as the records commit does.
#[allow(clippy::too_many_arguments)]
pub async fn execute_records_write(
    pool: &DatabasePool,
    actor: &LegalAuxiliaryActor,
    holding_slug: &str,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    now: i64,
    notifier: Option<Arc<dyn LegalHoldNotifier>>,
) -> Result<Value, OperationsError> {
    let _command = parse_records_write_command(raw).map_err(OperationsError::from)?;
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
            let notifier = notifier.clone();
            Box::pin(async move {
                let mut ports = PgLegalRecordsWrite::new(connection, &holding_slug, notifier, now);
                execute_records_write_command(&mut ports, &actor, &key, &request_hash, &raw, now)
                    .await
            })
        })
        .await
}

/// Capture-free construction helper for composition.
pub fn legal_records_write<'c>(
    connection: &'c mut PgConnection,
    holding_slug: &str,
    notifier: Option<Arc<dyn LegalHoldNotifier>>,
    now: i64,
) -> PgLegalRecordsWrite<'c> {
    PgLegalRecordsWrite::new(connection, holding_slug, notifier, now)
}

/// Map an owner error for the transport.
pub fn legal_records_write_business_error(error: OperationsError) -> BusinessError {
    match error {
        OperationsError::Business(error) => error,
        OperationsError::Persistence(_) => BusinessError::new(
            FailureKind::Unavailable,
            "LEGAL_UNAVAILABLE",
            "The Legal service is unavailable.",
        ),
    }
}
