//! Native HTTP ingress for
//! `GET|POST /api/v1/holdings/{holdingSlug}/collaboration`.
//!
//! Deletion-bound port of the retained TS handler
//! (`products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/collaboration/route.ts`).
//! Composition mounts [`native_r3_collaboration_router`] with
//! [`PgNativeCollaborationBackend`] targets: [`CollaborationWorkPort`]
//! binds the retained collaboration owner service (workspace, CSV
//! export receipt and command execute the owner SQL in
//! `collaboration_work_pg`), and [`FieldCollaborationPort`] binds the
//! field-service owner's merged partition. Unbound ([`Self::new`]-style
//! `PgNativeCollaborationBackend::new` with
//! [`UnboundFieldCollaborationPort`]), the field presence stays false
//! (legacy-only workspace, the current PDA posture), a field-routed
//! decision without a pool fails closed
//! `503 NATIVE_COLLABORATION_LANE15_UNAVAILABLE`, and a field-owned
//! command never falls through to the legacy owner
//! (`503 NATIVE_FIELD_COLLABORATION_UNAVAILABLE`).
pub const CONTRACT_VERSION: &str = "collaboration.native_r3_collaboration.v1";

pub use crate::adapters::native_r3_collaboration::{
    CollaborationWorkPort, FieldCollaborationPort, NativeCollaborationActor,
    NativeCollaborationBackend, NativeCollaborationFuture, NativeCollaborationRequest,
    NativeCollaborationState, NativeCollaborationTarget, PgNativeCollaborationBackend,
    UnboundFieldCollaborationPort, command, native_collaboration_actor,
    native_r3_collaboration_router, read_workspace,
};
pub use crate::domain::native_r3_collaboration::{
    COMMAND_BODY_LIMIT, FieldCommandProjection, command_key_value, command_operation,
    command_too_large, export_download, export_unavailable, field_command_projection,
    field_export_unavailable, field_response_invalid, lane15_unavailable,
    matches_collaboration_receipt, origin_forbidden, strict_origin_forbidden,
    valid_field_command_reply, workspace_invalid,
};
