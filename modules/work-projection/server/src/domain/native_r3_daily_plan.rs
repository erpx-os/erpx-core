//! Pure parity for the native daily-plan route (R3, lane r15w24).
//!
//! Mirrors `products/apps/ui/src/routes/api/v1/holdings/[holdingSlug]/daily-plan/route.ts`
//! over `modules/work-projection/server/src/{domain,application}/daily-plan.ts`
//! exactly: strict `z.iso.date()` dates, the strict save schema with its
//! superRefine rules, reference-only storage resolved against the current
//! authorized snapshot on every read, and the save gates (replay is owned
//! by the adapter's replay port; this module owns the visible/unchanged
//! checks). SQL, authority and HTTP live in `adapters::native_r3_daily_plan`.

use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};

/// Verified actor facts (`Pick<WorkContext, "companyId" | "userId">`).
#[derive(Clone, Debug, PartialEq)]
pub struct DailyPlanActor {
    pub company_id: String,
    pub user_id: String,
}

/// One stored/planned reference (`referenceSchema` + planned fields).
#[derive(Clone, Debug, PartialEq)]
pub struct PlanReference {
    pub kind: String,
    pub id: String,
    pub variant: String,
    pub start_minute: Option<i64>,
    pub planned_minutes: Option<i64>,
}

impl PlanReference {
    /// Stored wire shape (`StoredItem`), field order as in TS.
    pub fn wire(&self) -> Value {
        serde_json::json!({
            "type": self.kind,
            "id": self.id,
            "variant": self.variant,
            "startMinute": self.start_minute,
            "plannedMinutes": self.planned_minutes,
        })
    }
}

/// One parsed save item (`plannedItemSchema`).
#[derive(Clone, Debug, PartialEq)]
pub struct PlanItemInput {
    pub reference: PlanReference,
    pub source_updated_at: i64,
}

/// Parsed save body (`dailyPlanSaveSchema`, strict).
#[derive(Clone, Debug, PartialEq)]
pub struct DailyPlanSave {
    pub date: String,
    pub expected_version: i64,
    pub items: Vec<PlanItemInput>,
}

/// Stored plan row (`PlanRow`).
#[derive(Clone, Debug, PartialEq)]
pub struct PlanRow {
    pub items_json: String,
    pub version: i64,
}

/// Save outcome (`DailyPlanResult`).
#[derive(Clone, Debug, PartialEq)]
pub struct DailyPlanResult {
    pub date: String,
    pub version: i64,
}

impl DailyPlanResult {
    pub fn wire(&self) -> Value {
        serde_json::json!({"date": self.date, "version": self.version})
    }
}

/// One visible snapshot work item (the `WorkItem` fields the plan reads).
#[derive(Clone, Debug, PartialEq)]
pub struct SnapshotWork {
    pub kind: String,
    pub id: String,
    pub title: String,
    pub detail: String,
    pub href: String,
    pub status: String,
    pub queue: String,
    pub due_at: Option<i64>,
    pub updated_at: i64,
    /// `None` mirrors a TS `undefined` `nextAction` (key dropped on the
    /// wire); `Some("")` stays present verbatim.
    pub next_action: Option<String>,
    /// TS `actionKind === "override"` derivation.
    pub is_override: bool,
}

/// Current authorized work plus source availability (`WorkSnapshot`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DailyPlanSnapshot {
    pub items: Vec<SnapshotWork>,
    pub unavailable_sources: bool,
}

impl SnapshotWork {
    pub fn variant(&self) -> &'static str {
        if self.is_override {
            "override"
        } else {
            "record"
        }
    }

    /// TS `visibleWork` pick, in field order.
    pub fn wire(&self) -> Value {
        let mut work = serde_json::json!({
            "type": self.kind,
            "id": self.id,
            "variant": self.variant(),
            "title": self.title,
            "detail": self.detail,
            "href": self.href,
            "status": self.status,
            "queue": self.queue,
            "dueAt": self.due_at,
            "updatedAt": self.updated_at,
        });
        if let Some(next_action) = &self.next_action {
            work["nextAction"] = Value::String(next_action.clone());
        }
        work
    }
}

pub fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

pub fn invalid_date() -> BusinessError {
    validation("date must be a valid ISO date.")
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_WORK_UNAVAILABLE",
        "The native Work service is unavailable.",
    )
}

/// Strict `z.iso.date()` equivalent: `YYYY-MM-DD` and a real calendar day.
pub fn valid_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| value[range].bytes().all(|b| b.is_ascii_digit());
    if !digits(0..4) || !digits(5..7) || !digits(8..10) {
        return false;
    }
    let year: i64 = value[..4].parse().unwrap_or_default();
    let month: i64 = value[5..7].parse().unwrap_or_default();
    let day: i64 = value[8..10].parse().unwrap_or_default();
    if !(1..=12).contains(&month) || day < 1 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month = match month {
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    day <= days_in_month
}

/// TS `dailyPlanReferenceKey`.
pub fn reference_key(kind: &str, id: &str, variant: &str) -> String {
    serde_json::json!([kind, id, variant]).to_string()
}

/// Replay record id (`daily-plan:{companyId}:{userId}:{date}`) under the
/// `daily.plan.save` command kind.
pub const SAVE_KIND: &str = "daily.plan.save";

pub fn record_id(company_id: &str, user_id: &str, date: &str) -> String {
    format!("daily-plan:{company_id}:{user_id}:{date}")
}

/// Owner-write audit id of the native read (`wp_daily_plan_read` arm).
pub fn read_audit_id(company_id: &str, user_id: &str, date: &str) -> String {
    format!("wp-daily-plan-read:{company_id}:{user_id}:{date}")
}

/// Owner-write audit id of the native write (`wp_daily_plan_write` arm).
pub fn write_audit_id(key: &str) -> String {
    format!("wp-daily-plan:{key}")
}

/// Ledger receipt id the owner-write executor stamps for the write.
pub fn write_receipt_id(key: &str) -> String {
    format!(
        "work-owner-write:wp_daily_plan_write:{}",
        write_audit_id(key)
    )
}

fn unknown_key_error(
    body: &serde_json::Map<String, Value>,
    allowed: &[&str],
    message: &'static str,
) -> Result<(), BusinessError> {
    if body.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err(validation(message));
    }
    Ok(())
}

fn parse_item(raw: &Value) -> Result<PlanItemInput, BusinessError> {
    let Some(body) = raw.as_object() else {
        return Err(validation("Each planned item must be an object."));
    };
    unknown_key_error(
        body,
        &[
            "type",
            "id",
            "variant",
            "startMinute",
            "plannedMinutes",
            "sourceUpdatedAt",
        ],
        "A planned item has an unknown field.",
    )?;
    let kind = body
        .get("type")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty() && v.chars().count() <= 80)
        .ok_or_else(|| validation("type must be a string of 1 to 80 characters."))?
        .to_owned();
    let id = body
        .get("id")
        .and_then(Value::as_str)
        .filter(|v| !v.is_empty() && v.chars().count() <= 200)
        .ok_or_else(|| validation("id must be a string of 1 to 200 characters."))?
        .to_owned();
    let variant = match body.get("variant") {
        None => "record".to_owned(),
        Some(Value::String(value)) if value == "record" || value == "override" => value.clone(),
        _ => return Err(validation("variant must be record or override.")),
    };
    let optional_int = |field: &str,
                        min: i64,
                        max: i64,
                        message: &'static str|
     -> Result<Option<i64>, BusinessError> {
        match body.get(field) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_i64()
                .filter(|v| (min..=max).contains(v))
                .map(Some)
                .ok_or_else(|| validation(message)),
        }
    };
    let start_minute = optional_int(
        "startMinute",
        0,
        1439,
        "startMinute must be an integer between 0 and 1439.",
    )?;
    let planned_minutes = optional_int(
        "plannedMinutes",
        1,
        1440,
        "plannedMinutes must be an integer between 1 and 1440.",
    )?;
    let source_updated_at = body
        .get("sourceUpdatedAt")
        .and_then(Value::as_i64)
        .filter(|v| *v >= 0)
        .ok_or_else(|| validation("sourceUpdatedAt must be a nonnegative integer."))?;
    Ok(PlanItemInput {
        reference: PlanReference {
            kind,
            id,
            variant,
            start_minute,
            planned_minutes,
        },
        source_updated_at,
    })
}

/// Mirror of `dailyPlanSaveSchema` including the superRefine rules, in
/// the TS issue order (structure first, then per-item refine checks).
pub fn parse_daily_plan_save(raw: &Value) -> Result<DailyPlanSave, BusinessError> {
    let Some(body) = raw.as_object() else {
        return Err(validation("Daily plan must be an object."));
    };
    unknown_key_error(
        body,
        &["date", "expectedVersion", "items"],
        "The daily plan has an unknown field.",
    )?;
    let date = body
        .get("date")
        .and_then(Value::as_str)
        .filter(|v| valid_iso_date(v))
        .ok_or_else(invalid_date)?
        .to_owned();
    let expected_version = body
        .get("expectedVersion")
        .and_then(Value::as_i64)
        .filter(|v| *v >= 0)
        .ok_or_else(|| validation("expectedVersion must be a nonnegative integer."))?;
    let raw_items = body
        .get("items")
        .and_then(Value::as_array)
        .ok_or_else(|| validation("items must be an array."))?;
    if raw_items.len() > 40 {
        return Err(validation("items must contain at most 40 entries."));
    }
    let mut items = Vec::with_capacity(raw_items.len());
    for raw_item in raw_items.iter() {
        items.push(parse_item(raw_item)?);
    }
    let mut seen = HashSet::new();
    for item in items.iter() {
        let key = reference_key(
            &item.reference.kind,
            &item.reference.id,
            &item.reference.variant,
        );
        if !seen.insert(key) {
            return Err(validation("Add each work item only once per day."));
        }
        if item.reference.start_minute.is_some() && item.reference.planned_minutes.is_none() {
            return Err(validation("Set a duration for a timed work block."));
        }
        if let (Some(start), Some(planned)) =
            (item.reference.start_minute, item.reference.planned_minutes)
        {
            if start + planned > 1440 {
                return Err(validation("Finish the time block within the selected day."));
            }
        }
    }
    Ok(DailyPlanSave {
        date,
        expected_version,
        items,
    })
}

fn stored_reference(raw: &Value) -> PlanReference {
    PlanReference {
        kind: raw
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        id: raw
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        variant: raw
            .get("variant")
            .and_then(Value::as_str)
            .unwrap_or("record")
            .to_owned(),
        start_minute: raw.get("startMinute").and_then(Value::as_i64),
        planned_minutes: raw.get("plannedMinutes").and_then(Value::as_i64),
    }
}

/// TS `currentItems` Map semantics: a later duplicate overwrites the
/// value but keeps first-insertion order (the `choices` order).
pub fn current_items<'a>(
    snapshot: &'a DailyPlanSnapshot,
) -> (Vec<&'a SnapshotWork>, BTreeMap<String, &'a SnapshotWork>) {
    let mut order: Vec<String> = Vec::new();
    let mut by_key: BTreeMap<String, &'a SnapshotWork> = BTreeMap::new();
    for item in &snapshot.items {
        let key = reference_key(&item.kind, &item.id, item.variant());
        if !by_key.contains_key(&key) {
            order.push(key.clone());
        }
        by_key.insert(key, item);
    }
    let visible: Vec<&SnapshotWork> = order
        .iter()
        .filter_map(|key| by_key.get(key).copied())
        .collect();
    (visible, by_key)
}

/// TS `readDailyPlan` view assembly (pure): resolve stored references
/// against current work, count hidden ones, offer every non-completed
/// visible item as a choice.
pub fn resolve_read_view(
    actor: &DailyPlanActor,
    date: &str,
    row: Option<&PlanRow>,
    snapshot: &DailyPlanSnapshot,
) -> Result<Value, BusinessError> {
    if !valid_iso_date(date) {
        return Err(invalid_date());
    }
    let (visible, by_key) = current_items(snapshot);
    let stored: Vec<PlanReference> = match row {
        Some(row) => {
            let parsed: Value = serde_json::from_str(&row.items_json).map_err(|_| unavailable())?;
            let Some(items) = parsed.as_array() else {
                return Err(unavailable());
            };
            items.iter().map(stored_reference).collect()
        }
        None => Vec::new(),
    };
    let mut items = Vec::new();
    for reference in &stored {
        let key = reference_key(&reference.kind, &reference.id, &reference.variant);
        if let Some(work) = by_key.get(&key) {
            let mut entry = reference.wire();
            entry["sourceUpdatedAt"] = serde_json::json!(work.updated_at);
            entry["work"] = work.wire();
            items.push(entry);
        }
    }
    let choices: Vec<Value> = visible
        .iter()
        .filter(|work| work.queue != "completed")
        .map(|work| work.wire())
        .collect();
    Ok(serde_json::json!({
        "date": date,
        "ownerKey": serde_json::json!([actor.company_id, actor.user_id]).to_string(),
        "version": row.map(|row| row.version).unwrap_or(0),
        "items": items,
        "choices": choices,
        "hiddenCount": stored.len() - items.len(),
        "sourcesUnavailable": snapshot.unavailable_sources,
    }))
}

/// TS `saveDailyPlan` availability/staleness gate (pure). Replay runs
/// before this gate in the adapter, exactly as in TS.
pub fn gate_save_items(
    input: &DailyPlanSave,
    snapshot: &DailyPlanSnapshot,
) -> Result<(), BusinessError> {
    let (_, by_key) = current_items(snapshot);
    for item in &input.items {
        let key = reference_key(
            &item.reference.kind,
            &item.reference.id,
            &item.reference.variant,
        );
        let Some(current) = by_key.get(&key) else {
            return Err(if snapshot.unavailable_sources {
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
    Ok(())
}

/// Stored items JSON (`JSON.stringify(stored)`; references only, never
/// titles or other presentation fields).
pub fn stored_items_json(input: &DailyPlanSave) -> String {
    let stored: Vec<Value> = input
        .items
        .iter()
        .map(|item| item.reference.wire())
        .collect();
    Value::Array(stored).to_string()
}

/// Save outcome version (`expectedVersion + 1`).
pub fn next_version(expected_version: i64) -> i64 {
    expected_version + 1
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn actor() -> DailyPlanActor {
        DailyPlanActor {
            company_id: "company-1".into(),
            user_id: "user-1".into(),
        }
    }

    fn work(kind: &str, id: &str, queue: &str, updated_at: i64, is_override: bool) -> SnapshotWork {
        SnapshotWork {
            kind: kind.into(),
            id: id.into(),
            title: "Title".into(),
            detail: "Detail".into(),
            href: format!("/holdings/acme/work/{id}"),
            status: "open".into(),
            queue: queue.into(),
            due_at: None,
            updated_at,
            next_action: Some("Do it".into()),
            is_override,
        }
    }

    #[test]
    fn iso_date_is_strict() {
        assert!(valid_iso_date("2024-02-29"));
        assert!(!valid_iso_date("2026-02-29"));
        assert!(!valid_iso_date("2026-13-01"));
        assert!(!valid_iso_date("2026-1-01"));
        assert!(!valid_iso_date("2026-09-26T00:00:00Z"));
        assert!(!valid_iso_date(""));
    }

    #[test]
    fn reference_key_matches_ts_json() {
        assert_eq!(
            reference_key("task", "t1", "record"),
            r#"["task","t1","record"]"#
        );
        assert_eq!(
            reference_key("a\"b", "c", "override"),
            r#"["a\"b","c","override"]"#
        );
    }

    #[test]
    fn id_formats_match_ts_and_owner_write() {
        assert_eq!(SAVE_KIND, "daily.plan.save");
        assert_eq!(
            record_id("company-1", "user-1", "2026-12-14"),
            "daily-plan:company-1:user-1:2026-12-14"
        );
        assert_eq!(
            read_audit_id("company-1", "user-1", "2026-12-14"),
            "wp-daily-plan-read:company-1:user-1:2026-12-14"
        );
        assert_eq!(write_audit_id("key-1"), "wp-daily-plan:key-1");
        assert_eq!(
            write_receipt_id("key-1"),
            "work-owner-write:wp_daily_plan_write:wp-daily-plan:key-1"
        );
    }

    #[test]
    fn schema_defaults_and_refinements_match_ts() {
        let parsed = parse_daily_plan_save(&json!({
            "date":"2026-12-14","expectedVersion":0,
            "items":[{"type":"task","id":"t1","sourceUpdatedAt":1}]
        }))
        .unwrap();
        assert_eq!(parsed.items[0].reference.variant, "record");
        assert_eq!(parsed.items[0].reference.start_minute, None);
        assert_eq!(parsed.items[0].reference.planned_minutes, None);

        let dup = json!({"date":"2026-12-14","expectedVersion":0,"items":[{"type":"task","id":"t1","sourceUpdatedAt":1},{"type":"task","id":"t1","sourceUpdatedAt":1}]});
        assert_eq!(
            parse_daily_plan_save(&dup).unwrap_err().message,
            "Add each work item only once per day."
        );
        let untimed = json!({"date":"2026-12-14","expectedVersion":0,"items":[{"type":"task","id":"t1","startMinute":60,"sourceUpdatedAt":1}]});
        assert_eq!(
            parse_daily_plan_save(&untimed).unwrap_err().message,
            "Set a duration for a timed work block."
        );
        let overflow = json!({"date":"2026-12-14","expectedVersion":0,"items":[{"type":"task","id":"t1","startMinute":1400,"plannedMinutes":60,"sourceUpdatedAt":1}]});
        assert_eq!(
            parse_daily_plan_save(&overflow).unwrap_err().message,
            "Finish the time block within the selected day."
        );
        let distinct_variant = json!({"date":"2026-12-14","expectedVersion":0,"items":[{"type":"task","id":"t1","sourceUpdatedAt":1},{"type":"task","id":"t1","variant":"override","sourceUpdatedAt":1}]});
        assert!(parse_daily_plan_save(&distinct_variant).is_ok());
        let strict = json!({"date":"2026-12-14","expectedVersion":0,"items":[],"surprise":true});
        assert!(parse_daily_plan_save(&strict).is_err());
        let bad_item_key = json!({"date":"2026-12-14","expectedVersion":0,"items":[{"type":"task","id":"t1","sourceUpdatedAt":1,"title":"x"}]});
        assert!(parse_daily_plan_save(&bad_item_key).is_err());
    }

    #[test]
    fn current_items_later_duplicate_wins_first_order_kept() {
        let snapshot = DailyPlanSnapshot {
            items: vec![
                work("task", "t1", "todo", 1, false),
                work("task", "t2", "todo", 2, false),
                work("task", "t1", "waiting", 3, false),
            ],
            unavailable_sources: false,
        };
        let (visible, by_key) = current_items(&snapshot);
        assert_eq!(visible.len(), 2);
        assert_eq!(visible[0].id, "t1");
        assert_eq!(visible[0].updated_at, 3);
        assert_eq!(
            by_key[&reference_key("task", "t1", "record")].queue,
            "waiting"
        );
    }

    #[test]
    fn read_view_resolves_hides_and_offers_choices() {
        let snapshot = DailyPlanSnapshot {
            items: vec![
                work("task", "t1", "todo", 10, false),
                work("task", "t2", "completed", 11, false),
                work("task", "t3", "todo", 12, true),
            ],
            unavailable_sources: true,
        };
        let row = PlanRow {
            items_json: r#"[{"type":"task","id":"t1","variant":"record","startMinute":null,"plannedMinutes":null},{"type":"task","id":"gone","variant":"record","startMinute":60,"plannedMinutes":30}]"#.into(),
            version: 3,
        };
        let view = resolve_read_view(&actor(), "2026-12-14", Some(&row), &snapshot).unwrap();
        assert_eq!(view["date"], "2026-12-14");
        assert_eq!(view["version"], 3);
        assert_eq!(view["ownerKey"], r#"["company-1","user-1"]"#);
        assert_eq!(view["hiddenCount"], 1);
        assert_eq!(view["sourcesUnavailable"], true);
        assert_eq!(view["items"][0]["sourceUpdatedAt"], 10);
        assert_eq!(view["items"][0]["work"]["variant"], "record");
        assert_eq!(view["choices"].as_array().unwrap().len(), 2);
        assert_eq!(view["choices"][1]["variant"], "override");

        let empty = resolve_read_view(&actor(), "2026-12-14", None, &snapshot).unwrap();
        assert_eq!(empty["version"], 0);
        assert_eq!(empty["hiddenCount"], 0);
        assert!(resolve_read_view(&actor(), "2026-12-14", None, &snapshot).is_ok());
        assert_eq!(
            resolve_read_view(&actor(), "garbage", None, &snapshot)
                .unwrap_err()
                .message,
            "date must be a valid ISO date."
        );
    }

    #[test]
    fn wire_pick_omits_undefined_next_action_keeps_empty_string() {
        let mut bare = work("task", "t1", "todo", 10, false);
        bare.next_action = None;
        assert!(bare.wire().get("nextAction").is_none());
        assert_eq!(bare.wire()["dueAt"], Value::Null);
        bare.next_action = Some(String::new());
        assert_eq!(bare.wire()["nextAction"], "");
    }

    #[test]
    fn save_gate_codes_match_ts() {
        let snapshot = DailyPlanSnapshot {
            items: vec![work("task", "t1", "todo", 10, false)],
            unavailable_sources: false,
        };
        let changed = parse_daily_plan_save(&json!({"date":"2026-12-14","expectedVersion":0,"items":[{"type":"task","id":"t1","sourceUpdatedAt":9}]})).unwrap();
        let err = gate_save_items(&changed, &snapshot).unwrap_err();
        assert_eq!(err.code, "PLAN_ITEM_CHANGED");
        assert_eq!(err.kind, FailureKind::Conflict);

        let missing = parse_daily_plan_save(&json!({"date":"2026-12-14","expectedVersion":0,"items":[{"type":"task","id":"nope","sourceUpdatedAt":1}]})).unwrap();
        let err = gate_save_items(&missing, &snapshot).unwrap_err();
        assert_eq!(err.code, "PLAN_ITEM_UNAVAILABLE");
        assert_eq!(err.kind, FailureKind::Forbidden);

        let down = DailyPlanSnapshot {
            unavailable_sources: true,
            ..snapshot.clone()
        };
        let err = gate_save_items(&missing, &down).unwrap_err();
        assert_eq!(err.code, "PLAN_SOURCE_UNAVAILABLE");
        assert_eq!(err.kind, FailureKind::Unavailable);
        assert_eq!(
            err.message,
            "A work source is temporarily unavailable. Try saving again when it returns."
        );
        assert!(gate_save_items(&changed, &snapshot).is_err());
        let ok = parse_daily_plan_save(&json!({"date":"2026-12-14","expectedVersion":0,"items":[{"type":"task","id":"t1","startMinute":60,"plannedMinutes":30,"sourceUpdatedAt":10}]})).unwrap();
        assert!(gate_save_items(&ok, &snapshot).is_ok());
        assert_eq!(next_version(0), 1);
    }

    #[test]
    fn stored_json_carries_references_only() {
        let input = parse_daily_plan_save(&json!({"date":"2026-12-14","expectedVersion":0,"items":[{"type":"task","id":"t1","startMinute":60,"plannedMinutes":30,"sourceUpdatedAt":10}]})).unwrap();
        let json_text = stored_items_json(&input);
        assert!(!json_text.contains("Title"));
        assert_eq!(
            serde_json::from_str::<Value>(&json_text).unwrap(),
            json!([{"type":"task","id":"t1","variant":"record","startMinute":60,"plannedMinutes":30}])
        );
    }
}
