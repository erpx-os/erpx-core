//! Native-owned static Procurement owner projection heads.
//!
//! The frozen `procurement_bill_match_receipts`, `procurement_bill_matches`
//! and `procurement_request_orders` column projections live as consts below
//! and are planned as zero-bind fragment kinds in `native_read_sql.rs`. No
//! statement token remains in TypeScript; consumers keep their own
//! scope/authority filters and execute the composed statement in their
//! supplied transaction.

/// Frozen `procurement_bill_match_receipts` column projection.
pub const HEAD_BILL_MATCH_RECEIPTS: &str = "SELECT \"id\",\"match_id\",\"fulfillment_id\",\"captured_version\",\"active\" FROM procurement_bill_match_receipts";
/// Frozen `procurement_bill_matches` column projection.
pub const HEAD_BILL_MATCHES: &str = "SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"order_id\",\"fulfillment_id\",\"supplier_id\",\"currency\",\"chart_id\",\"clearing_account_id\",\"payable_account_id\",\"tax_account_id\",\"reference\",\"invoice_date\",\"due_date\",\"evidence\",\"expected_subtotal_minor\",\"subtotal_minor\",\"tax_minor\",\"quantity_matches\",\"variance_account_id\",\"reviewed_by\",\"review_reason\",\"invoice_id\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\" FROM procurement_bill_matches";
/// Frozen `procurement_request_orders` column projection.
pub const HEAD_REQUEST_ORDERS: &str = "SELECT \"request_id\",\"order_id\",\"rfq_id\",\"request_version\",\"request_evidence_version\",\"linked_by\",\"created_at\" FROM procurement_request_orders";

/// Frozen `procurement_bill_match_receipts` column projection.
pub fn procurement_bill_match_receipts_projection() -> &'static str {
    HEAD_BILL_MATCH_RECEIPTS
}

/// Frozen `procurement_bill_matches` column projection.
pub fn procurement_bill_matches_projection() -> &'static str {
    HEAD_BILL_MATCHES
}

/// Frozen `procurement_request_orders` column projection.
pub fn procurement_request_orders_projection() -> &'static str {
    HEAD_REQUEST_ORDERS
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED_RECEIPTS: &str = "SELECT \"id\",\"match_id\",\"fulfillment_id\",\"captured_version\",\"active\" FROM procurement_bill_match_receipts";
    const EXPECTED_BILL_MATCHES: &str = "SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"order_id\",\"fulfillment_id\",\"supplier_id\",\"currency\",\"chart_id\",\"clearing_account_id\",\"payable_account_id\",\"tax_account_id\",\"reference\",\"invoice_date\",\"due_date\",\"evidence\",\"expected_subtotal_minor\",\"subtotal_minor\",\"tax_minor\",\"quantity_matches\",\"variance_account_id\",\"reviewed_by\",\"review_reason\",\"invoice_id\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\" FROM procurement_bill_matches";
    const EXPECTED_REQUEST_ORDERS: &str = "SELECT \"request_id\",\"order_id\",\"rfq_id\",\"request_version\",\"request_evidence_version\",\"linked_by\",\"created_at\" FROM procurement_request_orders";

    #[test]
    fn contract_is_byte_exact_to_the_retired_typescript_literals() {
        for (sql, expected, len) in [
            (
                procurement_bill_match_receipts_projection(),
                EXPECTED_RECEIPTS,
                104usize,
            ),
            (
                procurement_bill_matches_projection(),
                EXPECTED_BILL_MATCHES,
                452,
            ),
            (
                procurement_request_orders_projection(),
                EXPECTED_REQUEST_ORDERS,
                141,
            ),
        ] {
            assert_eq!(sql, expected);
            assert_eq!(sql.len(), len);
            assert_eq!(sql.matches("SELECT ").count(), 1);
            assert!(sql.starts_with("SELECT \""));
            assert!(sql.contains(" FROM procurement_"));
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
        assert_eq!(HEAD_BILL_MATCH_RECEIPTS.matches("SELECT ").count(), 1);
        assert_eq!(HEAD_BILL_MATCHES.matches("SELECT ").count(), 1);
        assert_eq!(HEAD_REQUEST_ORDERS.matches("SELECT ").count(), 1);
    }

    #[test]
    fn typescript_facade_and_json_contract_are_retired() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for retired in [
            "src/adapters/commerce-final-owner-projection-sources.ts",
            "src/adapters/owner-projection-head-sources.json",
            "src/adapters/lock-plan-sources.json",
            "src/public/commerce-final-owner-projection-sources.ts",
        ] {
            assert!(
                !root.join(retired).exists(),
                "retired dual source must stay deleted: {retired}"
            );
        }
        assert_eq!(procurement_bill_match_receipts_projection(), HEAD_BILL_MATCH_RECEIPTS);
        assert_eq!(procurement_bill_matches_projection(), HEAD_BILL_MATCHES);
        assert_eq!(procurement_request_orders_projection(), HEAD_REQUEST_ORDERS);
    }
}
