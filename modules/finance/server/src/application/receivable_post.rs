use erpx_platform_shared_server::public::{BusinessError, FailureKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceivablePostAmounts {
    pub subtotal_minor: i64,
    pub tax_minor: i64,
    pub total_minor: i64,
    pub outstanding_minor: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReceivableAccountFacts<'a> {
    pub status: &'a str,
    pub category: &'a str,
    pub control_kind: &'a str,
}

pub fn valid_post_date(value: &str) -> bool {
    if value.chars().count() != 10
        || value.as_bytes()[4] != b'-'
        || value.as_bytes()[7] != b'-'
        || !value
            .bytes()
            .enumerate()
            .all(|(index, byte)| index == 4 || index == 7 || byte.is_ascii_digit())
    {
        return false;
    }
    let year = value[0..4].parse::<i32>().ok();
    let month = value[5..7].parse::<u32>().ok();
    let day = value[8..10].parse::<u32>().ok();
    let (Some(year), Some(month), Some(day)) = (year, month, day) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days_in_month = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    (1..=12).contains(&month) && day >= 1 && day <= days_in_month[(month - 1) as usize]
}

fn decimal(value: &str) -> bool {
    if value.is_empty() || value.chars().count() > 80 {
        return false;
    }
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    !whole.is_empty()
        && whole.bytes().all(|byte| byte.is_ascii_digit())
        && fraction.bytes().all(|byte| byte.is_ascii_digit())
        && fraction.chars().count() <= 18
}

pub fn validate_receivable_post_request(
    period_id: &str,
    entry_date: &str,
    expected_version: Option<i64>,
    fx_rate: Option<&str>,
) -> Result<(), BusinessError> {
    if period_id.trim().is_empty()
        || period_id.chars().count() > 128
        || !valid_post_date(entry_date)
        || expected_version.is_some_and(|value| value < 1)
        || fx_rate.is_some_and(|value| !decimal(value))
    {
        return Err(BusinessError::invalid(
            "INVALID_RECEIVABLE_POST",
            "Use an open period, an entry date and a receivable draft.",
        ));
    }
    Ok(())
}

pub fn require_receivable_poster(
    same_person_as_creator: bool,
    expected_version: Option<i64>,
    actual_version: i64,
) -> Result<(), BusinessError> {
    if same_person_as_creator {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "INDEPENDENT_APPROVER_REQUIRED",
            "A different finance approver must post a receivable invoice.",
        ));
    }
    if expected_version.is_some_and(|value| value != actual_version) {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "VERSION_CONFLICT",
            "The receivable invoice changed. Refresh it before posting.",
        ));
    }
    Ok(())
}

pub fn validate_receivable_post_amounts(
    amounts: &ReceivablePostAmounts,
) -> Result<(), BusinessError> {
    if amounts.subtotal_minor <= 0
        || amounts.tax_minor < 0
        || amounts.total_minor != amounts.subtotal_minor + amounts.tax_minor
        || amounts.outstanding_minor != amounts.total_minor
    {
        return Err(BusinessError::invalid(
            "INVALID_INVOICE_AMOUNT",
            "Use balanced positive invoice amounts.",
        ));
    }
    Ok(())
}

pub fn receivable_debit_allowed(facts: &ReceivableAccountFacts<'_>) -> bool {
    facts.status == "active" && facts.category == "asset" && facts.control_kind == "receivable"
}

pub fn receivable_credit_allowed(facts: &ReceivableAccountFacts<'_>) -> bool {
    facts.status == "active" && facts.category == "revenue" && facts.control_kind == "none"
}

pub fn receivable_tax_allowed(facts: &ReceivableAccountFacts<'_>) -> bool {
    facts.status == "active" && facts.category == "liability" && facts.control_kind == "none"
}

pub fn receivable_post_lines(
    debit_account_id: &str,
    credit_account_id: &str,
    tax_account_id: Option<&str>,
    amounts: &ReceivablePostAmounts,
) -> Result<Vec<(String, i64, i64)>, BusinessError> {
    validate_receivable_post_amounts(amounts)?;
    if amounts.tax_minor > 0 && tax_account_id.is_none() {
        return Err(BusinessError::invalid(
            "TAX_ACCOUNT_REQUIRED",
            "This invoice needs a separate output tax posting account.",
        ));
    }
    let mut lines = vec![
        (debit_account_id.to_owned(), amounts.total_minor, 0),
        (credit_account_id.to_owned(), 0, amounts.subtotal_minor),
    ];
    if amounts.tax_minor > 0 {
        lines.push((tax_account_id.unwrap().to_owned(), 0, amounts.tax_minor));
    }
    Ok(lines)
}

pub fn receivable_settle_ready(status: &str) -> bool {
    matches!(status, "posted" | "partially_paid")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn amounts(subtotal_minor: i64, tax_minor: i64) -> ReceivablePostAmounts {
        ReceivablePostAmounts {
            subtotal_minor,
            tax_minor,
            total_minor: subtotal_minor + tax_minor,
            outstanding_minor: subtotal_minor + tax_minor,
        }
    }

    #[test]
    fn post_date_requires_real_calendar_day() {
        for accepted in ["2024-02-29", "2000-02-29", "2026-01-31", "2026-12-31"] {
            assert!(valid_post_date(accepted), "should accept {accepted:?}");
        }
        for rejected in [
            "2023-02-29",
            "1900-02-29",
            "2026-02-30",
            "2026-04-31",
            "2026-13-01",
            "2026-00-10",
            "2026-01-00",
            "2026-1-01",
            "2026/01/01",
            "",
            "20260101",
            " 2026-01-01",
            "2026-01-01 ",
        ] {
            assert!(!valid_post_date(rejected), "should reject {rejected:?}");
        }
    }

    #[test]
    fn request_validation_rejects_bad_period_date_version_and_fx() {
        assert!(validate_receivable_post_request("period-1", "2026-01-10", Some(1), None).is_ok());
        assert!(
            validate_receivable_post_request("period-1", "2026-01-10", None, Some("35.25")).is_ok()
        );
        for result in [
            validate_receivable_post_request("", "2026-01-10", Some(1), None),
            validate_receivable_post_request("  ", "2026-01-10", Some(1), None),
            validate_receivable_post_request("period-1", "2026-02-30", Some(1), None),
            validate_receivable_post_request("period-1", "2026-01-10", Some(0), None),
            validate_receivable_post_request("period-1", "2026-01-10", Some(-1), None),
            validate_receivable_post_request("period-1", "2026-01-10", Some(1), Some("")),
            validate_receivable_post_request("period-1", "2026-01-10", Some(1), Some("-1.5")),
            validate_receivable_post_request("period-1", "2026-01-10", Some(1), Some("abc")),
        ] {
            let error = result.unwrap_err();
            assert_eq!(error.kind, FailureKind::InvalidInput);
            assert_eq!(error.code, "INVALID_RECEIVABLE_POST");
        }
    }

    #[test]
    fn poster_guard_requires_independent_approver_and_current_version() {
        assert!(require_receivable_poster(false, Some(2), 2).is_ok());
        assert!(require_receivable_poster(false, None, 2).is_ok());
        let error = require_receivable_poster(true, Some(2), 2).unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "INDEPENDENT_APPROVER_REQUIRED");
        let error = require_receivable_poster(false, Some(1), 2).unwrap_err();
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "VERSION_CONFLICT");
        let error = require_receivable_poster(false, Some(3), 2).unwrap_err();
        assert_eq!(error.code, "VERSION_CONFLICT");
    }

    #[test]
    fn amounts_require_positive_balanced_outstanding_total() {
        assert!(validate_receivable_post_amounts(&amounts(25_000, 1_750)).is_ok());
        assert!(validate_receivable_post_amounts(&amounts(25_000, 0)).is_ok());
        let mut unbalanced = amounts(25_000, 1_750);
        unbalanced.total_minor += 1;
        unbalanced.outstanding_minor = unbalanced.total_minor;
        assert_eq!(
            validate_receivable_post_amounts(&unbalanced).unwrap_err().code,
            "INVALID_INVOICE_AMOUNT"
        );
        let mut outstanding = amounts(25_000, 1_750);
        outstanding.outstanding_minor -= 1;
        assert_eq!(
            validate_receivable_post_amounts(&outstanding).unwrap_err().code,
            "INVALID_INVOICE_AMOUNT"
        );
        assert_eq!(
            validate_receivable_post_amounts(&amounts(0, 0)).unwrap_err().code,
            "INVALID_INVOICE_AMOUNT"
        );
        let mut negative_tax = amounts(25_000, 0);
        negative_tax.tax_minor = -1;
        negative_tax.total_minor = 24_999;
        negative_tax.outstanding_minor = 24_999;
        assert_eq!(
            validate_receivable_post_amounts(&negative_tax).unwrap_err().code,
            "INVALID_INVOICE_AMOUNT"
        );
    }

    #[test]
    fn account_predicates_match_sales_defaults_shape() {
        let debit = ReceivableAccountFacts {
            status: "active",
            category: "asset",
            control_kind: "receivable",
        };
        assert!(receivable_debit_allowed(&debit));
        assert!(!receivable_debit_allowed(&ReceivableAccountFacts {
            control_kind: "none",
            ..debit
        }));
        assert!(!receivable_debit_allowed(&ReceivableAccountFacts {
            category: "revenue",
            ..debit
        }));
        let credit = ReceivableAccountFacts {
            status: "active",
            category: "revenue",
            control_kind: "none",
        };
        assert!(receivable_credit_allowed(&credit));
        assert!(!receivable_credit_allowed(&ReceivableAccountFacts {
            control_kind: "receivable",
            ..credit
        }));
        let tax = ReceivableAccountFacts {
            status: "active",
            category: "liability",
            control_kind: "none",
        };
        assert!(receivable_tax_allowed(&tax));
        assert!(!receivable_tax_allowed(&ReceivableAccountFacts {
            category: "asset",
            ..tax
        }));
        assert!(!receivable_tax_allowed(&ReceivableAccountFacts {
            status: "inactive",
            ..tax
        }));
    }

    #[test]
    fn post_lines_debit_receivable_credit_revenue_and_output_tax() {
        let with_tax = receivable_post_lines("acct-ar", "acct-rev", Some("acct-vat"), &amounts(25_000, 1_750))
            .unwrap();
        assert_eq!(
            with_tax,
            vec![
                ("acct-ar".to_owned(), 26_750, 0),
                ("acct-rev".to_owned(), 0, 25_000),
                ("acct-vat".to_owned(), 0, 1_750),
            ]
        );
        let debits: i64 = with_tax.iter().map(|line| line.1).sum();
        let credits: i64 = with_tax.iter().map(|line| line.2).sum();
        assert_eq!(debits, credits);
        let without_tax = receivable_post_lines("acct-ar", "acct-rev", None, &amounts(25_000, 0)).unwrap();
        assert_eq!(without_tax.len(), 2);
        let error = receivable_post_lines("acct-ar", "acct-rev", None, &amounts(25_000, 1_750))
            .unwrap_err();
        assert_eq!(error.code, "TAX_ACCOUNT_REQUIRED");
    }

    #[test]
    fn settle_ready_only_for_posted_or_partially_paid() {
        assert!(!receivable_settle_ready("draft"));
        assert!(receivable_settle_ready("posted"));
        assert!(receivable_settle_ready("partially_paid"));
        assert!(!receivable_settle_ready("paid"));
        assert!(!receivable_settle_ready("void"));
        assert!(!receivable_settle_ready(""));
    }
}
