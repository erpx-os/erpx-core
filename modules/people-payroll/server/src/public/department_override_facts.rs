//! Public surface for the People Payroll department-override facts:
//! the owner-executed record-version read behind the authority
//! catch-all detail gate.
pub use crate::adapters::department_override_facts::{
    department_override_record_version, version_sql, SQL_EXPENSE_VERSION, SQL_LEAVE_VERSION,
    SQL_OVERTIME_VERSION,
};
