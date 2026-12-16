//! PostgreSQL expense department/identity ports.
//!
//! Composition binds these to `ExpenseDepartmentPort` /
//! `ExpenseIdentityPort` for the retained expense-routing and
//! Records `requestAccess` spending/resource sub-ports. The
//! department port mirrors the Organization department-route and
//! department-step reads byte-exact (see
//! `adapters::expense_ports` provenance); the identity port mirrors
//! the Identity lane-11 `identity_ids` read. Denials arrive as
//! `Ok(false)`/empty/blocked-route per the retained semantics;
//! source failures propagate as unavailable.
pub use crate::adapters::expense_ports::{PgExpenseDepartmentPort, PgExpenseIdentityPort};
