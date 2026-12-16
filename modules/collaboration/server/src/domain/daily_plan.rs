//! Pure daily-plan contract, mirrored from the retained TypeScript
//! `modules/work-projection/server/src/domain/daily-plan.ts`,
//! `application/daily-plan.ts` and the route in
//! `products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/daily-plan/route.ts`.
//!
//! The plan stores references only (`staff_daily_plans.items_json`); every
//! read re-resolves current authorized work from the caller snapshot and
//! hides references that are no longer visible. No SQL, axum or I/O here:
//! the owner statements live in [`crate::adapters::daily_plan_pg`].
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::collections::HashMap;

/// Exact owner read (`wp_daily_plan_read` in the work-projection registry).
pub const DAILY_PLAN_READ_SQL: &str = "SELECT items_json,version FROM staff_daily_plans WHERE company_id=$1 AND user_id=$2 AND plan_date=$3";
/// Exact version-guarded owner write (`wp_daily_plan_write`, arity 8).
pub const DAILY_PLAN_WRITE_SQL: &str = "INSERT INTO staff_daily_plans(company_id,user_id,plan_date,items_json,version,last_command_id,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(company_id,user_id,plan_date) DO UPDATE SET items_json=excluded.items_json,version=excluded.version,last_command_id=excluded.last_command_id,updated_at=excluded.updated_at WHERE staff_daily_plans.version=$8";

pub const MAX_PLAN_ITEMS: usize = 40;

fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Strict `z.iso.date()` shape: `YYYY-MM-DD` and a real calendar date.
pub fn valid_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    if !bytes
        .iter()
        .enumerate()
        .all(|(i, b)| i == 4 || i == 7 || b.is_ascii_digit())
    {
        return false;
    }
    let year: i64 = value[..4].parse().unwrap_or(-1);
    let month: i64 = value[5..7].parse().unwrap_or(0);
    let day: i64 = value[8..10].parse().unwrap_or(0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => return false,
    };
    (1..=days).contains(&day)
}

pub fn parse_iso_date(value: Option<&str>) -> Result<String, BusinessError> {
    let date = value.unwrap_or("");
    if valid_iso_date(date) {
        Ok(date.to_owned())
    } else {
        Err(validation("Invalid ISO date"))
    }
}

/// `JSON.stringify([type, id, variant])`; a missing variant stringifies to
/// `null`, matching the stored-row assembly for legacy rows.
pub fn reference_key(item_type: &str, id: &str, variant: Option<&str>) -> String {
    serde_json::to_string(&(item_type, id, variant)).unwrap_or_default()
}

/// One authorized work item as supplied by the composition snapshot port
/// (the TS `workSnapshot` items; only the fields `visibleWork` reads).
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct SnapshotItem {
    #[serde(rename = "type", default)]
    pub item_type: String,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub detail: String,
    #[serde(default)]
    pub href: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub queue: String,
    #[serde(rename = "dueAt", default)]
    pub due_at: Option<Value>,
    #[serde(rename = "updatedAt", default)]
    pub updated_at: i64,
    #[serde(rename = "nextAction", default)]
    pub next_action: Option<Value>,
    #[serde(rename = "actionKind", default)]
    pub action_kind: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct WorkSnapshot {
    #[serde(default)]
    pub items: Vec<SnapshotItem>,
    #[serde(rename = "unavailableSources", default)]
    pub unavailable_sources: Vec<String>,
}

/// TS `visibleWork`: the plan-facing projection of a snapshot item.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct DailyPlanWork {
    #[serde(rename = "type")]
    pub item_type: String,
    pub id: String,
    pub variant: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub queue: String,
    #[serde(rename = "dueAt")]
    pub due_at: Option<Value>,
    #[serde(rename = "updatedAt")]
    pub updated_at: i64,
    #[serde(rename = "nextAction")]
    pub next_action: Option<Value>,
}

pub fn visible_work(item: &SnapshotItem) -> DailyPlanWork {
    DailyPlanWork {
        item_type: item.item_type.clone(),
        id: item.id.clone(),
        variant: if item.action_kind.as_deref() == Some("override") {
            "override".into()
        } else {
            "record".into()
        },
        title: item.title.clone(),
        detail: item.detail.clone(),
        href: item.href.clone(),
        status: item.status.clone(),
        queue: item.queue.clone(),
        due_at: item.due_at.clone(),
        updated_at: item.updated_at,
        next_action: item.next_action.clone(),
    }
}

/// TS `currentItems`: insertion-ordered map keyed by reference; a later
/// duplicate keeps its first position with the newest value (JS `Map`).
pub struct CurrentItems {
    order: Vec<String>,
    map: HashMap<String, DailyPlanWork>,
}

impl CurrentItems {
    pub fn get(&self, key: &str) -> Option<&DailyPlanWork> {
        self.map.get(key)
    }
    pub fn values(&self) -> Vec<&DailyPlanWork> {
        self.order.iter().filter_map(|k| self.map.get(k)).collect()
    }
}

pub fn current_items(snapshot: &WorkSnapshot) -> CurrentItems {
    let mut order = Vec::new();
    let mut map = HashMap::new();
    for item in &snapshot.items {
        let work = visible_work(item);
        let key = reference_key(&work.item_type, &work.id, Some(&work.variant));
        if !map.contains_key(&key) {
            order.push(key.clone());
        }
        map.insert(key, work);
    }
    CurrentItems { order, map }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlanSaveItem {
    #[serde(rename = "type")]
    pub item_type: String,
    pub id: String,
    pub variant: String,
    #[serde(rename = "startMinute")]
    pub start_minute: Option<i64>,
    #[serde(rename = "plannedMinutes")]
    pub planned_minutes: Option<i64>,
    #[serde(rename = "sourceUpdatedAt")]
    pub source_updated_at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PlanSave {
    pub date: String,
    #[serde(rename = "expectedVersion")]
    pub expected_version: i64,
    pub items: Vec<PlanSaveItem>,
}

/// Stored form strips `sourceUpdatedAt` (references only).
#[derive(Serialize)]
struct StoredItem<'a> {
    #[serde(rename = "type")]
    item_type: &'a str,
    id: &'a str,
    variant: &'a str,
    #[serde(rename = "startMinute")]
    start_minute: Option<i64>,
    #[serde(rename = "plannedMinutes")]
    planned_minutes: Option<i64>,
}

fn object_keys<'a>(
    value: &'a Value,
    allowed: &[&str],
) -> Result<&'a Map<String, Value>, BusinessError> {
    let map = value
        .as_object()
        .ok_or_else(|| validation("Expected object"))?;
    if map.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(validation("Unexpected key"));
    }
    Ok(map)
}

fn bounded_string(
    map: &Map<String, Value>,
    key: &str,
    max: usize,
) -> Result<String, BusinessError> {
    let text = map
        .get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| validation("Expected string"))?;
    let len = text.chars().count();
    if len == 0 {
        return Err(validation("String must contain at least 1 character(s)"));
    }
    if len > max {
        return Err(validation(match max {
            80 => "String must contain at most 80 character(s)",
            _ => "String must contain at most 200 character(s)",
        }));
    }
    Ok(text.to_owned())
}

fn nullable_int(
    map: &Map<String, Value>,
    key: &str,
    min: i64,
    max: i64,
    range_msg: &'static str,
) -> Result<Option<i64>, BusinessError> {
    match map.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let n = value
                .as_i64()
                .ok_or_else(|| validation("Expected integer"))?;
            if !(min..=max).contains(&n) {
                return Err(validation(range_msg));
            }
            Ok(Some(n))
        }
    }
}

/// TS `dailyPlanSaveSchema` (strict), including the superRefine rules.
pub fn parse_plan_save(raw: &Value) -> Result<PlanSave, BusinessError> {
    let map = object_keys(raw, &["date", "expectedVersion", "items"])?;
    let date = parse_iso_date(map.get("date").and_then(Value::as_str))?;
    let expected_version = map
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .filter(|v| *v >= 0)
        .ok_or_else(|| validation("Expected non-negative integer"))?;
    let raw_items = map
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| validation("Expected array"))?;
    if raw_items.len() > MAX_PLAN_ITEMS {
        return Err(validation("Array must contain at most 40 element(s)"));
    }
    let mut seen = std::collections::HashSet::new();
    let mut items = Vec::with_capacity(raw_items.len());
    for raw_item in raw_items {
        let item = object_keys(
            raw_item,
            &[
                "type",
                "id",
                "variant",
                "startMinute",
                "plannedMinutes",
                "sourceUpdatedAt",
            ],
        )?;
        let item_type = bounded_string(item, "type", 80)?;
        let id = bounded_string(item, "id", 200)?;
        let variant = match item.get("variant") {
            None | Some(Value::Null) => "record".to_owned(),
            Some(Value::String(v)) if v == "record" || v == "override" => v.clone(),
            Some(_) => {
                return Err(validation(
                    "Invalid enum value. Expected 'record' | 'override'",
                ));
            }
        };
        let start_minute = nullable_int(
            item,
            "startMinute",
            0,
            1439,
            "Number must be less than or equal to 1439",
        )?;
        let planned_minutes = nullable_int(
            item,
            "plannedMinutes",
            1,
            1440,
            "Number must be greater than or equal to 1",
        )?;
        let source_updated_at = item
            .get("sourceUpdatedAt")
            .and_then(Value::as_i64)
            .filter(|v| *v >= 0)
            .ok_or_else(|| validation("Expected non-negative integer"))?;
        if !seen.insert(reference_key(&item_type, &id, Some(&variant))) {
            return Err(validation("Add each work item only once per day."));
        }
        if start_minute.is_some() && planned_minutes.is_none() {
            return Err(validation("Set a duration for a timed work block."));
        }
        if let (Some(s), Some(p)) = (start_minute, planned_minutes)
            && s + p > 1440
        {
            return Err(validation("Finish the time block within the selected day."));
        }
        items.push(PlanSaveItem {
            item_type,
            id,
            variant,
            start_minute,
            planned_minutes,
            source_updated_at,
        });
    }
    Ok(PlanSave {
        date,
        expected_version,
        items,
    })
}

pub fn record_id(company_id: &str, user_id: &str, date: &str) -> String {
    format!("daily-plan:{company_id}:{user_id}:{date}")
}

/// `saveDailyPlan` visibility checks; on success returns the stored
/// `items_json` (no `sourceUpdatedAt`, no titles).
pub fn checked_stored_items(
    save: &PlanSave,
    snapshot: &WorkSnapshot,
) -> Result<String, BusinessError> {
    let visible = current_items(snapshot);
    for item in &save.items {
        let key = reference_key(&item.item_type, &item.id, Some(&item.variant));
        let Some(current) = visible.get(&key) else {
            return Err(if !snapshot.unavailable_sources.is_empty() {
                BusinessError::new(
                    FailureKind::Unavailable,
                    "PLAN_SOURCE_UNAVAILABLE",
                    "A work source is temporarily unavailable. Try saving again when it returns.",
                )
            } else {
                BusinessError::new(
                    FailureKind::Forbidden,
                    "PLAN_ITEM_UNAVAILABLE",
                    "A planned work item is no longer available to you.",
                )
            });
        };
        if current.updated_at != item.source_updated_at {
            return Err(BusinessError::new(
                FailureKind::Conflict,
                "PLAN_ITEM_CHANGED",
                "A planned work item changed. Reload the plan before saving.",
            ));
        }
    }
    let stored: Vec<StoredItem<'_>> = save
        .items
        .iter()
        .map(|i| StoredItem {
            item_type: &i.item_type,
            id: &i.id,
            variant: &i.variant,
            start_minute: i.start_minute,
            planned_minutes: i.planned_minutes,
        })
        .collect();
    serde_json::to_string(&stored).map_err(|_| validation("Expected serializable plan"))
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlanRow {
    pub items_json: String,
    pub version: i64,
}

fn plan_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "DAILY_PLAN_UNAVAILABLE",
        "The daily plan could not be read.",
    )
}

/// TS `readDailyPlan` assembly: stored references resolve against the
/// current snapshot; invisible references only count into `hiddenCount`.
pub fn assemble_read(
    date: &str,
    company_id: &str,
    user_id: &str,
    row: Option<&PlanRow>,
    snapshot: &WorkSnapshot,
) -> Result<Value, BusinessError> {
    let stored: Vec<Value> = match row {
        Some(r) => serde_json::from_str(&r.items_json).map_err(|_| plan_unavailable())?,
        None => Vec::new(),
    };
    let visible = current_items(snapshot);
    let mut items = Vec::new();
    for raw in &stored {
        let obj = raw.as_object();
        let key = obj.and_then(|o| {
            let t = o.get("type").and_then(Value::as_str)?;
            let id = o.get("id").and_then(Value::as_str)?;
            let v = o.get("variant").and_then(Value::as_str);
            Some(reference_key(t, id, v))
        });
        let work = key.as_deref().and_then(|k| visible.get(k));
        if let (Some(work), Some(obj)) = (work, obj) {
            let mut item = obj.clone();
            item.insert("sourceUpdatedAt".into(), json!(work.updated_at));
            item.insert(
                "work".into(),
                serde_json::to_value(work).map_err(|_| plan_unavailable())?,
            );
            items.push(Value::Object(item));
        }
    }
    let stored_len = stored.len() as i64;
    let choices: Vec<Value> = visible
        .values()
        .into_iter()
        .filter(|w| w.queue != "completed")
        .map(|w| serde_json::to_value(w).unwrap_or(Value::Null))
        .collect();
    Ok(json!({
        "date": date,
        "ownerKey": serde_json::to_string(&[company_id, user_id]).unwrap_or_default(),
        "version": row.map_or(0, |r| r.version),
        "items": items,
        "choices": choices,
        "hiddenCount": stored_len - items.len() as i64,
        "sourcesUnavailable": !snapshot.unavailable_sources.is_empty(),
    }))
}

/// Route `canonicalDestinationLinks` fallback branch: only the hardcoded
/// prefix list from `destination-links.ts` is applied here (the full
/// route-prefix registry stays in TypeScript; `/api/`, `/holdings/`,
/// `/platform` and absolute URLs pass through unchanged).
fn canonical_href(href: &str, holding_slug: &str) -> String {
    const KNOWN: [&str; 8] = [
        "work",
        "calendar",
        "inbox",
        "sales",
        "customers",
        "knowledge",
        "pos",
        "pms",
    ];
    if href.starts_with("/api/")
        || href.starts_with("/holdings/")
        || href.starts_with("/platform")
        || href.starts_with("http://")
        || href.starts_with("https://")
        || !href.starts_with('/')
    {
        return href.to_owned();
    }
    let source = href[1..].split(['?', '#']).next().unwrap_or("");
    let first = source.split('/').next().unwrap_or("");
    if KNOWN.contains(&first) || KNOWN.contains(&source) {
        format!("/holdings/{holding_slug}{href}")
    } else {
        href.to_owned()
    }
}

fn is_href_key(key: &str) -> bool {
    key == "href"
        || (key.ends_with("Href")
            && key[..key.len() - 4]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !key[..key.len() - 4].is_empty())
        || (key.ends_with("_href")
            && key[..key.len() - 5]
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
            && !key[..key.len() - 5].is_empty())
}

pub fn canonicalize_links(value: &mut Value, holding_slug: &str) {
    match value {
        Value::Array(items) => {
            for item in items {
                canonicalize_links(item, holding_slug);
            }
        }
        Value::Object(map) => {
            for (key, item) in map.iter_mut() {
                if is_href_key(key)
                    && let Some(href) = item.as_str().map(str::to_owned)
                {
                    *item = Value::String(canonical_href(&href, holding_slug));
                } else {
                    canonicalize_links(item, holding_slug);
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snapshot() -> WorkSnapshot {
        serde_json::from_value(json!({
            "items": [{
                "type": "staff_task", "id": "task-1", "title": "Prepare meeting room",
                "detail": "Check supplies", "href": "/staff-tasks/task-1",
                "status": "ready", "queue": "todo", "updatedAt": 100, "dueAt": null,
                "nextAction": "Open"
            }],
            "unavailableSources": []
        }))
        .unwrap()
    }

    #[test]
    fn iso_dates_are_strict_calendar_dates() {
        assert!(valid_iso_date("2026-09-26"));
        assert!(valid_iso_date("2024-02-29"));
        assert!(!valid_iso_date("2026-02-29"));
        assert!(!valid_iso_date("2026-13-01"));
        assert!(!valid_iso_date("2026-9-26"));
        assert!(!valid_iso_date("2026-09-26T00:00:00Z"));
        assert!(parse_iso_date(None).is_err());
    }

    #[test]
    fn save_schema_defaults_and_refinements() {
        let save = parse_plan_save(&json!({
            "date": "2026-09-26", "expectedVersion": 0,
            "items": [{"type": "staff_task", "id": "task-1", "sourceUpdatedAt": 100}]
        }))
        .unwrap();
        assert_eq!(save.items[0].variant, "record");
        assert_eq!(save.items[0].start_minute, None);
        let dup = parse_plan_save(&json!({
            "date": "2026-09-26", "expectedVersion": 0,
            "items": [
                {"type": "t", "id": "1", "sourceUpdatedAt": 1},
                {"type": "t", "id": "1", "sourceUpdatedAt": 1}
            ]
        }));
        assert_eq!(
            dup.unwrap_err().message,
            "Add each work item only once per day."
        );
        let no_duration = parse_plan_save(&json!({
            "date": "2026-09-26", "expectedVersion": 0,
            "items": [{"type": "t", "id": "1", "sourceUpdatedAt": 1, "startMinute": 540}]
        }));
        assert_eq!(
            no_duration.unwrap_err().message,
            "Set a duration for a timed work block."
        );
        let overflow = parse_plan_save(&json!({
            "date": "2026-09-26", "expectedVersion": 0,
            "items": [{"type": "t", "id": "1", "sourceUpdatedAt": 1, "startMinute": 1430, "plannedMinutes": 30}]
        }));
        assert_eq!(
            overflow.unwrap_err().message,
            "Finish the time block within the selected day."
        );
        let strict = parse_plan_save(&json!({
            "date": "2026-09-26", "expectedVersion": 0, "items": [], "extra": 1
        }));
        assert!(strict.is_err());
        let too_many = parse_plan_save(&json!({
            "date": "2026-09-26", "expectedVersion": 0,
            "items": (0..41).map(|i| json!({"type": "t", "id": format!("{i}"), "sourceUpdatedAt": 1})).collect::<Vec<_>>()
        }));
        assert!(too_many.is_err());
    }

    #[test]
    fn read_hides_invisible_refs_and_save_checks_current_version() {
        let row = PlanRow {
            items_json: r#"[{"type":"staff_task","id":"task-1","variant":"record","startMinute":540,"plannedMinutes":60}]"#.into(),
            version: 1,
        };
        let view = assemble_read("2026-09-26", "company", "user", Some(&row), &snapshot()).unwrap();
        assert_eq!(view["ownerKey"], json!(r#"["company","user"]"#));
        assert_eq!(view["version"], 1);
        assert_eq!(view["items"][0]["sourceUpdatedAt"], 100);
        assert_eq!(view["items"][0]["work"]["dueAt"], Value::Null);
        assert_eq!(view["choices"].as_array().unwrap().len(), 1);
        let empty = WorkSnapshot::default();
        let hidden = assemble_read("2026-09-26", "company", "user", Some(&row), &empty).unwrap();
        assert_eq!(hidden["hiddenCount"], 1);
        assert_eq!(hidden["items"], json!([]));
        let save = parse_plan_save(&json!({
            "date": "2026-09-26", "expectedVersion": 0,
            "items": [{"type": "staff_task", "id": "task-1", "sourceUpdatedAt": 101}]
        }))
        .unwrap();
        assert_eq!(
            checked_stored_items(&save, &snapshot()).unwrap_err().code,
            "PLAN_ITEM_CHANGED"
        );
        let missing = WorkSnapshot {
            items: vec![],
            unavailable_sources: vec!["Tasks".into()],
        };
        let save100 = parse_plan_save(&json!({
            "date": "2026-09-26", "expectedVersion": 0,
            "items": [{"type": "staff_task", "id": "task-1", "sourceUpdatedAt": 100}]
        }))
        .unwrap();
        assert_eq!(
            checked_stored_items(&save100, &missing).unwrap_err().code,
            "PLAN_SOURCE_UNAVAILABLE"
        );
        assert_eq!(
            checked_stored_items(&save100, &empty).unwrap_err().code,
            "PLAN_ITEM_UNAVAILABLE"
        );
        let stored = checked_stored_items(&save100, &snapshot()).unwrap();
        assert!(!stored.contains("sourceUpdatedAt") && !stored.contains("Prepare"));
        assert_eq!(
            record_id("c", "u", "2026-09-26"),
            "daily-plan:c:u:2026-09-26"
        );
    }

    #[test]
    fn canonical_links_prefix_only_known_workspace_hrefs() {
        let mut value = json!({"href": "/work/actions", "apiHref": "/api/x", "other": "/work"});
        canonicalize_links(&mut value, "acme");
        assert_eq!(value["href"], "/holdings/acme/work/actions");
        assert_eq!(value["apiHref"], "/api/x");
        assert_eq!(value["other"], "/work");
    }
}
