//! IAM console domain rules: the retained overview / my-access / audit /
//! inspector / matrix-export reads and the assignment-grant, directory
//! mapping, migration, emergency-proposal and evidence-bind commands.
//!
//! Pure ports of `application/iam-service-reads.ts`,
//! `application/my-access.ts`, `application/inspector.ts`,
//! `domain/inspector.ts`, `application/iam-service-commands.ts`
//! (`grantIamAccess`), `adapters/directory-mapping.ts`,
//! `application/migrations.ts` (prepare/propose only) and the
//! platform-administration system-evidence application, restricted to
//! the two IAM-owned evidence targets (`iam_review`, `iam_migration`).
//! Zod parse failures surface as typed `InvalidInput` business errors
//! (the grant parser in `adapters::iam_grants` already documents this
//! divergence); evaluation order and codes/messages are retained.
use crate::domain::permission_catalog::{PermissionAvailability, PermissionMetadata};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;

pub const CONTRACT_VERSION: &str = "identity-access.iam-console.v1";

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}
pub fn permission_required() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}
pub fn company_scope_required() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "COMPANY_SCOPE_REQUIRED",
        "Choose an authorized company scope for this operation.",
    )
}
pub fn fresh_mfa_required() -> BusinessError {
    err(
        FailureKind::Forbidden,
        "FRESH_MFA_REQUIRED",
        "Sign in and verify MFA before changing access.",
    )
}
pub fn invalid_cursor() -> BusinessError {
    err(
        FailureKind::InvalidInput,
        "INVALID_CURSOR",
        "Refresh the audit history.",
    )
}
pub fn export_selection_required() -> BusinessError {
    err(
        FailureKind::InvalidInput,
        "EXPORT_SELECTION_REQUIRED",
        "Select one to twelve assignments.",
    )
}
pub fn input_invalid(code: &'static str, message: &'static str) -> BusinessError {
    err(FailureKind::InvalidInput, code, message)
}

/// The IAM actor subset the console rules read (TS `IamActor` over
/// `PermissionActor`): selected assignment, Company scope, platform
/// flag, projected effective/grantable permissions and, when the
/// composition session proved it, the fresh-MFA horizon.
#[derive(Clone, Debug, Default)]
pub struct IamConsoleActor {
    pub user_id: String,
    pub assignment_id: String,
    pub company_id: String,
    pub session_id: String,
    pub holding_id: Option<String>,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub platform: bool,
    pub role: String,
    pub permissions: Vec<String>,
    pub grantable_permissions: Vec<String>,
    pub person_id: Option<String>,
    pub fresh_until: Option<i64>,
}

/// `iamPermission(actor, id)`: platform actors use the `platform.` prefix.
pub fn iam_permission(actor: &IamConsoleActor, id: &str) -> String {
    if actor.platform {
        format!("platform.{id}")
    } else {
        id.to_owned()
    }
}

pub fn definition<'a>(
    definitions: &'a [PermissionMetadata],
    id: &str,
) -> Option<&'a PermissionMetadata> {
    definitions.iter().find(|d| d.id == id)
}

/// TS `hasPermission`: live definition, permitted-scope check against
/// the selected scope kind, identity-based permissions need only a
/// user id, otherwise the projected permission list must contain it.
pub fn has_permission(
    definitions: &[PermissionMetadata],
    actor: &IamConsoleActor,
    permission: &str,
) -> bool {
    let Some(def) = definition(definitions, permission) else {
        return false;
    };
    if def.availability != PermissionAvailability::Live {
        return false;
    }
    if let Some(scopes) = &def.permitted_scopes {
        if !scopes.iter().any(|s| s == &actor.scope_kind) {
            return false;
        }
    }
    if def.identity_based {
        return !actor.user_id.is_empty();
    }
    actor.permissions.iter().any(|p| p == permission)
}

pub fn authorize(
    definitions: &[PermissionMetadata],
    actor: &IamConsoleActor,
    base_permission: &str,
) -> Result<(), BusinessError> {
    if has_permission(definitions, actor, &iam_permission(actor, base_permission)) {
        Ok(())
    } else {
        Err(permission_required())
    }
}

/// `assertCompanyScope`: only holding/platform scope kinds qualify.
pub fn assert_company_scope(actor: &IamConsoleActor) -> Result<(), BusinessError> {
    if ["holding", "platform"].contains(&actor.scope_kind.as_str()) {
        Ok(())
    } else {
        Err(company_scope_required())
    }
}

/// `requireFreshMfa` boundary as retained for the console commands:
/// a proved fresh horizon in the future is required.
pub fn require_fresh(actor: &IamConsoleActor, now: i64) -> Result<(), BusinessError> {
    match actor.fresh_until {
        Some(until) if until > now => Ok(()),
        _ => Err(fresh_mfa_required()),
    }
}

pub fn text_of(row: &Value, key: &str) -> String {
    match row.get(key) {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}
pub fn int_of(row: &Value, key: &str) -> i64 {
    match row.get(key) {
        Some(Value::Number(n)) => n
            .as_i64()
            .unwrap_or_else(|| n.as_f64().map(|f| f as i64).unwrap_or(0)),
        Some(Value::String(s)) => s.trim().parse::<i64>().unwrap_or(0),
        _ => 0,
    }
}
pub fn bool_of(row: &Value, key: &str) -> bool {
    matches!(row.get(key), Some(Value::Bool(true)))
}
pub fn string_list(row: &Value, key: &str) -> Vec<String> {
    match row.get(key) {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect(),
        Some(Value::String(s)) => serde_json::from_str::<Vec<String>>(s).unwrap_or_default(),
        _ => Vec::new(),
    }
}

// --- Audit history (iam-service-reads.iamAuditHistory) ---

/// `%search[:200]%` with `\`, `%`, `_` escaped, exactly as retained.
pub fn audit_needle(search: &str) -> String {
    let mut out = String::with_capacity(64);
    out.push('%');
    for ch in search.chars().take(200) {
        if matches!(ch, '\\' | '%' | '_') {
            out.push('\\');
        }
        out.push(ch);
    }
    out.push('%');
    out
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AuditCursor {
    pub created_at: i64,
    pub id: String,
}

pub fn is_uuid(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() == 36
        && bytes.iter().enumerate().all(|(i, b)| {
            if matches!(i, 8 | 13 | 18 | 23) {
                *b == b'-'
            } else {
                b.is_ascii_hexdigit()
            }
        })
}

/// Cursor JSON `{createdAt: int>=0, id: uuid}`; any deviation is `INVALID_CURSOR`.
pub fn parse_audit_cursor(raw: &str) -> Result<AuditCursor, BusinessError> {
    let value: Value = serde_json::from_str(raw).map_err(|_| invalid_cursor())?;
    let created = value
        .get("createdAt")
        .and_then(Value::as_i64)
        .filter(|n| *n >= 0)
        .ok_or_else(invalid_cursor)?;
    if value
        .get("createdAt")
        .and_then(Value::as_f64)
        .is_none_or(|f| f != created as f64)
    {
        return Err(invalid_cursor());
    }
    let id = value
        .get("id")
        .and_then(Value::as_str)
        .filter(|s| is_uuid(s))
        .ok_or_else(invalid_cursor)?;
    Ok(AuditCursor {
        created_at: created,
        id: id.to_owned(),
    })
}

pub fn format_audit_cursor(created_at: i64, id: &str) -> String {
    serde_json::json!({"createdAt": created_at, "id": id}).to_string()
}

// --- Access evaluation (UI permissions.evaluateAccess, inspect mode) ---

#[derive(Clone, Debug)]
pub struct EvaluateActor<'a> {
    pub user_id: &'a str,
    pub role: &'a str,
    pub permissions: &'a [String],
    pub policy_revision: Option<i64>,
    pub assignment_id: &'a str,
    pub assignment_scope: &'a str,
}

/// Retained `evaluateAccess` in inspect mode over the owner catalog.
/// The synthetic decision actor carries no selected scope, so the
/// permitted-scope reason keys off `assignmentScope` exactly as TS.
pub fn evaluate_access(
    definitions: &[PermissionMetadata],
    actor: &EvaluateActor<'_>,
    permission: &str,
    valid: bool,
    expires_at: Option<i64>,
    source: Option<&str>,
) -> Value {
    let def = definition(definitions, permission);
    let holder = IamConsoleActor {
        user_id: actor.user_id.to_owned(),
        scope_kind: actor.assignment_scope.to_owned(),
        permissions: actor.permissions.to_vec(),
        ..Default::default()
    };
    let allowed = has_permission(definitions, &holder, permission);
    let result = match def {
        None => "unavailable",
        Some(d) if d.availability != PermissionAvailability::Live => "unavailable",
        Some(d) => {
            if !valid || (!allowed && (!d.identity_based)) {
                "denied"
            } else if d.identity_based || !d.conditions.is_empty() {
                "conditional"
            } else {
                "allowed"
            }
        }
    };
    let revision = actor.policy_revision.unwrap_or(1);
    let reason = match def {
        Some(d) if d.identity_based => {
            "Identity-based participation, evaluated independently of the selected role.".to_owned()
        }
        None => "This capability is unavailable.".to_owned(),
        Some(_) if !valid => "The assignment is not active in this scope.".to_owned(),
        Some(_) if allowed => "Granted by the selected role.".to_owned(),
        Some(d) => match &d.permitted_scopes {
            Some(scopes)
                if !actor.assignment_scope.is_empty()
                    && !scopes.iter().any(|s| s == actor.assignment_scope) =>
            {
                "This action is unavailable in the selected workspace scope.".to_owned()
            }
            _ => "The selected role does not grant this permission.".to_owned(),
        },
    };
    let conditions: Vec<String> = match def {
        Some(d) if allowed || d.identity_based => d.conditions.clone(),
        _ => Vec::new(),
    };
    let mut out = serde_json::json!({
        "result": result,
        "permission": permission,
        "role": actor.role,
        "revision": revision,
        "assignmentId": actor.assignment_id,
        "scope": actor.assignment_scope,
        "reasons": [reason],
        "conditions": conditions,
    });
    if let Some(expires) = expires_at {
        out["expiresAt"] = serde_json::json!(expires);
    }
    if let Some(source) = source {
        out["source"] = serde_json::json!(source);
    }
    out
}

// --- Overview row rules (iam-service-reads.iamOverview) ---

pub fn can_read_company(definitions: &[PermissionMetadata], actor: &IamConsoleActor) -> bool {
    ["holding", "platform"].contains(&actor.scope_kind.as_str())
        && has_permission(definitions, actor, &iam_permission(actor, "iam.manage"))
}

/// `active = probe && identity active && (local || directory fresh)`:
/// directory rows need an enabled identity, an active connection and
/// an observation newer than `now - 300000`.
pub fn row_is_active(row: &Value, probe_active: bool, now: i64) -> bool {
    let identity_ok = match row.get("identity_status") {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s == "active",
        Some(_) => false,
    };
    let directory_ok = match row.get("login_policy") {
        Some(Value::String(s)) if s == "directory" => {
            bool_of(row, "directory_enabled")
                && text_of(row, "connection_status") == "active"
                && int_of(row, "observed_at") > now - 300_000
        }
        _ => true,
    };
    probe_active && identity_ok && directory_ok
}

pub fn decision_source(row: &Value) -> String {
    match text_of(row, "source").as_str() {
        "directory" => {
            let label = match row.get("group_name") {
                Some(Value::String(s)) if !s.is_empty() => s.clone(),
                _ if !text_of(row, "group_id").is_empty() => text_of(row, "group_id"),
                _ => "Unavailable".to_owned(),
            };
            format!(
                "Directory group: {label} \u{00b7} mapping {}",
                text_of(row, "source_id")
            )
        }
        "policy" => format!(
            "Reviewed access policy \u{00b7} evidence {}",
            text_of(row, "source_id")
        ),
        _ => {
            let parent = text_of(row, "parent_id");
            if parent.is_empty() {
                "Manual assignment".to_owned()
            } else {
                format!("Manual assignment \u{00b7} parent {parent}")
            }
        }
    }
}

pub fn decision_scope(row: &Value, nodes: &[Value], company_id: &str) -> String {
    let kind = text_of(row, "scope_kind");
    let node_id = match row.get("scope_node_id") {
        Some(Value::String(s)) if !s.is_empty() => Some(s.clone()),
        _ => None,
    };
    match node_id {
        Some(id) => {
            let label = nodes
                .iter()
                .find(|n| text_of(n, "id") == id)
                .map(|n| text_of(n, "display_name"))
                .filter(|s| !s.is_empty())
                .unwrap_or(id);
            format!("{kind} \u{00b7} {label}")
        }
        None => format!("{kind} \u{00b7} {company_id}"),
    }
}

// --- Inspector (domain/inspector.ts + application/inspector.ts) ---

pub const FLOW_KINDS: &[&str] = &[
    "expense",
    "leave",
    "staff_task",
    "request",
    "stock_count",
    "transfer",
    "order",
    "invoice",
    "journal",
    "payroll",
    "record",
];

pub fn record_permissions(kind: &str) -> Option<&'static [&'static str]> {
    Some(match kind {
        "expense" => &[
            "self.requests",
            "expense.read",
            "expense.prepare",
            "expense.approve",
            "expense.pay",
            "spending.approve",
        ][..],
        "leave" => &["self.requests", "people.read", "people.manage"][..],
        "staff_task" => &["self.tasks", "people.read", "people.manage"][..],
        "request" => &["self.requests", "spending.approve"][..],
        "stock_count" => &["inventory.read", "inventory.prepare", "inventory.approve"][..],
        "transfer" => &["inventory.read", "inventory.transfer"][..],
        "order" => &[
            "commerce.read",
            "commerce.sales",
            "commerce.purchase",
            "commerce.approve",
        ][..],
        "invoice" => &[
            "finance.read",
            "finance.write",
            "finance.approve",
            "finance.pay",
        ][..],
        "journal" => &["finance.read", "finance.write", "finance.approve"][..],
        "payroll" => &["payroll.read", "payroll.prepare", "payroll.approve"][..],
        "record" => &["records.read", "records.write"][..],
        _ => return None,
    })
}

#[derive(Clone, Debug, Default)]
pub struct InspectorInput {
    pub user_id: String,
    pub assignment_id: String,
    pub permission: String,
    pub workspace_id: Option<String>,
    pub record_type: Option<String>,
    pub record_id: Option<String>,
}

fn inspector_invalid() -> BusinessError {
    input_invalid(
        "IAM_INSPECTOR_INPUT_INVALID",
        "Choose a user, assignment and catalog action to inspect.",
    )
}

pub fn parse_inspector_input(value: &Value) -> Result<InspectorInput, BusinessError> {
    let obj = value.as_object().ok_or_else(inspector_invalid)?;
    let req = |key: &str| -> Result<String, BusinessError> {
        obj.get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(inspector_invalid)
    };
    let opt = |key: &str| -> Result<Option<String>, BusinessError> {
        match obj.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) => Ok(Some(s.clone())),
            _ => Err(inspector_invalid()),
        }
    };
    let record_type = opt("recordType")?;
    if let Some(kind) = &record_type {
        if !FLOW_KINDS.contains(&kind.as_str()) {
            return Err(inspector_invalid());
        }
    }
    Ok(InspectorInput {
        user_id: req("userId")?,
        assignment_id: req("assignmentId")?,
        permission: req("permission")?,
        workspace_id: opt("workspaceId")?,
        record_type,
        record_id: opt("recordId")?,
    })
}

// --- Matrix export (iam-api.ts matrix/export) ---

pub const EXPORT_HEADERS: &[&str] = &[
    "User",
    "Assignment",
    "Permission",
    "Decision",
    "Role",
    "Scope",
    "Expires",
    "Policy revision",
    "Reason",
    "Conditions",
];

pub fn validate_export_selection(ids: &[String]) -> Result<(), BusinessError> {
    if ids.is_empty() || ids.len() > 12 {
        Err(export_selection_required())
    } else {
        Ok(())
    }
}

/// Formula-prefix guard then quote doubling, exactly as retained `csvCell`.
pub fn csv_cell(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 4);
    out.push('"');
    if value.starts_with(['=', '+', '@', '-', '\t', '\r']) {
        out.push('\'');
    }
    for ch in value.chars() {
        if ch == '"' {
            out.push('"');
        }
        out.push(ch);
    }
    out.push('"');
    out
}

/// Builds the CSV body plus the audit row count (`lines - 1`) from an
/// overview `decisions` array, filtered to the selected assignments.
pub fn build_matrix_csv(
    decisions: &Value,
    ids: &[String],
) -> Result<(String, usize), BusinessError> {
    validate_export_selection(ids)?;
    let mut lines: Vec<Vec<String>> = vec![EXPORT_HEADERS.iter().map(|s| s.to_string()).collect()];
    if let Some(entries) = decisions.as_array() {
        for entry in entries {
            let assignment_id = text_of(entry, "assignmentId");
            if !ids.iter().any(|id| id == &assignment_id) {
                continue;
            }
            if let Some(items) = entry.get("decisions").and_then(Value::as_array) {
                for d in items {
                    let reasons = d
                        .get("reasons")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .map(|v| v.as_str().unwrap_or_default())
                                .collect::<Vec<_>>()
                                .join("; ")
                        })
                        .unwrap_or_default();
                    let conditions = d
                        .get("conditions")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .map(|v| v.as_str().unwrap_or_default())
                                .collect::<Vec<_>>()
                                .join("; ")
                        })
                        .unwrap_or_default();
                    lines.push(vec![
                        text_of(entry, "userId"),
                        assignment_id.clone(),
                        text_of(d, "permission"),
                        text_of(d, "result"),
                        text_of(d, "role"),
                        text_of(d, "scope"),
                        match d.get("expiresAt") {
                            Some(Value::Number(n)) => n.to_string(),
                            Some(Value::String(s)) => s.clone(),
                            _ => String::new(),
                        },
                        match d.get("revision") {
                            Some(Value::Number(n)) => n.to_string(),
                            _ => String::new(),
                        },
                        reasons,
                        conditions,
                    ]);
                }
            }
        }
    }
    let rows = lines.len() - 1;
    let body = lines
        .iter()
        .map(|row| {
            row.iter()
                .map(|c| csv_cell(c))
                .collect::<Vec<_>>()
                .join(",")
        })
        .collect::<Vec<_>>()
        .join("\r\n");
    Ok((body, rows))
}

// --- Command inputs (grant / mapping / migration / emergency / evidence) ---

fn req_text(
    obj: &serde_json::Map<String, Value>,
    key: &str,
    code: &'static str,
    message: &'static str,
) -> Result<String, BusinessError> {
    obj.get(key)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| input_invalid(code, message))
}

#[derive(Clone, Debug)]
pub struct MappingInput {
    pub connection_id: String,
    pub group_id: String,
    pub role_id: String,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub valid_until: i64,
    pub reason: String,
    pub expected_role_revision: Option<i64>,
    /// Normalized JSON (zod output shape) for the review payload.
    pub normalized: Value,
}

const MAPPING_INVALID: (&str, &str) = (
    "IAM_MAPPING_INPUT_INVALID",
    "Invalid directory mapping proposal.",
);

pub fn parse_mapping_input(value: &Value) -> Result<MappingInput, BusinessError> {
    let (code, message) = MAPPING_INVALID;
    let obj = value
        .as_object()
        .ok_or_else(|| input_invalid(code, message))?;
    let scope_kind = req_text(obj, "scopeKind", code, message)?;
    if !["holding", "branch", "department", "platform"].contains(&scope_kind.as_str()) {
        return Err(input_invalid(code, message));
    }
    let scope_node_id = match obj.get("scopeNodeId") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) => Some(s.clone()),
        _ => return Err(input_invalid(code, message)),
    };
    let valid_until = obj
        .get("validUntil")
        .and_then(Value::as_i64)
        .ok_or_else(|| input_invalid(code, message))?;
    if obj
        .get("validUntil")
        .and_then(Value::as_f64)
        .is_none_or(|f| f != valid_until as f64)
    {
        return Err(input_invalid(code, message));
    }
    let expected_role_revision = match obj.get("expectedRoleRevision") {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) if n.as_i64().is_some_and(|v| v > 0) => n.as_i64(),
        _ => return Err(input_invalid(code, message)),
    };
    let reason = req_text(obj, "reason", code, message)?;
    if reason.chars().count() < 3 || reason.chars().count() > 1000 {
        return Err(input_invalid(code, message));
    }
    let connection_id = req_text(obj, "connectionId", code, message)?;
    let group_id = req_text(obj, "groupId", code, message)?;
    let role_id = req_text(obj, "roleId", code, message)?;
    let normalized = serde_json::json!({
        "connectionId": connection_id, "groupId": group_id, "roleId": role_id,
        "scopeKind": scope_kind, "scopeNodeId": scope_node_id, "validUntil": valid_until,
        "reason": reason,
        "expectedRoleRevision": expected_role_revision,
    });
    Ok(MappingInput {
        connection_id,
        group_id,
        role_id,
        scope_kind,
        scope_node_id,
        valid_until,
        reason,
        expected_role_revision,
        normalized,
    })
}

#[derive(Clone, Debug)]
pub struct MigrationMemberInput {
    pub local_user_id: String,
    pub identity_id: String,
    pub person_id: String,
    /// Grant objects without `userId` (zod output, defaults applied).
    pub grants: Vec<Value>,
}

#[derive(Clone, Debug)]
pub struct MigrationInput {
    pub connection_id: String,
    pub users: Vec<MigrationMemberInput>,
    pub reason: String,
    /// Normalized JSON matching the stored `users_json` shape.
    pub users_json: Value,
}

const MIGRATION_INVALID: (&str, &str) = (
    "IAM_MIGRATION_INPUT_INVALID",
    "Invalid employee migration batch.",
);

fn parse_migration_grant(value: &Value) -> Result<Value, BusinessError> {
    let (code, message) = MIGRATION_INVALID;
    let obj = value
        .as_object()
        .ok_or_else(|| input_invalid(code, message))?;
    let role_id = req_text(obj, "roleId", code, message)?;
    let scope_kind = req_text(obj, "scopeKind", code, message)?;
    if !["holding", "branch", "department", "platform"].contains(&scope_kind.as_str()) {
        return Err(input_invalid(code, message));
    }
    if role_id.is_empty() || role_id.chars().count() > 180 {
        return Err(input_invalid(code, message));
    }
    let scope_node_id = match obj.get("scopeNodeId") {
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if !s.is_empty() && s.chars().count() <= 180 => Some(s.clone()),
        _ => return Err(input_invalid(code, message)),
    };
    // grantInput.validUntil: positive int, default 0 only when absent.
    let valid_until = match obj.get("validUntil") {
        None => 0,
        Some(Value::Number(n)) if n.as_i64().is_some_and(|v| v > 0) => n.as_i64().unwrap(),
        _ => return Err(input_invalid(code, message)),
    };
    let expected_role_revision = match obj.get("expectedRoleRevision") {
        None | Some(Value::Null) => None,
        Some(Value::Number(n)) if n.as_i64().is_some_and(|v| v > 0) => n.as_i64(),
        _ => return Err(input_invalid(code, message)),
    };
    let reason_raw = req_text(obj, "reason", code, message)?;
    let reason = reason_raw.trim().to_owned();
    if reason.chars().count() < 3 || reason.chars().count() > 1000 {
        return Err(input_invalid(code, message));
    }
    let mut out = serde_json::json!({
        "roleId": role_id, "scopeKind": scope_kind, "scopeNodeId": scope_node_id,
        "validUntil": valid_until, "reason": reason,
    });
    if let Some(rev) = expected_role_revision {
        out["expectedRoleRevision"] = serde_json::json!(rev);
    }
    Ok(out)
}

pub fn parse_migration_input(value: &Value) -> Result<MigrationInput, BusinessError> {
    let (code, message) = MIGRATION_INVALID;
    let obj = value
        .as_object()
        .ok_or_else(|| input_invalid(code, message))?;
    let connection_id = req_text(obj, "connectionId", code, message)?;
    let reason_raw = req_text(obj, "reason", code, message)?;
    let reason = reason_raw.trim().to_owned();
    if reason.chars().count() < 3 || reason.chars().count() > 1000 {
        return Err(input_invalid(code, message));
    }
    let users_raw = obj
        .get("users")
        .and_then(Value::as_array)
        .ok_or_else(|| input_invalid(code, message))?;
    if users_raw.is_empty() || users_raw.len() > 200 {
        return Err(input_invalid(code, message));
    }
    let mut users = Vec::with_capacity(users_raw.len());
    let mut stored = Vec::with_capacity(users_raw.len());
    for item in users_raw {
        let member = item
            .as_object()
            .ok_or_else(|| input_invalid(code, message))?;
        let grants_raw = member
            .get("grants")
            .and_then(Value::as_array)
            .ok_or_else(|| input_invalid(code, message))?;
        if grants_raw.is_empty() {
            return Err(input_invalid(code, message));
        }
        let mut grants = Vec::with_capacity(grants_raw.len());
        for grant in grants_raw {
            grants.push(parse_migration_grant(grant)?);
        }
        let local_user_id = req_text(member, "localUserId", code, message)?;
        let identity_id = req_text(member, "identityId", code, message)?;
        let person_id = req_text(member, "personId", code, message)?;
        stored.push(serde_json::json!({
            "localUserId": local_user_id, "identityId": identity_id,
            "personId": person_id, "grants": grants,
        }));
        users.push(MigrationMemberInput {
            local_user_id,
            identity_id,
            person_id,
            grants: stored.last().unwrap()["grants"].as_array().unwrap().clone(),
        });
    }
    Ok(MigrationInput {
        connection_id,
        users,
        reason,
        users_json: Value::Array(stored),
    })
}

pub fn parse_emergency_target(value: &Value) -> Result<String, BusinessError> {
    let obj = value.as_object().ok_or_else(|| {
        input_invalid(
            "IAM_EMERGENCY_INPUT_INVALID",
            "Choose an emergency administrator account.",
        )
    })?;
    req_text(
        obj,
        "userId",
        "IAM_EMERGENCY_INPUT_INVALID",
        "Choose an emergency administrator account.",
    )
}

// --- Evidence bind (system-evidence domain, IAM targets only) ---

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum EvidenceTarget {
    IamReview,
    IamMigration,
}

impl EvidenceTarget {
    pub fn purpose(self) -> &'static str {
        match self {
            Self::IamReview => "sanitized_review_evidence",
            Self::IamMigration => "migration_evidence",
        }
    }
    pub fn operation(self) -> &'static str {
        match self {
            Self::IamReview => "iam_review.evidence.bind",
            Self::IamMigration => "iam_migration.evidence.bind",
        }
    }
    pub fn all() -> [Self; 2] {
        [Self::IamReview, Self::IamMigration]
    }
}

#[derive(Clone, Debug)]
pub struct EvidenceInput {
    pub expected_version: i64,
    pub attachment_set_ids: Vec<String>,
    pub reason: String,
}

const EVIDENCE_INVALID: (&str, &str) = (
    "IAM_EVIDENCE_INPUT_INVALID",
    "Invalid sanitized evidence binding.",
);

pub fn parse_evidence_input(value: &Value) -> Result<EvidenceInput, BusinessError> {
    let (code, message) = EVIDENCE_INVALID;
    let obj = value
        .as_object()
        .ok_or_else(|| input_invalid(code, message))?;
    // strict(): unknown keys are invalid.
    if obj
        .keys()
        .any(|k| !["expectedVersion", "attachmentSetIds", "reason"].contains(&k.as_str()))
    {
        return Err(input_invalid(code, message));
    }
    let expected_version = obj
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .filter(|n| *n > 0)
        .ok_or_else(|| input_invalid(code, message))?;
    if obj
        .get("expectedVersion")
        .and_then(Value::as_f64)
        .is_none_or(|f| f != expected_version as f64)
    {
        return Err(input_invalid(code, message));
    }
    let ids_raw = obj
        .get("attachmentSetIds")
        .and_then(Value::as_array)
        .ok_or_else(|| input_invalid(code, message))?;
    if ids_raw.is_empty() || ids_raw.len() > 20 {
        return Err(input_invalid(code, message));
    }
    let mut attachment_set_ids = Vec::with_capacity(ids_raw.len());
    for item in ids_raw {
        match item.as_str() {
            Some(s) if !s.is_empty() => attachment_set_ids.push(s.to_owned()),
            _ => return Err(input_invalid(code, message)),
        }
    }
    let reason_raw = req_text(obj, "reason", code, message)?;
    let reason = reason_raw.trim().to_owned();
    if reason.chars().count() < 3 || reason.chars().count() > 2000 {
        return Err(input_invalid(code, message));
    }
    Ok(EvidenceInput {
        expected_version,
        attachment_set_ids,
        reason,
    })
}

// --- My-access labels (application/my-access.ts) ---

pub fn my_access_identity(row: &Value) -> String {
    if text_of(row, "identity_status") == "superseded" {
        "Directory required".to_owned()
    } else {
        match row.get("login_policy") {
            Some(Value::String(s)) if !s.is_empty() => s.clone(),
            _ => "local".to_owned(),
        }
    }
}

pub fn my_access_company(holding_name: &str, row: &Value) -> String {
    format!("{holding_name} \u{00b7} {}", text_of(row, "company_name"))
}
