//! Native R3 owner slice for the retained payroll mapping /
//! cost-assignment writes `savePayrollAccountMapping`,
//! `verifyPayrollCostAssignment` and
//! `approvePayrollAccountMapping`
//! (`POST .../people/payroll/pay-groups/{id}/account-mappings`,
//! `POST .../people/payroll/cost-assignments/{id}/verify`,
//! `POST .../people/payroll/account-mappings/{id}/approve`).
//! Owner reads, one-transaction staged commits (cost-assignment
//! version guard + verify/insert/repair writes; mapping-review
//! guard + supersede/approve writes) and the workflow ledger
//! live here. No TypeScript SQL or fallback is added.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::MappingFuture;
pub use application::{
    MappingPorts, MappingReads, MappingUnit, approve_mapping, key_invalid, save_mapping,
    verify_assignment,
};
pub use domain::{
    ACCOUNT_FIELDS, AccountRow, ApproveResult, AssignmentRow, ChartRow, GroupRow, MappingActor,
    MappingRow, OP_APPROVE, OP_SAVE, OP_VERIFY, SaveInput, SaveResult, VerifyInput, VerifyResult,
    category_message, configuration_invalid, expected_version_json, invalid, mapped_ids,
    parse_expected_version, parse_save, parse_verify, permission_required, request_hash,
    required_category, save_input_json, sha256_hex, unavailable, valid_commit_key, valid_id,
    valid_slug, verify_input_json,
};
pub use http::{MappingTarget, router, router_with_ports};
pub use postgres::{
    ALL_STATEMENTS, GUARD_COST_VERSION, GUARD_MAPPING_REVIEW, PgAccountMappings, SQL_ACCOUNTS,
    SQL_APPROVE, SQL_ASSIGNMENT, SQL_CHART, SQL_COST_REPAIR, SQL_GROUP, SQL_HISTORY,
    SQL_MAPPING_ROW, SQL_REPAIR_TIME, SQL_REPLAY, SQL_SAVE, SQL_SUPERSEDE, SQL_VERIFY_ASSIGN,
    SQL_VERIFY_INSERT,
};

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("payroll-mapping-1"));
        assert!(!valid_id("bad id"));
    }
}
