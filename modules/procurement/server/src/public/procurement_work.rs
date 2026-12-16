//! Stable owner surface for the Procurement work-queue reads.
//!
//! Work Projection binds these ports on its serializable Holding
//! transaction: construct [`PgProcurementWork`] over the caller's
//! connection, call [`rfq_work`] and/or [`supplier_promise_work`]
//! with the selected-context [`ProcurementWorkActor`], and map rows
//! with [`rfq_work_items`] / [`supplier_promise_work_items`] over
//! the resolved `supply.purchasing` purchase (`None` = enforcement
//! disabled; each applies the retained history gate and its drain —
//! RFQ on new-work, promises on settle-existing — preserving base
//! `actionKind`/`relationships` exactly as the retained adapter
//! maps do). Authorization and owner refusals arrive as an empty row
//! list (see the application module); the `procurement` production
//! module gate and the `!beta` job skips remain binding concerns
//! (the owner read additionally denies actors without the
//! `procurement` module). Resolve the purchase on the same
//! connection (`procurementPurchaseAccess` equivalent: current
//! `commerce.read` authority re-check plus `supply.purchasing`
//! axes) and skip the source entirely when [`purchase_visible`] is
//! false. `RD_RFQ_WORK_ROWS` and `RD_PROMISE_WORK_ROWS` are the
//! registered owner plans the adapter executes verbatim (the same
//! plan-reuse style as `RD_ATTACHMENT_POLICY_RFQ_DESCRIPTOR`);
//! [`read_statement`] resolves them by kind.

pub use crate::adapters::native_read_sql::{
    NativeReadStatement, RD_PROMISE_WORK_ROWS, RD_RFQ_WORK_ROWS, read_statement,
};
pub use crate::adapters::procurement_work::PgProcurementWork;
pub use crate::application::procurement_work::{
    ProcurementWorkFuture, RfqWorkRead, SupplierPromiseWorkRead, rfq_work, supplier_promise_work,
};
pub use crate::domain::procurement_work::{
    PROMISE_WORK_TYPE, ProcurementPurchasingAccess, ProcurementWorkActor, RFQ_WORK_TYPE,
    RfqWorkItem, RfqWorkPresentation, RfqWorkRow, SupplierPromiseWorkItem,
    SupplierPromiseWorkPresentation, SupplierPromiseWorkRow, purchase_visible, rfq_work_item,
    rfq_work_items, source_invalid, supplier_promise_work_item, supplier_promise_work_items,
};
