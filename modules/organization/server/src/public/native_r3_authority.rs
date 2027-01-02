//! Public surface for the native Organization authority catch-all slice.
pub use crate::authority::r3_authority_adapter::{
    AuthorityOverviewRead, AuthoritySubpath, DEPARTMENTS_SQL, HISTORY_SQL, POLICIES_SQL,
    OverviewActor, OverviewFacts, OverviewFuture, OverrideBranchExecutor, PgAuthorityCatchAll,
    PgAuthorityOverviewRead, PgDepartmentOverrideFacts, PgDepartmentOverridePorts, SEATS_SQL,
    SQL_OVERRIDE_OVERTIME_STATE, SQL_RECEIPT_OPERATION, classify, envelope, handle_overview,
    project_overview,
};
pub use crate::authority::overview::AuthorityOverviewActorInput;
pub use crate::authority::r3_authority_application::{
    AuthorityCatchAllPorts, CatchAllRequest, CatchAllResponse, DepartmentOverridePorts,
    OverrideCallContext, OverrideFuture, decide_department_override, handle_catch_all,
};
pub use crate::authority::r3_authority_domain::{
    CatchAllOperation, DepartmentOverrideInput, classify_catch_all, parse_department_override,
    idempotency_key_required, origin_forbidden,
};
