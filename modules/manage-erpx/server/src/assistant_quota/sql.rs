//! Manage ERPX-owned Company monthly AI allowance for the guided-intake
//! `assistant-quota` guard. The projection is byte-identical to
//! `financeAiCompanyAllowanceSql` / `recordsAiMonthlyLimitSql`; the single
//! Company bind stays with the caller.

/// Retained allowance: beta-policy limit, defaulting to 100 when absent.
pub const FINANCE_AI_COMPANY_ALLOWANCE_SQL: &str =
    "COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=$1),100)";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowance_matches_the_retained_owner_fragments() {
        assert_eq!(
            FINANCE_AI_COMPANY_ALLOWANCE_SQL,
            "COALESCE((SELECT ai_monthly_limit FROM beta_policy WHERE company_id=$1),100)"
        );
    }
}
