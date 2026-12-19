//! Native R3 owner slice for the seven retained payroll-run writes:
//! `POST .../payroll/runs/{id}/adjustments|adjustment-edit|corrections|
//! submit-review|export-review|accounting-preview` and
//! `POST .../payroll/corrections/{id}/decide`. Reads resolve the
//! Rust-owned `people_payroll_rd_*` contracts, guards/locks/statements
//! the owner registries, and money/journal/files/attachment/
//! notification/module/benefits effects sit behind composition ports
//! (see `application`). The retained Next catch-all branches stay in
//! place for the lead to cut over per route; no TypeScript SQL or
//! fallback is added here.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    BindingContext, BindingRequest, BindingStep, FinishRequest, JournalLineOut,
    JournalPrepareRequest, MoneyRequest, NotificationRequest, PayrollAttachmentBindingPort,
    PayrollBenefitGuardPort, PayrollFilePutPort, PayrollJournalPreparePort, PayrollMoneyPort,
    PayrollModulePort, PayrollNotificationPort, PreparedBinding, RunWriteFuture, RunWritePorts,
    RunWriteStore, accounting_preview, create_adjustment, decide_correction, edit_adjustment,
    export_review, journal_port_unavailable, request_correction, submit_review,
};
pub use domain::{
    AccrualItemRow, AccrualRunRow, AdjustmentCreateInput, AdjustmentEditInput, AdjustmentValues,
    CorrectionDecisionInput, CorrectionDetailRow, CorrectionRequestInput, CorrectionRunRow,
    EditRow, ExportItemRow, ExportRunRow, MappingRow, PackRow, PayGroupFact, PeriodRow, PostInput,
    PostRunRow, RunWritesActor, RunWritesTarget, SourceGuardRun, SubmitReviewInput, SubmitRunRow,
    TimeSourceRow, ValidAccountRow, csv_cell, minor_to_decimal, valid_command_key, valid_date,
};
pub use http::{MAX_BODY, router};
pub use postgres::{
    GUARD_KINDS, LOCK_KINDS, PgRunWriteStore, READ_KINDS, SQL_ACCRUAL_ACCOUNTS, SQL_POST_EFFECT,
    SQL_POST_NEXT, SQL_POST_PERIODS, STATEMENT_KINDS, renumber,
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
