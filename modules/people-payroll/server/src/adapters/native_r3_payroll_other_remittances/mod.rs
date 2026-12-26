//! Native R3 owner slice for the retained other-liability
//! remittance writes `remitPayrollOtherLiability`,
//! `importPayrollOtherLiabilityBankEvidence` and
//! `ignorePayrollOtherLiabilityBankEvidence`
//! (`POST .../people/payroll/runs/{id}/other-remittances[...]`)
//! plus the statutory remit `remitPayrollLiability`
//! (`POST .../people/payroll/runs/{id}/remit`). Owner reads,
//! one-transaction staged commits with retained-evidence proof
//! re-reads inside the unit and the workflow ledger live here;
//! journal/money/bank-import planning and the production
//! statutory/module fences stay composition ports. No
//! TypeScript SQL or fallback is added.

mod application;
mod domain;
mod http;
mod postgres;

pub use application::{
    BankPort, CommitIgnore, CommitImport, CommitOther, CommitStatutory, FailClosedBank,
    FailClosedJournal, FailClosedModule, FailClosedMoney, FailClosedStatutory, JournalPort,
    JournalReq, ModulePort, MoneyPort, MoneyReq, RemitFuture, RemitPorts, RemitReads, RemitUnit,
    StatBankTxRow, StatutoryPort, ignore_bank_evidence, import_bank_evidence, key_invalid,
    remit_other, remit_statutory,
};
pub use domain::{
    BANK_MARKER, Balance, BankIgnoreInput, BankIgnoreResult, BankImportInput, BankImportPlan,
    BankImportPublic, BankRow, Bind, EvidenceRow, FinanceState, IGNORE_PROOF, JournalLine,
    JournalPlan, MoneyPlan, OP_BANK_IGNORE, OP_BANK_IMPORT, OP_REMIT_OTHER, OP_REMIT_STATUTORY,
    OTHER_DESCRIPTIONS, PostedRunRow, PreparedLine, References, RemitActor, RemitOtherInput,
    RemitOtherResult, RemitStatutoryInput, RemitStatutoryResult, RetainedEvidence,
    STATUTORY_DESCRIPTIONS, SourceImage, Stmt, actor_image, bank_command_input_json,
    bank_ignore_input_json, bank_ignore_stored, bank_stored_result, changed_bank, changed_remit,
    configuration_invalid, context_key, decimal_to_minor, int_value, invalid, js_num, js_num_value,
    js_stringify, liability_balances, minor_to_decimal, num_field, parse_bank_ignore,
    parse_bank_import, parse_remit_other, parse_remit_statutory, permission_required,
    references_unchanged, remit_other_input_json, remit_statutory_input_json, request_hash,
    require_permission, require_unit_scope, retained_evidence, sha256_hex, statutory_description,
    text_field, unavailable, valid_commit_key, valid_id, valid_iso_date, valid_slug,
};
pub use http::{RemitTarget, router, router_with_ports, router_with_ports_external};
pub use postgres::{
    ALL_STATEMENTS, GUARD_BANK_MATCH, GUARD_BANK_STMT, GUARD_LIABILITY, GUARD_RUN_POSTED,
    PgOtherRemittances, SQL_ACCOUNTS, SQL_BANK_ACCOUNT, SQL_BANK_TX, SQL_CHARTS, SQL_CREDITS,
    SQL_EVIDENCE, SQL_IGNORE, SQL_JOURNAL, SQL_JOURNAL_IMAGE, SQL_LINES, SQL_LOCK, SQL_MAPPINGS,
    SQL_MATCH_OTHER, SQL_MATCH_STATUTORY, SQL_MONEY_IMAGE, SQL_MONEY_SETTINGS, SQL_OPEN_PERIODS,
    SQL_OTHER_ITEMS, SQL_OTHER_SOURCE, SQL_PERIODS_ALL, SQL_POSTED_RUN, SQL_RATES,
    SQL_REMIT_INSERT, SQL_REMITTANCES, SQL_REMITTED, SQL_REPLAY, SQL_RULES, SQL_SCALES, SQL_SCHEMA,
    SQL_STATUTORY_INSERT,
};

#[cfg(test)]
mod tests {
    use super::domain::valid_id;

    #[test]
    fn owner_slice_exports_pure_contracts() {
        assert!(valid_id("payroll-remit-1"));
        assert!(!valid_id("bad id"));
    }
}
