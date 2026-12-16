//! Native R3 owner slice for the retained payroll recovery
//! writes `requestPayrollRecovery`, `consentPayrollRecovery`,
//! `reviewPayrollRecovery` and `recognizePayrollRecovery`
//! (`POST .../people/payroll/runs/{id}/recoveries`,
//! `POST .../people/payroll/recoveries/{id}/consent|review|recognize`).
//! Owner reads, one-transaction staged commits (current-grant
//! guard, source-bound/first-period/own-consent/review-version/
//! recognition-version/current-mapping/current-schedule guards,
//! advisory/row locks, recovery/event/money/journal/advance
//! writes) and the workflow ledger live here; the finance money
//! snapshot, journal planning and PMS module fence stay
//! composition ports. No TypeScript SQL or fallback is added.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    ConsentCommit, FailClosedJournal, FailClosedModule, FailClosedMoney, JournalPort,
    JournalPrepare, ModulePort, MoneyPort, MoneySnapshot, RecognizeCommit, RecognizePlan,
    RecoveryFuture, RecoveryPorts, RecoveryReads, RecoveryUnit, RequestPlan, ReviewCommit,
    consent_recovery, recognize_recovery, request_recovery, review_recovery,
};
pub use domain::{
    Bind, ConsentInput, ConsentResult, EmployeeRow, JournalLine, JournalPlan, MappingRow,
    MoneyPlan, OriginRow, POLICY_EFFECTIVE_FROM, POLICY_EFFECTIVE_TO, POLICY_INDIVIDUAL_BPS,
    POLICY_JSON, POLICY_VERSION, PaidRow, RecognizeInput, RecognizeResult, RecoveryActor,
    RecoveryRow, RequestInput, RequestResult, ReviewInput, ReviewResult, SlipRow, Stmt,
    consent_document, consent_input_json, date_of_ms, deduction_ceiling, escaped, evaluate_version,
    grant_revoked, invalid, minor_to_decimal, parse_consent, parse_recognize, parse_request,
    parse_review, period_offset, permission_required, recognize_input_json, recovery_changed,
    recovery_not_found, request_hash, require_company_scope, require_permission, review_input_json,
    sha256_hex, source_snapshot_json, unavailable, valid_id, valid_iso_date, valid_slug,
};
pub use http::{RecoveryTarget, router_with_ports, router_with_ports_external};
pub use postgres::{
    ALL_STATEMENTS, GUARD_CURRENT_MAPPING, GUARD_FIRST_PERIOD, GUARD_GRANT, GUARD_OWN_CONSENT,
    GUARD_RECOGNITION_VERSION, GUARD_REVIEW_VERSION, GUARD_SOURCE_BOUND, PgRecoveries,
    SQL_ADVANCE_INSERT, SQL_CHART, SQL_CONSENT_NAME, SQL_CONSENT_UPDATE, SQL_EVENT, SQL_GRANT_READ,
    SQL_INSERT, SQL_INSTALLMENT, SQL_LOCK_ADVISORY, SQL_LOCK_ROW, SQL_MONEY_INSERT,
    SQL_ORIGINAL_ITEM, SQL_ORIGINAL_RUN, SQL_ORIGINAL_SLIPS, SQL_RECOGNIZE_MAPPING,
    SQL_RECOGNIZE_UPDATE, SQL_RECOVERY_ROW, SQL_REPLAY, SQL_REQUEST_EMPLOYEE, SQL_REQUEST_PAID,
    SQL_REVIEW_UPDATE,
};

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("payroll-recovery-1"));
        assert!(!valid_id("bad id"));
    }
}
