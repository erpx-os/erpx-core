//! Stable owner ports for the PMS opening-balance verification.
//!
//! Composition supplies the Company selection, the property chart/business
//! date and control accounts (via `property_cutover`), the simulated
//! report totals and definition rows, and binds
//! [`PmsImportOpeningFactsRepository`] on the caller's connection to the
//! Finance-owned reads; this module mints no authority and issues no SQL.
//! The import commands call [`verify_opening`] after their cutover gate
//! and simulated report to apply the retained `verifyOpening` checks.
pub use crate::application::import_opening::{
    PmsImportOpeningFactsRepository, PmsImportOpeningFuture, VerifyOpeningInput, verify_opening,
};
pub use crate::domain::import_opening::{
    OpeningReceivable, claim_invoice_id, customer_error, expected_gl_balances, gl_difference_error,
    journal_error_invalid, journal_error_missing, journal_error_no_balances,
    receivable_error_match, receivable_error_schedules, totals_are_zero,
};
