//! Native Work Projection intake/review PostgreSQL ports contract.
pub use crate::adapters::work_intake_review_postgres::{
    ExpenseOptionsScope, LeaveSummaryScope, PgWorkIntakeReviewPeople, RequestPageScope,
    SQL_EXPENSE_ACCOUNTS, SQL_EXPENSE_OPEN_PERIODS, SQL_EXPENSE_PAYEES,
    SQL_EXPENSE_PEOPLE_OPTIONS, SQL_LEAVE_ACTIVE_STAFF, SQL_LEAVE_POLICY_MATCH,
    SQL_LEAVE_SUMMARY_BALANCE, SQL_LEAVE_SUMMARY_HOLIDAYS, SQL_LEAVE_SUMMARY_REQUESTS,
    SQL_LEAVE_SUMMARY_TYPES, SQL_REQUEST_PAGE_CURRENCY, SQL_REQUEST_PAGE_NODES, SQL_ROUTE_PEOPLE,
    SQL_WORK_REVIEW_REQUESTER_LEGAL_NAME,
};
pub use crate::domain::work_intake_review::{
    ApprovalStepFact, ApprovalViewFact, AttachmentFact, ExpenseDetailFact, FlowFact, FlowStepFact,
    LeaveDetailFact, RequestDetailFact, RequestItemFact, RoutePersonFact, TaskDetailFact,
    WorkReviewFuture, WorkReviewPorts, REVIEW_KINDS,
};
