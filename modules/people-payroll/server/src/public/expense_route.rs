//! Owner-local expense route-stack ports for Workflow spending routes.
//!
//! Composition binds [`ExpenseDepartmentPort`] to the Organization
//! department-route owner and [`ExpenseIdentityPort`] to Identity
//! Access person identities, then calls [`expense_route`] /
//! [`legacy_expense_route`] / [`spending_step_candidates`] /
//! [`expense_pool_candidates`] on the caller's Holding connection.
//! The `No*` defaults fail loud for unbound compositions. The
//! retained `requireExpensePurchasedHistory` guard half is
//! [`require_expense_purchased_history`] (catalogue history fact via
//! [`expense_purchased_access`], then the actor assignment-image
//! revalidation via [`require_expense_purchase_authority`]).
pub use crate::adapters::expense_route::{
    DepartmentRouteInput, ExpenseDepartmentPort, ExpenseIdentityPort, ExpensePortFuture,
    ExpensePurchaseAuthorityActor, ExpensePurchasedAccess, ExpenseRouteClaimFact, ExpenseRouteFact,
    ExpenseRouteRequest, LegacyHeadFact, LevelRankFact, NoExpenseDepartmentPort,
    NoExpenseIdentityPort, PoolInstanceFact, PoolStepFact, RouteStepFact, SavedStepFact,
    SpendingExceptionFact, SpendingKind, SpendingStepCandidatesRequest, SpendingTemplateFact,
    active_level_ranks, decoration_can_manage,
    department_step_still_eligible, expense_pool_candidates, expense_purchase_authority_image,
    expense_purchased_access, expense_route, expense_route_claim, has_independent_spending_team,
    independent_accounting_candidates, legacy_department_head, legacy_expense_route,
    parse_active_level_ranks, parse_spending_template, reporting_chain,
    require_expense_purchase_authority, require_expense_purchased_history, resource_request_route,
    role_user_ids, select_spending_exception, spending_step_candidates, spending_template,
};
