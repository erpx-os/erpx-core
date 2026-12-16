//! Public surface for the native Organization authority catch-all slice.
pub use crate::adapters::native_r3_authority::{
    AuthorityOverviewRead, AuthoritySubpath, DEPARTMENTS_SQL, HISTORY_SQL, POLICIES_SQL,
    OverviewActor, OverviewFacts, OverviewFuture, OverrideBranchExecutor, PgAuthorityCatchAll,
    PgAuthorityOverviewRead, PgDepartmentOverrideFacts, PgDepartmentOverridePorts, SEATS_SQL,
    SQL_OVERRIDE_OVERTIME_STATE, SQL_RECEIPT_OPERATION, classify, envelope, handle_overview,
    project_overview,
};
pub use crate::adapters::authority_overview::AuthorityOverviewActorInput;
pub use crate::application::native_r3_authority::{
    AuthorityCatchAllPorts, CatchAllRequest, CatchAllResponse, DepartmentOverridePorts,
    OverrideCallContext, OverrideFuture, decide_department_override, handle_catch_all,
};
pub use crate::domain::native_r3_authority::{
    CatchAllOperation, DepartmentOverrideInput, classify_catch_all, parse_department_override,
    idempotency_key_required, origin_forbidden,
};
