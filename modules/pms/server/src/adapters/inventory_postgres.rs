//! PostgreSQL adapter for the native PMS inventory configuration
//! commands.
//!
//! Only PMS-owned rows are read or written here: `pms_properties`,
//! `pms_records` and the shared `command_receipts`, `audit_events` and
//! `outbox_events` records. The caller owns the serializable
//! transaction; this adapter never commits or retries on its own.
use crate::adapters::room_board::record_row;
use crate::application::inventory::PmsInventoryRepository;
use crate::application::room_board::PmsBoardFuture;
use crate::domain::inventory::{
    PmsInventoryActor, PmsInventoryCommand, PmsInventoryFacts, PmsInventoryInput,
    PmsInventoryOperation, PmsInventoryPlan, PmsInventoryResult, record_invalid,
};
use crate::domain::room_board::{PmsPropertyRow, PmsRecord, not_found};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row, postgres::PgRow};

type Error = PgTransactionError<BusinessError>;

#[derive(Clone, Debug)]
struct LoadedCommand {
    operation: PmsInventoryOperation,
    property_id: String,
    expected_version: i64,
    /// Write-target record id, when the command names one.
    record_id: Option<String>,
}

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

fn version_conflict() -> BusinessError {
    conflict(
        "PMS_VERSION_CONFLICT",
        "Hotel data changed. Load the latest version and review again.",
    )
}

fn idempotency_conflict() -> BusinessError {
    conflict(
        "IDEMPOTENCY_CONFLICT",
        "This command key belongs to a different request.",
    )
}

fn unavailable(message: &'static str) -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PMS_INVENTORY_RECORD_INVALID",
        message,
    )
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("PMS_INVENTORY_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("PMS_INVENTORY_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Take the reviewed PMS pre-snapshot fence before the first owner read.
pub async fn lock_inventory_sources(c: &mut PgConnection) -> Result<(), Error> {
    serializable(c).await?;
    sqlx::query(
        "LOCK TABLE pms_properties,pms_records,pms_sources IN SHARE ROW EXCLUSIVE MODE NOWAIT",
    )
    .execute(&mut *c)
    .await
    .map_err(PersistenceError::pre_snapshot_lock_conflict)?;
    Ok(())
}

fn property_row(row: &PgRow) -> Result<PmsPropertyRow, Error> {
    Ok(PmsPropertyRow {
        id: row.try_get("id")?,
        company_id: row.try_get("company_id")?,
        branch_id: row.try_get("branch_id")?,
        name: row.try_get("name")?,
        business_date: row.try_get("business_date")?,
        state: row.try_get("state")?,
        config_json: row.try_get("config_json")?,
        version: row.try_get("version")?,
    })
}

async fn property(
    c: &mut PgConnection,
    actor: &PmsInventoryActor,
    property_id: &str,
) -> Result<PmsPropertyRow, Error> {
    let row = sqlx::query(
        "SELECT id,company_id,branch_id,name,business_date,state,config_json,version \
         FROM pms_properties WHERE id=$1 AND company_id=$2 \
         AND ($3::text IS NULL OR branch_id=$3) FOR UPDATE",
    )
    .bind(property_id)
    .bind(&actor.board.company_id)
    .bind(actor.board.branch_id.as_deref())
    .fetch_optional(&mut *c)
    .await?
    .ok_or_else(|| Error::from(not_found()))?;
    property_row(&row)
}

async fn required_record(
    c: &mut PgConnection,
    property_id: &str,
    id: &str,
    kind: &str,
) -> Result<PmsRecord, Error> {
    let row = sqlx::query(
        "SELECT id,kind,version,updated_at,data_json FROM pms_records \
         WHERE property_id=$1 AND id=$2 AND kind=$3 FOR UPDATE",
    )
    .bind(property_id)
    .bind(id)
    .bind(kind)
    .fetch_optional(&mut *c)
    .await?;
    let row = row.ok_or_else(|| Error::from(crate::domain::room_board::record_not_found()))?;
    record_row(&row)
}

fn record_json(record: &PmsRecord) -> Result<String, Error> {
    serde_json::to_string(&record.data).map_err(|_| {
        Error::from(unavailable(
            "The inventory record could not be written safely.",
        ))
    })
}

async fn update_record(
    c: &mut PgConnection,
    property_id: &str,
    record: &PmsRecord,
) -> Result<(), Error> {
    if record.version < 2 {
        return Err(Error::from(record_invalid()));
    }
    let data = record_json(record)?;
    let changed = sqlx::query(
        "UPDATE pms_records SET data_json=$1,version=$2,updated_at=$3 \
         WHERE property_id=$4 AND id=$5 AND kind=$6 AND version=$7",
    )
    .bind(data)
    .bind(record.version)
    .bind(record.updated_at)
    .bind(property_id)
    .bind(&record.id)
    .bind(&record.kind)
    .bind(record.version - 1)
    .execute(&mut *c)
    .await?
    .rows_affected();
    if changed != 1 {
        return Err(Error::from(version_conflict()));
    }
    Ok(())
}

async fn insert_record(
    c: &mut PgConnection,
    property_id: &str,
    record: &PmsRecord,
) -> Result<(), Error> {
    if record.version != 1 {
        return Err(Error::from(record_invalid()));
    }
    let data = record_json(record)?;
    let changed = sqlx::query(
        "INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at) \
         VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(id) DO NOTHING",
    )
    .bind(&record.id)
    .bind(property_id)
    .bind(&record.kind)
    .bind(data)
    .bind(record.version)
    .bind(record.updated_at)
    .execute(&mut *c)
    .await?
    .rows_affected();
    if changed != 1 {
        return Err(Error::from(version_conflict()));
    }
    Ok(())
}

async fn update_property(
    c: &mut PgConnection,
    actor: &PmsInventoryActor,
    property_id: &str,
    expected_version: i64,
    version: i64,
    now: i64,
) -> Result<(), Error> {
    if version != expected_version + 1 {
        return Err(Error::from(version_conflict()));
    }
    let changed = sqlx::query(
        "UPDATE pms_properties SET version=$1,updated_at=$2 \
         WHERE id=$3 AND company_id=$4 AND version=$5",
    )
    .bind(version)
    .bind(now)
    .bind(property_id)
    .bind(&actor.board.company_id)
    .bind(expected_version)
    .execute(&mut *c)
    .await?
    .rows_affected();
    if changed != 1 {
        return Err(Error::from(version_conflict()));
    }
    Ok(())
}

fn authority_json(actor: &PmsInventoryActor) -> String {
    json!({
        "companyId": actor.board.company_id,
        "branchId": actor.board.branch_id,
        "departmentId": actor.board.department_id,
        "userId": actor.board.user_id,
        "assignmentId": actor.assignment_id,
        "role": actor.role,
        "revision": actor.revision,
        "assignmentVersion": actor.assignment_version,
    })
    .to_string()
}

async fn insert_receipt(
    c: &mut PgConnection,
    actor: &PmsInventoryActor,
    key: &CommandKey,
    request_hash: &str,
    operation: PmsInventoryOperation,
    result: &PmsInventoryResult,
    now: i64,
) -> Result<(), Error> {
    let raw = serde_json::to_string(result)
        .map_err(|_| Error::from(unavailable("The inventory result could not be retained.")))?;
    let changed = sqlx::query(
        "INSERT INTO command_receipts\
         (command_id,operation,actor_id,request_hash,record_id,result_json,created_at,\
         authority_json) VALUES($1,$2,$3,$4,$5,$6,$7,$8) \
         ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key.as_str())
    .bind(operation.receipt_operation())
    .bind(&actor.board.user_id)
    .bind(request_hash)
    .bind(&result.property_id)
    .bind(raw)
    .bind(now)
    .bind(authority_json(actor))
    .execute(&mut *c)
    .await?
    .rows_affected();
    if changed != 1 {
        return Err(Error::from(idempotency_conflict()));
    }
    Ok(())
}

/// Reject a plan whose written rows do not match the operation the load
/// read. Adapter guard only, not an authorization decision.
fn shape_ok(loaded: &LoadedCommand, plan: &PmsInventoryPlan) -> bool {
    let aggregate = loaded.operation.aggregate();
    let creates = plan.new_record.as_ref().is_some_and(|record| {
        record.version == 1 && record.kind == aggregate && record.id == plan.result.id
    });
    let updates = plan.record.as_ref().is_some_and(|record| {
        record.version >= 2
            && record.kind == aggregate
            && loaded.record_id.as_deref() == Some(record.id.as_str())
            && plan.result.id == record.id
    });
    match loaded.operation {
        PmsInventoryOperation::RateSave if loaded.record_id.is_none() => {
            creates && plan.record.is_none()
        }
        PmsInventoryOperation::RateSave | PmsInventoryOperation::RateCalendar => {
            updates && plan.new_record.is_none()
        }
        PmsInventoryOperation::ItemSave if loaded.record_id.is_none() => {
            creates && plan.record.is_none()
        }
        PmsInventoryOperation::ItemSave => updates && plan.new_record.is_none(),
    }
}

/// Written record id a plan stores (audit/outbox aggregate identity).
fn written_record_id(plan: &PmsInventoryPlan) -> Option<&str> {
    match (&plan.new_record, &plan.record) {
        (Some(record), None) => Some(&record.id),
        (None, Some(record)) => Some(&record.id),
        _ => None,
    }
}

async fn insert_audit(
    c: &mut PgConnection,
    actor: &PmsInventoryActor,
    key: &CommandKey,
    operation: PmsInventoryOperation,
    plan: &PmsInventoryPlan,
    record_id: &str,
    now: i64,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO audit_events\
         (id,command_id,actor_id,assignment_id,action,record_type,record_id,\
         record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,$10)",
    )
    .bind(format!("pms-inventory-audit-{}", key.as_str()))
    .bind(key.as_str())
    .bind(&actor.board.user_id)
    .bind(&actor.assignment_id)
    .bind(operation.receipt_operation())
    .bind(operation.aggregate())
    .bind(record_id)
    .bind(plan.property_version)
    .bind(now)
    .bind(authority_json(actor))
    .execute(&mut *c)
    .await?;
    Ok(())
}

async fn insert_outbox(
    c: &mut PgConnection,
    actor: &PmsInventoryActor,
    key: &CommandKey,
    operation: PmsInventoryOperation,
    plan: &PmsInventoryPlan,
    record_id: &str,
    now: i64,
) -> Result<(), Error> {
    let authority: Value = serde_json::from_str(&authority_json(actor)).unwrap_or(Value::Null);
    let mut payload = serde_json::Map::new();
    payload.insert("authority".into(), authority);
    payload.insert("operation".into(), json!(operation.receipt_operation()));
    payload.insert("id".into(), json!(plan.result.id));
    match operation.aggregate() {
        "rate" => {
            payload.insert("rateId".into(), json!(record_id));
        }
        _ => {
            payload.insert("itemId".into(), json!(record_id));
        }
    }
    payload.insert("propertyId".into(), json!(plan.result.property_id));
    payload.insert("version".into(), json!(plan.property_version));
    let payload = Value::Object(payload).to_string();
    sqlx::query(
        "INSERT INTO outbox_events\
         (id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,\
         payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(format!("pms-inventory-outbox-{}", key.as_str()))
    .bind(key.as_str())
    .bind(operation.receipt_operation())
    .bind(operation.aggregate())
    .bind(record_id)
    .bind(plan.property_version)
    .bind(payload)
    .bind(now)
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// SQL repository bound to the caller's retained serializable unit.
pub struct PgPmsInventoryRepository<'a> {
    connection: &'a mut PgConnection,
    loaded: Option<LoadedCommand>,
}

impl<'a> PgPmsInventoryRepository<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self {
            connection,
            loaded: None,
        }
    }
}

impl PmsInventoryRepository for PgPmsInventoryRepository<'_> {
    type Error = Error;

    fn replay<'a>(
        &'a mut self,
        key: &'a CommandKey,
        request_hash: &'a str,
        command: &'a PmsInventoryCommand,
    ) -> PmsBoardFuture<'a, Option<PmsInventoryResult>, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let row = sqlx::query(
                "SELECT operation,request_hash,record_id,result_json \
                 FROM command_receipts WHERE command_id=$1 FOR UPDATE",
            )
            .bind(key.as_str())
            .fetch_optional(&mut *self.connection)
            .await?;
            let Some(row) = row else {
                return Ok(None);
            };
            let operation: String = row.try_get("operation")?;
            let stored_hash: String = row.try_get("request_hash")?;
            let record_id: String = row.try_get("record_id")?;
            if operation != command.operation().receipt_operation()
                || stored_hash != request_hash
                || record_id != command.property_id
            {
                return Err(Error::from(idempotency_conflict()));
            }
            let raw: Option<String> = row.try_get("result_json")?;
            let result = raw
                .and_then(|value| serde_json::from_str::<PmsInventoryResult>(&value).ok())
                .ok_or_else(|| {
                    Error::from(conflict(
                        "IDEMPOTENCY_CONFLICT",
                        "The retained result is unavailable.",
                    ))
                })?;
            Ok(Some(result))
        })
    }

    fn load<'a>(
        &'a mut self,
        actor: &'a PmsInventoryActor,
        command: &'a PmsInventoryCommand,
    ) -> PmsBoardFuture<'a, PmsInventoryFacts, Self::Error> {
        Box::pin(async move {
            lock_inventory_sources(self.connection).await?;
            self.loaded = None;
            let property = property(self.connection, actor, &command.property_id).await?;
            let operation = command.operation();
            let mut facts = PmsInventoryFacts::empty(property.clone());
            let record_id = command.input.target_id().map(str::to_owned);
            match &command.input {
                PmsInventoryInput::RateSave(input) => {
                    facts.room_type = Some(
                        required_record(self.connection, &property.id, &input.type_id, "room_type")
                            .await?,
                    );
                    if let Some(rate_id) = &input.id {
                        facts.rate = Some(
                            required_record(self.connection, &property.id, rate_id, "rate").await?,
                        );
                    }
                }
                PmsInventoryInput::RateCalendar(input) => {
                    facts.rate = Some(
                        required_record(self.connection, &property.id, &input.id, "rate").await?,
                    );
                }
                PmsInventoryInput::ItemSave(input) => {
                    if let Some(item_id) = &input.id {
                        facts.item = Some(
                            required_record(self.connection, &property.id, item_id, "item").await?,
                        );
                    }
                }
            }
            self.loaded = Some(LoadedCommand {
                operation,
                property_id: property.id.clone(),
                expected_version: property.version,
                record_id,
            });
            Ok(facts)
        })
    }

    fn commit<'a>(
        &'a mut self,
        actor: &'a PmsInventoryActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        plan: PmsInventoryPlan,
        now: i64,
    ) -> PmsBoardFuture<'a, PmsInventoryResult, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let loaded = self
                .loaded
                .take()
                .ok_or_else(|| Error::from(PersistenceError::new("PMS_INVENTORY_LOAD_REQUIRED")))?;
            let record_id = written_record_id(&plan).map(str::to_owned);
            if plan.result.property_id != loaded.property_id
                || plan.result.version != loaded.expected_version + 1
                || plan.property_version != loaded.expected_version + 1
                || record_id.is_none()
                || !shape_ok(&loaded, &plan)
            {
                return Err(Error::from(conflict(
                    "PMS_INVENTORY_RESULT_INVALID",
                    "The inventory command result is unavailable.",
                )));
            }
            let record_id = record_id.unwrap_or_default();
            insert_receipt(
                self.connection,
                actor,
                key,
                request_hash,
                loaded.operation,
                &plan.result,
                now,
            )
            .await?;
            let property_id = plan.result.property_id.clone();
            if let Some(record) = &plan.new_record {
                insert_record(self.connection, &property_id, record).await?;
            }
            if let Some(record) = &plan.record {
                update_record(self.connection, &property_id, record).await?;
            }
            update_property(
                self.connection,
                actor,
                &property_id,
                loaded.expected_version,
                plan.property_version,
                now,
            )
            .await?;
            insert_audit(
                self.connection,
                actor,
                key,
                loaded.operation,
                &plan,
                &record_id,
                now,
            )
            .await?;
            insert_outbox(
                self.connection,
                actor,
                key,
                loaded.operation,
                &plan,
                &record_id,
                now,
            )
            .await?;
            Ok(plan.result)
        })
    }
}
