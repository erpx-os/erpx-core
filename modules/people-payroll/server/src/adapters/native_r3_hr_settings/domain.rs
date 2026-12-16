//! Pure query/actor rules for the native R3 HR-settings read. These mirror
//! the retained route zod schema (`people/hr-settings/route.ts`) and the
//! retained `peopleHrTopics` (`domain/people-hr-settings.ts`); SQL lives in
//! `postgres` and the cross-owner aggregate stays a composition port.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HrTarget {
    pub host: String,
    pub holding_slug: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HrActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl HrActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|p| p == permission)
    }
}

/// Retained `fullCompany` gate: HR-settings topics read at Company scope.
pub fn full_company(actor: &HrActor) -> Result<(), BusinessError> {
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
pub fn require_permissions(actor: &HrActor, permissions: &[&str]) -> Result<(), BusinessError> {
    if permissions.iter().all(|permission| actor.has(permission)) {
        Ok(())
    } else {
        Err(hr_settings_forbidden())
    }
}

/// Retained no-topic list (`peopleHrSettingsData` without a topic), in
/// retained `peopleHrTopics` order.
pub fn visible_topics(actor: &HrActor) -> Vec<&'static str> {
    PEOPLE_HR_TOPICS
        .into_iter()
        .filter(|topic| match *topic {
            "pay-groups" => actor.has("people.payroll.details"),
            "leave" | "calendars" => actor.has("leave.policy.manage"),
            _ => actor.has("people.manage") && actor.has("organization.manage"),
        })
        .collect()
}

/// Retained `peopleHrTopics`, in retained order.
pub const PEOPLE_HR_TOPICS: [&str; 6] = [
    "levels",
    "leave",
    "calendars",
    "pay-groups",
    "templates",
    "lifecycle",
];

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
        .filter(|value| value.is_some())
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
        return if (1..=180).contains(&engagement.len()) {
            Ok(HrQuery::Engagement(engagement.clone()))
        } else {
            Err(invalid_hr_setting())
        };
    }
    if let Some(position) = position {
        return if (1..=180).contains(&position.len()) {
            Ok(HrQuery::Position(position.clone()))
        } else {
            Err(invalid_hr_setting())
        };
    }
    if let Some(impact) = impact {
        if !(1..=18099).contains(&impact.len()) {
            return Err(invalid_hr_setting());
        }
        let ids: Vec<String> = impact.split(',').map(str::to_owned).collect();
        if ids.is_empty() || ids.len() > 100 || ids.iter().any(|id| !(1..=180).contains(&id.len()))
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

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(permissions: &[&str], branch: Option<&str>, department: Option<&str>) -> HrActor {
        HrActor {
            company_id: "acme-co".into(),
            user_id: "u-1".into(),
            assignment_id: "a-1".into(),
            permissions: permissions.iter().map(|p| (*p).to_owned()).collect(),
            branch_id: branch.map(str::to_owned),
            department_id: department.map(str::to_owned),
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
        assert_eq!(
            visible_topics(&actor(&["people.manage"], None, None)),
            Vec::<&str>::new()
        );
    }

    fn query(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_owned(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn topics_match_the_retained_list() {
        assert_eq!(
            PEOPLE_HR_TOPICS,
            [
                "levels",
                "leave",
                "calendars",
                "pay-groups",
                "templates",
                "lifecycle"
            ]
        );
    }

    #[test]
    fn branches_match_the_retained_route() {
        assert_eq!(parse_query(&query(&[])).unwrap(), HrQuery::Topics);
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
        // Unknown keys are stripped, as zod strips them.
        assert_eq!(
            parse_query(&query(&[("other", "x")])).unwrap(),
            HrQuery::Topics
        );
    }

    #[test]
    fn invalid_branches_match_the_retained_route() {
        for pairs in [
            vec![("topic", "bogus")],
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
}
