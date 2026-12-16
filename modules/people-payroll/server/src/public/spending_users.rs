//! Owner-local `spendingUsers` read for Workflow spending routes.
//!
//! Composition binds `spending_users` against the invoice/expense
//! definitions branches that call the retained `spendingUsers`
//! (strict spending-policy snapshots), and `spending_user_ids`
//! (the inherent user-id projection) against the Finance invoice
//! payment-flow external facts port's `invoice_spending_users`
//! arm 1:1.
pub use crate::adapters::spending_users::{
    RosterPerson, RosterPosition, SpendingScope, SpendingUserFact, filter_spending_users,
    reporting_issues, roster_facts, spending_user_ids, spending_users, today_of,
};
