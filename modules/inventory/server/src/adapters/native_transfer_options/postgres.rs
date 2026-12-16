//! In-crate Postgres implementation of the Commerce options port.
//!
//! Each statement is the byte-identical owner SQL retained from the
//! replaced TypeScript chain (`inventory-transfers.ts` fanning out to
//! the Commerce owner sources), with only `?` numbered into sqlx
//! placeholders and a `jsonb` transport wrapper. The port runs on
//! the caller's connection: no transaction is opened here and no
//! predicate is accepted from a caller.

use crate::adapters::native_transfer_options::application::{
    TransferOptionsCommerceData, TransferOptionsReadPort,
};
use crate::adapters::native_transfer_options::domain::unavailable;
use erpx_platform_runtime_server::public::http_support::serde_json::Value;
use erpx_platform_runtime_server::public::postgres::{PgTransactionError, PgWorkFuture};
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{AssertSqlSafe, PgConnection};

/// Retained Commerce kind for the active-warehouse options read.
pub const WAREHOUSES_KIND: &str = "commerce_rd_transfer_active_warehouses";
/// Retained Commerce kind for the available-stock options read.
pub const STOCK_KIND: &str = "commerce_rd_transfer_stock_available";

/// `commerce_rd_transfer_active_warehouses` — binds `[company_id]`.
pub const SQL_WAREHOUSES_ACTIVE: &str = "SELECT id,name,branch_id FROM commerce_warehouses WHERE company_id=? AND status='active' ORDER BY name";
/// `commerce_rd_transfer_stock_available` — binds
/// `[company_id, branch_id, branch_id]`.
pub const SQL_STOCK_AVAILABLE: &str = r#"SELECT s.*,GREATEST(0,s.quantity_milli-GREATEST(inventory_quarantined_quantity(s.warehouse_id,s.product_id),COALESCE((SELECT SUM(r.quantity_milli) FROM inventory_active_reservations r WHERE r.warehouse_id=s.warehouse_id AND r.product_id=s.product_id),0))) available_milli,p.sku,p.name,p.unit,p.tracking_mode FROM (SELECT "warehouse_id","product_id","quantity_milli","value_minor","version" FROM commerce_stock) s JOIN commerce_products p ON p.id=s.product_id JOIN commerce_warehouses w ON w.id=s.warehouse_id WHERE w.company_id=? AND w.status='active' AND p.status='active' AND s.quantity_milli>0 AND (?::text IS NULL OR w.branch_id=?) ORDER BY p.sku"#;

type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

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

fn rows_statement(inner_sql: &str, alias: &str) -> String {
    format!(
        "SELECT COALESCE(jsonb_agg(to_jsonb({alias})),'[]'::jsonb)::text \
         FROM ({inner_sql}) {alias}"
    )
}

/// Numbered active-warehouses statement wrapped for `Vec<Value>`.
pub fn warehouses_statement() -> String {
    rows_statement(&numbered(SQL_WAREHOUSES_ACTIVE), "__transfer_warehouses")
}

/// Numbered available-stock statement wrapped for `Vec<Value>`.
pub fn stock_statement() -> String {
    rows_statement(&numbered(SQL_STOCK_AVAILABLE), "__transfer_stock")
}

async fn rows(
    connection: &mut PgConnection,
    sql: &str,
    binds: &[Option<String>],
) -> TxResult<Vec<Value>> {
    let mut query = sqlx::query_scalar::<_, String>(AssertSqlSafe(sql));
    for bind in binds {
        query = match bind {
            Some(text) => query.bind(text.clone()),
            None => query.bind(Option::<String>::None),
        };
    }
    let text: String = query
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| PgTransactionError::Business(unavailable()))?;
    serde_json::from_str(&text).map_err(|_| PgTransactionError::Business(unavailable()))
}

/// In-crate Commerce options reader bound by composition: active
/// warehouses `[company]` and available stock
/// `[company, branch, branch]`.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PgTransferOptionsReadPort;

impl PgTransferOptionsReadPort {
    pub fn new() -> Self {
        Self
    }
}

impl TransferOptionsReadPort for PgTransferOptionsReadPort {
    fn warehouses_stock<'a>(
        &'a self,
        connection: &'a mut PgConnection,
        company: &'a str,
        branch: Option<&'a str>,
    ) -> PgWorkFuture<'a, TransferOptionsCommerceData, BusinessError> {
        Box::pin(async move {
            let warehouses_sql = warehouses_statement();
            let warehouses = rows(connection, &warehouses_sql, &[Some(company.to_owned())]).await?;
            let branch_binds = [
                Some(company.to_owned()),
                branch.map(str::to_owned),
                branch.map(str::to_owned),
            ];
            let stock_sql = stock_statement();
            let stock = rows(connection, &stock_sql, &branch_binds).await?;
            Ok(TransferOptionsCommerceData { warehouses, stock })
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
            hash(SQL_WAREHOUSES_ACTIVE),
            "edc76c9d24c9a57920b4ef2d82290fd110bb1b3f7ea667935058c0f6c7aa50ce"
        );
        assert_eq!(
            hash(SQL_STOCK_AVAILABLE),
            "2390e15b85777bf18bd66c21b07918f8f3d49268f0c3c4af36bb2123f157a11e"
        );
        assert_eq!(WAREHOUSES_KIND, "commerce_rd_transfer_active_warehouses");
        assert_eq!(STOCK_KIND, "commerce_rd_transfer_stock_available");
        assert_eq!(SQL_WAREHOUSES_ACTIVE.matches('?').count(), 1);
        assert_eq!(SQL_STOCK_AVAILABLE.matches('?').count(), 3);
    }

    #[test]
    fn statements_number_placeholders_in_bind_order() {
        let warehouses = warehouses_statement();
        assert!(warehouses.contains("company_id=$1"));
        assert!(warehouses.contains("status='active' ORDER BY name"));
        assert!(!warehouses.contains('?'));
        assert_eq!(warehouses.matches('$').count(), 1);

        let stock = stock_statement();
        assert!(stock.contains("w.company_id=$1"));
        assert!(stock.contains("($2::text IS NULL OR w.branch_id=$3)"));
        assert!(!stock.contains('?'));
        assert_eq!(stock.matches('$').count(), 3);
    }

    #[test]
    fn pg_port_constructs_and_satisfies_its_trait() {
        fn options_port<T: TransferOptionsReadPort>() {}
        options_port::<PgTransferOptionsReadPort>();
        let port = PgTransferOptionsReadPort::new();
        let _port: &dyn TransferOptionsReadPort = &port;
        assert_eq!(PgTransferOptionsReadPort, PgTransferOptionsReadPort::new());
    }
}
