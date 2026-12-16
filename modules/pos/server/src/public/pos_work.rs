//! Stable owner surface for the POS work-queue read.
//!
//! Work Projection binds this port on its serializable Holding
//! transaction: construct [`PgPosWork`] over the caller's connection,
//! call [`pos_work`] with the selected-context [`PosReadActor`], and
//! map the returned rows with [`pos_work_items`] over the resolved
//! `pos.sales` purchase (`None` = enforcement disabled; the history
//! gate inside [`pos_work_items`] hides the whole source). Owner
//! gates (no `pos.approve`, department scope, no `pos` module) deny
//! to an empty list; the `!beta` job skip and the production `pos`
//! module map remain Work Projection binding concerns. Rows return
//! in retained order: cash movements, refunds, closed shifts, then
//! Company-wide exception jobs.
//!
//! Room-charge append ownership: the retained adapter appended
//! `roomChargeReversalWork(actor, "pos")` rows after these rows and
//! applied the same settle-existing drain overlay to the combined
//! list. That queue is the separate `native_room_charges` port
//! (pool-backed `PgRoomChargeReader` + application `read` deriving
//! `stage`/`canAct` from binding-supplied actor/package decisions):
//! the binding calls it with the same actor's `pos.approve` fact,
//! person alias ids, no department, and the `pos.sales` package
//! decision (`enforced`/`history`/`settle_existing`), keeps only
//! `stage == "pos"` rows, maps them as type `"pos"`, title
//! `"Review Guest Account charge reversal"`, href
//! `/pos?tab=history&queue=approval`, queue from (possibly
//! pre-drained) `canAct`, relationships `["approval"]`, appended
//! after the POS items. When the purchase drains settle-existing
//! work the combined end state is `canAct=false` + `waiting` on
//! both halves, exactly as retained.

pub use crate::adapters::pos_work::PgPosWork;
pub use crate::application::pos_work::{PosWorkFuture, PosWorkRead, pos_work};
pub use crate::domain::pos_work::{
    PERMISSION_POS_APPROVE, PosSalesPurchase, PosWorkItem, PosWorkPresentation, PosWorkRow,
    WORK_TYPE, pos_work_item, pos_work_items, purchase_visible, source_invalid_work,
};
