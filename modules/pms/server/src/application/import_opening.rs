//! Native PMS opening-balance verification use case.
//!
//! `verify_opening` is the retained `verifyOpening`
//! (`application/import.ts:283-319`) short-circuit sequence over a
//! caller-supplied facts port: active-THB-customer checks first, the
//! zero-total journal rule, the posted opening-journal check, one exact
//! Finance invoice match per positive due, the receivable-schedule count
//! and finally the five GL control balances. The port is PMS-local; the
//! composition binds it on the caller's connection to the Finance-owned
//! reads (`erpx_finance_server::public::pms_import_opening`), so this
//! layer issues no SQL and mints no authority. Preview/approve wiring is
//! the lead's composition step: call this after the cutover gate and the
//! simulated report, on the same connection/unit as the import command.
use crate::domain::import_opening::{
    OpeningReceivable, claim_invoice_id, customer_error, expected_gl_balances, gl_difference_error,
    journal_error_invalid, journal_error_missing, journal_error_no_balances,
    receivable_error_match, receivable_error_schedules, totals_are_zero,
};
use crate::domain::pms_import::PreviewTotals;
use crate::domain::property_cutover::CutoverAccounts;
use erpx_platform_shared_server::public::BusinessError;
use std::collections::HashSet;
use std::{future::Future, pin::Pin};

pub type PmsImportOpeningFuture<'a, T, E> = Pin<Box<dyn Future<Output = Result<T, E>> + Send + 'a>>;

/// Read-only Finance opening-facts port consumed by [`verify_opening`].
/// One method per retained fact read, all on the caller's connection; the
/// Finance PG adapter executes the registered Finance statements with
/// their `FOR SHARE` lock effects in this exact call order.
pub trait PmsImportOpeningFactsRepository: Send {
    type Error: From<BusinessError> + Send;

    /// The party is an active THB customer in this Company.
    fn customer_active_thb<'a>(
        &'a mut self,
        party_id: &'a str,
        company_id: &'a str,
    ) -> PmsImportOpeningFuture<'a, bool, Self::Error>;

    /// The journal is posted, opening, in this chart on this business
    /// date, and posted independently of its creator.
    fn opening_journal_posted<'a>(
        &'a mut self,
        journal_id: &'a str,
        company_id: &'a str,
        chart_id: &'a str,
        business_date: &'a str,
    ) -> PmsImportOpeningFuture<'a, bool, Self::Error>;

    /// The opening invoice matches this journal, both due amounts, the
    /// receivable account, the currency/status/source rules and the party.
    fn opening_invoice_matches<'a>(
        &'a mut self,
        invoice_id: &'a str,
        company_id: &'a str,
        journal_id: &'a str,
        due_minor: i64,
        receivable_account_id: &'a str,
        party_id: &'a str,
    ) -> PmsImportOpeningFuture<'a, bool, Self::Error>;

    /// How many receivable schedules with outstanding balance the journal
    /// holds in this Company.
    fn receivable_schedule_count<'a>(
        &'a mut self,
        company_id: &'a str,
        journal_id: &'a str,
    ) -> PmsImportOpeningFuture<'a, i64, Self::Error>;

    /// `sum(debit_minor - credit_minor)` over the journal's lines for one
    /// account.
    fn account_balance<'a>(
        &'a mut self,
        journal_id: &'a str,
        account_id: &'a str,
    ) -> PmsImportOpeningFuture<'a, i64, Self::Error>;
}

/// Everything `verifyOpening` needs besides the Finance facts: the
/// Company selection, the property chart/business date (the retained
/// journal lookup binds `config.chartId` and the snapshot business date),
/// the selected journal, the simulated report totals, one entry per
/// definition guest (`Some` only where the guest carries a Finance
/// `partyId`), one entry per definition reservation, and the property's
/// control accounts.
pub struct VerifyOpeningInput<'a> {
    pub company_id: &'a str,
    pub chart_id: Option<&'a str>,
    pub business_date: &'a str,
    pub journal_id: Option<&'a str>,
    pub totals: &'a PreviewTotals,
    pub guest_party_ids: &'a [Option<&'a str>],
    pub receivables: &'a [OpeningReceivable<'a>],
    pub accounts: &'a CutoverAccounts,
}

/// The retained `verifyOpening` sequence, in its original order: guests
/// first (even for a zero-total batch), then the zero-total journal rule
/// or the posted-journal check, then per-positive-due distinct invoice
/// matches, the schedule count, and the five GL control balances. The
/// first failure short-circuits with its retained code; later facts are
/// never read.
pub async fn verify_opening<R: PmsImportOpeningFactsRepository>(
    input: &VerifyOpeningInput<'_>,
    repository: &mut R,
) -> Result<(), R::Error> {
    for party_id in input.guest_party_ids.iter().flatten() {
        if !repository
            .customer_active_thb(party_id, input.company_id)
            .await?
        {
            return Err(R::Error::from(customer_error()));
        }
    }
    if totals_are_zero(input.totals) {
        return match input.journal_id {
            Some(_) => Err(R::Error::from(journal_error_no_balances())),
            None => Ok(()),
        };
    }
    let journal_id = input
        .journal_id
        .ok_or_else(|| R::Error::from(journal_error_missing()))?;
    let posted = match input.chart_id {
        Some(chart_id) => {
            repository
                .opening_journal_posted(journal_id, input.company_id, chart_id, input.business_date)
                .await?
        }
        // An unconfigured chart matches no journal, exactly as the
        // retained lookup bound with an absent chart id does.
        None => false,
    };
    if !posted {
        return Err(R::Error::from(journal_error_invalid()));
    }
    let mut seen: HashSet<&str> = HashSet::new();
    for row in input.receivables.iter().filter(|row| row.due > 0) {
        let invoice_id = claim_invoice_id(&mut seen, row.invoice_id).map_err(R::Error::from)?;
        let matches = repository
            .opening_invoice_matches(
                invoice_id,
                input.company_id,
                journal_id,
                row.due,
                input.accounts.receivable.as_deref().unwrap_or(""),
                row.party_id.unwrap_or(""),
            )
            .await?;
        if !matches {
            return Err(R::Error::from(receivable_error_match()));
        }
    }
    let schedules = repository
        .receivable_schedule_count(input.company_id, journal_id)
        .await?;
    if schedules != seen.len() as i64 {
        return Err(R::Error::from(receivable_error_schedules()));
    }
    for (account, expected) in expected_gl_balances(input.accounts, input.totals) {
        let value = repository
            .account_balance(journal_id, account.unwrap_or(""))
            .await?;
        if value != expected {
            return Err(R::Error::from(gl_difference_error()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    /// Fact fake recording every call in order, so tests can prove both
    /// the retained sequence and that a failure short-circuits it.
    #[derive(Default)]
    struct Fake {
        customers: HashMap<String, bool>,
        journal_posted: bool,
        invoices: HashMap<String, bool>,
        schedules: i64,
        balances: HashMap<String, i64>,
        calls: Vec<String>,
    }

    impl Fake {
        fn passing() -> Self {
            let mut fake = Fake {
                journal_posted: true,
                schedules: 2,
                ..Fake::default()
            };
            fake.customers.insert("party-1".into(), true);
            fake.customers.insert("party-2".into(), true);
            fake.invoices.insert("inv-1".into(), true);
            fake.invoices.insert("inv-2".into(), true);
            for (account, balance) in [
                ("acct-receivable", 150),
                ("acct-advance", -40),
                ("acct-deposit", -25),
                ("acct-prepaid-tax", 7),
                ("acct-tax", -7),
            ] {
                fake.balances.insert(account.into(), balance);
            }
            fake
        }
    }

    impl PmsImportOpeningFactsRepository for Fake {
        type Error = BusinessError;

        fn customer_active_thb<'a>(
            &'a mut self,
            party_id: &'a str,
            _company_id: &'a str,
        ) -> PmsImportOpeningFuture<'a, bool, Self::Error> {
            self.calls.push(format!("customer:{party_id}"));
            let active = self.customers.get(party_id).copied().unwrap_or(false);
            Box::pin(async move { Ok(active) })
        }

        fn opening_journal_posted<'a>(
            &'a mut self,
            journal_id: &'a str,
            _company_id: &'a str,
            _chart_id: &'a str,
            _business_date: &'a str,
        ) -> PmsImportOpeningFuture<'a, bool, Self::Error> {
            self.calls.push(format!("journal:{journal_id}"));
            let posted = self.journal_posted;
            Box::pin(async move { Ok(posted) })
        }

        fn opening_invoice_matches<'a>(
            &'a mut self,
            invoice_id: &'a str,
            _company_id: &'a str,
            _journal_id: &'a str,
            _due_minor: i64,
            _receivable_account_id: &'a str,
            _party_id: &'a str,
        ) -> PmsImportOpeningFuture<'a, bool, Self::Error> {
            self.calls.push(format!("invoice:{invoice_id}"));
            let matches = self.invoices.get(invoice_id).copied().unwrap_or(false);
            Box::pin(async move { Ok(matches) })
        }

        fn receivable_schedule_count<'a>(
            &'a mut self,
            _company_id: &'a str,
            _journal_id: &'a str,
        ) -> PmsImportOpeningFuture<'a, i64, Self::Error> {
            self.calls.push("schedules".into());
            let count = self.schedules;
            Box::pin(async move { Ok(count) })
        }

        fn account_balance<'a>(
            &'a mut self,
            _journal_id: &'a str,
            account_id: &'a str,
        ) -> PmsImportOpeningFuture<'a, i64, Self::Error> {
            self.calls.push(format!("balance:{account_id}"));
            let balance = self.balances.get(account_id).copied().unwrap_or(0);
            Box::pin(async move { Ok(balance) })
        }
    }

    fn accounts() -> CutoverAccounts {
        CutoverAccounts {
            receivable: Some("acct-receivable".into()),
            advance: Some("acct-advance".into()),
            deposit: Some("acct-deposit".into()),
            prepaid_tax: Some("acct-prepaid-tax".into()),
            tax: Some("acct-tax".into()),
        }
    }

    fn totals() -> PreviewTotals {
        PreviewTotals {
            due: 150,
            advance: 40,
            advance_tax: 7,
            deposit: 25,
        }
    }

    fn zero_totals() -> PreviewTotals {
        PreviewTotals {
            due: 0,
            advance: 0,
            advance_tax: 0,
            deposit: 0,
        }
    }

    fn guests() -> [Option<&'static str>; 3] {
        [Some("party-1"), None, Some("party-2")]
    }

    fn receivables() -> [OpeningReceivable<'static>; 3] {
        [
            OpeningReceivable {
                invoice_id: Some("inv-1"),
                due: 100,
                party_id: Some("party-1"),
            },
            OpeningReceivable {
                invoice_id: Some("inv-2"),
                due: 50,
                party_id: Some("party-2"),
            },
            // Zero due: never invoice-checked, however it is shaped.
            OpeningReceivable {
                invoice_id: None,
                due: 0,
                party_id: None,
            },
        ]
    }

    fn input<'a>(
        totals: &'a PreviewTotals,
        guests: &'a [Option<&'a str>],
        receivables: &'a [OpeningReceivable<'a>],
        accounts: &'a CutoverAccounts,
    ) -> VerifyOpeningInput<'a> {
        VerifyOpeningInput {
            company_id: "company",
            chart_id: Some("chart-1"),
            business_date: "2026-11-01",
            journal_id: Some("journal-1"),
            totals,
            guest_party_ids: guests,
            receivables,
            accounts,
        }
    }

    #[tokio::test]
    async fn happy_path_reads_every_fact_in_retained_order() {
        let totals = totals();
        let guests = guests();
        let receivables = receivables();
        let accounts = accounts();
        let mut fake = Fake::passing();
        verify_opening(&input(&totals, &guests, &receivables, &accounts), &mut fake)
            .await
            .unwrap();
        assert_eq!(
            fake.calls,
            [
                "customer:party-1",
                "customer:party-2",
                "journal:journal-1",
                "invoice:inv-1",
                "invoice:inv-2",
                "schedules",
                "balance:acct-receivable",
                "balance:acct-advance",
                "balance:acct-deposit",
                "balance:acct-prepaid-tax",
                "balance:acct-tax",
            ]
        );
    }

    #[tokio::test]
    async fn inactive_customer_fails_first_and_short_circuits() {
        let totals = totals();
        let guests = [Some("party-1"), Some("party-9")];
        let receivables = receivables();
        let accounts = accounts();
        let mut fake = Fake::passing();
        let error = verify_opening(&input(&totals, &guests, &receivables, &accounts), &mut fake)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_CUSTOMER");
        assert_eq!(fake.calls, ["customer:party-1", "customer:party-9"]);
    }

    #[tokio::test]
    async fn zero_totals_accept_no_journal_and_reject_any_journal() {
        let totals = zero_totals();
        let guests = guests();
        let receivables = receivables();
        let accounts = accounts();
        let mut fake = Fake::passing();
        let mut no_journal = input(&totals, &guests, &receivables, &accounts);
        no_journal.journal_id = None;
        verify_opening(&no_journal, &mut fake).await.unwrap();
        // Customers are still checked; nothing Finance beyond them runs.
        assert_eq!(fake.calls, ["customer:party-1", "customer:party-2"]);

        let mut fake = Fake::passing();
        let error = verify_opening(&input(&totals, &guests, &receivables, &accounts), &mut fake)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_JOURNAL");
        assert_eq!(error.message, "This batch has no opening balances.");
        assert_eq!(fake.calls, ["customer:party-1", "customer:party-2"]);
    }

    #[tokio::test]
    async fn nonzero_totals_require_a_selected_posted_journal() {
        let totals = totals();
        let guests = guests();
        let receivables = receivables();
        let accounts = accounts();

        let mut fake = Fake::passing();
        let mut no_journal = input(&totals, &guests, &receivables, &accounts);
        no_journal.journal_id = None;
        let error = verify_opening(&no_journal, &mut fake).await.unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_JOURNAL");
        assert_eq!(
            error.message,
            "Select an independently posted opening journal for the balances."
        );
        assert!(!fake.calls.iter().any(|call| call.starts_with("journal")));

        let mut fake = Fake::passing();
        fake.journal_posted = false;
        let error = verify_opening(&input(&totals, &guests, &receivables, &accounts), &mut fake)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_JOURNAL");
        assert_eq!(
            error.message,
            "The journal must be posted, independently approved, in this chart and on the cutover date."
        );
        assert!(!fake.calls.iter().any(|call| call.starts_with("invoice")));

        // No configured chart can never post-match, and is not queried.
        let mut fake = Fake::passing();
        let mut no_chart = input(&totals, &guests, &receivables, &accounts);
        no_chart.chart_id = None;
        let error = verify_opening(&no_chart, &mut fake).await.unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_JOURNAL");
        assert!(!fake.calls.iter().any(|call| call.starts_with("journal")));
    }

    #[tokio::test]
    async fn duplicate_missing_or_mismatched_invoice_is_a_receivable_failure() {
        let totals = totals();
        let guests = guests();
        let accounts = accounts();

        // Second row reuses the first row's invoice: the first match runs,
        // the duplicate is rejected before any second invoice read.
        let duplicate = [
            OpeningReceivable {
                invoice_id: Some("inv-1"),
                due: 100,
                party_id: Some("party-1"),
            },
            OpeningReceivable {
                invoice_id: Some("inv-1"),
                due: 50,
                party_id: Some("party-2"),
            },
        ];
        let mut fake = Fake::passing();
        let error = verify_opening(&input(&totals, &guests, &duplicate, &accounts), &mut fake)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_RECEIVABLE");
        assert_eq!(
            error.message,
            "Each opening receivable must have a separate original Finance invoice."
        );
        assert_eq!(
            fake.calls.iter().filter(|c| **c == "invoice:inv-1").count(),
            1
        );
        assert!(!fake.calls.contains(&"schedules".to_string()));

        // A positive due without an invoice id fails the same way.
        let missing = [OpeningReceivable {
            invoice_id: None,
            due: 100,
            party_id: Some("party-1"),
        }];
        let mut fake = Fake::passing();
        let error = verify_opening(&input(&totals, &guests, &missing, &accounts), &mut fake)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_RECEIVABLE");
        assert_eq!(
            error.message,
            "Each opening receivable must have a separate original Finance invoice."
        );

        // An invoice Finance does not match fails before the count/GL reads.
        let mut fake = Fake::passing();
        fake.invoices.insert("inv-2".into(), false);
        let error = verify_opening(
            &input(&totals, &guests, &receivables(), &accounts),
            &mut fake,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_RECEIVABLE");
        assert_eq!(
            error.message,
            "The opening invoice must match the Finance journal, customer, account and guest balance exactly."
        );
        assert!(!fake.calls.contains(&"schedules".to_string()));
    }

    #[tokio::test]
    async fn schedule_count_mismatch_fails_before_any_gl_read() {
        let totals = totals();
        let guests = guests();
        let receivables = receivables();
        let accounts = accounts();
        let mut fake = Fake::passing();
        fake.schedules = 3;
        let error = verify_opening(&input(&totals, &guests, &receivables, &accounts), &mut fake)
            .await
            .unwrap_err();
        assert_eq!(error.code, "PMS_IMPORT_RECEIVABLE");
        assert_eq!(
            error.message,
            "Include every receivable schedule from this hotel opening journal exactly once."
        );
        assert!(fake.calls.contains(&"schedules".to_string()));
        assert!(!fake.calls.iter().any(|call| call.starts_with("balance")));
    }

    #[tokio::test]
    async fn each_gl_control_account_must_balance_to_its_guest_total() {
        let totals = totals();
        let guests = guests();
        let receivables = receivables();
        let accounts = accounts();
        for account in [
            "acct-receivable",
            "acct-advance",
            "acct-deposit",
            "acct-prepaid-tax",
            "acct-tax",
        ] {
            let mut fake = Fake::passing();
            fake.balances.insert(account.into(), 999);
            let error =
                verify_opening(&input(&totals, &guests, &receivables, &accounts), &mut fake)
                    .await
                    .unwrap_err();
            assert_eq!(error.code, "PMS_IMPORT_GL_DIFFERENCE", "{account}");
            assert_eq!(
                error.message,
                "Guest opening totals do not match the posted opening control accounts."
            );
            // The retained order stops at the first differing account.
            let last = fake.calls.last().unwrap();
            assert_eq!(last, &format!("balance:{account}"), "{account}");
        }
    }
}
