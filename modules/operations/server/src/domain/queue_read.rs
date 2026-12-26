//! Operations queue read facts. These projections are presentation facts only;
//! they are not a current authorization proof, source purchase or command
//! capability. Cross-owner source visibility and people labels arrive through
//! the public owner ports supplied by composition.
use crate::domain::field_exceptions::{Exception, ExceptionSummary, summarize};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};

pub use crate::domain::field_exceptions::{
    Exception as QueueException, summarize as summarize_queue,
};

pub const MAX_EXCEPTIONS: usize = 200;
pub const MAX_POLICIES: usize = 500;
pub const MAX_PEOPLE: usize = 1_000;
pub const MAX_HISTORY: usize = 500;

#[derive(Clone, Debug)]
pub struct OperationsReadActor {
    pub user_id: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub permissions: Vec<String>,
    pub modules: Vec<String>,
    /// Epoch milliseconds at which the selected work context expires.
    pub expires_at: i64,
}
impl OperationsReadActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
    pub fn can_write(&self) -> bool {
        self.has("records.write")
    }
    pub fn can_review(&self) -> bool {
        self.has("records.review")
    }
    pub fn require_read(&self, now: i64) -> Result<(), BusinessError> {
        if !self.has("records.read") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            ));
        }
        if !self.modules.iter().any(|module| module == "operations") {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "MODULE_FORBIDDEN",
                "Operations is unavailable to the selected role.",
            ));
        }
        if now >= self.expires_at {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "WORK_CONTEXT_CHANGED",
                "Your selected work context changed. Review the current workspace and role.",
            ));
        }
        Ok(())
    }
}

/// Current owner-port projection of an authorized non-Field source record.
#[derive(Clone, Debug, serde::Deserialize, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceView {
    pub kind: String,
    pub id: String,
    pub version: i64,
    pub title: String,
    pub href: String,
    pub label: String,
    pub company_id: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub status: String,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct QueuePolicyRow {
    pub id: String,
    pub company_id: String,
    pub area: String,
    pub name: String,
    pub revision: i64,
    pub source_kinds_json: String,
    pub target_minutes: i64,
    pub status: String,
    pub created_by: String,
    pub reviewed_by: Option<String>,
    pub version: i64,
    pub created_at: i64,
    pub updated_at: i64,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct OperationsEventRow {
    pub id: String,
    pub exception_id: String,
    pub version: i64,
    pub action: String,
    pub actor_id: String,
    pub reason: String,
    pub status: String,
    pub details_json: String,
    pub created_at: i64,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
pub struct PersonOption {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct ExceptionView {
    #[serde(flatten)]
    pub row: Exception,
    pub source: SourceView,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationsWorkspace {
    pub exceptions: Vec<ExceptionView>,
    pub policies: Vec<QueuePolicyRow>,
    pub people: Vec<PersonOption>,
    pub actor_id: String,
    pub can_write: bool,
    pub can_review: bool,
    pub summary: ExceptionSummary,
}

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationsDetail {
    #[serde(flatten)]
    pub workspace: OperationsWorkspace,
    pub row: ExceptionView,
    pub history: Vec<OperationsEventRow>,
}

impl OperationsWorkspace {
    pub fn value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }
}

impl OperationsDetail {
    pub fn value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct WorkspaceData {
    pub exceptions: Vec<Exception>,
    pub policies: Vec<QueuePolicyRow>,
}

pub fn validate_source(
    row: &Exception,
    source: &SourceView,
    actor: &OperationsReadActor,
) -> Result<(), BusinessError> {
    if source.kind != row.source_kind
        || source.id != row.source_id
        || source.company_id != actor.company_id
        || source.company_id != row.company_id
        || source.version < 1
        || source.title.chars().count() > 400
        || source.status.chars().count() > 200
        || source.href.chars().count() > 2_048
        || source.label.chars().count() > 600
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "OPERATIONS_SOURCE_INVALID",
            "The source record no longer matches this Operations exception.",
        ));
    }
    Ok(())
}

pub fn summary(rows: &[ExceptionView], now: i64) -> ExceptionSummary {
    let rows: Vec<Exception> = rows.iter().map(|view| view.row.clone()).collect();
    summarize(&rows, now)
}

pub fn not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "OPERATIONS_EXCEPTION_NOT_FOUND",
        "Exception or source is unavailable in this scope.",
    )
}

pub fn read_limit(message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, "OPERATIONS_READ_LIMIT", message)
}

// Field-branch read validation and merge: Rust successors of the TS
// `validFieldOperationsWorkspace` / `validFieldOperationsDetailRead`
// (`operations-work-model.ts`) and the operations route GET fallback
// merge. Composition serves the field detail through these so the TS
// route no longer merges or validates read models.

const MAX_SAFE_INT: u64 = 9_007_199_254_740_991;

fn object(value: &serde_json::Value) -> bool {
    value.is_object()
}

/// JS `Number.isSafeInteger`.
fn is_safe_int(value: &serde_json::Value) -> bool {
    let Some(number) = value.as_number() else {
        return false;
    };
    if let Some(int) = number.as_i64() {
        return int.unsigned_abs() <= MAX_SAFE_INT;
    }
    if let Some(uint) = number.as_u64() {
        return uint <= MAX_SAFE_INT;
    }
    number
        .as_f64()
        .is_some_and(|float| float.is_finite() && float.fract() == 0.0 && float.abs() <= MAX_SAFE_INT as f64)
}

/// JS `safe`: safe integer and greater than zero.
fn safe_positive(value: &serde_json::Value) -> bool {
    is_safe_int(value)
        && (value.as_i64().is_some_and(|int| int > 0) || value.as_u64().is_some_and(|uint| uint > 0))
}

/// JS row predicate: every value is null, a string, or a safe integer.
fn plain_row(value: &serde_json::Value) -> bool {
    value.as_object().is_some_and(|row| {
        row.values()
            .all(|field| field.is_null() || field.is_string() || is_safe_int(field))
    })
}

fn string_field(value: &serde_json::Value, key: &str) -> bool {
    value.get(key).is_some_and(|field| field.is_string())
}

fn nullable_string_field(value: &serde_json::Value, key: &str) -> bool {
    value
        .get(key)
        .is_some_and(|field| field.is_null() || field.is_string())
}

fn valid_field_exception(value: &serde_json::Value, company_id: &str) -> bool {
    if !object(value)
        || value.get("company_id").and_then(serde_json::Value::as_str) != Some(company_id)
        || value.get("source_kind").and_then(serde_json::Value::as_str)
            != Some("field_service_order")
        || !value.get("version").is_some_and(safe_positive)
        || !value.get("source_version").is_some_and(safe_positive)
        || !value.get("source").is_some_and(object)
    {
        return false;
    }
    if !["id", "area", "source_id", "source_reference_json", "policy_id", "policy_snapshot_json", "title", "issue", "priority", "status", "owner_id", "created_by"]
        .iter()
        .all(|key| string_field(value, key))
        || !["branch_id", "department_id", "escalation_owner_id", "resolution", "resolved_by", "reviewed_by"]
            .iter()
            .all(|key| nullable_string_field(value, key))
        || !value.get("updated_at").is_some_and(is_safe_int)
        || !value.get("due_at").is_some_and(is_safe_int)
    {
        return false;
    }
    let source = value.get("source").expect("checked object above");
    source.get("kind").and_then(serde_json::Value::as_str) == Some("field_service_order")
        && source.get("companyId").and_then(serde_json::Value::as_str) == Some(company_id)
        && source.get("id").and_then(serde_json::Value::as_str)
            == value.get("source_id").and_then(serde_json::Value::as_str)
        && source.get("version").is_some_and(safe_positive)
        && ["title", "status", "href"].iter().all(|key| string_field(source, key))
        && [source.get("branchId"), source.get("departmentId")]
            .iter()
            .all(|field| field.is_some_and(|field| field.is_null() || field.is_string()))
}

/// TS `validFieldOperationsWorkspace` verbatim.
pub fn valid_field_operations_workspace(value: &serde_json::Value, company_id: &str) -> bool {
    if !object(value)
        || !value.get("exceptions").is_some_and(|field| field.is_array())
        || !value.get("policies").is_some_and(|field| field.is_array())
        || !value.get("people").is_some_and(|field| field.is_array())
        || !string_field(value, "actorId")
        || !value.get("canWrite").is_some_and(|field| field.is_boolean())
        || !value.get("canReview").is_some_and(|field| field.is_boolean())
        || !value.get("summary").is_some_and(object)
    {
        return false;
    }
    let summary = value.get("summary").expect("checked object above");
    if !["active", "awaitingReview", "escalated", "overdue"]
        .iter()
        .all(|key| summary.get(key).is_some_and(|field| {
            is_safe_int(field)
                && field.as_f64().is_some_and(|number| number >= 0.0)
        }))
        || !summary.get("byArea").is_some_and(object)
        || !summary
            .get("byArea")
            .and_then(|field| field.as_object())
            .is_some_and(|by_area| {
                by_area.values().all(|field| {
                    is_safe_int(field) && field.as_f64().is_some_and(|number| number >= 0.0)
                })
            })
    {
        return false;
    }
    let policies = value.get("policies").and_then(|field| field.as_array()).expect("checked array above");
    if !policies.iter().all(|policy| {
        plain_row(policy)
            && policy.get("company_id").and_then(serde_json::Value::as_str) == Some(company_id)
            && policy.get("version").is_some_and(safe_positive)
            && string_field(policy, "source_kinds_json")
    }) {
        return false;
    }
    let people = value.get("people").and_then(|field| field.as_array()).expect("checked array above");
    if !people
        .iter()
        .all(|person| plain_row(person) && string_field(person, "id") && string_field(person, "name"))
    {
        return false;
    }
    value
        .get("exceptions")
        .and_then(|field| field.as_array())
        .is_some_and(|exceptions| {
            exceptions.iter().all(|exception| valid_field_exception(exception, company_id))
        })
}

/// TS `validFieldOperationsDetailRead` verbatim.
pub fn valid_field_operations_detail_read(
    value: &serde_json::Value,
    company_id: &str,
    id: &str,
) -> bool {
    if !object(value)
        || !value.get("row").is_some_and(object)
        || value
            .get("row")
            .and_then(|row| row.get("id"))
            .and_then(serde_json::Value::as_str)
            != Some(id)
        || !value.get("canWrite").is_some_and(|field| field.is_boolean())
        || !value.get("canReview").is_some_and(|field| field.is_boolean())
        || !value.get("history").is_some_and(|field| field.is_array())
    {
        return false;
    }
    let mut merged = value
        .get("row")
        .expect("checked object above")
        .as_object()
        .expect("checked object above")
        .clone();
    merged.insert(
        "source".to_owned(),
        value.get("source").cloned().unwrap_or(serde_json::Value::Null),
    );
    if !valid_field_exception(&serde_json::Value::Object(merged), company_id) {
        return false;
    }
    value
        .get("history")
        .and_then(|field| field.as_array())
        .is_some_and(|history| {
            history.iter().all(|row| {
                object(row)
                    && row.get("exception_id").and_then(serde_json::Value::as_str) == Some(id)
                    && string_field(row, "id")
                    && row.get("version").is_some_and(safe_positive)
                    && string_field(row, "action")
                    && string_field(row, "reason")
                    && plain_row(row)
            })
        })
}

/// TS route GET fallback merge: `{...workspace, row: {...record.row,
/// source: record.source}, history, canWrite, canReview}` with both
/// read models validated. `None` is the route's
/// `503 NATIVE_FIELD_OPERATIONS_RESPONSE_INVALID` case.
pub fn merge_field_operations_detail(
    workspace: &serde_json::Value,
    record: &serde_json::Value,
    company_id: &str,
    id: &str,
) -> Option<serde_json::Value> {
    if !valid_field_operations_workspace(workspace, company_id)
        || !valid_field_operations_detail_read(record, company_id, id)
    {
        return None;
    }
    let mut merged = workspace.as_object()?.clone();
    let mut row = record.get("row")?.as_object()?.clone();
    row.insert(
        "source".to_owned(),
        record.get("source")?.clone(),
    );
    merged.insert("row".to_owned(), serde_json::Value::Object(row));
    merged.insert("history".to_owned(), record.get("history")?.clone());
    merged.insert("canWrite".to_owned(), record.get("canWrite")?.clone());
    merged.insert("canReview".to_owned(), record.get("canReview")?.clone());
    Some(serde_json::Value::Object(merged))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixtures() -> (Exception, SourceView, OperationsReadActor) {
        let row = Exception {
            id: "e1".into(),
            company_id: "c1".into(),
            branch_id: None,
            department_id: None,
            area: "ops".into(),
            source_kind: "staff_task".into(),
            source_id: "s1".into(),
            source_version: 1,
            source_reference_json: "{}".into(),
            policy_id: "p1".into(),
            policy_snapshot_json: "{}".into(),
            title: "t".into(),
            issue: "i".into(),
            priority: "normal".into(),
            status: "open".into(),
            owner_id: "u1".into(),
            escalation_owner_id: None,
            resolution: None,
            resolved_by: None,
            reviewed_by: None,
            version: 1,
            created_by: "u1".into(),
            created_at: 1,
            updated_at: 1,
            due_at: 1,
        };
        let source = SourceView {
            kind: "staff_task".into(),
            id: "s1".into(),
            version: 1,
            title: "t".into(),
            href: "/tasks/s1".into(),
            label: "Task".into(),
            company_id: "c1".into(),
            branch_id: None,
            department_id: None,
            status: "open".into(),
        };
        let actor = OperationsReadActor {
            user_id: "u1".into(),
            company_id: "c1".into(),
            branch_id: None,
            department_id: None,
            permissions: Vec::new(),
            modules: Vec::new(),
            expires_at: 9_000_000_000_000,
        };
        (row, source, actor)
    }

    #[test]
    fn source_href_bound_counts_unicode_scalars_not_bytes() {
        let (row, mut source, actor) = fixtures();
        source.href = "é".repeat(2048);
        assert!(validate_source(&row, &source, &actor).is_ok());
        source.href = "é".repeat(2049);
        assert!(validate_source(&row, &source, &actor).is_err());
    }
}

