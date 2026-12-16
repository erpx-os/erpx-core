//! Owner-local retirement-clearance work-rows port for Work Projection.
//!
//! Composition/WP binding skips the job for beta actors and applies
//! the production `people_payroll` module gate itself, projects the
//! authorized context onto [`RetirementWorkActor`], calls
//! [`read_retirement_work_items`] on the Holding transaction, then
//! applies the enforced people-work purchase filter stage
//! ([`filter_retirement_work_items`] over the source-read map it
//! resolves on the same connection; `None` in disabled/shadow mode).
//! The retained presentation is [`retirement_work_item`].

pub use crate::adapters::retirement_work::{
    CONTRACT_VERSION, RETIREMENT_TASKS_KIND, RETIREMENT_WORK_TYPE, RetirementSourceFact,
    RetirementWorkActor, RetirementWorkItem, RetirementWorkRow, clearance_permission,
    filter_retirement_work_items, read_retirement_work_items, read_retirement_work_rows,
    retirement_work_item, retirement_work_items,
};
