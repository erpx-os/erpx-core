//! Public surface for the native Procurement caller-unit read-plan registry.
//! The command-plan router lives in `native_command_http`; this facade exposes
//! the read kinds and resolver so composition can mount or verify the plan
//! route without importing adapter internals.
pub use crate::adapters::native_read_postgres::{PgNativeReadExecutor, native_procurement_read};
pub use crate::adapters::native_read_sql::{
    is_read, read_statement, NativeReadStatement, RD_ACTIVE_QUOTATION_COUNT,
    RD_BILL_MATCH_RECEIPTS, RD_BILL_MATCH_RECEIPT_HISTORY,
    RD_DOCUMENT_POSTING_MATCHED_BILL,
    RD_INVOICE_MATCH_FOR_FINANCE, RD_INVOICE_POLICY_MATCHING_REQUIRED,
    RD_BILL_MATCH_EVENTS, RD_OPERATIONAL_ATTACHMENT_BILL_MATCH,
    RD_BILL_MATCH_LINES_FOR_INVOICE, RD_POSTED_BILL_MATCH_FOR_INVOICE,
    RD_RECORD_BILL_MATCH_EXISTS, RD_RECORD_RFQ_EXISTS, RD_REQUEST_ALLOCATIONS,
    RD_REQUEST_ORDER_LINK, RD_REQUEST_QUOTATION, RD_EMPLOYEE_REQUEST_ORDERED_QUOTATION,
    RD_HANDOFF_APPROVED_QUOTATION, RD_RFQ_SCOPED_DETAIL, RD_RFQ_SCOPED_LIST,
    RD_ATTACHMENT_RFQ_SOURCE_IMAGE, RD_ATTACHMENT_BILL_SOURCE_IMAGE,
    RD_RFQ_DETAIL_LINES, RD_RFQ_DETAIL_EVENTS, RD_ATTACHMENT_POLICY_RFQ_DESCRIPTOR,
    FRAG_ACTUAL_SOURCE_BILL, FRAG_ACTUAL_SOURCE_RFQ, FRAG_SOURCE_VISIBLE_BILL,
    FRAG_SOURCE_VISIBLE_RFQ, FRAG_SUPPLIER_BILL_OWNER_BILL_SOURCE, NativeFragmentStatement,
    fragment_statement,
};
