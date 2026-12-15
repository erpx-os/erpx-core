//! Native R3 owner slice for the payroll tail reads served by the retained
//! Next people catch-all:
//! `GET .../people/payroll/thai-configuration`,
//! `GET .../people/payroll/posting-options`,
//! `GET .../people/payroll/cost-assignments/{engagementId}`,
//! `GET .../people/pay-groups/{id}/schedule`,
//! `GET .../people/payroll/runs/{id}/liabilities`,
//! `GET .../people/payroll/runs/{id}/review-file`,
//! `GET .../people/payments/batches/{id}/file`,
//! `GET .../people/summary`.
//!
//! Statements are the Rust-owned `people_payroll_rd_*` contracts plus the
//! finance-owned `finance_rd_*` payroll contracts they already execute on
//! the same holding database. Access gates and the statutory obligation
//! assembly mirror the retained TypeScript applications in `domain`. The
//! retained `readiness` read (composition hash/Thai-evidence/adjustment
//! ports) and `other-liabilities` read (finance state + purchased access)
//! are not mounted here. Exported file bytes cross through the composition
//! `PayrollFileRead` port. No TypeScript SQL or fallback is added, and the
//! retained Next route is left in place for the lead.
//!
//! The `summary` read mirrors `peopleSummary` with no permission gate,
//! like the retained application. Its purchase wrapper (`people.directory`
//! history, current-authority recheck, live IAM reload, and the
//! `people.payroll` history strip of `payroll.read`) is omitted like the
//! sibling reads: the gateway-injected permissions are trusted, so under
//! enforced purchase mode the native `payrollRuns` count can differ from
//! the retained route. Binding the shared purchase port is the lead's
//! composition decision.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{FileReadFuture, PayrollFileRead, PayrollTailRead, TailFile, TailReadFuture};
pub use domain::{
    LIABILITY_KINDS, Obligation, PostedRun, ScheduleDto, SummaryDto, SummaryScope, THAI_PACK_JSON,
    TailActor, can_manage_people, company_scope_required, configuration_invalid,
    engagement_not_found, invalid, liability_ambiguous, liability_invalid, obligation,
    pay_group_not_found, payment_file_not_found, payment_file_unavailable, permission_required,
    posting_missing, require_company_scope, require_permission, review_export_not_found,
    review_export_unavailable, revision_required, summary_runs_visible, summary_scope, unavailable,
    valid_id, valid_slug,
};
pub use http::{TailReadsTarget, router, router_with_reader};
pub use postgres::{
    PgPayrollTailRead, SQL_COST_ASSIGNMENTS, SQL_COST_ENGAGEMENT, SQL_LIABILITY_CREDITS,
    SQL_PAYMENT_FILE, SQL_POSTED_RUN, SQL_POSTING_ACCOUNTS, SQL_POSTING_CHARTS, SQL_POSTING_GROUPS,
    SQL_POSTING_MAPPINGS, SQL_POSTING_PERIODS, SQL_REVIEW_FILE, SQL_SCHEDULE_GROUP,
    SQL_STATUTORY_REMITTED, SQL_SUMMARY_ACTIVE, SQL_SUMMARY_CONTRACTOR, SQL_SUMMARY_PENDING_LEAVE,
    SQL_SUMMARY_PEOPLE, SQL_SUMMARY_RUNS, SQL_THAI_EMPLOYEES, SQL_THAI_PROFILES,
};

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("acme-co"));
        assert!(!valid_id("bad id"));
    }
}
