//! Native-owned Ecommerce read-tail r33 statement contract.
//!
//! The purchase-boundary scope statements live here as inline owner
//! consts; a kind is a closed owner discriminator and no caller-supplied
//! SQL or relation name is accepted. The owner command-plan route returns
//! the frozen template and the TypeScript seam post-fills the named
//! runtime-owned fragments (the PMS scheduled-feature predicate, the
//! identity-access assignment read, and the commerce/finance settlement
//! projections) under the retired bridge validation, then prepares the
//! filled statement on the caller's open unit so binds, lock order and
//! transaction scope stay unchanged.
use std::sync::OnceLock;

/// Frozen file-allowed read (3 binds, post-fill).
pub const FILE_ALLOWED_READ: &str = r#"SELECT EXISTS(SELECT 1 FROM assignments assignment WHERE assignment.id=? AND assignment.company_id=? AND (jsonb_array_length(assignment.modules_json::jsonb)=0 OR assignment.modules_json::jsonb @> '["ecommerce"]'::jsonb)) AND {featurePredicate} allowed FROM (SELECT ?::text company_id) ecommerce_file"#;
/// Frozen file-reviewer read (9 binds, post-fill).
pub const FILE_REVIEWER_READ: &str = r#"SELECT ({assignmentRecordsReview} OR {assignmentCommerceApprove}) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) ecommerce_file_review"#;
/// Frozen purchase-release read (1 bind, post-fill).
pub const PURCHASE_RELEASE_READ: &str =
    r#"SELECT {featurePredicate} allowed FROM (SELECT ?::text company_id) ecommerce_release"#;
/// Frozen purchase module-assignment read (2 binds).
pub const PURCHASE_MODULE_ASSIGNMENT_READ: &str = r#"SELECT 1 FROM assignments WHERE id=? AND company_id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> '["ecommerce"]'::jsonb)"#;
/// Frozen purchase receipt read (5 binds).
pub const PURCHASE_RECEIPT_READ: &str = r#"SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?"#;
/// Frozen file-authority guard (6 binds, post-fill).
pub const FILE_AUTHORITY_GUARD: &str = r#"(SELECT {assignmentCommerceSales} FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) ecommerce_file_scope)"#;
/// Frozen file-review guard (9 binds, post-fill).
pub const FILE_REVIEW_GUARD: &str = r#"(SELECT ({assignmentRecordsReview} OR {assignmentCommerceApprove}) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) ecommerce_file_review)"#;
/// Frozen file-module guard (3 binds, post-fill).
pub const FILE_MODULE_GUARD: &str = r#"EXISTS(SELECT 1 FROM assignments WHERE id=? AND company_id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> '["ecommerce"]'::jsonb)) AND (SELECT {featurePredicate} FROM (SELECT ?::text company_id) ecommerce_file_release)"#;
/// Frozen package-obligations read (1 bind, post-fill).
pub const PACKAGE_OBLIGATIONS_READ: &str = r#"WITH scope AS(SELECT ?::text company_id),carts AS MATERIALIZED(SELECT cart.* FROM ecommerce_carts cart,scope WHERE cart.company_id=scope.company_id),checkouts AS MATERIALIZED(SELECT checkout.*,cart.company_id,cart.branch_id,cart.department_id,cart.party_id,cart.warehouse_id,cart.currency,cart.version current_cart_version FROM ecommerce_checkouts checkout JOIN carts cart ON cart.id=checkout.cart_id)
 SELECT 'channel' kind,channel.id,to_jsonb(channel) fact,channel.status NOT IN ('rejected','retired') OR NOT EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=channel.id AND audit.action=receipt.operation WHERE receipt.record_id=channel.id AND receipt.operation=CASE channel.status WHEN 'rejected' THEN 'ecommerce.channel.reject' WHEN 'retired' THEN 'ecommerce.channel.retire' END AND receipt.actor_id=channel.reviewed_by AND receipt.authority_json::jsonb->>'companyId'=channel.company_id AND receipt.result_json::jsonb->>'status'=channel.status AND (receipt.result_json::jsonb->>'version')::bigint<=channel.version) pending FROM ecommerce_channels channel,scope WHERE channel.company_id=scope.company_id
 UNION ALL SELECT 'listing',listing.id,to_jsonb(listing),listing.status NOT IN ('rejected','retired') OR product.id IS NULL OR product.company_id<>channel.company_id OR NOT EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=listing.id AND audit.action=receipt.operation WHERE receipt.record_id=listing.id AND receipt.operation=CASE listing.status WHEN 'rejected' THEN 'ecommerce.listing.reject' WHEN 'retired' THEN 'ecommerce.listing.retire' END AND receipt.actor_id=listing.reviewed_by AND receipt.authority_json::jsonb->>'companyId'=channel.company_id AND receipt.result_json::jsonb->>'status'=listing.status AND (receipt.result_json::jsonb->>'version')::bigint<=listing.version) OR NOT EXISTS(SELECT 1 FROM money_transaction_snapshots captured WHERE captured.company_id=channel.company_id AND captured.source_type='ecommerce_listing' AND captured.source_id=listing.id AND captured.amount_kind='unit_price' AND captured.currency=listing.currency AND captured.amount_units=listing.price_minor) FROM ecommerce_listings listing JOIN ecommerce_channels channel ON channel.id=listing.channel_id LEFT JOIN ({commerceProducts}) product ON product.id=listing.product_id CROSS JOIN scope WHERE channel.company_id=scope.company_id
 UNION ALL SELECT 'cart',cart.id,to_jsonb(cart),cart.status='open' OR channel.company_id IS DISTINCT FROM cart.company_id OR party.company_id IS DISTINCT FROM cart.company_id OR party.kind IS DISTINCT FROM 'customer' OR warehouse.company_id IS DISTINCT FROM cart.company_id OR warehouse.branch_id IS DISTINCT FROM cart.branch_id OR (cart.status='abandoned' AND (EXISTS(SELECT 1 FROM checkouts checkout WHERE checkout.cart_id=cart.id) OR NOT EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=cart.id AND audit.record_version=cart.version AND audit.action=receipt.operation WHERE receipt.record_id=cart.id AND receipt.operation='ecommerce.cart.abandon' AND receipt.authority_json::jsonb->>'companyId'=cart.company_id AND receipt.result_json::jsonb->>'status'='abandoned' AND receipt.result_json::jsonb->>'version'=cart.version::text))) OR cart.status='checked_out' AND NOT EXISTS(SELECT 1 FROM checkouts checkout WHERE checkout.cart_id=cart.id) FROM carts cart LEFT JOIN ecommerce_channels channel ON channel.id=cart.channel_id LEFT JOIN ({financeParties}) party ON party.id=cart.party_id LEFT JOIN ({commerceWarehouses}) warehouse ON warehouse.id=cart.warehouse_id
 UNION ALL SELECT 'cart-line',line.id,to_jsonb(line),listing.id IS NULL OR listing.channel_id<>cart.channel_id OR listing.product_id<>line.product_id OR listing.currency<>cart.currency OR listing.price_minor<>line.price_minor OR line.listing_version>listing.version OR line.listing_version<1 OR line.quantity_milli<=0 FROM ecommerce_cart_lines line JOIN carts cart ON cart.id=line.cart_id LEFT JOIN ecommerce_listings listing ON listing.id=line.listing_id
 UNION ALL SELECT 'checkout',checkout.id,to_jsonb(checkout),NOT COALESCE(checkout.id='ecommerce-checkout-'||checkout.cart_id AND checkout.sales_order_id='order-ecommerce-order-'||checkout.cart_id AND original.id=checkout.sales_order_id AND original.company_id=checkout.company_id AND original.kind='sales' AND original.branch_id=checkout.branch_id AND original.department_id IS NOT DISTINCT FROM checkout.department_id AND original.party_id=checkout.party_id AND original.warehouse_id=checkout.warehouse_id AND original.currency=checkout.currency AND checkout.current_cart_version=checkout.cart_version+1 AND checkout.sales_order_version<=original.version AND checkout.status=original.state AND checkout.status IN ('cancelled','fulfilled') AND EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=checkout.id AND audit.action=receipt.operation WHERE receipt.operation='ecommerce.checkout' AND receipt.record_id=checkout.id AND receipt.actor_id=checkout.created_by AND receipt.authority_json::jsonb->>'companyId'=checkout.company_id AND receipt.result_json::jsonb->>'cartId'=checkout.cart_id AND receipt.result_json::jsonb->>'salesOrderId'=checkout.sales_order_id) AND EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.operation='ecommerce.checkout.sync-fulfillment' AND receipt.record_id=checkout.id AND receipt.authority_json::jsonb->>'companyId'=checkout.company_id AND receipt.result_json::jsonb->>'status'=checkout.status AND (receipt.result_json::jsonb->>'version')::bigint<=checkout.version),false) OR EXISTS(SELECT 1 FROM ({commerceDeliveries}) delivery WHERE delivery.order_id=checkout.sales_order_id AND NOT EXISTS(SELECT 1 FROM ecommerce_fulfillment_links link WHERE link.checkout_id=checkout.id AND link.fulfillment_id=delivery.id)) FROM checkouts checkout LEFT JOIN ({commerceOrders}) original ON original.id=checkout.sales_order_id
 UNION ALL SELECT 'fulfillment-link',link.id,to_jsonb(link),delivery.id IS NULL OR delivery.order_id<>checkout.sales_order_id OR link.source_order_version>original.version OR link.status NOT IN ('partially_fulfilled','fulfilled') FROM ecommerce_fulfillment_links link JOIN checkouts checkout ON checkout.id=link.checkout_id LEFT JOIN ({commerceDeliveries}) delivery ON delivery.id=link.fulfillment_id LEFT JOIN ({commerceOrders}) original ON original.id=checkout.sales_order_id
 UNION ALL SELECT 'return-link',link.id,to_jsonb(link),returned.id IS NULL OR returned.order_id<>checkout.sales_order_id OR returned.fulfillment_id<>link.fulfillment_id OR delivery.order_id<>checkout.sales_order_id OR link.source_fulfillment_version>delivery.version OR NOT EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.record_id=checkout.id AND receipt.operation='ecommerce.checkout.request-return' AND receipt.authority_json::jsonb->>'companyId'=checkout.company_id AND receipt.result_json::jsonb->>'commerceReturnId'=link.commerce_return_id) FROM ecommerce_return_links link JOIN checkouts checkout ON checkout.id=link.checkout_id LEFT JOIN ({commerceReturns}) returned ON returned.id=link.commerce_return_id LEFT JOIN ({commerceDeliveries}) delivery ON delivery.id=link.fulfillment_id ORDER BY kind,id"#;

/// Native-owned r33 statement contract as JSON text. The parse test below
/// pins this rendering byte-identically to the inline consts above.
pub const ECOMMERCE_READ_TAIL_R33_SOURCES_JSON: &str = "{\"ecommerceFileAllowedRead\":\"SELECT EXISTS(SELECT 1 FROM assignments assignment WHERE assignment.id=? AND assignment.company_id=? AND (jsonb_array_length(assignment.modules_json::jsonb)=0 OR assignment.modules_json::jsonb @> '[\\\"ecommerce\\\"]'::jsonb)) AND {featurePredicate} allowed FROM (SELECT ?::text company_id) ecommerce_file\",\"ecommerceFileReviewerRead\":\"SELECT ({assignmentRecordsReview} OR {assignmentCommerceApprove}) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) ecommerce_file_review\",\"ecommercePurchaseReleaseRead\":\"SELECT {featurePredicate} allowed FROM (SELECT ?::text company_id) ecommerce_release\",\"ecommercePurchaseModuleAssignmentRead\":\"SELECT 1 FROM assignments WHERE id=? AND company_id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> '[\\\"ecommerce\\\"]'::jsonb)\",\"ecommercePurchaseReceiptRead\":\"SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?\",\"ecommerceFileAuthorityGuard\":\"(SELECT {assignmentCommerceSales} FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) ecommerce_file_scope)\",\"ecommerceFileReviewGuard\":\"(SELECT ({assignmentRecordsReview} OR {assignmentCommerceApprove}) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) ecommerce_file_review)\",\"ecommerceFileModuleGuard\":\"EXISTS(SELECT 1 FROM assignments WHERE id=? AND company_id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> '[\\\"ecommerce\\\"]'::jsonb)) AND (SELECT {featurePredicate} FROM (SELECT ?::text company_id) ecommerce_file_release)\",\"ecommercePackageObligationsRead\":\"WITH scope AS(SELECT ?::text company_id),carts AS MATERIALIZED(SELECT cart.* FROM ecommerce_carts cart,scope WHERE cart.company_id=scope.company_id),checkouts AS MATERIALIZED(SELECT checkout.*,cart.company_id,cart.branch_id,cart.department_id,cart.party_id,cart.warehouse_id,cart.currency,cart.version current_cart_version FROM ecommerce_checkouts checkout JOIN carts cart ON cart.id=checkout.cart_id)\\n SELECT 'channel' kind,channel.id,to_jsonb(channel) fact,channel.status NOT IN ('rejected','retired') OR NOT EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=channel.id AND audit.action=receipt.operation WHERE receipt.record_id=channel.id AND receipt.operation=CASE channel.status WHEN 'rejected' THEN 'ecommerce.channel.reject' WHEN 'retired' THEN 'ecommerce.channel.retire' END AND receipt.actor_id=channel.reviewed_by AND receipt.authority_json::jsonb->>'companyId'=channel.company_id AND receipt.result_json::jsonb->>'status'=channel.status AND (receipt.result_json::jsonb->>'version')::bigint<=channel.version) pending FROM ecommerce_channels channel,scope WHERE channel.company_id=scope.company_id\\n UNION ALL SELECT 'listing',listing.id,to_jsonb(listing),listing.status NOT IN ('rejected','retired') OR product.id IS NULL OR product.company_id<>channel.company_id OR NOT EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=listing.id AND audit.action=receipt.operation WHERE receipt.record_id=listing.id AND receipt.operation=CASE listing.status WHEN 'rejected' THEN 'ecommerce.listing.reject' WHEN 'retired' THEN 'ecommerce.listing.retire' END AND receipt.actor_id=listing.reviewed_by AND receipt.authority_json::jsonb->>'companyId'=channel.company_id AND receipt.result_json::jsonb->>'status'=listing.status AND (receipt.result_json::jsonb->>'version')::bigint<=listing.version) OR NOT EXISTS(SELECT 1 FROM money_transaction_snapshots captured WHERE captured.company_id=channel.company_id AND captured.source_type='ecommerce_listing' AND captured.source_id=listing.id AND captured.amount_kind='unit_price' AND captured.currency=listing.currency AND captured.amount_units=listing.price_minor) FROM ecommerce_listings listing JOIN ecommerce_channels channel ON channel.id=listing.channel_id LEFT JOIN ({commerceProducts}) product ON product.id=listing.product_id CROSS JOIN scope WHERE channel.company_id=scope.company_id\\n UNION ALL SELECT 'cart',cart.id,to_jsonb(cart),cart.status='open' OR channel.company_id IS DISTINCT FROM cart.company_id OR party.company_id IS DISTINCT FROM cart.company_id OR party.kind IS DISTINCT FROM 'customer' OR warehouse.company_id IS DISTINCT FROM cart.company_id OR warehouse.branch_id IS DISTINCT FROM cart.branch_id OR (cart.status='abandoned' AND (EXISTS(SELECT 1 FROM checkouts checkout WHERE checkout.cart_id=cart.id) OR NOT EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=cart.id AND audit.record_version=cart.version AND audit.action=receipt.operation WHERE receipt.record_id=cart.id AND receipt.operation='ecommerce.cart.abandon' AND receipt.authority_json::jsonb->>'companyId'=cart.company_id AND receipt.result_json::jsonb->>'status'='abandoned' AND receipt.result_json::jsonb->>'version'=cart.version::text))) OR cart.status='checked_out' AND NOT EXISTS(SELECT 1 FROM checkouts checkout WHERE checkout.cart_id=cart.id) FROM carts cart LEFT JOIN ecommerce_channels channel ON channel.id=cart.channel_id LEFT JOIN ({financeParties}) party ON party.id=cart.party_id LEFT JOIN ({commerceWarehouses}) warehouse ON warehouse.id=cart.warehouse_id\\n UNION ALL SELECT 'cart-line',line.id,to_jsonb(line),listing.id IS NULL OR listing.channel_id<>cart.channel_id OR listing.product_id<>line.product_id OR listing.currency<>cart.currency OR listing.price_minor<>line.price_minor OR line.listing_version>listing.version OR line.listing_version<1 OR line.quantity_milli<=0 FROM ecommerce_cart_lines line JOIN carts cart ON cart.id=line.cart_id LEFT JOIN ecommerce_listings listing ON listing.id=line.listing_id\\n UNION ALL SELECT 'checkout',checkout.id,to_jsonb(checkout),NOT COALESCE(checkout.id='ecommerce-checkout-'||checkout.cart_id AND checkout.sales_order_id='order-ecommerce-order-'||checkout.cart_id AND original.id=checkout.sales_order_id AND original.company_id=checkout.company_id AND original.kind='sales' AND original.branch_id=checkout.branch_id AND original.department_id IS NOT DISTINCT FROM checkout.department_id AND original.party_id=checkout.party_id AND original.warehouse_id=checkout.warehouse_id AND original.currency=checkout.currency AND checkout.current_cart_version=checkout.cart_version+1 AND checkout.sales_order_version<=original.version AND checkout.status=original.state AND checkout.status IN ('cancelled','fulfilled') AND EXISTS(SELECT 1 FROM command_receipts receipt JOIN audit_events audit ON audit.command_id=receipt.command_id AND audit.record_id=checkout.id AND audit.action=receipt.operation WHERE receipt.operation='ecommerce.checkout' AND receipt.record_id=checkout.id AND receipt.actor_id=checkout.created_by AND receipt.authority_json::jsonb->>'companyId'=checkout.company_id AND receipt.result_json::jsonb->>'cartId'=checkout.cart_id AND receipt.result_json::jsonb->>'salesOrderId'=checkout.sales_order_id) AND EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.operation='ecommerce.checkout.sync-fulfillment' AND receipt.record_id=checkout.id AND receipt.authority_json::jsonb->>'companyId'=checkout.company_id AND receipt.result_json::jsonb->>'status'=checkout.status AND (receipt.result_json::jsonb->>'version')::bigint<=checkout.version),false) OR EXISTS(SELECT 1 FROM ({commerceDeliveries}) delivery WHERE delivery.order_id=checkout.sales_order_id AND NOT EXISTS(SELECT 1 FROM ecommerce_fulfillment_links link WHERE link.checkout_id=checkout.id AND link.fulfillment_id=delivery.id)) FROM checkouts checkout LEFT JOIN ({commerceOrders}) original ON original.id=checkout.sales_order_id\\n UNION ALL SELECT 'fulfillment-link',link.id,to_jsonb(link),delivery.id IS NULL OR delivery.order_id<>checkout.sales_order_id OR link.source_order_version>original.version OR link.status NOT IN ('partially_fulfilled','fulfilled') FROM ecommerce_fulfillment_links link JOIN checkouts checkout ON checkout.id=link.checkout_id LEFT JOIN ({commerceDeliveries}) delivery ON delivery.id=link.fulfillment_id LEFT JOIN ({commerceOrders}) original ON original.id=checkout.sales_order_id\\n UNION ALL SELECT 'return-link',link.id,to_jsonb(link),returned.id IS NULL OR returned.order_id<>checkout.sales_order_id OR returned.fulfillment_id<>link.fulfillment_id OR delivery.order_id<>checkout.sales_order_id OR link.source_fulfillment_version>delivery.version OR NOT EXISTS(SELECT 1 FROM command_receipts receipt WHERE receipt.record_id=checkout.id AND receipt.operation='ecommerce.checkout.request-return' AND receipt.authority_json::jsonb->>'companyId'=checkout.company_id AND receipt.result_json::jsonb->>'commerceReturnId'=link.commerce_return_id) FROM ecommerce_return_links link JOIN checkouts checkout ON checkout.id=link.checkout_id LEFT JOIN ({commerceReturns}) returned ON returned.id=link.commerce_return_id LEFT JOIN ({commerceDeliveries}) delivery ON delivery.id=link.fulfillment_id ORDER BY kind,id\"}";

#[derive(Clone, Debug)]
pub struct EcommerceReadTailR33Sources {
    pub ecommerce_file_allowed_read: String,
    pub ecommerce_file_reviewer_read: String,
    pub ecommerce_purchase_release_read: String,
    pub ecommerce_purchase_module_assignment_read: String,
    pub ecommerce_purchase_receipt_read: String,
    pub ecommerce_package_obligations_read: String,
    pub ecommerce_file_authority_guard: String,
    pub ecommerce_file_review_guard: String,
    pub ecommerce_file_module_guard: String,
}

static SOURCES: OnceLock<EcommerceReadTailR33Sources> = OnceLock::new();

pub fn ecommerce_read_tail_r33_sources() -> &'static EcommerceReadTailR33Sources {
    SOURCES.get_or_init(|| EcommerceReadTailR33Sources {
        ecommerce_file_allowed_read: FILE_ALLOWED_READ.to_string(),
        ecommerce_file_reviewer_read: FILE_REVIEWER_READ.to_string(),
        ecommerce_purchase_release_read: PURCHASE_RELEASE_READ.to_string(),
        ecommerce_purchase_module_assignment_read: PURCHASE_MODULE_ASSIGNMENT_READ.to_string(),
        ecommerce_purchase_receipt_read: PURCHASE_RECEIPT_READ.to_string(),
        ecommerce_package_obligations_read: PACKAGE_OBLIGATIONS_READ.to_string(),
        ecommerce_file_authority_guard: FILE_AUTHORITY_GUARD.to_string(),
        ecommerce_file_review_guard: FILE_REVIEW_GUARD.to_string(),
        ecommerce_file_module_guard: FILE_MODULE_GUARD.to_string(),
    })
}

/// Runtime-owned fragment slots post-filled by the TypeScript seam.
pub const TOKEN_FEATURE_PREDICATE: &str = "{featurePredicate}";
pub const TOKEN_ASSIGNMENT_RECORDS_REVIEW: &str = "{assignmentRecordsReview}";
pub const TOKEN_ASSIGNMENT_COMMERCE_APPROVE: &str = "{assignmentCommerceApprove}";
pub const TOKEN_ASSIGNMENT_COMMERCE_SALES: &str = "{assignmentCommerceSales}";
pub const TOKEN_COMMERCE_PRODUCTS: &str = "{commerceProducts}";
pub const TOKEN_FINANCE_PARTIES: &str = "{financeParties}";
pub const TOKEN_COMMERCE_WAREHOUSES: &str = "{commerceWarehouses}";
pub const TOKEN_COMMERCE_ORDERS: &str = "{commerceOrders}";
pub const TOKEN_COMMERCE_DELIVERIES: &str = "{commerceDeliveries}";
pub const TOKEN_COMMERCE_RETURNS: &str = "{commerceReturns}";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanCategory {
    Read,
    Guard,
}

/// A planned owner statement. `sql` is the frozen template; `bind_count` is
/// the positional argument count after owner-fragment fills; `tokens` are
/// the runtime-owned fills the TypeScript seam must substitute.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct NativePlanStatement {
    pub kind: &'static str,
    pub sql: &'static str,
    pub bind_count: usize,
    pub category: PlanCategory,
    pub tokens: &'static [&'static str],
}

pub const RD_FILE_ALLOWED: &str = "ecommerce_rd_file_allowed";
pub const RD_FILE_REVIEWER: &str = "ecommerce_rd_file_reviewer";
pub const RD_PURCHASE_RELEASE: &str = "ecommerce_rd_purchase_release";
pub const RD_PURCHASE_MODULE_ASSIGNMENT: &str = "ecommerce_rd_purchase_module_assignment";
pub const RD_PURCHASE_RECEIPT: &str = "ecommerce_rd_purchase_receipt";
pub const RD_PACKAGE_OBLIGATIONS: &str = "ecommerce_rd_package_obligations";
pub const GD_FILE_AUTHORITY: &str = "ecommerce_guard_file_authority";
pub const GD_FILE_REVIEW: &str = "ecommerce_guard_file_review";
pub const GD_FILE_MODULE: &str = "ecommerce_guard_file_module";

/// Resolve one allow-listed plan. Unknown or caller-shaped kinds stay
/// unsupported; the contract carries no dynamic SQL beyond named fills.
pub fn plan(kind: &str) -> Option<NativePlanStatement> {
    Some(match kind {
        RD_FILE_ALLOWED => NativePlanStatement {
            kind: RD_FILE_ALLOWED,
            sql: FILE_ALLOWED_READ,
            bind_count: 3,
            category: PlanCategory::Read,
            tokens: &[TOKEN_FEATURE_PREDICATE],
        },
        RD_FILE_REVIEWER => NativePlanStatement {
            kind: RD_FILE_REVIEWER,
            sql: FILE_REVIEWER_READ,
            bind_count: 9,
            category: PlanCategory::Read,
            tokens: &[
                TOKEN_ASSIGNMENT_RECORDS_REVIEW,
                TOKEN_ASSIGNMENT_COMMERCE_APPROVE,
            ],
        },
        RD_PURCHASE_RELEASE => NativePlanStatement {
            kind: RD_PURCHASE_RELEASE,
            sql: PURCHASE_RELEASE_READ,
            bind_count: 1,
            category: PlanCategory::Read,
            tokens: &[TOKEN_FEATURE_PREDICATE],
        },
        RD_PURCHASE_MODULE_ASSIGNMENT => NativePlanStatement {
            kind: RD_PURCHASE_MODULE_ASSIGNMENT,
            sql: PURCHASE_MODULE_ASSIGNMENT_READ,
            bind_count: 2,
            category: PlanCategory::Read,
            tokens: &[],
        },
        RD_PURCHASE_RECEIPT => NativePlanStatement {
            kind: RD_PURCHASE_RECEIPT,
            sql: PURCHASE_RECEIPT_READ,
            bind_count: 5,
            category: PlanCategory::Read,
            tokens: &[],
        },
        RD_PACKAGE_OBLIGATIONS => NativePlanStatement {
            kind: RD_PACKAGE_OBLIGATIONS,
            sql: PACKAGE_OBLIGATIONS_READ,
            bind_count: 1,
            category: PlanCategory::Read,
            tokens: &[
                TOKEN_COMMERCE_PRODUCTS,
                TOKEN_FINANCE_PARTIES,
                TOKEN_COMMERCE_WAREHOUSES,
                TOKEN_COMMERCE_ORDERS,
                TOKEN_COMMERCE_DELIVERIES,
                TOKEN_COMMERCE_RETURNS,
            ],
        },
        GD_FILE_AUTHORITY => NativePlanStatement {
            kind: GD_FILE_AUTHORITY,
            sql: FILE_AUTHORITY_GUARD,
            bind_count: 6,
            category: PlanCategory::Guard,
            tokens: &[TOKEN_ASSIGNMENT_COMMERCE_SALES],
        },
        GD_FILE_REVIEW => NativePlanStatement {
            kind: GD_FILE_REVIEW,
            sql: FILE_REVIEW_GUARD,
            bind_count: 9,
            category: PlanCategory::Guard,
            tokens: &[
                TOKEN_ASSIGNMENT_RECORDS_REVIEW,
                TOKEN_ASSIGNMENT_COMMERCE_APPROVE,
            ],
        },
        GD_FILE_MODULE => NativePlanStatement {
            kind: GD_FILE_MODULE,
            sql: FILE_MODULE_GUARD,
            bind_count: 3,
            category: PlanCategory::Guard,
            tokens: &[TOKEN_FEATURE_PREDICATE],
        },
        _ => return None,
    })
}

pub fn is_read(kind: &str) -> bool {
    matches!(
        kind,
        RD_FILE_ALLOWED
            | RD_FILE_REVIEWER
            | RD_PURCHASE_RELEASE
            | RD_PURCHASE_MODULE_ASSIGNMENT
            | RD_PURCHASE_RECEIPT
            | RD_PACKAGE_OBLIGATIONS
    )
}

pub fn is_guard(kind: &str) -> bool {
    matches!(kind, GD_FILE_AUTHORITY | GD_FILE_REVIEW | GD_FILE_MODULE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn planned(kind: &str) -> NativePlanStatement {
        plan(kind).unwrap_or_else(|| panic!("closed kind {kind}"))
    }

    fn fixed(kind: &str) -> &'static str {
        planned(kind).sql
    }

    #[test]
    fn json_contract_renders_the_inline_consts_byte_identically() {
        let parsed: serde_json::Value =
            serde_json::from_str(ECOMMERCE_READ_TAIL_R33_SOURCES_JSON).unwrap();
        assert_eq!(parsed["ecommerceFileAllowedRead"], FILE_ALLOWED_READ);
        assert_eq!(parsed["ecommerceFileReviewerRead"], FILE_REVIEWER_READ);
        assert_eq!(
            parsed["ecommercePurchaseReleaseRead"],
            PURCHASE_RELEASE_READ
        );
        assert_eq!(
            parsed["ecommercePurchaseModuleAssignmentRead"],
            PURCHASE_MODULE_ASSIGNMENT_READ
        );
        assert_eq!(
            parsed["ecommercePurchaseReceiptRead"],
            PURCHASE_RECEIPT_READ
        );
        assert_eq!(
            parsed["ecommercePackageObligationsRead"],
            PACKAGE_OBLIGATIONS_READ
        );
        assert_eq!(parsed["ecommerceFileAuthorityGuard"], FILE_AUTHORITY_GUARD);
        assert_eq!(parsed["ecommerceFileReviewGuard"], FILE_REVIEW_GUARD);
        assert_eq!(parsed["ecommerceFileModuleGuard"], FILE_MODULE_GUARD);
        let sources = ecommerce_read_tail_r33_sources();
        assert_eq!(sources.ecommerce_file_allowed_read, FILE_ALLOWED_READ);
        assert_eq!(sources.ecommerce_file_reviewer_read, FILE_REVIEWER_READ);
        assert_eq!(
            sources.ecommerce_purchase_release_read,
            PURCHASE_RELEASE_READ
        );
        assert_eq!(
            sources.ecommerce_purchase_module_assignment_read,
            PURCHASE_MODULE_ASSIGNMENT_READ
        );
        assert_eq!(
            sources.ecommerce_purchase_receipt_read,
            PURCHASE_RECEIPT_READ
        );
        assert_eq!(
            sources.ecommerce_package_obligations_read,
            PACKAGE_OBLIGATIONS_READ
        );
        assert_eq!(sources.ecommerce_file_authority_guard, FILE_AUTHORITY_GUARD);
        assert_eq!(sources.ecommerce_file_review_guard, FILE_REVIEW_GUARD);
        assert_eq!(sources.ecommerce_file_module_guard, FILE_MODULE_GUARD);
    }

    #[test]
    fn retired_templates_are_byte_identical_and_bound_once() {
        assert_eq!(
            fixed(RD_FILE_ALLOWED),
            "SELECT EXISTS(SELECT 1 FROM assignments assignment WHERE assignment.id=? AND assignment.company_id=? AND (jsonb_array_length(assignment.modules_json::jsonb)=0 OR assignment.modules_json::jsonb @> '[\"ecommerce\"]'::jsonb)) AND {featurePredicate} allowed FROM (SELECT ?::text company_id) ecommerce_file"
        );
        assert_eq!(
            fixed(RD_FILE_REVIEWER),
            "SELECT ({assignmentRecordsReview} OR {assignmentCommerceApprove}) allowed FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) ecommerce_file_review"
        );
        assert_eq!(
            fixed(RD_PURCHASE_RELEASE),
            "SELECT {featurePredicate} allowed FROM (SELECT ?::text company_id) ecommerce_release"
        );
        assert_eq!(
            fixed(RD_PURCHASE_MODULE_ASSIGNMENT),
            "SELECT 1 FROM assignments WHERE id=? AND company_id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> '[\"ecommerce\"]'::jsonb)"
        );
        assert_eq!(
            fixed(RD_PURCHASE_RECEIPT),
            "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?"
        );
        assert_eq!(
            fixed(GD_FILE_AUTHORITY),
            "(SELECT {assignmentCommerceSales} FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) ecommerce_file_scope)"
        );
        assert_eq!(
            fixed(GD_FILE_REVIEW),
            "(SELECT ({assignmentRecordsReview} OR {assignmentCommerceApprove}) FROM (SELECT ?::text company_id,?::text branch_id,?::text department_id) ecommerce_file_review)"
        );
        assert_eq!(
            fixed(GD_FILE_MODULE),
            "EXISTS(SELECT 1 FROM assignments WHERE id=? AND company_id=? AND (jsonb_array_length(modules_json::jsonb)=0 OR modules_json::jsonb @> '[\"ecommerce\"]'::jsonb)) AND (SELECT {featurePredicate} FROM (SELECT ?::text company_id) ecommerce_file_release)"
        );
        let obligations = fixed(RD_PACKAGE_OBLIGATIONS);
        assert_eq!(obligations.len(), 7414);
        assert!(obligations.starts_with(
            "WITH scope AS(SELECT ?::text company_id),carts AS MATERIALIZED(SELECT cart.* FROM ecommerce_carts cart,scope WHERE cart.company_id=scope.company_id)"
        ));
        assert!(obligations.ends_with(
            "id=link.commerce_return_id LEFT JOIN ({commerceDeliveries}) delivery ON delivery.id=link.fulfillment_id ORDER BY kind,id"
        ));
        for (kind, template_binds) in [
            (RD_FILE_ALLOWED, 3),
            (RD_FILE_REVIEWER, 3),
            (RD_PURCHASE_RELEASE, 1),
            (RD_PURCHASE_MODULE_ASSIGNMENT, 2),
            (RD_PURCHASE_RECEIPT, 5),
            (RD_PACKAGE_OBLIGATIONS, 1),
            (GD_FILE_AUTHORITY, 3),
            (GD_FILE_REVIEW, 3),
            (GD_FILE_MODULE, 3),
        ] {
            let statement = planned(kind);
            assert_eq!(statement.sql.matches('?').count(), template_binds, "{kind}");
            assert!(!statement.sql.contains(';'), "{kind}");
        }
    }

    #[test]
    fn fill_tokens_and_filled_bind_counts_match_the_retained_callers() {
        for (kind, binds, category) in [
            (RD_FILE_ALLOWED, 3, PlanCategory::Read),
            (RD_FILE_REVIEWER, 9, PlanCategory::Read),
            (RD_PURCHASE_RELEASE, 1, PlanCategory::Read),
            (RD_PURCHASE_MODULE_ASSIGNMENT, 2, PlanCategory::Read),
            (RD_PURCHASE_RECEIPT, 5, PlanCategory::Read),
            (RD_PACKAGE_OBLIGATIONS, 1, PlanCategory::Read),
            (GD_FILE_AUTHORITY, 6, PlanCategory::Guard),
            (GD_FILE_REVIEW, 9, PlanCategory::Guard),
            (GD_FILE_MODULE, 3, PlanCategory::Guard),
        ] {
            let statement = planned(kind);
            assert_eq!(statement.bind_count, binds, "{kind}");
            assert_eq!(statement.category, category, "{kind}");
            for token in statement.tokens {
                assert!(statement.sql.contains(token), "{kind} {token}");
            }
        }
        let obligations = planned(RD_PACKAGE_OBLIGATIONS);
        assert_eq!(obligations.sql.matches(TOKEN_COMMERCE_PRODUCTS).count(), 1);
        assert_eq!(obligations.sql.matches(TOKEN_FINANCE_PARTIES).count(), 1);
        assert_eq!(
            obligations.sql.matches(TOKEN_COMMERCE_WAREHOUSES).count(),
            1
        );
        assert_eq!(obligations.sql.matches(TOKEN_COMMERCE_ORDERS).count(), 2);
        assert_eq!(
            obligations.sql.matches(TOKEN_COMMERCE_DELIVERIES).count(),
            3
        );
        assert_eq!(obligations.sql.matches(TOKEN_COMMERCE_RETURNS).count(), 1);
        for kind in [RD_FILE_ALLOWED, RD_PURCHASE_RELEASE, GD_FILE_MODULE] {
            assert_eq!(
                planned(kind).sql.matches(TOKEN_FEATURE_PREDICATE).count(),
                1,
                "{kind}"
            );
        }
    }

    #[test]
    fn kind_discriminator_is_closed_and_never_accepts_caller_sql() {
        for bad in [
            "",
            "ecommerce_rd_file_alloweds",
            "ecommerce_guard_file_authority FOR UPDATE",
            "SELECT * FROM ecommerce_carts",
            "ecommerceCartRead",
        ] {
            assert!(plan(bad).is_none(), "{bad}");
            assert!(!is_read(bad));
            assert!(!is_guard(bad));
        }
        for kind in [
            RD_FILE_ALLOWED,
            RD_FILE_REVIEWER,
            RD_PURCHASE_RELEASE,
            RD_PURCHASE_MODULE_ASSIGNMENT,
            RD_PURCHASE_RECEIPT,
            RD_PACKAGE_OBLIGATIONS,
            GD_FILE_AUTHORITY,
            GD_FILE_REVIEW,
            GD_FILE_MODULE,
        ] {
            assert!(plan(kind).is_some(), "{kind}");
            assert!(is_read(kind) != is_guard(kind), "{kind}");
        }
        for key in [
            "ecommerceFileAllowedRead",
            "ecommerceFileReviewerRead",
            "ecommercePurchaseReleaseRead",
            "ecommercePurchaseModuleAssignmentRead",
            "ecommercePurchaseReceiptRead",
            "ecommercePackageObligationsRead",
            "ecommerceFileAuthorityGuard",
            "ecommerceFileReviewGuard",
            "ecommerceFileModuleGuard",
        ] {
            assert_eq!(
                ECOMMERCE_READ_TAIL_R33_SOURCES_JSON
                    .matches(&format!("\"{key}\""))
                    .count(),
                1,
                "{key}"
            );
        }
    }
}
