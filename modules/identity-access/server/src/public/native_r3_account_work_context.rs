//! Public shim for the account work-context owner (composition binds
//! `PgWorkContextPorts` here; see the r16w39 lane report for mount lines).
pub use crate::adapters::account_work_context_postgres::PgWorkContextPorts;
pub use crate::adapters::native_r3_account_work_context::{
    HoldingBindingFuture, NativeAccountWorkContextBackend, WorkContextHoldingBinding,
};
pub use crate::domain::native_r3_account_work_context::{
    AccountAccessFacts, ActiveSelection, PlatformFacts, ResolvedScope, SelectionInput, SessionUser,
    WorkContextFuture, WorkContextInput, WorkContextPorts, assignment_applies, current_choice,
    resolve_work_context,
};
