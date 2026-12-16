//! Native Work Projection reports HTTP ingress contract.
pub use crate::adapters::work_reports_http::{
    WorkReportsActorContext, WorkReportsBackend, WorkReportsCounts, WorkReportsHttpFuture,
    WorkReportsHttpRequest, WorkReportsHttpState, WorkReportsHttpTarget, WorkReportsProjection,
    work_reports_router,
};
pub use crate::domain::work_reports::{ReportQuery, parse_report_query, work_report_csv};
