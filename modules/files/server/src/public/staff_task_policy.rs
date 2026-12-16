//! Files-owned Staff-task attachment policy and composition port.
//!
//! Pure decisions live in `domain::staff_task_policy`; the thick
//! owner read is the application port below, supplied by composition
//! on the caller's connection. Nothing here grants authority by
//! itself: the port implementation must retain the Operations
//! visibility, purchase and readable-post witnesses and the exact
//! `canAttachTask` verdict (mirroring that port's documentation),
//! and the caller must still validate the registered Files policy
//! entry. `authorize_staff_task_attachment_target` returns `Ok(None)`
//! outside `staff_task` so composition can fall through to the next
//! branch, exactly as in TypeScript.
pub use crate::application::staff_task_policy::{
    StaffTaskOwnerPort, authorize_staff_task_attachment_target,
};
pub use crate::domain::staff_task_policy::Operation as StaffTaskOperation;
pub use crate::domain::staff_task_policy::{
    StaffTaskActor, StaffTaskOwnerFacts, StaffTaskScope, StaffTaskTargetKind, staff_task_scope,
    target_kind,
};
