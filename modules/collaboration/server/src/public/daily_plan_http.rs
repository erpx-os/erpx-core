//! Native daily-plan read/command ingress (`GET`/`POST daily-plan`).
//! Composition mounts [`daily_plan_router`] with [`PgDailyPlanBackend`]
//! targets; the authorized-work snapshot is a composition port.
pub const CONTRACT_VERSION: &str = "collaboration.daily-plan.http.v1";

pub use crate::adapters::daily_plan_http::{
    DailyPlanActor, DailyPlanBackend, DailyPlanFuture, DailyPlanHttpState, DailyPlanHttpTarget,
    DailyPlanReadRequest, DailyPlanSaveRequest, daily_plan_router,
};
pub use crate::adapters::daily_plan_pg::{
    DailyPlanSnapshotFuture, DailyPlanSnapshotSource, PgDailyPlanBackend, daily_plan_actor,
};
pub use crate::domain::daily_plan::{
    DAILY_PLAN_READ_SQL, DAILY_PLAN_WRITE_SQL, PlanRow, PlanSave, WorkSnapshot, assemble_read,
    checked_stored_items, parse_iso_date, parse_plan_save, record_id, valid_iso_date,
};
