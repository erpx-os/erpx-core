//! Public owner-local Staff approvals HTTP router (browser catch-all dispatch).
pub use crate::adapters::staff_approvals_http::{
    StaffApprovalHttpBackend, StaffApprovalHttpCommand, StaffApprovalHttpFuture,
    StaffApprovalHttpRequest, StaffApprovalHttpResponse, StaffApprovalHttpTarget,
    staff_approval_http_router,
};
