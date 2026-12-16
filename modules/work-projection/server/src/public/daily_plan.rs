//! Public owner port for the native daily-plan read/save
//! (`GET|POST /api/v1/holdings/{holding_slug}/daily-plan`). Composition
//! mounts the router and supplies verified work authority, the current
//! work snapshot, the plan store and the `daily.plan.save` replay port.
pub use crate::adapters::daily_plan::{
    DAILY_PLAN_MAX_BODY, DailyPlanActor, DailyPlanAuthority, DailyPlanFuture, DailyPlanReplayPort,
    DailyPlanResult, DailyPlanSave, DailyPlanSnapshot, DailyPlanSnapshotPort, DailyPlanStore,
    DailyPlanTarget, DailyPlanWrite, PlanItemInput, PlanReference, PlanRow, SnapshotWork,
    daily_plan_router, parse_daily_plan_save, read_daily_plan, reference_key, save_daily_plan,
    valid_iso_date,
};
pub use crate::adapters::daily_plan_postgres::{
    PgDailyPlanStore, SQL_DAILY_PLAN_READ, SQL_DAILY_PLAN_WRITE,
};
