//! Stable owner surface for the combined CRM work-queue read
//! (leads + activities) and its owner-local HTTP ingress.
//!
//! [`crm_work_purchased`] is the full retained `crmWork`
//! composition: resolve the `sales.crm` purchase through
//! [`CrmWorkPurchasePort`] (`None` = enforcement disabled), then
//! [`crm_work`] applies the history gate before reading and the
//! settle-existing drain after mapping, then — enforced mode only —
//! [`CrmWorkFilterPort`] reads the per-record visibility map and
//! [`filter_crm_work_entries`] finishes. Composition supplies the
//! purchase port (the commerce purchase boundary is not a CRM
//! dependency), the current-authority [`CrmWorkFilterContext`]
//! facts and the selected-context [`ActivityActor`] on its
//! serializable Holding transaction: construct [`PgCrmWork`] for
//! the lead/activity reads and [`PgCrmWorkFilter`] for the filter.
//! The fail-closed defaults ([`DenyingCrmWorkPurchase`],
//! [`DenyingCrmWorkFilter`]) leak no work if mounted unwired. The
//! `!beta` job skip and production `crm` module gate remain Work
//! Projection binding concerns; the retained `crmWork` has no
//! owner-side module gate. Department scopes both halves (lead plan
//! binds, activity work-rows binds).
//!
//! HTTP: mount
//! [`crate::public::crm_work_http::crm_work_http_router`] behind a
//! composition `CrmWorkHttpBackend` to serve
//! `GET /api/v1/holdings/{slug}/crm/work` (WorkItem array).

pub use crate::adapters::crm_work::{PgCrmWork, PgCrmWorkFilter, work_filter_kind};
pub use crate::application::crm_work::{
    CrmWorkFilterContext, CrmWorkFilterPort, CrmWorkFuture, CrmWorkPurchasePort, CrmWorkRead,
    DenyingCrmWorkFilter, DenyingCrmWorkPurchase, crm_work, crm_work_purchased,
};
pub use crate::domain::crm_work::{
    CrmLeadWorkRow, CrmSalesPurchase, CrmWorkEntry, crm_activity_work_entry, crm_lead_work_entry,
    crm_work_entries, drain_crm_work_entries, filter_crm_work_entries, purchase_visible,
    source_invalid,
};
