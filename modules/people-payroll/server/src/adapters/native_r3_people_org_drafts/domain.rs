//! Pure DTOs, schema gates and the projected-graph logic for the
//! organization draft writes (D18: `organizationDraftApi` — open,
//! save/discard/rebase, preview, submit, continue; retained
//! organization-server domain/application `organization-drafts`
//! plus the UI draft domain `organization-draft-domain` and
//! `reportingIssues`). No I/O here. Data rows travel as JSON
//! objects (`AccessData`) exactly as the retained projections do.

use erpx_platform_shared_server::public::{BusinessError, FailureKind, RecordId};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

pub const MAX_BODY: usize = 256 * 1024;

/// Gateway-trusted actor for the draft gates.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DraftActor {
    pub company_id: String,
    pub user_id: String,
    pub assignment_id: String,
    pub permissions: Vec<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub scope_kind: String,
    pub assignment_scope: String,
    pub holding_id: String,
}

impl DraftActor {
    pub fn has(&self, permission: &str) -> bool {
        self.permissions.iter().any(|value| value == permission)
    }
}

pub fn invalid(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

pub fn unavailable(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, code, message)
}

pub fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PEOPLE_PAYROLL_ORG_DRAFTS_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

pub fn err(kind: FailureKind, code: &'static str, message: String) -> BusinessError {
    BusinessError::new(kind, code, Box::leak(message.into_boxed_str()))
}

pub fn validation(message: &'static str) -> BusinessError {
    invalid("VALIDATION_FAILED", message)
}

/// Retained `fail(...)`: `BusinessRuleError(message, code, status)`.
pub fn changed(message: String) -> BusinessError {
    err(FailureKind::Conflict, "ORGANIZATION_DRAFT_CHANGED", message)
}

pub fn changed_code(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::Conflict, code, message)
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

pub fn sha256_hex(value: &str) -> String {
    let digest = Sha256::digest(value.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Retained `canonical()` (recursive key sort, `localeCompare`
/// order approximated with byte order — ids/keys are ASCII).
pub fn canonical(value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
        Value::Object(map) => {
            let mut entries: Vec<(String, Value)> = map
                .iter()
                .map(|(key, item)| (key.clone(), canonical(item)))
                .collect();
            entries.sort_by(|a, b| a.0.cmp(&b.0));
            let mut out = Map::new();
            for (key, item) in entries {
                out.insert(key, item);
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// Retained `ports.hash`: sha256 hex of `JSON.stringify(canonical(v))`.
pub fn hash_value(value: &Value) -> String {
    sha256_hex(&serde_json::to_string(&canonical(value)).unwrap_or_default())
}

/// Retained `decode`: JSON text parses, objects pass through.
pub fn decode_value(value: &Value) -> Value {
    match value {
        Value::String(text) => serde_json::from_str(text).unwrap_or(Value::Null),
        other => other.clone(),
    }
}

/// UTC calendar date of an epoch-ms instant (retained
/// `toISOString().slice(0,10)`); the timezone-local date used by
/// `positionMoveDate`/graph blockers falls back to UTC (no tz
/// database in this crate — documented deviation).
pub fn utc_date_of_ms(ms: i64) -> String {
    let days = ms.div_euclid(86_400_000);
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if month <= 2 { y + 1 } else { y }, month, day)
}

fn days_from_civil(year: i64, month: u32, day: u32) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = (y - era * 400) as u64;
    let mp = if month > 2 { month - 3 } else { month + 9 } as u64;
    let doy = (153 * mp + 2) / 5 + (day - 1) as u64;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i64 - 719_468
}

/// Parse `YYYY-MM-DD` to epoch days (retained date substrings are
/// ISO dates produced by the driver/retained writers).
pub fn parse_iso_days(value: &str) -> Option<i64> {
    let bytes = value.as_bytes();
    if bytes.len() < 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return None;
    }
    let year: i64 = value.get(0..4)?.parse().ok()?;
    let month: u32 = value.get(5..7)?.parse().ok()?;
    let day: u32 = value.get(8..10)?.parse().ok()?;
    if !(1..=12).contains(&month) || day == 0 || day > 31 {
        return None;
    }
    Some(days_from_civil(year, month, day))
}

pub fn iso_of_days(days: i64) -> String {
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Organization access snapshot rows as JSON objects.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AccessData {
    pub people: Vec<Value>,
    pub positions: Vec<Value>,
    pub nodes: Vec<Value>,
    pub levels: Vec<Value>,
}

pub fn field_str(object: &Value, key: &str) -> Option<String> {
    match object.get(key) {
        Some(Value::String(text)) => Some(text.clone()),
        _ => None,
    }
}

pub fn field_opt_str(object: &Value, key: &str) -> Option<String> {
    match object.get(key) {
        Some(Value::String(text)) => Some(text.clone()),
        _ => None,
    }
}

pub fn field_i64(object: &Value, key: &str) -> Option<i64> {
    match object.get(key) {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|v| v as i64)),
        _ => None,
    }
}

pub fn field_is_one(object: &Value, key: &str) -> bool {
    matches!(object.get(key), Some(Value::Number(n)) if n.as_i64() == Some(1))
        || matches!(object.get(key), Some(Value::Bool(true)))
}

fn set_field(object: &mut Value, key: &str, value: Value) {
    if let Some(map) = object.as_object_mut() {
        map.insert(key.to_owned(), value);
    }
}

/// Null-coalescing string field (`??` in retained code).
fn coalesce_str(primary: &Value, key: &str, fallback: &Value, fallback_key: &str) -> Value {
    match primary.get(key) {
        Some(value @ Value::String(_)) => value.clone(),
        _ => fallback.get(fallback_key).cloned().unwrap_or(Value::Null),
    }
}

fn find_by_id(rows: &[Value], id: &str) -> Option<Value> {
    rows.iter()
        .find(|row| field_str(row, "id").as_deref() == Some(id))
        .cloned()
}

fn find_person(rows: &[Value], engagement_id: &str) -> Option<Value> {
    rows.iter()
        .find(|row| field_str(row, "engagement_id").as_deref() == Some(engagement_id))
        .cloned()
}

/// Retained `emptyDraft(now)`.
pub fn empty_draft(now_ms: i64) -> Value {
    serde_json::json!({
        "items": [],
        "reason": "",
        "effectiveAt": now_ms + 3_600_000,
        "timezone": "Asia/Bangkok",
        "managers": {},
        "leave": {},
    })
}

/// Retained `draftKey(item)`.
pub fn draft_key(item: &Value) -> String {
    format!(
        "{}:{}",
        field_str(item, "kind").unwrap_or_default(),
        field_str(item, "id").unwrap_or_default()
    )
}

fn definition_items(definition: &Value) -> Vec<Value> {
    definition
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

fn item_is(item: &Value, kind: &str, id: &str) -> bool {
    field_str(item, "kind").as_deref() == Some(kind)
        && field_str(item, "id").as_deref() == Some(id)
        && !matches!(item.get("parked"), Some(Value::Bool(true)))
}

/// Retained `projectOrganization` (same projected graph).
pub fn project_organization(data: &AccessData, definition: &Value) -> AccessData {
    let items = definition_items(definition);
    let nodes: Vec<Value> = data
        .nodes
        .iter()
        .map(|node| {
            let node_id = field_str(node, "id").unwrap_or_default();
            let move_item = items
                .iter()
                .find(|item| item_is(item, "department", &node_id));
            let mut out = node.clone();
            if let Some(branch) = move_item.and_then(|item| field_opt_str(item, "branchId")) {
                set_field(&mut out, "branch_id", Value::String(branch));
            }
            out
        })
        .collect();
    let positions: Vec<Value> = data
        .positions
        .iter()
        .map(|position| {
            let position_id = field_str(position, "id").unwrap_or_default();
            let move_item = items
                .iter()
                .find(|item| item_is(item, "position", &position_id));
            let department_id = move_item
                .and_then(|item| field_opt_str(item, "departmentId"))
                .or_else(|| field_opt_str(position, "department_id"))
                .unwrap_or_default();
            let department = find_by_id(&nodes, &department_id);
            let level_id = move_item
                .and_then(|item| field_opt_str(item, "levelId"))
                .or_else(|| field_opt_str(position, "level_id"))
                .unwrap_or_default();
            let level = find_by_id(&data.levels, &level_id);
            let mut out = position.clone();
            let department_value = department
                .as_ref()
                .and_then(|node| node.get("id").cloned())
                .filter(|value| !matches!(value, Value::Null))
                .unwrap_or_else(|| {
                    position
                        .get("department_id")
                        .cloned()
                        .unwrap_or(Value::Null)
                });
            set_field(&mut out, "department_id", department_value);
            set_field(
                &mut out,
                "branch_id",
                coalesce_str(
                    department.as_ref().unwrap_or(&Value::Null),
                    "branch_id",
                    position,
                    "branch_id",
                ),
            );
            set_field(
                &mut out,
                "level_id",
                level
                    .as_ref()
                    .and_then(|row| row.get("id").cloned())
                    .filter(|value| !matches!(value, Value::Null))
                    .unwrap_or_else(|| position.get("level_id").cloned().unwrap_or(Value::Null)),
            );
            set_field(
                &mut out,
                "level_number",
                level
                    .as_ref()
                    .and_then(|row| row.get("level_number").cloned())
                    .filter(|value| !matches!(value, Value::Null))
                    .unwrap_or_else(|| {
                        position.get("level_number").cloned().unwrap_or(Value::Null)
                    }),
            );
            let reports = match move_item
                .and_then(|item| item.as_object())
                .and_then(|obj| obj.get("reportsToPositionId"))
            {
                None => position
                    .get("reports_to_position_id")
                    .cloned()
                    .unwrap_or(Value::Null),
                Some(value) => value.clone(),
            };
            set_field(&mut out, "reports_to_position_id", reports);
            out
        })
        .collect();
    let managers = definition
        .get("managers")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let people: Vec<Value> = data
        .people
        .iter()
        .map(|person| {
            let engagement_id = field_str(person, "engagement_id").unwrap_or_default();
            let move_item = items
                .iter()
                .find(|item| item_is(item, "person", &engagement_id))
                .cloned();
            let position_id = move_item
                .as_ref()
                .and_then(|item| field_opt_str(item, "positionId"))
                .or_else(|| field_opt_str(person, "position_id"))
                .unwrap_or_default();
            let position = find_by_id(&positions, &position_id);
            let person_position_id = field_opt_str(person, "position_id").unwrap_or_default();
            let position_move = items
                .iter()
                .find(|item| item_is(item, "position", &person_position_id))
                .cloned();
            let changed_position = move_item
                .as_ref()
                .and_then(|item| field_opt_str(item, "positionId"))
                .is_some()
                || position_move.is_some();
            let department = find_by_id(
                &nodes,
                &field_opt_str(person, "department_id").unwrap_or_default(),
            );
            let mut out = person.clone();
            if changed_position
                && let Some(position) = position
            {
                set_field(
                    &mut out,
                    "position_id",
                    position.get("id").cloned().unwrap_or(Value::Null),
                );
                set_field(
                    &mut out,
                    "branch_id",
                    coalesce_str(&position, "branch_id", person, "branch_id"),
                );
                set_field(
                    &mut out,
                    "department_id",
                    coalesce_str(&position, "department_id", person, "department_id"),
                );
                let move_has_position = move_item
                    .as_ref()
                    .and_then(|item| field_opt_str(item, "positionId"))
                    .is_some();
                let move_has_level = position_move
                    .as_ref()
                    .and_then(|item| field_opt_str(item, "levelId"))
                    .is_some();
                if move_has_position || move_has_level {
                    set_field(
                        &mut out,
                        "level_id",
                        position.get("level_id").cloned().unwrap_or(Value::Null),
                    );
                    set_field(
                        &mut out,
                        "level_number",
                        position.get("level_number").cloned().unwrap_or(Value::Null),
                    );
                }
                if move_has_position {
                    set_field(
                        &mut out,
                        "job_title",
                        position.get("title").cloned().unwrap_or(Value::Null),
                    );
                }
            } else {
                set_field(
                    &mut out,
                    "branch_id",
                    coalesce_str(
                        department.as_ref().unwrap_or(&Value::Null),
                        "branch_id",
                        person,
                        "branch_id",
                    ),
                );
            }
            let manager = if managers.contains_key(&engagement_id) {
                managers.get(&engagement_id).cloned().unwrap_or(Value::Null)
            } else {
                match move_item
                    .as_ref()
                    .and_then(|item| item.as_object())
                    .and_then(|obj| obj.get("managerPersonId"))
                {
                    None => person
                        .get("manager_person_id")
                        .cloned()
                        .unwrap_or(Value::Null),
                    Some(value) => value.clone(),
                }
            };
            set_field(&mut out, "manager_person_id", manager);
            out
        })
        .collect();
    AccessData {
        people,
        positions,
        nodes,
        levels: data.levels.clone(),
    }
}

/// Retained `personPlacement`.
pub fn person_placement(person: &Value) -> Value {
    serde_json::json!({
        "positionId": person.get("position_id").cloned().unwrap_or(Value::Null),
        "branchId": person.get("branch_id").cloned().unwrap_or(Value::Null),
        "departmentId": person.get("department_id").cloned().unwrap_or(Value::Null),
        "levelId": person.get("level_id").cloned().unwrap_or(Value::Null),
        "managerPersonId": person.get("manager_person_id").cloned().unwrap_or(Value::Null),
    })
}

/// Retained `changedPeople`.
pub fn changed_people(before: &AccessData, after: &AccessData) -> Vec<Value> {
    after
        .people
        .iter()
        .filter(|person| {
            let engagement_id = field_str(person, "engagement_id").unwrap_or_default();
            match find_person(&before.people, &engagement_id) {
                Some(old) => person_placement(person) != person_placement(&old),
                None => true,
            }
        })
        .cloned()
        .collect()
}

/// Retained `organizationPath`.
pub fn organization_path(data: &AccessData, kind: &str, id: &str) -> String {
    let person = if kind == "person" {
        find_person(&data.people, id)
    } else {
        None
    };
    let position_id = person
        .as_ref()
        .and_then(|row| field_opt_str(row, "position_id"))
        .or_else(|| {
            if kind == "position" {
                Some(id.to_owned())
            } else {
                None
            }
        })
        .unwrap_or_default();
    let position = if position_id.is_empty() {
        None
    } else {
        find_by_id(&data.positions, &position_id)
    };
    let department_id = position
        .as_ref()
        .and_then(|row| field_opt_str(row, "department_id"))
        .or_else(|| {
            person
                .as_ref()
                .and_then(|row| field_opt_str(row, "department_id"))
        })
        .or_else(|| {
            if kind == "department" {
                Some(id.to_owned())
            } else {
                None
            }
        })
        .unwrap_or_default();
    let department = if department_id.is_empty() {
        None
    } else {
        find_by_id(&data.nodes, &department_id)
    };
    let branch_id = department
        .as_ref()
        .and_then(|row| field_opt_str(row, "branch_id"))
        .or_else(|| {
            position
                .as_ref()
                .and_then(|row| field_opt_str(row, "branch_id"))
        })
        .or_else(|| {
            person
                .as_ref()
                .and_then(|row| field_opt_str(row, "branch_id"))
        })
        .unwrap_or_default();
    let branch = if branch_id.is_empty() {
        None
    } else {
        find_by_id(&data.nodes, &branch_id)
    };
    let level = position.and_then(|row| {
        let level_id = field_opt_str(&row, "level_id")?;
        find_by_id(&data.levels, &level_id)
    });
    let parts = [
        branch.and_then(|row| field_str(&row, "display_name")),
        department.and_then(|row| field_str(&row, "display_name")),
        // Position title is read from the (possibly projected) row
        // resolved above through its id fallback chain.
        None,
        level.and_then(|row| field_str(&row, "name")),
    ];
    // Title lookup needs the position row; resolve it directly.
    let title = find_by_id(&data.positions, &position_id).and_then(|row| field_str(&row, "title"));
    let joined: Vec<String> = [parts[0].clone(), parts[1].clone(), title, parts[3].clone()]
        .into_iter()
        .flatten()
        .collect();
    let joined = joined.join(" › ");
    if joined.is_empty() {
        "Unassigned".to_owned()
    } else {
        joined
    }
}

/// Retained `reportingIssues` (organization-domain rules).
pub fn reporting_issues(
    person: &Value,
    people: &[Value],
    positions: &[Value],
    today: &str,
) -> Vec<String> {
    let mut issues = Vec::new();
    let position = positions
        .iter()
        .find(|row| {
            field_str(row, "id") == field_opt_str(person, "position_id")
                && field_is_one(row, "active")
        })
        .cloned();
    let level_number = field_i64(person, "level_number");
    if level_number.is_none() || level_number == Some(0) {
        issues.push("Assign one of the six staff levels.".to_owned());
    }
    if position.is_none() {
        issues.push("Assign an active position.".to_owned());
    }
    if let Some(position) = &position
        && (field_str(position, "company_id") != field_str(person, "company_id")
            || (field_opt_str(position, "branch_id").is_some()
                && field_opt_str(position, "branch_id") != field_opt_str(person, "branch_id"))
            || (field_opt_str(position, "department_id").is_some()
                && field_opt_str(position, "department_id")
                    != field_opt_str(person, "department_id")))
    {
        issues.push("Position does not match staff placement.".to_owned());
    }
    if position
        .as_ref()
        .is_some_and(|row| field_is_one(row, "is_ceo"))
        && level_number != Some(1)
    {
        issues.push("The CEO must have Level 1.".to_owned());
    }
    let Some(manager_person_id) = field_opt_str(person, "manager_person_id") else {
        if !position
            .as_ref()
            .is_some_and(|row| field_is_one(row, "is_ceo"))
        {
            issues.push("Assign a reporting manager.".to_owned());
        }
        return issues;
    };
    let mut seen: BTreeSet<String> = BTreeSet::new();
    seen.insert(field_str(person, "person_id").unwrap_or_default());
    let mut current: Option<Value> = Some(person.clone());
    let mut manager_id = manager_person_id;
    while let Some(current_row) = current {
        if seen.contains(&manager_id) {
            issues.push("Correct the circular reporting relationship.".to_owned());
            break;
        }
        seen.insert(manager_id.clone());
        let managers: Vec<Value> = people
            .iter()
            .filter(|row| {
                field_str(row, "person_id").as_deref() == Some(manager_id.as_str())
                    && field_str(row, "status").as_deref() == Some("active")
                    && field_str(row, "person_status").as_deref() == Some("active")
                    && field_str(row, "start_date").is_some_and(|d| d.as_str() <= today)
                    && match field_opt_str(row, "end_date") {
                        None => true,
                        Some(end) => end.as_str() >= today,
                    }
            })
            .cloned()
            .collect();
        let manager = if managers.len() == 1 {
            Some(managers[0].clone())
        } else {
            None
        };
        let Some(manager) = manager else {
            issues.push(
                "The reporting manager needs one active engagement in this company.".to_owned(),
            );
            break;
        };
        if field_str(&manager, "company_id") != field_str(person, "company_id") {
            issues.push(
                "The reporting manager needs one active engagement in this company.".to_owned(),
            );
            break;
        }
        let manager_level = field_i64(&manager, "level_number");
        let current_level = field_i64(&current_row, "level_number");
        if manager_level.is_none()
            || manager_level == Some(0)
            || current_level.is_none()
            || current_level == Some(0)
            || manager_level.unwrap_or(0) >= current_level.unwrap_or(0)
        {
            issues.push("The reporting manager must have a more senior level.".to_owned());
        }
        match field_opt_str(&manager, "manager_person_id") {
            Some(next) => {
                manager_id = next;
                current = Some(manager);
            }
            None => break,
        }
    }
    issues
}

/// Retained `organizationDraftDiff`.
pub fn organization_draft_diff(data: &AccessData, definition: &Value) -> Vec<Value> {
    let projected = project_organization(data, definition);
    definition_items(definition)
        .iter()
        .map(|item| {
            let kind = field_str(item, "kind").unwrap_or_default();
            let id = field_str(item, "id").unwrap_or_default();
            let parked = matches!(item.get("parked"), Some(Value::Bool(true)));
            let person = find_person(&data.people, &id);
            let position = find_by_id(&data.positions, &id);
            let department = data
                .nodes
                .iter()
                .find(|row| {
                    field_str(row, "id").as_deref() == Some(id.as_str())
                        && field_str(row, "kind").as_deref() == Some("department")
                })
                .cloned();
            let mut blockers: Vec<String> = Vec::new();
            if parked {
                blockers.push("Choose a destination for this parked item.".to_owned());
            }
            if kind == "person"
                && (person.is_none()
                    || person
                        .as_ref()
                        .is_some_and(|row| field_str(row, "status").as_deref() == Some("ended"))
                    || person.as_ref().is_some_and(|row| {
                        field_str(row, "person_status").as_deref() != Some("active")
                    }))
            {
                blockers.push("Employee is no longer current.".to_owned());
            }
            if kind == "position"
                && !position
                    .as_ref()
                    .is_some_and(|row| field_is_one(row, "active"))
            {
                blockers.push("Position is unavailable.".to_owned());
            }
            if kind == "department"
                && department
                    .as_ref()
                    .and_then(|row| field_str(row, "status"))
                    .as_deref()
                    != Some("active")
            {
                blockers.push("Department is unavailable.".to_owned());
            }
            if !parked {
                if kind == "person" {
                    let wanted = field_opt_str(item, "positionId").unwrap_or_default();
                    if !data.positions.iter().any(|row| {
                        field_str(row, "id").as_deref() == Some(wanted.as_str())
                            && field_is_one(row, "active")
                    }) {
                        blockers.push("Choose an active position in this Company.".to_owned());
                    }
                }
                if kind == "position"
                    && field_opt_str(item, "departmentId").is_none()
                    && field_opt_str(item, "levelId").is_none()
                    && item
                        .as_object()
                        .is_some_and(|obj| !obj.contains_key("reportsToPositionId"))
                {
                    blockers.push("Choose a department or Level.".to_owned());
                }
                if let Some(department_id) = field_opt_str(item, "departmentId") {
                    let valid = data.nodes.iter().any(|node| {
                        field_str(node, "id").as_deref() == Some(department_id.as_str())
                            && field_str(node, "status").as_deref() == Some("active")
                            && data.nodes.iter().any(|branch| {
                                field_str(branch, "id") == field_opt_str(node, "branch_id")
                                    && field_str(branch, "kind").as_deref() == Some("branch")
                                    && field_str(branch, "status").as_deref() == Some("active")
                            })
                    });
                    if !valid {
                        blockers
                            .push("Choose an active department in an active branch.".to_owned());
                    }
                }
                if let Some(level_id) = field_opt_str(item, "levelId") {
                    let valid = data.levels.iter().any(|level| {
                        field_str(level, "id").as_deref() == Some(level_id.as_str())
                            && field_i64(level, "level_number")
                                .is_some_and(|n| (1..=6).contains(&n))
                    });
                    if !valid {
                        blockers.push("Choose one of the six Levels.".to_owned());
                    }
                }
                if kind == "department" {
                    let branch_id = field_opt_str(item, "branchId").unwrap_or_default();
                    let valid = data.nodes.iter().any(|node| {
                        field_str(node, "id").as_deref() == Some(branch_id.as_str())
                            && field_str(node, "kind").as_deref() == Some("branch")
                            && field_str(node, "status").as_deref() == Some("active")
                    });
                    if !valid {
                        blockers.push("Choose an active branch in this Company.".to_owned());
                    }
                }
            }
            let affected: Vec<String> = projected
                .people
                .iter()
                .filter(|row| {
                    let engagement_id = field_str(row, "engagement_id").unwrap_or_default();
                    match kind.as_str() {
                        "person" => engagement_id == id,
                        "position" => {
                            field_opt_str(row, "position_id").as_deref() == Some(id.as_str())
                                || find_person(&data.people, &engagement_id)
                                    .and_then(|old| field_opt_str(&old, "position_id"))
                                    .as_deref()
                                    == Some(id.as_str())
                        }
                        _ => {
                            field_opt_str(row, "department_id").as_deref() == Some(id.as_str())
                                || find_person(&data.people, &engagement_id)
                                    .and_then(|old| field_opt_str(&old, "department_id"))
                                    .as_deref()
                                    == Some(id.as_str())
                        }
                    }
                })
                .filter_map(|row| field_str(row, "engagement_id"))
                .collect();
            let before = organization_path(data, &kind, &id);
            let after = if parked {
                "Move tray".to_owned()
            } else {
                organization_path(&projected, &kind, &id)
            };
            if !parked {
                let unchanged = if kind == "person" {
                    field_opt_str(item, "positionId")
                        == person
                            .as_ref()
                            .and_then(|row| field_opt_str(row, "position_id"))
                        && item
                            .as_object()
                            .is_some_and(|obj| !obj.contains_key("managerPersonId"))
                } else if kind == "position" {
                    let same_department = match field_opt_str(item, "departmentId") {
                        None => true,
                        Some(dept) => {
                            Some(dept)
                                == position
                                    .as_ref()
                                    .and_then(|row| field_opt_str(row, "department_id"))
                        }
                    };
                    let same_level = match field_opt_str(item, "levelId") {
                        None => true,
                        Some(level) => {
                            Some(level)
                                == position
                                    .as_ref()
                                    .and_then(|row| field_opt_str(row, "level_id"))
                        }
                    };
                    same_department
                        && same_level
                        && item
                            .as_object()
                            .is_some_and(|obj| !obj.contains_key("reportsToPositionId"))
                } else {
                    field_opt_str(item, "branchId")
                        == department
                            .as_ref()
                            .and_then(|row| field_opt_str(row, "branch_id"))
                };
                if unchanged {
                    blockers.push("Choose a different destination.".to_owned());
                }
            }
            let label = if kind == "person" {
                person
                    .as_ref()
                    .and_then(|row| field_str(row, "legal_name"))
                    .unwrap_or_else(|| "Unavailable employee".to_owned())
            } else if kind == "position" {
                position
                    .as_ref()
                    .and_then(|row| field_str(row, "title"))
                    .unwrap_or_else(|| "Unavailable position".to_owned())
            } else {
                department
                    .as_ref()
                    .and_then(|row| field_str(row, "display_name"))
                    .unwrap_or_else(|| "Unavailable department".to_owned())
            };
            serde_json::json!({
                "key": draft_key(item),
                "kind": kind,
                "id": id,
                "label": label,
                "before": before,
                "after": after,
                "affected": affected,
                "blockers": blockers,
            })
        })
        .collect()
}

pub fn draft_graph_blockers(data: &AccessData, definition: &Value, date: &str) -> Vec<String> {
    let next = project_organization(data, definition);
    let changed = changed_people(data, &next);
    let changed_ids: BTreeSet<String> = changed
        .iter()
        .filter_map(|row| field_str(row, "engagement_id"))
        .collect();
    let mut blockers: Vec<String> = Vec::new();
    for person in &next.people {
        let engagement_id = field_str(person, "engagement_id").unwrap_or_default();
        let Some(before) = find_person(&data.people, &engagement_id) else {
            continue;
        };
        let prior = reporting_issues(&before, &data.people, &data.positions, date);
        for issue in reporting_issues(person, &next.people, &next.positions, date) {
            if changed_ids.contains(&engagement_id) || !prior.contains(&issue) {
                blockers.push(format!(
                    "{}: {}",
                    field_str(person, "legal_name").unwrap_or_default(),
                    issue
                ));
            }
        }
    }
    let items = definition_items(definition);
    for position in &next.positions {
        let position_id = field_str(position, "id").unwrap_or_default();
        let moved = items
            .iter()
            .any(|item| item_is(item, "position", &position_id));
        let reports_to = field_opt_str(position, "reports_to_position_id").unwrap_or_default();
        let parent_moved = !reports_to.is_empty()
            && items
                .iter()
                .any(|item| item_is(item, "position", &reports_to));
        if !moved && !parent_moved {
            continue;
        }
        let parent = if reports_to.is_empty() {
            None
        } else {
            find_by_id(&next.positions, &reports_to)
        };
        let invalid_parent = if field_is_one(position, "is_ceo") {
            field_i64(position, "level_number") != Some(1) || parent.is_some()
        } else {
            parent.is_none()
                || field_i64(parent.as_ref().unwrap(), "level_number").unwrap_or(0)
                    >= field_i64(position, "level_number").unwrap_or(0)
        };
        if invalid_parent {
            blockers.push(format!(
                "{}: choose a valid reporting position at a more senior Level.",
                field_str(position, "title").unwrap_or_default()
            ));
        }
        let mut seen: BTreeSet<String> = BTreeSet::new();
        seen.insert(position_id.clone());
        let mut current = parent;
        while let Some(row) = current {
            let current_id = field_str(&row, "id").unwrap_or_default();
            if seen.contains(&current_id) {
                blockers.push("Circular position reporting relationship.".to_owned());
                break;
            }
            seen.insert(current_id);
            let next_id = field_opt_str(&row, "reports_to_position_id").unwrap_or_default();
            current = if next_id.is_empty() {
                None
            } else {
                find_by_id(&next.positions, &next_id)
            };
        }
    }
    let mut unique: Vec<String> = Vec::new();
    for blocker in blockers {
        if !unique.contains(&blocker) {
            unique.push(blocker);
        }
    }
    unique
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Relevant {
    pub people: BTreeSet<String>,
    pub positions: BTreeSet<String>,
    pub departments: BTreeSet<String>,
}

/// Retained `relevant(data, definition)`.
pub fn relevant(data: &AccessData, definition: &Value) -> Relevant {
    let next = project_organization(data, definition);
    let mut out = Relevant::default();
    for person in changed_people(data, &next) {
        if let Some(id) = field_str(&person, "engagement_id") {
            out.people.insert(id);
        }
    }
    for item in definition_items(definition) {
        let kind = field_str(&item, "kind").unwrap_or_default();
        let id = field_str(&item, "id").unwrap_or_default();
        if kind == "person" {
            out.people.insert(id.clone());
            if let Some(position_id) = field_opt_str(&item, "positionId") {
                out.positions.insert(position_id);
            }
            if let Some(person) = find_person(&data.people, &id)
                && let Some(position_id) = field_opt_str(&person, "position_id")
            {
                out.positions.insert(position_id);
            }
        }
        if kind == "position" {
            out.positions.insert(id.clone());
        }
        if kind == "department" {
            out.departments.insert(id);
        }
        if let Some(department_id) = field_opt_str(&item, "departmentId") {
            out.departments.insert(department_id);
        }
    }
    for position in &data.positions {
        if out
            .departments
            .contains(&field_opt_str(position, "department_id").unwrap_or_default())
            && let Some(id) = field_str(position, "id")
        {
            out.positions.insert(id);
        }
    }
    for person in &data.people {
        let in_position = out
            .positions
            .contains(&field_opt_str(person, "position_id").unwrap_or_default());
        let in_department = out
            .departments
            .contains(&field_opt_str(person, "department_id").unwrap_or_default());
        if (in_position || in_department)
            && let Some(id) = field_str(person, "engagement_id")
        {
            out.people.insert(id);
        }
    }
    out
}

/// Retained `snapshot(data, definition)` (placement-only durable
/// snapshot; manager closure over people, reports-to inclusion).
pub fn snapshot(data: &AccessData, definition: &Value) -> Value {
    let keys = relevant(data, definition);
    let next = project_organization(data, definition);
    let mut people: BTreeSet<String> = keys.people.clone();
    let mut positions: BTreeSet<String> = keys.positions.clone();
    for _ in 0..data.people.len() {
        let size = people.len();
        for row in data.people.iter().chain(next.people.iter()) {
            let engagement_id = field_str(row, "engagement_id").unwrap_or_default();
            if people.contains(&engagement_id)
                && let Some(manager_person_id) = field_opt_str(row, "manager_person_id")
            {
                for manager in data.people.iter().filter(|candidate| {
                    field_str(candidate, "person_id").as_deref() == Some(manager_person_id.as_str())
                }) {
                    if let Some(id) = field_str(manager, "engagement_id") {
                        people.insert(id);
                    }
                }
            }
        }
        if people.len() == size {
            break;
        }
    }
    for position in &data.positions {
        if positions.contains(&field_str(position, "id").unwrap_or_default())
            && let Some(parent) = field_opt_str(position, "reports_to_position_id")
        {
            positions.insert(parent);
        }
    }
    let mut node_ids: BTreeSet<String> = keys.departments.clone();
    for node in data
        .nodes
        .iter()
        .filter(|node| field_str(node, "kind").as_deref() == Some("branch"))
    {
        if let Some(id) = field_str(node, "id") {
            node_ids.insert(id);
        }
    }
    for position in data
        .positions
        .iter()
        .filter(|position| positions.contains(&field_str(position, "id").unwrap_or_default()))
    {
        if let Some(id) = field_opt_str(position, "department_id") {
            node_ids.insert(id);
        }
        if let Some(id) = field_opt_str(position, "branch_id") {
            node_ids.insert(id);
        }
    }
    for item in definition_items(definition) {
        if let Some(branch) = field_opt_str(&item, "branchId") {
            node_ids.insert(branch);
        }
    }
    let mut people_rows: Vec<Value> = data
        .people
        .iter()
        .filter(|row| people.contains(&field_str(row, "engagement_id").unwrap_or_default()))
        .map(|row| {
            serde_json::json!({
                "id": row.get("engagement_id").cloned().unwrap_or(Value::Null),
                "personId": row.get("person_id").cloned().unwrap_or(Value::Null),
                "positionId": row.get("position_id").cloned().unwrap_or(Value::Null),
                "branchId": row.get("branch_id").cloned().unwrap_or(Value::Null),
                "departmentId": row.get("department_id").cloned().unwrap_or(Value::Null),
                "levelId": row.get("level_id").cloned().unwrap_or(Value::Null),
                "managerPersonId": row.get("manager_person_id").cloned().unwrap_or(Value::Null),
                "status": row.get("status").cloned().unwrap_or(Value::Null),
                "personStatus": row.get("person_status").cloned().unwrap_or(Value::Null),
                "startDate": row.get("start_date").cloned().unwrap_or(Value::Null),
                "endDate": row.get("end_date").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    people_rows.sort_by_key(|row| field_str(row, "id").unwrap_or_default());
    let mut position_rows: Vec<Value> = data
        .positions
        .iter()
        .filter(|row| positions.contains(&field_str(row, "id").unwrap_or_default()))
        .map(|row| {
            serde_json::json!({
                "id": row.get("id").cloned().unwrap_or(Value::Null),
                "branchId": row.get("branch_id").cloned().unwrap_or(Value::Null),
                "departmentId": row.get("department_id").cloned().unwrap_or(Value::Null),
                "levelId": row.get("level_id").cloned().unwrap_or(Value::Null),
                "reportsToPositionId": row.get("reports_to_position_id").cloned().unwrap_or(Value::Null),
                "active": row.get("active").cloned().unwrap_or(Value::Null),
                "version": row.get("version").cloned().unwrap_or(Value::Null),
                "title": row.get("title").cloned().unwrap_or(Value::Null),
                "isCeo": row.get("is_ceo").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    position_rows.sort_by_key(|row| field_str(row, "id").unwrap_or_default());
    let mut node_rows: Vec<Value> = data
        .nodes
        .iter()
        .filter(|row| node_ids.contains(&field_str(row, "id").unwrap_or_default()))
        .map(|row| {
            serde_json::json!({
                "id": row.get("id").cloned().unwrap_or(Value::Null),
                "branchId": row.get("branch_id").cloned().unwrap_or(Value::Null),
                "status": row.get("status").cloned().unwrap_or(Value::Null),
                "version": row.get("hierarchy_revision").cloned().unwrap_or(Value::Null),
                "slug": row.get("slug").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    node_rows.sort_by_key(|row| field_str(row, "id").unwrap_or_default());
    let members: Vec<String> = keys
        .people
        .iter()
        .filter(|id| {
            data.people
                .iter()
                .any(|row| field_str(row, "engagement_id").as_ref() == Some(*id))
        })
        .cloned()
        .collect();
    serde_json::json!({
        "people": people_rows,
        "positions": position_rows,
        "nodes": node_rows,
        "members": members,
    })
}

/// Retained `sourceSnapshot(data, item)`.
pub fn source_snapshot(data: &AccessData, item: &Value) -> Value {
    let kind = field_str(item, "kind").unwrap_or_default();
    let id = field_str(item, "id").unwrap_or_default();
    if kind == "person" {
        return match find_person(&data.people, &id) {
            Some(person) => serde_json::json!({
                "id": person.get("engagement_id").cloned().unwrap_or(Value::Null),
                "positionId": person.get("position_id").cloned().unwrap_or(Value::Null),
                "branchId": person.get("branch_id").cloned().unwrap_or(Value::Null),
                "departmentId": person.get("department_id").cloned().unwrap_or(Value::Null),
                "levelId": person.get("level_id").cloned().unwrap_or(Value::Null),
                "managerPersonId": person.get("manager_person_id").cloned().unwrap_or(Value::Null),
                "status": person.get("status").cloned().unwrap_or(Value::Null),
                "personStatus": person.get("person_status").cloned().unwrap_or(Value::Null),
                "startDate": person.get("start_date").cloned().unwrap_or(Value::Null),
                "endDate": person.get("end_date").cloned().unwrap_or(Value::Null),
            }),
            None => Value::Null,
        };
    }
    let mut positions: Vec<Value> = data
        .positions
        .iter()
        .filter(|row| {
            if kind == "position" {
                field_str(row, "id").as_deref() == Some(id.as_str())
            } else {
                field_opt_str(row, "department_id").as_deref() == Some(id.as_str())
            }
        })
        .map(|row| {
            serde_json::json!({
                "id": row.get("id").cloned().unwrap_or(Value::Null),
                "branchId": row.get("branch_id").cloned().unwrap_or(Value::Null),
                "departmentId": row.get("department_id").cloned().unwrap_or(Value::Null),
                "levelId": row.get("level_id").cloned().unwrap_or(Value::Null),
                "reportsToPositionId": row.get("reports_to_position_id").cloned().unwrap_or(Value::Null),
                "active": row.get("active").cloned().unwrap_or(Value::Null),
                "version": row.get("version").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    positions.sort_by_key(|row| field_str(row, "id").unwrap_or_default());
    let mut people: Vec<Value> = data
        .people
        .iter()
        .filter(|row| {
            if kind == "position" {
                field_opt_str(row, "position_id").as_deref() == Some(id.as_str())
            } else {
                field_opt_str(row, "department_id").as_deref() == Some(id.as_str())
            }
        })
        .map(|row| {
            serde_json::json!({
                "id": row.get("engagement_id").cloned().unwrap_or(Value::Null),
                "positionId": row.get("position_id").cloned().unwrap_or(Value::Null),
                "branchId": row.get("branch_id").cloned().unwrap_or(Value::Null),
                "departmentId": row.get("department_id").cloned().unwrap_or(Value::Null),
                "levelId": row.get("level_id").cloned().unwrap_or(Value::Null),
                "managerPersonId": row.get("manager_person_id").cloned().unwrap_or(Value::Null),
                "status": row.get("status").cloned().unwrap_or(Value::Null),
                "personStatus": row.get("person_status").cloned().unwrap_or(Value::Null),
                "startDate": row.get("start_date").cloned().unwrap_or(Value::Null),
                "endDate": row.get("end_date").cloned().unwrap_or(Value::Null),
            })
        })
        .collect();
    people.sort_by_key(|row| field_str(row, "id").unwrap_or_default());
    let mut out = serde_json::json!({"positions": positions, "people": people});
    if kind == "department"
        && let Some(node) = data
            .nodes
            .iter()
            .find(|row| field_str(row, "id").as_deref() == Some(id.as_str()))
    {
        out["node"] = serde_json::json!({
            "id": node.get("id").cloned().unwrap_or(Value::Null),
            "branchId": node.get("branch_id").cloned().unwrap_or(Value::Null),
            "status": node.get("status").cloned().unwrap_or(Value::Null),
            "version": node.get("hierarchy_revision").cloned().unwrap_or(Value::Null),
        });
    }
    out
}

/// Retained `components(data, definition)` grouping.
pub fn components(data: &AccessData, definition: &Value) -> Vec<Vec<Value>> {
    let mut groups: Vec<Vec<Value>> = definition_items(definition)
        .into_iter()
        .filter(|item| field_str(item, "kind").as_deref() != Some("department"))
        .map(|item| vec![item])
        .collect();
    let singleton = |definition: &Value, items: &[Value]| -> Value {
        let mut copy = definition.clone();
        copy["items"] = Value::Array(items.to_vec());
        copy
    };
    let mut merged = true;
    while merged {
        merged = false;
        'outer: for a in 0..groups.len() {
            for b in (a + 1)..groups.len() {
                let left_def = singleton(definition, &groups[a]);
                let right_def = singleton(definition, &groups[b]);
                let left = relevant(data, &left_def);
                let right = relevant(data, &right_def);
                let overlap = left.people.iter().any(|id| right.people.contains(id))
                    || left.positions.iter().any(|id| right.positions.contains(id));
                let manager_link = data.people.iter().any(|person| {
                    let engagement_id = field_str(person, "engagement_id").unwrap_or_default();
                    let managers = definition.get("managers").and_then(Value::as_object);
                    let manager_person_id = managers
                        .and_then(|map| map.get(&engagement_id))
                        .and_then(Value::as_str)
                        .map(ToOwned::to_owned)
                        .or_else(|| field_opt_str(person, "manager_person_id"))
                        .unwrap_or_default();
                    let manager_in = |set: &BTreeSet<String>| {
                        data.people.iter().any(|candidate| {
                            field_str(candidate, "person_id").as_deref()
                                == Some(manager_person_id.as_str())
                                && set.contains(
                                    &field_str(candidate, "engagement_id").unwrap_or_default(),
                                )
                        })
                    };
                    (left.people.contains(&engagement_id) && manager_in(&right.people))
                        || (right.people.contains(&engagement_id) && manager_in(&left.people))
                });
                if overlap || manager_link {
                    let right_group = groups.remove(b);
                    groups[a].extend(right_group);
                    merged = true;
                    break 'outer;
                }
            }
        }
    }
    groups
}

/// Retained `remapDefinition`.
pub fn remap_definition(definition: &Value, mappings: &[Mapping]) -> Value {
    let mut out = definition.clone();
    if let Some(items) = out.get_mut("items").and_then(Value::as_array_mut) {
        for item in items.iter_mut() {
            if let Some(department_id) = field_opt_str(item, "departmentId") {
                let new_id = mappings
                    .iter()
                    .find(|mapping| mapping.old_id == department_id)
                    .map(|mapping| mapping.new_id.clone())
                    .unwrap_or(department_id);
                set_field(item, "departmentId", Value::String(new_id));
            }
        }
    }
    out
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Mapping {
    pub old_id: String,
    pub new_id: String,
    pub branch_id: String,
}

/// Retained `relocation(data, definition, item)` node-change input.
pub fn relocation_input(data: &AccessData, definition: &Value, item: &Value) -> Value {
    let node = find_by_id(&data.nodes, &field_str(item, "id").unwrap_or_default());
    serde_json::json!({
        "action": "relocate",
        "targetNodeId": item.get("id").cloned().unwrap_or(Value::Null),
        "kind": "department",
        "displayName": node
            .as_ref()
            .and_then(|row| row.get("display_name").cloned())
            .unwrap_or(Value::Null),
        "branchId": item.get("branchId").cloned().unwrap_or(Value::Null),
        "expectedNodeVersion": node
            .as_ref()
            .and_then(|row| row.get("hierarchy_revision").cloned())
            .unwrap_or(Value::Null),
        "expectedVersion": 0,
        "reason": definition.get("reason").cloned().unwrap_or(Value::Null),
    })
}

/// Retained `requireCompanyDraftScope`.
pub fn require_company_draft_scope(actor: &DraftActor) -> Result<(), BusinessError> {
    if actor.scope_kind != "holding"
        || actor.assignment_scope != "holding"
        || actor.branch_id.is_some()
        || actor.department_id.is_some()
    {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "COMPANY_AUTHORITY_REQUIRED",
            "Select a Company workspace with HR authority.",
        ));
    }
    Ok(())
}

/// Retained draft permission gate (`people.manage` then
/// `organization.manage`, then company scope).
pub fn require_draft_authority(actor: &DraftActor) -> Result<(), BusinessError> {
    if !actor.has("people.manage") || !actor.has("organization.manage") {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "Your selected role does not grant this permission.",
        ));
    }
    require_company_draft_scope(actor)
}

const ITEM_KEYS: [&str; 10] = [
    "kind",
    "id",
    "parked",
    "positionId",
    "departmentId",
    "levelId",
    "branchId",
    "managerPersonId",
    "reportsToPositionId",
    "acceptRecommendedLeave",
];

fn check_id(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|text| !text.is_empty() && text.chars().count() <= 180)
}

fn validate_item(item: &Value) -> Result<(), BusinessError> {
    let object = item
        .as_object()
        .ok_or_else(|| validation("Expected object, received array."))?;
    for key in object.keys() {
        if !ITEM_KEYS.contains(&key.as_str()) && key != "supersedeLegacyCase" {
            return Err(validation("Unrecognized key(s) in object."));
        }
    }
    let kind = object
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(|| validation("Invalid enum value."))?;
    if !matches!(kind, "person" | "position" | "department") {
        return Err(validation("Invalid enum value."));
    }
    if !check_id(object.get("id").cloned().unwrap_or(Value::Null).borrow()) {
        return Err(validation("String is required."));
    }
    if !matches!(object.get("parked"), Some(Value::Bool(_))) {
        return Err(validation("Required."));
    }
    for field in ["positionId", "departmentId", "levelId", "branchId"] {
        if let Some(value) = object.get(field)
            && !check_id(value)
        {
            return Err(validation("String is required."));
        }
    }
    for field in ["managerPersonId", "reportsToPositionId"] {
        if let Some(value) = object.get(field)
            && !matches!(value, Value::Null)
            && !check_id(value)
        {
            return Err(validation("String is required."));
        }
    }
    if let Some(value) = object.get("acceptRecommendedLeave")
        && !matches!(value, Value::Bool(_))
    {
        return Err(validation("Expected boolean, received value."));
    }
    if let Some(legacy) = object.get("supersedeLegacyCase") {
        let legacy = legacy
            .as_object()
            .ok_or_else(|| validation("Expected object, received value."))?;
        if !legacy.get("id").is_some_and(check_id) {
            return Err(validation("String is required."));
        }
        let version = legacy.get("expectedVersion").and_then(Value::as_i64);
        if !version.is_some_and(|value| value > 0) {
            return Err(validation("Number must be greater than 0."));
        }
        for key in legacy.keys() {
            if key != "id" && key != "expectedVersion" {
                return Err(validation("Unrecognized key(s) in object."));
            }
        }
    }
    if kind != "person"
        && (object.contains_key("positionId")
            || object.contains_key("managerPersonId")
            || object.contains_key("supersedeLegacyCase"))
    {
        return Err(validation("Invalid person fields."));
    }
    if kind != "position"
        && (object.contains_key("departmentId")
            || object.contains_key("levelId")
            || object.contains_key("reportsToPositionId"))
    {
        return Err(validation("Invalid position fields."));
    }
    if kind != "department" && object.contains_key("branchId") {
        return Err(validation("Invalid department fields."));
    }
    Ok(())
}

trait BorrowValue {
    fn borrow(&self) -> &Value;
}

impl BorrowValue for Value {
    fn borrow(&self) -> &Value {
        self
    }
}

/// Approximate `Intl.DateTimeFormat` timezone acceptance without a
/// tz database: UTC/GMT/Etc forms and `Area/Location` shapes.
fn valid_timezone(value: &str) -> bool {
    if value.is_empty() || value.chars().count() > 80 {
        return false;
    }
    if matches!(value, "UTC" | "GMT" | "Etc/UTC" | "Etc/GMT") {
        return true;
    }
    let parts: Vec<&str> = value.split('/').collect();
    (1..=3).contains(&parts.len())
        && parts.iter().all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '+' | '.'))
        })
}

/// Retained strict `draftDefinitionSchema` (with defaults and the
/// duplicate/kind-field superRefine). Returns the parsed value
/// (zod output order is irrelevant to builders; hash inputs use
/// canonical JSON).
pub fn parse_definition(body: &Value) -> Result<Value, BusinessError> {
    let object = body
        .as_object()
        .ok_or_else(|| validation("Expected object, received value."))?;
    for key in object.keys() {
        if !matches!(
            key.as_str(),
            "items" | "reason" | "effectiveAt" | "timezone" | "managers" | "leave"
        ) {
            return Err(validation("Unrecognized key(s) in object."));
        }
    }
    let items = object
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| validation("Expected array, received value."))?;
    if items.len() > 20 {
        return Err(validation("Array must contain at most 20 element(s)."));
    }
    for item in items {
        validate_item(item)?;
    }
    let mut keys: Vec<String> = items.iter().map(draft_key).collect();
    let count = keys.len();
    keys.sort();
    keys.dedup();
    if keys.len() != count {
        return Err(validation("Each item can appear only once."));
    }
    let reason = object
        .get("reason")
        .and_then(Value::as_str)
        .filter(|text| text.chars().count() <= 1000)
        .ok_or_else(|| validation("String is required."))?
        .to_owned();
    let effective_at = object
        .get("effectiveAt")
        .and_then(Value::as_i64)
        .filter(|value| *value > 0)
        .ok_or_else(|| validation("Number must be greater than 0."))?;
    let timezone = object
        .get("timezone")
        .and_then(Value::as_str)
        .filter(|value| valid_timezone(value))
        .ok_or_else(|| validation("Invalid timezone."))?
        .to_owned();
    let managers = match object.get("managers") {
        None => Value::Object(Map::new()),
        Some(value @ Value::Object(map)) => {
            for item in map.values() {
                if !matches!(item, Value::Null) && !check_id(item) {
                    return Err(validation("String is required."));
                }
            }
            value.clone()
        }
        Some(_) => return Err(validation("Expected object, received value.")),
    };
    let leave = match object.get("leave") {
        None => Value::Object(Map::new()),
        Some(value @ Value::Object(map)) => {
            for item in map.values() {
                if !matches!(item, Value::Bool(_)) {
                    return Err(validation("Expected boolean, received value."));
                }
            }
            value.clone()
        }
        Some(_) => return Err(validation("Expected object, received value.")),
    };
    Ok(serde_json::json!({
        "items": items,
        "reason": reason,
        "effectiveAt": effective_at,
        "timezone": timezone,
        "managers": managers,
        "leave": leave,
    }))
}

/// Strict `{expectedVersion}` body (preview).
pub fn expected_version(body: &Value) -> Result<i64, BusinessError> {
    let object = body
        .as_object()
        .ok_or_else(|| validation("Expected object, received value."))?;
    for key in object.keys() {
        if key != "expectedVersion" {
            return Err(validation("Unrecognized key(s) in object."));
        }
    }
    object
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .filter(|value| *value > 0)
        .ok_or_else(|| validation("Number must be greater than 0."))
}

/// Strict `{expectedVersion, previewToken}` body (submit).
pub fn submit_body(body: &Value) -> Result<(i64, String), BusinessError> {
    let object = body
        .as_object()
        .ok_or_else(|| validation("Expected object, received value."))?;
    for key in object.keys() {
        if key != "expectedVersion" && key != "previewToken" {
            return Err(validation("Unrecognized key(s) in object."));
        }
    }
    let version = object
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .filter(|value| *value > 0)
        .ok_or_else(|| validation("Number must be greater than 0."))?;
    let token = object
        .get("previewToken")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .ok_or_else(|| validation("String is required."))?
        .to_owned();
    Ok((version, token))
}

/// Strict `{expectedVersion, definition}` body (save/discard/rebase).
pub fn save_body(body: &Value) -> Result<(i64, Value), BusinessError> {
    let object = body
        .as_object()
        .ok_or_else(|| validation("Expected object, received value."))?;
    for key in object.keys() {
        if key != "expectedVersion" && key != "definition" {
            return Err(validation("Unrecognized key(s) in object."));
        }
    }
    let version = object
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .filter(|value| *value > 0)
        .ok_or_else(|| validation("Number must be greater than 0."))?;
    let definition = object
        .get("definition")
        .ok_or_else(|| validation("Required."))?;
    Ok((version, parse_definition(definition)?))
}

/// Retained `leaveDefaultRecommendation` (staff-defaults domain).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeaveRecommendation {
    pub policy_version_id: String,
    pub effective: String,
    pub end: String,
    pub end_assignment_id: Option<String>,
}

pub fn leave_default_recommendation(
    policy: Option<(String, String)>,
    existing: Option<(String, String, Option<String>, String)>,
    prior_level_id: Option<&str>,
    level_id: Option<&str>,
    start_date: &str,
) -> Result<Option<LeaveRecommendation>, BusinessError> {
    let Some((policy_version_id, policy_effective_from)) = policy else {
        return Ok(None);
    };
    let managed = match &existing {
        None => true,
        Some((_, _, _, key)) => key == "legacy-untracked" || key_is_level_default(key),
    };
    if !managed {
        return Ok(None);
    }
    if let Some((_, _, _, key)) = &existing
        && prior_level_id.is_some()
        && prior_level_id.is_some_and(|prior| Some(prior) == level_id)
        && key != "legacy-untracked"
    {
        return Ok(None);
    }
    let changed =
        prior_level_id.is_some() && prior_level_id.is_some_and(|prior| Some(prior) != level_id);
    let year: i64 = start_date
        .get(0..4)
        .and_then(|text| text.parse().ok())
        .unwrap_or(0);
    let effective = if changed {
        format!("{new_year:04}-01-01", new_year = year + 1)
    } else if start_date < policy_effective_from.as_str() {
        policy_effective_from.clone()
    } else {
        start_date.to_owned()
    };
    if let Some((_, existing_from, _, _)) = &existing
        && existing_from.as_str() >= effective.as_str()
    {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "LEAVE_ASSIGNMENT_OVERLAP",
            "Review the current leave assignment before accepting this default.",
        ));
    }
    let end = if changed {
        format!("{year:04}-12-31")
    } else {
        match parse_iso_days(&effective) {
            Some(days) => iso_of_days(days - 1),
            None => effective.clone(),
        }
    };
    let end_assignment_id = existing.and_then(|(id, existing_from, existing_to, _)| {
        if existing_from.as_str() <= end.as_str()
            && existing_to
                .as_ref()
                .is_none_or(|to| to.as_str() > end.as_str())
        {
            Some(id)
        } else {
            None
        }
    });
    Ok(Some(LeaveRecommendation {
        policy_version_id,
        effective,
        end,
        end_assignment_id,
    }))
}

fn key_is_level_default(key: &str) -> bool {
    // /^level-[1-6]-default$/
    let Some(rest) = key.strip_prefix("level-") else {
        return false;
    };
    let mut chars = rest.chars();
    matches!(chars.next(), Some('1'..='6')) && chars.as_str() == "-default"
}

pub fn remap_snapshot(saved: &Value, mappings: &[Mapping]) -> Value {
    let mut out = saved.clone();
    for key in ["people", "positions"] {
        if let Some(rows) = out.get_mut(key).and_then(Value::as_array_mut) {
            for row in rows.iter_mut() {
                let department_id = field_opt_str(row, "departmentId").unwrap_or_default();
                if let Some(mapping) = mappings.iter().find(|m| m.old_id == department_id) {
                    let new_id = mapping.new_id.clone();
                    let branch_id = mapping.branch_id.clone();
                    set_field(row, "departmentId", Value::String(new_id));
                    set_field(row, "branchId", Value::String(branch_id));
                }
            }
        }
    }
    if let Some(rows) = out.get_mut("nodes").and_then(Value::as_array_mut) {
        for row in rows.iter_mut() {
            let id = field_str(row, "id").unwrap_or_default();
            if let Some(mapping) = mappings.iter().find(|m| m.old_id == id) {
                set_field(row, "id", Value::String(mapping.new_id.clone()));
                set_field(row, "branchId", Value::String(mapping.branch_id.clone()));
                set_field(row, "status", Value::String("active".to_owned()));
                set_field(row, "version", serde_json::json!(1));
            }
        }
        rows.sort_by_key(|row| field_str(row, "id").unwrap_or_default());
    }
    out
}

pub fn saved_actor(actor_json: &Value, company_id: &str) -> DraftActor {
    let permission_list = |value: Option<&Value>| -> Vec<String> {
        value
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(ToOwned::to_owned))
                    .collect()
            })
            .unwrap_or_default()
    };
    let mut permissions =
        permission_list(actor_json.get("iam").and_then(|iam| iam.get("permissions")));
    if permissions.is_empty() {
        permissions = permission_list(actor_json.get("permissions"));
    }
    if permissions.is_empty() {
        permissions = vec!["people.manage".to_owned(), "organization.manage".to_owned()];
    }
    DraftActor {
        company_id: company_id.to_owned(),
        user_id: field_str(actor_json, "userId").unwrap_or_default(),
        assignment_id: field_str(actor_json, "assignmentId").unwrap_or_default(),
        permissions,
        branch_id: field_opt_str(actor_json, "branchId"),
        department_id: field_opt_str(actor_json, "departmentId"),
        scope_kind: actor_json
            .get("scope")
            .and_then(|scope| scope.get("kind"))
            .and_then(Value::as_str)
            .map(ToOwned::to_owned)
            .unwrap_or_default(),
        assignment_scope: field_str(actor_json, "assignmentScope").unwrap_or_default(),
        holding_id: field_str(actor_json, "holdingId").unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn projection_and_placement_are_stable() {
        let definition = parse_definition(&json!({
            "items": [{"kind": "person", "id": "eng-1", "parked": false, "positionId": "pos-2"}],
            "reason": "Move staff",
            "effectiveAt": 1_800_000_000_000i64,
            "timezone": "Asia/Bangkok",
        }))
        .unwrap();
        let data = AccessData {
            people: vec![json!({
                "engagement_id": "eng-1", "person_id": "per-1", "position_id": "pos-1",
                "branch_id": "br-1", "department_id": "dep-1", "level_id": "lvl-2",
                "level_number": 2, "manager_person_id": null, "job_title": "Staff",
                "company_id": "acme-co", "status": "active", "person_status": "active",
                "legal_name": "Person One", "start_date": "2026-01-01", "end_date": null,
            })],
            positions: vec![
                json!({"id": "pos-1", "branch_id": "br-1", "department_id": "dep-1", "level_id": "lvl-2", "level_number": 2, "reports_to_position_id": null, "title": "Old", "active": 1, "company_id": "acme-co", "is_ceo": 0}),
                json!({"id": "pos-2", "branch_id": "br-1", "department_id": "dep-2", "level_id": "lvl-3", "level_number": 3, "reports_to_position_id": null, "title": "New", "active": 1, "company_id": "acme-co", "is_ceo": 0}),
            ],
            nodes: vec![
                json!({"id": "br-1", "kind": "branch", "display_name": "HQ", "branch_id": null, "status": "active", "hierarchy_revision": 1}),
                json!({"id": "dep-1", "kind": "department", "display_name": "Ops", "branch_id": "br-1", "status": "active", "hierarchy_revision": 1}),
                json!({"id": "dep-2", "kind": "department", "display_name": "Sales", "branch_id": "br-1", "status": "active", "hierarchy_revision": 1}),
            ],
            levels: vec![
                json!({"id": "lvl-2", "name": "Staff", "level_number": 2}),
                json!({"id": "lvl-3", "name": "Supervisor", "level_number": 3}),
            ],
        };
        let projected = project_organization(&data, &definition);
        assert_eq!(
            field_str(&projected.people[0], "position_id").as_deref(),
            Some("pos-2")
        );
        assert_eq!(
            field_str(&projected.people[0], "job_title").as_deref(),
            Some("New")
        );
        assert_eq!(changed_people(&data, &projected).len(), 1);
        let snap = source_snapshot(&data, &definition["items"][0]);
        assert_eq!(snap["id"], "eng-1");
        // Duplicate item keys are rejected by the schema port.
        assert!(
            parse_definition(&json!({
                "items": [
                    {"kind": "person", "id": "eng-1", "parked": false},
                    {"kind": "person", "id": "eng-1", "parked": false},
                ],
                "reason": "x", "effectiveAt": 1, "timezone": "UTC",
            }))
            .is_err()
        );
    }

    #[test]
    fn leave_recommendation_overlap_and_window() {
        let policy = Some(("pol-1".to_owned(), "2026-01-01".to_owned()));
        let rec =
            leave_default_recommendation(policy.clone(), None, None, Some("lvl-2"), "2026-02-01")
                .unwrap()
                .unwrap();
        assert_eq!(rec.effective, "2026-02-01");
        assert_eq!(rec.end, "2026-01-31");
        let existing = Some((
            "asg-1".to_owned(),
            "2026-03-01".to_owned(),
            None,
            "level-2-default".to_owned(),
        ));
        let error =
            leave_default_recommendation(policy, existing, None, Some("lvl-2"), "2026-02-01")
                .unwrap_err();
        assert_eq!(error.code, "LEAVE_ASSIGNMENT_OVERLAP");
    }
}

#[cfg(test)]
mod extra_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn graph_blockers_use_supplied_business_date() {
        let definition = serde_json::json!({
            "items": [{"kind": "person", "id": "eng-1", "parked": false, "positionId": "pos-3"}],
            "reason": "Move staff",
            "effectiveAt": 1767288600000_i64,
            "timezone": "Asia/Bangkok",
            "managers": {},
            "leave": {},
        });
        let data = AccessData {
            people: vec![
                serde_json::json!({
                    "engagement_id": "eng-1", "person_id": "per-1", "position_id": "pos-1",
                    "branch_id": "br-1", "department_id": "dep-1", "level_id": "lvl-2",
                    "level_number": 2, "manager_person_id": "per-2", "job_title": "Staff",
                    "company_id": "acme-co", "status": "active", "person_status": "active",
                    "legal_name": "Person One", "start_date": "2026-01-01", "end_date": null,
                }),
                serde_json::json!({
                    "engagement_id": "eng-2", "person_id": "per-2", "position_id": "pos-2",
                    "branch_id": "br-1", "department_id": "dep-1", "level_id": "lvl-1",
                    "level_number": 1, "manager_person_id": null, "job_title": "Lead",
                    "company_id": "acme-co", "status": "active", "person_status": "active",
                    "legal_name": "Manager One", "start_date": "2026-01-02", "end_date": null,
                }),
            ],
            positions: vec![
                serde_json::json!({"id": "pos-1", "branch_id": "br-1", "department_id": "dep-1", "level_id": "lvl-2", "level_number": 2, "reports_to_position_id": null, "title": "Old", "active": 1, "company_id": "acme-co", "is_ceo": 0}),
                serde_json::json!({"id": "pos-2", "branch_id": "br-1", "department_id": "dep-1", "level_id": "lvl-1", "level_number": 1, "reports_to_position_id": null, "title": "Lead", "active": 1, "company_id": "acme-co", "is_ceo": 0}),
                serde_json::json!({"id": "pos-3", "branch_id": "br-1", "department_id": "dep-1", "level_id": "lvl-2", "level_number": 2, "reports_to_position_id": null, "title": "New", "active": 1, "company_id": "acme-co", "is_ceo": 0}),
            ],
            nodes: vec![
                serde_json::json!({"id": "br-1", "kind": "branch", "display_name": "HQ", "branch_id": null, "status": "active", "hierarchy_revision": 1}),
                serde_json::json!({"id": "dep-1", "kind": "department", "display_name": "Ops", "branch_id": "br-1", "status": "active", "hierarchy_revision": 1}),
            ],
            levels: vec![
                serde_json::json!({"id": "lvl-1", "name": "Lead", "level_number": 1}),
                serde_json::json!({"id": "lvl-2", "name": "Staff", "level_number": 2}),
            ],
        };
        let before = draft_graph_blockers(&data, &definition, "2026-01-01");
        assert_eq!(
            before,
            vec![
                "Person One: The reporting manager needs one active engagement in this company."
                    .to_owned()
            ]
        );
        assert!(draft_graph_blockers(&data, &definition, "2026-01-02").is_empty());
    }

    #[test]
    fn utc_dates() {
        assert_eq!(utc_date_of_ms(0), "1970-01-01");
        assert_eq!(
            parse_iso_days("2026-02-01"),
            Some(days_from_civil(2026, 2, 1))
        );
        assert_eq!(iso_of_days(days_from_civil(2026, 3, 1) - 1), "2026-02-28");
    }

    #[test]
    fn remap_snapshot_moves_department_and_nodes() {
        let saved = json!({
            "people": [{"id": "e1", "departmentId": "dep-old", "branchId": "br-1"}],
            "positions": [{"id": "p1", "departmentId": "dep-old"}],
            "nodes": [
                {"id": "dep-old", "branchId": null, "status": "archived", "version": 7},
                {"id": "br-1"}
            ],
            "members": ["e1"],
        });
        let mappings = vec![Mapping {
            old_id: "dep-old".to_owned(),
            new_id: "dep-new".to_owned(),
            branch_id: "br-9".to_owned(),
        }];
        let out = remap_snapshot(&saved, &mappings);
        assert_eq!(out["people"][0]["departmentId"], "dep-new");
        assert_eq!(out["people"][0]["branchId"], "br-9");
        assert_eq!(out["positions"][0]["departmentId"], "dep-new");
        assert_eq!(out["nodes"][0]["id"], "br-1");
        assert_eq!(out["nodes"][1]["id"], "dep-new");
        assert_eq!(out["nodes"][1]["status"], "active");
        assert_eq!(out["nodes"][1]["version"], 1);
        assert_eq!(out["members"][0], "e1");
    }

    #[test]
    fn saved_actor_restores_permissions_and_company() {
        let actor = saved_actor(
            &json!({
                "userId": "u1", "assignmentId": "a1", "companyId": "other",
                "branchId": null, "departmentId": null,
                "scope": {"kind": "holding"}, "assignmentScope": "holding",
                "holdingId": "h1",
                "iam": {"permissions": ["people.manage", "organization.manage", "iam.read"]},
            }),
            "co-1",
        );
        assert_eq!(actor.company_id, "co-1");
        assert_eq!(actor.user_id, "u1");
        assert!(actor.has("iam.read"));
        let fallback = saved_actor(
            &json!({"userId": "u2", "assignmentId": "a2", "role": "holding_owner"}),
            "co-2",
        );
        assert!(fallback.has("people.manage") && fallback.has("organization.manage"));
    }
}

/// Retained `projectOrganizationAccess` + `assertOrganizationAccess`
/// over the raw roster snapshot.
pub fn project_access(
    branch_id: Option<&str>,
    department_id: Option<&str>,
    may_read_iam: bool,
    may_manage_people: bool,
    may_manage_organization: bool,
    snapshot: AccessData,
    today: &str,
) -> Result<AccessData, BusinessError> {
    if !may_read_iam && !may_manage_people && !may_manage_organization {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PERMISSION_REQUIRED",
            "Your selected role cannot view organization and access.",
        ));
    }
    let in_scope = |row: &Value| {
        let branch_ok =
            branch_id.is_none() || field_opt_str(row, "branch_id").as_deref() == branch_id;
        let department_ok = department_id.is_none()
            || field_opt_str(row, "department_id").as_deref() == department_id;
        branch_ok && department_ok
    };
    let positions: Vec<Value> = snapshot
        .positions
        .iter()
        .filter(|row| field_is_one(row, "active") && in_scope(row))
        .cloned()
        .collect();
    let people: Vec<Value> = snapshot
        .people
        .iter()
        .filter(|row| in_scope(row))
        .map(|person| {
            let mut out = person.clone();
            if !may_manage_people && let Some(map) = out.as_object_mut() {
                map.insert("email".to_owned(), Value::Null);
                map.insert("start_date".to_owned(), Value::String(String::new()));
                map.insert("end_date".to_owned(), Value::Null);
            }
            // Retained issues run over the unfiltered snapshot
            // person (pre-masking).
            let issues = reporting_issues(person, &snapshot.people, &snapshot.positions, today);
            if let Some(map) = out.as_object_mut() {
                map.insert(
                    "issues".to_owned(),
                    Value::Array(issues.into_iter().map(Value::String).collect()),
                );
            }
            out
        })
        .collect();
    Ok(AccessData {
        people,
        positions,
        nodes: snapshot.nodes,
        levels: snapshot.levels,
    })
}
