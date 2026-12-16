//! Public surface for the Pg-backed Operations ports behind
//! people-payroll HR settings: `company_authority`, `staff_settings`
//! and the leave-gate authority leg (`PgGatedLeaveAdministration`).
pub use crate::adapters::native_hr_settings_ports::{
    PgHrSettingsCompanyAuthority, PgHrSettingsLeaveAuthority, PgHrSettingsStaffSettings,
};
