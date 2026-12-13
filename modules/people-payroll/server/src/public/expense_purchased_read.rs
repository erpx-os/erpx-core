//! Owner-local purchased-read wrapper prep for expense reads
//! (`withExpensePurchasedRead` port): pure gate/presentation/legacy
//! trigger cores plus the PG read composition helper in retained
//! TS order (history purchase check → authority capture → caller
//! read → deferred flush → authority recheck → history recheck).
//! The flush and the workflow legacy-approval initialization write
//! stay composition-bound through [`ExpensePurchasedReadPorts`]
//! (fail-loud defaults); transaction ownership and unit nesting
//! stay composition-side.
pub use crate::adapters::expense_purchased_read::{
    EXPENSE_PURCHASE_CAPABILITY, ExpensePresentationFlags, ExpensePurchasedReadPorts,
    ExpensePurchasedReadRun, decorate_expense_row_map, decorate_expense_work_row,
    decorate_expense_work_rows, expense_can_edit, expense_can_review, expense_is_legacy,
    expense_legacy_ids, expense_presentation_flags, expense_purchased_history_gate,
    initialize_legacy_approval_for_get, initialize_legacy_approvals_for_list,
    legacy_init_ids_for_list, legacy_init_needed_for_get, with_expense_purchased_read_pg,
};

/// Contract version of this owner-local port.
pub const CONTRACT_VERSION: &str = "people-payroll.expense-purchased-read.v1";
