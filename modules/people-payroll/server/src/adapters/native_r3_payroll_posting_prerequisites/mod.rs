//! Native R3 owner slice for the retained payroll posting
//! prerequisites writes (`POST .../people/payroll/posting-prerequisites/
//! confirmations|charts|accounts|periods|rates`) and read
//! (`GET .../people/payroll/posting-prerequisites`), the final-pay
//! cancellation (`GET|POST .../people/payroll/runs/{id}/final-pay-cancellation`)
//! and the posted-payslip issue
//! (`POST .../people/payroll/runs/{id}/issue-payslips`). Owner reads,
//! locks, guards and one-transaction staged commits live here; the
//! commercial purchase boundary and the PMS module fence stay
//! composition ports. The retained Next catch-all branches stay in
//! place for the lead to cut over per route; no TypeScript SQL or
//! fallback is added here.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    FailClosedModule, FailClosedPurchase, ModulePort, PostingFuture, PostingPorts, PostingStore,
    PreparedSlip, PurchaseAccess, PurchasePort, cancel_final_pay, confirm_posting, create_posting,
    final_pay_view, issue_payslips, prerequisites,
};
pub use domain::{
    AccountInput, AccountResult, AccountRow, ChartInput, ChartResult, ChartRow, ConfirmationInput,
    ConfirmationResult, FinalPayInput, FinalPayResult, FinalPaySource, FinalPayView, IssuableItem,
    IssuableRun, IssueInput, IssueResult, MAX_BODY, MoneyRow, OP_ACCOUNT, OP_CHART,
    OP_FINAL_PAY_CANCEL, OP_ISSUE_PAYSLIPS, OP_PERIOD, OP_RATE, PayGroupRow, PeriodInput,
    PeriodResult, PeriodRow, PostingActor, PostingRequest, PrerequisiteAccount, PrerequisiteChart,
    PrerequisiteGroup, PrerequisitePeriod, PrerequisiteRate, PrerequisitesView, RateInput,
    RateResult, RateRow, References, account_invalid, cancellation_forbidden, chart_currency,
    chart_not_found, chart_request_json, commit_key_required, confirmation_not_found,
    context_changed, context_key, date10, escaped, final_pay_blocker, final_pay_changed,
    final_pay_not_found, final_pay_schema_required, final_pay_unavailable,
    final_pay_versions_changed, finance_scope, fingerprint, idempotency_conflict, invalid,
    invalid_fx_rate, invalid_period, issue_json, known_currency, minor_to_decimal, parse_account,
    parse_chart, parse_confirmation, parse_final_pay, parse_issue, parse_period,
    parse_prerequisite_selection, parse_rate, pay_group_not_found, payroll_scope,
    payslip_changed_identity, payslip_changed_posting, payslip_empty, payslip_not_found_grant,
    payslip_not_found_role, payslip_not_postable, payslip_scope, payslip_snapshot_json,
    payslip_source_digest, posting_changed, prerequisite_empty, rate_currency, rate_positive,
    render_payslip, require_money_scale, require_permission, sha256_hex, stamp_json,
    trim_rate_text, unavailable, valid_commit_key, valid_id, valid_iso_date, valid_slug,
};
pub use http::{PostingTarget, router, router_with_ports};
pub use postgres::{
    PgPostingStore, SQL_ACCOUNT_INSERT, SQL_ACCOUNTS, SQL_ACTIVE_GRANT, SQL_CANCELLATION_GRANT,
    SQL_CHART_INSERT, SQL_CHART_ROW, SQL_CHARTS, SQL_COMMAND_RECEIPT_RECORD, SQL_COMPANY_NAME,
    SQL_FINAL_EVENT, SQL_FINAL_MONEY, SQL_GROUPS, SQL_ISSUABLE_ITEMS, SQL_ISSUABLE_RUN,
    SQL_LOCK_ATTACHMENT_SOURCES, SQL_LOCK_CHARTS_SETTINGS, SQL_LOCK_FINAL_JOURNALS,
    SQL_LOCK_RECEIPTS, SQL_LOCK_WRITER_ACCOUNT, SQL_LOCK_WRITER_CHART, SQL_LOCK_WRITER_PERIOD,
    SQL_LOCK_WRITER_RATE, SQL_MAPPINGS, SQL_MONEY, SQL_MONEY_SCALE, SQL_PAYSLIP_INSERT,
    SQL_PAYSLIP_POSTING, SQL_PERIOD_INSERT, SQL_PERIODS, SQL_PREP_CANCEL, SQL_RATE_INSERT,
    SQL_RATES, SQL_RECEIPT_IMAGE, SQL_RECEIPT_IMAGE_BY_KEY, SQL_RUN_CANCEL, SQL_SAME_PERSON,
    renumber,
};

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("posting-prereq-1"));
        assert!(!valid_id("bad id"));
    }
}
