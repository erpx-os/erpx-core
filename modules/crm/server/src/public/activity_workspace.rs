//! Native CRM activity workspace read port and its PostgreSQL owner adapters.
//!
//! This payload is the presenter authority: the Holding detail presenter
//! consumes it through the strict native client with no TypeScript payload
//! merge or fallback. Purchase enforcement stays in Rust composition; the
//! caller binds the repository/directory on its own serializable unit.
pub use crate::adapters::activity_workspace::{
    ACTIVITIES_SQL, HISTORY_SQL, LEAD_SQL, PgActivityDirectory, PgActivityWorkspace,
    RECIPIENTS_SQL, SiteMeasurementCard, WORK_ROWS_SQL,
};
pub use crate::application::activity_workspace::{
    ActivityWorkspaceDirectory, ActivityWorkspaceFuture, ActivityWorkspaceRepository,
    activity_work, activity_workspace,
};
pub use crate::domain::activities_native::ActivityActor;
pub use crate::domain::activity_workspace::{
    ActivityHistoryRow, ActivityItemView, ActivityRecipient, ActivityWorkspaceData,
    ActivityWorkspaceView, CrmActivityRow, CrmLeadRow, CrmWorkItem, WorkspaceLeadView,
    activity_can_change, due_date_millis, effective_manager, work_items, workspace_view,
};
