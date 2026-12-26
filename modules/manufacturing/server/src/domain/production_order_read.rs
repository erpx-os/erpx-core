use crate::domain::bom::{MAX_SAFE_INTEGER, identifier, nonnegative, positive, text_trimmed};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Serialize;

pub const MAX_ORDERS: usize = 200;

pub const ORDERS_SQL: &str = "SELECT o.id,o.specification_id,o.specification_version,s.name AS specification_name,o.planned_quantity_milli,o.status,o.version,o.warehouse_id,o.updated_at FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id AND s.company_id=o.company_id WHERE o.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$2) ORDER BY o.updated_at DESC,o.id DESC LIMIT $3";

pub const ORDER_BY_ID_SQL: &str = "SELECT o.id,o.specification_id,o.specification_version,s.name AS specification_name,o.planned_quantity_milli,o.status,o.version,o.warehouse_id,o.updated_at FROM manufacturing_orders o JOIN manufacturing_specifications s ON s.id=o.specification_id AND s.company_id=o.company_id WHERE o.id=$1 AND o.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$3) ORDER BY o.updated_at DESC,o.id DESC LIMIT 2";

pub fn source_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MANUFACTURING_ORDER_READ_SOURCE_INVALID",
        "The current manufacturing order source is invalid.",
    )
}

pub fn limit_exceeded() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MANUFACTURING_ORDER_READ_LIMIT",
        "This manufacturing order read exceeds its bounded limit.",
    )
}

pub fn order_id_invalid() -> BusinessError {
    BusinessError::invalid(
        "MANUFACTURING_ORDER_READ_REQUEST_INVALID",
        "Use a bounded Manufacturing order id.",
    )
}

pub fn validate_order_id(value: &str) -> Result<(), BusinessError> {
    if !identifier(value) {
        return Err(order_id_invalid());
    }
    Ok(())
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct ProductionOrderRow {
    pub id: String,
    pub specification_id: String,
    pub specification_version: i64,
    pub specification_name: String,
    pub planned_quantity_milli: i64,
    pub status: String,
    pub version: i64,
    pub warehouse_id: String,
    pub updated_at: i64,
}

impl ProductionOrderRow {
    pub fn validate_source(&self) -> Result<(), BusinessError> {
        if !identifier(&self.id)
            || !identifier(&self.specification_id)
            || !positive(self.specification_version)
            || !text_trimmed(&self.specification_name, 1, 160)
            || !positive(self.planned_quantity_milli)
            || !matches!(
                self.status.as_str(),
                "planned"
                    | "reserved"
                    | "in_progress"
                    | "awaiting_qc"
                    | "qc_failed"
                    | "completed"
                    | "cancelled"
            )
            || !positive(self.version)
            || !identifier(&self.warehouse_id)
            || !nonnegative(self.updated_at)
            || self.specification_version > MAX_SAFE_INTEGER
            || self.planned_quantity_milli > MAX_SAFE_INTEGER
            || self.version > MAX_SAFE_INTEGER
            || self.updated_at > MAX_SAFE_INTEGER
        {
            return Err(source_invalid());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row() -> ProductionOrderRow {
        ProductionOrderRow {
            id: "order-1".into(),
            specification_id: "spec-1".into(),
            specification_version: 3,
            specification_name: "Bounded assembly".into(),
            planned_quantity_milli: 10_000,
            status: "planned".into(),
            version: 1,
            warehouse_id: "warehouse-1".into(),
            updated_at: 1_700_000_000_000,
        }
    }

    #[test]
    fn row_serializes_to_the_port_order_shape() {
        assert_eq!(
            serde_json::to_value(row()).unwrap(),
            serde_json::json!({
                "id": "order-1",
                "specification_id": "spec-1",
                "specification_version": 3,
                "specification_name": "Bounded assembly",
                "planned_quantity_milli": 10_000,
                "status": "planned",
                "version": 1,
                "warehouse_id": "warehouse-1",
                "updated_at": 1_700_000_000_000i64,
            })
        );
    }

    #[test]
    fn row_validation_accepts_every_port_status_and_rejects_malformed_rows() {
        for status in [
            "planned",
            "reserved",
            "in_progress",
            "awaiting_qc",
            "qc_failed",
            "completed",
            "cancelled",
        ] {
            let mut candidate = row();
            candidate.status = status.into();
            assert_eq!(candidate.validate_source(), Ok(()), "status={status}");
        }
        for bad in [
            ProductionOrderRow {
                id: String::new(),
                ..row()
            },
            ProductionOrderRow {
                specification_id: "bad\0id".into(),
                ..row()
            },
            ProductionOrderRow {
                specification_version: 0,
                ..row()
            },
            ProductionOrderRow {
                specification_name: " padded ".into(),
                ..row()
            },
            ProductionOrderRow {
                specification_name: String::new(),
                ..row()
            },
            ProductionOrderRow {
                planned_quantity_milli: 0,
                ..row()
            },
            ProductionOrderRow {
                status: "released".into(),
                ..row()
            },
            ProductionOrderRow {
                version: 0,
                ..row()
            },
            ProductionOrderRow {
                warehouse_id: String::new(),
                ..row()
            },
            ProductionOrderRow {
                updated_at: -1,
                ..row()
            },
        ] {
            assert_eq!(bad.validate_source(), Err(source_invalid()));
        }
    }

    #[test]
    fn order_id_scope_is_bounded() {
        assert!(validate_order_id("order-1").is_ok());
        assert!(validate_order_id("order_1").is_ok());
        assert_eq!(validate_order_id(""), Err(order_id_invalid()));
        assert_eq!(validate_order_id("bad\0id"), Err(order_id_invalid()));
        assert_eq!(validate_order_id(&"x".repeat(201)), Err(order_id_invalid()));
    }

    #[test]
    fn owner_sql_is_scoped_read_only_and_bounded() {
        assert!(
            ORDERS_SQL.contains("WHERE o.company_id=$1 AND ($2::text IS NULL OR o.branch_id=$2)")
        );
        assert!(ORDERS_SQL.contains("ORDER BY o.updated_at DESC,o.id DESC LIMIT $3"));
        assert!(ORDER_BY_ID_SQL.contains(
            "WHERE o.id=$1 AND o.company_id=$2 AND ($3::text IS NULL OR o.branch_id=$3)"
        ));
        assert!(ORDER_BY_ID_SQL.contains("LIMIT 2"));
        for sql in [ORDERS_SQL, ORDER_BY_ID_SQL] {
            assert!(sql.starts_with("SELECT "), "{sql}");
            assert!(sql.contains("JOIN manufacturing_specifications s ON s.id=o.specification_id AND s.company_id=o.company_id"), "{sql}");
            assert!(!sql.contains(';'), "{sql}");
            for write in ["INSERT", "UPDATE ", "DELETE", "FOR UPDATE"] {
                assert!(!sql.contains(write), "{sql}");
            }
        }
    }
}
