//! Public People Payroll SQL ports consumed by native callers.
pub use crate::adapters::assistant_quota_sql::{
    EXPENSE_AUTHORITY_SNAPSHOT_SQL, EXPENSE_MONTHLY_USAGE_COUNT_SQL, ExpenseAuthoritySnapshot,
    expense_authority_condition, expense_authority_snapshot,
};
