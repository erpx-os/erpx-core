//! Native-owned Payroll finance-record journal source for the cross-owner
//! read tail.
//!
//! The closed Payroll ledger-history source (payroll postings, payment
//! settlements, statutory remittances and recoveries, each projected as
//! `company_id, journal_id id`) was the statement text spliced by the
//! Finance document-purchases reader through
//! `rootOwnerExistsSql(roots, journal, 'owner_source')` under the
//! `people.payroll` capability. Its exact bytes now live in this owner's
//! JSON contract, bound into Rust with `include_str!` and read by the
//! TypeScript adapter through the same contract port. No statement token
//! remains in that TypeScript adapter; the Finance consumer still prepares
//! its own composed statement with its own binds until composition mounts
//! a native owner port for it (outside this owner scope).

/// Native-owned SQL contract for the Payroll finance-record journal source.
pub const FINANCE_RECORD_SOURCES_JSON: &str = include_str!("finance-record-sources.json");

#[derive(serde::Deserialize)]
struct FinanceRecordSources {
    #[serde(rename = "payrollFinanceJournal")]
    payroll_finance_journal: String,
}

static SOURCES: std::sync::OnceLock<FinanceRecordSources> = std::sync::OnceLock::new();

fn sources() -> &'static FinanceRecordSources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(FINANCE_RECORD_SOURCES_JSON)
            .expect("payroll finance record sources SQL contract must be valid JSON")
    })
}

/// Frozen Payroll finance-record journal identity source: one
/// `company_id, journal_id id` row per posted payroll posting, settled
/// payroll payment settlement, posted statutory remittance and recognized
/// payroll recovery.
pub fn payroll_finance_record_journal() -> &'static str {
    &sources().payroll_finance_journal
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn journal_source_is_the_contract_value() {
        let parsed: serde_json::Value =
            serde_json::from_str(FINANCE_RECORD_SOURCES_JSON).expect("valid JSON contract");
        assert_eq!(
            payroll_finance_record_journal(),
            parsed["payrollFinanceJournal"]
                .as_str()
                .expect("journal string")
        );
        assert_eq!(payroll_finance_record_journal().len(), 1103);
    }

    #[test]
    fn journal_source_keeps_four_company_scoped_posted_branches() {
        let journal = payroll_finance_record_journal();
        assert_eq!(journal.matches("SELECT ").count(), 4);
        assert_eq!(journal.matches("UNION SELECT ").count(), 3);
        assert_eq!(journal.matches("company_id").count(), 12);
        assert_eq!(journal.matches("journal_id id").count(), 4);
        for needle in [
            "FROM hr_payroll_postings p JOIN hr_payroll_runs r ON r.id=p.run_id\n    WHERE r.status='posted'",
            "FROM hr_payroll_payment_settlements s\n      JOIN hr_payment_batches b ON b.id=s.batch_id AND b.company_id=s.company_id AND b.source_type='payroll'\n      JOIN hr_payroll_runs r ON r.id=b.source_id AND r.company_id=b.company_id AND r.status='posted'\n      JOIN hr_payment_batch_items i ON i.id=s.batch_item_id AND i.batch_id=b.id AND i.status='settled'",
            "FROM hr_payroll_statutory_remittances s\n      JOIN hr_payroll_runs r ON r.id=s.run_id AND r.company_id=s.company_id AND r.status='posted'",
            "FROM hr_payroll_recoveries s\n      JOIN hr_payroll_runs r ON r.id=s.original_run_id AND r.company_id=s.company_id AND r.status='posted'\n      JOIN hr_payroll_items i ON i.id=s.original_item_id AND i.run_id=r.id AND i.engagement_id=s.engagement_id AND i.status='posted'\n    WHERE s.status='recognized' AND s.journal_id IS NOT NULL",
        ] {
            assert!(journal.contains(needle), "missing branch: {needle}");
        }
    }

    #[test]
    fn journal_source_is_read_only_and_lock_free() {
        let upper = payroll_finance_record_journal().to_uppercase();
        for forbidden in [
            "INSERT INTO",
            "DELETE FROM",
            "UPDATE ",
            "FOR UPDATE",
            "FOR SHARE",
            "LOCK TABLE",
            "PG_ADVISORY",
        ] {
            assert!(!upper.contains(forbidden), "found {forbidden}");
        }
        assert!(!payroll_finance_record_journal().contains('?'));
        assert!(!payroll_finance_record_journal().contains('$'));
    }

    #[test]
    fn typescript_adapter_carries_no_statement_token() {
        let ts = include_str!("finance-record-sources.ts");
        assert!(!ts.contains("SELECT "), "TS adapter must not own SQL text");
        assert!(ts.contains("payrollFinanceRecordSources"));
        assert!(ts.contains("finance-record-sources.json"));
        assert!(ts.contains("pp_lock_payroll_finance_record_sources"));
    }

    #[test]
    fn native_port_reexports_the_frozen_source() {
        let port = include_str!("../public/finance_record_sources.rs");
        assert!(port.contains("payroll_finance_record_journal"), "port");
        assert!(port.contains("FINANCE_RECORD_SOURCES_JSON"), "port");
    }
}
