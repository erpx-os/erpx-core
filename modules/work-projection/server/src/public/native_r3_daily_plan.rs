//! R3 native daily-plan contract for composition: the router over exact
//! registered `(Host, holding_slug)` targets, the verbatim
//! `staff_daily_plans` store, and the owner-side Pg authority / snapshot
//! / replay ports (lane r16w32). The lead builds one
//! [`PgDailyPlanAuthority`] from the shared Account policy plus one
//! `HoldingWorkAuthorizer` per registered Holding, one
//! [`PgDailyPlanSnapshotPort`] per Holding (same authorizer, shared
//! clock, composition `DomainWorkProbe`), one [`PgDailyPlanReplayPort`]
//! per Holding pool and one [`PgDailyPlanStore`] per Holding pool, then
//! mounts [`daily_plan_r3_router`]. Exact lines are in the lane report.

pub use crate::adapters::daily_plan_ports::{
    PgDailyPlanAuthority, PgDailyPlanHolding, PgDailyPlanReplayPort, PgDailyPlanSnapshotPort,
};
pub use crate::adapters::native_r3_daily_plan::{
    DAILY_PLAN_MAX_BODY, DailyPlanAuthority, DailyPlanFuture, DailyPlanReplayPort,
    DailyPlanSnapshotPort, DailyPlanStore, DailyPlanTarget, DailyPlanWrite, PgDailyPlanStore,
    SQL_DAILY_PLAN_READ, SQL_DAILY_PLAN_WRITE, daily_plan_r3_router,
    domain_snapshot_from_daily_plan,
};
pub use crate::domain::native_r3_daily_plan::{
    DailyPlanActor, DailyPlanResult, DailyPlanSave, DailyPlanSnapshot, PlanRow, SnapshotWork,
};
