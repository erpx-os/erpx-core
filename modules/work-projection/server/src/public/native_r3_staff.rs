//! Canonical Pg binding for the native staff dispatch
//! (`adapters::staff_api`, re-exported as `public::staff_api`): filtered
//! `staffPeople` and the `activeStaff` gate, `staffSettings` and
//! `companyAuthority` over Operations people-core, the legacy
//! notification-read branch over Collaboration staff facts, and the
//! approvals queue/beta reads over Workflow (lanes r15w35, r16w54).
//! Composition builds one [`PgStaffApiPorts`] per Holding pool and
//! mounts exactly one staff router (`staff_api_router`); the optional
//! seams start unbound and fail closed (waivers 1-3 in the lane
//! report). Do not also mount the collaboration `staff_router` or the
//! workflow approvals router over the same paths.

pub use crate::adapters::native_r3_staff::{
    now_ms, FieldNotificationReadPort, PgStaffApiAuthority, PgStaffApiPorts, PgStaffHolding,
    StaffAssignmentOf, StaffNotificationsPort,
};
