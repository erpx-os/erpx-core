//! Public owner port for the native `GET /api/v1/holdings/{holdingSlug}/work/reports` read (R3, lane L14).
pub use crate::adapters::native_r3_work_reports::{
    NativeWorkReportsActor, NativeWorkReportsBackend, NativeWorkReportsFuture,
    NativeWorkReportsProjection, NativeWorkReportsRequest, NativeWorkReportsState,
    NativeWorkReportsTarget, native_r3_work_reports_router, read_projection_facts,
};
pub use crate::domain::native_r3_work_reports::{
    CACHE_CONTROL, CSV_CONTENT_TYPE, CSV_DISPOSITION, WorkReportsRequest, configuration_required,
    context_changed, page_payload, parse_request, render_csv,
};
