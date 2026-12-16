//! Pure types and bounded body rules for the native R3 overtime command
//! family (`POST|PATCH .../overtime-requests[...]`). The GET reads already
//! live in `native_r3_overtime_requests`; this module owns the mounted
//! writes' transport and body gates, mirroring the retired route's
//! `overtimeDetailsSchema` / `overtimeCommandSchema` / eligibility-object
//! bounds. Orchestration (preview computation, approval workflow,
//! attachment binding, notification, replay/commit) stays composition
//! ports; the eight People-owned write statements live in `postgres`.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

pub const MAX_BODY: usize = 64 * 1024;
pub const MAX_KEY: usize = 180;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub permissions: Vec<String>,
}

/// Retained `overtimeCommandSchema` actions.
pub const COMMAND_ACTIONS: [&str; 9] = [
    "save",
    "submit",
    "authorize",
    "actuals",
    "verify",
    "approve",
    "return",
    "reject",
    "withdraw",
];

fn str_field<'a>(body: &'a Value, key: &str) -> Option<&'a str> {
    body.get(key).and_then(Value::as_str)
}

fn trimmed_len(value: &str) -> usize {
    value.trim().len()
}

/// Retained `localTime` schema: exact `YYYY-MM-DDTHH:MM` shape with a
/// real calendar date (leap-aware), hour 00-23 and minute 00-59.
fn valid_local_time(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 16
        || bytes[4] != b'-'
        || bytes[7] != b'-'
        || bytes[10] != b'T'
        || bytes[13] != b':'
    {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| {
        let mut number = 0usize;
        for &byte in &bytes[range] {
            if !byte.is_ascii_digit() {
                return None;
            }
            number = number * 10 + usize::from(byte - b'0');
        }
        Some(number)
    };
    let (Some(year), Some(month), Some(day), Some(hour), Some(minute)) = (
        digits(0..4),
        digits(5..7),
        digits(8..10),
        digits(11..13),
        digits(14..16),
    ) else {
        return false;
    };
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return false,
    };
    hour <= 23 && minute <= 59 && (1..=days_in_month).contains(&day)
}

/// Bounded `overtimeDetailsSchema` gate (route-level; the preview port
/// re-validates timezone existence against PostgreSQL `pg_timezone_names`
/// semantics exactly as the retained preview did).
pub fn valid_details(body: &Value) -> bool {
    let mode_ok = matches!(str_field(body, "mode"), Some("advance" | "retrospective"));
    let local_ok = |key: &str| str_field(body, key).is_some_and(valid_local_time);
    let timezone_ok = str_field(body, "timezone").is_some_and(|v| !v.is_empty() && v.len() <= 80);
    let reason_ok = str_field(body, "reason").is_some_and(|v| (3..=2048).contains(&trimmed_len(v)));
    // Present-but-non-string `lateExplanation` fails the retained schema.
    let late_ok = match body.get("lateExplanation") {
        None => true,
        Some(Value::String(value)) => trimmed_len(value) <= 2048,
        Some(_) => false,
    };
    // Present-but-non-integer `breakMinutes` fails the retained schema.
    let break_ok = match body.get("breakMinutes") {
        None => true,
        Some(value) => value.as_i64().is_some_and(|v| (0..=1439).contains(&v)),
    };
    let shift_ok = body
        .get("rosterShiftId")
        .is_none_or(|v| v.is_null() || v.as_str().is_some_and(|s| s.len() <= 180));
    mode_ok
        && local_ok("startLocal")
        && local_ok("endLocal")
        && timezone_ok
        && reason_ok
        && late_ok
        && break_ok
        && shift_ok
}

/// Bounded `overtimeCommandSchema` gate.
pub fn valid_command(body: &Value) -> bool {
    let action_ok = str_field(body, "action").is_some_and(|a| COMMAND_ACTIONS.contains(&a));
    let version_ok = body
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .is_some_and(|v| v > 0);
    // Present-but-non-string `note` / non-boolean `override` fail the
    // retained schema (both default when absent).
    let note_ok = match body.get("note") {
        None => true,
        Some(Value::String(value)) => trimmed_len(value) <= 2048,
        Some(_) => false,
    };
    let override_ok = body
        .get("override")
        .is_none_or(|value| value.as_bool().is_some());
    let details_ok = body.get("details").is_none_or(valid_details);
    // Present-but-non-array `attachmentSetIds` fails the retained schema.
    let attachments_ok = match body.get("attachmentSetIds") {
        None => true,
        Some(Value::Array(items)) => {
            items.len() <= 20
                && items
                    .iter()
                    .all(|item| item.as_str().is_some_and(|s| !s.is_empty()))
        }
        Some(_) => false,
    };
    action_ok && version_ok && note_ok && override_ok && details_ok && attachments_ok
}

/// Bounded eligibility-object gate (`engagementId`, `eligible`,
/// `reason` 3..500 trimmed, `expectedVersion` &ge; 0, `topLevel` bool).
pub fn valid_eligibility(body: &Value) -> bool {
    let engagement_ok =
        str_field(body, "engagementId").is_some_and(|v| !v.is_empty() && v.len() <= 200);
    let eligible_ok = body.get("eligible").and_then(Value::as_bool).is_some();
    let reason_ok = str_field(body, "reason").is_some_and(|v| (3..=500).contains(&trimmed_len(v)));
    // Both fields default when absent; present values must be an
    // integer version / boolean exactly as the retained schema binds.
    let version_ok = match body.get("expectedVersion") {
        None => true,
        Some(value) => value.as_i64().is_some_and(|v| v >= 0),
    };
    let top_ok = body
        .get("topLevel")
        .is_none_or(|value| value.as_bool().is_some());
    engagement_ok && eligible_ok && reason_ok && version_ok && top_ok
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

/// Retained `getOvertime` miss wording, reused on the command path when
/// the target id cannot resolve to a visible row.
pub fn overtime_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Overtime request not found.",
    )
}

pub fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_OVERTIME_COMMAND_UNAVAILABLE",
        "The native People Payroll overtime service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_OVERTIME_COMMAND_CONFIG_INVALID",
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn details() -> Value {
        json!({
            "mode": "advance",
            "startLocal": "2026-11-28T08:00",
            "endLocal": "2026-11-28T10:00",
            "timezone": "Asia/Bangkok",
            "breakMinutes": 0,
            "reason": "Release work",
            "lateExplanation": "",
            "rosterShiftId": null
        })
    }

    #[test]
    fn detail_and_command_gates_match_the_schemas() {
        assert!(valid_details(&details()));
        let mut bad = details();
        bad["mode"] = json!("later");
        assert!(!valid_details(&bad));
        let mut bad = details();
        bad["reason"] = json!("ab");
        assert!(!valid_details(&bad));
        let mut bad = details();
        bad["breakMinutes"] = json!(1440);
        assert!(!valid_details(&bad));

        assert!(valid_command(
            &json!({"action": "submit", "expectedVersion": 1})
        ));
        assert!(!valid_command(
            &json!({"action": "delete", "expectedVersion": 1})
        ));
        assert!(!valid_command(
            &json!({"action": "submit", "expectedVersion": 0})
        ));
        assert!(valid_command(
            &json!({"action": "save", "expectedVersion": 2, "details": details()})
        ));

        assert!(valid_eligibility(
            &json!({"engagementId": "e-1", "expectedVersion": 0, "eligible": true, "topLevel": false, "reason": "Promoted"})
        ));
        assert!(!valid_eligibility(
            &json!({"engagementId": "e-1", "eligible": true, "reason": "no"})
        ));
    }

    #[test]
    fn retained_schema_type_and_shape_gates_hold() {
        // `localTime`: exact shape, real calendar dates, no seconds.
        for bad in [
            "2026-02-30T08:00",
            "2025-02-29T08:00",
            "2026-13-01T08:00",
            "2026-11-28T24:00",
            "2026-11-28T08:60",
            "2026-11-28T08:00:00",
            "2026-11-28 08:00",
        ] {
            let mut bad_body = details();
            bad_body["startLocal"] = json!(bad);
            assert!(!valid_details(&bad_body), "{bad}");
        }
        let mut leap = details();
        leap["startLocal"] = json!("2024-02-29T08:00");
        assert!(valid_details(&leap));

        // Present-but-mistyped optional fields fail instead of defaulting.
        let mut bad = details();
        bad["breakMinutes"] = json!(1.5);
        assert!(!valid_details(&bad));
        let mut bad = details();
        bad["lateExplanation"] = json!(7);
        assert!(!valid_details(&bad));

        assert!(!valid_command(
            &json!({"action": "submit", "expectedVersion": 1, "override": "yes"})
        ));
        assert!(!valid_command(
            &json!({"action": "submit", "expectedVersion": 1, "note": 7})
        ));
        assert!(!valid_command(
            &json!({"action": "submit", "expectedVersion": 1, "attachmentSetIds": "set-1"})
        ));
        assert!(valid_command(
            &json!({"action": "withdraw", "expectedVersion": 1, "override": true, "attachmentSetIds": ["s-1"]})
        ));

        assert!(!valid_eligibility(
            &json!({"engagementId": "e-1", "eligible": true, "topLevel": "yes", "reason": "Promoted"})
        ));
        assert!(!valid_eligibility(
            &json!({"engagementId": "e-1", "expectedVersion": 0.5, "eligible": true, "reason": "Promoted"})
        ));
        assert!(valid_eligibility(
            &json!({"engagementId": "e-1", "eligible": true, "reason": "Promoted"})
        ));
    }
}
