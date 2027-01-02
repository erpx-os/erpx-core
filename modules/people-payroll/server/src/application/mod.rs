pub(crate) mod expense;
pub(crate) mod native_r3_roster;
pub(crate) mod identity_facts;
pub(crate) mod invitation_person_link;
pub(crate) mod leave;
// Composition mount lands with the lead (r13r29 §4); no crate-internal
// caller yet, so dead-code lints stay scoped to this module.
#[allow(dead_code)]
pub(crate) mod leave_gate;
pub(crate) mod native_command;
pub(crate) mod native_r3_people_evaluation;
pub mod native_r3_people_hr_settings;
pub(crate) mod payroll_calculate;
pub(crate) mod payroll_run;
pub(crate) mod payroll_summary;
pub(crate) mod roster_position_exit;
pub(crate) mod workforce;
pub(crate) mod native_r3_people_explorer_detail;
pub(crate) mod people_lifecycle_drain;
