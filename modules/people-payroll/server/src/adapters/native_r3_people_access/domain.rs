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
    if let Some(raw_cursor) = cursor {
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
}
