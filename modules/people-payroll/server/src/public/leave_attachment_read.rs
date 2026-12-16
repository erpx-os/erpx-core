//! People-owned `leave_request` attachment authorization facade for
//! the Files content authority.
//!
//! `authorize_leave_attachment_access_pg` proves, on the caller's
//! connection, the retained `leaveAccess` outcome for `read` /
//! `write` / `bind` (purposes `medical_certificate` /
//! `leave_supporting_photo`): requester write on draft/rejected/
//! pending, requester/evidence-reader/recorded-decision/current-
//! approver read, current-approver bind. The generic
//! `authorize_leave_attachment_access` takes any
//! `LeaveAttachmentApprovalPort` (including a composition
//! `LeaveApprovalPort` via the blanket adapter); both
//! `require_*_current` guards revalidate the exact proven facts
//! tuple after deferred effects. Fresh assignment authority and the
//! full Workflow approval view (active scope, required role,
//! policy-step / override eligibility) remain composition duties;
//! the PG approval impl proves only the recorded-decision and
//! named-current-step facts (see the adapter).
pub use crate::adapters::leave_attachment_read::{
    COMPONENT_KINDS, CONTRACT_VERSION, LeaveAttachmentAccessFacts, LeaveAttachmentApprovalPort,
    LeaveAttachmentOperation, NoLeaveAttachmentApprovalPort, PURPOSES, PgLeaveAttachmentApproval,
    TARGET_TYPE, authorize_leave_attachment_access, authorize_leave_attachment_access_pg,
    authorize_leave_attachment_purpose, decide_leave_attachment_access,
    is_registered_leave_purpose, registered_leave_component_kinds,
    require_leave_attachment_access_current, require_leave_attachment_access_current_pg,
};
