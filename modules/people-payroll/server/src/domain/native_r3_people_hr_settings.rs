//! Pure rules for `GET /api/v1/holdings/{holdingSlug}/people/hr-settings`.
//! Mirrors the retained route zod schema (`people/hr-settings/route.ts`),
//! `peopleHrTopics` (`domain/people-hr-settings.ts`) and the retained
//! application gates (`application/people-hr-settings.ts`: `fullCompany`,
//! `need`, the permission-filtered topic list, Bangkok `asOf`). No SQL or
//! I/O lives here; `application::native_r3_people_hr_settings` assembles
//! the branches over ports and `adapters` executes/open binds them.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::BTreeMap;

/// Retained `peopleHrTopics`, in retained order.
pub const PEOPLE_HR_TOPICS: [&str; 6] = [
    "levels",
    "leave",
    "calendars",
    "pay-groups",
    "templates",
    "lifecycle",
];

pub const HR_SETTINGS_PATH: &str = "/api/v1/holdings/{holding_slug}/people/hr-settings";

/// `WorkContext` fields the retained branches bind or read. `None` branch
/// or department binds SQL NULL (fail-closed workspace filter), exactly
/// as a NULL bind does in TS; values are never synthesized.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct HrSettingsActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: Option<String>,
    pub holding_id: Option<String>,
    pub role: Option<String>,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl HrSettingsActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|p| p == permission)
    }
}

/// Retained `fullCompany` gate: HR-settings topics read at Company scope.
pub fn full_company(actor: &HrSettingsActor) -> Result<(), BusinessError> {
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_SCOPE_REQUIRED",
            "Choose the Company workspace to edit HR settings.",
        ));
    }
    Ok(())
}

pub fn hr_settings_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "HR_SETTINGS_FORBIDDEN",
        "Your role cannot access this HR setting.",
    )
}

/// Retained `need(actor, ...permissions)`: every permission is required.
pub fn require_permissions(
    actor: &HrSettingsActor,
    permissions: &[&str],
) -> Result<(), BusinessError> {
    if permissions.iter().all(|p| actor.has(p)) {
        Ok(())
    } else {
        Err(hr_settings_forbidden())
    }
}

/// Retained no-topic list (`peopleHrSettingsData` without a topic), in
/// retained `peopleHrTopics` order.
pub fn visible_topics(actor: &HrSettingsActor) -> Vec<&'static str> {
    PEOPLE_HR_TOPICS
        .into_iter()
        .filter(|topic| match *topic {
            "pay-groups" => actor.has("people.payroll.details"),
            "leave" | "calendars" => actor.has("leave.policy.manage"),
            _ => actor.has("people.manage") && actor.has("organization.manage"),
        })
        .collect()
}

/// The one selected branch of the retained route. Absence of every branch
/// key is the topic-list read (`peopleHrSettingsData(actor, None)`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum HrQuery {
    Topics,
    Topic(String),
    Editor,
    Engagement(String),
    Position(String),
    Impact(Vec<String>),
}

fn units(value: &str) -> usize {
    // zod string lengths count UTF-16 code units; char count matches for
    // BMP text (ids are bounded tokens in practice).
    value.chars().count()
}

/// Mirror of the retained route zod object plus its "at most one branch"
/// refinement. Unknown keys are stripped, exactly as zod does by default.
pub fn parse_query(query: &BTreeMap<String, String>) -> Result<HrQuery, BusinessError> {
    let topic = query.get("topic");
    let editor = query.get("editor");
    let engagement = query.get("engagement");
    let position = query.get("position");
    let impact = query.get("impact");
    let branches = [topic, editor, engagement, position, impact]
        .into_iter()
        .filter(|v| v.is_some())
        .count();
    if branches > 1 {
        return Err(invalid_hr_setting());
    }
    if let Some(topic) = topic {
        return if PEOPLE_HR_TOPICS.contains(&topic.as_str()) {
            Ok(HrQuery::Topic(topic.clone()))
        } else {
            Err(invalid_hr_setting())
        };
    }
    if let Some(editor) = editor {
        return if editor == "person" {
            Ok(HrQuery::Editor)
        } else {
            Err(invalid_hr_setting())
        };
    }
    if let Some(engagement) = engagement {
        return if (1..=180).contains(&units(engagement)) {
            Ok(HrQuery::Engagement(engagement.clone()))
        } else {
            Err(invalid_hr_setting())
        };
    }
    if let Some(position) = position {
        return if (1..=180).contains(&units(position)) {
            Ok(HrQuery::Position(position.clone()))
        } else {
            Err(invalid_hr_setting())
        };
    }
    if let Some(impact) = impact {
        if !(1..=18099).contains(&units(impact)) {
            return Err(invalid_hr_setting());
        }
        let ids: Vec<String> = impact.split(',').map(str::to_owned).collect();
        if ids.is_empty() || ids.len() > 100 || ids.iter().any(|id| !(1..=180).contains(&units(id)))
        {
            return Err(invalid_hr_setting());
        }
        return Ok(HrQuery::Impact(ids));
    }
    Ok(HrQuery::Topics)
}

pub fn invalid_hr_setting() -> BusinessError {
    BusinessError::invalid(
        "INVALID_HR_SETTING",
        "Choose one HR settings topic or staff record.",
    )
}

/// Retained `peopleWorkingTimeData` miss.
pub fn engagement_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ENGAGEMENT_NOT_FOUND",
        "This staff engagement is outside your workspace.",
    )
}

/// Retained `peopleMoveWorkImpact` count miss.
pub fn engagement_not_found_impact() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ENGAGEMENT_NOT_FOUND",
        "Affected staff are no longer available in this workspace. Refresh the move before confirming.",
    )
}

/// Retained `peoplePositionWorkingTimeData` miss.
pub fn position_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "POSITION_NOT_FOUND",
        "This position is outside your workspace.",
    )
}

pub fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_HR_SETTINGS_UNAVAILABLE",
        "The native People Payroll HR settings service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_HR_SETTINGS_CONFIG_INVALID",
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

/// Retained `Intl.DateTimeFormat("en-CA", {timeZone:"Asia/Bangkok", ...})`
/// date for an injected clock reading: Bangkok is fixed UTC+7 (no DST),
/// so the calendar date is pure arithmetic on the shifted instant.
pub fn bangkok_today(now_ms: i64) -> String {
    let shifted_days = (now_ms + 7 * 3_600_000).div_euclid(86_400_000);
    let z = shifted_days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02}")
}

/// Retained working-time snapshot decode: a string `workweek_json` parses
/// as a JSON number array; an array passes through. TS `JSON.parse` throws
/// on malformed text; the native read fails closed instead.
pub fn normalize_workweek(value: &Value) -> Result<Value, BusinessError> {
    match value {
        Value::String(text) => serde_json::from_str::<Value>(text).map_err(|_| unavailable()),
        other => Ok(other.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn actor(permissions: &[&str], branch: Option<&str>, dept: Option<&str>) -> HrSettingsActor {
        HrSettingsActor {
            company_id: "acme-co".into(),
            user_id: "u-1".into(),
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
            branch_id: branch.map(str::to_owned),
            department_id: dept.map(str::to_owned),
            ..Default::default()
        }
    }

    #[test]
    fn gates_match_the_retained_application() {
        let scoped = actor(&["people.manage"], Some("b-1"), None);
        let error = full_company(&scoped).unwrap_err();
        assert_eq!(error.code, "COMPANY_SCOPE_REQUIRED");
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert!(full_company(&actor(&[], None, None)).is_ok());
        let hr = actor(&["people.manage", "organization.manage"], None, None);
        assert!(require_permissions(&hr, &["people.manage", "organization.manage"]).is_ok());
        assert_eq!(
            require_permissions(&hr, &["people.manage", "leave.policy.manage"])
                .unwrap_err()
                .code,
            "HR_SETTINGS_FORBIDDEN"
        );
        assert_eq!(visible_topics(&actor(&[], None, None)), Vec::<&str>::new());
        assert_eq!(
            visible_topics(&actor(
                &[
                    "people.manage",
                    "organization.manage",
                    "leave.policy.manage",
                    "people.payroll.details"
                ],
                None,
                None
            )),
            [
                "levels",
                "leave",
                "calendars",
                "pay-groups",
                "templates",
                "lifecycle"
            ]
        );
        assert_eq!(
            visible_topics(&actor(&["people.payroll.details"], None, None)),
            ["pay-groups"]
        );
    }

    fn query(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[test]
    fn branches_match_the_retained_route() {
        assert_eq!(parse_query(&query(&[])).unwrap(), HrQuery::Topics);
        assert_eq!(
            parse_query(&query(&[("other", "x")])).unwrap(),
            HrQuery::Topics
        );
        assert_eq!(
            parse_query(&query(&[("topic", "leave")])).unwrap(),
            HrQuery::Topic("leave".into())
        );
        assert_eq!(
            parse_query(&query(&[("editor", "person")])).unwrap(),
            HrQuery::Editor
        );
        assert_eq!(
            parse_query(&query(&[("engagement", "e-1")])).unwrap(),
            HrQuery::Engagement("e-1".into())
        );
        assert_eq!(
            parse_query(&query(&[("position", "p-1")])).unwrap(),
            HrQuery::Position("p-1".into())
        );
        assert_eq!(
            parse_query(&query(&[("impact", "e-1,e-2")])).unwrap(),
            HrQuery::Impact(vec!["e-1".into(), "e-2".into()])
        );
        for pairs in [
            vec![("topic", "bogus")],
            vec![("topic", "")],
            vec![("editor", "company")],
            vec![("engagement", "")],
            vec![("impact", "")],
            vec![("impact", "e-1,,e-2")],
            vec![("topic", "leave"), ("engagement", "e-1")],
            vec![("editor", "person"), ("position", "p-1")],
        ] {
            let error = parse_query(&query(&pairs)).unwrap_err();
            assert_eq!(error.code, "INVALID_HR_SETTING");
            assert_eq!(error.kind, FailureKind::InvalidInput);
        }
        let long = "x".repeat(181);
        assert!(parse_query(&query(&[("engagement", long.as_str())])).is_err());
        let many = (0..101)
            .map(|i| format!("e-{i}"))
            .collect::<Vec<_>>()
            .join(",");
        assert!(parse_query(&query(&[("impact", many.as_str())])).is_err());
    }

    #[test]
    fn bangkok_today_matches_the_retained_formatter() {
        // 2026-01-01T20:00:00Z -> Bangkok 2026-01-02 (retained unit fixture).
        assert_eq!(bangkok_today(1_767_297_600_000), "2026-01-02");
        // 2026-01-01T16:59:59Z -> Bangkok 2026-01-01 23:59:59.
        assert_eq!(bangkok_today(1_767_286_799_000), "2026-01-01");
        // 2026-01-01T17:00:00Z -> Bangkok 2026-01-02 00:00:00.
        assert_eq!(bangkok_today(1_767_286_800_000), "2026-01-02");
        assert_eq!(bangkok_today(0), "1970-01-01");
    }

    #[test]
    fn workweek_decodes_like_the_retained_snapshot() {
        assert_eq!(
            normalize_workweek(&json!("[1,2,3,4,5]")).unwrap(),
            json!([1, 2, 3, 4, 5])
        );
        assert_eq!(normalize_workweek(&json!([1, 2])).unwrap(), json!([1, 2]));
        assert!(normalize_workweek(&json!("not json")).is_err());
    }
}
