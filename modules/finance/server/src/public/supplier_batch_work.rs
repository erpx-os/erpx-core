//! Stable owner surface for the supplier payment batch work-queue read.
//!
//! Work Projection binds this port on its Holding transaction:
//! project the authorized context onto [`SupplierBatchWorkActor`]
//! (Company treasury scope: branch and department both `None`), resolve
//! the aggregate `finance.banking` + `finance.inventory-valuation`
//! purchase fact and the `source_only` verdict on the same connection
//! (retained `supplierPaymentWorkAccess` +
//! `supplierPaymentSourceOptions` equivalents), call
//! [`read_supplier_batch_work_rows`], and map the rows with
//! [`supplier_batch_work_items`]. Authorization denial, branch/
//! department scope and a history-less purchase arrive as an empty
//! row list without touching the database. The `!beta` job skip and
//! the production `procurement` module gate remain Work Projection
//! binding concerns. See the adapter module for the full contract.

pub use crate::adapters::supplier_batch_work::{
    SUPPLIER_BATCH_WORK_LIST_KIND, SUPPLIER_BATCH_WORK_TYPE, SupplierBatchPurchaseAccess,
    SupplierBatchWorkActor, SupplierBatchWorkItem, SupplierBatchWorkRow, purchase_visible,
    read_supplier_batch_work_rows, supplier_batch_work_item, supplier_batch_work_items,
};
