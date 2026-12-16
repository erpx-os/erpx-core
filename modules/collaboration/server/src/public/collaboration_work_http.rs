//! Collaboration action-card/record-relation HTTP ingress.
pub const CONTRACT_VERSION: &str = "collaboration.work.http.v1";

pub use crate::adapters::collaboration_work_http::{
    CollaborationCardData, CollaborationRelationData, CollaborationWorkHttpBackend,
    CollaborationWorkHttpCommandRequest, CollaborationWorkHttpExportRequest,
    CollaborationWorkHttpFieldCommandRequest, CollaborationWorkHttpFieldReadRequest,
    CollaborationWorkHttpFuture, CollaborationWorkHttpReadReply, CollaborationWorkHttpReadRequest,
    CollaborationWorkHttpState, CollaborationWorkHttpTarget, CollaborationWorkReadKind,
    CollaborationWorkspaceData, ReadQuery, canonical_destination_links, collaboration_work_router,
    command, field_command_owned, field_export_unavailable, field_response_invalid,
    merge_collaboration_models, partition_drift, read_card, read_export, read_relation,
    read_workspace, valid_field_collaboration_model, workspace_read_model,
};
pub use crate::adapters::field_workspace::{
    FieldPortWorkspace, FieldWorkspaceBackend, FieldWorkspacePort,
};
