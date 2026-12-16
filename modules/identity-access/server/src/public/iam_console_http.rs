//! Owner-local IAM console HTTP router (overview, my-access, audit,
//! inspector, matrix export, grant, mapping, migration, emergency,
//! evidence). Composition mounts it per registered Holding target;
//! `iam_platform_console_http_router` is the Platform twin under
//! `/api/v1/platform/iam/...` with no Holding slug.
pub use crate::adapters::iam_console_http::{
    IamConsoleHttpBackend, IamConsoleHttpCommand, IamConsoleHttpFuture, IamConsoleHttpRequest,
    IamConsoleHttpResponse, IamConsoleHttpTarget, IamPlatformConsoleHttpRequest,
    IamPlatformConsoleHttpTarget, iam_console_http_router, iam_platform_console_http_router,
};
