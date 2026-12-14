//! Native bare-workspace (`GET /pms`) read ports and the PostgreSQL owner
//! adapter. Composition binds [`PmsWorkspaceCrossOwner`] and the staff
//! directory to the owning crates, then serves [`pms_workspace`] behind
//! its authorizer-bound unit in place of the setup/report board subset.
pub use crate::adapters::pms_workspace_postgres::{PgPmsWorkspaceRead, lock_workspace_sources};
pub use crate::application::pms_workspace::{
    EmptyPmsWorkspaceCrossOwner, PmsOperationsPage, PmsWorkspaceCrossOwner, PmsWorkspaceData,
    PmsWorkspaceRepository, pms_workspace,
};
pub use crate::domain::pms_workspace::{
    PmsWorkspaceGates, choices_gate, gates, ledger_totals, plus_days, redact_workspace_meta,
    resolve_list_range, section_kind, visible_workspace_records,
};
