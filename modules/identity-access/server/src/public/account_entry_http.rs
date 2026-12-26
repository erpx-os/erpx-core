//! Owner-local Account entry HTTP ingress: join, account quick-access,
//! the Account IAM catch-all, work-context and Front quick-access.
//! Composition mounts each router per registered Host target and binds
//! the session/scope/owner-unit backends.
pub use crate::adapters::account_entry_http::{
    AccountEntryFuture, AccountIamBackend, AccountIamCommand, AccountIamRequest, AccountIamTarget,
    AccountJoinBackend, AccountJoinRequest, AccountJoinTarget, AccountLaunchBackend,
    AccountLaunchRequest, AccountLaunchTarget, AccountQuickAccessBackend,
    AccountQuickAccessCommand, AccountQuickAccessRequest, AccountQuickAccessTarget,
    AccountWorkContextBackend, AccountWorkContextRequest, AccountWorkContextResponse,
    AccountWorkContextTarget, FrontQuickAccessApp, FrontQuickAccessBackend,
    FrontQuickAccessCommand, FrontQuickAccessRequest, FrontQuickAccessTarget, WorkContextCookie,
    account_iam_router, account_join_router, account_launch_router, account_quick_access_router,
    account_work_context_router, front_quick_access_router,
};
pub use crate::adapters::account_iam_postgres::{
    IamSessionPort, PgAccountIamBackend, PgIamSessionPort,
};
pub use crate::adapters::account_join_postgres::PgAccountJoinBackend;
