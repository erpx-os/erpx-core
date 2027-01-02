//! Native Commerce Sales service-product catalogue (owner-local successor of
//! TS `salesServiceProducts` / `createSalesServiceProduct`).
//!
//! Same owner reads as r32 (`commerce_rd_service_products`,
//! `commerce_rd_product_source_image`, `commerce_rd_product_create_receipt`)
//! expressed as direct SQL, and the same create write the TS path reaches via
//! `saveMaster('products', …)` → native `product.create` insert plus the
//! `commerce.products.create` command receipt. Permission, purchased-capability
//! and Sales-posting-defaults gates stay with the composition backend (see the
//! HTTP transport); this adapter runs only on the caller's serializable unit.
use crate::domain::sales_service_products::{
    CREATE_OPERATION, SalesServiceProductInput, changed, matches_image, parse, product_id,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_SALES_SERVICE_PRODUCTS_UNAVAILABLE",
        "The Sales service product catalogue is unavailable.",
    )
    .into()
}

async fn serializable(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction() {
        return Err(PersistenceError::new("COMMERCE_SALES_SERVICE_PRODUCTS_TRANSACTION_REQUIRED").into());
    }
    let isolation: String = sqlx::query_scalar("SHOW transaction_isolation")
        .fetch_one(&mut *c)
        .await?;
    if isolation != "serializable" {
        return Err(PersistenceError::new("COMMERCE_SALES_SERVICE_PRODUCTS_SERIALIZABLE_REQUIRED").into());
    }
    Ok(())
}

fn hash(value: &str) -> String {
    let mut h = Sha256::new();
    h.update(value.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// TS `salesServiceProducts` product rows for one Company.
pub async fn list_sales_service_products(
    c: &mut PgConnection,
    company_id: &str,
) -> Result<Value, Error> {
    serializable(c).await?;
    let rows = sqlx::query(
        "SELECT id,sku,name,unit,price_minor,tax_bps,status,version FROM commerce_products \
         WHERE company_id=$1 AND item_type='service' AND tracking_mode='none' ORDER BY sku,id",
    )
    .bind(company_id)
    .fetch_all(&mut *c)
    .await?;
    let products: Vec<Value> = rows
        .iter()
        .map(|r| {
            json!({
                "id": r.try_get::<String, _>("id").unwrap_or_default(),
                "sku": r.try_get::<String, _>("sku").unwrap_or_default(),
                "name": r.try_get::<String, _>("name").unwrap_or_default(),
                "unit": r.try_get::<String, _>("unit").unwrap_or_default(),
                "priceMinor": r.try_get::<i64, _>("price_minor").unwrap_or(0),
                "taxBps": r.try_get::<i64, _>("tax_bps").unwrap_or(0),
                "status": r.try_get::<String, _>("status").unwrap_or_default(),
                "version": r.try_get::<i64, _>("version").unwrap_or(0),
            })
        })
        .collect();
    Ok(json!({"companyId": company_id, "products": products}))
}

async fn source_image(c: &mut PgConnection, id: &str, company_id: &str) -> Result<Option<Value>, Error> {
    let text: Option<String> = sqlx::query_scalar(
        "SELECT to_jsonb(p)::text FROM commerce_products p WHERE id=$1 AND company_id=$2",
    )
    .bind(id)
    .bind(company_id)
    .fetch_optional(&mut *c)
    .await?;
    match text {
        Some(t) => Ok(serde_json::from_str(&t).ok()),
        None => Ok(None),
    }
}

async fn receipt(
    c: &mut PgConnection,
    key: &str,
    id: &str,
    actor_id: &str,
    company_id: &str,
) -> Result<Option<Value>, Error> {
    let text: Option<String> = sqlx::query_scalar(
        "SELECT to_jsonb(r)::text FROM command_receipts r WHERE command_id=$1 \
         AND operation='commerce.products.create' AND record_id=$2 AND actor_id=$3 \
         AND authority_json::jsonb->>'companyId'=$4",
    )
    .bind(key)
    .bind(id)
    .bind(actor_id)
    .bind(company_id)
    .fetch_optional(&mut *c)
    .await?;
    match text {
        Some(t) => Ok(serde_json::from_str(&t).ok()),
        None => Ok(None),
    }
}

fn receipt_matches(r: &Value, request_hash: &str, id: &str) -> bool {
    r.get("request_hash").and_then(Value::as_str) == Some(request_hash)
        && r.get("result_json").and_then(|v| v.as_str()).is_some_and(|s| {
            serde_json::from_str::<Value>(s)
                .ok()
                .is_some_and(|j| j.get("id").and_then(Value::as_str) == Some(id) && j.get("version").and_then(Value::as_i64) == Some(1))
        })
}

/// Create (or idempotently replay) one service product. `now` is epoch millis.
pub async fn create_sales_service_product(
    c: &mut PgConnection,
    company_id: &str,
    actor_id: &str,
    raw: &Value,
    key: &str,
    now: i64,
) -> Result<Value, Error> {
    let input: SalesServiceProductInput = parse(raw).map_err(Error::from)?;
    serializable(c).await?;
    let id = product_id(key);
    let request_hash = hash(&json!(input_canonical(&input)).to_string());
    let result = json!({"id": id, "version": 1});
    if let Some(r) = receipt(c, key, &id, actor_id, company_id).await? {
        let image_ok = source_image(c, &id, company_id)
            .await?
            .is_some_and(|img| matches_image(&img, company_id, &input, &id));
        if !receipt_matches(&r, &request_hash, &id) || !image_ok {
            return Err(changed().into());
        }
        return Ok(result);
    }
    let inserted = sqlx::query(
        "INSERT INTO commerce_products(id,company_id,sku,name,unit,tracking_mode,item_type,price_minor,tax_bps,status) \
         VALUES($1,$2,$3,$4,$5,'none','service',$6,$7,$8) ON CONFLICT(id) DO NOTHING",
    )
    .bind(&id)
    .bind(company_id)
    .bind(&input.sku)
    .bind(&input.name)
    .bind(&input.unit)
    .bind(input.price_minor)
    .bind(input.tax_bps)
    .bind(&input.status)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?
    .rows_affected();
    if inserted != 1 {
        let image_ok = source_image(c, &id, company_id)
            .await?
            .is_some_and(|img| matches_image(&img, company_id, &input, &id));
        if !image_ok {
            return Err(changed().into());
        }
        return Err(changed().into());
    }
    let authority = json!({"companyId": company_id});
    let receipt_rows = sqlx::query(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,authority_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO NOTHING",
    )
    .bind(key)
    .bind(CREATE_OPERATION)
    .bind(actor_id)
    .bind(&request_hash)
    .bind(&id)
    .bind(result.to_string())
    .bind(authority.to_string())
    .bind(now)
    .execute(&mut *c)
    .await
    .map_err(|_| unavailable())?
    .rows_affected();
    if receipt_rows != 1 {
        return Err(changed().into());
    }
    let image_ok = source_image(c, &id, company_id)
        .await?
        .is_some_and(|img| matches_image(&img, company_id, &input, &id));
    if !image_ok {
        return Err(changed().into());
    }
    Ok(result)
}

fn input_canonical(i: &SalesServiceProductInput) -> Value {
    json!({"itemType":"service","trackingMode":"none","sku":i.sku,"name":i.name,"unit":i.unit,"priceMinor":i.price_minor,"taxBps":i.tax_bps,"status":i.status})
}
