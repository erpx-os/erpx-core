//! Pure DTOs, schema gates and decision order for the people
//! time-entry writes `createTimeEntry`, `updateTimeEntry`,
//! `rejectTimeEntry` and `approveTimeEntry` (retained application
//! `application/people-payroll.ts`, schemas
//! `domain/people-payroll.ts`). No I/O here.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde_json::Value;
use sha2::{Digest, Sha256};

pub const OP_CREATE: &str = "people.time.submit";
pub const OP_UPDATE: &str = "people.time.update";
pub const OP_REJECT: &str = "people.time.reject";
pub const OP_APPROVE: &str = "people.time.approve";
pub const MAX_BODY: usize = 64 * 1024;

/// Gateway-trusted actor for the time-entry gates.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TimeActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

impl TimeActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

/// Parsed `timeEntrySchema` (retained zod is non-strict: unknown
/// keys are stripped, as here).
#[derive(Clone, Debug, PartialEq)]
pub struct CreateInput {
    pub engagement_id: String,
    pub work_date: String,
    pub regular_hours: f64,
    pub overtime_hours: f64,
    pub note: String,
}

/// Parsed `timeEntryUpdateSchema` (non-strict, retained parity).
#[derive(Clone, Debug, PartialEq)]
pub struct UpdateInput {
    pub work_date: String,
    pub regular_hours: f64,
    pub overtime_hours: f64,
    pub note: String,
    pub expected_version: i64,
    pub attachment_set_ids: Vec<String>,
}

/// Parsed `timeEntryReviewSchema` (reject; reason is trimmed).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ReviewInput {
    pub expected_version: i64,
    pub reason: String,
}

/// Retained time-entry result under `{data}`:
/// `{id, status, version}`.
#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TimeResult {
    pub id: String,
    pub status: String,
    pub version: i64,
}

/// `people_payroll_rd_payroll_active_engagement_user_scoped`
/// projection (`SELECT e.*,p.user_id`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EngagementRow {
    pub version: i64,
    pub user_id: Option<String>,
    pub start_date: String,
    pub end_date: Option<String>,
}

/// `people_payroll_rd_payroll_time_entry_scoped` projection
/// (`SELECT t.*,e.start_date,e.end_date`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct EntryRow {
    pub status: String,
    pub start_date: String,
    pub end_date: Option<String>,
}

/// Files attachment binding staged around the update write
/// (guards before, steps after, as in the retained commit).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AttachmentBinding {
    pub guards: Vec<Stmt>,
    pub steps: Vec<Stmt>,
}

/// One composition-staged statement (files attachment binding).
#[derive(Clone, Debug, PartialEq)]
pub struct Stmt {
    pub sql: String,
    pub binds: Vec<Bind>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Bind {
    Text(String),
    OptText(Option<String>),
    I64(i64),
    F64(f64),
    Bool(bool),
    Null,
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_TIME_ENTRIES_UNAVAILABLE",
        "The native People Payroll time-entry service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_TIME_ENTRIES_CONFIG_INVALID",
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

/// Retained gate for reject/approve: `authorize(people.time.manage)`.
pub fn require_time_manage(actor: &TimeActor) -> Result<(), BusinessError> {
    if !actor.has("people.time.manage") {
        return Err(permission_required());
    }
    Ok(())
}

/// Retained `canManagePeople(actor)` (`people.manage`).
pub fn can_manage_people(actor: &TimeActor) -> bool {
    actor.has("people.manage")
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

/// Strict ISO calendar date (`z.string().date()` shape).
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

fn positive(value: &Value) -> Option<i64> {
    let number = if value.is_i64() || value.is_u64() {
        value.as_i64()?
    } else {
        return None;
    };
    (number > 0).then_some(number)
}

fn hours(value: &Value) -> Option<f64> {
    let number = value.as_f64()?;
    (number.is_finite() && (0.0..=24.0).contains(&number)).then_some(number)
}

fn quoted(value: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "\"\"".to_owned())
}

fn quoted_list(values: &[String]) -> String {
    let parts: Vec<String> = values.iter().map(|value| quoted(value)).collect();
    format!("[{}]", parts.join(","))
}

/// JS `JSON.stringify` number rendering for fingerprints.
pub fn js_number(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 && value.abs() < 9_007_199_254_740_992.0 {
        format!("{}", value as i64)
    } else {
        serde_json::to_string(&value).unwrap_or_else(|_| "0".to_owned())
    }
}

fn work_fields(
    object: &serde_json::Map<String, Value>,
    message: &'static str,
) -> Result<(String, f64, f64, String), BusinessError> {
    let work_date = object
        .get("workDate")
        .and_then(Value::as_str)
        .filter(|raw| valid_iso_date(raw))
        .ok_or_else(|| validation(message))?;
    let regular_hours = object
        .get("regularHours")
        .and_then(hours)
        .ok_or_else(|| validation(message))?;
    let overtime_hours = match object.get("overtimeHours") {
        None => 0.0,
        Some(value) => hours(value).ok_or_else(|| validation(message))?,
    };
    let note = match object.get("note") {
        None => String::new(),
        Some(Value::String(text)) if text.chars().count() <= 500 => text.clone(),
        _ => return Err(validation(message)),
    };
    Ok((work_date.to_owned(), regular_hours, overtime_hours, note))
}

/// `timeEntrySchema` parse (non-strict, retained parity).
pub fn parse_create(body: &Value) -> Result<CreateInput, BusinessError> {
    let message = "Use the exact time-entry fields with valid values.";
    let object = body.as_object().ok_or_else(|| validation(message))?;
    let engagement_id = object
        .get("engagementId")
        .and_then(Value::as_str)
        .filter(|raw| !raw.is_empty())
        .ok_or_else(|| validation(message))?;
    let (work_date, regular_hours, overtime_hours, note) = work_fields(object, message)?;
    Ok(CreateInput {
        engagement_id: engagement_id.to_owned(),
        work_date,
        regular_hours,
        overtime_hours,
        note,
    })
}

/// `timeEntryUpdateSchema` parse (non-strict, retained parity).
pub fn parse_update(body: &Value) -> Result<UpdateInput, BusinessError> {
    let message = "Use the exact time-entry fields with valid values.";
    let object = body.as_object().ok_or_else(|| validation(message))?;
    let (work_date, regular_hours, overtime_hours, note) = work_fields(object, message)?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(positive)
        .ok_or_else(|| validation(message))?;
    let attachment_set_ids = match object.get("attachmentSetIds") {
        None => Vec::new(),
        Some(Value::Array(items)) if items.len() <= 20 => {
            let mut ids = Vec::with_capacity(items.len());
            for item in items {
                let text = item
                    .as_str()
                    .filter(|raw| !raw.is_empty())
                    .ok_or_else(|| validation(message))?;
                ids.push(text.to_owned());
            }
            ids
        }
        _ => return Err(validation(message)),
    };
    Ok(UpdateInput {
        work_date,
        regular_hours,
        overtime_hours,
        note,
        expected_version,
        attachment_set_ids,
    })
}

/// `timeEntryReviewSchema` parse (non-strict; reason trimmed).
pub fn parse_review(body: &Value) -> Result<ReviewInput, BusinessError> {
    let message = "String must contain at least 3 character(s)";
    let object = body.as_object().ok_or_else(|| validation(message))?;
    let expected_version = object
        .get("expectedVersion")
        .and_then(positive)
        .ok_or_else(|| validation("Expected number to be a positive integer"))?;
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|raw| (3..=500).contains(&raw.chars().count()))
        .ok_or_else(|| validation(message))?;
    Ok(ReviewInput {
        expected_version,
        reason: reason.to_owned(),
    })
}

/// Approve body `{expectedVersion}` (handler inline schema).
pub fn parse_expected_version(body: &Value) -> Result<i64, BusinessError> {
    let version = body
        .as_object()
        .and_then(|object| object.get("expectedVersion"))
        .and_then(positive)
        .ok_or_else(|| validation("Expected number to be a positive integer"))?;
    Ok(version)
}

pub fn sha256_hex(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Retained commit fingerprint (`nativePpLedgerCommit` hash input,
/// gateway-header actor shape as in the lifecycle writes slice).
pub fn request_hash(
    actor: &TimeActor,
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

/// JSON fingerprint of parsed `timeEntrySchema` (zod output order).
pub fn create_input_json(input: &CreateInput) -> String {
    format!(
        "{{\"engagementId\":{},\"workDate\":{},\"regularHours\":{},\"overtimeHours\":{},\"note\":{}}}",
        quoted(&input.engagement_id),
        quoted(&input.work_date),
        js_number(input.regular_hours),
        js_number(input.overtime_hours),
        quoted(&input.note),
    )
}

/// JSON fingerprint of parsed `timeEntryUpdateSchema` (zod order:
/// base fields, then expectedVersion, then attachmentSetIds).
pub fn update_input_json(input: &UpdateInput) -> String {
    format!(
        "{{\"workDate\":{},\"regularHours\":{},\"overtimeHours\":{},\"note\":{},\"expectedVersion\":{},\"attachmentSetIds\":{}}}",
        quoted(&input.work_date),
        js_number(input.regular_hours),
        js_number(input.overtime_hours),
        quoted(&input.note),
        input.expected_version,
        quoted_list(&input.attachment_set_ids),
    )
}

/// JSON fingerprint of parsed `timeEntryReviewSchema`.
pub fn review_input_json(input: &ReviewInput) -> String {
    format!(
        "{{\"expectedVersion\":{},\"reason\":{}}}",
        input.expected_version,
        quoted(&input.reason),
    )
}

/// Retained hours gate: total in `(0, 24]`.
pub fn evaluate_hours(regular: f64, overtime: f64) -> Result<(), BusinessError> {
    let total = regular + overtime;
    if total > 24.0 || total <= 0.0 {
        return Err(err(
            FailureKind::InvalidInput,
            "INVALID_HOURS",
            "Enter a positive total of at most 24 hours per day.",
        ));
    }
    Ok(())
}

/// Retained engagement-window gate (`workDate` within
/// `[start_date, end_date]`; ISO dates compare lexicographically).
pub fn evaluate_window(
    work_date: &str,
    start_date: &str,
    end_date: Option<&str>,
) -> Result<(), BusinessError> {
    if work_date < start_date || end_date.is_some_and(|end| work_date > end) {
        return Err(err(
            FailureKind::InvalidInput,
            "DATE_OUTSIDE_ENGAGEMENT",
            "Work date must fall within the engagement.",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn create_defaults_and_strips_unknown_keys() {
        let parsed = parse_create(&json!({
            "engagementId":"eng-1","workDate":"2026-09-03","regularHours":8,"extra":true
        }))
        .unwrap();
        assert_eq!(parsed.overtime_hours, 0.0);
        assert_eq!(parsed.note, "");
        assert_eq!(
            create_input_json(&parsed),
            "{\"engagementId\":\"eng-1\",\"workDate\":\"2026-09-03\",\"regularHours\":8,\"overtimeHours\":0,\"note\":\"\"}"
        );
    }

    #[test]
    fn invalid_shapes_are_validation_failed() {
        assert_eq!(
            parse_create(&json!({"engagementId":"e","workDate":"2026-02-30","regularHours":8}))
                .unwrap_err()
                .code,
            "VALIDATION_FAILED"
        );
        assert!(
            parse_update(&json!({
                "workDate":"2026-09-03","regularHours":25,"expectedVersion":1
            }))
            .is_err()
        );
        assert!(parse_review(&json!({"expectedVersion":1,"reason":" ab "})).is_err());
        assert_eq!(
            parse_review(&json!({"expectedVersion":2,"reason":"  nope  "}))
                .unwrap()
                .reason,
            "nope"
        );
    }

    #[test]
    fn hours_and_window_gates() {
        assert_eq!(evaluate_hours(24.0, 0.0).unwrap(), ());
        assert_eq!(evaluate_hours(0.0, 0.0).unwrap_err().code, "INVALID_HOURS");
        assert_eq!(evaluate_hours(20.0, 5.0).unwrap_err().code, "INVALID_HOURS");
        assert_eq!(
            evaluate_window("2026-09-01", "2026-09-02", None)
                .unwrap_err()
                .code,
            "DATE_OUTSIDE_ENGAGEMENT"
        );
        assert!(evaluate_window("2026-09-02", "2026-09-02", Some("2026-09-02")).is_ok());
    }
}
