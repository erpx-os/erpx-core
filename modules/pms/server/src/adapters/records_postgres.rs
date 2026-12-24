//! PostgreSQL adapter for the native PMS stock-record and lost-property
//! commands.
//!
//! Only PMS-owned rows are read or written here: `pms_properties`,
//! `pms_records`, `pms_sources` and the shared `command_receipts`,
//! `audit_events` and `outbox_events` records. The caller owns the
//! serializable transaction; this adapter never commits or retries on
//! its own. Stock effects travel on the outbox payload for the
//! composition stock port.
use crate::adapters::room_board::record_row;
use crate::application::records::PmsRecordsRepository;
use crate::application::room_board::PmsBoardFuture;
use crate::domain::records::{
    MAX_REFUNDS, PmsLinenPool, PmsRecordsActor, PmsRecordsCommand, PmsRecordsFacts,
    PmsRecordsInput, PmsRecordsOperation, PmsRecordsPlan, PmsRecordsResult, PmsStockEffect,
    movement_id, read_limit, record_invalid,
};
use crate::domain::room_board::{PmsPropertyRow, PmsRecord, not_found, record_not_found};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde_json::{Value, json};
use sqlx::{Connection, PgConnection, Row, postgres::PgRow};

type Error = PgTransactionError<BusinessError>;

#[derive(Clone, Debug)]
struct LoadedCommand {
    operation: PmsRecordsOperation,
    property_id: String,
    company_id: String,
    branch_id: String,
    expected_version: i64,
    item_id: Option<String>,
    lost_id: Option<String>,
    account_id: Option<String>,
    linen_pool: Option<PmsLinenPool>,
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
        "PMS_RECORDS_RECORD_INVALID",
        message,
    )
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("PMS_RECORDS_TRANSACTION_REQUIRED").into());
    }
    if sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?
        != "serializable"
    {
        return Err(PersistenceError::new("PMS_RECORDS_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

/// Take the reviewed PMS pre-snapshot fence before the first owner read.
pub async fn lock_records_sources(c: &mut PgConnection) -> Result<(), Error> {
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
    actor: &PmsRecordsActor,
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

/// Existing entry retained for one minibar source key.
async fn source_entry(
    c: &mut PgConnection,
    property_id: &str,
    source_key: &str,
) -> Result<Option<PmsRecord>, Error> {
    let row = sqlx::query(
        "SELECT r.id,r.kind,r.version,r.updated_at,r.data_json FROM pms_sources s \
         JOIN pms_records r ON r.property_id=s.property_id AND r.id=s.record_id \
         WHERE s.property_id=$1 AND s.source_key=$2",
    )
    .bind(property_id)
    .bind(source_key)
    .fetch_optional(&mut *c)
    .await?;
    row.as_ref().map(record_row).transpose()
}

/// Bounded `requested`/`approved` refund facts for one account.
async fn account_refunds(
    c: &mut PgConnection,
    property_id: &str,
    account_id: &str,
) -> Result<Vec<PmsRecord>, Error> {
    let rows = sqlx::query(
        "SELECT id,kind,version,updated_at,data_json FROM pms_records \
         WHERE property_id=$1 AND kind='refund' \
         AND data_json::jsonb->>'guestAccountId'=$2 \
         AND data_json::jsonb->>'state' IN ('requested','approved') \
         ORDER BY id LIMIT $3",
    )
    .bind(property_id)
    .bind(account_id)
    .bind(MAX_REFUNDS as i64 + 1)
    .fetch_all(&mut *c)
    .await?;
    if rows.len() > MAX_REFUNDS {
        return Err(Error::from(read_limit(
            "The guest account has more refund facts than this command can read.",
        )));
    }
    rows.iter().map(record_row).collect()
}

fn record_json(record: &PmsRecord) -> Result<String, Error> {
    serde_json::to_string(&record.data)
        .map_err(|_| Error::from(unavailable("The record could not be written safely.")))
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

fn linen_invalid() -> Error {
    Error::from(conflict(
        "PMS_RECORDS_RESULT_INVALID",
        "The stock or lost-property command result is unavailable.",
    ))
}

fn linen_stock_guard(
    operation: PmsRecordsOperation,
    effect: Option<&PmsStockEffect>,
    item_id: Option<&str>,
    result_id: &str,
    loaded_pool: Option<&PmsLinenPool>,
    plan_pool: Option<&PmsLinenPool>,
) -> Result<Option<PmsStockEffect>, Error> {
    let is_linen = matches!(
        operation,
        PmsRecordsOperation::LinenReceive
            | PmsRecordsOperation::LinenIssue
            | PmsRecordsOperation::LinenReturn
            | PmsRecordsOperation::LinenWash
            | PmsRecordsOperation::LinenClean
            | PmsRecordsOperation::LinenLoss
    );
    if !is_linen {
        return Ok(None);
    }
    let loaded_pool = loaded_pool.ok_or_else(linen_invalid)?;
    let plan_pool = plan_pool.ok_or_else(linen_invalid)?;
    if plan_pool.item_id != loaded_pool.item_id
        || plan_pool.property_id != loaded_pool.property_id
        || plan_pool.legacy_deducted_units != loaded_pool.legacy_deducted_units
        || Some(plan_pool.item_id.as_str()) != item_id
    {
        return Err(linen_invalid());
    }
    match operation {
        PmsRecordsOperation::LinenReceive => {
            if effect.is_some()
                || plan_pool.deducted_units != loaded_pool.deducted_units
                || plan_pool.fresh_units <= loaded_pool.fresh_units
                || plan_pool.version != loaded_pool.version + 1
            {
                return Err(linen_invalid());
            }
            Ok(None)
        }
        PmsRecordsOperation::LinenIssue => {
            let deducted = plan_pool
                .deducted_units
                .checked_sub(loaded_pool.deducted_units)
                .ok_or_else(linen_invalid)?;
            let released = loaded_pool
                .fresh_units
                .checked_sub(plan_pool.fresh_units)
                .ok_or_else(linen_invalid)?;
            if deducted != released {
                return Err(linen_invalid());
            }
            if deducted == 0 {
                if effect.is_some() || plan_pool.version != loaded_pool.version {
                    return Err(linen_invalid());
                }
                return Ok(None);
            }
            let effect = effect.ok_or_else(linen_invalid)?;
            let expected = deducted.checked_mul(1000).ok_or_else(linen_invalid)?;
            if effect.id != result_id
                || effect.description != "linen.issue"
                || effect.quantity_milli != -expected
                || Some(effect.item_id.as_str()) != item_id
                || effect.product_id.is_empty()
                || effect.warehouse_id.is_empty()
                || effect.date.is_empty()
                || plan_pool.version != loaded_pool.version + 1
            {
                return Err(linen_invalid());
            }
            Ok(Some(effect.clone()))
        }
        _ => {
            if effect.is_some() || plan_pool != loaded_pool {
                return Err(linen_invalid());
            }
            Ok(None)
        }
    }
}

fn stock_cost(onhand_quantity: i64, onhand_value: i64, quantity: i64) -> i128 {
    let onhand_quantity = onhand_quantity as i128;
    if quantity as i128 == onhand_quantity {
        onhand_value as i128
    } else {
        (onhand_value as i128 * quantity as i128 + onhand_quantity / 2) / onhand_quantity
    }
}

async fn linen_pool_load(
    c: &mut PgConnection,
    property_id: &str,
    item: &PmsRecord,
) -> Result<Option<PmsLinenPool>, Error> {
    if item.data.get("kind").and_then(Value::as_str) != Some("linen") {
        return Ok(None);
    }
    let counter = |key: &str| {
        item.data
            .get(key)
            .and_then(Value::as_i64)
            .filter(|value| *value >= 0)
            .ok_or_else(|| Error::from(record_invalid()))
    };
    let laundry = counter("laundry")?;
    let legacy = counter("clean")?
        .checked_add(counter("issued")?)
        .and_then(|value| value.checked_add(laundry))
        .ok_or_else(|| Error::from(record_invalid()))?;
    sqlx::query(
        "INSERT INTO pms_linen_pools(item_id,property_id,fresh_units,deducted_units,legacy_deducted_units,version,updated_at) VALUES($1,$2,0,$3,$3,1,0) ON CONFLICT(item_id) DO NOTHING",
    )
    .bind(&item.id)
    .bind(property_id)
    .bind(legacy)
    .execute(&mut *c)
    .await?;
    let row = sqlx::query(
        "SELECT item_id,property_id,fresh_units,deducted_units,legacy_deducted_units,version FROM pms_linen_pools WHERE item_id=$1 AND property_id=$2 FOR UPDATE",
    )
    .bind(&item.id)
    .bind(property_id)
    .fetch_optional(&mut *c)
    .await?
    .ok_or_else(linen_invalid)?;
    Ok(Some(PmsLinenPool {
        item_id: row.try_get("item_id")?,
        property_id: row.try_get("property_id")?,
        fresh_units: row.try_get("fresh_units")?,
        deducted_units: row.try_get("deducted_units")?,
        legacy_deducted_units: row.try_get("legacy_deducted_units")?,
        version: row.try_get("version")?,
    }))
}

async fn apply_linen_pool_and_stock(
    c: &mut PgConnection,
    loaded: &LoadedCommand,
    plan: &PmsRecordsPlan,
    now: i64,
) -> Result<(), Error> {
    let stock = linen_stock_guard(
        loaded.operation,
        plan.stock_effect.as_ref(),
        loaded.item_id.as_deref(),
        &plan.result.id,
        loaded.linen_pool.as_ref(),
        plan.linen_pool.as_ref(),
    )?;
    let is_linen = matches!(
        loaded.operation,
        PmsRecordsOperation::LinenReceive
            | PmsRecordsOperation::LinenIssue
            | PmsRecordsOperation::LinenReturn
            | PmsRecordsOperation::LinenWash
            | PmsRecordsOperation::LinenClean
            | PmsRecordsOperation::LinenLoss
    );
    if !is_linen {
        return Ok(());
    }
    let loaded_pool = loaded.linen_pool.as_ref().ok_or_else(linen_invalid)?;
    let plan_pool = plan.linen_pool.as_ref().ok_or_else(linen_invalid)?;
    if let Some(stock) = &stock {
        if sqlx::query("SELECT id FROM pms_stock_moves WHERE id=$1")
            .bind(&stock.id)
            .fetch_optional(&mut *c)
            .await?
            .is_some()
        {
            return Err(Error::from(conflict(
                "PMS_STOCK_CONFLICT",
                "This stock movement belongs to a different request.",
            )));
        }
    }
    let mut cost = None;
    if let Some(stock) = &stock {
        let quantity = stock
            .quantity_milli
            .checked_neg()
            .ok_or_else(|| Error::from(record_invalid()))?;
        let warehouses = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM commerce_warehouses WHERE id=$1 AND company_id=$2 AND branch_id=$3",
        )
        .bind(&stock.warehouse_id)
        .bind(&loaded.company_id)
        .bind(&loaded.branch_id)
        .fetch_one(&mut *c)
        .await?;
        if warehouses == 0 {
            return Err(Error::from(conflict(
                "PMS_WAREHOUSE_SCOPE",
                "Warehouse is not in this hotel",
            )));
        }
        let row = sqlx::query(
            "SELECT quantity_milli,value_minor FROM commerce_stock WHERE warehouse_id=$1 AND product_id=$2 FOR UPDATE",
        )
        .bind(&stock.warehouse_id)
        .bind(&stock.product_id)
        .fetch_optional(&mut *c)
        .await?;
        let Some(row) = row else {
            return Err(Error::from(conflict(
                "PMS_STOCK_SHORT",
                "Insufficient inventory",
            )));
        };
        let onhand_quantity: i64 = row.try_get("quantity_milli")?;
        let onhand_value: i64 = row.try_get("value_minor")?;
        if onhand_quantity < quantity {
            return Err(Error::from(conflict(
                "PMS_STOCK_SHORT",
                "Insufficient inventory",
            )));
        }
        let backdated = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM inventory_ledger WHERE warehouse_id=$1 AND product_id=$2 AND movement_date>$3",
        )
        .bind(&stock.warehouse_id)
        .bind(&stock.product_id)
        .bind(&stock.date)
        .fetch_one(&mut *c)
        .await?;
        if backdated > 0 {
            return Err(Error::from(conflict(
                "PMS_STOCK_BACKDATED",
                "Movement already exists after this business date",
            )));
        }
        cost = Some(
            i64::try_from(stock_cost(onhand_quantity, onhand_value, quantity))
                .map_err(|_| Error::from(record_invalid()))?,
        );
    }
    if plan_pool != loaded_pool {
        let changed = sqlx::query(
            "UPDATE pms_linen_pools SET fresh_units=$1,deducted_units=$2,version=$3,updated_at=$4 WHERE item_id=$5 AND property_id=$6 AND version=$7 AND fresh_units=$8 AND deducted_units=$9 AND legacy_deducted_units=$10",
        )
        .bind(plan_pool.fresh_units)
        .bind(plan_pool.deducted_units)
        .bind(plan_pool.version)
        .bind(now)
        .bind(&plan_pool.item_id)
        .bind(&plan_pool.property_id)
        .bind(loaded_pool.version)
        .bind(loaded_pool.fresh_units)
        .bind(loaded_pool.deducted_units)
        .bind(loaded_pool.legacy_deducted_units)
        .execute(&mut *c)
        .await?
        .rows_affected();
        if changed != 1 {
            return Err(Error::from(version_conflict()));
        }
    }
    let Some(stock) = stock else {
        return Ok(());
    };
    let cost = cost.ok_or_else(|| Error::from(record_invalid()))?;
    let quantity = stock
        .quantity_milli
        .checked_neg()
        .ok_or_else(|| Error::from(record_invalid()))?;
    let inserted = sqlx::query(
        "INSERT INTO pms_stock_moves(id,property_id,warehouse_id,product_id,quantity_milli,value_minor,movement_date,created_at,source_number) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT(id) DO NOTHING",
    )
    .bind(&stock.id)
    .bind(&loaded.property_id)
    .bind(&stock.warehouse_id)
    .bind(&stock.product_id)
    .bind(stock.quantity_milli)
    .bind(-cost)
    .bind(&stock.date)
    .bind(now)
    .bind(&stock.description)
    .execute(&mut *c)
    .await?
    .rows_affected();
    if inserted == 0 {
        return Err(Error::from(conflict(
            "PMS_STOCK_CONFLICT",
            "This stock movement belongs to a different request.",
        )));
    }
    let changed = sqlx::query(
        "UPDATE commerce_stock SET quantity_milli=quantity_milli-$1,value_minor=value_minor-$2,version=version+1 WHERE warehouse_id=$3 AND product_id=$4 AND quantity_milli>=$1",
    )
    .bind(quantity)
    .bind(cost)
    .bind(&stock.warehouse_id)
    .bind(&stock.product_id)
    .execute(&mut *c)
    .await?
    .rows_affected();
    if changed != 1 {
        return Err(Error::from(conflict(
            "PMS_STOCK_SHORT",
            "Insufficient inventory",
        )));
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

async fn insert_source(
    c: &mut PgConnection,
    property_id: &str,
    source_key: &str,
    record_id: &str,
) -> Result<(), Error> {
    let changed = sqlx::query(
        "INSERT INTO pms_sources(property_id,source_key,record_id) VALUES($1,$2,$3) \
         ON CONFLICT(property_id,source_key) DO NOTHING",
    )
    .bind(property_id)
    .bind(source_key)
    .bind(record_id)
    .execute(&mut *c)
    .await?
    .rows_affected();
    if changed != 1 {
        return Err(Error::from(conflict(
            "PMS_SOURCE_CONFLICT",
            "This stock source key is already retained.",
        )));
    }
    Ok(())
}

async fn update_property(
    c: &mut PgConnection,
    actor: &PmsRecordsActor,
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

fn authority_json(actor: &PmsRecordsActor) -> String {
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
    actor: &PmsRecordsActor,
    key: &CommandKey,
    request_hash: &str,
    operation: PmsRecordsOperation,
    result: &PmsRecordsResult,
    now: i64,
) -> Result<(), Error> {
    let raw = serde_json::to_string(result)
        .map_err(|_| Error::from(unavailable("The result could not be retained.")))?;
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
fn shape_ok(loaded: &LoadedCommand, plan: &PmsRecordsPlan) -> bool {
    let creates = |id: &str, record: Option<&PmsRecord>| {
        record.is_some_and(|record| record.version == 1 && record.id == id)
    };
    let updates = |record: Option<&PmsRecord>, id: &Option<String>, kind: &str| {
        record.is_some_and(|record| {
            record.version >= 2 && record.kind == kind && id.as_deref() == Some(record.id.as_str())
        })
    };
    let entry_ok = match (&plan.new_entry, &plan.source_key) {
        (Some(entry), Some(source_key)) => {
            entry.version == 1
                && entry.kind == "entry"
                && entry.data.get("sourceKey").and_then(Value::as_str) == Some(source_key.as_str())
        }
        (None, None) => true,
        _ => false,
    };
    if !entry_ok {
        return false;
    }
    match loaded.operation {
        PmsRecordsOperation::LostSave if loaded.lost_id.is_none() => {
            creates(&plan.result.id, plan.new_record.as_ref())
                && plan.new_record.as_ref().is_some_and(|r| r.kind == "lost")
                && plan.lost.is_none()
                && plan.item.is_none()
        }
        PmsRecordsOperation::LostSave => {
            updates(plan.lost.as_ref(), &loaded.lost_id, "lost")
                && plan.new_record.is_none()
                && plan.result.id == loaded.lost_id.as_deref().unwrap_or_default()
        }
        PmsRecordsOperation::LostRelease => {
            updates(plan.lost.as_ref(), &loaded.lost_id, "lost")
                && plan.new_record.is_none()
                && plan.result.id == loaded.lost_id.as_deref().unwrap_or_default()
        }
        _ => {
            updates(plan.item.as_ref(), &loaded.item_id, "item")
                && creates(&plan.result.id, plan.new_record.as_ref())
                && plan
                    .new_record
                    .as_ref()
                    .is_some_and(|r| r.kind == "movement")
                && plan.lost.is_none()
        }
    }
}

async fn insert_audit(
    c: &mut PgConnection,
    actor: &PmsRecordsActor,
    key: &CommandKey,
    operation: PmsRecordsOperation,
    plan: &PmsRecordsPlan,
    now: i64,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO audit_events\
         (id,command_id,actor_id,assignment_id,action,record_type,record_id,\
         record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,$10)",
    )
    .bind(format!("pms-records-audit-{}", key.as_str()))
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
    actor: &PmsRecordsActor,
    key: &CommandKey,
    operation: PmsRecordsOperation,
    plan: &PmsRecordsPlan,
    now: i64,
) -> Result<(), Error> {
    let authority: Value = serde_json::from_str(&authority_json(actor)).unwrap_or(Value::Null);
    let mut payload = json!({
        "authority": authority,
        "operation": operation.receipt_operation(),
        "id": plan.result.id,
        "propertyId": plan.result.property_id,
        "version": plan.property_version,
    });
    if let Some(stock) = &plan.stock_effect {
        payload["stockEffect"] = serde_json::to_value(stock).unwrap_or(Value::Null);
    }
    if let Some(source_key) = &plan.source_key {
        payload["sourceKey"] = json!(source_key);
    }
    let payload = payload.to_string();
    sqlx::query(
        "INSERT INTO outbox_events\
         (id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,\
         payload_json,created_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(format!("pms-records-outbox-{}", key.as_str()))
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
pub struct PgPmsRecordsRepository<'a> {
    connection: &'a mut PgConnection,
    loaded: Option<LoadedCommand>,
}

impl<'a> PgPmsRecordsRepository<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self {
            connection,
            loaded: None,
        }
    }
}

impl PmsRecordsRepository for PgPmsRecordsRepository<'_> {
    type Error = Error;

    fn replay<'a>(
        &'a mut self,
        key: &'a CommandKey,
        request_hash: &'a str,
        command: &'a PmsRecordsCommand,
    ) -> PmsBoardFuture<'a, Option<PmsRecordsResult>, Self::Error> {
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
                .and_then(|value| serde_json::from_str::<PmsRecordsResult>(&value).ok())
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
        actor: &'a PmsRecordsActor,
        key: &'a CommandKey,
        command: &'a PmsRecordsCommand,
    ) -> PmsBoardFuture<'a, PmsRecordsFacts, Self::Error> {
        Box::pin(async move {
            lock_records_sources(self.connection).await?;
            self.loaded = None;
            let property = property(self.connection, actor, &command.property_id).await?;
            let mut facts = PmsRecordsFacts::empty(property.clone());
            let (mut item_id, mut lost_id, mut account_id) = (None, None, None);
            match &command.input {
                PmsRecordsInput::Movement(input) => {
                    item_id = Some(input.item_id.clone());
                    let item_record =
                        required_record(self.connection, &property.id, &input.item_id, "item")
                            .await?;
                    facts.linen_pool =
                        linen_pool_load(self.connection, &property.id, &item_record).await?;
                    facts.item = Some(item_record);
                    if !input.room_id.is_empty() {
                        facts.room = Some(
                            required_record(self.connection, &property.id, &input.room_id, "room")
                                .await?,
                        );
                    }
                    if command.operation() == PmsRecordsOperation::MinibarCharge {
                        if !input.guest_account_id.is_empty() {
                            account_id = Some(input.guest_account_id.clone());
                            facts.account = Some(
                                required_record(
                                    self.connection,
                                    &property.id,
                                    &input.guest_account_id,
                                    "guest_account",
                                )
                                .await?,
                            );
                            facts.account_refunds = account_refunds(
                                self.connection,
                                &property.id,
                                &input.guest_account_id,
                            )
                            .await?;
                        }
                        let source_key =
                            format!("minibar:{}", movement_id(key, &property.id, &input.item_id));
                        facts.source_entry =
                            source_entry(self.connection, &property.id, &source_key).await?;
                    }
                }
                PmsRecordsInput::LostSave(input) => {
                    facts.room = Some(
                        required_record(self.connection, &property.id, &input.room_id, "room")
                            .await?,
                    );
                    if !input.guest_id.is_empty() {
                        facts.guest = Some(
                            required_record(
                                self.connection,
                                &property.id,
                                &input.guest_id,
                                "guest",
                            )
                            .await?,
                        );
                    }
                    if let Some(id) = &input.id {
                        lost_id = Some(id.clone());
                        facts.lost =
                            Some(required_record(self.connection, &property.id, id, "lost").await?);
                    }
                }
                PmsRecordsInput::LostRelease(input) => {
                    lost_id = Some(input.id.clone());
                    facts.lost = Some(
                        required_record(self.connection, &property.id, &input.id, "lost").await?,
                    );
                }
            }
            self.loaded = Some(LoadedCommand {
                operation: command.operation(),
                property_id: property.id.clone(),
                company_id: property.company_id.clone(),
                branch_id: property.branch_id.clone(),
                expected_version: property.version,
                item_id,
                lost_id,
                account_id,
                linen_pool: facts.linen_pool.clone(),
            });
            Ok(facts)
        })
    }

    fn commit<'a>(
        &'a mut self,
        actor: &'a PmsRecordsActor,
        key: &'a CommandKey,
        request_hash: &'a str,
        plan: PmsRecordsPlan,
        now: i64,
    ) -> PmsBoardFuture<'a, PmsRecordsResult, Self::Error> {
        Box::pin(async move {
            serializable(self.connection).await?;
            let loaded = self
                .loaded
                .take()
                .ok_or_else(|| Error::from(PersistenceError::new("PMS_RECORDS_LOAD_REQUIRED")))?;
            if plan.result.property_id != loaded.property_id
                || plan.result.version != loaded.expected_version + 1
                || plan.property_version != loaded.expected_version + 1
                || plan.account.is_some()
                    && plan
                        .account
                        .as_ref()
                        .is_some_and(|r| Some(&r.id) != loaded.account_id.as_ref())
                || !shape_ok(&loaded, &plan)
            {
                return Err(Error::from(conflict(
                    "PMS_RECORDS_RESULT_INVALID",
                    "The stock or lost-property command result is unavailable.",
                )));
            }
            apply_linen_pool_and_stock(self.connection, &loaded, &plan, now).await?;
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
            if let (Some(entry), Some(source_key)) = (&plan.new_entry, &plan.source_key) {
                insert_record(self.connection, &property_id, entry).await?;
                insert_source(self.connection, &property_id, source_key, &entry.id).await?;
            }
            if let Some(record) = &plan.item {
                update_record(self.connection, &property_id, record).await?;
            }
            if let Some(record) = &plan.lost {
                update_record(self.connection, &property_id, record).await?;
            }
            if let Some(record) = &plan.account {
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
            insert_audit(self.connection, actor, key, loaded.operation, &plan, now).await?;
            insert_outbox(self.connection, actor, key, loaded.operation, &plan, now).await?;
            Ok(plan.result)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool(fresh: i64, deducted: i64, legacy: i64, version: i64) -> PmsLinenPool {
        PmsLinenPool {
            item_id: "item-1".to_owned(),
            property_id: "property".to_owned(),
            fresh_units: fresh,
            deducted_units: deducted,
            legacy_deducted_units: legacy,
            version,
        }
    }

    fn effect(quantity_milli: i64) -> PmsStockEffect {
        PmsStockEffect {
            id: "movement-1".to_owned(),
            item_id: "item-1".to_owned(),
            product_id: "prod-1".to_owned(),
            warehouse_id: "wh-1".to_owned(),
            quantity_milli,
            date: "2026-12-24".to_owned(),
            description: "linen.issue".to_owned(),
        }
    }

    #[test]
    fn receive_adds_fresh_and_rejects_any_stock_effect() {
        let loaded = pool(5, 5, 5, 1);
        let planned = pool(8, 5, 5, 2);
        let stock = effect(-3000);
        assert!(
            linen_stock_guard(
                PmsRecordsOperation::LinenReceive,
                Some(&stock),
                Some("item-1"),
                "movement-1",
                Some(&loaded),
                Some(&planned),
            )
            .is_err()
        );
        assert!(
            linen_stock_guard(
                PmsRecordsOperation::LinenReceive,
                None,
                Some("item-1"),
                "movement-1",
                Some(&loaded),
                Some(&planned),
            )
            .unwrap()
            .is_none()
        );
    }

    #[test]
    fn issue_within_charged_clean_needs_no_stock_effect() {
        let loaded = pool(5, 5, 5, 1);
        assert!(
            linen_stock_guard(
                PmsRecordsOperation::LinenIssue,
                None,
                Some("item-1"),
                "movement-1",
                Some(&loaded),
                Some(&loaded),
            )
            .unwrap()
            .is_none()
        );
    }

    #[test]
    fn issue_excess_over_charged_clean_requires_matching_effect() {
        let loaded = pool(5, 5, 5, 1);
        let planned = pool(3, 7, 5, 2);
        for quantity_milli in [None, Some(-1000), Some(-3000)] {
            let stock = quantity_milli.map(effect);
            assert!(
                linen_stock_guard(
                    PmsRecordsOperation::LinenIssue,
                    stock.as_ref(),
                    Some("item-1"),
                    "movement-1",
                    Some(&loaded),
                    Some(&planned),
                )
                .is_err()
            );
        }
        let stock = effect(-2000);
        let accepted = linen_stock_guard(
            PmsRecordsOperation::LinenIssue,
            Some(&stock),
            Some("item-1"),
            "movement-1",
            Some(&loaded),
            Some(&planned),
        )
        .unwrap()
        .unwrap();
        assert_eq!(accepted.quantity_milli, -2000);
    }

    #[test]
    fn custody_with_stock_effect_or_pool_change_is_rejected() {
        let loaded = pool(5, 5, 5, 1);
        let stock = effect(-1000);
        assert!(
            linen_stock_guard(
                PmsRecordsOperation::LinenReturn,
                Some(&stock),
                Some("item-1"),
                "movement-1",
                Some(&loaded),
                Some(&loaded),
            )
            .is_err()
        );
        let planned = pool(3, 7, 5, 2);
        assert!(
            linen_stock_guard(
                PmsRecordsOperation::LinenWash,
                None,
                Some("item-1"),
                "movement-1",
                Some(&loaded),
                Some(&planned),
            )
            .is_err()
        );
    }

    #[test]
    fn other_operations_do_not_post_linen_stock() {
        let stock = effect(-2000);
        assert!(
            linen_stock_guard(
                PmsRecordsOperation::MinibarCharge,
                Some(&stock),
                Some("item-1"),
                "movement-1",
                None,
                None,
            )
            .unwrap()
            .is_none()
        );
    }

    #[test]
    fn stock_cost_matches_legacy_weighted_average() {
        assert_eq!(stock_cost(10, 100, 10), 100);
        assert_eq!(stock_cost(3, 100, 1), 33);
        assert_eq!(stock_cost(3, 100, 2), 67);
        assert_eq!(stock_cost(3, 101, 2), 67);
    }
}
