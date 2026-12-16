//! Native Workflow staff-step superior-override port.
//!
//! Composition binds records' `EmployeeRequestAccessPorts::
//! can_override_staff_step` by projecting its context/actor onto
//! [`StaffStepOverrideContext`] / [`StaffStepOverrideActor`] 1:1 and
//! calling [`can_override_staff_step`] on the snapshot connection
//! with the snapshot `now` (epoch millis, the retained clock bind
//! for the appointed read). Denials arrive as `Ok(false)`; reporting
//! cycle/manager conflicts and source failures propagate as errors.
pub use crate::adapters::staff_override::can_override_staff_step;
pub use crate::domain::staff_override::{
    StaffOverridePersonFact, StaffStepOverrideActor, StaffStepOverrideContext,
    independent_of_request, superior_by_level,
};
