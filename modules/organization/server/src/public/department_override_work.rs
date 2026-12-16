//! Public Organization department-override work-rows port for Work
//! Projection.
//!
//! Composition/WP binding projects its authorized context onto
//! [`DepartmentOverrideWorkActor`], maps the People `staff_people`
//! roster and the Records pending department-override requests onto
//! the caller-supplied facts, calls
//! [`read_department_override_work_rows`] on the caller's connection,
//! and maps each row through [`department_override_work_item`]. The
//! retained WP job carries no beta skip and no owner-side beta/module
//! denial; applicability stays with the WP job construction.
pub use crate::adapters::department_override_work::{
    APPOINTED_AUTHORITY_KIND, APPROVAL_INSTANCE_CURRENT_KIND, APPROVAL_STEPS_APPROVER_KIND,
    DEPARTMENT_APPROVAL_QUEUE_KIND, DepartmentOverrideApprovalWorkRow, DepartmentOverridePersonFact,
    DepartmentOverrideRequestFact, DepartmentOverrideRequestWorkRow, DepartmentOverrideWorkActor,
    DepartmentOverrideWorkItem, DepartmentOverrideWorkRow, can_override_staff_step,
    department_override_role_allows, department_override_work_item,
    read_department_override_work_rows,
};
