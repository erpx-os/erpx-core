//! PostgreSQL adapter for the native Legal feature-workflow commands.
//!
//! One caller-supplied serializable Holding transaction. Category tables
//! come only from the compile-owned `FEATURE_SPECS` allowlist; statement
//! SQL mirrors the retained collaboration-owner feature statements exactly,
//! and receipt/audit/outbox/item advance/event/history are written in the
//! same unit.
use crate::{
    application::features::{
        FeatureItemRow, FeatureRow, FeaturesError, FeaturesFuture, LegalFeaturePorts,
        execute_feature_command,
    },
    domain::{
        auxiliary::{FEATURE_SPECS, LegalAuxiliaryActor, register_table},
        legal_records::sha256_hex,
    },
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PersistenceError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{
    BusinessError, CommandKey, FailureKind, IdentifierSource, RecordId,
};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgConnection, Row};
use std::collections::BTreeMap;

pub struct PgLegalFeatures<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgLegalFeatures<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    pub fn connection(&mut self) -> &mut PgConnection {
        self.connection
    }

    async fn ready(&mut self) -> Result<(), FeaturesError> {
        require_transaction(self.connection).await
    }
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn guard_failed() -> FeaturesError {
    conflict(
        "LEGAL_VERSION_CONFLICT",
        "The Legal record changed. Refresh before saving.",
    )
    .into()
}

fn short_hash(value: &str) -> String {
    sha256_hex(value.as_bytes())[..32].to_owned()
}

async fn require_transaction(connection: &mut PgConnection) -> Result<(), FeaturesError> {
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

/// Compile-owned category table. Unknown categories fail closed; request
/// text is never interpolated into SQL.
fn category_table(category: &str) -> Result<&'static str, FeaturesError> {
    FEATURE_SPECS
        .iter()
        .find(|(name, _, _)| *name == category)
        .map(|(_, table, _)| *table)
        .ok_or_else(|| {
            conflict(
                "LEGAL_REQUEST_INVALID",
                "Choose a current Legal feature category.",
            )
            .into()
        })
}

fn feature_data(value: Value) -> BTreeMap<String, String> {
    match value {
        Value::Object(map) => map
            .into_iter()
            .map(|(key, value)| {
                let text = match value {
                    Value::String(text) => text,
                    Value::Null => String::new(),
                    other => other.to_string(),
                };
                (key, text)
            })
            .collect(),
        _ => BTreeMap::new(),
    }
}

impl LegalFeaturePorts for PgLegalFeatures<'_> {
    fn replay<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        operation: &'a str,
        aggregate: &'a str,
        _raw: &'a Value,
    ) -> FeaturesFuture<'a, Option<Value>> {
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
    ) -> FeaturesFuture<'a, Option<FeatureItemRow>> {
        Box::pin(async move {
            self.ready().await?;
            let sql = format!(
                "SELECT i.kind,i.version::bigint version,i.branch_id,i.department_id \
                 FROM legal_items i WHERE i.id=$5 AND {}",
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
            let kind: String = row.try_get("kind")?;
            let data = match register_table(&kind) {
                Some(table) => {
                    let fact_sql = format!("SELECT data FROM {table} WHERE item_id=$1");
                    sqlx::query(AssertSqlSafe(fact_sql.as_str()))
                        .bind(id)
                        .fetch_optional(&mut *self.connection)
                        .await?
                        .map(|fact| fact.try_get::<Value, _>("data"))
                        .transpose()?
                        .unwrap_or_else(|| json!({}))
                }
                None => json!({}),
            };
            Ok(Some(FeatureItemRow {
                kind,
                version: row.try_get("version")?,
                branch_id: row.try_get("branch_id")?,
                department_id: row.try_get("department_id")?,
                data,
            }))
        })
    }

    fn same_person<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        user_id: &'a str,
    ) -> FeaturesFuture<'a, bool> {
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

    fn enabled<'a>(&'a mut self, actor: &'a LegalAuxiliaryActor) -> FeaturesFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_settings WHERE company_id=$1 AND enabled=true)",
            )
            .bind(actor.company_id.as_str())
            .fetch_one(&mut *self.connection)
            .await
            .map_err(FeaturesError::from)
        })
    }

    fn editor<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
    ) -> FeaturesFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_members WHERE item_id=$1 AND user_id=$2 AND access='edit')",
            )
            .bind(item_id)
            .bind(actor.user_id.as_str())
            .fetch_one(&mut *self.connection)
            .await
            .map_err(FeaturesError::from)
        })
    }

    fn guard_changes<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        item_id: &'a str,
        expected_version: i64,
        edit: bool,
    ) -> FeaturesFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('legal-files',0))")
                .execute(&mut *self.connection)
                .await?;
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
                .bind(format!("legal:{}", actor.company_id.as_str()))
                .execute(&mut *self.connection)
                .await?;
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

    fn person_eligible<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        user_id: &'a str,
        branch_id: Option<&'a str>,
        department_id: Option<&'a str>,
    ) -> FeaturesFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query_scalar::<_, Option<bool>>("SELECT legal_person_eligible($1,$2,$3,$4,NULL)")
                .bind(actor.company_id.as_str())
                .bind(user_id)
                .bind(branch_id)
                .bind(department_id)
                .fetch_one(&mut *self.connection)
                .await
                .map(|value| value.unwrap_or(false))
                .map_err(FeaturesError::from)
        })
    }

    fn owner_membership<'a>(
        &'a mut self,
        item_id: &'a str,
        owner_id: &'a str,
    ) -> FeaturesFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_members WHERE item_id=$1 AND user_id=$2)",
            )
            .bind(item_id)
            .bind(owner_id)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(FeaturesError::from)
        })
    }

    fn attached_document<'a>(
        &'a mut self,
        document_id: &'a str,
        item_id: &'a str,
    ) -> FeaturesFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_documents WHERE id=$1 AND item_id=$2)",
            )
            .bind(document_id)
            .bind(item_id)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(FeaturesError::from)
        })
    }

    fn feature_row<'a>(
        &'a mut self,
        category: &'a str,
        feature_id: &'a str,
        item_id: &'a str,
    ) -> FeaturesFuture<'a, Option<FeatureRow>> {
        Box::pin(async move {
            self.ready().await?;
            let table = category_table(category)?;
            let sql = format!(
                "SELECT id,title,owner_id,due_date,state,version::bigint version,data,created_by,updated_by \
                 FROM {table} WHERE id=$1 AND item_id=$2"
            );
            let row = sqlx::query(AssertSqlSafe(sql.as_str()))
                .bind(feature_id)
                .bind(item_id)
                .fetch_optional(&mut *self.connection)
                .await?;
            let Some(row) = row else { return Ok(None) };
            Ok(Some(FeatureRow {
                id: row.try_get("id")?,
                title: row.try_get("title")?,
                owner_id: row.try_get("owner_id")?,
                due_date: row.try_get("due_date")?,
                state: row.try_get("state")?,
                version: row.try_get("version")?,
                data: feature_data(row.try_get("data")?),
                created_by: row.try_get("created_by")?,
                updated_by: row.try_get("updated_by")?,
            }))
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn create_feature<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        category: &'a str,
        id: &'a str,
        item_id: &'a str,
        title: &'a str,
        owner_id: &'a str,
        due_date: Option<&'a str>,
        state: &'a str,
        data_json: &'a str,
        now: i64,
    ) -> FeaturesFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let table = category_table(category)?;
            let sql = format!(
                "INSERT INTO {table}(id,item_id,category,title,owner_id,due_date,state,version,data,created_by,updated_by,updated_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,1,$8::jsonb,$9,$10,$11)"
            );
            sqlx::query(AssertSqlSafe(sql.as_str()))
                .bind(id)
                .bind(item_id)
                .bind(category)
                .bind(title)
                .bind(owner_id)
                .bind(due_date)
                .bind(state)
                .bind(data_json)
                .bind(actor.user_id.as_str())
                .bind(actor.user_id.as_str())
                .bind(now)
                .execute(&mut *self.connection)
                .await?;
            Ok(())
        })
    }

    fn conflict_cleared<'a>(&'a mut self, item_id: &'a str) -> FeaturesFuture<'a, bool> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS(SELECT 1 FROM legal_counsel_entries WHERE item_id=$1 \
                 AND data->>'entryType'='conflict' AND state IN ('approved','closed'))",
            )
            .bind(item_id)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(FeaturesError::from)
        })
    }

    fn approved_fees<'a>(
        &'a mut self,
        item_id: &'a str,
        exclude_feature_id: &'a str,
    ) -> FeaturesFuture<'a, i64> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query_scalar::<_, i64>(
                "SELECT coalesce(sum(coalesce(nullif(data->>'amount',''),'0')::bigint),0)::bigint \
                 FROM legal_counsel_entries WHERE item_id=$1 AND id<>$2 \
                 AND state IN ('approved','billed','closed') \
                 AND data->>'entryType' IN ('fee','invoice')",
            )
            .bind(item_id)
            .bind(exclude_feature_id)
            .fetch_one(&mut *self.connection)
            .await
            .map_err(FeaturesError::from)
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn update_feature<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        category: &'a str,
        id: &'a str,
        version: i64,
        state: &'a str,
        data_json: &'a str,
        now: i64,
    ) -> FeaturesFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            let table = category_table(category)?;
            let sql = format!(
                "UPDATE {table} SET state=$1,data=$2::jsonb,version=version+1,updated_by=$3,updated_at=$4 \
                 WHERE id=$5 AND version=$6"
            );
            let updated = sqlx::query(AssertSqlSafe(sql.as_str()))
                .bind(state)
                .bind(data_json)
                .bind(actor.user_id.as_str())
                .bind(now)
                .bind(id)
                .bind(i32::try_from(version).unwrap_or(i32::MAX))
                .execute(&mut *self.connection)
                .await?
                .rows_affected();
            if updated != 1 {
                return Err(conflict(
                    "LEGAL_VERSION_CONFLICT",
                    "Workflow changed. Refresh before saving.",
                )
                .into());
            }
            Ok(())
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn record_feature_history<'a>(
        &'a mut self,
        actor: &'a LegalAuxiliaryActor,
        identifier: &'a str,
        item_id: &'a str,
        feature_id: &'a str,
        category: &'a str,
        version: i64,
        snapshot_json: &'a str,
        reason: &'a str,
        now: i64,
    ) -> FeaturesFuture<'a, ()> {
        Box::pin(async move {
            self.ready().await?;
            sqlx::query(
                "INSERT INTO legal_feature_history(id,item_id,feature_id,category,version,snapshot,actor_id,reason,created_at) \
                 VALUES($1,$2,$3,$4,$5,$6::jsonb,$7,$8,$9)",
            )
            .bind(identifier)
            .bind(item_id)
            .bind(feature_id)
            .bind(category)
            .bind(i32::try_from(version).unwrap_or(i32::MAX))
            .bind(snapshot_json)
            .bind(actor.user_id.as_str())
            .bind(reason)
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
        note: &'a str,
        result: Value,
        now: i64,
    ) -> FeaturesFuture<'a, Value> {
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
pub async fn execute_features(
    pool: &DatabasePool,
    actor: &LegalAuxiliaryActor,
    key: &CommandKey,
    request_hash: &str,
    raw: &Value,
    now: i64,
) -> Result<Value, FeaturesError> {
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
                let mut ports = PgLegalFeatures::new(connection);
                let mut identifiers = CommandIdentifiers {
                    seed: format!("{}:{now}", key.as_str()),
                    counter: 0,
                };
                execute_feature_command(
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
        RecordId::new(format!("legal-feature-{}", &digest[..40]))
            .unwrap_or_else(|_| unreachable!("derived identifier is valid"))
    }
}

/// Capture-free construction helper for composition. The connection must
/// already be inside the caller's serializable Legal/Holding transaction.
pub fn legal_features(connection: &mut PgConnection) -> PgLegalFeatures<'_> {
    PgLegalFeatures::new(connection)
}

/// Map an owner error for the transport.
pub fn legal_features_business_error(error: FeaturesError) -> BusinessError {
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
