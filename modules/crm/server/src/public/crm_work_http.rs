//! Native combined CRM work-queue GET ingress public surface.
//!
//! Composition mounts `crm_work_http_router` behind a
//! `CrmWorkHttpBackend` that resolves the Account session, selected
//! scope, current authority and `sales.crm` purchase, then runs
//! `crm_work_purchased` over `PgCrmWork` (leads), `PgActivityWorkspace`
//! (activity work rows) and `PgCrmWorkFilter` (per-record purchase
//! filter) on one serializable Holding transaction. The route
//! returns the retained WorkItem array at
//! `GET /api/v1/holdings/{slug}/crm/work`.
pub use crate::adapters::crm_work_http::{
    CrmWorkHttpBackend, CrmWorkHttpFuture, CrmWorkHttpRequest, CrmWorkHttpTarget,
    DenyingCrmWorkHttpBackend, crm_work_http_router,
};
