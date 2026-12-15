//! Public owner port for the native `GET /api/v1/holdings/{holdingSlug}/work/summary` read (R3, lane L14).
pub use crate::adapters::native_r3_work_summary::{
    NativeWorkSummaryBackend, NativeWorkSummaryHttpFuture, NativeWorkSummaryHttpRequest,
    NativeWorkSummaryHttpState, NativeWorkSummaryHttpTarget, WorkSummaryPorts,
    native_work_summary_router, read_work_summary,
};
pub use crate::adapters::native_r3_work_summary_ports::{
    PgWorkSummaryPorts, inventory_preparation, shortcut_destination_facts,
    work_summary_flow_resolution_actor,
};
pub use crate::domain::native_r3_work_summary::{
    FlowAttachRef, attach_flow_views, flow_attach_refs, paged_query, work_summary_capabilities,
    workspace_base,
};
