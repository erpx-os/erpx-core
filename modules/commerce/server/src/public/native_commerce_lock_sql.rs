//! Native Commerce lock-plan registry. The frozen lock statements live in the
//! Rust-bound JSON contract; TypeScript imports the same contract and executes
//! the selected statement on the caller's open unit.
pub use crate::adapters::native_commerce_lock_sql::{
    COMMERCE_LOCK_PLANS_JSON, lock_plan, lock_plan_bind_count, lock_plans,
};
