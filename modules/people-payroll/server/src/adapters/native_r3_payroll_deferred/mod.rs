//! Native R3 owner slice for the deferred payroll branches served by the
//! retained Next people catch-all (packet `payroll-deferred-packet`):
//! `GET .../people/payroll/runs/{id}/readiness`,
//! `GET .../people/payroll/runs/{id}/other-liabilities`,
//! `GET .../people/{id}`.
//! (`GET .../people/summary` already landed in
//! `native_r3_payroll_tail_reads`; this module is distinct from it.)
//!
//! Statements are the Rust-owned `people_payroll_rd_*` contracts from
//! `native_read_sql.rs` plus the native-lane-8 Thai pack/group facts.
//! Thai evidence and adjustment inputs/freshness are owner-local Pg ports
//! in `postgres` (same crate). Benefits inputs, finance state and the
//! shared purchase port are composition ports (`DeferredPorts`); see
//! `application` for None semantics. The other-liabilities GET replicates
//! the retained unit's source/finance/purchase rechecks read-only (no
//! transaction, leases or queued-authority reload; gateway trusted like
//! the sibling slices), and its POST siblings stay in TS.
//!
//! Byte-identity proofs owed before mounting (packet §1.4.1, §2.4.2):
//! the snapshot digest against a stored `input_digest` fixture, and the
//! `contextKey`/source-image strings against the retained unit. The
//! retained Next route is left in place for the lead.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    CompositionPorts, DeferredFuture, DeferredPorts, EnforcementPort, PayrollAdjustmentPort,
    PayrollBenefitSourcePort, PayrollDeferredRead, PayrollOtherFinancePort,
    PayrollOtherFinanceState, PurchasedAccess, PurchasedAccessPort, Purpose, ThaiEvidencePort,
    WorkforcePurchasePort, get_person, other_liabilities, payroll_readiness,
};
pub use domain::{
    Blocker, DeferredActor, NOT_READY_CODES, OTHER_BANK_IGNORE_FORMAT, OTHER_BANK_MARKER_FORMAT,
    OTHER_DESCRIPTIONS, OtherLiability, OtherSource, ReadinessDto, ReadinessRun, RetainedEvidence,
    THAI_ADAPTER_ID, THAI_PACK_JSON, ThaiEvidence, business, can_manage_people,
    can_read_compensation, canonical, company_scope_required, configuration_invalid, equal,
    full_profile, invalid, invalid_query, js_stringify, js_stringify_sorted, liability_invalid,
    payroll_other_context, person_details_forbidden, person_not_found, posting_missing,
    recognized_thai_pack, remittance_source_changed, require_company_scope, require_permission,
    run_not_found, sha256_hex, snapshot_digest, timezone_invalid, trimmed_person, unavailable,
    valid_id, valid_slug,
};
pub use http::{DeferredTarget, router, router_with_reader};
pub use postgres::{
    PgPayrollAdjustmentPort, PgPayrollDeferredRead, PgThaiEvidencePort, SQL_ADJ_INPUTS_ROW,
    SQL_ADJ_ORIGINAL_ITEM, SQL_ADJ_ORIGINAL_RUN, SQL_ADJ_ORIGINAL_SLIPS, SQL_ADJ_PRIOR_ADJUSTMENTS,
    SQL_ADJ_SOURCE_FRESH_ROW, SQL_ADJ_TIME_SOURCES, SQL_COST_ASSIGNMENTS, SQL_COST_ENGAGEMENTS,
    SQL_COST_TIME, SQL_DIRECTORY_PERSON, SQL_LOCAL_DATE, SQL_OTHER_ITEMS,
    SQL_OTHER_SCHEMA_AVAILABLE, SQL_OTHER_SOURCE, SQL_PERSON_COMPENSATION,
    SQL_PERSON_LEAVE_ASSIGNMENT, SQL_PERSON_LEAVE_ENFORCED, SQL_PERSON_LEAVE_OPEN,
    SQL_PERSON_RECOMMENDED_LEAVE, SQL_PERSON_RECOMMENDED_PAY, SQL_PERSON_REVISIONS,
    SQL_PERSON_TIME_ENFORCED, SQL_PERSON_TIME_OPEN, SQL_READINESS_CONTRACTORS,
    SQL_READINESS_EMPLOYEES, SQL_READINESS_MISSING, SQL_READINESS_MISSING_OVERTIME,
    SQL_READINESS_PENDING_TIME, SQL_READINESS_RUN, SQL_READINESS_TIMEZONE, SQL_SOURCE_ADVANCES,
    SQL_SOURCE_COMPENSATION, SQL_SOURCE_COST_ASSIGNMENTS, SQL_SOURCE_CURRENT, SQL_SOURCE_ENTRIES,
    SQL_SOURCE_GROUP, SQL_SOURCE_HANDOFFS, SQL_SOURCE_PAYEE, SQL_SOURCE_ROWS,
    SQL_THAI_COUNTRY_PACK, SQL_THAI_PAY_GROUP, SQL_THAI_PRIOR_ITEMS, SQL_THAI_PROFILES_EFFECTIVE,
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
