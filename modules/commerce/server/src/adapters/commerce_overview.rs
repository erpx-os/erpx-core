//! Native Commerce overview read (owner-local successor of TS
//! `commerceOverview`, `application/commerce.ts:1361`).
//!
//! Every statement is the byte-exact literal of the kind the TS unit binds
//! (only `?` renumbered to `$n`), executed here on the caller's unit:
//! - orders: `commerce_rd_commerce_orders_page` (kinds supplied by the
//!   composition session port) or, when enforcement is disabled, the
//!   `finance_rd_commerce_order_list` fallback;
//! - products: `commerce_rd_product_master_rows`;
//! - parties: `finance_rd_commerce_active_parties`;
//! - warehouses: `commerce_rd_warehouse_master_rows`;
//! - stock: `inventory_rd_commerce_stock_reservations`;
//! - moves: `inventory_rd_commerce_ledger_head`;
//! - nodes: `org_read_branch_nodes_optional`;
//! - settings: `finance_rd_commerce_settings_image`, falling back to
//!   `finance_rd_commerce_sales_defaults` (none -> 409
//!   `COMMERCE_SETUP_REQUIRED`, TS `settings()`);
//! - price lists/items: `sales_rd_price_list_active` /
//!   `sales_rd_price_list_items_active`, keyset-paged at 500 exactly like
//!   the TS facts loops.
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value, json};
use sqlx::{Column, PgConnection, Row, TypeInfo};

type Error = PgTransactionError<BusinessError>;
const PAGE: i64 = 500;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_OVERVIEW_UNAVAILABLE",
        "The Commerce overview service is unavailable.",
    )
    .into()
}
fn setup_required() -> Error {
    BusinessError::new(
        FailureKind::Conflict,
        "COMMERCE_SETUP_REQUIRED",
        "Configure the company posting accounts before processing orders.",
    )
    .into()
}

/// TS `scope(actor)`: `[companyId, branchId, branchId, departmentId,
/// departmentId]`. `order_kinds` is the purchase-boundary kinds CSV
/// (`commerceOrderReadKinds`), or `None` when enforcement is disabled.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommerceOverviewScope {
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub order_kinds: Option<String>,
}

fn cell<T>(row: &sqlx::postgres::PgRow, index: usize) -> Result<Option<T>, Error>
where
    T: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
{
    row.try_get::<Option<T>, _>(index)
        .map_err(|_| unavailable())
}

/// Row-to-JSON mapping by column type (native read executor precedent):
/// unknown types decode as text; failures fail closed.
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

async fn rows(
    c: &mut PgConnection,
    sql: &'static str,
    binds: &[OverviewBind],
) -> Result<Vec<Value>, Error> {
    let mut query = sqlx::query(sql);
    for bind in binds {
        query = match bind {
            OverviewBind::Text(value) => query.bind(value.as_deref()),
            OverviewBind::Needed(value) => query.bind(value.as_str()),
            OverviewBind::Count(value) => query.bind(*value),
            OverviewBind::Page => query.bind(PAGE),
        };
    }
    let raw = query.persistent(false).fetch_all(&mut *c).await?;
    raw.iter().map(row_json).collect()
}

enum OverviewBind {
    Text(Option<String>),
    Needed(String),
    Count(i64),
    Page,
}

const SQL_ORDERS_PAGE: &str = "SELECT o.*,p.name party_name FROM commerce_orders o JOIN finance_parties p ON p.id=o.party_id WHERE o.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$3) AND ($4::text IS NULL OR o.department_id=$5) AND (o.kind = ANY(string_to_array($6::text,','))) ORDER BY o.created_at DESC LIMIT 250";
const SQL_ORDERS_FALLBACK: &str = "SELECT o.*,p.name party_name FROM (SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"kind\",\"number\",\"party_id\",\"warehouse_id\",\"currency\",\"order_date\",\"due_date\",\"note\",\"state\",\"subtotal_minor\",\"tax_minor\",\"source_id\",\"version\",\"created_by\",\"approved_by\",\"created_at\",\"updated_at\",\"price_list_id\",\"price_list_version\",\"discount_reason\",\"discount_approval_required\",\"discount_approved_by\",\"discount_approved_at\" FROM commerce_orders) o JOIN finance_parties p ON p.id=o.party_id WHERE o.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$3) AND ($4::text IS NULL OR o.department_id=$5) ORDER BY o.created_at DESC LIMIT 250";
const SQL_PRODUCTS: &str = "SELECT * FROM commerce_products WHERE company_id=$1 ORDER BY sku";
const SQL_PARTIES: &str = "SELECT * FROM finance_parties WHERE company_id=$1 AND kind IN ('customer','supplier') AND person_id IS NULL ORDER BY name";
const SQL_WAREHOUSES: &str = "SELECT * FROM commerce_warehouses WHERE company_id=$1 AND ($2::text IS NULL OR branch_id=$2) ORDER BY name";
const SQL_STOCK: &str = r#"SELECT s.*,COALESCE((SELECT SUM(r.quantity_milli)::bigint FROM inventory_active_reservations r WHERE r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id),0) reserved_milli,CASE WHEN EXISTS(SELECT 1 FROM (SELECT "id", "company_id", "branch_id", "warehouse_id", "product_id", "reason", "due_date", "status", "created_by", "last_inspector", "last_result", "released_by", "release_reason", "released_at", "version", "created_at", "updated_at", "cancel_requested_by", "cancel_reason", "cancelled_by", "cancelled_at", "lot_id", "held_quantity_milli", "source_type", "source_id", "disposition_kind", "disposition_reason", "disposition_requested_by", "disposition_count_id", "disposed_by", "disposed_at", "spec_id", "spec_version", "quantity_scope", "disposition_quantity_milli" FROM inventory_quality_holds) h WHERE h.warehouse_id=s.warehouse_id AND h.product_id=s.product_id AND h.status NOT IN ('released','cancelled','disposed')) THEN 1 ELSE 0 END quality_held,p.sku,p.name,w.name warehouse_name FROM commerce_stock s JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=s.product_id JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=s.warehouse_id WHERE w.company_id=$1 AND ($2::text IS NULL OR w.branch_id=$2) ORDER BY p.sku,w.name"#;
const SQL_MOVES: &str = r#"SELECT m.*,p.sku,w.name warehouse_name,m.source_number order_number,m.source_id order_id,m.movement_date fulfillment_date FROM inventory_ledger m JOIN (SELECT "id","company_id","sku","name","unit","price_minor","tax_bps","status","version","tracking_mode","item_type" FROM commerce_products) p ON p.id=m.product_id JOIN (SELECT "id","company_id","branch_id","code","name","status","version" FROM commerce_warehouses) w ON w.id=m.warehouse_id WHERE w.company_id=$1 AND ($2::text IS NULL OR w.branch_id=$2) ORDER BY m.created_at DESC LIMIT 100"#;
const SQL_NODES: &str = "SELECT id,display_name FROM organization_nodes WHERE company_id=$1 AND kind='branch' AND status='active' AND ($2::text IS NULL OR id=$2)";
const SQL_SETTINGS_IMAGE: &str = "SELECT s.*,c.base_currency,d.id approved_sales_defaults_id,COALESCE(d.receivable_account_id,s.receivable_account_id) receivable_account_id,COALESCE(d.revenue_account_id,s.revenue_account_id) revenue_account_id,CASE WHEN d.id IS NOT NULL THEN d.tax_account_id ELSE s.output_tax_account_id END output_tax_account_id FROM (SELECT \"company_id\",\"chart_id\",\"currency\",\"receivable_account_id\",\"payable_account_id\",\"revenue_account_id\",\"inventory_account_id\",\"clearing_account_id\",\"cogs_account_id\",\"input_tax_account_id\",\"output_tax_account_id\",\"cash_account_id\" FROM commerce_settings) s JOIN finance_charts c ON c.id=s.chart_id AND c.company_id=s.company_id AND c.status='active' LEFT JOIN finance_sales_defaults d ON d.company_id=s.company_id AND d.chart_id=s.chart_id AND d.currency=s.currency AND d.status='approved' AND EXISTS(SELECT 1 FROM finance_accounts ar WHERE ar.id=d.receivable_account_id AND ar.company_id=d.company_id AND ar.chart_id=d.chart_id AND ar.currency=d.currency AND ar.control_kind='receivable' AND ar.status='active') AND EXISTS(SELECT 1 FROM finance_accounts rev WHERE rev.id=d.revenue_account_id AND rev.company_id=d.company_id AND rev.chart_id=d.chart_id AND rev.currency=d.currency AND rev.category='revenue' AND rev.status='active') AND (d.tax_account_id IS NULL OR EXISTS(SELECT 1 FROM finance_accounts vat WHERE vat.id=d.tax_account_id AND vat.company_id=d.company_id AND vat.chart_id=d.chart_id AND vat.currency=d.currency AND vat.category='liability' AND vat.control_kind='none' AND vat.status='active')) WHERE s.company_id=$1";
const SQL_SETTINGS_DEFAULTS: &str = "SELECT d.company_id,d.chart_id,d.currency,c.base_currency,d.id approved_sales_defaults_id,d.receivable_account_id,d.revenue_account_id,d.tax_account_id output_tax_account_id,NULL::text inventory_account_id,NULL::text cogs_account_id,NULL::text clearing_account_id,NULL::text payable_account_id,NULL::text input_tax_account_id,NULL::text cash_account_id FROM finance_sales_defaults d JOIN finance_charts c ON c.id=d.chart_id AND c.company_id=d.company_id AND c.status='active' WHERE d.company_id=$1 AND d.status='approved' AND EXISTS(SELECT 1 FROM finance_accounts ar WHERE ar.id=d.receivable_account_id AND ar.company_id=d.company_id AND ar.chart_id=d.chart_id AND ar.currency=d.currency AND ar.control_kind='receivable' AND ar.status='active') AND EXISTS(SELECT 1 FROM finance_accounts rev WHERE rev.id=d.revenue_account_id AND rev.company_id=d.company_id AND rev.chart_id=d.chart_id AND rev.currency=d.currency AND rev.category='revenue' AND rev.status='active') AND (d.tax_account_id IS NULL OR EXISTS(SELECT 1 FROM finance_accounts vat WHERE vat.id=d.tax_account_id AND vat.company_id=d.company_id AND vat.chart_id=d.chart_id AND vat.currency=d.currency AND vat.category='liability' AND vat.control_kind='none' AND vat.status='active')) ORDER BY d.created_at DESC,d.id LIMIT 1";
const SQL_PRICE_LISTS: &str = "SELECT id,name,customer_id,valid_from,valid_until,max_auto_discount_bps,version FROM sales_price_lists WHERE company_id=$1 AND status='active' AND (customer_id>$2 OR (customer_id IS NOT DISTINCT FROM $3 AND (name,id)>($4,$5)) OR (customer_id IS NULL AND $6::text IS NOT NULL)) ORDER BY customer_id NULLS LAST,name,id LIMIT $7";
const SQL_PRICE_LIST_ITEMS: &str = "SELECT i.* FROM sales_price_list_items i JOIN sales_price_lists l ON l.id=i.price_list_id WHERE l.company_id=$1 AND l.status='active' AND ($2::text IS NULL OR (i.price_list_id,i.ordinal)>($3,$4)) ORDER BY i.price_list_id,i.ordinal LIMIT $5";

fn company(scope: &CommerceOverviewScope) -> OverviewBind {
    OverviewBind::Needed(scope.company_id.clone())
}
fn text(value: &Option<String>) -> OverviewBind {
    OverviewBind::Text(value.clone())
}
fn text_of(row: &Value, key: &str) -> Result<String, Error> {
    row.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(unavailable)
}
fn opt_text_of(row: &Value, key: &str) -> Result<Option<String>, Error> {
    match row.get(key) {
        Some(Value::Null) | None => Ok(None),
        Some(Value::String(value)) => Ok(Some(value.clone())),
        Some(_) => Err(unavailable()),
    }
}

async fn price_lists(
    c: &mut PgConnection,
    scope: &CommerceOverviewScope,
) -> Result<Vec<Value>, Error> {
    let mut all = Vec::new();
    let mut cursor: Option<String> = Some(String::new());
    let mut name = String::new();
    let mut id = String::new();
    loop {
        let page = rows(
            c,
            SQL_PRICE_LISTS,
            &[
                company(scope),
                text(&cursor),
                text(&cursor),
                OverviewBind::Needed(name.clone()),
                OverviewBind::Needed(id.clone()),
                text(&cursor),
                OverviewBind::Page,
            ],
        )
        .await?;
        let done = page.len() < PAGE as usize;
        if let Some(last) = page.last() {
            cursor = opt_text_of(last, "customer_id")?;
            name = text_of(last, "name")?;
            id = text_of(last, "id")?;
        }
        all.extend(page);
        if done {
            return Ok(all);
        }
    }
}

async fn price_list_items(
    c: &mut PgConnection,
    scope: &CommerceOverviewScope,
) -> Result<Vec<Value>, Error> {
    let mut all = Vec::new();
    let mut guard: Option<String> = None;
    let mut list = String::new();
    let mut ordinal: i64 = 0;
    loop {
        let page = rows(
            c,
            SQL_PRICE_LIST_ITEMS,
            &[
                company(scope),
                text(&guard),
                OverviewBind::Needed(list.clone()),
                OverviewBind::Count(ordinal),
                OverviewBind::Page,
            ],
        )
        .await?;
        let done = page.len() < PAGE as usize;
        if let Some(last) = page.last() {
            guard = Some(text_of(last, "price_list_id")?);
            list = guard.clone().unwrap_or_default();
            ordinal = last
                .get("ordinal")
                .and_then(Value::as_i64)
                .ok_or_else(unavailable)?;
        }
        all.extend(page);
        if done {
            return Ok(all);
        }
    }
}

/// TS `commerceOverview`: settings gate first (409 when unconfigured),
/// then every scoped list. Field order and names are the TS return shape.
pub async fn commerce_overview(
    c: &mut PgConnection,
    scope: &CommerceOverviewScope,
) -> Result<Value, Error> {
    let mut settings = rows(c, SQL_SETTINGS_IMAGE, &[company(scope)]).await?;
    if settings.is_empty() {
        settings = rows(c, SQL_SETTINGS_DEFAULTS, &[company(scope)]).await?;
    }
    let config = settings.into_iter().next().ok_or_else(setup_required)?;
    let currency = text_of(&config, "currency")?;
    let orders = match &scope.order_kinds {
        Some(kinds) => {
            rows(
                c,
                SQL_ORDERS_PAGE,
                &[
                    company(scope),
                    text(&scope.branch_id),
                    text(&scope.branch_id),
                    text(&scope.department_id),
                    text(&scope.department_id),
                    OverviewBind::Needed(kinds.clone()),
                ],
            )
            .await?
        }
        None => {
            rows(
                c,
                SQL_ORDERS_FALLBACK,
                &[
                    company(scope),
                    text(&scope.branch_id),
                    text(&scope.branch_id),
                    text(&scope.department_id),
                    text(&scope.department_id),
                ],
            )
            .await?
        }
    };
    let products = rows(c, SQL_PRODUCTS, &[company(scope)]).await?;
    let parties = rows(c, SQL_PARTIES, &[company(scope)]).await?;
    let warehouses = rows(c, SQL_WAREHOUSES, &[company(scope), text(&scope.branch_id)]).await?;
    let stock = rows(c, SQL_STOCK, &[company(scope), text(&scope.branch_id)]).await?;
    let moves = rows(c, SQL_MOVES, &[company(scope), text(&scope.branch_id)]).await?;
    let nodes = rows(c, SQL_NODES, &[company(scope), text(&scope.branch_id)]).await?;
    let lists = price_lists(c, scope).await?;
    let items = price_list_items(c, scope).await?;
    Ok(json!({
        "orders": orders,
        "products": products,
        "parties": parties,
        "warehouses": warehouses,
        "stock": stock,
        "moves": moves,
        "nodes": nodes,
        "currency": currency,
        "priceLists": lists,
        "priceListItems": items,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commerce_overview_sql_is_read_only_and_company_scoped() {
        for sql in [
            SQL_ORDERS_PAGE,
            SQL_ORDERS_FALLBACK,
            SQL_PRODUCTS,
            SQL_PARTIES,
            SQL_WAREHOUSES,
            SQL_STOCK,
            SQL_MOVES,
            SQL_NODES,
            SQL_SETTINGS_IMAGE,
            SQL_SETTINGS_DEFAULTS,
            SQL_PRICE_LISTS,
            SQL_PRICE_LIST_ITEMS,
        ] {
            let upper = sql.to_ascii_uppercase();
            assert!(upper.starts_with("SELECT"), "{sql}");
            for word in [" INSERT ", " UPDATE ", " DELETE "] {
                assert!(!upper.contains(word), "{sql}");
            }
            assert!(upper.contains("COMPANY_ID"), "{sql}");
        }
        assert_eq!(SQL_ORDERS_PAGE.matches("$").count(), 6);
        assert_eq!(SQL_PRICE_LISTS.matches("$").count(), 7);
        assert_eq!(SQL_PRICE_LIST_ITEMS.matches("$").count(), 5);
        assert!(SQL_STOCK.contains("SUM(r.quantity_milli)::bigint"));
        assert!(SQL_ORDERS_PAGE.contains("LIMIT 250"));
        assert!(SQL_MOVES.contains("LIMIT 100"));
    }
}
