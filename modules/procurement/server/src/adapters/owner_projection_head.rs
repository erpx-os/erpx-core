//! Native-owned static Procurement owner projection heads.
//!
//! The TypeScript `quotedProjection` renderings in
//! `commerce-final-owner-projection-sources.ts` were the canonical
//! `procurement_bill_match_receipts`, `procurement_bill_matches` and
//! `procurement_request_orders` column projections. Their exact bytes now
//! live in this owner's JSON contract, bound into Rust with `include_str!`
//! and read by the TypeScript adapters through their native contract import.
//! No statement token remains in TypeScript; consumers keep their own
//! scope/authority filters and execute the composed statement in their
//! supplied transaction.

/// Native-owned SQL contract for the static Procurement owner projections.
pub const OWNER_PROJECTION_HEAD_SOURCES_JSON: &str =
    include_str!("owner-projection-head-sources.json");

#[derive(serde::Deserialize)]
struct OwnerProjectionSources {
    #[serde(rename = "procurementBillMatchReceipts")]
    procurement_bill_match_receipts: String,
    #[serde(rename = "procurementBillMatches")]
    procurement_bill_matches: String,
    #[serde(rename = "procurementRequestOrders")]
    procurement_request_orders: String,
}

static SOURCES: std::sync::OnceLock<OwnerProjectionSources> = std::sync::OnceLock::new();

fn sources() -> &'static OwnerProjectionSources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(OWNER_PROJECTION_HEAD_SOURCES_JSON)
            .expect("procurement owner projection head SQL contract must be valid JSON")
    })
}

/// Frozen `procurement_bill_match_receipts` column projection.
pub fn procurement_bill_match_receipts_projection() -> &'static str {
    &sources().procurement_bill_match_receipts
}

/// Frozen `procurement_bill_matches` column projection.
pub fn procurement_bill_matches_projection() -> &'static str {
    &sources().procurement_bill_matches
}

/// Frozen `procurement_request_orders` column projection.
pub fn procurement_request_orders_projection() -> &'static str {
    &sources().procurement_request_orders
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED_RECEIPTS: &str = "SELECT \"id\",\"match_id\",\"fulfillment_id\",\"captured_version\",\"active\" FROM procurement_bill_match_receipts";
    const EXPECTED_BILL_MATCHES: &str = "SELECT \"id\",\"company_id\",\"branch_id\",\"department_id\",\"order_id\",\"fulfillment_id\",\"supplier_id\",\"currency\",\"chart_id\",\"clearing_account_id\",\"payable_account_id\",\"tax_account_id\",\"reference\",\"invoice_date\",\"due_date\",\"evidence\",\"expected_subtotal_minor\",\"subtotal_minor\",\"tax_minor\",\"quantity_matches\",\"variance_account_id\",\"reviewed_by\",\"review_reason\",\"invoice_id\",\"status\",\"version\",\"created_by\",\"created_at\",\"updated_at\" FROM procurement_bill_matches";
    const EXPECTED_REQUEST_ORDERS: &str = "SELECT \"request_id\",\"order_id\",\"rfq_id\",\"request_version\",\"request_evidence_version\",\"linked_by\",\"created_at\" FROM procurement_request_orders";
    const TS_HELPER: &str = include_str!("commerce-final-owner-projection-sources.ts");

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
        assert_eq!(
            OWNER_PROJECTION_HEAD_SOURCES_JSON
                .matches("SELECT ")
                .count(),
            3
        );
    }

    #[test]
    fn typescript_helper_carries_no_statement_token() {
        assert!(!TS_HELPER.contains("SELECT "));
        assert!(!TS_HELPER.contains("quotedProjection"));
        assert!(TS_HELPER.contains("owner-projection-head-sources.json"));
        assert!(TS_HELPER.contains("export const commerceFinalOwnerProjectionSources"));
        assert!(TS_HELPER.contains("procurement_bill_match_receipts"));
        assert!(TS_HELPER.contains("procurement_bill_matches"));
        assert!(TS_HELPER.contains("procurement_request_orders"));
        assert!(!TS_HELPER.contains(".prepare("));
        assert!(!TS_HELPER.contains(".bind("));
    }
}
