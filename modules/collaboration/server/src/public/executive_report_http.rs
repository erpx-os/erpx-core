//! Native executive report read ingress
//! (`GET /api/v1/holdings/{slug}/executive[[...path]]`).
//! Composition mounts [`executive_report_router`] with
//! [`PgExecutiveReportBackend`] targets; actor, authority, metric and IAM
//! facts are composition ports ([`ExecutiveReportPorts`]).
pub const CONTRACT_VERSION: &str = "collaboration.executive-report-reads.http.v1";

pub use crate::adapters::executive_report_http::{
    ExecutiveActor, ExecutiveReportBackend, ExecutiveReportFuture, ExecutiveReportHttpState,
    ExecutiveReportHttpTarget, ExecutiveReportPorts, ExecutiveReportRepository,
    ExecutiveReportService, IamRoleInfo, IamSnapshot, ReportAccess, executive_report_router,
};
pub use crate::adapters::executive_report_pg::{
    PgExecutiveReportBackend, PgExecutiveReportRepository, pg_executive_report_backend,
};
pub use crate::domain::executive_report::{
    Definition, Filters, ReportRow, ShareRow, Widget, metric_key, missing, parse_definition,
    parse_filters_parts, parse_filters_query, parse_filters_value, parse_proposal, previous_period,
    share_view,
};
