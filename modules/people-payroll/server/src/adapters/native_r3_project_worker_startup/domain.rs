//! Pure types and bounded body rules for the native R3 project-worker
//! startup family (`.../people/project-worker-startup[...]`), minus the
//! people-options read owned by `native_r3_worker_people_options`. Gates
//! mirror the retired domain schemas exactly: `projectWorkerSelectionSchema`
//! (workspace query), `projectWorkerAccountsSchema`, the
//! `projectWorkerPrepareSchema` create/link union over
//! `projectWorkerProfileSchema`, `projectWorkerPlacementSchema` /
//! `projectWorkerPlacementSubmitSchema` (placement preview/submit over the
//! picked `lifecycleInput` fields) and `projectWorkerPlacementCancelSchema`.
//! Orchestration (Company-HR authority, purchase admission, account subject,
//! organization source, directory/lifecycle writers, replay/commit) stays
//! the retained cross-owner engine behind composition ports; the four
//! People-owned statements live in `postgres`.

use crate::adapters::native_r3_learning_worker_startup::SealedWorkAuthority;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};

pub const MAX_BODY: usize = 64 * 1024;
pub const MAX_KEY: usize = 180;
/// TS domain `id` is `z.string().min(1).max(180)`.
pub const MAX_ID: usize = 180;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkerStartupTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorkerStartupActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub permissions: Vec<String>,
    pub role: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub authority: Option<SealedWorkAuthority>,
    pub iam: Value,
    pub assignment_scope_kind: String,
    pub assignment_scope_node_id: Option<String>,
}

/// `projectWorkerSelectionSchema`: `{}`, `{accountId, personId?}` or
/// `{personId}`. Built from the strict GET query in `http`.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct WorkerStartupSelection {
    pub account_id: Option<String>,
    pub person_id: Option<String>,
}

fn obj(body: &Value) -> Option<&Map<String, Value>> {
    body.as_object()
}

fn keys(body: &Value) -> Option<Vec<&str>> {
    obj(body).map(|map| map.keys().map(String::as_str).collect())
}

fn exact_keys(body: &Value, allowed: &[&str]) -> bool {
    match keys(body) {
        Some(mut got) => {
            got.sort_unstable();
            let mut want = allowed.to_vec();
            want.sort_unstable();
            got == want
        }
        None => false,
    }
}

fn subset_keys(body: &Value, allowed: &[&str]) -> bool {
    match keys(body) {
        Some(got) => got.iter().all(|key| allowed.contains(key)),
        None => false,
    }
}

fn str_field<'a>(body: &'a Value, key: &str) -> Option<&'a str> {
    body.get(key).and_then(Value::as_str)
}

fn trimmed_len(value: &str) -> usize {
    value.trim().encode_utf16().count()
}

/// TS domain `id`: 1..=180 chars from the bounded identity charset.
pub fn valid_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_ID
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

/// TS `contextKey` / placement `token`: exactly 64 lowercase hex chars.
pub fn valid_context_key(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn positive_int(body: &Value, key: &str) -> bool {
    body.get(key).and_then(Value::as_i64).is_some_and(|v| v > 0)
}

fn zero_int(body: &Value, key: &str) -> bool {
    body.get(key)
        .and_then(Value::as_u64)
        .is_some_and(|v| v == 0)
}

fn reason_ok(body: &Value, key: &str) -> bool {
    str_field(body, key).is_some_and(|v| (3..=1000).contains(&trimmed_len(v)))
}

/// Bounded email gate for the profile schema's `z.email()` (transformed to
/// lowercase by the retained engine; equality with the account email is
/// re-checked there).
fn valid_email(value: &str) -> bool {
    let mut parts = value.split('@');
    let (local, domain) = (parts.next(), parts.next());
    if parts.next().is_some() {
        return false;
    }
    match (local, domain) {
        (Some(local), Some(domain)) => {
            !local.is_empty()
                && local.len() <= 64
                && !local.starts_with('.')
                && !local.ends_with('.')
                && !local.contains("..")
                && !domain.is_empty()
                && domain.contains('.')
                && domain.split('.').all(|label| {
                    !label.is_empty()
                        && label.len() <= 63
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                })
                && value.len() <= 254
                && !value
                    .bytes()
                    .any(|b| b.is_ascii_whitespace() || b.is_ascii_control())
        }
        _ => false,
    }
}

fn valid_iso_date(value: &str) -> bool {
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
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let max_day = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => if leap { 29 } else { 28 },
        _ => return false,
    };
    (1..=max_day).contains(&day)
}

fn short_text(body: &Value, key: &str, min: usize, max: usize, required: bool) -> bool {
    match str_field(body, key) {
        Some(value) => (min..=max).contains(&trimmed_len(value)),
        None => !required && body.get(key).is_none(),
    }
}

fn nullable_id(body: &Value, key: &str) -> bool {
    match body.get(key) {
        None | Some(Value::Null) => true,
        Some(Value::String(value)) => valid_id(value),
        Some(_) => false,
    }
}

/// `projectWorkerProfileSchema`: `directorySchema` without
/// `linkedMemberUserId`, `workerType` pinned to `employee`, recommended
/// pay/leave pinned false; strict keys.
pub fn valid_profile(input: &Value) -> bool {
    const ALLOWED: [&str; 20] = [
        "legalName",
        "preferredName",
        "email",
        "phone",
        "workEmail",
        "workPhone",
        "countryCode",
        "branchId",
        "departmentId",
        "jobTitle",
        "workerType",
        "employmentType",
        "startDate",
        "currency",
        "managerPersonId",
        "levelId",
        "positionId",
        "acceptRecommendedPay",
        "acceptRecommendedLeave",
        "reason",
    ];
    if !subset_keys(input, &ALLOWED) || input.get("linkedMemberUserId").is_some() {
        return false;
    }
    let legal_ok = short_text(input, "legalName", 2, 200, true);
    let email_ok = str_field(input, "email").is_some_and(valid_email);
    let country_ok = str_field(input, "countryCode")
        .is_some_and(|v| v.len() == 2 && v.bytes().all(|b| b.is_ascii_uppercase()));
    let branch_ok = str_field(input, "branchId").is_some_and(valid_id);
    let title_ok = short_text(input, "jobTitle", 2, 160, true);
    let worker_ok = str_field(input, "workerType").is_some_and(|v| v == "employee");
    let employment_ok = ["salaried", "daily", "hourly", "shift", "contractor"]
        .iter()
        .any(|candidate| str_field(input, "employmentType") == Some(candidate));
    let date_ok = str_field(input, "startDate").is_some_and(valid_iso_date);
    let currency_ok = ["USD", "EUR", "GBP", "THB", "SGD", "CAD"]
        .iter()
        .any(|candidate| str_field(input, "currency") == Some(candidate));
    let preferred_ok = short_text(input, "preferredName", 0, 160, false);
    let phone_ok =
        short_text(input, "phone", 0, 60, false) && short_text(input, "workPhone", 0, 60, false);
    let work_email_ok = match input.get("workEmail") {
        None => true,
        Some(Value::String(value)) => value.is_empty() || valid_email(value),
        Some(_) => false,
    };
    let accept_ok = ["acceptRecommendedPay", "acceptRecommendedLeave"]
        .iter()
        .all(|key| input.get(*key).is_none_or(|v| v.as_bool() == Some(false)));
    let reason_field_ok = match input.get("reason") {
        None => true,
        Some(_) => reason_ok(input, "reason"),
    };
    legal_ok
        && email_ok
        && country_ok
        && branch_ok
        && title_ok
        && worker_ok
        && employment_ok
        && date_ok
        && currency_ok
        && preferred_ok
        && phone_ok
        && work_email_ok
        && nullable_id(input, "departmentId")
        && nullable_id(input, "managerPersonId")
        && nullable_id(input, "levelId")
        && nullable_id(input, "positionId")
        && accept_ok
        && reason_field_ok
}

/// `projectWorkerPrepareSchema` discriminated union (strict both arms):
/// create pins `expectedVersion: 0` and carries a bounded profile; link
/// carries both positive versions, the person and a 3..=1000 reason.
pub fn valid_prepare(body: &Value) -> bool {
    match str_field(body, "mode") {
        Some("create") => {
            exact_keys(
                body,
                &[
                    "mode",
                    "accountId",
                    "expectedVersion",
                    "contextKey",
                    "input",
                ],
            ) && str_field(body, "accountId").is_some_and(valid_id)
                && zero_int(body, "expectedVersion")
                && str_field(body, "contextKey").is_some_and(valid_context_key)
                && body.get("input").is_some_and(valid_profile)
        }
        Some("link") => {
            exact_keys(
                body,
                &[
                    "mode",
                    "accountId",
                    "personId",
                    "expectedVersion",
                    "expectedEngagementVersion",
                    "contextKey",
                    "reason",
                ],
            ) && str_field(body, "accountId").is_some_and(valid_id)
                && str_field(body, "personId").is_some_and(valid_id)
                && positive_int(body, "expectedVersion")
                && positive_int(body, "expectedEngagementVersion")
                && str_field(body, "contextKey").is_some_and(valid_context_key)
                && reason_ok(body, "reason")
        }
        _ => false,
    }
}

/// `projectWorkerPlacementSchema` (preview) and its submit arm with the
/// extra `token`. `positionId` is a required id, `expectedVersion` pins 0,
/// `managerPersonId` is nullable/defaulted and `timezone` defaults in the
/// retained engine (existence is re-checked there).
pub fn valid_placement(body: &Value, submit: bool) -> bool {
    let mut allowed = vec![
        "positionId",
        "managerPersonId",
        "effectiveAt",
        "timezone",
        "reason",
        "expectedVersion",
        "contextKey",
    ];
    if submit {
        allowed.push("token");
    }
    subset_keys(body, &allowed)
        && str_field(body, "positionId").is_some_and(valid_id)
        && nullable_id(body, "managerPersonId")
        && positive_int(body, "effectiveAt")
        && zero_int(body, "expectedVersion")
        && str_field(body, "contextKey").is_some_and(valid_context_key)
        && reason_ok(body, "reason")
        && match body.get("timezone") {
            None => true,
            Some(Value::String(value)) => !value.is_empty() && value.len() <= 80,
            Some(_) => false,
        }
        && (!submit || str_field(body, "token").is_some_and(valid_context_key))
}

/// `projectWorkerPlacementCancelSchema`: one positive expected version.
pub fn valid_cancel(body: &Value) -> bool {
    exact_keys(body, &["expectedVersion"]) && positive_int(body, "expectedVersion")
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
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
        "PEOPLE_PAYROLL_WORKER_STARTUP_UNAVAILABLE",
        "The native People Payroll worker-startup service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_WORKER_STARTUP_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

/// Retained-engine conflict codes (`PROJECT_WORKER_SOURCE_CHANGED`,
/// `PROJECT_WORKER_CONTEXT_CHANGED`, `PROJECT_WORKER_ALREADY_READY`, ...).
pub fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
}

pub fn source_changed() -> BusinessError {
    conflict(
        "PROJECT_WORKER_SOURCE_CHANGED",
        "The selected Company account, worker or reviewed placement changed. Reload this worker preparation.",
    )
}

pub fn context_changed() -> BusinessError {
    conflict(
        "PROJECT_WORKER_CONTEXT_CHANGED",
        "The selected Company account or worker preparation changed. Keep the draft and review it again.",
    )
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

    fn context() -> String {
        "a".repeat(64)
    }

    fn profile() -> Value {
        json!({
            "legalName": "Ada Lovelace",
            "preferredName": "",
            "email": "ada@example.com",
            "phone": "",
            "countryCode": "TH",
            "branchId": "br-1",
            "departmentId": null,
            "jobTitle": "Engineer",
            "workerType": "employee",
            "employmentType": "salaried",
            "startDate": "2026-01-05",
            "currency": "THB",
            "managerPersonId": null,
            "levelId": null,
            "positionId": null,
            "acceptRecommendedPay": false,
            "acceptRecommendedLeave": false
        })
    }

    #[test]
    fn prepare_union_gates_match_the_schema() {
        let create = json!({
            "mode": "create", "accountId": "acct-1", "expectedVersion": 0,
            "contextKey": context(), "input": profile()
        });
        assert!(valid_prepare(&create));

        let mut bad = create.clone();
        bad["expectedVersion"] = json!(1);
        assert!(!valid_prepare(&bad));

        let mut bad = create.clone();
        bad["input"]["linkedMemberUserId"] = json!("acct-1");
        assert!(!valid_prepare(&bad));

        let mut bad = create.clone();
        bad["input"]["workerType"] = json!("contractor");
        assert!(!valid_prepare(&bad));

        let mut bad = create.clone();
        bad["input"]["acceptRecommendedPay"] = json!(true);
        assert!(!valid_prepare(&bad));

        let mut bad = create.clone();
        bad["contextKey"] = json!("xyz");
        assert!(!valid_prepare(&bad));

        let link = json!({
            "mode": "link", "accountId": "acct-1", "personId": "p-1",
            "expectedVersion": 2, "expectedEngagementVersion": 1,
            "contextKey": context(), "reason": "Link the prepared worker"
        });
        assert!(valid_prepare(&link));

        let mut bad = link.clone();
        bad["expectedEngagementVersion"] = json!(0);
        assert!(!valid_prepare(&bad));

        let mut bad = link.clone();
        bad["reason"] = json!("no");
        assert!(!valid_prepare(&bad));

        let mut bad = link.clone();
        bad["surprise"] = json!(true);
        assert!(!valid_prepare(&bad));
    }

    #[test]
    fn placement_and_cancel_gates_match_the_schemas() {
        let preview = json!({
            "positionId": "pos-1", "managerPersonId": null,
            "effectiveAt": 1798761600000_i64, "timezone": "Asia/Bangkok",
            "reason": "Project placement", "expectedVersion": 0,
            "contextKey": context()
        });
        assert!(valid_placement(&preview, false));

        let mut bad = preview.clone();
        bad["token"] = json!(context());
        assert!(!valid_placement(&bad, false));

        let mut submit = preview.clone();
        submit["token"] = json!(context());
        assert!(valid_placement(&submit, true));

        let mut bad = submit.clone();
        bad["token"] = json!("short");
        assert!(!valid_placement(&bad, true));

        let mut bad = preview.clone();
        bad["expectedVersion"] = json!(1);
        assert!(!valid_placement(&bad, false));

        let mut bad = preview.clone();
        bad["positionId"] = json!(null);
        assert!(!valid_placement(&bad, false));

        assert!(valid_cancel(&json!({"expectedVersion": 1})));
        assert!(!valid_cancel(&json!({"expectedVersion": 0})));
        assert!(!valid_cancel(&json!({"expectedVersion": 1, "extra": 2})));
        assert!(!valid_cancel(&json!({"expectedVersion": 1.5})));
    }

    #[test]
    fn ids_and_context_keys_are_bounded() {
        assert!(valid_id("person-abc-123"));
        assert!(!valid_id(""));
        assert!(!valid_id("x'; DROP TABLE hr_people --"));
        assert!(!valid_id(&"x".repeat(181)));
        assert!(valid_context_key(&context()));
        assert!(!valid_context_key(&"A".repeat(64)));
        assert!(!valid_context_key(&"a".repeat(63)));
    }

    #[test]
    fn iso_dates_reject_impossible_calendar_days() {
        assert!(valid_iso_date("2024-02-29"));
        assert!(valid_iso_date("2000-02-29"));
        assert!(valid_iso_date("2026-01-31"));
        assert!(!valid_iso_date("2023-02-29"));
        assert!(!valid_iso_date("1900-02-29"));
        assert!(!valid_iso_date("2026-02-31"));
        assert!(!valid_iso_date("2026-04-31"));
        assert!(!valid_iso_date("2026-13-01"));
        assert!(!valid_iso_date("2026-00-10"));
        assert!(!valid_iso_date("2026-01-00"));

        let mut bad = profile();
        bad["startDate"] = json!("2026-02-31");
        assert!(!valid_profile(&bad));
    }

    #[test]
    fn trimmed_lengths_count_utf16_units_not_bytes() {
        let mut thai = profile();
        thai["legalName"] = json!("\u{0e01}".repeat(150));
        assert!(valid_profile(&thai));

        let mut emoji = profile();
        emoji["legalName"] = json!("\u{1f600}".repeat(100));
        assert!(valid_profile(&emoji));
        emoji["legalName"] = json!("\u{1f600}".repeat(101));
        assert!(!valid_profile(&emoji));

        let link = |reason: String| {
            json!({
                "mode": "link", "accountId": "acct-1", "personId": "p-1",
                "expectedVersion": 2, "expectedEngagementVersion": 1,
                "contextKey": context(), "reason": reason
            })
        };
        assert!(!valid_prepare(&link("\u{0e01}\u{0e01}".to_string())));
        assert!(valid_prepare(&link("\u{0e01}".repeat(3))));
    }

    #[test]
    fn emails_reject_empty_labels_and_edge_dots() {
        assert!(valid_email("ada@example.com"));
        assert!(!valid_email("ada@example..com"));
        assert!(!valid_email(".ada@example.com"));
        assert!(!valid_email("ada.@example.com"));
        assert!(!valid_email("a..da@example.com"));
        assert!(!valid_email("ada@-example.com"));
        assert!(!valid_email("ada@example-.com"));
        assert!(!valid_email(&format!("ada@{}.com", "a".repeat(64))));
        assert!(valid_email(&format!("ada@{}.com", "a".repeat(63))));
    }
}
