use serde_json::Value;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LifecycleDefinition {
    pub position_id: Option<String>,
    pub manager_person_id: Option<String>,
    pub accept_recommended_pay: bool,
    pub accept_recommended_leave: bool,
    pub timezone: String,
    pub reason: String,
    pub last_working_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LifecycleCase {
    pub id: String,
    pub company_id: String,
    pub person_id: String,
    pub engagement_id: String,
    pub kind: String,
    pub workflow: Option<String>,
    pub version: i64,
    pub effective_at: i64,
    pub created_by: String,
    pub authorizing_assignment_id: Option<String>,
    pub definition: LifecycleDefinition,
    pub review_snapshot: Option<Value>,
}

impl LifecycleCase {
    pub fn outgoing(&self) -> bool {
        self.kind == "offboarding" || self.kind == "suspend"
    }

    pub fn placement(&self) -> bool {
        self.workflow.as_deref() == Some("placement")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LifecycleEngagement {
    pub status: String,
    pub version: i64,
    pub position_id: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub level_id: Option<String>,
    pub manager_person_id: Option<String>,
    pub currency: String,
    pub job_title: Option<String>,
    pub start_date: Option<String>,
    pub end_date: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LifecyclePosition {
    pub id: String,
    pub is_ceo: bool,
    pub level_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub title: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LifecyclePay {
    pub pay_group_id: String,
    pub currency: String,
    pub monthly_amount_minor: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LifecyclePolicy {
    pub policy_version_id: String,
    pub effective_from: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LifecyclePriorPolicy {
    pub id: String,
    pub effective_from: String,
    pub effective_to: Option<String>,
    pub policy_key: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlacementSnapshot {
    pub level_id: Option<String>,
    pub position_branch: Option<String>,
    pub position_department: Option<String>,
}

pub fn placement_snapshot(review_snapshot: Option<&Value>) -> Option<PlacementSnapshot> {
    let snapshot = review_snapshot?;
    let object = snapshot.as_object()?;
    Some(PlacementSnapshot {
        level_id: text_field(object.get("levelId")),
        position_branch: text_field(object.get("positionBranch")),
        position_department: text_field(object.get("positionDepartment")),
    })
}

pub fn placement_engagement_changed(
    engagement: &LifecycleEngagement,
    review_snapshot: Option<&Value>,
) -> bool {
    let captured = review_snapshot
        .and_then(|snapshot| snapshot.as_object())
        .and_then(|snapshot| snapshot.get("engagementPlacement"));
    let Some(captured) = captured.and_then(Value::as_object) else {
        let captured_version = review_snapshot
            .and_then(|snapshot| snapshot.as_object())
            .and_then(|snapshot| snapshot.get("engagementVersion"))
            .and_then(Value::as_i64);
        return Some(engagement.version) != captured_version;
    };
    const FIELDS: [&str; 9] = [
        "position_id",
        "branch_id",
        "department_id",
        "level_id",
        "manager_person_id",
        "job_title",
        "status",
        "start_date",
        "end_date",
    ];
    if !FIELDS.iter().all(|field| captured.contains_key(*field)) {
        let captured_version = review_snapshot
            .and_then(|snapshot| snapshot.as_object())
            .and_then(|snapshot| snapshot.get("engagementVersion"))
            .and_then(Value::as_i64);
        return Some(engagement.version) != captured_version;
    }
    FIELDS.iter().any(|field| {
        engagement_field(engagement, field) != text_field(captured.get(*field))
    })
}

fn engagement_field(engagement: &LifecycleEngagement, field: &str) -> Option<String> {
    match field {
        "position_id" => engagement.position_id.clone(),
        "branch_id" => engagement.branch_id.clone(),
        "department_id" => engagement.department_id.clone(),
        "level_id" => engagement.level_id.clone(),
        "manager_person_id" => engagement.manager_person_id.clone(),
        "job_title" => engagement.job_title.clone(),
        "status" => Some(engagement.status.clone()),
        "start_date" => engagement.start_date.clone(),
        "end_date" => engagement.end_date.clone(),
        _ => None,
    }
}

pub fn text_field(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_owned)
}

pub fn bool_field(value: Option<&Value>) -> bool {
    value.and_then(Value::as_bool).unwrap_or(false)
}

pub fn managed_policy_key(policy_key: &str) -> bool {
    policy_key == "legacy-untracked"
        || (policy_key.len() == 15
            && policy_key.starts_with("level-")
            && policy_key.ends_with("-default")
            && policy_key[6..7].chars().all(|c| ('1'..='6').contains(&c)))
}

pub fn parse_date(value: &str) -> Option<(i32, u32, u32)> {
    let mut parts = value.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some((year, month, day))
}

pub fn format_date(year: i32, month: u32, day: u32) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = ((month + 9) % 12) as i64;
    let doy = (153 * mp + 2) / 5 + day as i64 - 1;
    let doe = yoe as i64 * 365 + yoe as i64 / 4 - yoe as i64 / 100 + doy;
    era as i64 * 146097 + doe - 719468
}

pub fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = if month <= 2 { y + 1 } else { y } as i32;
    (year, month, day)
}

pub fn day_before(value: &str) -> Option<String> {
    let (year, month, day) = parse_date(value)?;
    let (y, m, d) = civil_from_days(days_from_civil(year, month, day) - 1);
    Some(format_date(y, m, d))
}

pub fn next_year_jan1(value: &str) -> Option<String> {
    let (year, _, _) = parse_date(value)?;
    Some(format_date(year + 1, 1, 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn day_before_crosses_month_and_year() {
        assert_eq!(day_before("2026-03-01").as_deref(), Some("2026-02-28"));
        assert_eq!(day_before("2027-01-01").as_deref(), Some("2026-12-31"));
        assert_eq!(day_before("2028-03-01").as_deref(), Some("2028-02-29"));
    }

    #[test]
    fn managed_keys_match_retained_pattern() {
        assert!(managed_policy_key("legacy-untracked"));
        assert!(managed_policy_key("level-3-default"));
        assert!(!managed_policy_key("level-7-default"));
        assert!(!managed_policy_key("level-3-custom"));
        assert!(!managed_policy_key("custom"));
    }

    #[test]
    fn placement_change_falls_back_to_version() {
        let engagement = LifecycleEngagement {
            status: "active".into(),
            version: 4,
            position_id: None,
            branch_id: None,
            department_id: None,
            level_id: None,
            manager_person_id: None,
            currency: "THB".into(),
            job_title: None,
            start_date: None,
            end_date: None,
        };
        assert!(placement_engagement_changed(
            &engagement,
            Some(&json!({"engagementVersion": 3}))
        ));
        assert!(!placement_engagement_changed(
            &engagement,
            Some(&json!({"engagementVersion": 4}))
        ));
    }
}
