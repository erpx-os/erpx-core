//! Composition assembly for `PeopleAccessDataPort` (register routes[3]
//! B1): ports TS `peopleAccessData`
//! (`modules/people-payroll/server/src/application/people-access.ts`)
//! onto the landed owner ports — IAM overview (identity-access),
//! organization access nodes (organization), directory identities and
//! hierarchies (control-plane SQL from `control_read_plan`), and the
//! People-owned people rows. The `iam.read` gate stays in the slice
//! HTTP layer (http.rs), as TS `authorize` ran before assembly.

use erpx_identity_access_server::public::iam_overview_pg::PgIamOverview;
use erpx_organization_server::public::native_lane_24::{
    EvaluationFactsReader, FactsQuery, ORG_ACCESS_NODES, PgEvaluationFacts, ReadResult,
};
use erpx_people_payroll_server::public::native_r3_people_access::{
    AccessActor, AccessData, AccessFuture, PeopleAccessDataPort, PeopleAccessPeopleRead,
    PgPeopleAccessPeopleRead,
};
use erpx_people_payroll_server::public::native_r3_people_core::{IamOverviewPort, PeopleCoreActor};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// $1 forms of the control_read_plan retained SQL (identity plane runs
/// on the control pool, like `PgIamOverview`'s console reads).
const SQL_ACCESS_IDENTITIES: &str = "SELECT to_jsonb(x) row_json FROM (SELECT i.*,c.provider,c.health,c.status connection_status,c.last_sync_at FROM iam_identities i JOIN iam_connections c ON c.id=i.connection_id AND c.company_id=i.company_id WHERE i.company_id=$1) x";
const SQL_ACCESS_HIERARCHIES: &str = "SELECT to_jsonb(x) row_json FROM (SELECT h.* FROM iam_directory_hierarchies h JOIN iam_connections c ON c.id=h.connection_id WHERE c.company_id=$1) x";

pub struct PeopleAccessData {
    overview: PgIamOverview,
    nodes: PgEvaluationFacts,
    people: Arc<dyn PeopleAccessPeopleRead>,
    control: DatabasePool,
}

impl PeopleAccessData {
    pub fn bind(holding: DatabasePool, control: DatabasePool) -> Self {
        Self {
            overview: PgIamOverview::new(holding.clone(), control.clone()),
            nodes: PgEvaluationFacts::new(holding.clone()),
            people: Arc::new(PgPeopleAccessPeopleRead::new(holding)),
            control,
        }
    }

    fn core_actor(actor: &AccessActor) -> PeopleCoreActor {
        PeopleCoreActor {
            company_id: actor.company_id.clone(),
            user_id: actor.user_id.clone(),
            assignment_id: Some(actor.assignment_id.clone()),
            role: None,
            branch_id: (actor.scope_kind == "branch")
                .then(|| actor.scope_node_id.clone())
                .flatten(),
            department_id: (actor.scope_kind == "department")
                .then(|| actor.scope_node_id.clone())
                .flatten(),
            holding_id: None,
            permissions: actor.permissions.clone(),
            session_id: None,
        }
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn unavailable() -> BusinessError {
    erpx_people_payroll_server::public::native_r3_people_access::unavailable()
}

fn missing() -> BusinessError {
    erpx_people_payroll_server::public::native_r3_people_access::missing()
}

fn text_of(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::String(s) => Some(s.clone()),
        other => Some(other.to_string()),
    }
}

fn field<'a>(row: &'a Value, key: &str) -> Option<&'a Value> {
    row.as_object().and_then(|m| m.get(key))
}

fn text_field(row: &Value, key: &str) -> Option<String> {
    field(row, key).and_then(text_of)
}

fn num_field(row: &Value, key: &str) -> i64 {
    match field(row, key) {
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0),
        Some(Value::String(s)) => s.parse().unwrap_or(0),
        _ => 0,
    }
}

/// JS `encodeURIComponent` (unreserved set incl. `!'()*~`).
fn encode_component(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*'
            | b'\'' | b'(' | b')' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn key(kind: &str, ids: &[&str]) -> String {
    let mut s = String::from(kind);
    for id in ids {
        s.push(':');
        s.push_str(&encode_component(id));
    }
    s
}

/// TS `descendants`: fixpoint closure including the root itself.
fn descendants<'a>(nodes: &'a [Value], root: &str) -> HashSet<String> {
    let mut found: HashSet<String> = [root.to_owned()].into_iter().collect();
    loop {
        let mut changed = false;
        for n in nodes {
            let id = text_field(n, "id").unwrap_or_default();
            if let Some(parent) = text_field(n, "parentId") {
                if found.contains(&parent) && !found.contains(&id) {
                    found.insert(id);
                    changed = true;
                }
            }
        }
        if !changed {
            return found;
        }
    }
}

fn decode_json_value(v: &Value) -> Value {
    match v {
        Value::String(s) => serde_json::from_str(s).unwrap_or(Value::Null),
        other => other.clone(),
    }
}

fn hierarchy_of(snapshot: &Value) -> Value {
    match field(snapshot, "hierarchy_json") {
        Some(v) => {
            let decoded = decode_json_value(v);
            if decoded.is_object() {
                decoded
            } else {
                json!({ "containers": [], "placements": [], "groupEdges": [] })
            }
        }
        None => json!({ "containers": [], "placements": [], "groupEdges": [] }),
    }
}

fn groups_json_of(row: &Value) -> Vec<String> {
    match field(row, "groups_json") {
        Some(Value::Array(items)) => items.iter().filter_map(text_of).collect(),
        Some(Value::String(s)) => serde_json::from_str::<Vec<String>>(s).unwrap_or_default(),
        _ => Vec::new(),
    }
}

impl PeopleAccessDataPort for PeopleAccessData {
    fn data<'a>(&'a self, actor: &'a AccessActor) -> AccessFuture<'a, AccessData> {
        Box::pin(async move {
            let full_directory = actor.scope_kind == "holding"
                && actor.permissions.iter().any(|p| p == "iam.directory.manage");
            let overview = self.overview.overview(&Self::core_actor(actor)).await?;
            let users = overview
                .get("users")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let node_rows = match self
                .nodes
                .read(FactsQuery {
                    company: actor.company_id.clone(),
                    kind: ORG_ACCESS_NODES.to_owned(),
                    values: Vec::new(),
                })
                .await?
            {
                ReadResult::AccessNodes(rows) => rows,
                _ => return Err(unavailable()),
            };
            let all_nodes: Vec<Value> = node_rows
                .iter()
                .map(|n| {
                    json!({
                        "id": n.id,
                        "parentId": n.parent_id,
                        "kind": n.kind,
                        "label": n.display_name,
                        "source": "ERPX",
                        "status": n.status,
                        "childCount": 0,
                    })
                })
                .collect();
            let visible: HashSet<String> = if actor.scope_kind == "holding" {
                all_nodes.iter().filter_map(|n| text_field(n, "id")).collect()
            } else {
                descendants(&all_nodes, actor.scope_node_id.as_deref().unwrap_or(""))
            };
            let mut tree: Vec<Map<String, Value>> = Vec::new();
            for n in &all_nodes {
                let id = text_field(n, "id").unwrap_or_default();
                if !visible.contains(&id) {
                    continue;
                }
                let mut row = n.as_object().cloned().unwrap_or_default();
                let parent_ok = text_field(n, "parentId")
                    .is_some_and(|p| visible.contains(&p));
                if !parent_ok {
                    row.insert("parentId".into(), Value::Null);
                }
                tree.push(row);
            }
            if tree.is_empty() {
                return Err(missing());
            }
            let root = tree
                .iter()
                .find(|n| n.get("parentId") == Some(&Value::Null))
                .and_then(|n| text_field(&Value::Object(n.clone()), "id"))
                .unwrap_or_default();
            let people_rows = self.people.people(&actor.company_id).await?;
            let people: Vec<&Value> = people_rows
                .iter()
                .filter(|p| {
                    actor.scope_kind == "holding"
                        || visible.contains(&text_field(p, "department_id").unwrap_or_else(|| "undefined".into()))
                        || visible.contains(&text_field(p, "branch_id").unwrap_or_else(|| "undefined".into()))
                })
                .collect();
            let mut entries: Vec<Map<String, Value>> = Vec::new();
            for p in &people {
                let person_id = text_field(p, "id").unwrap_or_default();
                let mut nodes: Vec<String> = Vec::new();
                for scope_key in ["department_id", "branch_id"] {
                    if let Some(v) = text_field(p, scope_key) {
                        if visible.contains(&v) && !nodes.contains(&v) {
                            nodes.push(v);
                        }
                    }
                }
                if let Some(old) = entries
                    .iter_mut()
                    .find(|e| e.get("personId") == field(p, "id"))
                {
                    let merged: Vec<Value> = {
                        let existing: Vec<String> = old
                            .get("nodes")
                            .and_then(Value::as_array)
                            .map(|a| a.iter().filter_map(text_of).collect())
                            .unwrap_or_default();
                        let mut all = existing;
                        for n in &nodes {
                            if !all.contains(n) {
                                all.push(n.clone());
                            }
                        }
                        all.into_iter().map(Value::String).collect()
                    };
                    old.insert("nodes".into(), Value::Array(merged));
                    continue;
                }
                let user_id = text_field(p, "user_id");
                let account = user_id.as_ref().and_then(|uid| {
                    users.iter().find(|u| text_field(u, "id").as_deref() == Some(uid.as_str()))
                });
                let email = account
                    .and_then(|u| text_field(u, "email"))
                    .or_else(|| text_field(p, "email"));
                entries.push(json!({
                    "id": key("person", &[&person_id]),
                    "kind": "person",
                    "label": text_field(p, "legal_name").unwrap_or_default(),
                    "email": email,
                    "userId": user_id,
                    "personId": person_id,
                    "connectionId": Value::Null,
                    "externalId": Value::Null,
                    "source": "ERPX",
                    "status": text_field(p, "status").unwrap_or_default(),
                    "account": if text_field(p, "user_id").is_some() { "ERPX account" } else { "No ERPX account" },
                    "sync": "Local record",
                    "nodes": if nodes.is_empty() { vec![root.clone()] } else { nodes }.into_iter().map(Value::String).collect::<Vec<_>>(),
                }).as_object().cloned().unwrap_or_default());
            }
            for u in &users {
                let uid = text_field(u, "id").unwrap_or_default();
                if entries.iter().any(|e| e.get("userId") == Some(&Value::String(uid.clone()))) {
                    continue;
                }
                entries.push(json!({
                    "id": key("account", &[&uid]),
                    "kind": "person",
                    "label": text_field(u, "name").unwrap_or_default(),
                    "email": text_field(u, "email"),
                    "userId": uid,
                    "personId": Value::Null,
                    "connectionId": Value::Null,
                    "externalId": Value::Null,
                    "source": "ERPX",
                    "status": "Profile not linked",
                    "account": "ERPX account",
                    "sync": "Local record",
                    "nodes": [root.clone()],
                }).as_object().cloned().unwrap_or_default());
            }
            let visible_users: HashSet<String> = entries
                .iter()
                .filter_map(|e| e.get("userId").and_then(text_of))
                .collect();
            let visible_people: HashSet<String> = entries
                .iter()
                .filter_map(|e| e.get("personId").and_then(text_of))
                .collect();
            let mut control_conn = self
                .control
                .raw()
                .acquire()
                .await
                .map_err(|_| unavailable())?;
            let identity_rows: Vec<Value> = sqlx::query(SQL_ACCESS_IDENTITIES)
                .bind(&actor.company_id)
                .fetch_all(&mut *control_conn)
                .await
                .map_err(|_| unavailable())?
                .iter()
                .map(|r| {
                    use sqlx::Row;
                    r.try_get::<Value, _>("row_json").unwrap_or(Value::Null)
                })
                .collect();
            let identities: Vec<Value> = identity_rows
                .into_iter()
                .filter(|i| {
                    full_directory
                        || visible_users.contains(&text_field(i, "user_id").unwrap_or_default())
                        || visible_people.contains(&text_field(i, "person_id").unwrap_or_default())
                })
                .collect();
            let snapshots: Vec<Value> = if full_directory {
                sqlx::query(SQL_ACCESS_HIERARCHIES)
                    .bind(&actor.company_id)
                    .fetch_all(&mut *control_conn)
                    .await
                    .map_err(|_| unavailable())?
                    .iter()
                    .map(|r| {
                        use sqlx::Row;
                        r.try_get::<Value, _>("row_json").unwrap_or(Value::Null)
                    })
                    .collect()
            } else {
                Vec::new()
            };
            drop(control_conn);
            let connections = overview
                .get("connections")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let groups_all = overview
                .get("groups")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let groups: Vec<Value> = if full_directory {
                groups_all
                    .iter()
                    .filter(|g| field(g, "preview") != Some(&Value::Bool(true)))
                    .cloned()
                    .collect()
            } else {
                Vec::new()
            };
            let now = now_ms();
            if full_directory {
                for c in &connections {
                    let connection_id = text_field(c, "id").unwrap_or_default();
                    let connection_root = key("connection", &[&connection_id]);
                    let h = snapshots
                        .iter()
                        .find(|h| text_field(h, "connection_id").as_deref() == Some(connection_id.as_str()))
                        .map(hierarchy_of)
                        .unwrap_or_else(|| json!({ "containers": [], "placements": [], "groupEdges": [] }));
                    let status = if text_field(c, "status").as_deref() != Some("active") {
                        text_field(c, "status").unwrap_or_default()
                    } else if text_field(c, "health").as_deref() != Some("healthy")
                        || num_field(c, "last_sync_at") <= now - 300_000
                    {
                        "stale".to_owned()
                    } else {
                        "synced".to_owned()
                    };
                    let provider = text_field(c, "provider").unwrap_or_default();
                    tree.push(json!({
                        "id": connection_root,
                        "parentId": Value::Null,
                        "kind": "connection",
                        "source": provider,
                        "label": format!("{} · connection root", text_field(c, "name").unwrap_or_default()),
                        "status": status,
                        "childCount": 0,
                    }).as_object().cloned().unwrap_or_default());
                    let containers = h.get("containers").and_then(Value::as_array).cloned().unwrap_or_default();
                    for n in &containers {
                        let parent = text_field(n, "parentId");
                        tree.push(json!({
                            "id": key("container", &[&connection_id, &text_field(n, "externalId").unwrap_or_default()]),
                            "parentId": match &parent {
                                Some(p) => Value::String(key("container", &[&connection_id, p])),
                                None => Value::String(connection_root.clone()),
                            },
                            "kind": text_field(n, "kind").unwrap_or_default(),
                            "source": provider,
                            "label": text_field(n, "name").unwrap_or_default(),
                            "status": status,
                            "childCount": 0,
                        }).as_object().cloned().unwrap_or_default());
                    }
                    let placements = h.get("placements").and_then(Value::as_array).cloned().unwrap_or_default();
                    for g in groups.iter().filter(|g| text_field(g, "connection_id").as_deref() == Some(connection_id.as_str())) {
                        let external_id = text_field(g, "external_id").unwrap_or_default();
                        let gid = key("group", &[&connection_id, &external_id]);
                        let container = placements.iter()
                            .find(|pl| text_field(pl, "kind").as_deref() == Some("group") && text_field(pl, "externalId").as_deref() == Some(external_id.as_str()))
                            .and_then(|pl| text_field(pl, "containerId"));
                        tree.push(json!({
                            "id": gid,
                            "parentId": match &container {
                                Some(p) => Value::String(key("container", &[&connection_id, p])),
                                None => Value::String(connection_root.clone()),
                            },
                            "kind": "group",
                            "source": provider,
                            "label": text_field(g, "name").unwrap_or_default(),
                            "status": status,
                            "childCount": 0,
                        }).as_object().cloned().unwrap_or_default());
                        entries.push(json!({
                            "id": gid,
                            "kind": "group",
                            "label": text_field(g, "name").unwrap_or_default(),
                            "email": Value::Null,
                            "userId": Value::Null,
                            "personId": Value::Null,
                            "connectionId": connection_id,
                            "externalId": external_id,
                            "source": provider,
                            "status": "Read-only directory group",
                            "account": "Scoped ERPX mappings",
                            "sync": status,
                            "nodes": [gid],
                        }).as_object().cloned().unwrap_or_default());
                    }
                    let edges = h.get("groupEdges").and_then(Value::as_array).cloned().unwrap_or_default();
                    for edge in &edges {
                        let child_id = text_field(edge, "childId").unwrap_or_default();
                        let parent_id = text_field(edge, "parentId").unwrap_or_default();
                        if let Some(child) = groups.iter().find(|g| {
                            text_field(g, "connection_id").as_deref() == Some(connection_id.as_str())
                                && text_field(g, "external_id").as_deref() == Some(child_id.as_str())
                        }) {
                            tree.push(json!({
                                "id": key("membership", &[&connection_id, &parent_id, &child_id]),
                                "parentId": key("group", &[&connection_id, &parent_id]),
                                "kind": "nested-group",
                                "source": provider,
                                "label": text_field(child, "name").unwrap_or_default(),
                                "status": status,
                                "childCount": 0,
                            }).as_object().cloned().unwrap_or_default());
                        }
                    }
                }
            }
            for i in &identities {
                let i_user = text_field(i, "user_id");
                let i_person = text_field(i, "person_id");
                let person_idx = entries.iter().position(|e| {
                    e.get("kind") == Some(&Value::String("person".into()))
                        && ((i_user.is_some() && e.get("userId").and_then(text_of) == i_user)
                            || (i_person.is_some() && e.get("personId").and_then(text_of) == i_person))
                });
                let conn_id = text_field(i, "connection_id").unwrap_or_default();
                let h = snapshots
                    .iter()
                    .find(|h| text_field(h, "connection_id").as_deref() == Some(conn_id.as_str()))
                    .map(hierarchy_of);
                let container = h.as_ref().and_then(|h| {
                    h.get("placements")
                        .and_then(Value::as_array)
                        .and_then(|pls| {
                            pls.iter().find(|pl| {
                                text_field(pl, "kind").as_deref() == Some("identity")
                                    && text_field(pl, "externalId") == text_field(i, "external_id")
                            })
                        })
                        .and_then(|pl| text_field(pl, "containerId"))
                });
                let i_groups = groups_json_of(i);
                let nodes: Vec<String> = if full_directory {
                    let mut v = vec![match &container {
                        Some(p) => key("container", &[&conn_id, p]),
                        None => key("connection", &[&conn_id]),
                    }];
                    for g in &i_groups {
                        v.push(key("group", &[&conn_id, g]));
                    }
                    v
                } else {
                    person_idx
                        .map(|idx| {
                            entries[idx]
                                .get("nodes")
                                .and_then(Value::as_array)
                                .map(|a| a.iter().filter_map(text_of).collect())
                                .unwrap_or_default()
                        })
                        .unwrap_or_default()
                };
                let sync = if text_field(i, "connection_status").as_deref() != Some("active") {
                    "Connection disabled".to_owned()
                } else if text_field(i, "health").as_deref() != Some("healthy")
                    || num_field(i, "observed_at") <= now - 300_000
                {
                    "Stale evidence".to_owned()
                } else {
                    "Synced".to_owned()
                };
                if let Some(idx) = person_idx {
                    entries[idx].insert(
                        "source".into(),
                        Value::String(format!("ERPX · {}", text_field(i, "provider").unwrap_or_default())),
                    );
                    entries[idx].insert("sync".into(), Value::String(sync.clone()));
                }
                entries.push(json!({
                    "id": key("identity", &[&text_field(i, "id").unwrap_or_default()]),
                    "kind": "identity",
                    "label": text_field(i, "name").unwrap_or_default(),
                    "email": text_field(i, "email"),
                    "userId": i_user,
                    "personId": i_person,
                    "connectionId": conn_id,
                    "externalId": text_field(i, "external_id").unwrap_or_default(),
                    "source": text_field(i, "provider").unwrap_or_default(),
                    "status": if field(i, "enabled") == Some(&Value::Bool(true)) { "Enabled" } else { "Disabled" },
                    "account": if text_field(i, "user_id").is_some() { "Linked ERPX account" } else { "No ERPX account" },
                    "sync": sync,
                    "nodes": nodes.into_iter().map(Value::String).collect::<Vec<_>>(),
                }).as_object().cloned().unwrap_or_default());
            }
            for idx in 0..tree.len() {
                let id = tree[idx].get("id").cloned().unwrap_or(Value::Null);
                let count = tree
                    .iter()
                    .filter(|n| n.get("parentId") == Some(&id))
                    .count();
                tree[idx].insert("childCount".into(), json!(count));
            }
            let assignments_all = overview
                .get("assignments")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let assignments: Vec<Value> = assignments_all
                .iter()
                .filter(|a| {
                    actor.scope_kind == "holding"
                        || visible.contains(&text_field(a, "scope_node_id").unwrap_or_default())
                })
                .cloned()
                .collect();
            for e in entries.iter_mut() {
                if e.get("kind") == Some(&Value::String("group".into())) {
                    continue;
                }
                let uid = e.get("userId").and_then(text_of);
                let grants: Vec<&Value> = assignments
                    .iter()
                    .filter(|a| text_field(a, "user_id") == uid && uid.is_some())
                    .collect();
                let status = if grants
                    .iter()
                    .any(|a| text_field(a, "identity_status").as_deref() == Some("suspended"))
                {
                    "ERPX access suspended"
                } else if grants.iter().any(|a| field(a, "active") == Some(&Value::Bool(true))) {
                    "Active ERPX access"
                } else {
                    "No active ERPX access"
                };
                e.insert("accessStatus".into(), Value::String(status.into()));
            }
            Ok(AccessData {
                tree: tree.into_iter().map(Value::Object).collect(),
                entries: entries.into_iter().map(Value::Object).collect(),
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
        })
    }
}
