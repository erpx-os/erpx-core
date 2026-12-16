//! Pure access projections for the native R3 people-access family. These
//! mirror the retained pure functions in `application/people-access.ts`
//! (`accessEntries`, `accessDetail`, `accessComparison`, `accessMetadata`)
//! over the assembled `AccessData`; the IAM/organization assembly that
//! builds that data stays a composition port and People-owned SQL lives in
//! `postgres`.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::collections::HashSet;

pub const PAGE_SIZE: usize = 30;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccessTarget {
    pub host: String,
    pub holding_slug: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AccessActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub permissions: Vec<String>,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
}

impl AccessActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|p| p == permission)
    }
}

/// Assembled visibility boundary from the selected work context. Field
/// shapes mirror the retained `PeopleAccessData` rows (snake_case IAM rows
/// under `overview`, camelCase `AccessEntry` rows under `entries`).
#[derive(Clone, Debug, PartialEq)]
pub struct AccessData {
    pub tree: Vec<Value>,
    pub entries: Vec<Value>,
    pub assignments: Vec<Value>,
    pub root: String,
    pub full_directory: bool,
    pub scope_kind: String,
    pub scope_node_id: Option<String>,
    pub actor_user_id: String,
    pub permissions: Vec<String>,
    pub overview: Value,
    pub identities: Vec<Value>,
    pub snapshots: Vec<Value>,
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn missing() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "ACCESS_OBJECT_NOT_FOUND",
        "This object is unavailable in your selected work context.",
    )
}

pub fn not_found() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

/// Retained catch-all answer for an unserved subpath
/// (`ApiError(404, "NOT_FOUND", "People access resource not found.")`).
pub fn resource_not_found() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "NOT_FOUND",
        "People access resource not found.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "PEOPLE_PAYROLL_ACCESS_UNAVAILABLE",
        "The native People Payroll access service is unavailable.",
    )
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_ACCESS_CONFIG_INVALID",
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

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_owned)
}

/// Retained `key(kind, ...ids)`: each id is `encodeURIComponent`-escaped.
pub fn entry_key(kind: &str, ids: &[&str]) -> String {
    let mut out = kind.to_owned();
    for id in ids {
        out.push(':');
        out.push_str(&encode_component(id));
    }
    out
}

fn encode_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn decode_component(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Retained `descendants(tree, node)`: the node plus every descendant.
pub fn descendants(tree: &[Value], node: &str) -> HashSet<String> {
    let mut seen: HashSet<String> = HashSet::new();
    let mut stack = vec![node.to_owned()];
    while let Some(current) = stack.pop() {
        if !seen.insert(current.clone()) {
            continue;
        }
        for row in tree {
            if text(row, "parentId").as_deref() == Some(current.as_str()) {
                if let Some(id) = text(row, "id") {
                    stack.push(id);
                }
            }
        }
    }
    seen
}

fn encode_cursor(raw: &str) -> String {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    URL_SAFE_NO_PAD.encode(raw.as_bytes())
}

fn decode_cursor(raw: &str) -> Option<String> {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    let trimmed = raw.trim_end_matches('=');
    URL_SAFE_NO_PAD
        .decode(trimmed.as_bytes())
        .ok()
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// Retained `accessEntries`: subtree + case-insensitive label/email search,
/// id-sorted, 30-row pages behind an opaque `{node,q,id}` cursor.
pub fn access_entries(
    data: &AccessData,
    node: Option<&str>,
    q_raw: &str,
    cursor: Option<&str>,
) -> Result<Value, BusinessError> {
    let node = node.unwrap_or(&data.root).to_owned();
    let selected = data
        .tree
        .iter()
        .find(|row| text(row, "id").as_deref() == Some(node.as_str()))
        .ok_or_else(missing)?;
    let mut subtree = descendants(&data.tree, &node);
    if text(selected, "kind").as_deref() == Some("nested-group") {
        let bits: Vec<&str> = node.split(':').collect();
        if bits.len() >= 4 {
            subtree.insert(entry_key(
                "group",
                &[&decode_component(bits[1]), &decode_component(bits[3])],
            ));
        }
    }
    let q: String = q_raw.chars().take(200).collect::<String>().to_lowercase();
    let mut rows: Vec<&Value> = data
        .entries
        .iter()
        .filter(|entry| {
            let in_tree = entry
                .get("nodes")
                .and_then(Value::as_array)
                .is_some_and(|nodes| {
                    nodes
                        .iter()
                        .filter_map(Value::as_str)
                        .any(|n| subtree.contains(n))
                });
            let haystack = format!(
                "{} {}",
                text(entry, "label").unwrap_or_default(),
                text(entry, "email").unwrap_or_default()
            )
            .to_lowercase();
            in_tree && haystack.contains(&q)
        })
        .collect();
    rows.sort_by(|a, b| text(a, "id").cmp(&text(b, "id")));
    let mut after = String::new();
    // Retained `if (params.get("cursor"))`: an empty cursor is no cursor.
    if let Some(raw_cursor) = cursor.filter(|raw| !raw.is_empty()) {
        let decoded = decode_cursor(raw_cursor)
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .ok_or_else(|| invalid("INVALID_CURSOR", "Restart this search to load results."))?;
        if decoded.get("node").and_then(Value::as_str) != Some(node.as_str())
            || decoded.get("q").and_then(Value::as_str) != Some(q.as_str())
        {
            return Err(invalid(
                "INVALID_CURSOR",
                "Restart this search to load results.",
            ));
        }
        after = decoded
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| invalid("INVALID_CURSOR", "Restart this search to load results."))?
            .to_owned();
    }
    let remaining: Vec<&&Value> = rows
        .iter()
        .filter(|entry| {
            text(entry, "id")
                .as_deref()
                .is_some_and(|id| id > after.as_str())
        })
        .collect();
    let items: Vec<Value> = remaining
        .iter()
        .take(PAGE_SIZE)
        .map(|row| (**row).clone())
        .collect();
    let next_cursor = if remaining.len() > PAGE_SIZE {
        let last = text(&items[items.len() - 1], "id").unwrap_or_default();
        let raw = json!({"node": node, "q": q, "id": last}).to_string();
        Value::String(encode_cursor(&raw))
    } else {
        Value::Null
    };
    Ok(json!({"items": items, "total": rows.len(), "nextCursor": next_cursor}))
}

/// Retained `accessDetail` over the assembled data.
pub fn access_detail(data: &AccessData, id: &str) -> Result<Value, BusinessError> {
    let entry = data
        .entries
        .iter()
        .find(|row| text(row, "id").as_deref() == Some(id))
        .ok_or_else(missing)?
        .clone();
    let user_id = text(&entry, "userId");
    let person_id = text(&entry, "personId");
    let assignments: Vec<Value> = match &user_id {
        Some(user) => data
            .assignments
            .iter()
            .filter(|row| text(row, "user_id").as_deref() == Some(user.as_str()))
            .cloned()
            .collect(),
        None => Vec::new(),
    };
    let assignment_ids: HashSet<String> = assignments
        .iter()
        .filter_map(|row| text(row, "id"))
        .collect();
    let decisions: Vec<Value> = data
        .overview
        .get("decisions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|row| text(row, "assignmentId").is_some_and(|a| assignment_ids.contains(&a)))
        .collect();
    let linked: Vec<Value> = data
        .entries
        .iter()
        .filter(|row| {
            text(row, "kind").as_deref() == Some("identity")
                && ((user_id.is_some() && text(row, "userId") == user_id)
                    || (person_id.is_some() && text(row, "personId") == person_id))
        })
        .cloned()
        .collect();
    let external_id = text(&entry, "externalId");
    let connection_id = text(&entry, "connectionId");
    let groups: Vec<Value> = match (&connection_id, &external_id) {
        (Some(connection), Some(external)) => data
            .snapshots
            .iter()
            .find(|row| text(row, "connection_id").as_deref() == Some(connection.as_str()))
            .and_then(|row| row.get("hierarchy_json"))
            .and_then(|h| h.get("groupEdges"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|edge| {
                text(edge, "parentId").as_deref() == Some(external.as_str())
                    || text(edge, "childId").as_deref() == Some(external.as_str())
            })
            .collect(),
        _ => Vec::new(),
    };
    let mut memberships: Vec<Value> = Vec::new();
    for identity in &data.identities {
        let identity_entry = text(identity, "id")
            .map(|raw| entry_key("identity", &[&raw]))
            .unwrap_or_default();
        let is_linked = linked
            .iter()
            .any(|row| text(row, "id").as_deref() == Some(identity_entry.as_str()));
        if !is_linked && id != identity_entry {
            continue;
        }
        if let Some(groups_json) = identity.get("groups_json").and_then(Value::as_array) {
            for group in groups_json {
                let Some(group) = group.as_str() else {
                    continue;
                };
                let label = if data.full_directory {
                    data.overview
                        .get("groups")
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default()
                        .iter()
                        .find(|row| {
                            text(row, "connection_id") == text(identity, "connection_id")
                                && text(row, "external_id").as_deref() == Some(group)
                        })
                        .and_then(|row| text(row, "name"))
                        .unwrap_or_else(|| group.to_owned())
                } else {
                    "Linked directory membership".to_owned()
                };
                memberships.push(json!({
                    "connectionId": text(identity, "connection_id"),
                    "groupId": group,
                    "label": label,
                }));
            }
        }
    }
    let mappings: Vec<Value> = if text(&entry, "kind").as_deref() == Some("group") {
        data.overview
            .get("mappings")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|row| {
                text(row, "connection_id") == connection_id && text(row, "group_id") == external_id
            })
            .collect()
    } else {
        Vec::new()
    };
    Ok(json!({
        "entry": entry,
        "assignments": assignments,
        "decisions": decisions,
        "linked": linked,
        "memberships": memberships,
        "groups": groups,
        "mappings": mappings,
        "catalog": data.overview.get("catalog").cloned().unwrap_or(Value::Null),
    }))
}

/// Retained `accessComparison`: one assignment each for up to four people.
pub fn access_comparison(data: &AccessData, ids: &[String]) -> Result<Value, BusinessError> {
    let unique: HashSet<&String> = ids.iter().collect();
    if ids.is_empty() || ids.len() > 4 || unique.len() != ids.len() {
        return Err(invalid(
            "COMPARISON_LIMIT",
            "Choose one assignment for each of up to four people.",
        ));
    }
    let mut selected: Vec<Value> = Vec::with_capacity(ids.len());
    for id in ids {
        selected.push(
            data.assignments
                .iter()
                .find(|row| text(row, "id").as_deref() == Some(id.as_str()))
                .cloned()
                .ok_or_else(missing)?,
        );
    }
    let people: Vec<String> = selected
        .iter()
        .map(|row| {
            text(row, "person_id").unwrap_or_else(|| {
                let user = text(row, "user_id").unwrap_or_default();
                data.entries
                    .iter()
                    .find(|entry| {
                        text(entry, "kind").as_deref() == Some("person")
                            && text(entry, "userId").as_deref() == Some(user.as_str())
                    })
                    .and_then(|entry| text(entry, "personId"))
                    .unwrap_or(user)
            })
        })
        .collect();
    let distinct: HashSet<&String> = people.iter().collect();
    if distinct.len() != people.len() {
        return Err(invalid(
            "COMPARISON_CONTEXT",
            "Choose only one work assignment per person.",
        ));
    }
    let decisions: Vec<Value> = data
        .overview
        .get("decisions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|row| text(row, "assignmentId").is_some_and(|a| ids.contains(&a)))
        .collect();
    Ok(json!({
        "assignments": selected,
        "decisions": decisions,
        "catalog": data.overview.get("catalog").cloned().unwrap_or(Value::Null),
    }))
}

/// Retained `accessMetadata` (the `/` and `/tree` result).
pub fn access_metadata(data: &AccessData) -> Value {
    let grantable: HashSet<String> = data
        .overview
        .get("grantablePermissions")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect();
    let contains_all = |row: &Value, key: &str| -> bool {
        row.get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(Value::as_str)
            .all(|p| grantable.contains(p))
    };
    let roles: Vec<Value> = data
        .overview
        .get("roles")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .filter(|row| contains_all(row, "permissions") && contains_all(row, "grantablePermissions"))
        .collect();
    json!({
        "tree": data.tree,
        "root": data.root,
        "fullDirectory": data.full_directory,
        "canManage": data.permissions.iter().any(|p| p == "iam.manage"),
        "currentUserId": data.actor_user_id,
        "roles": roles,
        "scopeKind": data.scope_kind,
        "scopeNodeId": data.scope_node_id,
    })
}

pub fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "PERMISSION_REQUIRED",
        "Your selected role does not grant this permission.",
    )
}

fn raw<'a>(row: &'a Value, key: &str) -> Option<&'a Value> {
    row.get(key)
}

/// Retained JS `===` over raw row fields (missing is `undefined`).
fn strict_eq(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => x == y,
        (None, None) => true,
        _ => false,
    }
}

fn is_str(value: Option<&Value>, expected: &str) -> bool {
    value.and_then(Value::as_str) == Some(expected)
}

/// Retained JS truthiness over raw row fields.
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(_) => true,
    }
}

/// Retained JS `String(v)` coercion.
fn js_string(value: Option<&Value>) -> String {
    match value {
        None => "undefined".to_owned(),
        Some(Value::Null) => "null".to_owned(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                if item.is_null() {
                    String::new()
                } else {
                    js_string(Some(item))
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Some(_) => "[object Object]".to_owned(),
    }
}

/// Retained `text(v)`: null-ish becomes null, else `String(v)`.
fn js_text(value: Option<&Value>) -> Option<String> {
    match value {
        None | Some(Value::Null) => None,
        Some(_) => Some(js_string(value)),
    }
}

fn js_text_value(value: Option<&Value>) -> Value {
    js_text(value).map_or(Value::Null, Value::String)
}

/// Retained JS `Number(v)` coercion.
fn js_number(value: Option<&Value>) -> f64 {
    match value {
        None | Some(Value::Object(_)) => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => {
            let trimmed = s.trim();
            if trimmed.is_empty() {
                0.0
            } else {
                trimmed.parse::<f64>().unwrap_or(f64::NAN)
            }
        }
        Some(Value::Array(items)) => match items.as_slice() {
            [] => 0.0,
            [single] => js_number(Some(single)),
            _ => f64::NAN,
        },
    }
}

fn rows_of(row: &Value, key: &str) -> Vec<Value> {
    row.get(key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Retained adapter `decodeJsonField`: a string-encoded JSON field is
/// parsed; a parse failure fails the whole assembly.
fn decode_json_field(row: &mut Value, key: &str) -> Result<(), BusinessError> {
    let parsed = match row.get(key) {
        Some(Value::String(raw_text)) => {
            Some(serde_json::from_str::<Value>(raw_text).map_err(|_| unavailable())?)
        }
        _ => None,
    };
    if let (Some(parsed), Some(object)) = (parsed, row.as_object_mut()) {
        object.insert(key.to_owned(), parsed);
    }
    Ok(())
}

fn set_field(row: &mut Value, key: &str, value: Value) {
    if let Some(object) = row.as_object_mut() {
        object.insert(key.to_owned(), value);
    }
}

/// Retained `peopleAccessData` visibility assembly
/// (`application/people-access.ts` in TypeScript) over the five port reads.
/// `snapshots` is fetched by the caller only for a full-directory actor and
/// is ignored otherwise, exactly as in the retained code.
pub fn assemble_access_data(
    actor: &AccessActor,
    overview: Value,
    nodes: Vec<Value>,
    people: Vec<Value>,
    identities_in: Vec<Value>,
    snapshots_in: Vec<Value>,
    now_ms: i64,
) -> Result<AccessData, BusinessError> {
    if !actor.has("iam.read") {
        return Err(forbidden());
    }
    let full_directory = actor.scope_kind == "holding" && actor.has("iam.directory.manage");
    let mut overview = overview;
    if let Some(assignments) = overview
        .get_mut("assignments")
        .and_then(Value::as_array_mut)
    {
        for assignment in assignments.iter_mut() {
            decode_json_field(assignment, "modules_json")?;
        }
    }
    let mut identities_decoded = identities_in;
    for identity in identities_decoded.iter_mut() {
        decode_json_field(identity, "groups_json")?;
    }
    let mut snapshots_decoded = snapshots_in;
    for snapshot in snapshots_decoded.iter_mut() {
        decode_json_field(snapshot, "hierarchy_json")?;
    }
    let snapshots: Vec<Value> = if full_directory {
        snapshots_decoded
    } else {
        Vec::new()
    };
    let users = rows_of(&overview, "users");
    let groups_all = rows_of(&overview, "groups");
    let connections = rows_of(&overview, "connections");
    let assignments_all = rows_of(&overview, "assignments");

    let all_nodes: Vec<Value> = nodes
        .iter()
        .map(|n| {
            json!({
                "id": js_string(raw(n, "id")),
                "parentId": js_text_value(raw(n, "parent_id")),
                "kind": js_string(raw(n, "kind")),
                "label": js_string(raw(n, "display_name")),
                "source": "ERPX",
                "status": js_string(raw(n, "status")),
                "childCount": 0,
            })
        })
        .collect();
    let visible: HashSet<String> = if actor.scope_kind == "holding" {
        all_nodes.iter().filter_map(|n| text(n, "id")).collect()
    } else {
        descendants(&all_nodes, actor.scope_node_id.as_deref().unwrap_or(""))
    };
    let mut tree: Vec<Value> = all_nodes
        .iter()
        .filter(|n| visible.contains(&text(n, "id").unwrap_or_default()))
        .map(|n| {
            let mut kept = n.clone();
            let parent_kept = text(&kept, "parentId").is_some_and(|p| visible.contains(&p));
            if !parent_kept {
                set_field(&mut kept, "parentId", Value::Null);
            }
            kept
        })
        .collect();
    if tree.is_empty() {
        return Err(missing());
    }
    let root = tree
        .iter()
        .find(|n| !truthy(raw(n, "parentId")))
        .and_then(|n| text(n, "id"))
        .ok_or_else(missing)?;

    let visible_people_rows: Vec<&Value> = people
        .iter()
        .filter(|p| {
            actor.scope_kind == "holding"
                || visible.contains(&js_string(raw(p, "department_id")))
                || visible.contains(&js_string(raw(p, "branch_id")))
        })
        .collect();
    let mut entries: Vec<Value> = Vec::new();
    for p in visible_people_rows {
        let node_list: Vec<String> = [raw(p, "department_id"), raw(p, "branch_id")]
            .into_iter()
            .filter_map(js_text)
            .filter(|node| visible.contains(node))
            .collect();
        if let Some(index) = entries
            .iter()
            .position(|e| strict_eq(raw(e, "personId"), raw(p, "id")))
        {
            let mut merged: Vec<String> = entries[index]
                .get("nodes")
                .and_then(Value::as_array)
                .map(|nodes| {
                    nodes
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default();
            for node in node_list {
                if !merged.contains(&node) {
                    merged.push(node);
                }
            }
            set_field(&mut entries[index], "nodes", json!(merged));
            continue;
        }
        let account = users
            .iter()
            .find(|u| strict_eq(raw(u, "id"), raw(p, "user_id")));
        let email = account
            .and_then(|u| raw(u, "email"))
            .filter(|v| !v.is_null())
            .cloned()
            .unwrap_or_else(|| js_text_value(raw(p, "email")));
        entries.push(json!({
            "id": entry_key("person", &[&js_string(raw(p, "id"))]),
            "kind": "person",
            "label": js_string(raw(p, "legal_name")),
            "email": email,
            "userId": js_text_value(raw(p, "user_id")),
            "personId": js_string(raw(p, "id")),
            "connectionId": null,
            "externalId": null,
            "source": "ERPX",
            "status": js_string(raw(p, "status")),
            "account": if truthy(raw(p, "user_id")) { "ERPX account" } else { "No ERPX account" },
            "sync": "Local record",
            "nodes": if node_list.is_empty() { vec![root.clone()] } else { node_list },
        }));
    }
    // Workspace accounts still awaiting an employee profile (incl. owner).
    for u in &users {
        if entries
            .iter()
            .any(|e| strict_eq(raw(e, "userId"), raw(u, "id")))
        {
            continue;
        }
        entries.push(json!({
            "id": entry_key("account", &[&js_string(raw(u, "id"))]),
            "kind": "person",
            "label": raw(u, "name").cloned().unwrap_or(Value::Null),
            "email": raw(u, "email").cloned().unwrap_or(Value::Null),
            "userId": raw(u, "id").cloned().unwrap_or(Value::Null),
            "personId": null,
            "connectionId": null,
            "externalId": null,
            "source": "ERPX",
            "status": "Profile not linked",
            "account": "ERPX account",
            "sync": "Local record",
            "nodes": [root.clone()],
        }));
    }

    let visible_users: HashSet<String> = entries
        .iter()
        .filter_map(|e| raw(e, "userId").filter(|v| truthy(Some(v))))
        .map(|v| js_string(Some(v)))
        .collect();
    let visible_people: HashSet<String> = entries
        .iter()
        .filter_map(|e| raw(e, "personId").filter(|v| truthy(Some(v))))
        .map(|v| js_string(Some(v)))
        .collect();
    let identities: Vec<Value> = identities_decoded
        .into_iter()
        .filter(|i| {
            full_directory
                || visible_users.contains(&js_string(raw(i, "user_id")))
                || visible_people.contains(&js_string(raw(i, "person_id")))
        })
        .collect();
    let groups: Vec<Value> = if full_directory {
        groups_all
            .iter()
            .filter(|g| !truthy(raw(g, "preview")))
            .cloned()
            .collect()
    } else {
        Vec::new()
    };

    if full_directory {
        for c in &connections {
            let connection_id = js_string(raw(c, "id"));
            let connection_root = entry_key("connection", &[&connection_id]);
            let empty_hierarchy = json!({"containers": [], "placements": [], "groupEdges": []});
            let h: Value = snapshots
                .iter()
                .find(|s| strict_eq(raw(s, "connection_id"), raw(c, "id")))
                .and_then(|s| raw(s, "hierarchy_json"))
                .filter(|v| !v.is_null())
                .cloned()
                .unwrap_or(empty_hierarchy);
            let status: String = if !is_str(raw(c, "status"), "active") {
                js_string(raw(c, "status"))
            } else if !is_str(raw(c, "health"), "healthy")
                || js_number(raw(c, "last_sync_at")) <= (now_ms - 300_000) as f64
            {
                "stale".to_owned()
            } else {
                "synced".to_owned()
            };
            let provider = js_string(raw(c, "provider"));
            tree.push(json!({
                "id": connection_root,
                "parentId": null,
                "kind": "connection",
                "source": provider,
                "label": format!("{} · connection root", js_string(raw(c, "name"))),
                "status": status,
                "childCount": 0,
            }));
            let containers = rows_of(&h, "containers");
            let placements = rows_of(&h, "placements");
            let group_edges = rows_of(&h, "groupEdges");
            for n in &containers {
                let parent = if truthy(raw(n, "parentId")) {
                    entry_key(
                        "container",
                        &[&connection_id, &js_string(raw(n, "parentId"))],
                    )
                } else {
                    connection_root.clone()
                };
                tree.push(json!({
                    "id": entry_key("container", &[&connection_id, &js_string(raw(n, "externalId"))]),
                    "parentId": parent,
                    "kind": raw(n, "kind").cloned().unwrap_or(Value::Null),
                    "source": provider,
                    "label": raw(n, "name").cloned().unwrap_or(Value::Null),
                    "status": status,
                    "childCount": 0,
                }));
            }
            for g in groups
                .iter()
                .filter(|g| strict_eq(raw(g, "connection_id"), raw(c, "id")))
            {
                let external_id = js_string(raw(g, "external_id"));
                let group_id = entry_key("group", &[&connection_id, &external_id]);
                let container = placements
                    .iter()
                    .find(|p| {
                        is_str(raw(p, "kind"), "group")
                            && raw(p, "externalId").and_then(Value::as_str)
                                == Some(external_id.as_str())
                    })
                    .and_then(|p| raw(p, "containerId"))
                    .filter(|v| truthy(Some(v)))
                    .map(|v| js_string(Some(v)));
                let parent = match &container {
                    Some(container_id) => entry_key("container", &[&connection_id, container_id]),
                    None => connection_root.clone(),
                };
                tree.push(json!({
                    "id": group_id,
                    "parentId": parent,
                    "kind": "group",
                    "source": provider,
                    "label": js_string(raw(g, "name")),
                    "status": status,
                    "childCount": 0,
                }));
                entries.push(json!({
                    "id": group_id,
                    "kind": "group",
                    "label": js_string(raw(g, "name")),
                    "email": null,
                    "userId": null,
                    "personId": null,
                    "connectionId": connection_id,
                    "externalId": external_id,
                    "source": provider,
                    "status": "Read-only directory group",
                    "account": "Scoped ERPX mappings",
                    "sync": status,
                    "nodes": [group_id],
                }));
            }
            // Alias leaves represent direct membership without pretending a
            // group's OU is its parent group.
            for edge in &group_edges {
                let child = groups.iter().find(|g| {
                    strict_eq(raw(g, "connection_id"), raw(c, "id"))
                        && strict_eq(raw(g, "external_id"), raw(edge, "childId"))
                });
                if let Some(child) = child {
                    tree.push(json!({
                        "id": entry_key("membership", &[&connection_id, &js_string(raw(edge, "parentId")), &js_string(raw(edge, "childId"))]),
                        "parentId": entry_key("group", &[&connection_id, &js_string(raw(edge, "parentId"))]),
                        "kind": "nested-group",
                        "source": provider,
                        "label": js_string(raw(child, "name")),
                        "status": status,
                        "childCount": 0,
                    }));
                }
            }
        }
    }

    for identity in &identities {
        let person_index = entries.iter().position(|e| {
            is_str(raw(e, "kind"), "person")
                && ((truthy(raw(identity, "user_id"))
                    && strict_eq(raw(e, "userId"), raw(identity, "user_id")))
                    || (truthy(raw(identity, "person_id"))
                        && strict_eq(raw(e, "personId"), raw(identity, "person_id"))))
        });
        let identity_hierarchy: Option<Value> = snapshots
            .iter()
            .find(|s| strict_eq(raw(s, "connection_id"), raw(identity, "connection_id")))
            .and_then(|s| raw(s, "hierarchy_json"))
            .filter(|v| !v.is_null())
            .cloned();
        let container: Option<String> = identity_hierarchy
            .as_ref()
            .and_then(|h| {
                rows_of(h, "placements").into_iter().find(|p| {
                    is_str(raw(p, "kind"), "identity")
                        && strict_eq(raw(p, "externalId"), raw(identity, "external_id"))
                })
            })
            .and_then(|p| {
                raw(&p, "containerId")
                    .filter(|v| truthy(Some(v)))
                    .map(|v| js_string(Some(v)))
            });
        let identity_connection = js_string(raw(identity, "connection_id"));
        let identity_nodes: Vec<String> = if full_directory {
            let mut nodes_out = vec![match &container {
                Some(container_id) => entry_key("container", &[&identity_connection, container_id]),
                None => entry_key("connection", &[&identity_connection]),
            }];
            if let Some(groups_json) = raw(identity, "groups_json").and_then(Value::as_array) {
                for group_ref in groups_json {
                    nodes_out.push(entry_key(
                        "group",
                        &[&identity_connection, &js_string(Some(group_ref))],
                    ));
                }
            }
            nodes_out
        } else if let Some(index) = person_index {
            entries[index]
                .get("nodes")
                .and_then(Value::as_array)
                .map(|nodes| {
                    nodes
                        .iter()
                        .filter_map(Value::as_str)
                        .map(str::to_owned)
                        .collect()
                })
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let sync = if !is_str(raw(identity, "connection_status"), "active") {
            "Connection disabled"
        } else if !is_str(raw(identity, "health"), "healthy")
            || js_number(raw(identity, "observed_at")) <= (now_ms - 300_000) as f64
        {
            "Stale evidence"
        } else {
            "Synced"
        };
        if let Some(index) = person_index {
            set_field(
                &mut entries[index],
                "source",
                json!(format!("ERPX · {}", js_string(raw(identity, "provider")))),
            );
            set_field(&mut entries[index], "sync", json!(sync));
        }
        entries.push(json!({
            "id": entry_key("identity", &[&js_string(raw(identity, "id"))]),
            "kind": "identity",
            "label": js_string(raw(identity, "name")),
            "email": js_text_value(raw(identity, "email")),
            "userId": js_text_value(raw(identity, "user_id")),
            "personId": js_text_value(raw(identity, "person_id")),
            "connectionId": identity_connection,
            "externalId": js_string(raw(identity, "external_id")),
            "source": js_string(raw(identity, "provider")),
            "status": if truthy(raw(identity, "enabled")) { "Enabled" } else { "Disabled" },
            "account": if truthy(raw(identity, "user_id")) { "Linked ERPX account" } else { "No ERPX account" },
            "sync": sync,
            "nodes": identity_nodes,
        }));
    }

    for index in 0..tree.len() {
        let id = text(&tree[index], "id").unwrap_or_default();
        let count = tree
            .iter()
            .filter(|row| text(row, "parentId").as_deref() == Some(id.as_str()))
            .count();
        set_field(&mut tree[index], "childCount", json!(count));
    }
    let assignments: Vec<Value> = assignments_all
        .into_iter()
        .filter(|a| {
            actor.scope_kind == "holding" || visible.contains(&js_string(raw(a, "scope_node_id")))
        })
        .collect();
    for entry in entries.iter_mut() {
        if is_str(raw(entry, "kind"), "group") {
            continue;
        }
        let entry_user = raw(entry, "userId").cloned().unwrap_or(Value::Null);
        let grants: Vec<&Value> = assignments
            .iter()
            .filter(|a| strict_eq(raw(a, "user_id"), Some(&entry_user)))
            .collect();
        let access_status = if grants
            .iter()
            .any(|a| is_str(raw(a, "identity_status"), "suspended"))
        {
            "ERPX access suspended"
        } else if grants.iter().any(|a| truthy(raw(a, "active"))) {
            "Active ERPX access"
        } else {
            "No active ERPX access"
        };
        set_field(entry, "accessStatus", json!(access_status));
    }

    Ok(AccessData {
        tree,
        entries,
        assignments,
        root,
        full_directory,
        scope_kind: actor.scope_kind.clone(),
        scope_node_id: actor.scope_node_id.clone(),
        actor_user_id: actor.user_id.clone(),
        permissions: actor.permissions.clone(),
        overview,
        identities,
        snapshots,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> AccessData {
        AccessData {
            tree: vec![
                json!({"id":"root","parentId":null,"kind":"company"}),
                json!({"id":"dept-1","parentId":"root","kind":"department"}),
            ],
            entries: vec![
                json!({"id":"person:p-1","kind":"person","label":"Ada","email":"ada@x.test","userId":"u-1","personId":"p-1","nodes":["dept-1"]}),
                json!({"id":"person:p-2","kind":"person","label":"Bo","email":null,"userId":"u-2","personId":"p-2","nodes":["root"]}),
            ],
            assignments: vec![
                json!({"id":"as-1","user_id":"u-1","person_id":"p-1"}),
                json!({"id":"as-2","user_id":"u-1","person_id":"p-1"}),
            ],
            root: "root".into(),
            full_directory: false,
            scope_kind: "holding".into(),
            scope_node_id: None,
            actor_user_id: "u-9".into(),
            permissions: vec!["iam.manage".into()],
            overview: json!({
                "decisions":[{"assignmentId":"as-1","decision":"allow"}],
                "catalog":[],
                "roles":[
                    {"id":"r1","permissions":["iam.read"],"grantablePermissions":["iam.read"]},
                    {"id":"r2","permissions":["iam.read","secret"],"grantablePermissions":[]}
                ],
                "grantablePermissions":["iam.read"],
                "groups":[], "mappings":[]
            }),
            identities: vec![],
            snapshots: vec![],
        }
    }

    #[test]
    fn entries_filter_by_subtree_and_query() {
        let data = data();
        let page = access_entries(&data, Some("dept-1"), "", None).unwrap();
        assert_eq!(page["total"], json!(1));
        assert_eq!(page["items"][0]["label"], json!("Ada"));
        let searched = access_entries(&data, None, "ADA", None).unwrap();
        assert_eq!(searched["total"], json!(1));
        assert!(access_entries(&data, Some("gone"), "", None).is_err());
        let bad = access_entries(&data, None, "", Some("!!!")).unwrap_err();
        assert_eq!(bad.code, "INVALID_CURSOR");
    }

    #[test]
    fn detail_and_comparison_follow_retained_rules() {
        let data = data();
        let detail = access_detail(&data, "person:p-1").unwrap();
        assert_eq!(detail["assignments"].as_array().unwrap().len(), 2);
        assert_eq!(detail["decisions"].as_array().unwrap().len(), 1);
        assert!(access_detail(&data, "person:gone").is_err());

        let compared = access_comparison(&data, &["as-1".into()]).unwrap();
        assert_eq!(compared["assignments"].as_array().unwrap().len(), 1);
        // Two assignments for the same person are a context error.
        let err = access_comparison(&data, &["as-1".into(), "as-2".into()]).unwrap_err();
        assert_eq!(err.code, "COMPARISON_CONTEXT");
        let err = access_comparison(&data, &[]).unwrap_err();
        assert_eq!(err.code, "COMPARISON_LIMIT");
    }

    #[test]
    fn metadata_filters_roles_to_grantable() {
        let meta = access_metadata(&data());
        assert_eq!(meta["canManage"], json!(true));
        assert_eq!(meta["roles"].as_array().unwrap().len(), 1);
        assert_eq!(meta["roles"][0]["id"], json!("r1"));
    }

    #[test]
    fn keys_escape_like_encode_uri_component() {
        assert_eq!(entry_key("group", &["c 1", "g/2"]), "group:c%201:g%2F2");
        assert_eq!(decode_component("c%201"), "c 1");
    }

    const NOW: i64 = 1_700_000_000_000;

    fn actor(scope_kind: &str, scope_node: Option<&str>, permissions: &[&str]) -> AccessActor {
        AccessActor {
            company_id: "co-1".into(),
            user_id: "u-9".into(),
            assignment_id: "as-9".into(),
            permissions: permissions.iter().map(|p| p.to_string()).collect(),
            scope_kind: scope_kind.into(),
            scope_node_id: scope_node.map(str::to_owned),
        }
    }

    fn org_nodes() -> Vec<Value> {
        vec![
            json!({"id":"co-1","parent_id":null,"kind":"company","display_name":"Acme","status":"active"}),
            json!({"id":"br-1","parent_id":"co-1","kind":"branch","display_name":"North","status":"active"}),
            json!({"id":"br-2","parent_id":"co-1","kind":"branch","display_name":"South","status":"active"}),
            json!({"id":"dept-1","parent_id":"br-1","kind":"department","display_name":"Design","status":"active"}),
            json!({"id":"dept-2","parent_id":"br-1","kind":"department","display_name":"Build","status":"active"}),
            json!({"id":"dept-9","parent_id":"br-2","kind":"department","display_name":"Far","status":"active"}),
        ]
    }

    fn entry<'a>(data: &'a AccessData, id: &str) -> Option<&'a Value> {
        data.entries
            .iter()
            .find(|e| text(e, "id").as_deref() == Some(id))
    }

    #[test]
    fn assembly_holding_merges_people_and_links_accounts() {
        let who = actor("holding", None, &["iam.read"]);
        let overview = json!({
            "users": [
                {"id":"u-1","name":"Ada Lovelace","email":"ada@x.test"},
                {"id":"u-2","name":"Uma Unlinked","email":"uma@x.test"}
            ],
            "groups": [], "connections": [],
            "assignments": [
                {"id":"as-1","user_id":"u-1","scope_node_id":"dept-1","identity_status":"active","active":true,"modules_json":"[\"people\"]"},
                {"id":"as-2","user_id":"u-2","scope_node_id":"br-1","identity_status":"active","active":true,"modules_json":[]}
            ],
            "decisions": [], "catalog": [], "roles": [], "grantablePermissions": [], "mappings": []
        });
        let people = vec![
            json!({"id":"p-1","user_id":"u-1","legal_name":"Ada Lovelace","email":null,"status":"active","branch_id":"br-1","department_id":"dept-1"}),
            json!({"id":"p-1","user_id":"u-1","legal_name":"Ada Lovelace","email":null,"status":"active","branch_id":"br-1","department_id":"dept-2"}),
            json!({"id":"p-2","user_id":null,"legal_name":"Bo","email":"bo@x.test","status":"active","branch_id":"br-1","department_id":null}),
        ];
        let identities = vec![
            json!({"id":"i-1","user_id":"u-1","person_id":"p-1","connection_id":"c-1","external_id":"ext-ada","name":"Adasync","email":"ada@corp.test","enabled":true,"provider":"entra","health":"healthy","connection_status":"active","observed_at":NOW,"groups_json":"[\"g-1\"]"}),
            json!({"id":"i-2","user_id":"u-zzz","person_id":"p-zzz","connection_id":"c-1","external_id":"ext-gone","name":"Gone","email":null,"enabled":false,"provider":"entra","health":"healthy","connection_status":"active","observed_at":NOW,"groups_json":[]}),
        ];
        let data =
            assemble_access_data(&who, overview, org_nodes(), people, identities, vec![], NOW)
                .unwrap();
        assert_eq!(data.root, "co-1");
        assert!(!data.full_directory);
        let ada = entry(&data, "person:p-1").unwrap();
        assert_eq!(ada["email"], json!("ada@x.test"));
        assert_eq!(ada["nodes"], json!(["dept-1", "br-1", "dept-2"]));
        assert_eq!(ada["source"], json!("ERPX · entra"));
        assert_eq!(ada["sync"], json!("Synced"));
        assert_eq!(ada["accessStatus"], json!("Active ERPX access"));
        let bo = entry(&data, "person:p-2").unwrap();
        assert_eq!(bo["account"], json!("No ERPX account"));
        assert_eq!(bo["accessStatus"], json!("No active ERPX access"));
        let uma = entry(&data, "account:u-2").unwrap();
        assert_eq!(uma["status"], json!("Profile not linked"));
        assert_eq!(uma["accessStatus"], json!("Active ERPX access"));
        assert!(entry(&data, "identity:i-1").is_some());
        assert!(entry(&data, "identity:i-2").is_none());
        let identity = entry(&data, "identity:i-1").unwrap();
        assert_eq!(identity["nodes"], json!(["dept-1", "br-1", "dept-2"]));
        assert_eq!(data.identities.len(), 1);
        assert_eq!(data.identities[0]["groups_json"], json!(["g-1"]));
        assert_eq!(
            data.overview["assignments"][0]["modules_json"],
            json!(["people"])
        );
        let root_node = data
            .tree
            .iter()
            .find(|n| text(n, "id").as_deref() == Some("co-1"))
            .unwrap();
        assert_eq!(root_node["childCount"], json!(2));
        assert_eq!(data.tree.len(), 6);
    }

    #[test]
    fn assembly_branch_scope_limits_tree_people_and_assignments() {
        let who = actor("branch", Some("br-1"), &["iam.read"]);
        let overview = json!({
            "users": [{"id":"u-1","name":"Ada","email":"ada@x.test"}],
            "groups": [], "connections": [],
            "assignments": [
                {"id":"as-1","user_id":"u-1","scope_node_id":"dept-1","identity_status":"active","active":true,"modules_json":[]},
                {"id":"as-3","user_id":"u-3","scope_node_id":"br-2","identity_status":"active","active":true,"modules_json":[]}
            ],
            "decisions": [], "catalog": [], "roles": [], "grantablePermissions": [], "mappings": []
        });
        let people = vec![
            json!({"id":"p-1","user_id":"u-1","legal_name":"Ada","email":null,"status":"active","branch_id":"br-1","department_id":"dept-1"}),
            json!({"id":"p-3","user_id":"u-3","legal_name":"Far Away","email":"far@x.test","status":"active","branch_id":"br-2","department_id":"dept-9"}),
        ];
        let data =
            assemble_access_data(&who, overview, org_nodes(), people, vec![], vec![], NOW).unwrap();
        assert_eq!(data.root, "br-1");
        assert_eq!(data.tree.len(), 3);
        assert!(data.tree.iter().all(|n| text(n, "id").unwrap() != "co-1"));
        assert!(entry(&data, "person:p-1").is_some());
        assert!(entry(&data, "person:p-3").is_none());
        assert_eq!(data.assignments.len(), 1);
        assert_eq!(data.assignments[0]["id"], json!("as-1"));
    }

    #[test]
    fn assembly_full_directory_builds_connections_groups_and_aliases() {
        let who = actor("holding", None, &["iam.read", "iam.directory.manage"]);
        let overview = json!({
            "users": [{"id":"u-1","name":"Ada","email":"ada@x.test"}],
            "groups": [
                {"id":"grow-1","connection_id":"c-1","external_id":"g-1","name":"Engineering","preview":false},
                {"id":"grow-2","connection_id":"c-1","external_id":"g-2","name":"Preview Only","preview":true},
                {"id":"grow-3","connection_id":"c-2","external_id":"g-9","name":"External","preview":false}
            ],
            "connections": [
                {"id":"c-1","provider":"entra","name":"Entra","status":"active","health":"healthy","last_sync_at":NOW - 1000},
                {"id":"c-2","provider":"okta","name":"Okta","status":"paused","health":"healthy","last_sync_at":NOW}
            ],
            "assignments": [
                {"id":"as-1","user_id":"u-1","scope_node_id":"dept-1","identity_status":"suspended","active":true,"modules_json":[]}
            ],
            "decisions": [], "catalog": [], "roles": [], "grantablePermissions": [], "mappings": []
        });
        let people = vec![
            json!({"id":"p-1","user_id":"u-1","legal_name":"Ada","email":null,"status":"active","branch_id":"br-1","department_id":"dept-1"}),
        ];
        let identities = vec![
            json!({"id":"i-1","user_id":"u-1","person_id":"p-1","connection_id":"c-1","external_id":"ext-ada","name":"Adasync","email":null,"enabled":true,"provider":"entra","health":"healthy","connection_status":"active","observed_at":NOW,"groups_json":["g-1"]}),
            json!({"id":"i-2","user_id":"u-zzz","person_id":"p-zzz","connection_id":"c-1","external_id":"ext-stale","name":"Stale","email":null,"enabled":false,"provider":"entra","health":"healthy","connection_status":"active","observed_at":NOW - 999_999,"groups_json":[]}),
        ];
        let snapshots = vec![json!({
            "connection_id": "c-1",
            "hierarchy_json": "{\"containers\":[{\"externalId\":\"ou-1\",\"parentId\":null,\"kind\":\"ou\",\"name\":\"HQ OU\"}],\"placements\":[{\"kind\":\"group\",\"externalId\":\"g-1\",\"containerId\":\"ou-1\"},{\"kind\":\"identity\",\"externalId\":\"ext-ada\",\"containerId\":\"ou-1\"}],\"groupEdges\":[{\"parentId\":\"g-0\",\"childId\":\"g-1\"}]}"
        })];
        let data = assemble_access_data(
            &who,
            overview,
            org_nodes(),
            people,
            identities,
            snapshots,
            NOW,
        )
        .unwrap();
        assert!(data.full_directory);
        let ada = entry(&data, "person:p-1").unwrap();
        assert_eq!(ada["accessStatus"], json!("ERPX access suspended"));
        let connection = data
            .tree
            .iter()
            .find(|n| text(n, "id").as_deref() == Some("connection:c-1"))
            .unwrap();
        assert_eq!(connection["label"], json!("Entra · connection root"));
        assert_eq!(connection["status"], json!("synced"));
        let paused = data
            .tree
            .iter()
            .find(|n| text(n, "id").as_deref() == Some("connection:c-2"))
            .unwrap();
        assert_eq!(paused["status"], json!("paused"));
        assert!(data.tree.iter().any(|n| {
            text(n, "id").as_deref() == Some("container:c-1:ou-1")
                && text(n, "parentId").as_deref() == Some("connection:c-1")
        }));
        assert!(data.tree.iter().any(|n| {
            text(n, "id").as_deref() == Some("group:c-1:g-1")
                && text(n, "parentId").as_deref() == Some("container:c-1:ou-1")
        }));
        assert!(data.tree.iter().any(|n| {
            text(n, "id").as_deref() == Some("membership:c-1:g-0:g-1")
                && text(n, "kind").as_deref() == Some("nested-group")
        }));
        let group = entry(&data, "group:c-1:g-1").unwrap();
        assert_eq!(group["status"], json!("Read-only directory group"));
        assert_eq!(group["sync"], json!("synced"));
        assert!(group.get("accessStatus").is_none());
        assert!(entry(&data, "group:c-1:g-2").is_none());
        let identity = entry(&data, "identity:i-1").unwrap();
        assert_eq!(
            identity["nodes"],
            json!(["container:c-1:ou-1", "group:c-1:g-1"])
        );
        let stale = entry(&data, "identity:i-2").unwrap();
        assert_eq!(stale["sync"], json!("Stale evidence"));
        assert_eq!(stale["status"], json!("Disabled"));
        assert_eq!(data.snapshots.len(), 1);
        assert!(data.snapshots[0]["hierarchy_json"]["containers"].is_array());
    }

    #[test]
    fn assembly_requires_iam_read_and_a_visible_tree() {
        let denied = actor("holding", None, &["people.read"]);
        let overview = json!({"users": [], "groups": [], "connections": [], "assignments": []});
        let err = assemble_access_data(
            &denied,
            overview.clone(),
            org_nodes(),
            vec![],
            vec![],
            vec![],
            NOW,
        )
        .unwrap_err();
        assert_eq!(err.code, "PERMISSION_REQUIRED");

        let who = actor("holding", None, &["iam.read"]);
        let err =
            assemble_access_data(&who, overview, vec![], vec![], vec![], vec![], NOW).unwrap_err();
        assert_eq!(err.code, "ACCESS_OBJECT_NOT_FOUND");
    }
}
