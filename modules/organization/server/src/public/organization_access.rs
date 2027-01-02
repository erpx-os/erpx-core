//! Native Organization access projection contract.
//!
//! Consumers use these named exports; no SQL relation or private adapter type
//! escapes the crate. The projection is bounded to the same transaction that
//! authorizes the workspace read.
pub use crate::organization_access::http::{
    OrganizationAccessHttpBackend, OrganizationAccessHttpFuture, OrganizationAccessHttpRequest,
    OrganizationAccessHttpState, OrganizationAccessHttpTarget, organization_access_router,
};
pub use crate::organization_access::postgres::PgOrganizationAccess;
pub use crate::organization_access::application::{
    OrganizationAccessRepository, read_organization_access, utc_date,
};
pub use crate::organization_access::domain::{
    AccessLevel, AccessNode, AccessPerson, AccessPosition, OrganizationAccessActor,
    OrganizationAccessData, OrganizationAccessSnapshot, assert_organization_access,
    permission_required, project_organization_access, reporting_issues,
};
