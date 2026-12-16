//! Operations PG owner read for the Files Staff-task attachment policy.
//!
//! `read_staff_task_owner` reproduces the retained TS `getTask`
//! composition (purchase witnesses, read-scope fragment splice into
//! `RD_STAFF_TASK_READ_ROW_FRAG`, readable-post witness,
//! `TASK_NOT_FOUND`) and returns the Files scope-row projection plus
//! the domain `can_attach` verdict. Cross-owner facts arrive through
//! `StaffTaskOwnerDelegates`, supplied by composition under the
//! caller's retained serializable unit; every delegate method fails
//! closed with its own named `TASK_*_SOURCE_REQUIRED` code until
//! composition mounts it.
pub use crate::adapters::staff_task_owner::{
    FailClosedStaffTaskOwnerDelegates, StaffTaskOwnerDelegates, StaffTaskOwnerFacts,
    StaffTaskScopeFragment, read_staff_task_owner,
};
