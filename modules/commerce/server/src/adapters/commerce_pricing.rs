//! Native Commerce pricing workspace read (owner-local successor of TS
//! `pricingWorkspace`, `modules/sales/server/src/adapters/pricing.ts:30`).
//!
//! Statements are the literals the TS workspace binds, executed here on
//! the caller's unit:
//! - products: Sales pricing-products read (`commerce_products` active,
//!   `id,sku,name,tax_bps` — the lane-14 `SALES_PRODUCTS_SQL` projection);
//! - customers: `FINANCE_LANE5_RD_PRICING_CUSTOMERS` literal;
//! - currency: `commerce_rd_currency_by_company` (missing -> `''`);
//! - lists/items: the native Sales price-list workspace statements
//!   (`native_lane_30/pricing_postgres` explicit projections).
//!
//! Permission, Company-scope, current-assignment and purchase facts are
//! composition supplies validated by `commerce_pricing_backend`; this
//! module owns only the Company-scoped SQL and the TS view shape
//! `{lists,items,products,customers,currency,canApprove}`.
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value, json};
use sqlx::{Column, PgConnection, Row, TypeInfo};

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_PRICING_UNAVAILABLE",
        "The Commerce pricing workspace service is unavailable.",
    )
    .into()
}

const SQL_PRODUCTS: &str = "SELECT id,sku,name,tax_bps FROM commerce_products WHERE company_id=$1 AND status='active' ORDER BY sku";
const SQL_CUSTOMERS: &str = "SELECT id,code,name,currency FROM finance_parties WHERE company_id=$1 AND kind='customer' AND status='active' AND person_id IS NULL ORDER BY name";
const SQL_CURRENCY: &str = "SELECT currency FROM commerce_settings WHERE company_id=$1";
const SQL_LISTS: &str = concat!(
    "SELECT l.id,l.company_id,l.name,l.currency,l.customer_id,l.valid_from,l.valid_until,",
    "l.max_auto_discount_bps,l.status,l.version,l.created_by,l.approved_by,l.approval_reason,",
    "l.activated_at,l.created_at,l.updated_at,p.name customer_name",
    " FROM sales_price_lists l LEFT JOIN finance_parties p ON p.id=l.customer_id AND p.company_id=l.company_id",
    " WHERE l.company_id=$1 ORDER BY l.created_at DESC"
);
const SQL_ITEMS: &str = concat!(
    "SELECT i.id,i.price_list_id,i.product_id,i.price_minor,i.tax_bps,i.ordinal,",
    "p.sku,p.name product_name",
    " FROM sales_price_list_items i JOIN sales_price_lists l ON l.id=i.price_list_id",
    " JOIN commerce_products p ON p.id=i.product_id AND p.company_id=l.company_id",
    " WHERE l.company_id=$1 ORDER BY i.price_list_id,i.ordinal"
);

fn cell<T>(row: &sqlx::postgres::PgRow, index: usize) -> Result<Option<T>, Error>
where
    T: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
{
    row.try_get::<Option<T>, _>(index)
        .map_err(|_| unavailable())
}

fn row_json(row: &sqlx::postgres::PgRow) -> Result<Value, Error> {
    let mut object = Map::new();
    for (index, column) in row.columns().iter().enumerate() {
        let value = match column.type_info().name() {
            "BOOL" => cell::<bool>(row, index)?.map(Value::Bool),
            "INT2" => cell::<i16>(row, index)?.map(|v| json!(i64::from(v))),
            "INT4" => cell::<i32>(row, index)?.map(|v| json!(i64::from(v))),
            "INT8" => cell::<i64>(row, index)?.map(|v| json!(v)),
            "FLOAT4" | "FLOAT8" | "NUMERIC" => cell::<f64>(row, index)?.map(|v| json!(v)),
            "JSON" | "JSONB" => cell::<Value>(row, index)?,
            "DATE" => {
                cell::<sqlx::types::time::Date>(row, index)?.map(|v| Value::String(v.to_string()))
            }
            "TIMESTAMP" => cell::<sqlx::types::time::PrimitiveDateTime>(row, index)?
                .map(|v| Value::String(v.to_string())),
            "TIMESTAMPTZ" => cell::<sqlx::types::time::OffsetDateTime>(row, index)?
                .map(|v| Value::String(v.to_string())),
            "UUID" => cell::<sqlx::types::Uuid>(row, index)?.map(|v| Value::String(v.to_string())),
            _ => cell::<String>(row, index)?.map(Value::String),
        };
        object.insert(column.name().to_owned(), value.unwrap_or(Value::Null));
    }
    Ok(Value::Object(object))
}

async fn rows(c: &mut PgConnection, sql: &'static str, company_id: &str) -> Result<Vec<Value>, Error> {
    let raw = sqlx::query(sql).bind(company_id).fetch_all(&mut *c).await?;
    raw.iter().map(row_json).collect()
}

/// TS `pricingWorkspace` view (without the optional `purchase` spread,
/// which the backend adds). `currency` is `String(settings?.currency ??
/// '')`; `can_approve` is the composition-supplied `commerce.approve`
/// permission fact.
pub async fn commerce_pricing_workspace(
    c: &mut PgConnection,
    company_id: &str,
    can_approve: bool,
) -> Result<Value, Error> {
    let lists = rows(c, SQL_LISTS, company_id).await?;
    let items = rows(c, SQL_ITEMS, company_id).await?;
    let products = rows(c, SQL_PRODUCTS, company_id).await?;
    let customers = rows(c, SQL_CUSTOMERS, company_id).await?;
    let settings = rows(c, SQL_CURRENCY, company_id).await?;
    let currency = settings
        .first()
        .and_then(|row| row.get("currency"))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    Ok(json!({
        "lists": lists,
        "items": items,
        "products": products,
        "customers": customers,
        "currency": currency,
        "canApprove": can_approve,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commerce_pricing_sql_is_read_only_company_scoped_and_explicit() {
        for sql in [
            SQL_PRODUCTS,
            SQL_CUSTOMERS,
            SQL_CURRENCY,
            SQL_LISTS,
            SQL_ITEMS,
        ] {
            let upper = sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"), "{sql}");
            for word in [" INSERT ", " UPDATE ", " DELETE "] {
                assert!(!upper.contains(word), "{sql}");
            }
            assert!(upper.contains("COMPANY_ID"), "{sql}");
            assert_eq!(sql.matches('$').count(), 1, "{sql}");
        }
        assert!(!SQL_LISTS.contains(".*"));
        assert!(!SQL_ITEMS.contains(".*"));
    }
}
