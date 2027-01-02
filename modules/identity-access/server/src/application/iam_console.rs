//! IAM console use cases: overview/my-access reads, audit history,
//! the access inspector, matrix export, and the grant / mapping /
//! migration-prepare / emergency-propose / evidence-bind commands.
//!
//! Ports mirror the retained TypeScript port tables one-to-one
//! (`iam-service-reads`, `my-access`, `inspector`, `iam-grants` via
//! `adapters::iam_grants`, `directory-mapping`, `migrations`,
//! system-evidence). The `iamCommand` wrapper (idempotency receipt,
//! audit and outbox inside the caller's serializable unit) remains a
//! composition responsibility, exactly as in `user_access`: these
//! functions run inside the caller's transaction and never commit.
use crate::domain::iam_console::{
    AuditCursor, EvaluateActor, EvidenceInput, EvidenceTarget, IamConsoleActor, InspectorInput,
    MigrationInput, assert_company_scope, audit_needle, authorize, bool_of, build_matrix_csv,
    can_read_company, decision_scope, decision_source, evaluate_access, format_audit_cursor,
    iam_permission, int_of, my_access_company, my_access_identity, parse_audit_cursor,
    parse_emergency_target, parse_evidence_input, parse_inspector_input, parse_mapping_input,
    parse_migration_input, record_permissions, require_fresh, row_is_active, text_of,
};
use crate::domain::permission_catalog::PermissionNamespace;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;

pub type IamConsoleFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

fn err(kind: FailureKind, code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(kind, code, message)
}
fn conflict(code: &'static str, message: &'static str) -> BusinessError {
    err(FailureKind::Conflict, code, message)
}
fn forbidden(code: &'static str, message: &'static str) -> BusinessError {
    err(FailureKind::Forbidden, code, message)
}

/// Read ports of `createIamServiceReads`, plus the audit feed. Row
/// shapes are the retained SQL row objects (`snake_case` columns).
pub trait IamConsoleReadPorts {
    fn ready_control<'a>(&'a mut self) -> IamConsoleFuture<'a, ()>;
    fn role_ids<'a>(&'a mut self, company_id: &'a str) -> IamConsoleFuture<'a, Vec<String>>;
    fn role<'a>(
        &'a mut self,
        company_id: &'a str,
        id: &'a str,
    ) -> IamConsoleFuture<'a, Option<Value>>;
    fn audit_page<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        needle: &'a str,
        after: Option<&'a AuditCursor>,
    ) -> IamConsoleFuture<'a, Vec<Value>>;
    fn assignments<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        self_scope: bool,
    ) -> IamConsoleFuture<'a, Vec<Value>>;
    fn people<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>>;
    fn nodes<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>>;
    fn migrations<'a>(&'a mut self, actor: &'a IamConsoleActor)
    -> IamConsoleFuture<'a, Vec<Value>>;
    fn users<'a>(&'a mut self, ids: &'a [String]) -> IamConsoleFuture<'a, Vec<Value>>;
    fn mfa_status<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
    ) -> IamConsoleFuture<'a, Option<bool>>;
    fn campaigns<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>>;
    fn campaign_items<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        campaigns: &'a [Value],
    ) -> IamConsoleFuture<'a, Vec<Value>>;
    fn sessions<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Value>;
    fn connections<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        can_manage_directory: bool,
    ) -> IamConsoleFuture<'a, Vec<Value>>;
    fn groups<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>>;
    fn previews<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>>;
    fn mappings<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>>;
    fn identities<'a>(&'a mut self, actor: &'a IamConsoleActor)
    -> IamConsoleFuture<'a, Vec<Value>>;
    fn reviews<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Vec<Value>>;
    fn recent_audit<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
    ) -> IamConsoleFuture<'a, Vec<Value>>;
    fn assignment_active<'a>(
        &'a mut self,
        row_id: &'a str,
        now: i64,
    ) -> IamConsoleFuture<'a, Option<bool>>;
}

fn role_revision(row: &Value) -> (String, Vec<String>, Option<i64>) {
    let id = text_of(row, "id");
    let permissions = match row.get("permissions") {
        Some(Value::Array(_)) => crate::domain::iam_console::string_list(row, "permissions"),
        _ => crate::domain::iam_console::string_list(row, "permissions_json"),
    };
    let revision = match row.get("revision") {
        Some(Value::Number(_)) => Some(int_of(row, "revision")),
        _ => match row.get("published_revision") {
            Some(Value::Number(_)) => Some(int_of(row, "published_revision")),
            _ => None,
        },
    };
    (id, permissions, revision)
}

fn json_field(rows: &mut [Value], key: &str) {
    for row in rows.iter_mut() {
        if let Some(Value::String(s)) = row.get(key).cloned()
            && let Ok(parsed) = serde_json::from_str::<Value>(&s) {
                row[key] = parsed;
            }
    }
}

async fn list_roles<P: IamConsoleReadPorts + ?Sized>(
    ports: &mut P,
    company_id: &str,
) -> Result<Vec<Value>, BusinessError> {
    let ids = ports.role_ids(company_id).await?;
    let mut roles = Vec::new();
    for id in &ids {
        if let Some(role) = ports.role(company_id, id).await? {
            roles.push(role);
        }
    }
    Ok(roles)
}

/// `iamAuditHistory`: company scope, `iam.read`, needle escape,
/// 100-row page with the retained next-cursor rule.
pub async fn iam_audit_history<P: IamConsoleReadPorts + ?Sized>(
    definitions: &[crate::domain::permission_catalog::PermissionMetadata],
    ports: &mut P,
    actor: &IamConsoleActor,
    search: &str,
    cursor: Option<&str>,
) -> Result<Value, BusinessError> {
    assert_company_scope(actor)?;
    authorize(definitions, actor, "iam.read")?;
    let after = match cursor {
        Some(raw) => Some(parse_audit_cursor(raw)?),
        None => None,
    };
    let needle = audit_needle(search);
    let mut rows = ports.audit_page(actor, &needle, after.as_ref()).await?;
    json_field(&mut rows, "evidence");
    let total = rows.len();
    let last = if total > 100 {
        rows.get(99).cloned()
    } else {
        None
    };
    rows.truncate(100);
    let next_cursor = match &last {
        Some(row) if total > 100 => Some(format_audit_cursor(
            int_of(row, "created_at"),
            &text_of(row, "id"),
        )),
        _ => None,
    };
    Ok(json!({"items": rows, "nextCursor": next_cursor}))
}

/// `iamOverview` (also the `my-access` GET with `self_scope = true`):
/// retained gating, preview-group merge, active-row predicate and
/// per-assignment catalog decisions.
pub async fn iam_overview<P: IamConsoleReadPorts + ?Sized>(
    definitions: &[crate::domain::permission_catalog::PermissionMetadata],
    ports: &mut P,
    actor: &IamConsoleActor,
    self_scope: bool,
    now: i64,
) -> Result<Value, BusinessError> {
    authorize(
        definitions,
        actor,
        if self_scope { "iam.self" } else { "iam.read" },
    )?;
    let roles = list_roles(ports, &actor.company_id).await?;
    let rows = ports.assignments(actor, self_scope).await?;
    let people = if !actor.platform && !self_scope {
        ports.people(actor).await?
    } else {
        Vec::new()
    };
    let nodes = if !actor.platform {
        ports.nodes(actor).await?
    } else {
        Vec::new()
    };
    let migrations = if !self_scope && can_read_company(definitions, actor) {
        let mut found = ports.migrations(actor).await?;
        json_field(&mut found, "users_json");
        found
    } else {
        Vec::new()
    };
    let mut ids: Vec<String> = Vec::new();
    for row in &rows {
        let user_id = text_of(row, "user_id");
        if !ids.contains(&user_id) {
            ids.push(user_id);
        }
    }
    for person in &people {
        match person.get("user_id") {
            Some(Value::String(s)) if !s.is_empty() && !ids.contains(s) => ids.push(s.clone()),
            _ => {}
        }
    }
    if self_scope && !ids.iter().any(|id| id == &actor.user_id) {
        ids.push(actor.user_id.clone());
    }
    ports.ready_control().await?;
    let users = if ids.is_empty() {
        Vec::new()
    } else {
        ports.users(&ids).await?
    };
    let own_status = ports.mfa_status(actor).await?;
    let has_review = crate::domain::iam_console::has_permission(
        definitions,
        actor,
        &iam_permission(actor, "iam.review"),
    );
    let campaigns = if !actor.platform && !self_scope && has_review {
        ports.campaigns(actor).await?
    } else {
        Vec::new()
    };
    let campaign_items = if campaigns.is_empty() {
        Vec::new()
    } else {
        ports.campaign_items(actor, &campaigns).await?
    };
    let own_sessions = ports.sessions(actor).await?;
    let can_manage_directory = crate::domain::iam_console::has_permission(
        definitions,
        actor,
        &iam_permission(actor, "iam.directory.manage"),
    ) && ["holding", "platform"].contains(&actor.scope_kind.as_str());
    let connections = if !self_scope {
        ports.connections(actor, can_manage_directory).await?
    } else {
        Vec::new()
    };
    let can_manage_mappings = crate::domain::iam_console::has_permission(
        definitions,
        actor,
        &iam_permission(actor, "iam.manage"),
    );
    let mut groups = if !self_scope && (can_manage_directory || can_manage_mappings) {
        ports.groups(actor).await?
    } else {
        Vec::new()
    };
    let previews = if !self_scope && can_manage_directory {
        ports.previews(actor).await?
    } else {
        Vec::new()
    };
    for preview in &previews {
        let connection_id = text_of(preview, "connection_id");
        if let Some(groups_in_preview) = preview
            .get("snapshot_json")
            .and_then(|v| v.get("groups"))
            .and_then(Value::as_array)
        {
            for group in groups_in_preview {
                let external_id = text_of(group, "externalId");
                let known = groups.iter().any(|g| {
                    text_of(g, "connection_id") == connection_id
                        && text_of(g, "external_id") == external_id
                });
                if !known {
                    groups.push(json!({
                        "connection_id": connection_id,
                        "external_id": external_id,
                        "name": text_of(group, "name"),
                        "observed_at": preview.get("created_at").cloned().unwrap_or(Value::Null),
                        "preview": true,
                    }));
                }
            }
        }
    }
    let mappings = if !self_scope {
        ports.mappings(actor).await?
    } else {
        Vec::new()
    };
    let identities = if !self_scope && can_manage_directory {
        ports.identities(actor).await?
    } else {
        Vec::new()
    };
    let reviews = if !self_scope {
        let mut found = ports.reviews(actor).await?;
        json_field(&mut found, "payload");
        found
    } else {
        Vec::new()
    };
    let audit = if !self_scope && ["holding", "platform"].contains(&actor.scope_kind.as_str()) {
        let mut found = ports.recent_audit(actor).await?;
        json_field(&mut found, "evidence");
        found
    } else {
        Vec::new()
    };
    let catalog: Vec<Value> = definitions
        .iter()
        .filter(|d| (d.namespace == PermissionNamespace::Platform) == actor.platform)
        .map(|d| serde_json::to_value(d).unwrap_or(Value::Null))
        .collect();
    let mut valid_rows: Vec<Value> = Vec::with_capacity(rows.len());
    for row in &rows {
        let probe = ports.assignment_active(&text_of(row, "id"), now).await?;
        let mut stamped = row.clone();
        stamped["active"] = json!(row_is_active(row, probe.unwrap_or(false), now));
        valid_rows.push(stamped);
    }
    let mut decisions = Vec::with_capacity(valid_rows.len());
    for row in &valid_rows {
        let role_id = text_of(row, "role");
        let role = roles.iter().find(|r| text_of(r, "id") == role_id);
        let (permissions, revision) = match role {
            Some(r) => {
                let (_, p, rev) = role_revision(r);
                (p, rev)
            }
            None => (Vec::new(), None),
        };
        let source = decision_source(row);
        let scope = decision_scope(row, &nodes, &actor.company_id);
        let row_user_id = text_of(row, "user_id");
        let row_assignment_id = text_of(row, "id");
        let row_scope_kind = text_of(row, "scope_kind");
        let evaluate = EvaluateActor {
            user_id: &row_user_id,
            role: &role_id,
            permissions: &permissions,
            policy_revision: revision,
            assignment_id: &row_assignment_id,
            assignment_scope: &row_scope_kind,
        };
        let mut items = Vec::new();
        for def in definitions
            .iter()
            .filter(|d| (d.namespace == PermissionNamespace::Platform) == actor.platform)
        {
            let mut decision = evaluate_access(
                definitions,
                &evaluate,
                &def.id,
                bool_of(row, "active"),
                Some(int_of(row, "valid_until")),
                Some(&source),
            );
            decision["scope"] = json!(scope);
            items.push(decision);
        }
        decisions.push(json!({
            "assignmentId": text_of(row, "id"),
            "userId": text_of(row, "user_id"),
            "decisions": items,
        }));
    }
    let valid_until = valid_rows
        .iter()
        .find(|r| text_of(r, "id") == actor.assignment_id)
        .map(|r| int_of(r, "valid_until"))
        .unwrap_or(now);
    Ok(json!({
        "evaluatedAt": now,
        "previews": previews,
        "people": people,
        "nodes": nodes,
        "migrations": migrations,
        "companyId": actor.company_id,
        "scopeKind": actor.scope_kind,
        "validUntil": valid_until,
        "roles": roles,
        "users": users,
        "assignments": valid_rows,
        "connections": connections,
        "groups": groups,
        "mappings": mappings,
        "identities": identities,
        "reviews": reviews,
        "accessReviewCampaigns": campaigns,
        "accessReviewItems": campaign_items,
        "audit": audit,
        "catalog": catalog,
        "decisions": decisions,
        "ownSessions": own_sessions,
        "currentSessionId": actor.session_id,
        "mfaEnabled": own_status.unwrap_or(false),
        "currentUserId": actor.user_id,
        "currentAssignmentId": actor.assignment_id,
        "permissions": actor.permissions,
        "platform": actor.platform,
        "grantablePermissions": actor.grantable_permissions,
    }))
}

/// Matrix export body + audit payload from an overview result.
/// Authorization (`iam.export`) and the audit insert stay with the
/// caller: the retained route authorizes before building rows.
pub fn matrix_export(overview: &Value, ids: &[String]) -> Result<(String, Value), BusinessError> {
    let decisions = overview.get("decisions").cloned().unwrap_or(Value::Null);
    let (body, rows) = build_matrix_csv(&decisions, ids)?;
    Ok((body, json!({"assignments": ids, "rows": rows})))
}

pub fn authorize_matrix_export(
    definitions: &[crate::domain::permission_catalog::PermissionMetadata],
    actor: &IamConsoleActor,
) -> Result<(), BusinessError> {
    authorize(definitions, actor, "iam.export")
}

// --- My access (application/my-access.ts, account self-access) ---

pub trait IamMyAccessPorts {
    fn holdings<'a>(&'a mut self) -> IamConsoleFuture<'a, Vec<Value>>;
    fn holding_assignments<'a>(
        &'a mut self,
        holding_id: &'a str,
        user_id: &'a str,
        now: i64,
    ) -> IamConsoleFuture<'a, Vec<Value>>;
    fn platform_assignments<'a>(
        &'a mut self,
        user_id: &'a str,
        now: i64,
    ) -> IamConsoleFuture<'a, Vec<Value>>;
    fn role<'a>(
        &'a mut self,
        holding_id: Option<&'a str>,
        company_id: &'a str,
        id: &'a str,
    ) -> IamConsoleFuture<'a, Option<Value>>;
}

pub async fn own_iam_access<P: IamMyAccessPorts + ?Sized>(
    definitions: &[crate::domain::permission_catalog::PermissionMetadata],
    ports: &mut P,
    user_id: &str,
    now: i64,
) -> Result<Vec<Value>, BusinessError> {
    let mut rows = Vec::new();
    for holding in ports.holdings().await? {
        let holding_id = text_of(&holding, "id");
        let holding_name = text_of(&holding, "displayName");
        for a in ports.holding_assignments(&holding_id, user_id, now).await? {
            let company_id = text_of(&a, "company_id");
            let role_id = text_of(&a, "role");
            let role = ports.role(Some(&holding_id), &company_id, &role_id).await?;
            let (mut permissions, mut revision) = (Vec::new(), None);
            let mut role_name = role_id.clone();
            if let Some(found) = &role {
                let (_, p, rev) = role_revision(found);
                permissions = p;
                revision = rev;
                let name = text_of(found, "name");
                if !name.is_empty() {
                    role_name = name;
                }
            }
            let assignment_id = text_of(&a, "id");
            let scope_kind = text_of(&a, "scope_kind");
            let evaluate = EvaluateActor {
                user_id,
                role: &role_id,
                permissions: &permissions,
                policy_revision: revision,
                assignment_id: &assignment_id,
                assignment_scope: &scope_kind,
            };
            let source = text_of(&a, "source");
            let decisions: Vec<Value> = definitions
                .iter()
                .filter(|d| d.namespace == PermissionNamespace::Customer)
                .map(|d| {
                    evaluate_access(
                        definitions,
                        &evaluate,
                        &d.id,
                        bool_of(&a, "active"),
                        Some(int_of(&a, "valid_until")),
                        Some(&source),
                    )
                })
                .collect();
            rows.push(json!({
                "id": assignment_id,
                "company": my_access_company(&holding_name, &a),
                "role": role_name,
                "scope": match a.get("scope_name") { Some(Value::String(s)) if !s.is_empty() => s.clone(), _ => "Company".to_owned() },
                "expiresAt": int_of(&a, "valid_until"),
                "active": bool_of(&a, "active"),
                "identity": my_access_identity(&a),
                "decisions": decisions,
            }));
        }
    }
    for a in ports.platform_assignments(user_id, now).await? {
        let role_id = text_of(&a, "role");
        let role = ports.role(None, "platform", &role_id).await?;
        let (mut permissions, mut revision) = (Vec::new(), None);
        let mut role_name = role_id.clone();
        if let Some(found) = &role {
            let (_, p, rev) = role_revision(found);
            permissions = p;
            revision = rev;
            let name = text_of(found, "name");
            if !name.is_empty() {
                role_name = name;
            }
        }
        let assignment_id = text_of(&a, "id");
        let evaluate = EvaluateActor {
            user_id,
            role: &role_id,
            permissions: &permissions,
            policy_revision: revision,
            assignment_id: &assignment_id,
            assignment_scope: "",
        };
        let decisions: Vec<Value> = definitions
            .iter()
            .filter(|d| d.namespace == PermissionNamespace::Platform)
            .map(|d| {
                evaluate_access(
                    definitions,
                    &evaluate,
                    &d.id,
                    bool_of(&a, "active"),
                    Some(int_of(&a, "valid_until")),
                    None,
                )
            })
            .collect();
        rows.push(json!({
            "id": assignment_id,
            "company": "Platform",
            "role": role_name,
            "scope": "Platform",
            "expiresAt": int_of(&a, "valid_until"),
            "active": bool_of(&a, "active"),
            "identity": "local",
            "decisions": decisions,
        }));
    }
    Ok(rows)
}

// --- Inspector (application/inspector.ts) ---

pub trait IamInspectorPorts {
    fn overview<'a>(&'a mut self, actor: &'a IamConsoleActor) -> IamConsoleFuture<'a, Value>;
    fn person<'a>(
        &'a mut self,
        company_id: &'a str,
        user_id: &'a str,
    ) -> IamConsoleFuture<'a, Option<String>>;
    fn aliases<'a>(
        &'a mut self,
        company_id: &'a str,
        person_id: &'a str,
    ) -> IamConsoleFuture<'a, Vec<String>>;
    fn access<'a>(
        &'a mut self,
        target: &'a Value,
        kind: &'a str,
        id: &'a str,
    ) -> IamConsoleFuture<'a, Value>;
    fn record<'a>(
        &'a mut self,
        company_id: &'a str,
        kind: &'a str,
        id: &'a str,
    ) -> IamConsoleFuture<'a, Value>;
    fn flow<'a>(
        &'a mut self,
        target: &'a Value,
        kind: &'a str,
        id: &'a str,
    ) -> IamConsoleFuture<'a, (bool, Option<String>)>;
    /// True when an `access` failure is a retained ApiError (policy
    /// denial) rather than a transport fault, which must propagate.
    fn is_api_error(error: &BusinessError) -> bool;
}

fn push_reason(decision: &mut Value, reason: &str) {
    if let Some(reasons) = decision.get_mut("reasons").and_then(Value::as_array_mut) {
        reasons.push(json!(reason));
    }
}
fn push_condition(decision: &mut Value, condition: &str) {
    if let Some(conditions) = decision.get_mut("conditions").and_then(Value::as_array_mut) {
        conditions.push(json!(condition));
    }
}

pub async fn inspect_iam_access<P: IamInspectorPorts + ?Sized>(
    ports: &mut P,
    admin: &IamConsoleActor,
    raw_input: &Value,
) -> Result<Value, BusinessError> {
    let input: InspectorInput = parse_inspector_input(raw_input)?;
    let data = ports.overview(admin).await?;
    let empty = Vec::new();
    let assignments = data
        .get("assignments")
        .and_then(Value::as_array)
        .unwrap_or(&empty);
    let Some(assignment) = assignments
        .iter()
        .find(|a| text_of(a, "id") == input.assignment_id && text_of(a, "user_id") == input.user_id)
        .cloned()
    else {
        return Err(err(
            FailureKind::NotFound,
            "ASSIGNMENT_NOT_FOUND",
            "Choose an assignment within your administration scope.",
        ));
    };
    let decisions = data
        .get("decisions")
        .and_then(Value::as_array)
        .unwrap_or(&empty);
    let source = decisions
        .iter()
        .find(|d| text_of(d, "assignmentId") == input.assignment_id)
        .and_then(|d| d.get("decisions"))
        .and_then(Value::as_array)
        .and_then(|items| {
            items
                .iter()
                .find(|i| text_of(i, "permission") == input.permission)
                .cloned()
        });
    let Some(mut decision) = source else {
        return Err(err(
            FailureKind::InvalidInput,
            "PERMISSION_UNAVAILABLE",
            "Choose a catalog action.",
        ));
    };
    let result = |decision: &Value| {
        let mut out = decision.clone();
        out["executionAuthorized"] = json!(false);
        out["recordId"] = input
            .record_id
            .clone()
            .map(Value::String)
            .unwrap_or(Value::Null);
        out["recordType"] = input
            .record_type
            .clone()
            .map(Value::String)
            .unwrap_or(Value::Null);
        let workspace = input
            .workspace_id
            .clone()
            .or_else(|| match assignment.get("scope_node_id") {
                Some(Value::String(s)) => Some(s.clone()),
                _ => None,
            })
            .unwrap_or_else(|| admin.company_id.clone());
        out["workspaceId"] = json!(workspace);
        out
    };
    if ["denied", "unavailable"].contains(&text_of(&decision, "result").as_str()) {
        return Ok(result(&decision));
    }
    let mut scope_kind = text_of(&assignment, "scope_kind");
    let mut branch_id = match assignment.get("branch_id") {
        Some(Value::String(s)) => Some(s.clone()),
        _ => None,
    };
    let mut department_id = if scope_kind == "department" {
        match assignment.get("scope_node_id") {
            Some(Value::String(s)) => Some(s.clone()),
            _ => None,
        }
    } else {
        None
    };
    if let Some(workspace_id) = &input.workspace_id {
        if workspace_id != &admin.company_id {
            let nodes = data
                .get("nodes")
                .and_then(Value::as_array)
                .unwrap_or(&empty);
            let node = nodes
                .iter()
                .find(|n| text_of(n, "id") == *workspace_id)
                .cloned();
            let assignment_node = text_of(&assignment, "scope_node_id");
            let denied = match &node {
                None => true,
                Some(found) => {
                    (text_of(&assignment, "scope_kind") == "department"
                        && assignment_node != text_of(found, "id"))
                        || (text_of(&assignment, "scope_kind") == "branch"
                            && assignment_node != text_of(found, "id")
                            && assignment_node != text_of(found, "branch_id"))
                }
            };
            if denied {
                decision["result"] = json!("denied");
                push_reason(
                    &mut decision,
                    "This assignment does not cover the selected workspace.",
                );
                return Ok(result(&decision));
            }
            let found = node.unwrap();
            scope_kind = text_of(&found, "kind");
            department_id = if scope_kind == "department" {
                Some(text_of(&found, "id"))
            } else {
                None
            };
            branch_id = if scope_kind == "branch" {
                Some(text_of(&found, "id"))
            } else {
                match found.get("branch_id") {
                    Some(Value::String(s)) => Some(s.clone()),
                    _ => None,
                }
            };
        } else if text_of(&assignment, "scope_kind") != "holding" && !admin.platform {
            decision["result"] = json!("denied");
            push_reason(
                &mut decision,
                "A branch or department assignment cannot act at company scope.",
            );
            return Ok(result(&decision));
        }
    }
    if (department_id.is_some() && input.permission.starts_with("inventory."))
        || (branch_id.is_some() && input.permission == "inventory.approve")
    {
        decision["result"] = json!("denied");
        push_reason(
            &mut decision,
            "Inventory policy requires branch or company scope; adjustment approval requires company scope.",
        );
        return Ok(result(&decision));
    }
    if input.record_id.is_none() {
        if input.record_type.is_some() {
            push_condition(
                &mut decision,
                "Choose a record to evaluate participation and workflow state.",
            );
        }
        return Ok(result(&decision));
    }
    if input.record_type.is_none() || admin.platform {
        decision["result"] = json!("conditional");
        push_condition(
            &mut decision,
            "Select a supported customer record type to inspect its policy.",
        );
        return Ok(result(&decision));
    }
    let record_type = input.record_type.clone().unwrap();
    let record_id = input.record_id.clone().unwrap();
    let permitted = record_permissions(&record_type)
        .map(|list| list.contains(&input.permission.as_str()))
        .unwrap_or(false);
    if !permitted {
        decision["result"] = json!("unavailable");
        push_reason(
            &mut decision,
            "This action does not apply to the selected record type.",
        );
        return Ok(result(&decision));
    }
    let roles = data
        .get("roles")
        .and_then(Value::as_array)
        .unwrap_or(&empty);
    let role_row = roles
        .iter()
        .find(|r| text_of(r, "id") == text_of(&assignment, "role"))
        .cloned()
        .unwrap_or(Value::Null);
    let (_, role_permissions, role_rev) = role_revision(&role_row);
    let person = ports.person(&admin.company_id, &input.user_id).await?;
    let aliases = match &person {
        Some(person_id) => ports.aliases(&admin.company_id, person_id).await?,
        None => Vec::new(),
    };
    let mut person_user_ids = vec![input.user_id.clone()];
    person_user_ids.extend(aliases);
    let modules: Vec<String> = role_permissions
        .iter()
        .filter_map(|p| p.strip_prefix("module."))
        .map(|p| p.split('.').next().unwrap_or_default().to_owned())
        .collect();
    let target = json!({
        "inspection": true,
        "userId": input.user_id,
        "name": "",
        "email": "",
        "role": text_of(&role_row, "id"),
        "assignmentId": input.assignment_id,
        "companyId": admin.company_id,
        "holdingId": admin.holding_id,
        "holdingSlug": "",
        "holdingName": "",
        "branchId": branch_id,
        "departmentId": department_id,
        "assignmentScope": text_of(&assignment, "scope_kind"),
        "scope": {
            "kind": scope_kind,
            "companyId": admin.company_id,
            "branchId": branch_id,
            "departmentId": department_id,
            "holdingId": admin.holding_id,
            "holdingSlug": "",
            "holdingName": "",
        },
        "inherited": scope_kind != text_of(&assignment, "scope_kind"),
        "modules": modules,
        "assignments": [],
        "workspaces": [],
        "iam": {
            "permissions": role_permissions,
            "grantablePermissions": [],
            "roleRevision": role_rev,
            "identityVersion": int_of(&assignment, "identity_version"),
            "personId": person,
            "personUserIds": person_user_ids,
            "principalId": input.user_id,
            "freshUntil": null,
        },
    });
    let is_self = input.permission.starts_with("self.");
    match ports.access(&target, &record_type, &record_id).await {
        Ok(_) => {
            if is_self {
                let row = ports
                    .record(&admin.company_id, &record_type, &record_id)
                    .await?;
                let fields: Vec<&str> = if record_type == "staff_task" {
                    vec![
                        "requester_user_id",
                        "claimant_user_id",
                        "creator_user_id",
                        "created_by",
                        "assignee_user_id",
                    ]
                } else {
                    vec![
                        "requester_user_id",
                        "claimant_user_id",
                        "creator_user_id",
                        "created_by",
                    ]
                };
                let people: BTreeSet<String> = target["iam"]["personUserIds"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let participant = fields.iter().any(|field| match row.get(*field) {
                    Some(Value::String(s)) => people.contains(s),
                    _ => false,
                });
                if !participant {
                    decision["result"] = json!("denied");
                    push_reason(
                        &mut decision,
                        "This person is not an owner or assigned participant of this record.",
                    );
                    return Ok(result(&decision));
                }
            }
            push_reason(
                &mut decision,
                "The current record read policy permits this person in the selected workspace.",
            );
            if is_self || input.permission.ends_with(".read") {
                decision["result"] = json!("allowed");
                decision["conditions"] = json!([]);
            } else {
                let (can_act, blocker) = ports.flow(&target, &record_type, &record_id).await?;
                push_reason(
                    &mut decision,
                    if can_act {
                        "The person is eligible for the current workflow step."
                    } else {
                        "The person cannot execute the current workflow step."
                    },
                );
                if let Some(blocker) = blocker {
                    push_reason(&mut decision, &blocker);
                }
                decision["result"] = json!("conditional");
                push_condition(
                    &mut decision,
                    "The concrete command must pass its transaction, input, amount and current-record checks.",
                );
            }
        }
        Err(error) => {
            if !P::is_api_error(&error) {
                return Err(error);
            }
            decision["result"] = json!("denied");
            push_reason(
                &mut decision,
                "The record is unavailable under the selected person, assignment and workspace policy.",
            );
        }
    }
    Ok(result(&decision))
}

// --- Commands (grant / mapping / migration / emergency / evidence) ---

/// Transaction ports for the console commands. `validate_grant`
/// returns the normalized grant JSON (retained `grantInput` output)
/// and stamps `expectedRoleRevision`/`validUntil` by validation.
pub trait IamConsoleCommandPorts {
    fn user_exists<'a>(&'a mut self, user_id: &'a str) -> IamConsoleFuture<'a, bool>;
    fn validate_grant<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        grant: &'a Value,
        parent_id: &'a str,
        now: i64,
    ) -> IamConsoleFuture<'a, Value>;
    fn insert_review<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        kind: &'a str,
        payload: &'a Value,
        reason: &'a str,
        now: i64,
        new_id: &'a str,
    ) -> IamConsoleFuture<'a, Value>;
    fn known_group<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        connection_id: &'a str,
        group_id: &'a str,
    ) -> IamConsoleFuture<'a, bool>;
    fn preview_group_ids<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        connection_id: &'a str,
    ) -> IamConsoleFuture<'a, Vec<String>>;
    fn fresh_connection<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        connection_id: &'a str,
        observed_now: i64,
    ) -> IamConsoleFuture<'a, bool>;
    fn linked_person<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        person_id: &'a str,
        local_user_id: &'a str,
    ) -> IamConsoleFuture<'a, bool>;
    fn unlinked_identity<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        identity_id: &'a str,
        connection_id: &'a str,
    ) -> IamConsoleFuture<'a, bool>;
    fn same_person<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        user_id: &'a str,
    ) -> IamConsoleFuture<'a, bool>;
    fn protected_identity<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        user_id: &'a str,
    ) -> IamConsoleFuture<'a, bool>;
    fn platform_identity<'a>(&'a mut self, user_id: &'a str) -> IamConsoleFuture<'a, bool>;
    fn insert_migration_batch<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        id: &'a str,
        connection_id: &'a str,
        users_json: &'a Value,
        now: i64,
    ) -> IamConsoleFuture<'a, ()>;
    fn recovery_owner<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        user_id: &'a str,
        owner: &'a str,
        now: i64,
    ) -> IamConsoleFuture<'a, bool>;
    fn recovery_identity<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        user_id: &'a str,
    ) -> IamConsoleFuture<'a, Option<Value>>;
    fn local_recovery_ready<'a>(&'a mut self, user_id: &'a str) -> IamConsoleFuture<'a, bool>;
}

fn review_result(id: &str) -> Value {
    json!({"id": id, "status": "pending", "message": "Submitted for independent review."})
}

/// `grantIamAccess` without the composition `iamCommand` wrapper:
/// existing-account check, fresh MFA, grant validation, then the
/// independent `assignment.grant` review proposal.
pub async fn propose_assignment_grant<P: IamConsoleCommandPorts + ?Sized>(
    definitions: &[crate::domain::permission_catalog::PermissionMetadata],
    ports: &mut P,
    actor: &IamConsoleActor,
    input: &Value,
    now: i64,
    new_id: &str,
) -> Result<Value, BusinessError> {
    if !ports.user_exists(text_of(input, "userId").as_str()).await? {
        return Err(err(
            FailureKind::NotFound,
            "USER_NOT_FOUND",
            "Choose an existing account.",
        ));
    }
    require_fresh(actor, now)?;
    authorize(definitions, actor, "iam.manage")?;
    let normalized = ports
        .validate_grant(actor, input, &actor.assignment_id.clone(), now)
        .await?;
    let mut payload = normalized;
    payload["parentId"] = json!(actor.assignment_id);
    payload["grantablePermissions"] = json!(actor.grantable_permissions);
    let reason = text_of(&payload, "reason");
    ports
        .insert_review(actor, "assignment.grant", &payload, &reason, now, new_id)
        .await?;
    Ok(review_result(new_id))
}

/// `proposeMapping`: known group or previewed group, grant
/// validation against the directory-mapping target, review proposal.
pub async fn propose_directory_mapping<P: IamConsoleCommandPorts + ?Sized>(
    definitions: &[crate::domain::permission_catalog::PermissionMetadata],
    ports: &mut P,
    actor: &IamConsoleActor,
    input: &Value,
    now: i64,
    new_id: &str,
) -> Result<Value, BusinessError> {
    let parsed = parse_mapping_input(input)?;
    authorize(definitions, actor, "iam.manage")?;
    if !ports
        .known_group(actor, &parsed.connection_id, &parsed.group_id)
        .await?
    {
        let previewed = ports
            .preview_group_ids(actor, &parsed.connection_id)
            .await?;
        if !previewed.iter().any(|g| g == &parsed.group_id) {
            return Err(err(
                FailureKind::NotFound,
                "GROUP_NOT_FOUND",
                "Test and preview the selected group first.",
            ));
        }
    }
    let grant = json!({
        "userId": "directory-mapping-target",
        "roleId": parsed.role_id,
        "scopeKind": parsed.scope_kind,
        "scopeNodeId": parsed.scope_node_id,
        "validUntil": parsed.valid_until,
        "reason": parsed.reason,
        "expectedRoleRevision": parsed.expected_role_revision,
    });
    let normalized = ports
        .validate_grant(actor, &grant, &actor.assignment_id.clone(), now)
        .await?;
    let mut payload = parsed.normalized.clone();
    payload["expectedRoleRevision"] = normalized
        .get("expectedRoleRevision")
        .cloned()
        .unwrap_or(Value::Null);
    payload["parentId"] = json!(actor.assignment_id);
    ports
        .insert_review(
            actor,
            "mapping.activate",
            &payload,
            &parsed.reason.clone(),
            now,
            new_id,
        )
        .await?;
    Ok(review_result(new_id))
}

/// `prepareMigration` (propose half of the migration service):
/// retained order — scope, fresh, platform, duplicates, then per
/// member connection/link/self/protected checks with grant
/// validation write-back, batch insert and review proposal.
pub async fn prepare_migration<P: IamConsoleCommandPorts + ?Sized>(
    definitions: &[crate::domain::permission_catalog::PermissionMetadata],
    ports: &mut P,
    actor: &IamConsoleActor,
    input: &Value,
    now: i64,
    new_id: &str,
    batch_id: &str,
) -> Result<Value, BusinessError> {
    let parsed: MigrationInput = parse_migration_input(input)?;
    assert_company_scope(actor)?;
    require_fresh(actor, now)?;
    if actor.platform {
        return Err(err(
            FailureKind::InvalidInput,
            "PLATFORM_MIGRATION_UNAVAILABLE",
            "Customer employee migrations use a company workspace.",
        ));
    }
    let mut locals = BTreeSet::new();
    let mut identities = BTreeSet::new();
    for member in &parsed.users {
        if !locals.insert(member.local_user_id.clone())
            || !identities.insert(member.identity_id.clone())
        {
            return Err(err(
                FailureKind::InvalidInput,
                "DUPLICATE_MIGRATION_MEMBER",
                "Each account and directory identity can occur once per batch.",
            ));
        }
    }
    authorize(definitions, actor, "iam.manage")?;
    if !ports
        .fresh_connection(actor, &parsed.connection_id, now)
        .await?
    {
        return Err(conflict(
            "DIRECTORY_NOT_READY",
            "Activate and synchronize the directory first.",
        ));
    }
    let mut stored_users = parsed.users_json.clone();
    for (index, member) in parsed.users.iter().enumerate() {
        let linked = ports
            .linked_person(actor, &member.person_id, &member.local_user_id)
            .await?;
        let unlinked = ports
            .unlinked_identity(actor, &member.identity_id, &parsed.connection_id)
            .await?;
        if !linked || !unlinked {
            return Err(conflict(
                "IDENTITY_LINK_INVALID",
                "Choose an active employee and an unlinked directory identity.",
            ));
        }
        if member.local_user_id == actor.user_id
            || ports.same_person(actor, &member.local_user_id).await?
        {
            return Err(forbidden(
                "SELF_ACCESS_CHANGE",
                "Another administrator must migrate your identity.",
            ));
        }
        let protected = ports
            .protected_identity(actor, &member.local_user_id)
            .await?;
        let platform = ports.platform_identity(&member.local_user_id).await?;
        if protected || platform {
            return Err(forbidden(
                "PROTECTED_IDENTITY",
                "Emergency and platform identities cannot be replaced.",
            ));
        }
        for (grant_index, grant) in member.grants.iter().enumerate() {
            let mut with_user = grant.clone();
            with_user["userId"] = json!(member.local_user_id);
            let normalized = ports
                .validate_grant(actor, &with_user, &actor.assignment_id.clone(), now)
                .await?;
            if let Some(slot) = stored_users
                .get_mut(index)
                .and_then(|u| u.get_mut("grants"))
                .and_then(Value::as_array_mut)
                .and_then(|a| a.get_mut(grant_index))
            {
                slot["validUntil"] = normalized.get("validUntil").cloned().unwrap_or(Value::Null);
                match normalized.get("expectedRoleRevision") {
                    Some(v) => slot["expectedRoleRevision"] = v.clone(),
                    None => {
                        slot.as_object_mut()
                            .map(|o| o.remove("expectedRoleRevision"));
                    }
                }
            }
        }
    }
    ports
        .insert_migration_batch(actor, batch_id, &parsed.connection_id, &stored_users, now)
        .await?;
    let payload = json!({"id": batch_id, "version": 1, "parentId": actor.assignment_id});
    ports
        .insert_review(
            actor,
            "migration.activate",
            &payload,
            &parsed.reason.clone(),
            now,
            new_id,
        )
        .await?;
    let mut result = review_result(new_id);
    result["batchId"] = json!(batch_id);
    Ok(result)
}

async fn validate_recovery<P: IamConsoleCommandPorts + ?Sized>(
    ports: &mut P,
    actor: &IamConsoleActor,
    user_id: &str,
    now: i64,
) -> Result<(), BusinessError> {
    let owner = if actor.platform {
        "platform_admin"
    } else {
        "holding_owner"
    };
    if !ports.recovery_owner(actor, user_id, owner, now).await? {
        return Err(conflict(
            "RECOVERY_ROLE_REQUIRED",
            "Choose an active owner account.",
        ));
    }
    if let Some(existing) = ports.recovery_identity(actor, user_id).await?
        && (text_of(&existing, "login_policy") == "directory"
            || text_of(&existing, "status") != "active")
        {
            return Err(conflict(
                "LOCAL_ACCOUNT_REQUIRED",
                "Recovery requires an active local identity.",
            ));
        }
    if !ports.local_recovery_ready(user_id).await? {
        return Err(conflict(
            "RECOVERY_NOT_READY",
            "The local administrator must have a password and an enrolled authenticator.",
        ));
    }
    Ok(())
}

/// `proposeEmergency`: company scope + fresh MFA, recovery-target
/// validation, then the `emergency.designate` review proposal.
pub async fn propose_emergency<P: IamConsoleCommandPorts + ?Sized>(
    definitions: &[crate::domain::permission_catalog::PermissionMetadata],
    ports: &mut P,
    actor: &IamConsoleActor,
    input: &Value,
    now: i64,
    new_id: &str,
) -> Result<Value, BusinessError> {
    let user_id = parse_emergency_target(input)?;
    assert_company_scope(actor)?;
    require_fresh(actor, now)?;
    authorize(definitions, actor, "iam.recovery")?;
    validate_recovery(ports, actor, &user_id, now).await?;
    let payload = json!({"userId": user_id});
    ports
        .insert_review(
            actor,
            "emergency.designate",
            &payload,
            "Designate protected local emergency administrator.",
            now,
            new_id,
        )
        .await?;
    Ok(review_result(new_id))
}

pub struct EvidencePrepare<'a> {
    pub actor: &'a IamConsoleActor,
    pub target: EvidenceTarget,
    pub id: &'a str,
    pub input: &'a EvidenceInput,
    pub version: i64,
    pub purpose: &'a str,
    pub binding_id: &'a str,
}

/// Evidence-bind transaction ports. Attachment preparation and its
/// commit belong to the files owner (composition supplies them);
/// lock/advance execute the owner SQL in the Postgres adapter.
pub trait IamEvidencePorts {
    fn authorize_company_with_mfa<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        now: i64,
    ) -> IamConsoleFuture<'a, ()>;
    fn authorize_permission<'a>(
        &'a mut self,
        definitions: &'a [crate::domain::permission_catalog::PermissionMetadata],
        actor: &'a IamConsoleActor,
    ) -> IamConsoleFuture<'a, ()>;
    fn lock_target<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        target: EvidenceTarget,
        id: &'a str,
    ) -> IamConsoleFuture<'a, Option<(i64, String)>>;
    fn prepare<'a>(
        &'a mut self,
        request: &'a EvidencePrepare<'a>,
    ) -> IamConsoleFuture<'a, Value>;
    fn commit_prepared<'a>(&'a mut self) -> IamConsoleFuture<'a, ()>;
    fn advance_target<'a>(
        &'a mut self,
        actor: &'a IamConsoleActor,
        target: EvidenceTarget,
        id: &'a str,
    ) -> IamConsoleFuture<'a, ()>;
}

/// `bindIamReviewEvidence` / `bindIamMigrationEvidence` core:
/// strict input, company+MFA, `iam.manage`, lock, version CAS,
/// attachment prepare/commit, then the owner version advance.
pub async fn bind_iam_evidence<P: IamEvidencePorts + ?Sized>(
    definitions: &[crate::domain::permission_catalog::PermissionMetadata],
    ports: &mut P,
    actor: &IamConsoleActor,
    target: EvidenceTarget,
    id: &str,
    raw: &Value,
    now: i64,
) -> Result<Value, BusinessError> {
    let input = parse_evidence_input(raw)?;
    ports.authorize_company_with_mfa(actor, now).await?;
    ports.authorize_permission(definitions, actor).await?;
    let Some((version, status)) = ports.lock_target(actor, target, id).await? else {
        return Err(err(
            FailureKind::NotFound,
            "SYSTEM_EVIDENCE_OWNER_NOT_FOUND",
            "The evidence owner is unavailable in this Company.",
        ));
    };
    if version != input.expected_version {
        return Err(conflict(
            "STALE_VERSION",
            "Reload the owner before binding its sanitized evidence.",
        ));
    }
    let next = input.expected_version + 1;
    let binding_id = format!("{id}:evidence:{next}");
    let manifest = ports
        .prepare(&EvidencePrepare {
            actor,
            target,
            id,
            input: &input,
            version: next,
            purpose: target.purpose(),
            binding_id: &binding_id,
        })
        .await?;
    ports.commit_prepared().await?;
    ports.advance_target(actor, target, id).await?;
    Ok(json!({"id": id, "version": next, "status": status, "manifest": manifest}))
}
