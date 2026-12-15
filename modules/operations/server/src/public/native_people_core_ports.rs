//! Public surface for the Pg-backed Operations facts behind the
//! people-payroll people-core `company_authority` and `staff_settings`
//! ports. Composition adapts these assignment-bound functions behind the
//! people-payroll traits.
pub use crate::adapters::native_people_core_ports::{
    AuthorityRoles, DEFAULT_AUTHORITY_PERMISSION, PgPeopleCorePorts,
    SQL_STAFF_DEPARTMENTS_RETAINED, SQL_STAFF_LEVELS_RETAINED, company_authority_required, now_ms,
    permission_for_requirement, staff_settings_object, unavailable,
};
