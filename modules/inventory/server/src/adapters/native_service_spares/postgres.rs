//! In-crate Postgres implementation of the Commerce stock port.
//!
//! The statement is the byte-identical owner SQL retained from the
//! replaced TypeScript chain (`inventory-consumption.ts` fanning out
//! to the Commerce consumption sources), with only `?` numbered into
//! sqlx placeholders and a `jsonb` transport wrapper. The port runs
//! on the caller's connection: no transaction is opened here and no
//! predicate is accepted from a caller.

use crate::adapters::native_service_spares::application::ServiceSparesStockPort;
use crate::adapters::native_service_spares::domain::unavailable;
use erpx_platform_runtime_server::public::http_support::serde_json::{self, Value};
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{AssertSqlSafe, PgConnection};

/// Retained Commerce kind for the available-stock rows read.
pub const STOCK_KIND: &str = "commerce_rd_stock_available_rows";

/// `commerce_rd_stock_available_rows` — binds `[company_id, branch_id]`.
pub const SQL_STOCK_AVAILABLE_ROWS: &str = r#"SELECT w.id warehouse_id,w.name warehouse_name,p.id product_id,p.sku,p.name product_name,p.unit,p.tracking_mode,
  GREATEST(0,s.quantity_milli-COALESCE((SELECT SUM(r.quantity_milli) FROM inventory_active_reservations r WHERE r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id),0)
  -inventory_quarantined_quantity(s.warehouse_id,s.product_id)) available_milli
  FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s JOIN commerce_warehouses w ON w.id=s.warehouse_id JOIN commerce_products p ON p.id=s.product_id
  WHERE w.company_id=? AND p.company_id=w.company_id AND w.branch_id=? AND w.status='active' AND p.status='active' AND s.quantity_milli>0
  ORDER BY w.name,p.sku LIMIT 200"#;

/// Number the retained `?` placeholders in bind order.
fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 16);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

/// Numbered available-stock statement wrapped for `Vec<Value>`.
pub fn stock_statement() -> String {
    let inner_sql = numbered(SQL_STOCK_AVAILABLE_ROWS);
    format!(
        "SELECT COALESCE(jsonb_agg(to_jsonb(__spares_stock)),'[]'::jsonb)::text \
         FROM ({inner_sql}) __spares_stock"
    )
}

/// In-crate Commerce stock reader bound by composition: available
/// stock rows `[company_id, branch_id]`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PgServiceSparesStockPort;

impl PgServiceSparesStockPort {
    pub fn new() -> Self {
        Self
    }
}

impl ServiceSparesStockPort for PgServiceSparesStockPort {
    fn stock<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        branch: &'a str,
    ) -> PgWorkFuture<'a, Vec<Value>, BusinessError> {
        Box::pin(async move {
            let sql = stock_statement();
            let text: String = sqlx::query_scalar(AssertSqlSafe(sql.as_str()))
                .bind(company.to_owned())
                .bind(branch.to_owned())
                .fetch_one(&mut *connection)
                .await
                .map_err(|_| PgTransactionError::Business(unavailable()))?;
            let rows: Vec<Value> = serde_json::from_str(&text)
                .map_err(|_| PgTransactionError::Business(unavailable()))?;
            Ok(rows)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn hash(value: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(value.as_bytes());
        hasher
            .finalize()
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    #[test]
    fn owner_sql_is_the_byte_identical_retained_statement() {
        // Oracle: SHA-256 of the exact SQL text in `native_commerce_read_sql`.
        assert_eq!(
            hash(SQL_STOCK_AVAILABLE_ROWS),
            "ca971256d56c32b4e0552fd5238c5ce497504d3f5d2cb0b3fcafe3190dcddd3f"
        );
        assert_eq!(STOCK_KIND, "commerce_rd_stock_available_rows");
        assert_eq!(SQL_STOCK_AVAILABLE_ROWS.matches('?').count(), 2);
    }

    #[test]
    fn statement_numbers_placeholders_in_bind_order() {
        let stock = stock_statement();
        assert!(stock.contains("w.company_id=$1"));
        assert!(stock.contains("w.branch_id=$2"));
        assert!(!stock.contains('?'));
        assert_eq!(stock.matches('$').count(), 2);
    }

    #[test]
    fn pg_port_constructs_and_satisfies_its_trait() {
        fn stock_port<T: ServiceSparesStockPort>() {}
        stock_port::<PgServiceSparesStockPort>();
        let port = PgServiceSparesStockPort::new();
        let _port: &dyn ServiceSparesStockPort = &port;
        assert_eq!(
            PgServiceSparesStockPort::default(),
            PgServiceSparesStockPort::new()
        );
    }
}
