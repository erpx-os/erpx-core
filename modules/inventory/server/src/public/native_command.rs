//! Public surface for the native Inventory command stack.
pub use crate::adapters::native_command_postgres::PgNativeCommandRepository;
pub use crate::adapters::native_command_sql::{
    GUARD_COUNT_FILE_OWNER, GUARD_COUNT_FILE_QUALITY_SOURCE, GUARD_TRANSFER_AUTHORITY,
    GUARD_TRANSFER_FILE_OWNER, GUARD_TRANSIT_AUTHORITY, GUARD_TRANSIT_FILE_OWNER,
    INVENTORY_RD_LANDED_ATTACHMENT_IMAGE, INVENTORY_RD_TRANSFER_SCOPE_ALLOWED, LOCK_ASSIGNMENT_ROW,
    LOCK_COMPANY_PACKAGE_GRANTS, LOCK_TRANSFER_ATTACHMENT_TRANSFER,
    LOCK_TRANSFER_ATTACHMENT_TRANSIT, NativeGuardStatement, NativeLockStatement, NativeStatement,
    RD_ACTIVE_RESERVATIONS_TOTAL, RD_ATTACHMENT_DESCRIPTOR_LANDED_COST,
    RD_ATTACHMENT_DESCRIPTOR_LOT, RD_ATTACHMENT_DESCRIPTOR_STOCK_COUNT,
    RD_ATTACHMENT_DESCRIPTOR_TRANSFER, RD_ATTACHMENT_DESCRIPTOR_TRANSIT, RD_ATTACHMENT_LOT_IMAGE,
    RD_ATTACHMENT_OPERATIONAL_TRANSFER, RD_ATTACHMENT_QUALITY_IMAGE, RD_COMMAND_REPLAY,
    RD_COMMERCE_ATTACHMENT_STOCK_IMAGE, RD_COMMERCE_MOVEMENTS_PAGE, RD_COMMERCE_STOCK_PAGE,
    RD_COUNT_ATTACHMENT_IMAGE, RD_COUNT_ATTACHMENT_QUALITY_IMAGE, RD_COUNT_RECORD_EXISTS,
    RD_COUNT_SOURCE_ROW, RD_COUNT_STATUS, RD_FULFILLMENT_LOT_ALLOCATION,
    RD_IN_TRANSIT_CURRENCY_TOTALS, RD_LANDED_ATTACHMENT_FILE_SCOPE, RD_LANDED_COST_DETAIL_EVENTS,
    RD_LANDED_COST_DETAIL_LINES, RD_LANDED_COST_DETAIL_LOTS, RD_LEDGER_MOVEMENT_AFTER,
    RD_LEDGER_SUPPLEMENT_ROW, RD_LEDGER_SUPPLEMENT_ROWS, RD_LOT_BALANCE_BY_LOT_WAREHOUSE,
    RD_LOT_BALANCE_SUPPLEMENT_ROWS, RD_LOT_BALANCE_VERSION, RD_LOT_SUPPLEMENT_ROW,
    RD_ORDER_RESERVATIONS_BY_LINE, RD_POS_STARTUP_INVENTORY_STATE, RD_POSTED_TRANSIT_TRANSFER,
    RD_PURCHASE_REPLAY, RD_SELECTABLE_TRANSIT_LOTS, RD_SERVICE_COUNT_PERSISTED,
    RD_SERVICE_INITIAL_COUNT_ROW, RD_STOCK_COUNT_DELTAS, RD_STOCK_COUNT_ROW,
    RD_STOCK_HISTORY_EXISTS, RD_STOCK_SUPPLEMENT_ROW, RD_TRANSFER_ATTACHMENT_IMAGE,
    RD_TRANSFER_BY_ID, RD_TRANSFER_PURCHASE_SOURCE, RD_TRANSFER_STATUS,
    RD_TRANSIT_ATTACHMENT_DESCRIPTOR, RD_TRANSIT_ATTACHMENT_IMAGE, RD_TRANSIT_DETAIL_LOTS,
    RD_TRANSIT_DISPATCH_LINES, RD_TRANSIT_EVENTS_WITH_RESOLUTION, RD_TRANSIT_PURCHASE_SOURCE,
    RD_WORKFLOW_DOCUMENT_PAGE_STOCK_COUNT, RD_WORKFLOW_DOCUMENT_PAGE_TRANSFER,
    RD_WORKFLOW_DOCUMENT_STOCK_COUNT, RD_WORKFLOW_DOCUMENT_TRANSFER, guard_statement, is_read,
    lock_statement, read_commerce_attachment_stock_source_image, read_statement, statement,
    supported,
};
pub use crate::application::native_command::{
    NativeCommandFuture, NativeCommandOutcome, NativeCommandRepository, READ_PERMISSION,
    Receipt, WRITE_PERMISSION, admit, execute_native_command, plan,
};
pub use crate::domain::native_command::{
    ActorScope, NativeCommand, fingerprint, invalid, unavailable,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// Every descriptor kind composition dispatches the Files
    /// generic-descriptor fallback (and the transit policy read)
    /// through resolves via the public `read_statement` with its
    /// exact two binds `(target_id, company_id)`. Registry SQL
    /// parity for these plans is witnessed adapter-side in
    /// `native_command_sql` tests; this pins the public surface.
    #[test]
    fn descriptor_kinds_resolve_through_public_read_statement() {
        for (kind, literal) in [
            (
                RD_ATTACHMENT_DESCRIPTOR_LANDED_COST,
                "inventory_rd_attachment_descriptor_landed_cost",
            ),
            (
                RD_ATTACHMENT_DESCRIPTOR_STOCK_COUNT,
                "inventory_rd_attachment_descriptor_stock_count",
            ),
            (
                RD_ATTACHMENT_DESCRIPTOR_TRANSFER,
                "inventory_rd_attachment_descriptor_transfer",
            ),
            (
                RD_ATTACHMENT_DESCRIPTOR_TRANSIT,
                "inventory_rd_attachment_descriptor_transit",
            ),
            (
                RD_ATTACHMENT_DESCRIPTOR_LOT,
                "inventory_rd_attachment_descriptor_lot",
            ),
            (
                RD_TRANSIT_ATTACHMENT_DESCRIPTOR,
                "inventory_rd_transit_attachment_descriptor",
            ),
        ] {
            assert_eq!(kind, literal);
            let plan = read_statement(kind).expect("descriptor read");
            assert_eq!(plan.kind, kind);
            assert_eq!(plan.bind_count, 2, "{kind}");
            assert_eq!(plan.sql.matches('?').count(), 2, "{kind}");
            assert_eq!(plan.scope, "holding", "{kind}");
            assert!(plan.sql.trim_start().starts_with("SELECT"), "{kind}");
            assert!(!plan.sql.contains(';'), "{kind}");
        }
    }
}
