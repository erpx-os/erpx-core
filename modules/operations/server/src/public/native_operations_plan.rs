//! Public surface for the native Operations caller-unit plan registry. The
//! frozen lock and fixed-write statements live in the Rust-bound JSON contract;
//! TypeScript imports the same contract and prepares the selected statement on
//! the caller's open unit.
pub use crate::adapters::native_operations_plan_sql::{
    OPERATIONS_CALLER_UNIT_PLANS_JSON, lock_plan, lock_plan_bind_count, write_plan,
    write_plan_bind_count,
};
