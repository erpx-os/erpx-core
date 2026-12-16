//! Public surface for the native CRM workspace/detail reads: exact
//! successors of the retained TypeScript `crmWorkspace` / `crmDetail`
//! payloads and guards.
//!
//! Composition mounts `crm_workspace_detail_http_router` behind a
//! [`CrmWorkspaceDetailHttpBackend`] that resolves the Account session,
//! selected scope, purchase accesses (Commercial port), Support source
//! cases (Support port) and the serializable Holding unit, then calls
//! `crm_workspace` / `crm_detail` with [`PgCrmWorkspaceDetail`] on that
//! unit. The owned HTTP routes are
//! `GET /api/v1/holdings/{holding_slug}/crm/workspace` and
//! `GET /api/v1/holdings/{holding_slug}/crm/workspace/{lead_id}`.
pub use crate::adapters::workspace_detail::PgCrmWorkspaceDetail;
pub use crate::adapters::workspace_detail_http::{
    CrmWorkspaceDetailHttpBackend, CrmWorkspaceDetailHttpFuture, CrmWorkspaceDetailHttpReadRequest,
    CrmWorkspaceDetailHttpResponse, CrmWorkspaceDetailHttpTarget,
    crm_workspace_detail_http_router,
};
pub use crate::application::workspace_detail::{
    CrmSupportSourcePort, CrmWorkspaceDetailFuture, CrmWorkspaceDetailPorts,
    CrmWorkspaceDetailRepository, CrmWorkspacePurchasePort, crm_detail, crm_workspace,
};
pub use crate::domain::workspace_detail::{
    CrmReferenceCapability, CrmWorkspaceDetailActor, CrmWorkspacePurchases, CrmWorkspaceScope,
    crm_forecast,
};
