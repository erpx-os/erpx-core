//! Native R3 owner slice for the retained payment-batch writes
//! `createPaymentBatch`, `preparePaymentRetry`,
//! `approvePaymentBatch`, `exportPaymentBatch`,
//! `confirmPaymentBatch` and `importSyntheticPaymentResults`
//! (`POST .../people/payments/batches[/{id}/retry|approve|export|
//! confirm|import-result]`). Owner reads, one-transaction staged
//! commits (posted/contractor/export/payment guards) and the
//! workflow ledger (plus the legacy create receipt) live here;
//! journal planning, file store, statutory fence and finance
//! owner statements stay composition ports. No TypeScript SQL
//! or fallback is added.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    BatchFuture, BatchPorts, BatchReads, BatchUnit, ConfirmCommit, ExportCommit, FailClosedFile,
    FailClosedFinanceStmts, FailClosedJournal, FailClosedStatutory, FilePort, FinanceStmtPort,
    JournalPort, JournalPrepare, StatutoryPort, approve_batch, confirm_batch, create_batch,
    export_batch, import_results, key_invalid, retry_batch,
};
pub use domain::{
    ApproveBatchRow, ApproveResult, BankTxRow, BatchActor, Bind, ConfirmBatchRow, ConfirmItemRow,
    ConfirmPlan, ConfirmResult, ConfirmRow, CreateInput, CreateItemPlan, CreatePlan, CreateResult,
    ExportBatchRow, ExportItemPlan, ExportItemRow, ExportResult, InvoiceRow, JournalLine,
    JournalPlan, NetShare, OP_APPROVE, OP_CONFIRM, OP_CREATE, OP_EXPORT, OP_RETRY, PayrollItemRow,
    PostedRow, PostingRow, RetryBatchRow, RetryResult, SourceRow, Stmt, command_digest,
    configuration_invalid, confirm_input_json, create_input_json, decimal_to_minor, dyn_message,
    expected_version_json, export_csv, int_value, invalid, minor_to_decimal, parse_confirm,
    parse_create, parse_expected_version, parse_import_csv, parse_synthetic_csv, payroll_csv_cell,
    payroll_net_cost_shares, permission_required, request_hash, scope_required, sha256_hex,
    unavailable, valid_commit_key, valid_id, valid_slug,
};
pub use http::{BatchTarget, router, router_with_ports, router_with_ports_external};
pub use postgres::{
    ALL_STATEMENTS, GUARD_BANK_STMT, GUARD_BATCH_REVIEW, GUARD_CONTRACTOR_UNIQUE,
    GUARD_EXPORT_ITEM, GUARD_EXPORT_ITEMS, GUARD_EXPORT_VERSION, GUARD_PAYMENT_VERSION,
    GUARD_POSTED_ITEM, GUARD_POSTED_RUN, GUARD_RETRY_ITEMS, GUARD_RETRY_VERSION, GUARD_SUPPLIER,
    PgPaymentBatches, SQL_APPROVE, SQL_APPROVE_BATCH, SQL_BANK_CREATE, SQL_BANK_TX,
    SQL_BATCH_INSERT, SQL_BATCH_UPDATE, SQL_CONFIRM_BANK, SQL_CONFIRM_BATCH, SQL_CONFIRM_ITEM,
    SQL_CONFIRM_ITEMS, SQL_DUPLICATE, SQL_EXPORT_BATCH, SQL_EXPORT_INSERT, SQL_EXPORT_ITEMS,
    SQL_EXPORT_POSTED, SQL_EXPORT_UPDATE, SQL_FACTS_APPROVE, SQL_FAILED_COUNT, SQL_INVOICE,
    SQL_ITEM_INSERT, SQL_ITEM_UPDATE, SQL_LEGACY_INSERT, SQL_LEGACY_RECEIPT, SQL_PAYABLES,
    SQL_PERIODS, SQL_POSTED, SQL_POSTING, SQL_REPLAY, SQL_RETRY, SQL_RETRY_BATCH,
    SQL_SETTLEMENT_INSERT, SQL_SOURCE,
};

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("payment-1"));
        assert!(!valid_id("bad id"));
    }
}
