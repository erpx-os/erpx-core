//! Public Finance lock registry facade. The mounted Finance `lock-plan`
//! route resolves these fixed lock kinds; the TypeScript bridge sends only
//! the kind and its positional values.
pub use crate::adapters::native_finance_lock_sql::{
    FINANCE_LOCK_ASSIGNMENTS_ACTOR_ROWS, FINANCE_LOCK_PARTIES_ROWU, NativeLockStatement,
    lock_statement,
};
