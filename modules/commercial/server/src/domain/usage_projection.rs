use erpx_platform_shared_server::public::BusinessError;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsageBinding {
    pub id: String,
    pub slug: String,
    pub display_name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Coverage {
    pub ai: String,
    pub storage: String,
    pub seat: String,
    pub unreconciled_originals: i64,
}

impl Coverage {
    pub fn partial_default() -> Self {
        Self {
            ai: "partial".to_owned(),
            storage: "partial".to_owned(),
            seat: "unavailable".to_owned(),
            unreconciled_originals: 0,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveSeat {
    pub count: i64,
    pub as_of: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectionItem {
    pub id: String,
    pub holding_id: String,
    pub company_id: String,
    pub company_name: String,
    pub branch_id: Option<String>,
    pub branch_name: Option<String>,
    pub meter_kind: String,
    pub period: String,
    pub funding_source: Option<String>,
    pub pricing_status: String,
    pub quantity: Option<i64>,
    pub input_tokens: Option<i64>,
    pub output_tokens: Option<i64>,
    pub average_daily_bytes: Option<i64>,
    pub active_at_period_end: Option<bool>,
    pub request_status: Option<String>,
    pub gateway_status: Option<String>,
    pub provider: Option<String>,
    pub units_json: Option<String>,
    pub cost_status: Option<String>,
    pub verified_cost_satang: Option<i64>,
    pub cost_evidence_key: Option<String>,
    pub cost_reconciled_at: Option<i64>,
    pub active_from: Option<i64>,
    pub active_until: Option<i64>,
    pub byte_milliseconds: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MeterRow {
    pub holding_id: String,
    pub month: String,
    pub source_key: String,
    pub company_id: String,
    pub company_name: String,
    pub branch_id: Option<String>,
    pub branch_name: Option<String>,
    pub meter_kind: String,
    pub funding_source: String,
    pub pricing_status: String,
    pub quantity: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub average_daily_bytes: i64,
    pub active_at_period_end: bool,
    pub request_status: Option<String>,
    pub gateway_status: Option<String>,
    pub provider: Option<String>,
    pub model: Option<String>,
    pub units_json: Option<String>,
    pub cost_status: String,
    pub verified_cost_satang: Option<i64>,
    pub cost_evidence_key: Option<String>,
    pub cost_reconciled_at: Option<i64>,
    pub active_from: Option<i64>,
    pub active_until: Option<i64>,
    pub byte_milliseconds: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PrincipalAccount {
    pub user_id: String,
    pub status: Option<String>,
    pub platform_identity: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PrincipalEvent {
    pub id: i64,
    pub user_id: String,
    pub status: String,
    pub effective_at: i64,
}

pub type SeatInterval = [i64; 2];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectedSeat {
    pub user_key: String,
    pub intervals: Vec<SeatInterval>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectedSeats {
    pub measured: bool,
    pub rows: Vec<ProjectedSeat>,
}

impl ProjectedSeats {
    pub fn unavailable() -> Self {
        Self {
            measured: false,
            rows: Vec::new(),
        }
    }

    pub fn measured(rows: Vec<ProjectedSeat>) -> Self {
        Self {
            measured: true,
            rows,
        }
    }

    pub fn coverage(&self) -> &'static str {
        if self.measured {
            "measured"
        } else {
            "unavailable"
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectionPlan {
    pub binding: UsageBinding,
    pub month: String,
    pub snapshot_id: String,
    pub observed_at: i64,
    pub coverage: Coverage,
    pub active_seat: Option<ActiveSeat>,
}

pub fn valid_month(month: &str) -> bool {
    let bytes = month.as_bytes();
    bytes.len() == 7
        && bytes[4] == b'-'
        && bytes[..4].iter().all(|byte| byte.is_ascii_digit())
        && bytes[5].is_ascii_digit()
        && bytes[6].is_ascii_digit()
        && (bytes[5] == b'0' && (b'1'..=b'9').contains(&bytes[6])
            || bytes[5] == b'1' && (b'0'..=b'2').contains(&bytes[6]))
}

fn invalid_month() -> BusinessError {
    BusinessError::invalid(
        "INVALID_MONTH",
        "Choose this month or an earlier month in YYYY-MM format.",
    )
}

const DAY_MS: i64 = 86_400_000;
const ZONE_MS: i64 = 7 * 3_600_000;

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let yoe = year - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, i64) {
    let days = days + 719_468;
    let era = if days >= 0 { days } else { days - 146_096 } / 146_097;
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (if month <= 2 { year + 1 } else { year }, month)
}

pub fn billing_month(now_ms: i64) -> String {
    let (year, month) = civil_from_days((now_ms + ZONE_MS).div_euclid(DAY_MS));
    format!("{year:04}-{month:02}")
}

pub fn month_bounds(month: &str) -> Result<(i64, i64), BusinessError> {
    if !valid_month(month) {
        return Err(invalid_month());
    }
    let year: i64 = month[..4].parse().map_err(|_| invalid_month())?;
    let mon: i64 = month[5..7].parse().map_err(|_| invalid_month())?;
    let (next_year, next_mon) = if mon == 12 {
        (year + 1, 1)
    } else {
        (year, mon + 1)
    };
    Ok((
        days_from_civil(year, mon, 1) * DAY_MS - ZONE_MS,
        days_from_civil(next_year, next_mon, 1) * DAY_MS - ZONE_MS,
    ))
}

pub fn shift_month(month: &str, delta: i64) -> Result<String, BusinessError> {
    if !valid_month(month) {
        return Err(invalid_month());
    }
    let year: i64 = month[..4].parse().map_err(|_| invalid_month())?;
    let mon: i64 = month[5..7].parse().map_err(|_| invalid_month())?;
    let total = year * 12 + (mon - 1) + delta;
    Ok(format!(
        "{:04}-{:02}",
        total.div_euclid(12),
        total.rem_euclid(12) + 1
    ))
}

pub fn meter_number(value: Option<i64>, field: &str) -> Result<i64, BusinessError> {
    let Some(value) = value else {
        return Ok(0);
    };
    if value < 0 {
        let (code, message) = match field {
            "quantity" => (
                "INVALID_USAGE_METER:quantity",
                "Review the Commercial usage quantity value.",
            ),
            "input_tokens" => (
                "INVALID_USAGE_METER:input_tokens",
                "Review the Commercial usage input token value.",
            ),
            "output_tokens" => (
                "INVALID_USAGE_METER:output_tokens",
                "Review the Commercial usage output token value.",
            ),
            "average_daily_bytes" => (
                "INVALID_USAGE_METER:average_daily_bytes",
                "Review the Commercial usage average daily bytes value.",
            ),
            "unreconciled_originals" => (
                "INVALID_USAGE_METER:unreconciled_originals",
                "Review the Commercial usage unreconciled originals value.",
            ),
            _ => (
                "INVALID_USAGE_METER",
                "Review the Commercial usage meter values.",
            ),
        };
        return Err(BusinessError::invalid(code, message));
    }
    Ok(value)
}

pub fn canonical_seat_intervals(intervals: &[SeatInterval]) -> Vec<SeatInterval> {
    let mut sorted: Vec<SeatInterval> = intervals
        .iter()
        .copied()
        .filter(|interval| interval[0] < interval[1])
        .collect();
    sorted.sort();
    let mut result: Vec<SeatInterval> = Vec::new();
    for interval in sorted {
        match result.last_mut() {
            Some(prior) if interval[0] <= prior[1] => {
                prior[1] = prior[1].max(interval[1]);
            }
            _ => result.push(interval),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn month_validation_matches_the_yyyy_mm_grammar() {
        for month in ["2026-01", "2026-09", "2026-12", "1999-10"] {
            assert!(valid_month(month), "{month}");
        }
        for month in ["", "2026-00", "2026-13", "2026-1", "26-01", "2026/01", "abcd-ef"] {
            assert!(!valid_month(month), "{month}");
        }
    }

    #[test]
    fn bangkok_bounds_agree_with_billing_month() {
        let (start, end) = month_bounds("2026-09").expect("bounds");
        assert_eq!(billing_month(start), "2026-09");
        assert_eq!(billing_month(start - 1), "2026-08");
        assert_eq!(billing_month(end - 1), "2026-09");
        assert_eq!(billing_month(end), "2026-10");
        assert_eq!(end - start, 30 * DAY_MS);
        let (feb_start, feb_end) = month_bounds("2024-02").expect("feb");
        assert_eq!(feb_end - feb_start, 29 * DAY_MS);
        let (_, dec_end) = month_bounds("2026-12").expect("dec");
        let (jan_start, _) = month_bounds("2027-01").expect("jan");
        assert_eq!(dec_end, jan_start);
        assert!(month_bounds("2026-13").is_err());
    }

    #[test]
    fn shift_month_crosses_year_boundaries() {
        assert_eq!(shift_month("2026-01", -1).expect("jan"), "2025-12");
        assert_eq!(shift_month("2026-12", 1).expect("dec"), "2027-01");
        assert_eq!(shift_month("2026-09", 0).expect("same"), "2026-09");
        assert_eq!(shift_month("2026-09", -23).expect("back"), "2024-10");
        assert_eq!(shift_month("2024-10", 23).expect("fwd"), "2026-09");
        assert!(shift_month("2026-13", 1).is_err());
    }

    #[test]
    fn meter_number_defaults_undefined_and_rejects_negative() {
        assert_eq!(meter_number(None, "quantity").expect("none"), 0);
        assert_eq!(meter_number(Some(0), "quantity").expect("zero"), 0);
        assert_eq!(meter_number(Some(42), "quantity").expect("pos"), 42);
        let error = meter_number(Some(-1), "input_tokens").expect_err("neg");
        assert_eq!(error.code, "INVALID_USAGE_METER:input_tokens");
    }

    #[test]
    fn canonical_intervals_filter_sort_and_merge_touching() {
        assert_eq!(
            canonical_seat_intervals(&[[10, 20], [0, 5], [5, 10], [30, 25], [18, 30]]),
            vec![[0, 30]]
        );
        assert_eq!(canonical_seat_intervals(&[]), Vec::<SeatInterval>::new());
        assert_eq!(canonical_seat_intervals(&[[7, 7]]), Vec::<SeatInterval>::new());
    }
}
