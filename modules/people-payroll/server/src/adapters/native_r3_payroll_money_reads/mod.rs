//! Native R3 owner slice for the payroll money reads served by the retained
//! Next people catch-all:
//! `GET .../people/payroll/payslips[/{id}[/export]]`,
//! `GET .../people/payroll/runs/{id}/payslips`,
//! `GET .../people/payroll/advances`,
//! `GET .../people/payroll/recoveries[/{id}/agreement]`.
//!
//! Payslip statements are the Rust-owned lane-8 contracts executed with
//! sqlx in `postgres`; advance/recovery pages execute the Rust-owned
//! `people_payroll_rd_*` contracts from `native_read_sql.rs`. Access
//! selection mirrors the retained TypeScript applications in `domain`.
//! The live grant re-checks stay identity-access reads behind composition
//! (the gateway-injected context headers are trusted, as in the sibling
//! R3 slices). The retained money writes (`issue-payslips`, advance and
//! recovery commands) are not mounted here. No TypeScript SQL or fallback
//! is added, and the retained Next route is left in place for the lead.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{MoneyReadFuture, PayrollMoneyRead, PayslipExport};
pub use domain::{
    MoneyActor, PayslipDetail, PayslipListItem, PayslipPayment, RECOVERY_POLICY_JSON,
    advance_forbidden, advance_privileged, configuration_invalid, invalid, payslip_broad,
    payslip_checksum_invalid, payslip_not_found, permission_required, recovery_broad,
    recovery_not_found, unavailable, valid_id, valid_slug,
};
pub use http::{MoneyReadsTarget, router, router_with_reader};
pub use postgres::{
    PgPayrollMoneyRead, SQL_ADVANCE_OPTIONS_OWN, SQL_ADVANCE_OPTIONS_PRIV, SQL_ADVANCE_ROWS_OWN,
    SQL_ADVANCE_ROWS_PRIV, SQL_PAYSLIP_EXPORT_BYTES, SQL_PAYSLIP_PAYMENT, SQL_RECOVERY_BY_ID_ALL,
    SQL_RECOVERY_BY_ID_OWN, SQL_RECOVERY_EVENTS, SQL_RECOVERY_PAGE_ALL, SQL_RECOVERY_PAGE_OWN,
    own_slips_sql, slip_sql,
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
