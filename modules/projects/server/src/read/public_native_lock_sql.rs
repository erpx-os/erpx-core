//! Public owner-lock registry facade. The mounted Projects `command-plan`
//! route resolves these fixed lock kinds; the TypeScript bridge sends only the
//! kind and its positional values.
pub use crate::read::adapters_native_lock_sql::{
    is_lock, lock_statement, NativeLockStatement, PROJECTS_LOCK_ALERT_SOURCE,
    PROJECTS_LOCK_ASSIGNMENT_SHARE, PROJECTS_LOCK_PACKAGE_OBLIGATIONS,
    PROJECTS_LOCK_PROJECT_MEMBERS_SHARE_EXCLUSIVE, PROJECTS_LOCK_PROJECT_SHARE,
    PROJECTS_LOCK_TASK_SOURCE,
};
