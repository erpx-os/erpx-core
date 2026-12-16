//! Stable owner surface for the PMS operational work read.
//!
//! Work Projection binds this port on the caller's Holding
//! connection: construct [`PgPmsWork`] over that connection, call
//! [`pms_work`] with the selected-context [`PmsWorkActor`], and map
//! each returned [`PmsWorkRow`] with [`PmsWorkRow::view`] (or read its
//! presentation fields directly). Authorization failures and owner
//! 403/404 refusals arrive as an empty row list (see the application
//! module); the snapshot's production `pms` module gate and `!beta`
//! job skip, the `pms.front-desk` purchase facts and the appended POS
//! room-charge reversal rows (`stage = "pms"`, same drain overlay)
//! remain binding concerns — supply the purchase to
//! [`PmsWorkItem::purchase_can_act`]/[`PmsWorkItem::purchase_queue`]
//! and skip the source entirely when [`purchase_visible`] is false.

pub use crate::adapters::pms_work::PgPmsWork;
pub use crate::application::pms_work::{PmsWorkFuture, PmsWorkRead, pms_work};
pub use crate::domain::pms_work::{
    LABEL_ACTIONS, PERMISSION_FINANCE_READ, PERMISSION_PMS_READ, PERMISSION_PMS_REPORTS,
    PmsFrontDeskPurchase, PmsWorkActor, PmsWorkItem, PmsWorkQueue, PmsWorkRow, PmsWorkSourceRef,
    WORK_KINDS, label_action, purchase_visible, source_invalid_work, source_record_label,
    source_section,
};
