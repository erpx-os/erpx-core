//! Pure DTOs, schema gates and decision order for the people
//! lifecycle writes `saveLifecycleSettings`, `createRehireEngagement`
//! and `cancelLifecycle` (retained application
//! `application/people-lifecycle.ts`, schemas
//! `domain/people-lifecycle.ts`). No I/O here. The larger lifecycle
//! family (preview/save case, packages, reviews, placement batch)
//! stays TS-only; see the lane report.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const OP_SETTINGS: &str = "people.lifecycle.settings";
pub const OP_REHIRE: &str = "people.lifecycle.rehire";
pub const OP_CANCEL: &str = "people.lifecycle.cancel";
pub const MAX_BODY: usize = 64 * 1024;

/// Gateway-trusted actor for the lifecycle write gates.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LifecycleActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl LifecycleActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// Parsed `lifecycleSettingsInput` (retained zod is non-strict:
/// unknown keys are stripped, as here).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettingsInput {
    pub expected_version: i64,
    pub it_assignee_id: Option<String>,
    pub onboarding_tasks: Vec<String>,
    pub offboarding_tasks: Vec<String>,
}

/// Parsed `rehireInput` (non-strict, retained parity).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RehireInput {
    pub person_id: String,
    pub engagement_id: String,
    pub position_id: String,
    pub start_date: String,
    pub reason: String,
}

/// Retained settings result under `{data}` (200): `{version}`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SettingsResult {
    pub version: i64,
}

/// Retained rehire result: `{id, personId, status}`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RehireResult {
    pub id: String,
    #[serde(rename = "personId")]
    pub person_id: String,
    pub status: String,
}

/// Retained cancel result: `{id, status}`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CancelResult {
    pub id: String,
    pub status: String,
}

/// `people_payroll_rd_lifecycle_engagement_status` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OldEngagementRow {
    pub version: i64,
    pub status: String,
    pub person_status: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub worker_type: String,
    pub employment_type: String,
    pub currency: String,
}

/// `lifecycle_read_rehire_position` projection.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PositionRow {
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub level_id: String,
    pub title: String,
}

/// `people_payroll_rd_lifecycle_case_row` projection (retained
/// `SELECT *`; only the consumed columns are projected).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CaseRow {
    pub status: String,
    pub effective_at: i64,
    pub definition: String,
}

/// Decision bundle for the rehire Pg unit.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RehirePlan {
    pub old: OldEngagementRow,
    pub position: PositionRow,
    pub result: RehireResult,
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_LIFECYCLE_WRITES_UNAVAILABLE",
        "The native People Payroll lifecycle write service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_LIFECYCLE_WRITES_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn err(status: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(status, code, message)
}

pub fn permission_required() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

/// Retained `company(actor)` gate (settings only).
pub fn company_scope_required() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "COMPANY_SCOPE_REQUIRED",
        "Choose the Company workspace to prepare shared access.",
    )
}

/// Retained gate order for settings: `authorize(organization.manage)`
/// then `company(actor)`.
pub fn require_settings(actor: &LifecycleActor) -> Result<(), BusinessError> {
    if !actor.has("organization.manage") {
        return Err(permission_required());
    }
    if actor.branch_id.is_some() || actor.department_id.is_some() {
        return Err(company_scope_required());
    }
    Ok(())
}

/// Retained gate for rehire/cancel: `authorize(people.manage)`.
pub fn require_people_manage(actor: &LifecycleActor) -> Result<(), BusinessError> {
    if !actor.has("people.manage") {
        return Err(permission_required());
    }
    Ok(())
}

/// Retained `visible(actor, row)` scope filter.
pub fn visible(
    actor: &LifecycleActor,
    branch_id: Option<&str>,
    department_id: Option<&str>,
) -> bool {
    actor
        .branch_id
        .as_ref()
        .is_none_or(|branch| branch_id == Some(branch.as_str()))
        && actor
            .department_id
            .as_ref()
            .is_none_or(|department| department_id == Some(department.as_str()))
}

pub fn valid_id(value: &str) -> bool {
    RecordId::new(value).is_ok()
        && !value.is_empty()
        && value.len() <= 200
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_' || b == b'.' || b == b':')
}

pub fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.len() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Retained commit key gate (`nativePpLedgerCommit`):
/// `/^[a-zA-Z0-9:_.-]{8,180}$/`.
pub fn valid_commit_key(key: &str) -> bool {
    (8..=180).contains(&key.len())
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
}

fn validation(message: &'static str) -> BusinessError {
    invalid("VALIDATION_FAILED", message)
}

fn int_value(value: &Value) -> Option<i64> {
    if value.is_i64() || value.is_u64() {
        value.as_i64()
    } else {
        None
    }
}

fn positive(value: &Value) -> Option<i64> {
    int_value(value).filter(|number| *number > 0)
}

fn nonnegative(value: &Value) -> Option<i64> {
    int_value(value).filter(|number| *number >= 0)
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn quoted_list(values: &[String]) -> String {
    let parts: Vec<String> = values.iter().map(|value| quoted(value)).collect();
    format!("[{}]", parts.join(","))
}

/// Strict ISO calendar date (`z.iso.date()` shape `YYYY-MM-DD`).
pub fn valid_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| bytes[range].iter().all(|b| b.is_ascii_digit());
    if !digits(0..4) || !digits(5..7) || !digits(8..10) {
        return false;
    }
    let year: i64 = value[0..4].parse().unwrap_or(0);
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    };
    day <= max_day
}

/// `posInt` body field (`{expectedVersion}`), retained zod parity.
pub fn parse_expected_version(body: &Value) -> Result<i64, BusinessError> {
    let version = body
        .as_object()
        .and_then(|object| object.get("expectedVersion"))
        .and_then(positive)
        .ok_or_else(|| validation("Choose the current lifecycle version."))?;
    Ok(version)
}

fn settings_validation() -> BusinessError {
    validation("Use the exact lifecycle settings fields with valid values.")
}

fn task_list(value: &Value) -> Option<Vec<String>> {
    let items = value.as_array()?;
    if items.len() > 30 {
        return None;
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let text = item.as_str()?;
        if !(2..=300).contains(&text.chars().count()) {
            return None;
        }
        out.push(text.to_owned());
    }
    Some(out)
}

/// `lifecycleSettingsInput` parse (non-strict, retained parity:
/// unknown keys are stripped before fingerprint and storage).
pub fn parse_settings(body: &Value) -> Result<SettingsInput, BusinessError> {
    let object = body.as_object().ok_or_else(settings_validation)?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(nonnegative)
        .ok_or_else(settings_validation)?;
    let it_assignee_id = match object.get("itAssigneeId") {
        Some(Value::Null) => None,
        Some(value) => {
            let raw = value
                .as_str()
                .filter(|raw| !raw.is_empty())
                .ok_or_else(settings_validation)?;
            Some(raw.to_owned())
        }
        None => return Err(settings_validation()),
    };
    let onboarding_tasks = object
        .get("onboardingTasks")
        .and_then(task_list)
        .ok_or_else(settings_validation)?;
    let offboarding_tasks = object
        .get("offboardingTasks")
        .and_then(task_list)
        .ok_or_else(settings_validation)?;
    Ok(SettingsInput {
        expected_version,
        it_assignee_id,
        onboarding_tasks,
        offboarding_tasks,
    })
}

/// Parsed settings in schema order (retained fingerprint and the
/// stored `definition` bind both consume this, never raw key order).
pub fn settings_input_json(input: &SettingsInput) -> String {
    let assignee = match &input.it_assignee_id {
        Some(value) => quoted(value),
        None => "null".to_owned(),
    };
    format!(
        "{{\"expectedVersion\":{},\"itAssigneeId\":{},\"onboardingTasks\":{},\"offboardingTasks\":{}}}",
        input.expected_version,
        assignee,
        quoted_list(&input.onboarding_tasks),
        quoted_list(&input.offboarding_tasks),
    )
}

fn rehire_validation() -> BusinessError {
    validation("Use the exact rehire fields with valid values.")
}

/// `rehireInput` parse (non-strict, retained parity).
pub fn parse_rehire(body: &Value) -> Result<RehireInput, BusinessError> {
    let object = body.as_object().ok_or_else(rehire_validation)?;
    let required = |key: &str| -> Result<String, BusinessError> {
        object
            .get(key)
            .and_then(Value::as_str)
            .filter(|value| valid_id(value))
            .map(ToOwned::to_owned)
            .ok_or_else(rehire_validation)
    };
    let start_date = object
        .get("startDate")
        .and_then(Value::as_str)
        .filter(|value| valid_iso_date(value))
        .ok_or_else(rehire_validation)?
        .to_owned();
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .filter(|value| (3..=1000).contains(&value.chars().count()))
        .ok_or_else(rehire_validation)?
        .to_owned();
    Ok(RehireInput {
        person_id: required("personId")?,
        engagement_id: required("engagementId")?,
        position_id: required("positionId")?,
        start_date,
        reason,
    })
}

/// Parsed rehire input in schema order.
pub fn rehire_input_json(input: &RehireInput) -> String {
    format!(
        "{{\"personId\":{},\"engagementId\":{},\"positionId\":{},\"startDate\":{},\"reason\":{}}}",
        quoted(&input.person_id),
        quoted(&input.engagement_id),
        quoted(&input.position_id),
        quoted(&input.start_date),
        quoted(&input.reason),
    )
}

pub fn sha256_hex(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Retained workflow fingerprint (`nativePpLedgerCommit`) with the
/// thin header actor's empty role and null authority/branch/
/// department (same thin-actor class as the landed hire-consume
/// slice; a receipt written by the retained TS commit carries the
/// full WorkContext and will not replay here).
pub fn request_hash(
    actor: &LifecycleActor,
    operation: &str,
    record_id: &str,
    input_json: &str,
) -> String {
    sha256_hex(&format!(
        "{{\"actor\":{},\"assignment\":{},\"role\":\"\",\"authority\":null,\"company\":{},\"branch\":null,\"department\":null,\"operation\":{},\"recordId\":{},\"input\":{}}}",
        quoted(&actor.user_id),
        quoted(&actor.assignment_id),
        quoted(&actor.company_id),
        quoted(operation),
        quoted(record_id),
        input_json,
    ))
}

/// `personId`/`engagementId` from a stored case `definition`
/// (`LifecycleInput` JSON); `None` when either is absent/invalid.
pub fn definition_person_engagement(definition: &str) -> Option<(String, String)> {
    let value: Value = serde_json::from_str(definition).ok()?;
    let person = value.get("personId")?.as_str()?.to_owned();
    let engagement = value.get("engagementId")?.as_str()?.to_owned();
    if person.is_empty() || engagement.is_empty() {
        return None;
    }
    Some((person, engagement))
}

/// Retained `createRehireEngagement` checks in order (previous
/// engagement, ended/archived, position).
pub fn evaluate_rehire(
    actor: &LifecycleActor,
    input: &RehireInput,
    old: Option<OldEngagementRow>,
    position: Option<PositionRow>,
    key: &str,
) -> Result<RehirePlan, BusinessError> {
    let old = old
        .filter(|old| {
            visible(
                actor,
                old.branch_id.as_deref(),
                old.department_id.as_deref(),
            )
        })
        .ok_or_else(|| {
            err(
                FailureKind::NotFound,
                "ENGAGEMENT_NOT_FOUND",
                "Choose the previous engagement in your workspace.",
            )
        })?;
    if old.status != "ended" || old.person_status == "archived" {
        return Err(err(
            FailureKind::Conflict,
            "PEOPLE_CHANGED",
            "End the previous engagement and restore an archived profile before rehiring.",
        ));
    }
    let position = position
        .filter(|position| {
            visible(
                actor,
                position.branch_id.as_deref().or(old.branch_id.as_deref()),
                position
                    .department_id
                    .as_deref()
                    .or(old.department_id.as_deref()),
            )
        })
        .ok_or_else(|| {
            err(
                FailureKind::InvalidInput,
                "POSITION_REQUIRED",
                "Choose a position in your workspace.",
            )
        })?;
    Ok(RehirePlan {
        old,
        position,
        result: RehireResult {
            id: format!("eng-rehire-{key}"),
            person_id: input.person_id.clone(),
            status: "onboarding".to_owned(),
        },
    })
}

/// Retained `cancelLifecycle` checks in order (case, engagement
/// visibility, already-effective). `engagement` is the
/// `(branch_id, department_id)` scope row for the definition's
/// engagement, `None` when it does not resolve.
pub fn evaluate_cancel(
    actor: &LifecycleActor,
    case_id: &str,
    case: Option<CaseRow>,
    engagement: Option<(Option<String>, Option<String>)>,
    now_ms: i64,
) -> Result<CancelResult, BusinessError> {
    let case = case.ok_or_else(|| {
        err(
            FailureKind::NotFound,
            "CASE_NOT_FOUND",
            "Lifecycle case not found.",
        )
    })?;
    let in_workspace = engagement.is_some_and(|(branch, department)| {
        visible(actor, branch.as_deref(), department.as_deref())
    });
    if !in_workspace {
        return Err(err(
            FailureKind::NotFound,
            "ENGAGEMENT_NOT_FOUND",
            "Choose an engagement in your workspace.",
        ));
    }
    if case.status == "completed"
        || case.status == "cancelled"
        || (case.status == "scheduled" && case.effective_at <= now_ms)
    {
        return Err(err(
            FailureKind::Conflict,
            "ALREADY_EFFECTIVE",
            "This change has taken effect. Request new access to restore it.",
        ));
    }
    Ok(CancelResult {
        id: case_id.to_owned(),
        status: "cancelled".to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor() -> LifecycleActor {
        LifecycleActor {
            company_id: "acme-co".into(),
            user_id: "user-1".into(),
            assignment_id: "asg-1".into(),
            permissions: vec!["people.manage".into(), "organization.manage".into()],
            ..Default::default()
        }
    }

    #[test]
    fn gates_follow_retained_order() {
        assert!(require_settings(&actor()).is_ok());
        let scoped = LifecycleActor {
            branch_id: Some("br-1".into()),
            ..actor()
        };
        assert_eq!(
            require_settings(&scoped).unwrap_err().code,
            "COMPANY_SCOPE_REQUIRED"
        );
        let bare = LifecycleActor {
            permissions: vec![],
            ..actor()
        };
        assert_eq!(
            require_settings(&bare).unwrap_err().code,
            "PERMISSION_REQUIRED"
        );
        assert_eq!(
            require_people_manage(&bare).unwrap_err().code,
            "PERMISSION_REQUIRED"
        );
    }

    #[test]
    fn settings_parse_strips_unknown_keys_and_bounds_tasks() {
        let body = serde_json::json!({
            "expectedVersion": 0, "itAssigneeId": null,
            "onboardingTasks": ["ab"], "offboardingTasks": [], "extra": 1
        });
        let parsed = parse_settings(&body).unwrap();
        assert_eq!(
            settings_input_json(&parsed),
            "{\"expectedVersion\":0,\"itAssigneeId\":null,\"onboardingTasks\":[\"ab\"],\"offboardingTasks\":[]}"
        );
        let short = serde_json::json!({
            "expectedVersion": 0, "itAssigneeId": null,
            "onboardingTasks": ["a"], "offboardingTasks": []
        });
        assert!(parse_settings(&short).is_err());
        let missing_assignee = serde_json::json!({
            "expectedVersion": 0, "onboardingTasks": [], "offboardingTasks": []
        });
        assert!(parse_settings(&missing_assignee).is_err());
    }

    #[test]
    fn rehire_parse_and_iso_dates() {
        let body = serde_json::json!({
            "personId": "p-1", "engagementId": "e-1", "positionId": "pos-1",
            "startDate": "2024-02-29", "reason": "Returning engineer"
        });
        assert!(parse_rehire(&body).is_ok());
        assert!(valid_iso_date("2024-02-29"));
        assert!(!valid_iso_date("2023-02-29"));
        assert!(!valid_iso_date("2026-13-01"));
        assert!(!valid_iso_date("2026-1-01"));
        let bad = serde_json::json!({
            "personId": "p-1", "engagementId": "e-1", "positionId": "pos-1",
            "startDate": "2023-02-29", "reason": "Returning engineer"
        });
        assert!(parse_rehire(&bad).is_err());
    }

    #[test]
    fn evaluate_rehire_and_cancel_match_retained_codes() {
        let input = RehireInput {
            person_id: "p-1".into(),
            engagement_id: "e-1".into(),
            position_id: "pos-1".into(),
            start_date: "2026-03-01".into(),
            reason: "Returning".into(),
        };
        let old = OldEngagementRow {
            version: 4,
            status: "ended".into(),
            person_status: "suspended".into(),
            branch_id: Some("br-1".into()),
            department_id: None,
            worker_type: "employee".into(),
            employment_type: "salaried".into(),
            currency: "THB".into(),
        };
        let position = PositionRow {
            branch_id: None,
            department_id: None,
            level_id: "lv-1".into(),
            title: "Engineer".into(),
        };
        let plan = evaluate_rehire(
            &actor(),
            &input,
            Some(old.clone()),
            Some(position.clone()),
            "key-0001",
        )
        .unwrap();
        assert_eq!(plan.result.id, "eng-rehire-key-0001");
        let active = OldEngagementRow {
            status: "active".into(),
            ..old.clone()
        };
        assert_eq!(
            evaluate_rehire(&actor(), &input, Some(active), Some(position.clone()), "k")
                .unwrap_err()
                .code,
            "PEOPLE_CHANGED"
        );
        assert_eq!(
            evaluate_rehire(&actor(), &input, None, Some(position), "k")
                .unwrap_err()
                .code,
            "ENGAGEMENT_NOT_FOUND"
        );

        let case = CaseRow {
            status: "scheduled".into(),
            effective_at: 5000,
            definition: "{\"personId\":\"p-1\",\"engagementId\":\"e-1\"}".into(),
        };
        assert_eq!(
            definition_person_engagement(&case.definition),
            Some(("p-1".into(), "e-1".into()))
        );
        assert_eq!(
            evaluate_cancel(
                &actor(),
                "case-1",
                Some(case.clone()),
                Some((None, None)),
                6000
            )
            .unwrap_err()
            .code,
            "ALREADY_EFFECTIVE"
        );
        assert!(
            evaluate_cancel(
                &actor(),
                "case-1",
                Some(case.clone()),
                Some((None, None)),
                4000
            )
            .is_ok()
        );
        assert_eq!(
            evaluate_cancel(&actor(), "case-1", Some(case), None, 4000)
                .unwrap_err()
                .code,
            "ENGAGEMENT_NOT_FOUND"
        );
        assert_eq!(
            evaluate_cancel(&actor(), "case-1", None, None, 4000)
                .unwrap_err()
                .code,
            "CASE_NOT_FOUND"
        );
    }
}
