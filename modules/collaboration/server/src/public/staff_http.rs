//! Native Workplace staff catch-all read/write ingress for composition mounting.
pub use crate::adapters::staff_http::{
    StaffHttpBackend, StaffHttpFuture, StaffHttpReadRequest, StaffHttpTarget, StaffHttpWriteRequest,
    StaffReadKind, staff_router,
};
