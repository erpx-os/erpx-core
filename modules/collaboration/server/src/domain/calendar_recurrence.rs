//! Pure recurrence membership for Slice 2 occurrence assertions.
//!
//! Ports the `matches` predicate and the ordinal/`until`/`count`
//! bounds of `expandCalendarSeries` (`calendar-recurrence.ts`) for the
//! single candidate key `appointment.respond` with `scope:"single"`
//! needs: TS expands the window `[instant(key), instant(key)+60s)`
//! with `limit` 1 and compares `occurrences[0].key`, which for a
//! candidate equal to `key` reduces to `matches && ordinal-in-range
//! && duration-in-range`. DST-gap validity of the key itself is not
//! decided here (the caller validates it against PostgreSQL
//! `AT TIME ZONE`); the Slice 3 future-split ordinal below counts
//! matching dates with the same pure predicates (DST-gap occurrence
//! skipping under Intl is the accepted Slice 2 conversion deviation).
use serde_json::Value;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecurrenceFrequency {
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RecurrenceEndKind {
    Never,
    Count,
    Until,
}

impl RecurrenceFrequency {
    pub fn as_str(&self) -> &'static str {
        match self {
            RecurrenceFrequency::Daily => "daily",
            RecurrenceFrequency::Weekly => "weekly",
            RecurrenceFrequency::Monthly => "monthly",
            RecurrenceFrequency::Yearly => "yearly",
        }
    }
}

impl RecurrenceEndKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            RecurrenceEndKind::Never => "never",
            RecurrenceEndKind::Count => "count",
            RecurrenceEndKind::Until => "until",
        }
    }
}

/// The `ruleFrom(row)` shape of `calendar/commands.ts`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RecurrenceRule {
    pub frequency: RecurrenceFrequency,
    pub interval_count: i64,
    pub weekdays: Vec<i64>,
    pub end_kind: RecurrenceEndKind,
    pub occurrence_count: Option<i64>,
    pub until_date: Option<String>,
}

impl RecurrenceRule {
    /// Build the rule from the `wp_cal_read_03` series row, or `None`
    /// when the row cannot be a stored series rule.
    pub fn from_series_row(row: &Value) -> Option<Self> {
        let frequency = match row.get("frequency").and_then(Value::as_str) {
            Some("daily") => RecurrenceFrequency::Daily,
            Some("weekly") => RecurrenceFrequency::Weekly,
            Some("monthly") => RecurrenceFrequency::Monthly,
            Some("yearly") => RecurrenceFrequency::Yearly,
            _ => return None,
        };
        let end_kind = match row.get("end_kind").and_then(Value::as_str) {
            Some("never") => RecurrenceEndKind::Never,
            Some("count") => RecurrenceEndKind::Count,
            Some("until") => RecurrenceEndKind::Until,
            _ => return None,
        };
        let weekdays = match row.get("weekdays") {
            Some(Value::String(text)) if !text.is_empty() => text
                .split(',')
                .filter_map(|part| part.trim().parse::<i64>().ok())
                .collect(),
            _ => Vec::new(),
        };
        Some(Self {
            frequency,
            interval_count: row.get("interval_count").and_then(Value::as_i64)?,
            weekdays,
            end_kind,
            occurrence_count: row.get("occurrence_count").and_then(Value::as_i64),
            until_date: row
                .get("until_date")
                .and_then(Value::as_str)
                .map(str::to_owned),
        })
    }
}

/// Days since 1970-01-01 (Hinnant `days_from_civil`, the inverse of
/// the `civil_from_days` the application already uses).
pub(crate) fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let yoe = year.rem_euclid(400);
    let mp = ((month + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days.saturating_add(719_468);
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    if month <= 2 {
        year += 1;
    }
    (year, month, day)
}

fn is_leap(year: i64) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

struct LocalParts {
    days: i64,
    minutes: i64,
}

/// Parse `YYYY-MM-DDTHH:MM` with a real calendar date, else `None`.
fn parse_local(value: &str) -> Option<LocalParts> {
    let bytes = value.as_bytes();
    if bytes.len() != 16
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
        || !bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7 | 10 | 13) || byte.is_ascii_digit())
    {
        return None;
    }
    let year: i64 = value[0..4].parse().ok()?;
    let month: u32 = value[5..7].parse().ok()?;
    let day: u32 = value[8..10].parse().ok()?;
    let hour: i64 = value[11..13].parse().ok()?;
    let minute: i64 = value[14..16].parse().ok()?;
    if !(1..=12).contains(&month) || hour > 23 || minute > 59 {
        return None;
    }
    let max_day = match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    if day < 1 || day > max_day {
        return None;
    }
    Some(LocalParts {
        days: days_from_civil(year, month, day),
        minutes: hour * 60 + minute,
    })
}

fn parse_date(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    parse_local(&format!("{value}T00:00")).map(|parts| parts.days)
}

/// Monday=1 … Sunday=7 for a day number (TS `weekday`).
fn weekday(days: i64) -> i64 {
    let utc_day = (days + 4).rem_euclid(7);
    ((utc_day + 6) % 7) + 1
}

fn date_matches_days(
    days: i64,
    start_days: i64,
    start_year: i64,
    start_month: u32,
    start_day: u32,
    rule: &RecurrenceRule,
) -> bool {
    let delta = days - start_days;
    if delta < 0 || rule.interval_count <= 0 {
        return false;
    }
    let interval = rule.interval_count;
    match rule.frequency {
        RecurrenceFrequency::Daily => delta.rem_euclid(interval) == 0,
        RecurrenceFrequency::Weekly => {
            (delta / 7).rem_euclid(interval) == 0
                && if rule.weekdays.is_empty() {
                    weekday(days) == weekday(start_days)
                } else {
                    rule.weekdays.contains(&weekday(days))
                }
        }
        RecurrenceFrequency::Monthly => {
            let (year, month, day) = civil_from_days(days);
            ((year - start_year) * 12 + month as i64 - start_month as i64)
                .rem_euclid(interval)
                == 0
                && day == start_day
        }
        RecurrenceFrequency::Yearly => {
            let (year, month, day) = civil_from_days(days);
            (year - start_year).rem_euclid(interval) == 0
                && month == start_month
                && day == start_day
        }
    }
}

/// The TS `matches(date, start, rule)` predicate on ISO dates.
pub fn date_matches(date: &str, start: &str, rule: &RecurrenceRule) -> bool {
    let (Some(days), Some(start_days)) = (parse_date(date), parse_date(start)) else {
        return false;
    };
    let (start_year, start_month, start_day) = civil_from_days(start_days);
    date_matches_days(days, start_days, start_year, start_month, start_day, rule)
}

/// The examined-days cap of `expandCalendarSeries`: its day loop runs
/// at most 400000 iterations from the series start date.
const MAX_EXAMINED_DAYS: i64 = 400_000;

/// Whether `key` is the occurrence `expandCalendarSeries(start_local,
/// end_local, rule, window=[instant(key), instant(key)+60s), limit=1)`
/// would return first. The key's time-of-day must equal the series
/// start time-of-day, its date must match the rule within the
/// `until`/`count` bounds and the examined-days cap, and the naive
/// duration must be in `(0, 31 days]`.
pub fn occurrence_key_matches(
    start_local: &str,
    end_local: &str,
    rule: &RecurrenceRule,
    key: &str,
) -> bool {
    let (Some(start), Some(end), Some(candidate)) = (
        parse_local(start_local),
        parse_local(end_local),
        parse_local(key),
    ) else {
        return false;
    };
    let duration = (end.days - start.days) * 1440 + (end.minutes - start.minutes);
    if duration <= 0 || duration > 31 * 1440 {
        return false;
    }
    if candidate.minutes != start.minutes {
        return false;
    }
    let delta = candidate.days - start.days;
    if !(0..MAX_EXAMINED_DAYS).contains(&delta) {
        return false;
    }
    if rule.end_kind == RecurrenceEndKind::Until
        && let Some(until) = rule.until_date.as_deref()
        && &key[0..10] > until
    {
        return false;
    }
    let (start_year, start_month, start_day) = civil_from_days(start.days);
    if !date_matches(&key[0..10], &start_local[0..10], rule) {
        return false;
    }
    // Ordinal of the candidate among matching dates from the series
    // start, with the retained `count` break: a count-exceeding match
    // ends the expansion before the candidate can be returned.
    let mut ordinal = 0i64;
    let mut day = start.days;
    while day <= candidate.days {
        if date_matches_days(day, start.days, start_year, start_month, start_day, rule) {
            ordinal += 1;
            if rule.end_kind == RecurrenceEndKind::Count
                && let Some(count) = rule.occurrence_count
                && count != 0
                && ordinal > count
            {
                return false;
            }
        }
        day += 1;
    }
    true
}

/// The Slice 3 `appointment.reschedule` future-split ordinal: how
/// many occurrences `expandCalendarSeries(start, end, rule,
/// window=[series_start, instant(key)+1ms), limit=1000)` returns,
/// for a candidate at the series start time-of-day. Returns `None`
/// when `key` is not an in-range occurrence (the caller then mirrors
/// TS expanding an empty window), and caps the count at the TS
/// limit of 1000.
pub fn occurrence_ordinal(
    start_local: &str,
    end_local: &str,
    rule: &RecurrenceRule,
    key: &str,
) -> Option<i64> {
    let (Some(start), Some(end), Some(candidate)) = (
        parse_local(start_local),
        parse_local(end_local),
        parse_local(key),
    ) else {
        return None;
    };
    let duration = (end.days - start.days) * 1440 + (end.minutes - start.minutes);
    if duration <= 0 || duration > 31 * 1440 || candidate.minutes != start.minutes {
        return None;
    }
    let delta = candidate.days - start.days;
    if !(0..MAX_EXAMINED_DAYS).contains(&delta) {
        return None;
    }
    if rule.end_kind == RecurrenceEndKind::Until
        && let Some(until) = rule.until_date.as_deref()
        && &key[0..10] > until
    {
        return None;
    }
    let (start_year, start_month, start_day) = civil_from_days(start.days);
    let mut ordinal = 0i64;
    let mut day = start.days;
    while day <= candidate.days {
        if date_matches_days(day, start.days, start_year, start_month, start_day, rule) {
            ordinal += 1;
            if ordinal >= 1000 {
                return Some(1000);
            }
            if rule.end_kind == RecurrenceEndKind::Count
                && let Some(count) = rule.occurrence_count
                && count != 0
                && ordinal > count
            {
                return None;
            }
        }
        day += 1;
    }
    let is_candidate = date_matches_days(
        candidate.days,
        start.days,
        start_year,
        start_month,
        start_day,
        rule,
    );
    is_candidate.then_some(ordinal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rule(
        frequency: RecurrenceFrequency,
        interval_count: i64,
        weekdays: Vec<i64>,
        end_kind: RecurrenceEndKind,
        occurrence_count: Option<i64>,
        until_date: Option<&str>,
    ) -> RecurrenceRule {
        RecurrenceRule {
            frequency,
            interval_count,
            weekdays,
            end_kind,
            occurrence_count,
            until_date: until_date.map(str::to_owned),
        }
    }

    fn daily(interval: i64) -> RecurrenceRule {
        rule(
            RecurrenceFrequency::Daily,
            interval,
            Vec::new(),
            RecurrenceEndKind::Never,
            None,
            None,
        )
    }

    #[test]
    fn daily_matches_on_interval_from_the_start_date() {
        let rule = daily(2);
        assert!(occurrence_key_matches(
            "2026-01-01T09:00",
            "2026-01-01T10:00",
            &rule,
            "2026-01-01T09:00"
        ));
        assert!(occurrence_key_matches(
            "2026-01-01T09:00",
            "2026-01-01T10:00",
            &rule,
            "2026-01-03T09:00"
        ));
        assert!(!occurrence_key_matches(
            "2026-01-01T09:00",
            "2026-01-01T10:00",
            &rule,
            "2026-01-04T09:00"
        ));
        // The candidate time-of-day must equal the series start time.
        assert!(!occurrence_key_matches(
            "2026-01-01T09:00",
            "2026-01-01T10:00",
            &rule,
            "2026-01-03T10:00"
        ));
        // Before the series start never matches.
        assert!(!occurrence_key_matches(
            "2026-01-03T09:00",
            "2026-01-03T10:00",
            &rule,
            "2026-01-01T09:00"
        ));
        assert!(date_matches("2026-01-05", "2026-01-01", &rule));
        assert!(!date_matches("2026-01-06", "2026-01-01", &rule));
    }

    #[test]
    fn weekly_matches_weekday_list_or_start_weekday_fallback() {
        // 2026-01-05 is a Monday.
        let listed = rule(
            RecurrenceFrequency::Weekly,
            1,
            vec![1, 3],
            RecurrenceEndKind::Never,
            None,
            None,
        );
        assert!(occurrence_key_matches(
            "2026-01-05T09:00",
            "2026-01-05T10:00",
            &listed,
            "2026-01-07T09:00"
        ));
        assert!(!occurrence_key_matches(
            "2026-01-05T09:00",
            "2026-01-05T10:00",
            &listed,
            "2026-01-06T09:00"
        ));
        let fallback = rule(
            RecurrenceFrequency::Weekly,
            1,
            Vec::new(),
            RecurrenceEndKind::Never,
            None,
            None,
        );
        assert!(occurrence_key_matches(
            "2026-01-05T09:00",
            "2026-01-05T10:00",
            &fallback,
            "2026-01-12T09:00"
        ));
        assert!(!occurrence_key_matches(
            "2026-01-05T09:00",
            "2026-01-05T10:00",
            &fallback,
            "2026-01-07T09:00"
        ));
        // Biweekly list weeks only.
        let biweekly = rule(
            RecurrenceFrequency::Weekly,
            2,
            vec![1],
            RecurrenceEndKind::Never,
            None,
            None,
        );
        assert!(occurrence_key_matches(
            "2026-01-05T09:00",
            "2026-01-05T10:00",
            &biweekly,
            "2026-01-19T09:00"
        ));
        assert!(!occurrence_key_matches(
            "2026-01-05T09:00",
            "2026-01-05T10:00",
            &biweekly,
            "2026-01-12T09:00"
        ));
    }

    #[test]
    fn monthly_and_yearly_match_the_start_day() {
        let monthly = rule(
            RecurrenceFrequency::Monthly,
            1,
            Vec::new(),
            RecurrenceEndKind::Never,
            None,
            None,
        );
        assert!(occurrence_key_matches(
            "2026-01-15T09:00",
            "2026-01-15T10:00",
            &monthly,
            "2026-02-15T09:00"
        ));
        assert!(!occurrence_key_matches(
            "2026-01-15T09:00",
            "2026-01-15T10:00",
            &monthly,
            "2026-02-16T09:00"
        ));
        let bimonthly = rule(
            RecurrenceFrequency::Monthly,
            2,
            Vec::new(),
            RecurrenceEndKind::Never,
            None,
            None,
        );
        assert!(occurrence_key_matches(
            "2026-01-15T09:00",
            "2026-01-15T10:00",
            &bimonthly,
            "2026-03-15T09:00"
        ));
        assert!(!occurrence_key_matches(
            "2026-01-15T09:00",
            "2026-01-15T10:00",
            &bimonthly,
            "2026-02-15T09:00"
        ));
        let yearly = rule(
            RecurrenceFrequency::Yearly,
            1,
            Vec::new(),
            RecurrenceEndKind::Never,
            None,
            None,
        );
        assert!(occurrence_key_matches(
            "2026-01-15T09:00",
            "2026-01-15T10:00",
            &yearly,
            "2027-01-15T09:00"
        ));
        assert!(!occurrence_key_matches(
            "2026-01-15T09:00",
            "2026-01-15T10:00",
            &yearly,
            "2027-02-15T09:00"
        ));
    }

    #[test]
    fn count_and_until_bounds_end_the_series() {
        let counted = rule(
            RecurrenceFrequency::Daily,
            1,
            Vec::new(),
            RecurrenceEndKind::Count,
            Some(2),
            None,
        );
        assert!(occurrence_key_matches(
            "2026-01-01T09:00",
            "2026-01-01T10:00",
            &counted,
            "2026-01-02T09:00"
        ));
        assert!(!occurrence_key_matches(
            "2026-01-01T09:00",
            "2026-01-01T10:00",
            &counted,
            "2026-01-03T09:00"
        ));
        let until = rule(
            RecurrenceFrequency::Daily,
            1,
            Vec::new(),
            RecurrenceEndKind::Until,
            None,
            Some("2026-01-03"),
        );
        assert!(occurrence_key_matches(
            "2026-01-01T09:00",
            "2026-01-01T10:00",
            &until,
            "2026-01-03T09:00"
        ));
        assert!(!occurrence_key_matches(
            "2026-01-01T09:00",
            "2026-01-01T10:00",
            &until,
            "2026-01-04T09:00"
        ));
    }

    #[test]
    fn invalid_duration_and_unreal_dates_never_match() {
        let rule = daily(1);
        assert!(!occurrence_key_matches(
            "2026-01-01T10:00",
            "2026-01-01T09:00",
            &rule,
            "2026-01-01T10:00"
        ));
        assert!(!occurrence_key_matches(
            "2026-01-01T09:00",
            "2026-02-01T09:01",
            &rule,
            "2026-01-01T09:00"
        ));
        assert!(!occurrence_key_matches(
            "2026-01-01T09:00",
            "2026-01-01T10:00",
            &rule,
            "2026-02-30T09:00"
        ));
        assert!(!occurrence_key_matches(
            "2026-01-01T09:00",
            "2026-01-01T10:00",
            &rule,
            "2026-01-01 09:00"
        ));
    }

    #[test]
    fn examined_days_cap_excludes_the_400000th_day_onward() {
        let rule = daily(1);
        let start_days = days_from_civil(2020, 1, 1);
        let key_at = |offset: i64| {
            let (year, month, day) = civil_from_days(start_days + offset);
            format!("{year:04}-{month:02}-{day:02}T09:00")
        };
        assert!(occurrence_key_matches(
            "2020-01-01T09:00",
            "2020-01-01T10:00",
            &rule,
            &key_at(MAX_EXAMINED_DAYS - 1)
        ));
        assert!(!occurrence_key_matches(
            "2020-01-01T09:00",
            "2020-01-01T10:00",
            &rule,
            &key_at(MAX_EXAMINED_DAYS)
        ));
    }

    #[test]
    fn rule_builds_from_the_series_row_shape() {
        let row = json!({
            "frequency":"weekly","interval_count":2,"weekdays":"1,3",
            "end_kind":"until","occurrence_count":null,"until_date":"2026-12-31"
        });
        assert_eq!(
            RecurrenceRule::from_series_row(&row),
            Some(RecurrenceRule {
                frequency: RecurrenceFrequency::Weekly,
                interval_count: 2,
                weekdays: vec![1, 3],
                end_kind: RecurrenceEndKind::Until,
                occurrence_count: None,
                until_date: Some("2026-12-31".into()),
            })
        );
        assert_eq!(RecurrenceRule::from_series_row(&json!({"frequency":"hourly"})), None);
        let empty = json!({
            "frequency":"daily","interval_count":1,"weekdays":"",
            "end_kind":"never","occurrence_count":null,"until_date":null
        });
        assert_eq!(
            RecurrenceRule::from_series_row(&empty).map(|rule| rule.weekdays),
            Some(Vec::new())
        );
    }

    #[test]
    fn ordinal_counts_occurrences_through_the_candidate() {
        let counted = rule(
            RecurrenceFrequency::Daily,
            1,
            Vec::new(),
            RecurrenceEndKind::Count,
            Some(10),
            None,
        );
        assert_eq!(
            occurrence_ordinal(
                "2026-01-01T09:00",
                "2026-01-01T10:00",
                &counted,
                "2026-01-01T09:00"
            ),
            Some(1)
        );
        assert_eq!(
            occurrence_ordinal(
                "2026-01-01T09:00",
                "2026-01-01T10:00",
                &counted,
                "2026-01-04T09:00"
            ),
            Some(4)
        );
        // A non-matching candidate and a count-exceeded candidate
        // expand to nothing at that key.
        let every_other = daily(2);
        assert_eq!(
            occurrence_ordinal(
                "2026-01-01T09:00",
                "2026-01-01T10:00",
                &every_other,
                "2026-01-02T09:00"
            ),
            None
        );
        let two_only = rule(
            RecurrenceFrequency::Daily,
            1,
            Vec::new(),
            RecurrenceEndKind::Count,
            Some(2),
            None,
        );
        assert_eq!(
            occurrence_ordinal(
                "2026-01-01T09:00",
                "2026-01-01T10:00",
                &two_only,
                "2026-01-03T09:00"
            ),
            None
        );
        // The retained expansion limit caps the count at 1000.
        let never = daily(1);
        assert_eq!(
            occurrence_ordinal(
                "2026-01-01T09:00",
                "2026-01-01T10:00",
                &never,
                "2028-09-27T09:00"
            ),
            Some(1000)
        );
    }

    #[test]
    fn civil_conversions_round_trip_the_epoch() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(weekday(0), 4); // 1970-01-01 was a Thursday.
        for days in [-719_468, -1, 0, 20_452, 400_000] {
            let (year, month, day) = civil_from_days(days);
            assert_eq!(days_from_civil(year, month, day), days);
        }
    }
}
