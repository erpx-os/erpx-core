//! Native standalone customer-receipt detail, export and issue.
pub use crate::adapters::sales_receipts::{
    SalesReceiptExport, SalesReceiptIssueInput, SalesReceiptIssueResult,
    SalesReceiptOriginalSalesWitness, SalesReceiptRead, export_customer_receipt,
    issue_customer_receipt, lock_sales_receipt_original_sales_sources, lock_sales_receipt_sources,
    read_customer_receipt, read_sales_receipt_original_sales_witness,
    sales_receipt_is_original_sales_in_workspace,
};
