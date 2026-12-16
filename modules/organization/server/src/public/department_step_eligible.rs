//! Organization department-step eligibility port; a read, not an access decision.
pub use crate::adapters::department_step_eligible::{
    DepartmentStepPersonFact, PgDepartmentStepEligibility, active_department,
    department_step_eligible, department_step_still_eligible, resolve_active_person,
};
