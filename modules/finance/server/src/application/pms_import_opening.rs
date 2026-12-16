//! Finance-owned opening-facts read port for the PMS cutover import.
//!
//! The retained PMS `verifyOpening` reads five Finance facts on the
//! import unit: an active THB customer per guest party, the independently
//! posted opening journal for a chart on a business date, one exact
//! opening-invoice match per positive due, the journal's receivable
//! schedule count, and each control account's journal balance. Finance
//! owns those reads (the registered lock/read statements below); the PMS
//! consumer owns the decisions. Implementations run on the caller's
//! connection inside the caller's unit — the lock statements keep their
//! `FOR SHARE` effects there — and mint no authority of their own.
use erpx_platform_shared_server::public::BusinessError;
use std::{future::Future, pin::Pin};

pub type FinancePmsImportOpeningFuture<'a, T, E> =
    Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

/// Read-only Finance opening-facts repository. One method per retained
/// fact read, in the retained call order; existence reads answer whether
/// the exact registered statement matched a row.
pub trait FinancePmsImportOpeningFactsRepository: Send {
    type Error: From<BusinessError> + Send;

    /// `finance_lock_parties_rows`: the party is an active THB customer
    /// in this Company.
    fn customer_active_thb<'a>(
        &'a mut self,
        party_id: &'a str,
        company_id: &'a str,
    ) -> FinancePmsImportOpeningFuture<'a, bool, Self::Error>;

    /// `finance_lock_journals_rows`: the journal is posted, opening, in
    /// this chart on this business date, and posted independently of its
    /// creator (`iam_same_person` over creator/poster in this Company).
    fn opening_journal_posted<'a>(
        &'a mut self,
        journal_id: &'a str,
        company_id: &'a str,
        chart_id: &'a str,
        business_date: &'a str,
    ) -> FinancePmsImportOpeningFuture<'a, bool, Self::Error>;

    /// `finance_lock_invoices_rows`: the opening invoice sits on this
    /// journal with both outstanding and total equal to `due_minor`, is
    /// posted THB `opening_import` stock, and debits the receivable
    /// account for this party.
    fn opening_invoice_matches<'a>(
        &'a mut self,
        invoice_id: &'a str,
        company_id: &'a str,
        journal_id: &'a str,
        due_minor: i64,
        receivable_account_id: &'a str,
        party_id: &'a str,
    ) -> FinancePmsImportOpeningFuture<'a, bool, Self::Error>;

    /// `finance_rd_pms_import_receivable_count`: receivable schedules
    /// with outstanding balance on this journal in this Company.
    fn receivable_schedule_count<'a>(
        &'a mut self,
        company_id: &'a str,
        journal_id: &'a str,
    ) -> FinancePmsImportOpeningFuture<'a, i64, Self::Error>;

    /// `finance_rd_pms_import_account_balance`: `sum(debit_minor -
    /// credit_minor)` over this journal's lines for one account.
    fn account_balance<'a>(
        &'a mut self,
        journal_id: &'a str,
        account_id: &'a str,
    ) -> FinancePmsImportOpeningFuture<'a, i64, Self::Error>;
}
