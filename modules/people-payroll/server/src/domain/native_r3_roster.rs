//! Pure types and invariants for the native R3 roster family
//! (`GET|POST .../people/roster`). Monday/week arithmetic and the bounded
//! identity rules mirror the retained `rosterData` preconditions
//! (`application/people-roster.ts`); SQL lives in `postgres`.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

pub const MAX_BODY: usize = 64 * 1024;
pub const MAX_KEY: usize = 180;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RosterTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RosterActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub permissions: Vec<String>,
    /// Selected role (`x-erpx-context-role`); feeds the `iam_role_allows`
    /// probe in the command engine. Absent fails closed there; the GET
    /// read never requires it.
    pub role: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl RosterActor {
    pub fn manager(&self) -> bool {
        self.permissions.iter().any(|p| {
            matches!(
                p.as_str(),
                "roster.manage" | "roster.approve" | "roster.read"
            )
        })
    }
    pub fn can_manage(&self) -> bool {
        self.has("roster.manage")
    }
    pub fn can_approve(&self) -> bool {
        self.has("roster.approve")
    }
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|p| p == permission)
    }
}

/// Retained `rosterPending(state)` gate for `permittedActions`.
pub fn roster_pending(state: &str) -> bool {
    matches!(state, "pending_coworker" | "pending_manager")
}

fn roster_command_invalid() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Invalid roster command.")
}

/// Retained roster command id rule (`id` in `people-roster-domain.ts`):
/// 1..=180 chars from `[a-zA-Z0-9:_.-]` (stricter than the context-id rule).
fn command_id(value: &Value) -> bool {
    value.as_str().is_some_and(|text| {
        !text.is_empty()
            && text.len() <= 180
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
    })
}

fn required_id(body: &Value, key: &str) -> bool {
    body.get(key).is_some_and(command_id)
}

fn optional_id(body: &Value, key: &str) -> bool {
    body.get(key).is_none_or(command_id)
}

/// JSON integer value: serde integers directly, integral floats by value
/// (zod `.int()` accepts `2.0`; JSON.stringify never emits it, but the
/// retained parser would).
pub(crate) fn int_value(value: &Value) -> Option<i64> {
    value
        .as_i64()
        .or_else(|| value.as_u64().map(|n| n.min(i64::MAX as u64) as i64))
        .or_else(|| {
            let number = value.as_f64()?;
            (number.fract() == 0.0 && number.abs() <= i64::MAX as f64).then_some(number as i64)
        })
}

fn version_ok(value: &Value) -> bool {
    int_value(value).is_some_and(|n| n >= 1)
}

fn required_version(body: &Value, key: &str) -> bool {
    body.get(key).is_some_and(version_ok)
}

fn optional_version(body: &Value, key: &str) -> bool {
    body.get(key).is_none_or(version_ok)
}

fn trimmed_len(value: &Value) -> Option<usize> {
    value.as_str().map(|text| text.trim().len())
}

fn name_ok(body: &Value, key: &str) -> bool {
    body.get(key)
        .and_then(trimmed_len)
        .is_some_and(|len| (1..=80).contains(&len))
}

fn time_ok(value: &Value) -> bool {
    let Some(text) = value.as_str() else {
        return false;
    };
    let bytes = text.as_bytes();
    bytes.len() == 5
        && bytes[2] == b':'
        && bytes[0].is_ascii_digit()
        && bytes[1].is_ascii_digit()
        && bytes[3].is_ascii_digit()
        && bytes[4].is_ascii_digit()
        && text[..2].parse::<u32>().is_ok_and(|hour| hour <= 23)
        && text[3..].parse::<u32>().is_ok_and(|minute| minute <= 59)
}

fn required_time(body: &Value, key: &str) -> bool {
    body.get(key).is_some_and(time_ok)
}

fn capacity_ok(body: &Value, key: &str) -> bool {
    body.get(key)
        .and_then(int_value)
        .is_some_and(|n| (1..=100).contains(&n))
}

/// Retained `reason` (`z.string().trim().max(1000).default("")`): optional,
/// trimmed length at most 1000. `request.create` instead requires 3..=1000.
fn reason_ok(body: &Value, key: &str, min: usize, required: bool) -> bool {
    match body.get(key) {
        None => !required,
        Some(value) => trimmed_len(value).is_some_and(|len| len >= min && len <= 1000),
    }
}

fn iso_date_ok(body: &Value, key: &str) -> bool {
    body.get(key)
        .and_then(Value::as_str)
        .is_some_and(|text| parse_date(text).is_some())
}

/// Mirror of the retained `rosterCommandSchema` discriminated union
/// (`ui/lib/people-roster-domain.ts`), which the retained route applied
/// before the command transaction (`VALIDATION_FAILED`, 422). Unknown keys
/// are stripped by zod and ignored here; defaults are left to the command
/// engine, which re-parses the forwarded body.
pub fn validate_roster_command(body: &Value) -> Result<(), BusinessError> {
    let fail = || Err(roster_command_invalid());
    let Some(object) = body.as_object() else {
        return fail();
    };
    let valid = match object.get("action").and_then(Value::as_str) {
        Some("template.save") => {
            required_id(body, "departmentId")
                && optional_id(body, "id")
                && optional_version(body, "expectedVersion")
                && name_ok(body, "name")
                && required_time(body, "startTime")
                && required_time(body, "endTime")
                && capacity_ok(body, "capacity")
                && body.get("active").is_none_or(Value::is_boolean)
        }
        Some("week.create") => {
            required_id(body, "departmentId")
                && iso_date_ok(body, "weekStart")
                && body.get("timezone").is_none_or(|value| {
                    value
                        .as_str()
                        .is_some_and(|text| (1..=80).contains(&text.len()))
                })
                && optional_id(body, "copyWeekId")
        }
        Some("week.publish") => {
            required_id(body, "id") && required_version(body, "expectedVersion")
        }
        Some("shift.save") => {
            required_id(body, "weekId")
                && required_version(body, "expectedVersion")
                && optional_id(body, "id")
                && optional_id(body, "templateId")
                && iso_date_ok(body, "date")
                && name_ok(body, "name")
                && required_time(body, "startTime")
                && required_time(body, "endTime")
                && capacity_ok(body, "capacity")
                && body.get("personIds").is_some_and(|value| {
                    value
                        .as_array()
                        .is_some_and(|ids| ids.len() <= 100 && ids.iter().all(command_id))
                })
                && reason_ok(body, "reason", 0, false)
        }
        Some("shift.cancel") => {
            required_id(body, "id")
                && required_version(body, "expectedVersion")
                && reason_ok(body, "reason", 0, false)
        }
        Some("request.create") => {
            matches!(
                object.get("kind").and_then(Value::as_str),
                Some("extra" | "move" | "swap")
            ) && optional_id(body, "sourceAssignmentId")
                && required_id(body, "targetShiftId")
                && optional_id(body, "targetAssignmentId")
                && reason_ok(body, "reason", 3, true)
        }
        Some("request.decide") => {
            required_id(body, "id")
                && required_version(body, "expectedVersion")
                && matches!(
                    object.get("decision").and_then(Value::as_str),
                    Some("accept" | "approve" | "reject" | "withdraw")
                )
                && reason_ok(body, "reason", 0, false)
        }
        _ => false,
    };
    if valid {
        Ok(())
    } else {
        fail()
    }
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

/// Retained `fail()` default status is 409 (`domain/people-roster.ts`).
pub fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

pub fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Forbidden, code, message)
}

pub fn unprocessable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::InvalidInput, code, message)
}

/// Retained `expected(actual, supplied)` (`domain/people-roster.ts`).
pub fn expected(actual: i64, supplied: Option<i64>) -> Result<(), BusinessError> {
    if Some(actual) != supplied {
        return Err(conflict(
            "ROSTER_CHANGED",
            "This roster changed. Refresh before trying again.",
        ));
    }
    Ok(())
}

/// Retained `future(shift, now)`.
pub fn future(starts_at: i64, now: i64) -> Result<(), BusinessError> {
    if starts_at <= now {
        return Err(conflict(
            "ROSTER_STARTED",
            "A shift that has started can no longer be changed.",
        ));
    }
    Ok(())
}

/// Retained `publishedReason(weekOrShift, reason)`: `state` is the
/// week's `state` (or a shift's `week_state`).
pub fn published_reason(state: &str, reason: &str) -> Result<(), BusinessError> {
    if state == "published" && reason.trim().chars().count() < 3 {
        return Err(unprocessable(
            "ROSTER_REASON",
            "Explain the change to this published roster.",
        ));
    }
    Ok(())
}

/// Retained `rosterPurchasePurpose` (`adapters/roster-purchases.ts`):
/// cancellations and request decisions settle existing work.
pub fn roster_purchase_purpose(action: &str) -> &'static str {
    match action {
        "shift.cancel" | "request.decide" => "settle-existing",
        _ => "new-work",
    }
}

pub fn roster_week_not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Roster week not found.")
}

pub fn roster_request_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Roster request not found.",
    )
}

pub fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

/// Retained `shift()` miss inside the roster data assembly.
pub fn shift_not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Shift not found.")
}

pub fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin for this action.",
    )
}

/// Retained department scope failure (`rosterData`): an explicit department
/// outside the caller's roster departments is a 403, not an empty page.
pub fn scope_error() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ROSTER_SCOPE",
        "This department is outside your roster access.",
    )
}

/// Retained `rosterData` selection over the scoped department list: an
/// explicit department must be in the list, otherwise the staff department
/// wins, else the first scoped department. `None` when the list is empty.
pub fn select_department(
    departments: &[Value],
    explicit: Option<&str>,
    staff_department: Option<&str>,
) -> Result<Option<String>, BusinessError> {
    let has = |id: &str| {
        departments
            .iter()
            .any(|row| row.get("id").and_then(Value::as_str) == Some(id))
    };
    if let Some(id) = explicit {
        return if has(id) {
            Ok(Some(id.to_owned()))
        } else {
            Err(scope_error())
        };
    }
    if let Some(id) = staff_department.filter(|id| has(id)) {
        return Ok(Some(id.to_owned()));
    }
    Ok(departments
        .first()
        .and_then(|row| row.get("id"))
        .and_then(Value::as_str)
        .map(str::to_owned))
}

/// Retained `eligible()` match: exactly one roster-required staff row for
/// this person in the week's branch. Staff rows are the raw
/// `rosterStaffPeople` JSON objects (`branch_id` may be null).
pub fn staff_eligible<'a>(
    rows: &'a [Value],
    person_id: &str,
    branch_id: Option<&str>,
) -> Option<&'a Value> {
    let mut matches = rows.iter().filter(|row| {
        row.get("person_id").and_then(Value::as_str) == Some(person_id)
            && row.get("branch_id").and_then(Value::as_str) == branch_id
            && row.get("roster_required").and_then(Value::as_i64) == Some(1)
    });
    let first = matches.next()?;
    matches.next().is_none().then_some(first)
}

/// Retained beta-workspace gate (`actor.beta` in `rosterData`/`rosterCommand`).
pub fn roster_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ROSTER_UNAVAILABLE",
        "Rosters are unavailable in this workspace.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_ROSTER_UNAVAILABLE",
        "The native People Payroll roster service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_ROSTER_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

pub fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub fn valid_origin(origin: &str) -> bool {
    origin.starts_with("https://")
        && origin.len() > 8
        && !origin.ends_with('/')
        && !origin[8..].contains('/')
        && !origin.contains('@')
}

/// Days since civil 1970-01-01 (Howard Hinnant's algorithm); `None` when the
/// value is not a real `YYYY-MM-DD` date.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

fn parse_date(value: &str) -> Option<(i64, i64, i64)> {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let num = |range: std::ops::Range<usize>| -> Option<i64> {
        let text = &value[range];
        if !text.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        text.parse().ok()
    };
    let (year, month, day) = (num(0..4)?, num(5..7)?, num(8..10)?);
    if !(1..=12).contains(&month) {
        return None;
    }
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let month_days = [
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
    if day < 1 || day > month_days[(month - 1) as usize] {
        return None;
    }
    Some((year, month, day))
}

fn format_date(days: i64) -> String {
    let shifted = days + 719468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146096
    } / 146097;
    let doe = shifted - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { year + 1 } else { year };
    format!("{year:04}-{month:02}-{day:02}")
}

/// Retained `rosterMonday(start) === start` gate: a real date that is a Monday.
pub fn valid_monday(value: &str) -> bool {
    let Some((year, month, day)) = parse_date(value) else {
        return false;
    };
    // 1970-01-01 (day 0) was a Thursday; Monday is offset 4 in a Sunday week.
    (days_from_civil(year, month, day) + 4).rem_euclid(7) == 1
}

/// Retained `rosterMonday(date)` for a real `YYYY-MM-DD` date.
pub fn monday_of(value: &str) -> Option<String> {
    let (year, month, day) = parse_date(value)?;
    let days = days_from_civil(year, month, day);
    // Sunday-based weekday with Monday == 1 (see `valid_monday`).
    let weekday = (days + 4).rem_euclid(7);
    Some(format_date(days - (weekday + 6) % 7))
}

pub fn add_days(value: &str, days: i64) -> Option<String> {
    let (year, month, day) = parse_date(value)?;
    Some(format_date(days_from_civil(year, month, day) + days))
}

/// Whole days from `from` to `to` (`week.create` copy offset).
pub fn date_diff_days(from: &str, to: &str) -> Option<i64> {
    let (fy, fm, fd) = parse_date(from)?;
    let (ty, tm, td) = parse_date(to)?;
    Some(days_from_civil(ty, tm, td) - days_from_civil(fy, fm, fd))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn monday_gate_matches_retained() {
        assert!(valid_monday("2026-11-23")); // Monday
        assert!(!valid_monday("2026-11-24")); // Tuesday
        assert!(!valid_monday("2026-02-30"));
        assert!(!valid_monday("23-11-2026"));
        assert!(!valid_monday(""));
    }

    #[test]
    fn day_arithmetic_round_trips() {
        assert_eq!(add_days("2026-11-23", -35).as_deref(), Some("2026-10-19"));
        assert_eq!(add_days("2026-11-23", 35).as_deref(), Some("2026-12-28"));
        assert_eq!(add_days("2024-02-28", 1).as_deref(), Some("2024-02-29"));
        assert_eq!(add_days("not-a-date", 1), None);
    }

    #[test]
    fn monday_of_matches_retained() {
        assert_eq!(monday_of("2026-11-23").as_deref(), Some("2026-11-23")); // Monday
        assert_eq!(monday_of("2026-11-24").as_deref(), Some("2026-11-23")); // Tuesday
        assert_eq!(monday_of("2026-11-29").as_deref(), Some("2026-11-23")); // Sunday
        assert_eq!(monday_of("2026-11-30").as_deref(), Some("2026-11-30")); // next Monday
        assert_eq!(monday_of("2026-02-30"), None);
        assert!(roster_pending("pending_manager"));
        assert!(roster_pending("pending_coworker"));
        assert!(!roster_pending("approved"));
    }

    #[test]
    fn roster_command_schema_mirrors_the_retained_union() {
        use serde_json::json;
        for body in [
            json!({"action":"template.save","departmentId":"dept-1","name":"Morning","startTime":"08:00","endTime":"16:00","capacity":3}),
            json!({"action":"template.save","departmentId":"dept-1","id":"t-1","expectedVersion":2,"name":"Morning","startTime":"08:00","endTime":"16:00","capacity":100,"active":false}),
            json!({"action":"week.create","departmentId":"dept-1","weekStart":"2026-11-23"}),
            json!({"action":"week.create","departmentId":"dept-1","weekStart":"2026-11-23","timezone":"Asia/Bangkok","copyWeekId":"wk-1"}),
            json!({"action":"week.publish","id":"wk-1","expectedVersion":1}),
            json!({"action":"week.publish","id":"wk-1","expectedVersion":1.0}),
            json!({"action":"shift.save","weekId":"wk-1","expectedVersion":1,"date":"2026-11-23","name":"Shift","startTime":"08:00","endTime":"16:00","capacity":2,"personIds":["p-1"]}),
            json!({"action":"shift.cancel","id":"sh-1","expectedVersion":3,"reason":"Holiday"}),
            json!({"action":"request.create","kind":"extra","targetShiftId":"sh-1","reason":"Can cover"}),
            json!({"action":"request.decide","id":"rq-1","expectedVersion":1,"decision":"approve"}),
            // Unknown keys are stripped by zod, not rejected.
            json!({"action":"week.publish","id":"wk-1","expectedVersion":1,"extra":true}),
        ] {
            assert!(validate_roster_command(&body).is_ok(), "{body}");
        }
        for body in [
            json!({}),
            json!({"action":"bogus"}),
            json!({"action":"week.publish","id":"wk-1"}),
            json!({"action":"week.publish","id":"wk-1","expectedVersion":0}),
            json!({"action":"week.publish","id":"wk-1","expectedVersion":1.5}),
            json!({"action":"week.publish","id":"bad id","expectedVersion":1}),
            json!({"action":"week.create","departmentId":"dept-1","weekStart":"2026-02-30"}),
            json!({"action":"template.save","departmentId":"dept-1","name":"  ","startTime":"08:00","endTime":"16:00","capacity":3}),
            json!({"action":"template.save","departmentId":"dept-1","name":"Morning","startTime":"24:00","endTime":"16:00","capacity":3}),
            json!({"action":"template.save","departmentId":"dept-1","name":"Morning","startTime":"08:00","endTime":"16:00","capacity":101}),
            json!({"action":"shift.save","weekId":"wk-1","expectedVersion":1,"date":"2026-11-23","name":"Shift","startTime":"08:00","endTime":"16:00","capacity":2,"personIds":"p-1"}),
            json!({"action":"request.create","kind":"extra","targetShiftId":"sh-1","reason":"no"}),
            json!({"action":"request.create","kind":"sideways","targetShiftId":"sh-1","reason":"Can cover"}),
            json!({"action":"request.decide","id":"rq-1","expectedVersion":1,"decision":"maybe"}),
        ] {
            let error = validate_roster_command(&body).unwrap_err();
            assert_eq!(error.code, "VALIDATION_FAILED", "{body}");
            assert_eq!(error.kind, FailureKind::InvalidInput, "{body}");
        }
        let many: Vec<Value> = (0..101).map(|i| json!(format!("p-{i}"))).collect();
        let body = json!({"action":"shift.save","weekId":"wk-1","expectedVersion":1,"date":"2026-11-23","name":"Shift","startTime":"08:00","endTime":"16:00","capacity":2,"personIds":many});
        assert!(validate_roster_command(&body).is_err());
    }

    #[test]
    fn department_selection_matches_retained() {
        use serde_json::json;
        let departments = vec![
            json!({"id": "dept-a"}),
            json!({"id": "dept-b"}),
            json!({"id": "dept-c"}),
        ];
        // Explicit must be scoped in.
        assert_eq!(
            select_department(&departments, Some("dept-b"), None).unwrap(),
            Some("dept-b".into())
        );
        let error = select_department(&departments, Some("dept-z"), Some("dept-a")).unwrap_err();
        assert_eq!(error.code, "ROSTER_SCOPE");
        assert_eq!(error.kind, FailureKind::Forbidden);
        // No explicit: staff department wins, else the first scoped row.
        assert_eq!(
            select_department(&departments, None, Some("dept-c")).unwrap(),
            Some("dept-c".into())
        );
        assert_eq!(
            select_department(&departments, None, Some("dept-z")).unwrap(),
            Some("dept-a".into())
        );
        assert_eq!(
            select_department(&departments, None, None).unwrap(),
            Some("dept-a".into())
        );
        assert_eq!(select_department(&[], None, None).unwrap(), None);
        assert!(select_department(&[], Some("dept-a"), None).is_err());
    }

    #[test]
    fn staff_eligibility_requires_the_unique_roster_required_match() {
        use serde_json::json;
        let rows = vec![
            json!({"person_id": "p-1", "branch_id": "br-1", "roster_required": 1}),
            json!({"person_id": "p-2", "branch_id": "br-1", "roster_required": 0}),
            json!({"person_id": "p-3", "branch_id": null, "roster_required": 1}),
        ];
        assert!(staff_eligible(&rows, "p-1", Some("br-1")).is_some());
        assert!(staff_eligible(&rows, "p-1", Some("br-2")).is_none());
        assert!(staff_eligible(&rows, "p-2", Some("br-1")).is_none());
        assert!(staff_eligible(&rows, "p-3", None).is_some());
        assert!(staff_eligible(&rows, "p-9", None).is_none());
        let doubled = vec![
            json!({"person_id": "p-1", "branch_id": "br-1", "roster_required": 1}),
            json!({"person_id": "p-1", "branch_id": "br-1", "roster_required": 1}),
        ];
        assert!(staff_eligible(&doubled, "p-1", Some("br-1")).is_none());
    }

    #[test]
    fn bounds_are_pure() {
        assert!(valid_id("wk-1"));
        assert!(!valid_id("bad id"));
        assert!(!valid_slug("Acme"));
        assert!(valid_origin("https://acme.test"));
        assert!(!valid_origin("acme.test"));
    }

    #[test]
    fn command_predicates_pin_retained_errors() {
        let error = expected(2, Some(1)).unwrap_err();
        assert_eq!(error.code, "ROSTER_CHANGED");
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(
            error.message,
            "This roster changed. Refresh before trying again."
        );
        assert!(expected(2, None).is_err());
        assert!(expected(2, Some(2)).is_ok());
        let error = future(100, 100).unwrap_err();
        assert_eq!(error.code, "ROSTER_STARTED");
        assert_eq!(
            error.message,
            "A shift that has started can no longer be changed."
        );
        assert!(future(101, 100).is_ok());
        let error = published_reason("published", " no ").unwrap_err();
        assert_eq!(error.code, "ROSTER_REASON");
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(
            error.message,
            "Explain the change to this published roster."
        );
        assert!(published_reason("published", "long enough").is_ok());
        assert!(published_reason("draft", "no").is_ok());
        assert_eq!(roster_week_not_found().message, "Roster week not found.");
        assert_eq!(
            roster_request_not_found().message,
            "Roster request not found."
        );
    }

    #[test]
    fn purchase_purpose_settles_only_cancel_and_decide() {
        for action in [
            "template.save",
            "week.create",
            "week.publish",
            "shift.save",
            "request.create",
        ] {
            assert_eq!(roster_purchase_purpose(action), "new-work", "{action}");
        }
        assert_eq!(roster_purchase_purpose("shift.cancel"), "settle-existing");
        assert_eq!(roster_purchase_purpose("request.decide"), "settle-existing");
        assert_eq!(date_diff_days("2026-11-16", "2026-11-23"), Some(7));
        assert_eq!(date_diff_days("2026-11-23", "2026-11-16"), Some(-7));
        assert_eq!(date_diff_days("bad", "2026-11-16"), None);
    }
}

/// Retained `rosterMonday(date)` name (`people-roster-domain.ts`):
/// the Monday of the week containing a real `YYYY-MM-DD` date.
#[allow(dead_code)]
pub fn roster_monday(value: &str) -> Option<String> {
    monday_of(value)
}

#[cfg(test)]
mod retained_names_tests {
    use super::*;

    #[test]
    fn domain_layer_mirrors_retained_names() {
        assert_eq!(roster_monday("2026-11-25").as_deref(), Some("2026-11-23"));
        assert_eq!(roster_monday("2026-02-30"), None);
        assert_eq!(roster_purchase_purpose("shift.cancel"), "settle-existing");
        assert_eq!(roster_purchase_purpose("week.publish"), "new-work");
        assert!(roster_pending("pending_manager"));
        assert!(!roster_pending("approved"));
    }
}
