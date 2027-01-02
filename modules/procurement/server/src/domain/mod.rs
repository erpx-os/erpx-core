pub(crate) mod supplier_promise_history;
pub(crate) mod supplier_bill_detail;
pub(crate) mod native_command;

pub(crate) mod supplier_promise_command;
pub(crate) mod supplier_bill_command;
pub(crate) mod supplier_bill_policy_read;
pub(crate) mod rfq_award;
pub(crate) mod rfq_transition;
pub(crate) mod rfq_request_status;
pub(crate) mod rfq_transition_normalization;
pub(crate) mod procurement_work;
pub(crate) mod supplier_payment_read;
pub(crate) mod purchase_request_progress;
pub(crate) mod supplier_bill_handoff;

fn valid_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if value.chars().count() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit())
    {
        return false;
    }
    let year = u32::from(bytes[0] - b'0') * 1000
        + u32::from(bytes[1] - b'0') * 100
        + u32::from(bytes[2] - b'0') * 10
        + u32::from(bytes[3] - b'0');
    let month = (bytes[5] - b'0') * 10 + (bytes[6] - b'0');
    let day = (bytes[8] - b'0') * 10 + (bytes[9] - b'0');
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}
pub(crate) mod native_r3_supplier_bill_workspace;
pub(crate) mod native_r3_rfq;

#[cfg(test)]
mod tests {
    use super::valid_date;

    #[test]
    fn date_bound_counts_unicode_scalars() {
        assert!(valid_date("2026-01-01"));
        assert!(valid_date("2024-02-29"));
        assert!(!valid_date(&"é".repeat(10)));
        assert!(!valid_date("2026-01-011"));
        assert!(!valid_date("2026/01/01"));
    }
}
