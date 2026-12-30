use std::collections::BTreeMap;
use std::fmt;

use erpx_client::wire::command_key;
use serde_json::Value;

pub const PLAN_IDS: [&str; 3] = ["infrastructure", "standard", "priority"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CatalogError {
    Invalid(String),
    Conflict(String),
    Unavailable(String),
    Forbidden,
    NotFound,
}

impl fmt::Display for CatalogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Invalid(message) | Self::Conflict(message) | Self::Unavailable(message) => {
                write!(f, "{message}")
            }
            Self::Forbidden => write!(f, "The signed-in account cannot manage catalog plans."),
            Self::NotFound => write!(f, "The billing workspace was not found."),
        }
    }
}

impl std::error::Error for CatalogError {}

pub fn retryable(error: &CatalogError) -> bool {
    matches!(error, CatalogError::Unavailable(_))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogPlan {
    pub id: String,
    pub revision: i64,
    pub name: String,
    pub support_satang: i64,
    pub effective_month: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogWorkspace {
    pub plans: Vec<CatalogPlan>,
    pub account_version: Option<i64>,
    pub can_manage: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviseInput {
    pub expected_version: i64,
    pub reason: String,
    pub plan_id: String,
    pub support_satang: i64,
    pub plan_revision: i64,
}

pub fn latest_plans(plans: &[CatalogPlan]) -> Vec<CatalogPlan> {
    let mut latest: BTreeMap<String, CatalogPlan> = BTreeMap::new();
    for plan in plans {
        let entry = latest.entry(plan.id.clone());
        match entry {
            std::collections::btree_map::Entry::Vacant(slot) => {
                slot.insert(plan.clone());
            }
            std::collections::btree_map::Entry::Occupied(mut slot) => {
                if plan.revision > slot.get().revision {
                    slot.insert(plan.clone());
                }
            }
        }
    }
    latest.into_values().collect()
}

pub fn latest_revision(plans: &[CatalogPlan], plan_id: &str) -> Option<i64> {
    plans
        .iter()
        .filter(|plan| plan.id == plan_id)
        .map(|plan| plan.revision)
        .max()
}

fn js_trim(value: &str) -> &str {
    value.trim_matches(|character: char| {
        matches!(character, '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}' | '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' | '\u{205f}' | '\u{3000}' | '\u{feff}')
    })
}

pub fn revise_error(input: &ReviseInput) -> Option<CatalogError> {
    let invalid = |message: &str| Some(CatalogError::Invalid(message.to_owned()));
    if input.expected_version < 0 {
        return invalid("Refresh the billing workspace, then try again.");
    }
    let reason = js_trim(&input.reason);
    if reason.chars().count() < 3 || reason.chars().count() > 1000 {
        return invalid("Enter a reason with at least 3 characters before saving.");
    }
    if reason
        .chars()
        .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
    {
        return invalid("Enter a reason with at least 3 characters before saving.");
    }
    if !PLAN_IDS.contains(&input.plan_id.as_str()) {
        return invalid("Choose the plan and new Support price.");
    }
    if !(0..=100_000_000).contains(&input.support_satang) {
        return invalid("Enter a Support price between 0 and 100000000 satang.");
    }
    if input.plan_id == "infrastructure" && input.support_satang != 0 {
        return Some(CatalogError::Conflict(
            "Infrastructure Only must have zero Support.".to_owned(),
        ));
    }
    if input.plan_revision < 1 {
        return invalid("Refresh the catalog plans, then review the latest price.");
    }
    None
}

pub fn revise_body(input: &ReviseInput) -> Result<String, CatalogError> {
    if let Some(error) = revise_error(input) {
        return Err(error);
    }
    Ok(serde_json::json!({
        "version": input.expected_version,
        "reason": js_trim(&input.reason),
        "planId": input.plan_id,
        "supportSatang": input.support_satang,
        "planRevision": input.plan_revision,
    })
    .to_string())
}

pub fn revise_key(input: &ReviseInput) -> String {
    command_key(
        "commercial-catalog-plan-revise",
        &[
            input.plan_id.as_str(),
            &input.plan_revision.to_string(),
            &input.support_satang.to_string(),
            &input.expected_version.to_string(),
            js_trim(&input.reason),
        ],
    )
}

pub(crate) fn malformed() -> CatalogError {
    CatalogError::Unavailable("malformed billing workspace".into())
}

fn text_of(row: &Value, field: &str, max: usize) -> Option<String> {
    let value = row.get(field)?.as_str()?;
    if value.is_empty() || value.chars().count() > max || value.chars().any(char::is_control) {
        return None;
    }
    Some(value.to_owned())
}

fn int_of(row: &Value, field: &str) -> Option<i64> {
    row.get(field)?.as_i64()
}

fn month_ok(value: &str) -> bool {
    let chars: Vec<char> = value.chars().collect();
    chars.len() == 7
        && chars[4] == '-'
        && (chars[0] != '0'
            && chars
                .iter()
                .enumerate()
                .all(|(index, ch)| index == 4 || ch.is_ascii_digit()))
        && (1..=12).contains(&{
            let month = (chars[5] as i64 - '0' as i64) * 10 + (chars[6] as i64 - '0' as i64);
            month
        })
}

fn plan_of(row: &Value) -> Option<CatalogPlan> {
    let id = text_of(row, "id", 32)?;
    if !PLAN_IDS.contains(&id.as_str()) {
        return None;
    }
    let support_satang = int_of(row, "support_satang")?;
    if !(0..=100_000_000).contains(&support_satang) {
        return None;
    }
    let effective_month = text_of(row, "effective_month", 7)?;
    if !month_ok(&effective_month) {
        return None;
    }
    let revision = int_of(row, "revision")?;
    if revision < 1 {
        return None;
    }
    Some(CatalogPlan {
        id,
        revision,
        name: text_of(row, "name", 160)?,
        support_satang,
        effective_month,
    })
}

pub fn parse_workspace(body: &str) -> Result<CatalogWorkspace, CatalogError> {
    let root: Value = serde_json::from_str(body).map_err(|_| malformed())?;
    let data = root.get("data").ok_or_else(malformed)?;
    if data.get("sandbox").and_then(Value::as_bool) != Some(true) {
        return Err(malformed());
    }
    let context = root.get("context");
    let can_manage = context
        .and_then(|row| row.get("platform"))
        .and_then(Value::as_bool)
        == Some(true)
        && context
            .and_then(|row| row.get("role"))
            .and_then(Value::as_str)
            == Some("platform_admin");
    let account_version = match data.get("account") {
        Some(Value::Null) | None => None,
        Some(row) => {
            let version = int_of(row, "version").filter(|value| *value >= 0);
            Some(version.ok_or_else(malformed)?)
        }
    };
    let raw_plans = data
        .get("plans")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?;
    if raw_plans.len() > 500 {
        return Err(malformed());
    }
    let mut plans = Vec::with_capacity(raw_plans.len());
    for row in raw_plans {
        plans.push(plan_of(row).ok_or_else(malformed)?);
    }
    Ok(CatalogWorkspace {
        plans,
        account_version,
        can_manage,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_client::wire::valid_command_key;

    fn workspace_body() -> String {
        serde_json::json!({
                "data": {
                    "sandbox": true,
                    "account": {"version": 3},
                    "plans": [
                        {"id": "priority", "revision": 1, "name": "Priority", "support_satang": 150000, "effective_month": "2026-01"},
                        {"id": "priority", "revision": 2, "name": "Priority", "support_satang": 180000, "effective_month": "2026-02"},
                        {"id": "infrastructure", "revision": 1, "name": "Infrastructure Only", "support_satang": 0, "effective_month": "2026-01"}
                    ]
                },
                "context": {"platform": true, "role": "platform_admin", "holdingId": "h1"}
            })
            .to_string()
    }

    fn input() -> ReviseInput {
        ReviseInput {
            expected_version: 3,
            reason: "Independent reviewed plan revision".to_owned(),
            plan_id: "priority".to_owned(),
            support_satang: 180_000,
            plan_revision: 1,
        }
    }

    fn plan(id: &str, revision: i64, support_satang: i64) -> CatalogPlan {
        CatalogPlan {
            id: id.to_owned(),
            revision,
            name: id.to_owned(),
            support_satang,
            effective_month: "2026-01".to_owned(),
        }
    }

    #[test]
    fn revise_body_matches_native_contract() {
        let body: Value = serde_json::from_str(&revise_body(&input()).unwrap()).unwrap();
        assert_eq!(body["version"], 3);
        assert_eq!(body["planId"], "priority");
        assert_eq!(body["supportSatang"], 180_000);
        assert_eq!(body["planRevision"], 1);
    }

    #[test]
    fn revise_rejects_infrastructure_support_and_short_reason() {
        let mut bad = input();
        bad.plan_id = "infrastructure".into();
        bad.support_satang = 100;
        assert!(matches!(revise_body(&bad), Err(CatalogError::Conflict(_))));
        let mut short = input();
        short.reason = "no".into();
        assert!(matches!(revise_body(&short), Err(CatalogError::Invalid(_))));
        let mut stale = input();
        stale.plan_revision = 0;
        assert!(matches!(revise_body(&stale), Err(CatalogError::Invalid(_))));
    }

    #[test]
    fn revise_reason_matches_server_trim_and_controls() {
        let mut bom_short = input();
        bom_short.reason = "\u{feff}ab".into();
        assert!(matches!(
            revise_body(&bom_short),
            Err(CatalogError::Invalid(_))
        ));
        let mut bom_limit = input();
        bom_limit.reason = format!("\u{feff}{}", "a".repeat(1000));
        assert!(revise_body(&bom_limit).is_ok());
        let mut carriage = input();
        carriage.reason = "abc\rdef".into();
        assert!(revise_body(&carriage).is_ok());
    }

    #[test]
    fn revise_key_is_deterministic_and_valid() {
        let first = revise_key(&input());
        assert_eq!(first, revise_key(&input()));
        assert!(valid_command_key(&first));
    }

    #[test]
    fn latest_plans_keep_highest_revision_per_plan() {
        let plans = vec![
            plan("priority", 1, 150_000),
            plan("priority", 2, 180_000),
            plan("standard", 1, 90_000),
        ];
        let latest = latest_plans(&plans);
        assert_eq!(latest.len(), 2);
        assert_eq!(latest_revision(&plans, "priority"), Some(2));
        assert_eq!(latest_revision(&plans, "missing"), None);
    }

    #[test]
    fn parse_workspace_reads_plans_version_and_manage_flag() {
        let workspace = parse_workspace(&workspace_body()).unwrap();
        assert!(workspace.can_manage);
        assert_eq!(workspace.account_version, Some(3));
        assert_eq!(workspace.plans.len(), 3);
        assert_eq!(latest_revision(&workspace.plans, "priority"), Some(2));
    }

    #[test]
    fn parse_workspace_account_null_is_readable_without_version() {
        let body = workspace_body().replace("{\"version\":3}", "null");
        let workspace = parse_workspace(&body).unwrap();
        assert!(workspace.can_manage);
        assert_eq!(workspace.account_version, None);
        assert_eq!(workspace.plans.len(), 3);
        let missing_version = workspace_body().replace("{\"version\":3}", "{}");
        assert!(matches!(
            parse_workspace(&missing_version),
            Err(CatalogError::Unavailable(_))
        ));
    }
}
