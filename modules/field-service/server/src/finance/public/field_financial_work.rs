//! Native Field financial work-rows port (Work Projection F4).
//!
//! Binding contract for Work Projection's `fieldFinancialWork` source:
//! - Job construction stays with Work Projection: the retained job is
//!   built for every actor holding `finance.read` and
//!   `module.finance.read` — beta actors are not skipped — behind the
//!   retained production `finance` module gate. The owner port itself
//!   denies to empty without either permission, or without a history
//!   axis across `finance.accounting` / `finance.service-invoice`; it
//!   never errors for those denials.
//! - Resolve [`FieldFinancialPurchaseAccess`] on the caller's Holding
//!   connection (`history` + `can_post_invoice` under the retained
//!   current-assignment revalidation; `None` only when package
//!   enforcement is disabled), acquire
//!   [`lock_field_financial_work_sources`] before the first snapshot in
//!   the composition's reviewed lock order, then call
//!   [`read_field_financial_work_rows`] on that same transaction. Rows
//!   are the Field-owned invoice/journal candidates from the registered
//!   finance-lineage plans, company-scoped and bound at 10,000.
//! - Branch/department scope is not in the candidate plans: retain it
//!   per row through the existing owner reads (service invoice history /
//!   field journal flow on the same connection, with `can_post_invoice`
//!   for the Flow views). A per-row Forbidden/NotFound from those reads
//!   skips the row (deny-to-empty per row, exactly as the retained
//!   composition skipped hidden history); Conflict/Unavailable and any
//!   other failure propagate — source drift never becomes an empty
//!   source. Rows are ordered by kind, then finance record id.
//! - Map each remaining row with [`field_financial_work_item`] over its
//!   record + Flow view: creator / current-step primary / history actor
//!   (or a blocked manager) sees the item; queue, category,
//!   relationships, next action, blocker and responsible queue follow
//!   the retained presentation exactly.
//! - Once bound, remove `fieldFinancialWork` from WP's unavailable-source
//!   list: owner denials arrive as an empty row list, never as an
//!   unavailable source; malformed candidate/flow rows still fail closed.
pub use crate::finance::adapters::field_financial_work::{
    lock_field_financial_work_sources, read_field_financial_work_rows,
};
pub use crate::finance::domain::field_financial_work::{
    FIELD_FINANCIAL_WORK_LIMIT, FIELD_FINANCIAL_WORK_SOURCE, FieldFinancialCategory,
    FieldFinancialKind, FieldFinancialPurchaseAccess, FieldFinancialQueue, FieldFinancialWorkActor,
    FieldFinancialWorkItem, FieldFinancialWorkRow, field_financial_denied, field_financial_href,
    field_financial_work_item, validate_field_financial_actor,
};
