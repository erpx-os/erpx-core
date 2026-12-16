//! Native-owned static Inventory owner projection heads.
//!
//! The TypeScript `commercialOwnerProjectionSources` literals and
//! `inventoryLedgerProjectionSql` were the canonical `commerce_stock`,
//! `inventory_counts`, `inventory_ledger`, `inventory_lot_balances`,
//! `inventory_lots` and `inventory_order_reservations` column projections.
//! Their exact bytes now live in this owner's JSON contract, bound into
//! Rust with `include_str!` and read by the TypeScript adapters through
//! their native contract import. No statement token remains in TypeScript;
//! consumers keep their own scope/authority filters and execute the
//! composed statement in their supplied transaction.

/// Native-owned SQL contract for the static Inventory owner projections.
pub const OWNER_PROJECTION_HEAD_SOURCES_JSON: &str =
    include_str!("owner-projection-head-sources.json");

#[derive(serde::Deserialize)]
struct OwnerProjectionSources {
    #[serde(rename = "commerceStock")]
    commerce_stock: String,
    #[serde(rename = "inventoryCounts")]
    inventory_counts: String,
    #[serde(rename = "inventoryLedger")]
    inventory_ledger: String,
    #[serde(rename = "inventoryLotBalances")]
    inventory_lot_balances: String,
    #[serde(rename = "inventoryLots")]
    inventory_lots: String,
    #[serde(rename = "inventoryOrderReservations")]
    inventory_order_reservations: String,
}

static SOURCES: std::sync::OnceLock<OwnerProjectionSources> = std::sync::OnceLock::new();

fn sources() -> &'static OwnerProjectionSources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(OWNER_PROJECTION_HEAD_SOURCES_JSON)
            .expect("inventory owner projection head SQL contract must be valid JSON")
    })
}

/// Frozen `commerce_stock` column projection.
pub fn commerce_stock_projection() -> &'static str {
    &sources().commerce_stock
}

/// Frozen `inventory_counts` column projection.
pub fn inventory_counts_projection() -> &'static str {
    &sources().inventory_counts
}

/// Frozen `inventory_ledger` column projection.
pub fn inventory_ledger_projection() -> &'static str {
    &sources().inventory_ledger
}

/// Frozen `inventory_lot_balances` column projection.
pub fn inventory_lot_balances_projection() -> &'static str {
    &sources().inventory_lot_balances
}

/// Frozen `inventory_lots` column projection.
pub fn inventory_lots_projection() -> &'static str {
    &sources().inventory_lots
}

/// Frozen `inventory_order_reservations` column projection.
pub fn inventory_order_reservations_projection() -> &'static str {
    &sources().inventory_order_reservations
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn sha(value: &str) -> String {
        Sha256::digest(value.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    const TS_COMMERCIAL: &str = include_str!("commercial-owner-projection-sources.ts");
    const TS_LEDGER: &str = include_str!("inventory-read-projections.ts");

    #[test]
    fn contract_is_byte_exact_to_the_retired_typescript_literals() {
        for (sql, expected, hash, len, table) in [
            (
                commerce_stock_projection(),
                "SELECT \"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM commerce_stock",
                "35e422956bea55c7dbad89cc6bb2825a48de64d9f4b1f924c3b2b2773ae2a7e7",
                95,
                "commerce_stock",
            ),
            (
                inventory_counts_projection(),
                "SELECT \"id\",\"company_id\",\"branch_id\",\"warehouse_id\",\"number\",\"count_date\",\"reason\",\"status\",\"version\",\"net_value_minor\",\"created_by\",\"prepared_by\",\"approved_by\",\"review_reason\",\"submitted_at\",\"posted_at\",\"journal_id\",\"created_at\",\"updated_at\",\"quality_hold_id\" FROM inventory_counts",
                "ddaa837f810154167ccafefa207ebf3227040c6bee9ed604655e467ec8533dda",
                282,
                "inventory_counts",
            ),
            (
                inventory_ledger_projection(),
                "SELECT \"id\",\"warehouse_id\",\"product_id\",\"quantity_milli\",\"value_minor\",\"created_at\",\"movement_date\",\"source_type\",\"source_id\",\"source_number\" FROM inventory_ledger",
                "0b24b7ac6fe739b960e35c257b0f1ea09d0cb9039e89d31bc186206cb8aeaa14",
                163,
                "inventory_ledger",
            ),
            (
                inventory_lot_balances_projection(),
                "SELECT \"lot_id\",\"warehouse_id\",\"quantity_milli\",\"value_minor\",\"version\" FROM inventory_lot_balances",
                "e12c2830dddb972576885ca034103f8f7feede6ecdc1ed3da80400d78393543f",
                99,
                "inventory_lot_balances",
            ),
            (
                inventory_lots_projection(),
                "SELECT \"id\",\"company_id\",\"product_id\",\"tracking_mode\",\"lot_code\",\"serial_number\",\"manufactured_date\",\"expiry_date\",\"status\",\"created_by\",\"created_at\",\"version\" FROM inventory_lots",
                "6bfe181fc806f017ae9475c961c8c2fa2fe8612b84e4d080c17bbdcfdbecf674",
                179,
                "inventory_lots",
            ),
            (
                inventory_order_reservations_projection(),
                "SELECT \"id\",\"order_line_id\",\"warehouse_id\",\"product_id\",\"quantity_milli\",\"consumed_milli\",\"released_milli\",\"expires_at\",\"created_by\",\"reason\",\"release_reason\",\"created_at\" FROM inventory_order_reservations",
                "5d8e9e205f7a9bb82a9165bc3356e2793f9c0f132a170cd8ad617cb0aea9f420",
                205,
                "inventory_order_reservations",
            ),
        ] {
            assert_eq!(sql, expected);
            assert_eq!(sha(sql), hash);
            assert_eq!(sql.len(), len);
            assert_eq!(sql.matches("SELECT ").count(), 1);
            assert!(sql.starts_with("SELECT \""));
            assert!(sql.ends_with(&format!(" FROM {table}")));
            for write in [
                "INSERT INTO",
                "DELETE FROM",
                "UPDATE ",
                "FOR UPDATE",
                "LOCK TABLE",
            ] {
                assert!(!sql.contains(write));
            }
        }
        assert_eq!(
            OWNER_PROJECTION_HEAD_SOURCES_JSON
                .matches("SELECT ")
                .count(),
            6
        );
    }

    #[test]
    fn typescript_helpers_carry_no_statement_token() {
        for ts in [TS_COMMERCIAL, TS_LEDGER] {
            assert!(!ts.contains("SELECT "));
            assert!(ts.contains("owner-projection-head-sources.json"));
            assert!(!ts.contains(".prepare("));
            assert!(!ts.contains(".bind("));
        }
        assert!(TS_COMMERCIAL.contains("export const commercialOwnerProjectionSources"));
        assert!(TS_COMMERCIAL.contains("inventory_ledger: inventoryLedgerProjectionSql"));
        assert!(TS_LEDGER.contains("export const inventoryLedgerProjectionSql"));
    }
}
