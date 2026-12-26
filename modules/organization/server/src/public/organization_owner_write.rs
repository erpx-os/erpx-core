//! Native Organization owner-write registry, executor and single axum router.
pub use crate::adapters::organization_owner_write::{
    admit_caller_receipt, execute_owner_write, lock_statement, lock_supported, owner_statement,
    statement_supported, supported, CallerReceiptEnvelope, OrganizationLockStatement,
    OwnerWriteActor, OwnerWriteResult, KINDS, COMMAND_RECEIPT, PROFILE_MEDIA_IMAGE_AVATAR,
    PROFILE_MEDIA_IMAGE_COVER, PROFILE_MEDIA_REMOVE_AVATAR, PROFILE_MEDIA_REMOVE_COVER,
    PROFILE_MEDIA_UPDATE_AVATAR, PROFILE_MEDIA_UPDATE_COVER, PROFILE_MEDIA_UPLOAD_AVATAR,
    PROFILE_MEDIA_UPLOAD_COVER, PROFILE_MEDIA_VERSION, PROFILE_MEDIA_VERSION_ABSENT,
    PROFILE_MEDIA_VERSION_AVATAR, PROFILE_MEDIA_VERSION_COVER,
};
pub use crate::adapters::organization_owner_write_http::{
    organization_owner_write_company_router,
    organization_owner_write_company_router_with_default,
    organization_owner_write_company_router_with_default_statement_only,
    organization_owner_write_company_router_with_plan_executor, organization_owner_write_router,
    organization_owner_write_router_with_plan_executor, OrganizationOwnerWriteBackend,
    OrganizationOwnerWriteTarget, OrganizationPlanExecuteFuture, OrganizationPlanExecutePort,
    OrganizationPlanExecuteRequest, OwnerWriteCommand, OwnerWriteFuture, OwnerWriteRequest,
};
