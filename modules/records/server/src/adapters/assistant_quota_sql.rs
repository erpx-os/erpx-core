//! Records-owned SQL for the guided-intake `assistant-quota` guard. The
//! company/month count is byte-identical to the retired TS monthly count,
//! with the retained `count` alias and int cast; binds stay with the caller.

/// Retained request-AI monthly count, company then month.
pub const REQUEST_MONTHLY_USAGE_COUNT_SQL: &str =
    "SELECT count(*)::int count FROM request_ai_usage WHERE company_id=$1 AND month=$2";

#[cfg(test)]
mod tests {
    use super::*;

    const RETAINED: &str = include_str!("ai-usage-projection.ts");

    #[test]
    fn request_count_matches_the_retained_owner_fragment() {
        assert_eq!(
            REQUEST_MONTHLY_USAGE_COUNT_SQL,
            "SELECT count(*)::int count FROM request_ai_usage WHERE company_id=$1 AND month=$2"
        );
        // The TS monthly-count and records-usage exports were retired in
        // lane 183; this Rust owner is now the only statement of the count.
        assert!(!RETAINED.contains("requestAiUsageMonthlyCountSql"));
        assert!(!RETAINED.contains("recordsRequestUsageSql"));
        assert!(!RETAINED.contains("'count(*)::int count'"));
    }
}
