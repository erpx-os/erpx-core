//! People render snapshot projection (Company-scoped GET reads).
//!
//! Pure merge of the owner rows the TypeScript snapshot reader used to
//! assemble on the caller's Holding transaction. Row values arrive as
//! `serde_json::Value` objects carrying the exact camelCase aliases of the
//! retired plan statements, so the projection stays byte-compatible with
//! the former `people-access.ts` output.
use crate::domain::permission_catalog::{
    PermissionAvailability, PermissionCatalog, PermissionNamespace,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

#[derive(Clone, Debug)]
pub struct PeopleSnapshotScope {
    pub company_id: String,
    pub assignment_id: String,
    pub scope_kind: String,
    pub permissions: Vec<String>,
    pub grantable_permissions: Vec<String>,
    pub now: i64,
}

fn text(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}
fn field(row: &Value, key: &str) -> Value {
    row.get(key).cloned().unwrap_or(Value::Null)
}
fn string_list(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}
fn has_permission(
    catalog: &PermissionCatalog,
    scope: &PeopleSnapshotScope,
    permission: &str,
) -> bool {
    let Some(definition) = catalog.definition(permission) else {
        return false;
    };
    if definition.availability != PermissionAvailability::Live {
        return false;
    }
    if let Some(scopes) = &definition.permitted_scopes
        && !scopes.iter().any(|value| value == &scope.scope_kind)
    {
        return false;
    }
    if definition.identity_based {
        return true;
    }
    scope.permissions.iter().any(|value| value == permission)
}

/// Subjects after classification/linking, plus missing Control user ids.
pub fn classify_subjects(
    scope: &PeopleSnapshotScope,
    internal: &[Value],
    external: &[Value],
    members: &[Value],
    internal_subjects: &[Value],
    assignments: &[Value],
) -> (Vec<Value>, Vec<String>) {
    let employee_id = |person_id: &str| format!("employee:{person_id}");
    let mut subjects: Vec<Value> = internal
        .iter()
        .map(|person| {
            let person_id = text(person, "personId").unwrap_or_default();
            let status = internal_subjects
                .iter()
                .find(|row| text(row, "id").as_deref() == Some(employee_id(&person_id).as_str()))
                .map(|row| field(row, "status"))
                .unwrap_or_else(|| field(person, "status"));
            json!({
                "id": employee_id(&person_id),
                "name": field(person, "name"),
                "email": field(person, "email"),
                "kind": "internal",
                "userId": field(person, "userId"),
                "personId": person_id,
                "departmentId": field(person, "departmentId"),
                "organizationId": Value::Null,
                "teamId": Value::Null,
                "sponsorPersonId": Value::Null,
                "expiresAt": Value::Null,
                "status": status,
                "version": 0,
            })
        })
        .collect();
    subjects.extend(external.iter().cloned());
    for row in internal_subjects
        .iter()
        .filter(|row| row.get("person_id").is_none_or(Value::is_null))
    {
        let user_id = text(row, "user_id");
        let linked = user_id.as_deref().is_some_and(|id| {
            subjects
                .iter()
                .any(|s| text(s, "userId").as_deref() == Some(id))
        });
        if linked {
            continue;
        }
        subjects.push(json!({
            "id": field(row, "id"),
            "name": field(row, "name"),
            "email": field(row, "email"),
            "kind": "unclassified",
            "userId": field(row, "user_id"),
            "personId": Value::Null,
            "departmentId": Value::Null,
            "organizationId": Value::Null,
            "teamId": Value::Null,
            "sponsorPersonId": Value::Null,
            "expiresAt": Value::Null,
            "status": field(row, "status"),
            "version": field(row, "version"),
        }));
    }
    for subject in &mut subjects {
        let kind = text(subject, "kind").unwrap_or_default();
        let classification = if kind == "internal" {
            "employee".to_owned()
        } else {
            kind.clone()
        };
        subject
            .as_object_mut()
            .expect("subject object")
            .insert("classification".into(), json!(classification));
        let person_id = text(subject, "personId");
        let mut linked: BTreeSet<String> = BTreeSet::new();
        if let Some(user_id) = text(subject, "userId") {
            linked.insert(user_id);
        }
        if let Some(person_id) = &person_id {
            for person in internal
                .iter()
                .filter(|p| text(p, "personId").as_deref() == Some(person_id.as_str()))
            {
                if let Some(user_id) = text(person, "userId") {
                    linked.insert(user_id);
                }
            }
            for member in members
                .iter()
                .filter(|m| text(m, "person_id").as_deref() == Some(person_id.as_str()))
            {
                if let Some(user_id) = text(member, "user_id") {
                    linked.insert(user_id);
                }
            }
        }
        let account_source = match text(subject, "userId") {
            None => Value::Null,
            Some(user_id) => {
                let directory = members.iter().any(|m| {
                    text(m, "user_id").as_deref() == Some(user_id.as_str())
                        && text(m, "login_policy").as_deref() == Some("directory")
                });
                json!(if directory { "directory" } else { "local" })
            }
        };
        let object = subject.as_object_mut().expect("subject object");
        object.insert(
            "linkedUserIds".into(),
            json!(linked.into_iter().collect::<Vec<_>>()),
        );
        object.insert("accountSource".into(), account_source);
    }
    let _ = scope;
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut missing: Vec<String> = Vec::new();
    let candidates = assignments
        .iter()
        .filter_map(|row| text(row, "userId"))
        .chain(members.iter().filter_map(|row| text(row, "user_id")));
    for user_id in candidates {
        if !seen.insert(user_id.clone()) {
            continue;
        }
        let linked = subjects.iter().any(|subject| {
            subject
                .get("linkedUserIds")
                .and_then(Value::as_array)
                .is_some_and(|ids| ids.iter().any(|id| id.as_str() == Some(user_id.as_str())))
        });
        if !linked {
            missing.push(user_id);
        }
    }
    (subjects, missing)
}

fn account_subject_id(company_id: &str, user_id: &str) -> String {
    let encoded = serde_json::to_string(&[company_id, user_id]).unwrap_or_default();
    let digest = Sha256::digest(encoded.as_bytes());
    format!("account:{}", &hex::encode(digest)[..40])
}

pub struct AccessSnapshotInput<'a> {
    pub scope: &'a PeopleSnapshotScope,
    pub catalog: &'a PermissionCatalog,
    pub subjects: Vec<Value>,
    pub employees: &'a [Value],
    pub members: &'a [Value],
    pub control_accounts: &'a [Value],
    pub organizations: Vec<Value>,
    pub teams: Vec<Value>,
    pub units: Vec<Value>,
    pub roles: &'a [Value],
    pub assignments: Vec<Value>,
    pub authorizing_until: i64,
}

/// Full People access render snapshot from classified subjects.
pub fn render_access_snapshot(
    input: AccessSnapshotInput<'_>,
) -> Value {
    let AccessSnapshotInput {
        scope,
        catalog,
        mut subjects,
        employees,
        members,
        control_accounts,
        organizations,
        teams,
        units,
        roles,
        assignments,
        authorizing_until,
    } = input;
    for account in control_accounts {
        let account_id = text(account, "id").unwrap_or_default();
        let person_id = members
            .iter()
            .find(|m| text(m, "user_id").as_deref() == Some(account_id.as_str()))
            .and_then(|m| text(m, "person_id"));
        let employee = person_id.as_ref().and_then(|person_id| {
            employees
                .iter()
                .find(|p| text(p, "personId").as_deref() == Some(person_id.as_str()))
        });
        let (kind, classification, department_id) = match employee {
            Some(person) => ("internal", "employee", field(person, "departmentId")),
            None => ("unclassified", "unclassified", Value::Null),
        };
        let directory = members.iter().any(|m| {
            text(m, "user_id").as_deref() == Some(account_id.as_str())
                && text(m, "login_policy").as_deref() == Some("directory")
        });
        subjects.push(json!({
            "id": account_subject_id(&scope.company_id, &account_id),
            "name": field(account, "name"),
            "email": field(account, "email"),
            "userId": account_id,
            "personId": person_id,
            "kind": kind,
            "classification": classification,
            "linkedUserIds": [account_id],
            "accountSource": if directory { "directory" } else { "local" },
            "departmentId": department_id,
            "organizationId": Value::Null,
            "teamId": Value::Null,
            "sponsorPersonId": Value::Null,
            "expiresAt": Value::Null,
            "status": "active",
            "version": 0,
        }));
    }
    let ceiling: BTreeSet<&str> = scope
        .grantable_permissions
        .iter()
        .map(String::as_str)
        .collect();
    let roles: Vec<Value> = roles
        .iter()
        .filter_map(|row| {
            let permissions = string_list(&field(row, "permissions"));
            let grantable = string_list(&field(row, "grantable"));
            let held = permissions
                .iter()
                .chain(&grantable)
                .all(|permission| ceiling.contains(permission.as_str()))
                && !permissions.iter().any(|p| p == "company.owner")
                && !permissions.iter().any(|p| p == "iam.recovery");
            held.then(|| {
                json!({
                    "id": field(row, "id"),
                    "name": field(row, "name"),
                    "builtIn": field(row, "builtIn"),
                    "revision": field(row, "revision"),
                    "permissions": permissions,
                    "grantablePermissions": grantable,
                    "scopes": field(row, "scopes"),
                })
            })
        })
        .collect();
    let permissions: Vec<Value> = catalog
        .definitions()
        .iter()
        .filter(|definition| {
            definition.availability == PermissionAvailability::Live
                && definition.namespace == PermissionNamespace::Customer
                && ceiling.contains(definition.id.as_str())
                && definition.id != "company.owner"
                && definition.id != "iam.recovery"
        })
        .map(|definition| json!({"id": definition.id, "label": definition.label}))
        .collect();
    json!({
        "subjects": subjects,
        "organizations": organizations,
        "teams": teams,
        "units": units,
        "roles": roles,
        "permissions": permissions,
        "assignments": assignments,
        "canApply": has_permission(catalog, scope, "iam.access.apply"),
        "authorizingUntil": authorizing_until,
    })
}

/// Relationships-only projection of the full render snapshot.
pub fn render_relationships_snapshot(access: &Value, can_manage: bool) -> Value {
    json!({
        "subjects": field(access, "subjects"),
        "organizations": field(access, "organizations"),
        "teams": field(access, "teams"),
        "units": field(access, "units"),
        "canManage": can_manage,
    })
}

pub fn can_manage_relationships(scope: &PeopleSnapshotScope, catalog: &PermissionCatalog) -> bool {
    has_permission(catalog, scope, "people.relationships.manage")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::permission_catalog::permission_catalog;

    fn scope() -> PeopleSnapshotScope {
        PeopleSnapshotScope {
            company_id: "company-1".into(),
            assignment_id: "assignment-1".into(),
            scope_kind: "holding".into(),
            permissions: vec![
                "iam.read".into(),
                "iam.access.apply".into(),
                "people.relationships.manage".into(),
            ],
            grantable_permissions: vec!["iam.read".into(), "iam.access.apply".into()],
            now: 1_000,
        }
    }

    #[test]
    fn classifies_employee_and_links_member_accounts() {
        let internal = vec![
            json!({"personId":"person-1","name":"Ada","email":"ada@example.test","userId":"user-1","departmentId":"dept-1","status":"active"}),
        ];
        let members =
            vec![json!({"user_id":"user-2","person_id":"person-1","login_policy":"directory"})];
        let (subjects, missing) = classify_subjects(&scope(), &internal, &[], &members, &[], &[]);
        assert_eq!(subjects.len(), 1);
        assert_eq!(subjects[0]["id"], "employee:person-1");
        assert_eq!(subjects[0]["classification"], "employee");
        assert_eq!(subjects[0]["linkedUserIds"], json!(["user-1", "user-2"]));
        assert_eq!(subjects[0]["accountSource"], "local");
        assert!(missing.is_empty());
    }

    #[test]
    fn missing_assignment_user_becomes_hashed_control_account() {
        let assignments = vec![
            json!({"id":"a1","userId":"ghost","roleId":"r1","scopeKind":"holding","scopeNodeId":null,"validUntil":5,"version":1,"active":true}),
        ];
        let (subjects, missing) = classify_subjects(&scope(), &[], &[], &[], &[], &assignments);
        assert_eq!(missing, vec!["ghost".to_owned()]);
        let rendered = render_access_snapshot(AccessSnapshotInput {
            scope: &scope(),
            catalog: &permission_catalog().unwrap(),
            subjects,
            employees: &[],
            members: &[],
            control_accounts: &[json!({"id":"ghost","name":"Ghost","email":"ghost@example.test"})],
            organizations: vec![],
            teams: vec![],
            units: vec![],
            roles: &[],
            assignments,
            authorizing_until: 9,
        });
        let subject = &rendered["subjects"][0];
        assert!(subject["id"].as_str().unwrap().starts_with("account:"));
        assert_eq!(subject["id"].as_str().unwrap().len(), len_account_id());
        assert_eq!(subject["kind"], "unclassified");
        assert_eq!(subject["linkedUserIds"], json!(["ghost"]));
        assert_eq!(rendered["authorizingUntil"], 9);
    }

    fn len_account_id() -> usize {
        "account:".len() + 40
    }
}
