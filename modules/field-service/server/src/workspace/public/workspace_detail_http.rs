//! Native Field workspace/detail route port. Composition mounts
//! `field_workspace_detail_router` on the private owner gateway and implements
//! the backend by validating the current session/company scope and calling
//! the existing owner SQL (`lock_workspace_sources` + `read_workspace_rows`,
//! `lock_detail_sources` + `read_detail_rows`). No TypeScript reader is an
//! alternative authority for these routes.
pub use crate::workspace::adapters::workspace_detail_http::{
    FieldDetailRequest, FieldWorkspaceDetailBackend, FieldWorkspaceDetailFuture,
    FieldWorkspaceDetailState, FieldWorkspaceDetailTarget, FieldWorkspaceRequest,
    field_workspace_detail_router, project_workspace_detail,
};
