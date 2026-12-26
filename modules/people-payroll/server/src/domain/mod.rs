pub(crate) mod expense;
pub(crate) mod native_r3_roster;
pub(crate) mod identity_facts;
pub(crate) mod invitation_person_link;
pub(crate) mod leave;
// Composition mount lands with the lead (r13r29 §4); no crate-internal
// caller yet, so dead-code lints stay scoped to this module.
#[allow(dead_code)]
pub(crate) mod leave_gate;
#[allow(dead_code)]
pub(crate) mod native_r3_hire_pay_groups;
pub(crate) mod native_r3_people_evaluation;
pub mod native_r3_people_hr_settings;
pub(crate) mod native_command;
pub(crate) mod roster_position_exit;
pub(crate) mod workforce;

pub(crate) mod payroll_accounting;
pub(crate) mod payroll_accounting_collation;
pub(crate) mod payroll_accounting_date;
pub(crate) mod payroll_accounting_operand;
pub(crate) mod payroll_run;
pub(crate) mod payroll_schedule;
pub(crate) mod payroll_summary;
pub(crate) mod native_r3_people_explorer_detail;
pub(crate) mod people_lifecycle_jobs;
