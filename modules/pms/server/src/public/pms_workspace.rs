//! Native bare-workspace (`GET /pms`) read ports and the PostgreSQL owner
//! adapter. Composition binds [`PmsWorkspaceCrossOwner`] and the staff
//! directory to the owning crates, then serves [`read_pms_workspace`]
//! behind its authorizer-bound unit for every selection view.
pub use crate::adapters::pms_workspace_postgres::{
    PgPmsWorkspaceRead, PmsWorkspaceReadRequest, lock_workspace_sources, read_pms_workspace,
};
pub use crate::application::pms_workspace::{
    EmptyPmsWorkspaceCrossOwner, PmsOperationsPage, PmsWorkspaceCrossOwner, PmsWorkspaceData,
    PmsWorkspaceOps, PmsWorkspaceRepository, PmsWorkspaceSection, pms_workspace,
};
pub use crate::domain::pms_workspace::{
    PmsWorkspaceGates, choices_gate, gates, ledger_totals, plus_days, redact_workspace_meta,
    resolve_list_range, section_kind, visible_workspace_records,
};
pub use crate::domain::pms_workspace_command::{
    OPERATIONS, PmsWorkspaceCommand, PmsWorkspaceCommandDisposition, PmsWorkspaceCommandLoader,
    classify, permission,
};
