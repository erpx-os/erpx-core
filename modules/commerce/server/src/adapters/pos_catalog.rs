//! Commerce-owned POS catalogue read for native cross-owner commands.
//!
//! Commerce owns `commerce_products` and the POS catalogue projections; the POS
//! command still re-checks its own register, sale, version and money guards.
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CompanyId, FailureKind};
use sqlx::{Connection, PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PosCatalogProduct {
    pub schedule_json: String,
    pub id: String,
    pub name: String,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub tax_inclusive: bool,
    pub kind: String,
    pub station: String,
    pub recipe_json: String,
    pub modifiers_json: String,
    pub catalog_version: i64,
}

fn transaction_required() -> PersistenceError {
    PersistenceError::new("COMMERCE_POS_CATALOG_TRANSACTION_REQUIRED")
}

fn changed() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "POS_CATALOG_CHANGED",
        "The POS catalogue changed. Review the bill.",
    )
}

/// Utility lock: call with the other owner source locks before the first
/// serializable snapshot.
pub async fn lock_pos_catalog(c: &mut PgConnection) -> Result<(), Error> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await?
            != "serializable"
    {
        return Err(transaction_required().into());
    }
    sqlx::query("LOCK TABLE commerce_products,pos_catalog,pos_register_catalog IN SHARE MODE")
        .execute(c)
        .await?;
    Ok(())
}

/// Read the active catalogue row sold by this register. The caller holds the
/// catalogue lock and repeats the exact price/version guard before writing.
pub async fn read_pos_catalog_product(
    c: &mut PgConnection,
    company: &CompanyId,
    register_id: &str,
    product_id: &str,
) -> Result<Option<PosCatalogProduct>, Error> {
    if !c.is_in_transaction() {
        return Err(transaction_required().into());
    }
    let row = sqlx::query(
        "SELECT p.id,p.name,p.price_minor,p.tax_bps,COALESCE(c.kind,'stock') kind,\
         COALESCE(c.station,'Kitchen') station,COALESCE(c.recipe_json,'[]') recipe_json,\
         COALESCE(c.modifiers_json,'[]') modifiers_json,COALESCE(c.tax_inclusive,false) tax_inclusive,\
         COALESCE(c.version,0) catalog_version,c.schedule_json \
         FROM commerce_products p \
         JOIN pos_catalog c ON c.product_id=p.id AND c.company_id=p.company_id AND c.enabled=true \
         JOIN pos_register_catalog rc ON rc.product_id=c.product_id AND rc.register_id=$3 AND rc.enabled=true \
         WHERE p.id=$1 AND p.company_id=$2 AND p.status='active' \
         FOR SHARE OF p,c,rc",
    )
    .bind(product_id)
    .bind(company.as_str())
    .bind(register_id)
    .fetch_optional(&mut *c)
    .await?;
    let Some(row) = row else { return Ok(None) };
    let product = PosCatalogProduct {
        schedule_json: row.try_get("schedule_json")?,
        id: row.try_get("id")?,
        name: row.try_get("name")?,
        price_minor: row.try_get("price_minor")?,
        tax_bps: row.try_get("tax_bps")?,
        tax_inclusive: row.try_get("tax_inclusive")?,
        kind: row.try_get("kind")?,
        station: row.try_get("station")?,
        recipe_json: row.try_get("recipe_json")?,
        modifiers_json: row.try_get("modifiers_json")?,
        catalog_version: row.try_get("catalog_version")?,
    };
    if product.catalog_version < 0
        || product.price_minor < 0
        || !(0..=10_000).contains(&product.tax_bps)
    {
        return Err(changed().into());
    }
    Ok(Some(product))
}

/// Active warehouse ownership facts for POS setup on the caller transaction.
pub async fn read_pos_setup_warehouse(
    connection: &mut PgConnection,
    company: &CompanyId,
    warehouse: &str,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT branch_id FROM commerce_warehouses WHERE id=$1 AND company_id=$2 AND status='active' FOR SHARE",
    )
    .bind(warehouse)
    .bind(company.as_str())
    .fetch_optional(connection)
    .await
}

/// Return only active product identities owned by the selected Company.
pub async fn read_pos_setup_products(
    connection: &mut PgConnection,
    company: &CompanyId,
    ids: &[String],
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT id FROM commerce_products WHERE company_id=$1 AND id=ANY($2) AND status='active' ORDER BY id FOR SHARE",
    )
    .bind(company.as_str())
    .bind(ids)
    .fetch_all(connection)
    .await
}

pub async fn read_pos_setup_currency(
    connection: &mut PgConnection,
    company: &CompanyId,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT currency FROM commerce_settings WHERE company_id=$1 FOR SHARE")
        .bind(company.as_str())
        .fetch_optional(connection)
        .await
}

/// Commerce facts needed by the POS front read. Cost, supplier and posting
/// configuration never enter this projection.
#[derive(Clone, Debug)]
pub struct PosFrontProductSource {
    pub id: String,
    pub company_id: String,
    pub sku: String,
    pub name: String,
    pub unit: String,
    pub price_minor: i64,
    pub tax_bps: i64,
    pub version: i64,
}

#[derive(Clone, Debug)]
pub struct PosFrontWarehouseSource {
    pub id: String,
    pub company_id: String,
    pub branch_id: String,
    pub name: String,
    pub version: i64,
}

pub async fn read_pos_front_products(
    connection: &mut PgConnection,
    company: &CompanyId,
    ids: &[String],
) -> Result<Vec<PosFrontProductSource>, sqlx::Error> {
    let rows = sqlx::query("SELECT id,company_id,sku,name,unit,price_minor,tax_bps,version FROM commerce_products WHERE company_id=$1 AND id=ANY($2) AND status='active' ORDER BY name,id LIMIT 1001")
        .bind(company.as_str()).bind(ids).fetch_all(connection).await?;
    rows.into_iter()
        .map(|row| {
            Ok(PosFrontProductSource {
                id: row.try_get("id")?,
                company_id: row.try_get("company_id")?,
                sku: row.try_get("sku")?,
                name: row.try_get("name")?,
                unit: row.try_get("unit")?,
                price_minor: row.try_get("price_minor")?,
                tax_bps: row.try_get("tax_bps")?,
                version: row.try_get("version")?,
            })
        })
        .collect()
}

pub async fn read_pos_front_warehouses(
    connection: &mut PgConnection,
    company: &CompanyId,
    branch: Option<&str>,
) -> Result<Vec<PosFrontWarehouseSource>, sqlx::Error> {
    let rows = sqlx::query("SELECT id,company_id,branch_id,name,version FROM commerce_warehouses WHERE company_id=$1 AND ($2::text IS NULL OR branch_id=$2) AND status='active' ORDER BY name,id LIMIT 1001")
        .bind(company.as_str()).bind(branch).fetch_all(connection).await?;
    rows.into_iter()
        .map(|row| {
            Ok(PosFrontWarehouseSource {
                id: row.try_get("id")?,
                company_id: row.try_get("company_id")?,
                branch_id: row.try_get("branch_id")?,
                name: row.try_get("name")?,
                version: row.try_get("version")?,
            })
        })
        .collect()
}

impl PosFrontProductSource {
    pub fn to_wire(&self) -> serde_json::Value {
        serde_json::json!({"id":self.id,"company_id":self.company_id,"sku":self.sku,"name":self.name,"unit":self.unit,"price_minor":self.price_minor,"tax_bps":self.tax_bps,"version":self.version})
    }
}
impl PosFrontWarehouseSource {
    pub fn to_wire(&self) -> serde_json::Value {
        serde_json::json!({"id":self.id,"company_id":self.company_id,"branch_id":self.branch_id,"name":self.name,"version":self.version})
    }
}

/// Guard the Commerce-owned base price in the caller's native transaction.
pub async fn update_pos_catalog_price(
    connection: &mut PgConnection,
    company: &CompanyId,
    product_id: &str,
    price_minor: i64,
    expected_version: i64,
) -> Result<bool, Error> {
    if !connection.is_in_transaction() {
        return Err(transaction_required().into());
    }
    if !(0..=9_007_199_254_740_991).contains(&price_minor) || expected_version < 1 {
        return Err(changed().into());
    }
    Ok(sqlx::query("UPDATE commerce_products SET price_minor=$1,version=version+1 WHERE id=$2 AND company_id=$3 AND version=$4 AND status='active'")
        .bind(price_minor).bind(product_id).bind(company.as_str()).bind(expected_version).execute(connection).await?.rows_affected()==1)
}

/// All active Company products for the native POS configurator, including
/// products that have no POS catalogue row yet. No cost or posting fields.
pub async fn read_pos_catalogue_settings_products(
    connection: &mut PgConnection,
    company: &CompanyId,
) -> Result<Vec<PosFrontProductSource>, Error> {
    if !connection.is_in_transaction() {
        return Err(transaction_required().into());
    }
    let rows=sqlx::query("SELECT id,company_id,sku,name,unit,price_minor,tax_bps,version FROM commerce_products WHERE company_id=$1 AND status='active' ORDER BY name,id LIMIT 1001")
        .bind(company.as_str()).fetch_all(connection).await?;
    rows.into_iter()
        .map(|row| {
            Ok(PosFrontProductSource {
                id: row.try_get("id")?,
                company_id: row.try_get("company_id")?,
                sku: row.try_get("sku")?,
                name: row.try_get("name")?,
                unit: row.try_get("unit")?,
                price_minor: row.try_get("price_minor")?,
                tax_bps: row.try_get("tax_bps")?,
                version: row.try_get("version")?,
            })
        })
        .collect()
}

/// The posting configuration belongs to Commerce. It is exposed only to
/// accounting duties by composition, on the same authorized transaction.
pub async fn read_pos_backoffice_settings(
    connection: &mut PgConnection,
    company: &CompanyId,
) -> Result<Option<serde_json::Value>, Error> {
    if !connection.is_in_transaction() {
        return Err(transaction_required().into());
    }
    Ok(sqlx::query_scalar("SELECT to_jsonb(r) FROM (SELECT company_id,chart_id,currency,receivable_account_id,payable_account_id,revenue_account_id,inventory_account_id,clearing_account_id,cogs_account_id,input_tax_account_id,output_tax_account_id,cash_account_id FROM commerce_settings WHERE company_id=$1) r")
        .bind(company.as_str()).fetch_optional(connection).await?)
}

pub async fn read_pos_day_warehouse_ids(
    connection: &mut PgConnection,
    company: &CompanyId,
    branch: &str,
) -> Result<Vec<String>, Error> {
    if !connection.is_in_transaction() {
        return Err(transaction_required().into());
    }
    let ids=sqlx::query_scalar("SELECT id FROM commerce_warehouses WHERE company_id=$1 AND branch_id=$2 ORDER BY id LIMIT 1001").bind(company.as_str()).bind(branch).fetch_all(connection).await?;
    if ids.len() > 1000 {
        return Err(changed().into());
    }
    Ok(ids)
}
