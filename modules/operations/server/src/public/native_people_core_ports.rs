//! Public surface for the Pg-backed Operations facts behind the
//! people-payroll people-core `company_authority` and `staff_settings`
//! ports. Composition adapts these assignment-bound functions behind the
//! people-payroll traits; the `(company, user)` mirrors fail closed.
pub use crate::adapters::native_people_core_ports::{
    AuthorityRoles, DEFAULT_AUTHORITY_PERMISSION, PgPeopleCorePorts,
    SQL_STAFF_DEPARTMENTS_RETAINED, SQL_STAFF_LEVELS_RETAINED, assignment_bound_port_required,
    company_authority_required, now_ms, permission_for_requirement,
    require_company_authority_for_user, staff_settings_for_user, staff_settings_object,
    unavailable,
};
