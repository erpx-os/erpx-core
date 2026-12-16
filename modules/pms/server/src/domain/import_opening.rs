//! Native PMS opening-balance verification decisions (pure).
//!
//! This mirrors the retained `verifyOpening`
//! (`application/import.ts:283-319`) branch for branch: every imported guest
//! with a Finance `partyId` must be an active THB customer; a batch whose
//! opening totals are all zero must name no journal; otherwise the journal
//! must be the independently posted opening journal for the property chart
//! on the business date, each positive due must carry its own distinct
//! Finance opening invoice, the journal's receivable schedules must number
//! exactly those invoices, and the five GL control accounts must balance
//! to the guest totals. The Finance fact reads themselves are Finance-owned
//! (`erpx_finance_server::public::pms_import_opening`); this module owns
//! only the decisions, codes and messages, in the retained order.
use crate::domain::pms_import::PreviewTotals;
use crate::domain::property_cutover::CutoverAccounts;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::HashSet;

fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

/// `PMS_IMPORT_CUSTOMER`: a guest `partyId` is not an active THB customer
/// in the caller's Company.
pub fn customer_error() -> BusinessError {
    conflict(
        "PMS_IMPORT_CUSTOMER",
        "Use an active THB Finance customer in this company.",
    )
}

/// `PMS_IMPORT_JOURNAL`: the batch totals are all zero yet a journal was
/// selected for it.
pub fn journal_error_no_balances() -> BusinessError {
    conflict("PMS_IMPORT_JOURNAL", "This batch has no opening balances.")
}

/// `PMS_IMPORT_JOURNAL`: the batch carries opening balances but no journal
/// was selected.
pub fn journal_error_missing() -> BusinessError {
    conflict(
        "PMS_IMPORT_JOURNAL",
        "Select an independently posted opening journal for the balances.",
    )
}

/// `PMS_IMPORT_JOURNAL`: the selected journal is not a posted, independently
/// approved opening journal in the property chart on the business date.
pub fn journal_error_invalid() -> BusinessError {
    conflict(
        "PMS_IMPORT_JOURNAL",
        "The journal must be posted, independently approved, in this chart and on the cutover date.",
    )
}

/// `PMS_IMPORT_RECEIVABLE`: a positive due has no opening invoice id, or
/// the same invoice id is claimed by two reservation rows.
pub fn receivable_error_separate() -> BusinessError {
    conflict(
        "PMS_IMPORT_RECEIVABLE",
        "Each opening receivable must have a separate original Finance invoice.",
    )
}

/// `PMS_IMPORT_RECEIVABLE`: the opening invoice does not match the Finance
/// journal, customer, account and guest balance exactly.
pub fn receivable_error_match() -> BusinessError {
    conflict(
        "PMS_IMPORT_RECEIVABLE",
        "The opening invoice must match the Finance journal, customer, account and guest balance exactly.",
    )
}

/// `PMS_IMPORT_RECEIVABLE`: the journal holds a different number of
/// receivable schedules than the batch's distinct opening invoices.
pub fn receivable_error_schedules() -> BusinessError {
    conflict(
        "PMS_IMPORT_RECEIVABLE",
        "Include every receivable schedule from this hotel opening journal exactly once.",
    )
}

/// `PMS_IMPORT_GL_DIFFERENCE`: a control account's journal balance does not
/// equal the guest opening total expected of it.
pub fn gl_difference_error() -> BusinessError {
    conflict(
        "PMS_IMPORT_GL_DIFFERENCE",
        "Guest opening totals do not match the posted opening control accounts.",
    )
}

/// Whether every opening pocket total is zero (or absent), the retained
/// `[due, advance, deposit, advanceTax].some(Boolean)` test negated.
pub fn totals_are_zero(totals: &PreviewTotals) -> bool {
    totals.due == 0 && totals.advance == 0 && totals.deposit == 0 && totals.advance_tax == 0
}

/// One reservation row's opening-receivable claim: the Finance opening
/// invoice it names, its due amount, and the guest's Finance party. The
/// party is the imported guest's `partyId`, which the retained simulation
/// stamps onto the guest account (`import.ts:228-230`), so no simulated
/// snapshot is needed to supply it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpeningReceivable<'a> {
    pub invoice_id: Option<&'a str>,
    pub due: i64,
    pub party_id: Option<&'a str>,
}

/// Claim one opening invoice id for a reservation row. A missing or empty
/// id, or one already claimed by an earlier row, is the retained
/// separate-invoice failure; the caller records each claimed id in `seen`
/// so the journal schedule count can be compared against the set size.
pub fn claim_invoice_id<'a>(
    seen: &mut HashSet<&'a str>,
    invoice_id: Option<&'a str>,
) -> Result<&'a str, BusinessError> {
    match invoice_id {
        Some(id) if !id.is_empty() && seen.insert(id) => Ok(id),
        _ => Err(receivable_error_separate()),
    }
}

/// The five expected GL control balances in the retained check order:
/// receivable `+due`, advance `-advance`, deposit `-deposit`,
/// prepaidTax `+advanceTax`, tax `-advanceTax`. An absent configured
/// account stays `None`; the caller binds it as the empty id the retained
/// flow would query, which balances to zero and so fails any nonzero
/// expectation with the same GL difference.
pub fn expected_gl_balances<'a>(
    accounts: &'a CutoverAccounts,
    totals: &PreviewTotals,
) -> [(Option<&'a str>, i64); 5] {
    [
        (accounts.receivable.as_deref(), totals.due),
        (accounts.advance.as_deref(), totals.advance.saturating_neg()),
        (accounts.deposit.as_deref(), totals.deposit.saturating_neg()),
        (accounts.prepaid_tax.as_deref(), totals.advance_tax),
        (accounts.tax.as_deref(), totals.advance_tax.saturating_neg()),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn totals(due: i64, advance: i64, advance_tax: i64, deposit: i64) -> PreviewTotals {
        PreviewTotals {
            due,
            advance,
            advance_tax,
            deposit,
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

    #[test]
    fn zero_totals_require_every_pocket_zero() {
        assert!(totals_are_zero(&totals(0, 0, 0, 0)));
        assert!(!totals_are_zero(&totals(1, 0, 0, 0)));
        assert!(!totals_are_zero(&totals(0, 1, 0, 0)));
        assert!(!totals_are_zero(&totals(0, 0, 1, 0)));
        assert!(!totals_are_zero(&totals(0, 0, 0, 1)));
    }

    #[test]
    fn expected_balances_follow_the_retained_order_and_signs() {
        let accounts = accounts();
        let totals = totals(100, 40, 7, 25);
        let expected = expected_gl_balances(&accounts, &totals);
        assert_eq!(
            expected,
            [
                (Some("acct-receivable"), 100),
                (Some("acct-advance"), -40),
                (Some("acct-deposit"), -25),
                (Some("acct-prepaid-tax"), 7),
                (Some("acct-tax"), -7),
            ]
        );
        // Absent accounts stay absent, pocket by pocket.
        let bare_accounts = CutoverAccounts::default();
        let bare = expected_gl_balances(&bare_accounts, &totals);
        assert!(bare.iter().all(|(account, _)| account.is_none()));
        assert_eq!(bare[0].1, 100);
        assert_eq!(bare[4].1, -7);
    }

    #[test]
    fn invoice_claims_require_a_fresh_nonempty_id() {
        let mut seen = HashSet::new();
        assert_eq!(claim_invoice_id(&mut seen, Some("inv-1")).unwrap(), "inv-1");
        assert_eq!(
            claim_invoice_id(&mut seen, Some("inv-1")).unwrap_err().code,
            "PMS_IMPORT_RECEIVABLE"
        );
        assert_eq!(
            claim_invoice_id(&mut seen, None).unwrap_err().code,
            "PMS_IMPORT_RECEIVABLE"
        );
        assert_eq!(
            claim_invoice_id(&mut seen, Some("")).unwrap_err().code,
            "PMS_IMPORT_RECEIVABLE"
        );
        assert_eq!(seen.len(), 1);
    }

    #[test]
    fn errors_carry_the_retained_codes_and_messages() {
        for (error, code, message) in [
            (
                customer_error(),
                "PMS_IMPORT_CUSTOMER",
                "Use an active THB Finance customer in this company.",
            ),
            (
                journal_error_no_balances(),
                "PMS_IMPORT_JOURNAL",
                "This batch has no opening balances.",
            ),
            (
                journal_error_missing(),
                "PMS_IMPORT_JOURNAL",
                "Select an independently posted opening journal for the balances.",
            ),
            (
                journal_error_invalid(),
                "PMS_IMPORT_JOURNAL",
                "The journal must be posted, independently approved, in this chart and on the cutover date.",
            ),
            (
                receivable_error_separate(),
                "PMS_IMPORT_RECEIVABLE",
                "Each opening receivable must have a separate original Finance invoice.",
            ),
            (
                receivable_error_match(),
                "PMS_IMPORT_RECEIVABLE",
                "The opening invoice must match the Finance journal, customer, account and guest balance exactly.",
            ),
            (
                receivable_error_schedules(),
                "PMS_IMPORT_RECEIVABLE",
                "Include every receivable schedule from this hotel opening journal exactly once.",
            ),
            (
                gl_difference_error(),
                "PMS_IMPORT_GL_DIFFERENCE",
                "Guest opening totals do not match the posted opening control accounts.",
            ),
        ] {
            assert_eq!(error.code, code);
            assert_eq!(error.message, message);
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }
}
