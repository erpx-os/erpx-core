//! Owner-local Identity Access user-administration HTTP router.
//! `iam_platform_user_access_http_router` is the Platform twin for
//! suspend, restore and sessions under `/api/v1/platform/iam/...`
//! with no Holding slug.
pub use crate::adapters::user_access_http::{
    IamPlatformUserAccessHttpRequest, IamPlatformUserAccessHttpTarget, IamUserAccessHttpBackend,
    IamUserAccessHttpCommand, IamUserAccessHttpFuture, IamUserAccessHttpRequest,
    IamUserAccessHttpResponse, IamUserAccessHttpTarget, iam_platform_user_access_http_router,
    iam_user_access_http_router,
};
