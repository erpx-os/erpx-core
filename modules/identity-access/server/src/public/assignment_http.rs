//! Owner-local Identity Access assignment HTTP router.
//! `iam_platform_assignment_http_router` is the Platform twin for the
//! revoke command under `/api/v1/platform/iam/...` with no Holding slug.
pub use crate::adapters::assignment_http::{
    IamAssignmentHttpBackend, IamAssignmentHttpCommand, IamAssignmentHttpFuture,
    IamAssignmentHttpRequest, IamAssignmentHttpResponse, IamAssignmentHttpTarget,
    IamPlatformAssignmentHttpRequest, IamPlatformAssignmentHttpTarget, iam_assignment_http_router,
    iam_platform_assignment_http_router,
};
