//! Native-owned read-tail R20 sources (pp-read-tail-r20-sources).
//! Exact bytes live in `pp-read-tail-r20-sources.json`, bound with `include_str!`;
//! the TypeScript adapter carries no statement token and keeps its export shape.
pub const PP_READ_TAIL_R20_SOURCES_JSON: &str = include_str!("pp-read-tail-r20-sources.json");

#[derive(serde::Deserialize)]
struct PpReadTailR20Sources {
    #[serde(rename = "ppRd20PayrollRuns")]
    pp_rd20_payroll_runs: String,
    #[serde(rename = "ppRd20PayrollPostings")]
    pp_rd20_payroll_postings: String,
    #[serde(rename = "ppRd20StatutoryRemittances")]
    pp_rd20_statutory_remittances: String,
    #[serde(rename = "ppRd20PayrollItems")]
    pp_rd20_payroll_items: String,
    #[serde(rename = "ppRd20PaymentBatches")]
    pp_rd20_payment_batches: String,
    #[serde(rename = "ppRd20PaymentBatchItems")]
    pp_rd20_payment_batch_items: String,
    #[serde(rename = "ppRd20PayrollPaymentSettlements")]
    pp_rd20_payroll_payment_settlements: String,
    #[serde(rename = "ppRd20PayrollRecoveries")]
    pp_rd20_payroll_recoveries: String,
    #[serde(rename = "ppRd20PayrollAdvances")]
    pp_rd20_payroll_advances: String,
    #[serde(rename = "ppRd20PayrollAdvanceRepayments")]
    pp_rd20_payroll_advance_repayments: String,
    #[serde(rename = "ppRd20HrEngagementsFrom")]
    pp_rd20_hr_engagements_from: String,
    #[serde(rename = "ppRd20LifecycleCasesCFrom")]
    pp_rd20_lifecycle_cases_c_from: String,
    #[serde(rename = "ppRd20LifecycleCasesCJoin")]
    pp_rd20_lifecycle_cases_c_join: String,
    #[serde(rename = "ppRd20AppliedPackagesApFrom")]
    pp_rd20_applied_packages_ap_from: String,
    #[serde(rename = "ppRd20HrPeopleHJoin")]
    pp_rd20_hr_people_h_join: String,
    #[serde(rename = "ppRd20HrPeoplePCompactJoin")]
    pp_rd20_hr_people_p_compact_join: String,
    #[serde(rename = "ppRd20HrEngagementsCompact")]
    pp_rd20_hr_engagements_compact: String,
}

static SOURCES: std::sync::OnceLock<PpReadTailR20Sources> = std::sync::OnceLock::new();
fn sources() -> &'static PpReadTailR20Sources {
    SOURCES.get_or_init(|| {
        serde_json::from_str(PP_READ_TAIL_R20_SOURCES_JSON)
            .expect("pp read-tail r20 sources SQL contract must be valid JSON")
    })
}
pub fn pp_rd20_payroll_runs() -> &'static str {
    &sources().pp_rd20_payroll_runs
}
pub fn pp_rd20_payroll_postings() -> &'static str {
    &sources().pp_rd20_payroll_postings
}
pub fn pp_rd20_statutory_remittances() -> &'static str {
    &sources().pp_rd20_statutory_remittances
}
pub fn pp_rd20_payroll_items() -> &'static str {
    &sources().pp_rd20_payroll_items
}
pub fn pp_rd20_payment_batches() -> &'static str {
    &sources().pp_rd20_payment_batches
}
pub fn pp_rd20_payment_batch_items() -> &'static str {
    &sources().pp_rd20_payment_batch_items
}
pub fn pp_rd20_payroll_payment_settlements() -> &'static str {
    &sources().pp_rd20_payroll_payment_settlements
}
pub fn pp_rd20_payroll_recoveries() -> &'static str {
    &sources().pp_rd20_payroll_recoveries
}
pub fn pp_rd20_payroll_advances() -> &'static str {
    &sources().pp_rd20_payroll_advances
}
pub fn pp_rd20_payroll_advance_repayments() -> &'static str {
    &sources().pp_rd20_payroll_advance_repayments
}
pub fn pp_rd20_hr_engagements_from() -> &'static str {
    &sources().pp_rd20_hr_engagements_from
}
pub fn pp_rd20_lifecycle_cases_c_from() -> &'static str {
    &sources().pp_rd20_lifecycle_cases_c_from
}
pub fn pp_rd20_lifecycle_cases_c_join() -> &'static str {
    &sources().pp_rd20_lifecycle_cases_c_join
}
pub fn pp_rd20_applied_packages_ap_from() -> &'static str {
    &sources().pp_rd20_applied_packages_ap_from
}
pub fn pp_rd20_hr_people_h_join() -> &'static str {
    &sources().pp_rd20_hr_people_h_join
}
pub fn pp_rd20_hr_people_p_compact_join() -> &'static str {
    &sources().pp_rd20_hr_people_p_compact_join
}
pub fn pp_rd20_hr_engagements_compact() -> &'static str {
    &sources().pp_rd20_hr_engagements_compact
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sources_are_the_contract_values() {
        let parsed: serde_json::Value =
            serde_json::from_str(PP_READ_TAIL_R20_SOURCES_JSON).expect("valid JSON contract");
        assert_eq!(
            pp_rd20_payroll_runs(),
            parsed["ppRd20PayrollRuns"].as_str().expect("string")
        );
        assert_eq!(pp_rd20_payroll_runs().len(), 29);
        assert_eq!(
            pp_rd20_payroll_postings(),
            parsed["ppRd20PayrollPostings"].as_str().expect("string")
        );
        assert_eq!(pp_rd20_payroll_postings().len(), 33);
        assert_eq!(
            pp_rd20_statutory_remittances(),
            parsed["ppRd20StatutoryRemittances"]
                .as_str()
                .expect("string")
        );
        assert_eq!(pp_rd20_statutory_remittances().len(), 46);
        assert_eq!(
            pp_rd20_payroll_items(),
            parsed["ppRd20PayrollItems"].as_str().expect("string")
        );
        assert_eq!(pp_rd20_payroll_items().len(), 30);
        assert_eq!(
            pp_rd20_payment_batches(),
            parsed["ppRd20PaymentBatches"].as_str().expect("string")
        );
        assert_eq!(pp_rd20_payment_batches().len(), 32);
        assert_eq!(
            pp_rd20_payment_batch_items(),
            parsed["ppRd20PaymentBatchItems"].as_str().expect("string")
        );
        assert_eq!(pp_rd20_payment_batch_items().len(), 36);
        assert_eq!(
            pp_rd20_payroll_payment_settlements(),
            parsed["ppRd20PayrollPaymentSettlements"]
                .as_str()
                .expect("string")
        );
        assert_eq!(pp_rd20_payroll_payment_settlements().len(), 44);
        assert_eq!(
            pp_rd20_payroll_recoveries(),
            parsed["ppRd20PayrollRecoveries"].as_str().expect("string")
        );
        assert_eq!(pp_rd20_payroll_recoveries().len(), 35);
        assert_eq!(
            pp_rd20_payroll_advances(),
            parsed["ppRd20PayrollAdvances"].as_str().expect("string")
        );
        assert_eq!(pp_rd20_payroll_advances().len(), 33);
        assert_eq!(
            pp_rd20_payroll_advance_repayments(),
            parsed["ppRd20PayrollAdvanceRepayments"]
                .as_str()
                .expect("string")
        );
        assert_eq!(pp_rd20_payroll_advance_repayments().len(), 43);
        assert_eq!(
            pp_rd20_hr_engagements_from(),
            parsed["ppRd20HrEngagementsFrom"].as_str().expect("string")
        );
        assert_eq!(pp_rd20_hr_engagements_from().len(), 348);
        assert_eq!(
            pp_rd20_lifecycle_cases_c_from(),
            parsed["ppRd20LifecycleCasesCFrom"]
                .as_str()
                .expect("string")
        );
        assert_eq!(pp_rd20_lifecycle_cases_c_from().len(), 338);
        assert_eq!(
            pp_rd20_lifecycle_cases_c_join(),
            parsed["ppRd20LifecycleCasesCJoin"]
                .as_str()
                .expect("string")
        );
        assert_eq!(pp_rd20_lifecycle_cases_c_join().len(), 338);
        assert_eq!(
            pp_rd20_applied_packages_ap_from(),
            parsed["ppRd20AppliedPackagesApFrom"]
                .as_str()
                .expect("string")
        );
        assert_eq!(pp_rd20_applied_packages_ap_from().len(), 292);
        assert_eq!(
            pp_rd20_hr_people_h_join(),
            parsed["ppRd20HrPeopleHJoin"].as_str().expect("string")
        );
        assert_eq!(pp_rd20_hr_people_h_join().len(), 235);
        assert_eq!(
            pp_rd20_hr_people_p_compact_join(),
            parsed["ppRd20HrPeoplePCompactJoin"]
                .as_str()
                .expect("string")
        );
        assert_eq!(pp_rd20_hr_people_p_compact_join().len(), 220);
        assert_eq!(
            pp_rd20_hr_engagements_compact(),
            parsed["ppRd20HrEngagementsCompact"]
                .as_str()
                .expect("string")
        );
        assert_eq!(pp_rd20_hr_engagements_compact().len(), 306);
    }
    #[test]
    fn typescript_adapter_carries_no_statement_token() {
        let ts = include_str!("pp-read-tail-r20-sources.ts");
        assert!(!ts.contains("SELECT "), "TS adapter must not own SQL text");
    }
}
