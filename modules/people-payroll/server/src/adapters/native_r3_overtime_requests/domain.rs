//! Pure types for the native R3 `GET .../overtime-requests` reads. The
//! permitted-actions and details projections are the retained
//! `createOvertimeRead`/`detailsOf` rules; SQL lives in `postgres` and the
//! cross-owner approval view stays behind a composition port.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeTarget {
    pub host: String,
    pub holding_slug: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OvertimeActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
}

/// Retained `OvertimeRow` (domain/overtime.ts). Keys stay snake_case: the
/// TypeScript handler spread the raw SQL row into the response. Snapshot
/// columns are selected `::text` so they keep the declared `string|null`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize)]
pub struct OvertimeRow {
    pub id: String,
    pub company_id: String,
    pub engagement_id: String,
    pub person_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub created_by: String,
    pub mode: String,
    pub state: String,
    pub timezone: String,
    pub start_local: String,
    pub end_local: String,
    pub starts_at: i64,
    pub ends_at: i64,
    pub break_minutes: i64,
    pub minutes: i64,
    pub reason: String,
    pub late_explanation: String,
    pub roster_shift_id: Option<String>,
    pub planned_snapshot: Option<String>,
    pub actuals_snapshot: Option<String>,
    pub decision_note: String,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Retained `detailsOf(row)` projection.
pub fn details_of(row: &OvertimeRow) -> Value {
    json!({
        "mode": row.mode,
        "startLocal": row.start_local,
        "endLocal": row.end_local,
        "timezone": row.timezone,
        "breakMinutes": row.break_minutes,
        "reason": row.reason,
        "lateExplanation": row.late_explanation,
        "rosterShiftId": row.roster_shift_id,
    })
}

/// Retained `getOvertime` permitted actions, in the retained order.
pub fn permitted_actions(
    row: &OvertimeRow,
    actor_user_id: &str,
    can_decide: bool,
) -> Vec<&'static str> {
    let own = row.created_by == actor_user_id;
    let mut actions = Vec::new();
    if own && matches!(row.state.as_str(), "draft" | "rejected") {
        actions.extend(["save", "submit"]);
    }
    if own && matches!(row.state.as_str(), "authorized" | "returned") {
        actions.extend(["save", "actuals"]);
    }
    if own && !matches!(row.state.as_str(), "approved" | "withdrawn") {
        actions.push("withdraw");
    }
    if can_decide {
        match row.state.as_str() {
            "pending_authorization" => actions.extend(["authorize", "reject"]),
            "pending_verification" => actions.extend(["verify", "return"]),
            "pending_hr" => actions.extend(["approve", "return"]),
            _ => {}
        }
    }
    actions
}

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_OVERTIME_REQUEST_INVALID",
        "Use one bounded overtime request.",
    )
}

pub fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub fn overtime_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "Overtime request not found.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_OVERTIME_READ_UNAVAILABLE",
        "The native People Payroll overtime service is unavailable.",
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

#[cfg(test)]
mod tests {
    use super::*;

    fn row(state: &str, created_by: &str) -> OvertimeRow {
        OvertimeRow {
            id: "ot-1".into(),
            company_id: "acme-co".into(),
            engagement_id: "e-1".into(),
            person_id: "p-1".into(),
            branch_id: None,
            department_id: Some("d-1".into()),
            created_by: created_by.into(),
            mode: "advance".into(),
            state: state.into(),
            timezone: "Asia/Bangkok".into(),
            start_local: "2026-11-28T08:00".into(),
            end_local: "2026-11-28T10:00".into(),
            starts_at: 1,
            ends_at: 2,
            break_minutes: 0,
            minutes: 120,
            reason: "Release".into(),
            late_explanation: String::new(),
            roster_shift_id: None,
            planned_snapshot: None,
            actuals_snapshot: None,
            decision_note: String::new(),
            version: 1,
            created_at: 3,
            updated_at: 4,
        }
    }

    #[test]
    fn permitted_actions_match_the_retained_read() {
        assert_eq!(
            permitted_actions(&row("draft", "u-1"), "u-1", false),
            ["save", "submit", "withdraw"]
        );
        assert_eq!(
            permitted_actions(&row("authorized", "u-1"), "u-1", false),
            ["save", "actuals", "withdraw"]
        );
        assert_eq!(
            permitted_actions(&row("pending_authorization", "u-2"), "u-1", true),
            ["authorize", "reject"]
        );
        assert_eq!(
            permitted_actions(&row("pending_verification", "u-2"), "u-1", true),
            ["verify", "return"]
        );
        assert_eq!(
            permitted_actions(&row("pending_hr", "u-2"), "u-1", true),
            ["approve", "return"]
        );
        assert!(permitted_actions(&row("approved", "u-1"), "u-1", true).is_empty());
        assert!(permitted_actions(&row("draft", "u-2"), "u-1", false).is_empty());
    }

    #[test]
    fn details_projection_matches_retained() {
        let details = details_of(&row("draft", "u-1"));
        assert_eq!(details["startLocal"], json!("2026-11-28T08:00"));
        assert_eq!(details["breakMinutes"], json!(0));
        assert_eq!(details["rosterShiftId"], Value::Null);
        assert!(valid_id("ot-1"));
        assert!(!valid_id("bad id"));
        assert!(!valid_slug("Acme"));
    }
}
