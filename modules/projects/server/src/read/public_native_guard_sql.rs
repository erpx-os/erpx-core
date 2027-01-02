//! Public owner-guard registry facade. The mounted Projects `command-plan`
//! route resolves these kinds; the TypeScript bridge sends only the kind and
//! its positional values.
pub use crate::read::adapters_native_guard_sql::{
    GUARD_ATTACHMENT_PROJECT_VERSION, GUARD_MEMBER_SCOPE, NativeGuardStatement, guard_statement,
    is_guard,
};
