//! Native R3 owner slice for the retained Next people catch-all reads
//! `GET .../people/hire-handoffs` (`hireHandoffQueue`) and
//! `GET .../people/templates` (`peopleTemplatesData`), previously the
//! last people-payroll-owned GET branches with no owner-local Rust
//! route. Queue rows execute the Rust-owned talent plan
//! `talent_rd_hire_handoff_queue`; templates execute
//! `people_payroll_rd_holding_templates_adopted`. Gates mirror the
//! retained applications (queue: `people.manage` then company scope;
//! templates: holding scope then `organization.manage`). The POST
//! siblings (hire-handoff consume, template publish/adopt) and every
//! other catch-all branch stay in TS; see the r16w11 lane report for
//! the per-subpath inventory. No TypeScript SQL or fallback is added.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{CatchallFuture, HireQueueRead, TemplatesRead};
pub use domain::{
    CatchallActor, QueueRow, TemplateRow, TemplatesData, company_hr_scope_required,
    configuration_invalid, holding_required, invalid, permission_required, require_queue,
    require_templates, unavailable, valid_id, valid_slug,
};
pub use http::{CatchallReadsTarget, router, router_with_readers};
pub use postgres::{PgCatchallReads, SQL_QUEUE, SQL_TEMPLATES};

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("acme-co"));
        assert!(!valid_id("bad id"));
    }
}
