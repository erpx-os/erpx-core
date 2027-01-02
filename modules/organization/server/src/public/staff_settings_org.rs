//! Organization-owned staff-settings facts for native Operations commands.
//!
//! Every function runs on the caller's serializable Holding connection;
//! Operations owns the transaction and the shared command receipt.
pub use crate::people_ports::staff_settings::{
    into_business, record_head_appointment, stage_leave_default, validate_staff_organization,
    HeadAppointmentRequest, LeaveDefaultRequest, StaffOrganizationRequest,
};
