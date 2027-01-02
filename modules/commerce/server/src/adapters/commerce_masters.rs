//! Native Commerce product/party/warehouse masters (owner-local successor
//! of TS `saveMaster('products'|'parties'|'warehouses', …)` in
//! `application/commerce.ts`).
//!
//! Same owner writes the TS path reaches: `product.create` /
//! `product.update` over `commerce_products`, the
//! `prepareFinanceParties2/3` writes over `finance_parties`, and the
//! wave2 `nativeWarehouseSave` write over `commerce_warehouses`, each plus
//! its `commerce.<kind>.create|update` command receipt. Money-snapshot,
//! permission, branch-scope and purchased-capability gates stay with the
//! composition backend (see the HTTP transport); this adapter runs only on
//! the caller's serializable unit.
use crate::domain::commerce_masters::{
    PartyInput, ProductInput, WarehouseInput, master_id, parse_party, parse_product,
    parse_warehouse,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_MASTER_UNAVAILABLE",
        "The Commerce master catalogue is unavailable.",
    )
    .into()
}
fn changed() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "MASTER_SOURCE_CHANGED",
        "The original master record changed before completion.",
    )
    .into()
}
fn item_type_locked() -> Error {
    // TS saveMaster wrapper mapping (adapters/commerce.ts): the Postgres
    // item-type trigger raises 'ITEM_TYPE_LOCKED: …' on a locked update.
    BusinessError::new(
        FailureKind::Conflict,
        "ITEM_TYPE_LOCKED",
        "This item has document or stock history. Create a new catalogue item to use a different type.",
    )
    .into()
}
fn product_update_error(error: sqlx::Error) -> Error {
    let locked = error
        .as_database_error()
        .is_some_and(|db| db.message().contains("ITEM_TYPE_LOCKED"));
    if locked {
        item_type_locked()
    } else {
        unavailable()
    }
}
fn version_conflict() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "VERSION_CONFLICT",
        "The master record changed. Refresh and try again.",
    )
    .into()
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("COMMERCE_MASTER_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("COMMERCE_MASTER_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

fn hash(value: &str) -> String {
    let mut h = Sha256::new();
    h.update(value.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

async fn receipt(
    c: &mut PgConnection,
    key: &str,
    operation: &str,
    record_id: &str,
    actor_id: &str,
    company_id: &str,
) -> Result<Option<Value>, Error> {
    let text: Option<String> = sqlx::query_scalar(
        "SELECT to_jsonb(r)::text FROM command_receipts r WHERE command_id=$1 AND operation=$2 \
         AND record_id=$3 AND actor_id=$4 AND authority_json::jsonb->>'companyId'=$5",
    )
    .bind(key)
    .bind(operation)
    .bind(record_id)
    .bind(actor_id)
    .bind(company_id)
    .fetch_optional(&mut *c)
    .await?;
    match text {
        Some(t) => Ok(serde_json::from_str(&t).ok()),
        None => Ok(None),
    }
}

fn receipt_matches(r: &Value, request_hash: &str, id: &str, version: i64) -> bool {
    r.get("request_hash").and_then(Value::as_str) == Some(request_hash)
        && r.get("result_json")
            .and_then(Value::as_str)
            .is_some_and(|s| {
                serde_json::from_str::<Value>(s).ok().is_some_and(|j| {
                    j.get("id").and_then(Value::as_str) == Some(id)
                        && j.get("version").and_then(Value::as_i64) == Some(version)
                })
            })
}

struct ReceiptWrite<'a> {
    key: &'a str,
    operation: &'a str,
    actor_id: &'a str,
    company_id: &'a str,
    record_id: &'a str,
    request_hash: &'a str,
    result: &'a Value,
    now: i64,
}

async fn write_receipt(c: &mut PgConnection, w: ReceiptWrite<'_>) -> Result<(), Error> {
    let ReceiptWrite {
        key,
        operation,
        actor_id,
        company_id,
        record_id,
        request_hash,
        result,
        now,
    } = w;
    let authority = json!({"companyId": company_id});
    let rows = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,authority_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind(operation)
    .bind(actor_id)
    .bind(request_hash)
    .bind(record_id)
    .bind(result.to_string())
    .bind(authority.to_string())
    .bind(now)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?
    .rows_affected();
    if rows != 1 {
        return Err(changed());
    }
    Ok(())
}

fn product_canonical(i: &ProductInput) -> Value {
    json!({"itemType":i.item_type,"sku":i.sku,"name":i.name,"unit":i.unit,"trackingMode":i.tracking_mode,"priceMinor":i.price_minor,"taxBps":i.tax_bps,"status":i.status,"expectedVersion":i.expected_version})
}

/// Replay probe shared with the composition money-snapshot binding.
/// Mirrors TS `saveMaster` (`application/commerce.ts:2010-2012`): the
/// receipt probe runs before the snapshot step, so a replay returns the
/// previous result and no snapshot posts. `amount_minor` is the TS
/// `decimalToMinor(price|creditLimit)` snapshot amount.
pub struct MasterProbe {
    pub record: String,
    pub version: i64,
    pub amount_minor: i64,
    pub replay: Option<Value>,
}

struct ProductPrepared {
    input: ProductInput,
    record: String,
    version: i64,
    operation: String,
    request_hash: String,
    replay: Option<Value>,
}

async fn prepare_product(
    c: &mut PgConnection,
    company_id: &str,
    actor_id: &str,
    id: Option<&str>,
    raw: &Value,
    key: &str,
) -> Result<ProductPrepared, Error> {
    let input: ProductInput = parse_product(raw).map_err(Error::from)?;
    serializable(c).await?;
    let record = id
        .map(str::to_owned)
        .unwrap_or_else(|| master_id("products", key));
    let version = if id.is_some() {
        input.expected_version.unwrap_or(0) + 1
    } else {
        1
    };
    let operation = format!(
        "commerce.products.{}",
        if id.is_some() { "update" } else { "create" }
    );
    let request_hash = hash(&product_canonical(&input).to_string());
    let result = json!({"id": record, "version": version});
    let replay = match receipt(c, key, &operation, &record, actor_id, company_id).await? {
        Some(r) => {
            if !receipt_matches(&r, &request_hash, &record, version) {
                return Err(changed());
            }
            Some(result)
        }
        None => None,
    };
    Ok(ProductPrepared {
        input,
        record,
        version,
        operation,
        request_hash,
        replay,
    })
}

/// Product replay probe for the composition snapshot step (see
/// [`MasterProbe`]); runs the same parse + receipt prelude as
/// `save_product_master` on the caller's serializable unit.
pub async fn product_master_probe(
    c: &mut PgConnection,
    company_id: &str,
    actor_id: &str,
    id: Option<&str>,
    raw: &Value,
    key: &str,
) -> Result<MasterProbe, Error> {
    let prepared = prepare_product(c, company_id, actor_id, id, raw, key).await?;
    Ok(MasterProbe {
        record: prepared.record,
        version: prepared.version,
        amount_minor: prepared.input.price_minor,
        replay: prepared.replay,
    })
}

/// Create or update one product (`saveMaster('products', id, …)`).
pub async fn save_product_master(
    c: &mut PgConnection,
    company_id: &str,
    actor_id: &str,
    id: Option<&str>,
    raw: &Value,
    key: &str,
    now: i64,
) -> Result<Value, Error> {
    let prepared = prepare_product(c, company_id, actor_id, id, raw, key).await?;
    let ProductPrepared {
        input,
        record,
        version,
        operation,
        request_hash,
        replay,
    } = prepared;
    if let Some(result) = replay {
        return Ok(result);
    }
    let result = json!({"id": record, "version": version});
    if let Some(existing_id) = id {
        let expected = input.expected_version.unwrap_or(0);
        let rows = sqlx::query(
            "UPDATE commerce_products SET sku=$1,name=$2,unit=$3,tracking_mode=$4,item_type=$5, \
             price_minor=$6,tax_bps=$7,status=$8,version=version+1 \
             WHERE id=$9 AND company_id=$10 AND version=$11",
        )
        .bind(&input.sku)
        .bind(&input.name)
        .bind(&input.unit)
        .bind(&input.tracking_mode)
        .bind(&input.item_type)
        .bind(input.price_minor)
        .bind(input.tax_bps)
        .bind(&input.status)
        .bind(existing_id)
        .bind(company_id)
        .bind(expected)
        .execute(&mut *c)
        .await
        .map_err(product_update_error)?
        .rows_affected();
        if rows != 1 {
            return Err(version_conflict());
        }
    } else {
        let rows = sqlx::query(
            "INSERT INTO commerce_products(id,company_id,sku,name,unit,tracking_mode,item_type,price_minor,tax_bps,status) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10) ON CONFLICT(id) DO NOTHING",
        )
        .bind(&record)
        .bind(company_id)
        .bind(&input.sku)
        .bind(&input.name)
        .bind(&input.unit)
        .bind(&input.tracking_mode)
        .bind(&input.item_type)
        .bind(input.price_minor)
        .bind(input.tax_bps)
        .bind(&input.status)
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .rows_affected();
        if rows != 1 {
            return Err(changed());
        }
    }
    write_receipt(
        c,
        ReceiptWrite {
            key,
            operation: &operation,
            actor_id,
            company_id,
            record_id: &record,
            request_hash: &request_hash,
            result: &result,
            now,
        },
    )
    .await?;
    Ok(result)
}

fn party_canonical(i: &PartyInput) -> Value {
    json!({"kind":i.kind,"code":i.code,"name":i.name,"paymentTermsDays":i.payment_terms_days,"creditLimitMinor":i.credit_limit_minor,"status":i.status,"notificationEmail":i.notification_email,"notificationConsent":i.notification_consent,"expectedVersion":i.expected_version})
}

struct PartyPrepared {
    input: PartyInput,
    record: String,
    version: i64,
    operation: String,
    request_hash: String,
    replay: Option<Value>,
}

async fn prepare_party(
    c: &mut PgConnection,
    company_id: &str,
    actor_id: &str,
    id: Option<&str>,
    raw: &Value,
    key: &str,
) -> Result<PartyPrepared, Error> {
    let input: PartyInput = parse_party(raw).map_err(Error::from)?;
    serializable(c).await?;
    let record = id
        .map(str::to_owned)
        .unwrap_or_else(|| master_id("parties", key));
    let version = if id.is_some() {
        input.expected_version.unwrap_or(0) + 1
    } else {
        1
    };
    let operation = format!(
        "commerce.parties.{}",
        if id.is_some() { "update" } else { "create" }
    );
    let request_hash = hash(&party_canonical(&input).to_string());
    let result = json!({"id": record, "version": version});
    let replay = match receipt(c, key, &operation, &record, actor_id, company_id).await? {
        Some(r) => {
            if !receipt_matches(&r, &request_hash, &record, version) {
                return Err(changed());
            }
            Some(result)
        }
        None => None,
    };
    Ok(PartyPrepared {
        input,
        record,
        version,
        operation,
        request_hash,
        replay,
    })
}

/// Party replay probe for the composition snapshot step (see
/// [`MasterProbe`]); runs the same parse + receipt prelude as
/// `save_party_master` on the caller's serializable unit.
pub async fn party_master_probe(
    c: &mut PgConnection,
    company_id: &str,
    actor_id: &str,
    id: Option<&str>,
    raw: &Value,
    key: &str,
) -> Result<MasterProbe, Error> {
    let prepared = prepare_party(c, company_id, actor_id, id, raw, key).await?;
    Ok(MasterProbe {
        record: prepared.record,
        version: prepared.version,
        amount_minor: prepared.input.credit_limit_minor,
        replay: prepared.replay,
    })
}

/// Create or update one party (`saveMaster('parties', id, …)`).
/// `currency` is the Company posting currency supplied by the backend.
pub struct SavePartyMaster<'a> {
    pub company_id: &'a str,
    pub actor_id: &'a str,
    pub currency: &'a str,
    pub id: Option<&'a str>,
    pub raw: &'a Value,
    pub key: &'a str,
    pub now: i64,
}

pub async fn save_party_master(
    c: &mut PgConnection,
    args: SavePartyMaster<'_>,
) -> Result<Value, Error> {
    let SavePartyMaster {
        company_id,
        actor_id,
        currency,
        id,
        raw,
        key,
        now,
    } = args;
    let prepared = prepare_party(c, company_id, actor_id, id, raw, key).await?;
    let PartyPrepared {
        input,
        record,
        version,
        operation,
        request_hash,
        replay,
    } = prepared;
    if let Some(result) = replay {
        return Ok(result);
    }
    let result = json!({"id": record, "version": version});
    // TS: notification facts only persist for customers.
    let (email, consent): (Option<String>, &str) = if input.kind == "customer" {
        (
            if input.notification_email.is_empty() {
                None
            } else {
                Some(input.notification_email.clone())
            },
            input.notification_consent.as_str(),
        )
    } else {
        (None, "unknown")
    };
    if let Some(existing_id) = id {
        let expected = input.expected_version.unwrap_or(0);
        let rows = sqlx::query(
            "UPDATE finance_parties SET code=$1,name=$2,payment_terms_days=$3,credit_limit_minor=$4, \
             status=$5,notification_email=$6,notification_consent=$7,version=version+1,updated_at=$8 \
             WHERE id=$9 AND company_id=$10 AND kind=$11 AND version=$12",
        )
        .bind(&input.code)
        .bind(&input.name)
        .bind(input.payment_terms_days)
        .bind(input.credit_limit_minor)
        .bind(&input.status)
        .bind(&email)
        .bind(consent)
        .bind(now)
        .bind(existing_id)
        .bind(company_id)
        .bind(&input.kind)
        .bind(expected)
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .rows_affected();
        if rows != 1 {
            return Err(version_conflict());
        }
    } else {
        let rows = sqlx::query(
            "INSERT INTO finance_parties(id,company_id,kind,code,name,currency,payment_terms_days,credit_limit_minor,status,notification_email,notification_consent,created_at,updated_at) \
             VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13) ON CONFLICT(id) DO NOTHING",
        )
        .bind(&record)
        .bind(company_id)
        .bind(&input.kind)
        .bind(&input.code)
        .bind(&input.name)
        .bind(currency)
        .bind(input.payment_terms_days)
        .bind(input.credit_limit_minor)
        .bind(&input.status)
        .bind(&email)
        .bind(consent)
        .bind(now)
        .bind(now)
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .rows_affected();
        if rows != 1 {
            return Err(changed());
        }
    }
    write_receipt(
        c,
        ReceiptWrite {
            key,
            operation: &operation,
            actor_id,
            company_id,
            record_id: &record,
            request_hash: &request_hash,
            result: &result,
            now,
        },
    )
    .await?;
    Ok(result)
}

fn warehouse_canonical(i: &WarehouseInput) -> Value {
    json!({"code":i.code,"name":i.name,"branchId":i.branch_id,"status":i.status,"expectedVersion":i.expected_version})
}

/// TS guardRule42 failure (`org_guard_branch_active`): the branch is not an
/// active branch node of this Company.
fn branch_invalid() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "WAREHOUSE_BRANCH_INVALID",
        "Choose an active branch in this company.",
    )
    .into()
}
/// TS guardRule44 failure (`commerce_rd_guard_stock_warehouse_empty`): stock
/// with quantity remains in the warehouse being archived.
fn stock_not_empty() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "WAREHOUSE_STOCK_NOT_EMPTY",
        "Empty the warehouse stock before archiving it.",
    )
    .into()
}

/// Warehouse replay probe for the composition unit (see [`MasterProbe`]);
/// warehouses have no money snapshot, so no amount is carried.
pub struct WarehouseMasterProbe {
    pub record: String,
    pub version: i64,
    pub replay: Option<Value>,
}

struct WarehousePrepared {
    input: WarehouseInput,
    record: String,
    version: i64,
    operation: String,
    request_hash: String,
    replay: Option<Value>,
}

async fn prepare_warehouse(
    c: &mut PgConnection,
    company_id: &str,
    actor_id: &str,
    id: Option<&str>,
    raw: &Value,
    key: &str,
) -> Result<WarehousePrepared, Error> {
    let input: WarehouseInput = parse_warehouse(raw).map_err(Error::from)?;
    serializable(c).await?;
    let record = id
        .map(str::to_owned)
        .unwrap_or_else(|| master_id("warehouses", key));
    let version = if id.is_some() {
        input.expected_version.unwrap_or(0) + 1
    } else {
        1
    };
    let operation = format!(
        "commerce.warehouses.{}",
        if id.is_some() { "update" } else { "create" }
    );
    let request_hash = hash(&warehouse_canonical(&input).to_string());
    let result = json!({"id": record, "version": version});
    let replay = match receipt(c, key, &operation, &record, actor_id, company_id).await? {
        Some(r) => {
            if !receipt_matches(&r, &request_hash, &record, version) {
                return Err(changed());
            }
            Some(result)
        }
        None => None,
    };
    Ok(WarehousePrepared {
        input,
        record,
        version,
        operation,
        request_hash,
        replay,
    })
}

/// Warehouse replay probe; runs the same parse + receipt prelude as
/// `save_warehouse_master` on the caller's serializable unit.
pub async fn warehouse_master_probe(
    c: &mut PgConnection,
    company_id: &str,
    actor_id: &str,
    id: Option<&str>,
    raw: &Value,
    key: &str,
) -> Result<WarehouseMasterProbe, Error> {
    let prepared = prepare_warehouse(c, company_id, actor_id, id, raw, key).await?;
    Ok(WarehouseMasterProbe {
        record: prepared.record,
        version: prepared.version,
        replay: prepared.replay,
    })
}

/// Create or update one warehouse (`saveMaster('warehouses', id, …)`).
/// TS guards fold into this unit in step order: branch-active
/// (`guardRule42`), then on update the company/branch/version master guard
/// (`guardRule43`, also folded into the UPDATE predicate), then the
/// stock-empty guard when archiving (`guardRule44`). The branch-scope
/// check (`actor.branchId`) and the `inventory.prepare` permission stay
/// with the composition backend.
pub async fn save_warehouse_master(
    c: &mut PgConnection,
    company_id: &str,
    actor_id: &str,
    id: Option<&str>,
    raw: &Value,
    key: &str,
    now: i64,
) -> Result<Value, Error> {
    let prepared = prepare_warehouse(c, company_id, actor_id, id, raw, key).await?;
    let WarehousePrepared {
        input,
        record,
        version,
        operation,
        request_hash,
        replay,
    } = prepared;
    if let Some(result) = replay {
        return Ok(result);
    }
    let result = json!({"id": record, "version": version});
    // guardRule42: active branch node of this Company.
    let branch_active: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM organization_nodes WHERE id=$1 AND company_id=$2 AND kind='branch' AND status='active')",
    )
    .bind(&input.branch_id)
    .bind(company_id)
    .fetch_one(&mut *c)
    .await
    .map_err(|_| unavailable())?;
    if !branch_active {
        return Err(branch_invalid());
    }
    if let Some(existing_id) = id {
        let expected = input.expected_version.unwrap_or(0);
        // guardRule43: warehouse in this Company and branch at the version.
        let master_ok: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM commerce_warehouses WHERE id=$1 AND company_id=$2 AND branch_id=$3 AND version=$4)",
        )
        .bind(existing_id)
        .bind(company_id)
        .bind(&input.branch_id)
        .bind(expected)
        .fetch_one(&mut *c)
        .await
        .map_err(|_| unavailable())?;
        if !master_ok {
            return Err(version_conflict());
        }
        // guardRule44: archiving requires empty stock.
        if input.status == "archived" {
            let stocked: bool = sqlx::query_scalar(
                "SELECT EXISTS(SELECT 1 FROM commerce_stock WHERE warehouse_id=$1 AND quantity_milli>0)",
            )
            .bind(existing_id)
            .fetch_one(&mut *c)
            .await
            .map_err(|_| unavailable())?;
            if stocked {
                return Err(stock_not_empty());
            }
        }
        let rows = sqlx::query(
            "UPDATE commerce_warehouses SET code=$1,name=$2,status=$3,version=version+1 \
             WHERE id=$4 AND company_id=$5 AND branch_id=$6 AND version=$7",
        )
        .bind(&input.code)
        .bind(&input.name)
        .bind(&input.status)
        .bind(existing_id)
        .bind(company_id)
        .bind(&input.branch_id)
        .bind(expected)
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .rows_affected();
        if rows != 1 {
            return Err(version_conflict());
        }
    } else {
        let rows = sqlx::query(
            "INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status) \
             VALUES($1,$2,$3,$4,$5,$6) ON CONFLICT(id) DO NOTHING",
        )
        .bind(&record)
        .bind(company_id)
        .bind(&input.branch_id)
        .bind(&input.code)
        .bind(&input.name)
        .bind(&input.status)
        .execute(&mut *c)
        .await
        .map_err(|_| unavailable())?
        .rows_affected();
        if rows != 1 {
            return Err(changed());
        }
    }
    write_receipt(
        c,
        ReceiptWrite {
            key,
            operation: &operation,
            actor_id,
            company_id,
            record_id: &record,
            request_hash: &request_hash,
            result: &result,
            now,
        },
    )
    .await?;
    Ok(result)
}
