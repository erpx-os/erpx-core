//! Stable owner surface for the Manufacturing work-queue read.
//!
//! Work Projection binds this port on its serializable Holding
//! transaction: construct [`PgManufacturingWork`] over the caller's
//! connection, call [`manufacturing_work`] with the selected-context
//! [`BomActor`], and map the returned rows with
//! [`manufacturing_work_items`] over a resolved
//! [`ManufacturingWorkPurchases`] snapshot (or
//! [`manufacturing_work_item`] per row). The `manufacturing` module
//! and `records.read` gates are owner-side ([`BomActor::require_read`],
//! deny-to-empty); the `!beta` job gate and production module gate
//! remain Work Projection binding concerns. The two-stage
//! `manufacturing.execution` purchase snapshot (workspace history,
//! then per-record history + planned/settle `canAct`) is resolved by
//! the binding on the same connection — enforcement-disabled ⇒
//! `None` — and applied inside [`manufacturing_work_items`]; derive
//! the presentation record's mandatory responsible-queue label from
//! [`ManufacturingWorkRow::relationship`] itself (the retained
//! mapping sets none). Department never scopes orders; only Company
//! and branch binds reach the plan.

pub use crate::adapters::manufacturing_work::PgManufacturingWork;
pub use crate::application::manufacturing_work::{
    ManufacturingWorkFuture, ManufacturingWorkRead, filter_purchase_visible, manufacturing_work,
};
pub use crate::domain::manufacturing_work::{
    ManufacturingOrderPurchase, ManufacturingWorkItem, ManufacturingWorkPresentation,
    ManufacturingWorkPurchases, ManufacturingWorkRow, WORK_QUEUE, WORK_RELATIONSHIP, WORK_TYPE,
    manufacturing_work_item, manufacturing_work_items, purchase_visible, source_invalid,
};
