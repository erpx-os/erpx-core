//! Public surface for the native handover-view GET read. Composition
//! mounts the router; TypeScript consumers keep a strict transport until
//! the lead retires the Next route.

pub use crate::adapters::native_r3_handover_view::{
    PgHandoverVersionsSource, ViewConfiguredTarget, ViewTarget, configured, router,
    router_for_holdings,
};
pub use crate::application::native_r3_handover_view::{
    HandoverActor, HandoverVersionsRead, HandoverViewFacts, HandoverViewHandler, ViewFuture,
};
pub use crate::domain::native_r3_handover_view::{
    bangkok_midnight_ms, bangkok_today, handover_kind, people_in_scope, project,
    render_versions_sql, validate_actor, HandoverPerson, HandoverView, HandoverViewItem,
    SnapshotItem, StaffPersonFacts, TASK_ORIGIN_ABSENT, VIEW_T_FROM,
};
