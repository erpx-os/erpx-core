//! Owner-local PG authority helpers for expense attachment reads.
//!
//! The retained `getExpense` duties the attachment facade leaves to
//! composition, landed owner-side so composition binds them 1:1 on
//! its connection: [`read_expense_visible_row`] (registered
//! visible-row plan verbatim, incl. `iam_same_person` clauses and
//! the `expense.review.read` assignment scope),
//! [`read_expense_current_reader`] (audit-reader assignment plan,
//! recorded-participant plan, then approval `can_decide`, lazily in
//! oracle order), [`expense_same_person`] /
//! [`read_expense_person_aliases`] / [`expense_same_person_pg`]
//! (person-alias resolution), plus the individual plan probes
//! [`expense_audit_reader`] and [`expense_participant`]. See the
//! adapter module for the full census and remaining gaps.
pub use crate::adapters::expense_attachment_authority::{
    expense_audit_reader, expense_can_account, expense_current_reader_short_circuit,
    expense_participant, expense_same_person, expense_same_person_pg, read_expense_current_reader,
    read_expense_person_aliases, read_expense_visible_row,
};
