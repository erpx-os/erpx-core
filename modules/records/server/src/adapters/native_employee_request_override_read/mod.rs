//! Native employee-request override read: owner-local SQL execution and
//! axum ingress for the single-request override route.
//!
//! The Records owner executes the `(id, company_id)` statement on its Holding
//! pool and returns the typed row plus `canOverride`. No SQL is planned for,
//! or returned to, TypeScript. The staff verdict for a supplied actor runs
//! through the `StaffOverrideCheck` port, bound by default to the owner
//! PostgreSQL check; without an actor the boolean is the row-level
//! department-step eligibility.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    EmployeeRequestOverrideHandler, EmployeeRequestOverrideRead, NoStaffOverrideCheck,
    OverrideReadFuture, OverrideReadResult, StaffOverrideCheck, StaffOverrideFuture,
};
pub use domain::{
    MAX_SAFE_INTEGER, OverrideActorFacts, OverrideRequestFacts, PATH as OVERRIDE_PATH,
    invalid, not_found, numeric_overflow, overridable_step, override_row_sql, unavailable,
    valid_actor, valid_id, valid_slug,
};
pub use http::{
    EmployeeRequestOverrideTarget, router, router_for_holdings, router_with_reader,
};
pub use postgres::{PgEmployeeRequestOverrideRead, PgStaffOverrideCheck};
