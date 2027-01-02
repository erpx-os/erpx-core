#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayrollSummary {
    pub people: i64,
    pub active: i64,
    pub contractors: i64,
    pub payroll_runs: i64,
    pub pending_leave: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PayrollMonthRow {
    pub pay_month: String,
    pub currency: String,
    pub run_count: i64,
    pub headcount: i64,
    pub gross_minor: i64,
    pub deductions_minor: i64,
    pub employer_cost_minor: i64,
    pub net_minor: i64,
}

pub fn payroll_month_ok(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 7 || bytes[4] != b'-' {
        return false;
    }
    if !bytes[..4].iter().all(u8::is_ascii_digit) || !bytes[5..].iter().all(u8::is_ascii_digit) {
        return false;
    }
    let month = i32::from(bytes[5] - b'0') * 10 + i32::from(bytes[6] - b'0');
    (1..=12).contains(&month)
}

#[cfg(test)]
mod tests {
    use super::super::payroll_months_of;
    use super::*;

    #[test]
    fn payroll_month_validation_and_parsing() {
        assert!(payroll_month_ok("2026-01"));
        assert!(payroll_month_ok("2026-12"));
        assert!(!payroll_month_ok("2026-00"));
        assert!(!payroll_month_ok("2026-13"));
        assert!(!payroll_month_ok("2026-1"));
        assert!(!payroll_month_ok("26-01"));
        let data = serde_json::json!([{
            "pay_month": "2026-10", "currency": "THB", "run_count": 2, "headcount": 40,
            "gross_minor": 100000, "deductions_minor": 10000, "employer_cost_minor": 5000, "net_minor": 90000
        }]);
        let rows = payroll_months_of(&data).expect("month rows");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].net_minor, 90000);
        let wrapped = serde_json::json!({"rows": [{
            "pay_month": "2026-10", "currency": "USD", "run_count": 1, "headcount": 3,
            "gross_minor": 1, "deductions_minor": 0, "employer_cost_minor": 0, "net_minor": 1
        }]});
        assert_eq!(payroll_months_of(&wrapped).expect("wrapped").len(), 1);
        let mismatched = serde_json::json!([{
            "pay_month": "2026-13", "currency": "THB", "run_count": 1, "headcount": 1,
            "gross_minor": 1, "deductions_minor": 0, "employer_cost_minor": 0, "net_minor": 1
        }]);
        assert!(payroll_months_of(&mismatched).is_none());
    }
}
