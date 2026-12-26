//! Native Work Projection intake/review Pg backend contract.
pub use crate::adapters::work_intake_review_backend::{
    ExpenseDetailPurchase, ExpenseDetailPurchaseProbe, LeavePurchaseProbe,
    PgWorkIntakeReviewBackend, SQL_ACTIVE_STAFF_SCOPE, WorkIntakeReviewActorFacts,
    active_staff_service_scope, actor_context_from_facts, actor_facts_from_context,
    in_service_workspace, inventory_preparation, resolve_expense_detail_purchase,
    resolve_leave_purchase,
};
