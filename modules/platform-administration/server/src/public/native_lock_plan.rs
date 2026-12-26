//! Native Platform Administration lock-plan registry. The frozen lock
//! statements live in the Rust-bound JSON contract; TypeScript imports the same
//! contract and executes the selected statement on the caller's open unit.
pub use crate::adapters::native_lock_plan::{
    PL_LOCK_ENGINEERING_REPLY, PL_LOCK_LEGAL_RELEASE_REVISION_SHARE,
    PL_LOCK_RELEASE_ACCEPTANCE_SHARE, PL_LOCK_RELEASE_ATTACHMENT_SOURCES,
    PL_LOCK_RELEASE_REVISION_SHARE, PL_LOCK_RELEASE_ROW, PL_LOCK_SCHEDULED_RELEASE_SOURCES,
    PLATFORM_LOCK_PLAN_SOURCES_JSON, LockExecution, LockPlanPayload, execute_lock_plan,
    lock_plan_invalid, lock_plan_kinds, lock_plan_payload, lock_plan_sql, lock_plan_unavailable,
};
