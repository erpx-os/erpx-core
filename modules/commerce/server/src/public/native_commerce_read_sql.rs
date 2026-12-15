pub use crate::adapters::native_commerce_read_sql::{
    NativeCommerceReadStatement, RD_MFG_EXISTING_POSTING_CONFIRMATION_IMAGE,
    RD_MFG_EXISTING_POSTING_SCHEMA, RD_MFG_EXISTING_RECEIPT_IMAGE,
    RD_MFG_EXISTING_SETTINGS_IMAGE, RD_MFG_INITIALIZED_RECEIPT, RD_C360_TIMELINE_METRIC_MONTH,
    RD_C360_TIMELINE_METRIC_SOURCE, RD_CURRENCY_BY_COMPANY, RD_PMS_SETTINGS_EXISTS,
    RD_PMS_WAREHOUSE_ACTIVE, RD_POLICY_COMMERCE_ORDER, RD_POLICY_COMMERCE_ORDER_DELIVERY,
    RD_POLICY_COMMERCE_RETURN, RD_POLICY_FULFILLMENT, RD_POLICY_PRODUCT, RD_POLICY_PURCHASE_ORDER,
    RD_POLICY_PURCHASE_ORDER_DESCRIPTOR, RD_POLICY_PURCHASE_RECEIPT, RD_POLICY_SALES_DELIVERY,
    RD_POSTING_MAPPING_STATE, RD_PRODUCT_ACTIVE, RD_PRODUCT_ACTIVE_OPTIONS,
    RD_PRODUCT_MASTER_DETAIL, RD_PRODUCT_MASTER_ROWS, RD_PRODUCT_PAGE_ROWS, RD_PRODUCT_POINT,
    RD_PURCHASE_ASSERTION_EVAL, RD_PURCHASE_OBSERVATION_EVAL, RD_PURCHASE_SCOPE_ALLOWED,
    RD_PURCHASE_SOURCE_ORDER, RD_SETTINGS_BY_COMPANY, RD_HOSPITALITY_SETUP_COMMERCE,
    RD_HOSPITALITY_SETUP_PRODUCTS, RD_HOSPITALITY_SETUP_STOCK, RD_POS_CORE_CATALOG_PRODUCT,
    RD_WAREHOUSE_ACTIVE, RD_WORKSPACE_ORDER_EXISTS,
    RD_WAREHOUSE_BRANCH_ACTIVE, RD_WAREHOUSE_MASTER_ROWS, RD_WAREHOUSE_PAGE_ROWS,
    RD_WAREHOUSES_ACTIVE, lock_support_order_attachment_sources,
    plan_commerce_dynamic, read_statement, supplier_bill_receipt_ids,
    support_order_attachment_source_image,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// Every re-exported `RD_POLICY_*` kind composition dispatches
    /// Files attachment-policy fact reads through resolves via the
    /// public `read_statement` with its exact two binds
    /// `(target_id, company_id)`.
    #[test]
    fn policy_kinds_resolve_with_two_binds() {
        for (kind, literal) in [
            (RD_POLICY_PRODUCT, "commerce_rd_policy_product"),
            (
                RD_POLICY_PURCHASE_RECEIPT,
                "commerce_rd_policy_purchase_receipt",
            ),
            (
                RD_POLICY_PURCHASE_ORDER,
                "commerce_rd_policy_purchase_order",
            ),
            (RD_POLICY_FULFILLMENT, "commerce_rd_policy_fulfillment"),
            (
                RD_POLICY_SALES_DELIVERY,
                "commerce_rd_policy_sales_delivery",
            ),
            (
                RD_POLICY_COMMERCE_ORDER,
                "commerce_rd_policy_commerce_order",
            ),
            (
                RD_POLICY_COMMERCE_ORDER_DELIVERY,
                "commerce_rd_policy_commerce_order_delivery",
            ),
            (
                RD_POLICY_COMMERCE_RETURN,
                "commerce_rd_policy_commerce_return",
            ),
            (
                RD_POLICY_PURCHASE_ORDER_DESCRIPTOR,
                "commerce_rd_policy_purchase_order_descriptor",
            ),
        ] {
            assert_eq!(kind, literal);
            let plan = read_statement(kind).expect("policy read");
            assert_eq!(plan.kind, kind);
            assert_eq!(plan.bind_count, 2, "{kind}");
            assert_eq!(plan.sql.matches('?').count(), 2, "{kind}");
            assert!(plan.sql.starts_with("SELECT "), "{kind}");
            assert!(!plan.sql.contains(';'), "{kind}");
        }
    }

    /// Borrowed C360 timeline kinds are named for composition matching but
    /// must never resolve as static statements (flag-dependent SQL/binds).
    #[test]
    fn c360_timeline_kinds_are_named_but_fail_closed() {
        assert_eq!(RD_C360_TIMELINE_METRIC_MONTH, "c360_rd_timeline_metric_month");
        assert_eq!(RD_C360_TIMELINE_METRIC_SOURCE, "c360_rd_timeline_metric_source");
        assert!(read_statement(RD_C360_TIMELINE_METRIC_MONTH).is_none());
        assert!(read_statement(RD_C360_TIMELINE_METRIC_SOURCE).is_none());
    }
}
