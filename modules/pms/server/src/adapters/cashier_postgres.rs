//! PostgreSQL adapter for the native PMS staff-receipt cashier commands.
//!
//! Only PMS-owned rows are read or written here: `pms_properties`,
//! `pms_records`, `pms_sources` and the shared `command_receipts`,
//! `audit_events` and `outbox_events` records. Finance journals, payments
//! and documents are posted by composition from the plan's declarative
//! effects on this same unit; they never enter this adapter. The caller
//! owns the serializable transaction; this adapter never commits or
//! retries on its own.
use crate::adapters::room_board::record_row;
use crate::application::cashier::PmsCashierRepository;
use crate::application::room_board::PmsBoardFuture;
use crate::domain::cashier::{
    read_limit, record_invalid, PmsCashierActor, PmsCashierCommand, PmsCashierFacts,
    PmsCashierMethod, PmsCashierOperation, PmsCashierPlan, PmsCashierResult, MAX_ENTRIES,
    MAX_REFUNDS,
};
use crate::domain::room_board::{not_found, record_not_found, PmsPropertyRow, PmsRecord};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{json, Value};
use sqlx::{postgres::PgRow, Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// Command facts retained from [`PmsCashierRepository::load`] for the
/// matching [`PmsCashierRepository::commit`].
#[derive(Clone, Debug)]
struct LoadedCommand {
    operation: PmsCashierOperation,
    property_id: String,
    expected_version: i64,
    account_id: String,
    shift_id: String,
    method: PmsCashierMethod,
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
        "PMS_CASHIER_RECORD_INVALID",
        message,
    )
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("PMS_CASHIER_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("PMS_CASHIER_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Take the reviewed PMS pre-snapshot fence before the first owner read.
/// Same table set as `lock_guest_account_sources`: the cashier writes are
/// `pms_records`/`pms_properties` rows of the same owner tables.
pub async fn lock_cashier_sources(c: &mut PgConnection) -> Result<(), Error> {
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
    actor: &PmsCashierActor,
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

async fn read_record(
    c: &mut PgConnection,
    property_id: &str,
    id: &str,
    kind: &'static str,
) -> Result<Option<PmsRecord>, Error> {
    let row = sqlx::query(
        "SELECT id,kind,version,updated_at,data_json FROM pms_records \
         WHERE property_id=$1 AND id=$2 AND kind=$3 FOR UPDATE",
    )
    .bind(property_id)
    .bind(id)
    .bind(kind)
    .fetch_optional(&mut *c)
    .await?;
    row.as_ref().map(record_row).transpose()
}

async fn required_record(
    c: &mut PgConnection,
    property_id: &str,
    id: &str,
    kind: &'static str,
) -> Result<PmsRecord, Error> {
    read_record(c, property_id, id, kind)
        .await?
        .ok_or_else(|| Error::from(record_not_found()))
}

fn record_text<'a>(record: &'a PmsRecord, key: &'static str) -> &'a str {
    record
        .data
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// Complete bounded entry history of one account (funding allocation input).
async fn account_entries(
    c: &mut PgConnection,
    property_id: &str,
    account_id: &str,
) -> Result<Vec<PmsRecord>, Error> {
    let rows = sqlx::query(
        "SELECT id,kind,version,updated_at,data_json FROM pms_records \
         WHERE property_id=$1 AND kind='entry' \
         AND data_json::jsonb->>'guestAccountId'=$2 \
         ORDER BY id LIMIT $3",
    )
    .bind(property_id)
    .bind(account_id)
    .bind(MAX_ENTRIES as i64 + 1)
    .fetch_all(&mut *c)
    .await?;
    if rows.len() > MAX_ENTRIES {
        return Err(Error::from(read_limit(
            "The guest account has more receipt facts than this command can read.",
        )));
    }
    rows.iter().map(record_row).collect()
}

/// Every bounded refund record of one account, any state.
async fn account_refunds(
    c: &mut PgConnection,
    property_id: &str,
    account_id: &str,
) -> Result<Vec<PmsRecord>, Error> {
    let rows = sqlx::query(
        "SELECT id,kind,version,updated_at,data_json FROM pms_records \
         WHERE property_id=$1 AND kind='refund' \
         AND data_json::jsonb->>'guestAccountId'=$2 \
         ORDER BY id LIMIT $3",
    )
    .bind(property_id)
    .bind(account_id)
    .bind(MAX_REFUNDS as i64 + 1)
    .fetch_all(&mut *c)
    .await?;
    if rows.len() > MAX_REFUNDS {
        return Err(Error::from(read_limit(
            "The guest account has more receipt facts than this command can read.",
        )));
    }
    rows.iter().map(record_row).collect()
}

fn record_json(record: &PmsRecord) -> Result<String, Error> {
    serde_json::to_string(&record.data).map_err(|_| {
        Error::from(unavailable(
            "The cashier record could not be written safely.",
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
    actor: &PmsCashierActor,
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

fn authority_json(actor: &PmsCashierActor) -> String {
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
    actor: &PmsCashierActor,
    key: &CommandKey,
    request_hash: &str,
    operation: PmsCashierOperation,
    result: &PmsCashierResult,
    now: i64,
) -> Result<(), Error> {
    let raw = serde_json::to_string(result)
        .map_err(|_| Error::from(unavailable("The cashier result could not be retained.")))?;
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

/// Reject a plan whose written rows do not match the operation the load read.
fn shape_ok(loaded: &LoadedCommand, plan: &PmsCashierPlan) -> bool {
    let updates = |id: &str, record: Option<&PmsRecord>| {
        record.is_some_and(|record| record.version >= 2 && record.id == id)
    };
    let entry = match plan.new_entry.as_ref() {
        Some(entry) => {
            entry.version == 1
                && entry.id == plan.result.id
                && record_text(entry, "guestAccountId") == loaded.account_id
                && record_text(entry, "shiftId") == loaded.shift_id
                && record_text(entry, "method") == loaded.method.as_str()
                && record_text(entry, "kind")
                    == match loaded.operation {
                        PmsCashierOperation::Receive => "payment",
                        PmsCashierOperation::Deposit => "deposit",
                    }
        }
        None => false,
    };
    let allocation = match (loaded.operation, plan.new_allocation_entry.as_ref()) {
        (PmsCashierOperation::Receive, None) => true,
        (PmsCashierOperation::Receive, Some(entry)) => {
            entry.version == 1
                && entry.id != plan.result.id
                && record_text(entry, "guestAccountId") == loaded.account_id
                && record_text(entry, "kind") == "allocation"
        }
        (PmsCashierOperation::Deposit, None) => true,
        (PmsCashierOperation::Deposit, Some(_)) => false,
    };
    let shift = if loaded.method == PmsCashierMethod::Cash {
        updates(&loaded.shift_id, plan.shift.as_ref())
    } else {
        plan.shift.is_none()
    };
    entry
        && allocation
        && shift
        && updates(&plan.result.account_id, plan.account.as_ref())
        && plan.result.account_id == loaded.account_id
}

async fn insert_audit(
    c: &mut PgConnection,
    actor: &PmsCashierActor,
    key: &CommandKey,
    operation: PmsCashierOperation,
    plan: &PmsCashierPlan,
    now: i64,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO audit_events\
         (id,command_id,actor_id,assignment_id,action,record_type,record_id,\
         record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,$10)",
    )
    .bind(format!("pms-cashier-audit-{}", key.as_str()))
    .bind(key.as_str())
    .bind(&actor.board.user_id)
    .bind(&actor.assignment_id)
    .bind(operation.receipt_operation())
    .bind(operation.aggregate())
    .bind(&plan.result.id)
    .bind(plan.property_version)
    .bind(now)
    .bind(authority_json(actor))
    .execute(&mut *c)
    .await?;
    Ok(())
}

async fn insert_outbox(
    c: &mut PgConnection,
    actor: &PmsCashierActor,
    key: &CommandKey,
    operation: PmsCashierOperation,
    plan: &PmsCashierPlan,
    now: i64,
) -> Result<(), Error> {
    let authority: Value = serde_json::from_str(&authority_json(actor)).unwrap_or(Value::Null);
    let payload = json!({
        "authority": authority,
        "operation": operation.receipt_operation(),
        "id": plan.result.id,
        "accountId": plan.result.account_id,
        "entryId": plan.result.id,
        "propertyId": plan.result.property_id,
        "due": plan.result.due,
        "advance": plan.result.advance,
        "deposit": plan.result.deposit,
        "version": plan.property_version,
    })
    .to_string();
    sqlx::query(
        "INSERT INTO outbox_events\
         (id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,\
         payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(format!("pms-cashier-outbox-{}", key.as_str()))
    .bind(key.as_str())
    .bind(operation.receipt_operation())
    .bind(operation.aggregate())
    .bind(&plan.result.id)
    .bind(plan.property_version)
    .bind(payload)
    .bind(now)
    .execute(&mut *c)
    .await?;
    Ok(())
}

/// SQL repository bound to the caller's retained serializable unit.
pub struct PgPmsCashierRepository<'a> {
    connection: &'a mut PgConnection,
    loaded: Option<LoadedCommand>,
}

impl<'a> PgPmsCashierRepository<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self {
            connection,
            loaded: None,
        }
    }
}

impl PmsCashierRepository for PgPmsCashierRepository<'_> {
    type Error = Error;

    fn replay<'a>(
        &'a mut self,
        key: &'a CommandKey,
        request_hash: &'a str,
        command: &'a PmsCashierCommand,
    ) -> PmsBoardFuture<'a, Option<PmsCashierResult>, Self::Error> {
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
                .and_then(|value| serde_json::from_str::<PmsCashierResult>(&value).ok())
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
        actor: &'a PmsCashierActor,
        command: &'a PmsCashierCommand,
    ) -> PmsBoardFuture<'a, PmsCashierFacts, Self::Error> {
        Box::pin(async move {
            lock_cashier_sources(self.connection).await?;
            self.loaded = None;
            let property = property(self.connection, actor, &command.property_id).await?;
            let input = &command.input;
            let mut facts = PmsCashierFacts::empty(property.clone());
            facts.account = Some(
                required_record(
                    self.connection,
                    &property.id,
                    &input.guest_account_id,
                    "guest_account",
                )
                .await?,
            );
            facts.shift = Some(
                required_record(self.connection, &property.id, &input.shift_id, "shift").await?,
            );
            facts.entries =
                account_entries(self.connection, &property.id, &input.guest_account_id).await?;
            facts.refunds =
                account_refunds(self.connection, &property.id, &input.guest_account_id).await?;
            self.loaded = Some(LoadedCommand {
                operation: command.operation(),
                property_id: property.id.clone(),
                expected_version: property.version,
                account_id: input.guest_account_id.clone(),
                shift_id: input.shift_id.clone(),
                method: input.method,
            });
            Ok(facts)
        })
    }

    fn commit<'a>(
        &'a mut self,
        actor: &'a PmsCashierActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        plan: PmsCashierPlan,
        now: i64,
    ) -> PmsBoardFuture<'a, PmsCashierResult, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let loaded = self
                .loaded
                .take()
                .ok_or_else(|| Error::from(PersistenceError::new("PMS_CASHIER_LOAD_REQUIRED")))?;
            if plan.result.property_id != loaded.property_id
                || plan.result.version != loaded.expected_version + 1
                || plan.property_version != loaded.expected_version + 1
                || plan.result.account_id != loaded.account_id
                || !shape_ok(&loaded, &plan)
            {
                return Err(Error::from(conflict(
                    "PMS_CASHIER_RESULT_INVALID",
                    "The cashier command result is unavailable.",
                )));
            }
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
            if let Some(entry) = &plan.new_entry {
                insert_record(self.connection, &property_id, entry).await?;
            }
            if let Some(entry) = &plan.new_allocation_entry {
                insert_record(self.connection, &property_id, entry).await?;
            }
            if let Some(account) = &plan.account {
                update_record(self.connection, &property_id, account).await?;
            }
            if let Some(shift) = &plan.shift {
                update_record(self.connection, &property_id, shift).await?;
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
            insert_audit(self.connection, actor, key, loaded.operation, &plan, now).await?;
            insert_outbox(self.connection, actor, key, loaded.operation, &plan, now).await?;
            Ok(plan.result)
        })
    }
}
