//! Finance-owned opening-facts read port for the PMS cutover import.
//!
//! Composition binds [`PgFinancePmsImportOpeningFacts`] on the PMS
//! import unit's connection and adapts it to the PMS consumer port; the
//! adapter executes only the registered Finance lock/read statements
//! (`finance_lock_parties_rows`, `finance_lock_journals_rows`,
//! `finance_lock_invoices_rows`, `finance_rd_pms_import_receivable_count`,
//! `finance_rd_pms_import_account_balance`) and mints no authority beyond
//! the caller's Company selection.
pub use crate::adapters::pms_import_opening_postgres::PgFinancePmsImportOpeningFacts;
pub use crate::application::pms_import_opening::{
    FinancePmsImportOpeningFactsRepository, FinancePmsImportOpeningFuture,
};
