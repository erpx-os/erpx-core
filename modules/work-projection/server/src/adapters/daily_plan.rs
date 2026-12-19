//! Native daily-plan read/save (r9 staff-approvals slice).
//!
//! Owner-local mirror of the TS daily-plan service
//! (`modules/work-projection/server/src/application/daily-plan.ts` +
//! `domain/daily-plan.ts`) behind
//! `GET|POST /api/v1/holdings/{holdingSlug}/daily-plan`. The plan stores
//! references only; every read resolves them against the current,
//! authorized work snapshot supplied by composition through
//! [`DailyPlanSnapshotPort`]. The stored row read/write executes through
//! [`DailyPlanStore`] (verbatim `staff_daily_plans` statements in
//! `daily_plan_postgres`, identical to the mounted `wp_daily_plan_*`
//! owner-write kinds); composition may instead bind the owner-write
//! executor behind the same trait so its receipt/audit/outbox ledger
//! stays the single writer. Idempotent replay (`daily.plan.save`) crosses
//! [`DailyPlanReplayPort`]. No TypeScript fallback is added.

use crate::domain::work_card_availability::{WorkItemFact, WorkQueue};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::get,
    serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

// ---------------------------------------------------------------------------
// domain
// ---------------------------------------------------------------------------

/// One stored/planned reference (TS `referenceSchema` + planned fields).
#[derive(Clone, Debug, PartialEq)]
pub struct PlanReference {
    pub kind: String,
    pub id: String,
    pub variant: String,
    pub start_minute: Option<i64>,
    pub planned_minutes: Option<i64>,
}

/// Parsed save body (TS `dailyPlanSaveSchema`, strict).
#[derive(Clone, Debug, PartialEq)]
pub struct DailyPlanSave {
    pub date: String,
    pub expected_version: i64,
    pub items: Vec<PlanItemInput>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlanItemInput {
    pub reference: PlanReference,
    pub source_updated_at: i64,
}

/// Reference key identical to TS `dailyPlanReferenceKey`.
pub fn reference_key(kind: &str, id: &str, variant: &str) -> String {
    serde_json::json!([kind, id, variant]).to_string()
}

pub fn validation(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

pub fn invalid_date() -> BusinessError {
    validation("date must be a valid ISO date.")
}

/// Strict `z.iso.date()` equivalent: `YYYY-MM-DD` and a real calendar day.
pub fn valid_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let Some(year) = value[0..4]
        .parse::<i64>()
        .ok()
        .filter(|_| value[0..4].bytes().all(|b| b.is_ascii_digit()))
    else {
        return false;
    };
    let digits = |range: std::ops::Range<usize>| value[range].bytes().all(|b| b.is_ascii_digit());
    if !digits(5..7) || !digits(8..10) {
        return false;
    }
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

fn int_field<'a>(body: &'a serde_json::Map<String, Value>, field: &str) -> Option<&'a Value> {
    body.get(field)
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
        match int_field(body, field) {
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
    let mut seen = std::collections::HashSet::new();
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
            && start + planned > 1440 {
                return Err(validation("Finish the time block within the selected day."));
            }
    }
    Ok(DailyPlanSave {
        date,
        expected_version,
        items,
    })
}

/// One visible snapshot work item (TS `WorkItem` fields the plan reads).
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
    pub next_action: Option<String>,
    /// TS `actionKind === "override"` derivation.
    pub is_override: bool,
}

impl SnapshotWork {
    pub fn variant(&self) -> &'static str {
        if self.is_override {
            "override"
        } else {
            "record"
        }
    }
    /// TS `visibleWork` wire pick, in field order.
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

/// Current authorized work plus source availability (TS `WorkSnapshot`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DailyPlanSnapshot {
    pub items: Vec<SnapshotWork>,
    pub unavailable_sources: bool,
}

/// Map one in-process fact to daily-plan work via its `presentation`
/// (the public snapshot JSON drops title/detail/status/dueAt/nextAction).
/// A fact without presentation yields `None`: never fabricate blank
/// presentation fields. `next_action` is kept verbatim, including `""`.
pub fn snapshot_work_from_fact(fact: &WorkItemFact) -> Option<SnapshotWork> {
    let presentation = fact.presentation.as_ref()?;
    Some(SnapshotWork {
        kind: fact.kind.clone(),
        id: fact.id.clone(),
        title: presentation.title.clone(),
        detail: presentation.detail.clone(),
        href: fact.href.clone(),
        status: presentation.status.clone(),
        queue: match fact.queue {
            WorkQueue::Todo => "todo".into(),
            WorkQueue::Waiting => "waiting".into(),
            WorkQueue::Completed => "completed".into(),
        },
        due_at: presentation.due_at,
        updated_at: fact.updated_at,
        next_action: Some(presentation.next_action.clone()),
        is_override: fact.action_kind.as_deref() == Some("override"),
    })
}

/// Map native snapshot facts to a daily-plan snapshot, skipping facts
/// without presentation. Unavailability is the non-empty check only.
pub fn daily_plan_snapshot_from_facts(
    items: &[WorkItemFact],
    unavailable_sources: &[&str],
) -> DailyPlanSnapshot {
    DailyPlanSnapshot {
        items: items.iter().filter_map(snapshot_work_from_fact).collect(),
        unavailable_sources: !unavailable_sources.is_empty(),
    }
}

/// TS `currentItems` Map semantics: a later duplicate overwrites the
/// value but keeps first-insertion order (the `choices` order).
fn current_items<'a>(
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

fn stored_reference(raw: &Value) -> Result<PlanReference, BusinessError> {
    let kind = raw
        .get("type")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let id = raw
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let variant = raw
        .get("variant")
        .and_then(Value::as_str)
        .unwrap_or("record")
        .to_owned();
    let start_minute = raw.get("startMinute").and_then(Value::as_i64);
    let planned_minutes = raw.get("plannedMinutes").and_then(Value::as_i64);
    Ok(PlanReference {
        kind,
        id,
        variant,
        start_minute,
        planned_minutes,
    })
}

fn stored_wire(reference: &PlanReference) -> Value {
    serde_json::json!({
        "type": reference.kind,
        "id": reference.id,
        "variant": reference.variant,
        "startMinute": reference.start_minute,
        "plannedMinutes": reference.planned_minutes,
    })
}

/// Stored plan row (TS `PlanRow`).
#[derive(Clone, Debug, PartialEq)]
pub struct PlanRow {
    pub items_json: String,
    pub version: i64,
}

/// Save outcome (TS `DailyPlanResult`).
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

// ---------------------------------------------------------------------------
// application (no SQL, no authority minting)
// ---------------------------------------------------------------------------

pub type DailyPlanFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Verified actor facts (TS `Pick<WorkContext, "companyId" | "userId">`).
#[derive(Clone, Debug, PartialEq)]
pub struct DailyPlanActor {
    pub company_id: String,
    pub user_id: String,
}

/// Composition-supplied work authority (`requireWorkContext` equivalent).
pub trait DailyPlanAuthority: Send + Sync {
    fn actor<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> DailyPlanFuture<'a, DailyPlanActor>;
}

/// Current authorized work snapshot for one actor (TS `workSnapshot`).
pub trait DailyPlanSnapshotPort: Send + Sync {
    fn snapshot<'a>(
        &'a self,
        actor: &'a DailyPlanActor,
        host: &'a str,
        headers: &'a HeaderMap,
    ) -> DailyPlanFuture<'a, DailyPlanSnapshot>;
}

pub struct DailyPlanWrite<'a> {
    pub actor: &'a DailyPlanActor,
    pub date: &'a str,
    pub items_json: &'a str,
    pub version: i64,
    pub key: &'a str,
    pub now_ms: i64,
    pub expected_version: i64,
}

/// Stored-plan persistence (TS `DailyPlanUnit.read/write`).
pub trait DailyPlanStore: Send + Sync {
    fn read<'a>(
        &'a self,
        actor: &'a DailyPlanActor,
        date: &'a str,
    ) -> DailyPlanFuture<'a, Option<PlanRow>>;
    /// Version-guarded upsert. `Err(Conflict)` is the stale-plan answer.
    fn write<'a>(&'a self, write: &'a DailyPlanWrite<'a>) -> DailyPlanFuture<'a, ()>;
}

/// Idempotent replay lookup (TS `replayCommand(..., "daily.plan.save", ...)`).
pub trait DailyPlanReplayPort: Send + Sync {
    fn replay<'a>(
        &'a self,
        actor: &'a DailyPlanActor,
        key: &'a str,
        record_id: &'a str,
        input: &'a DailyPlanSave,
    ) -> DailyPlanFuture<'a, Option<DailyPlanResult>>;
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_WORK_UNAVAILABLE",
        "The native Work service is unavailable.",
    )
}

/// TS `readDailyPlan`: resolve stored references against current work,
/// drop hidden ones, offer every non-completed visible item as a choice.
pub async fn read_daily_plan(
    store: &dyn DailyPlanStore,
    actor: &DailyPlanActor,
    date: &str,
    snapshot: &DailyPlanSnapshot,
) -> Result<Value, BusinessError> {
    if !valid_iso_date(date) {
        return Err(invalid_date());
    }
    let row = store.read(actor, date).await?;
    let (visible, by_key) = current_items(snapshot);
    let stored: Vec<PlanReference> = match &row {
        Some(row) => {
            let parsed: Value = serde_json::from_str(&row.items_json).map_err(|_| unavailable())?;
            let Some(items) = parsed.as_array() else {
                return Err(unavailable());
            };
            items
                .iter()
                .map(stored_reference)
                .collect::<Result<Vec<_>, _>>()?
        }
        None => Vec::new(),
    };
    let mut items = Vec::new();
    for reference in &stored {
        let key = reference_key(&reference.kind, &reference.id, &reference.variant);
        if let Some(work) = by_key.get(&key) {
            let mut entry = stored_wire(reference);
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

/// TS `saveDailyPlan`: replay first, then every planned reference must
/// still be visible at the stamped `sourceUpdatedAt`; the version-guarded
/// write owns the conflict answer.
pub async fn save_daily_plan(
    store: &dyn DailyPlanStore,
    replay: &dyn DailyPlanReplayPort,
    actor: &DailyPlanActor,
    raw: &Value,
    command_key: &str,
    now_ms: i64,
    snapshot: &DailyPlanSnapshot,
) -> Result<DailyPlanResult, BusinessError> {
    let input = parse_daily_plan_save(raw)?;
    let record_id = format!(
        "daily-plan:{}:{}:{}",
        actor.company_id, actor.user_id, input.date
    );
    if let Some(prior) = replay
        .replay(actor, command_key, &record_id, &input)
        .await?
    {
        return Ok(prior);
    }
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
    let stored: Vec<Value> = input
        .items
        .iter()
        .map(|item| stored_wire(&item.reference))
        .collect();
    let items_json = Value::Array(stored).to_string();
    let result = DailyPlanResult {
        date: input.date.clone(),
        version: input.expected_version + 1,
    };
    store
        .write(&DailyPlanWrite {
            actor,
            date: &input.date,
            items_json: &items_json,
            version: result.version,
            key: command_key,
            now_ms,
            expected_version: input.expected_version,
        })
        .await?;
    Ok(result)
}

// ---------------------------------------------------------------------------
// http ingress
// ---------------------------------------------------------------------------

/// Request body cap; an unparsable or oversized POST body fails as
/// `INVALID_JSON` (the retained route read it unbounded).
pub const DAILY_PLAN_MAX_BODY: usize = 64 * 1024;

#[derive(Clone)]
pub struct DailyPlanTarget {
    pub host: String,
    pub holding_slug: String,
    /// Expected public origin (`requestPublicOrigin` equivalent).
    pub origin: String,
    pub authority: Arc<dyn DailyPlanAuthority>,
    pub snapshot: Arc<dyn DailyPlanSnapshotPort>,
    pub store: Arc<dyn DailyPlanStore>,
    pub replay: Arc<dyn DailyPlanReplayPort>,
    /// `Date.now` equivalent for the write stamp.
    pub now_ms: Arc<dyn Fn() -> i64 + Send + Sync>,
}

struct AppState {
    targets: BTreeMap<(String, String), DailyPlanTarget>,
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn valid_origin(origin: &str) -> bool {
    origin.starts_with("https://")
        && origin.chars().count() > 8
        && !origin.ends_with('/')
        && !origin[8..].contains('/')
        && !origin.contains('@')
}

fn status(kind: FailureKind) -> StatusCode {
    match kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}

fn error_response(error: BusinessError) -> Response {
    (
        status(error.kind),
        Json(serde_json::json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn ok(data: Value) -> Response {
    let mut response = (StatusCode::OK, Json(serde_json::json!({"data": data}))).into_response();
    for (name, value) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<String>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values
        .next()
        .map(|value| value.to_str().map(str::to_owned))
        .transpose()
        .map_err(|_| validation("Invalid header."))?;
    if values.next().is_some() {
        return Err(validation("Duplicate header."));
    }
    Ok(first)
}

const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

fn target_for<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a DailyPlanTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty() && host.chars().count() <= 253)
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(missing)
}

/// `URLSearchParams` decoding (`+` space, `%XX` bytes, malformed `%`
/// left literal, invalid UTF-8 lossy), matching the TS route's
/// `searchParams.get("date")`.
fn form_decode(value: &str) -> String {
    fn hex(byte: u8) -> Option<u8> {
        match byte {
            b'0'..=b'9' => Some(byte - b'0'),
            b'a'..=b'f' => Some(byte - b'a' + 10),
            b'A'..=b'F' => Some(byte - b'A' + 10),
            _ => None,
        }
    }
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                (Some(hi), Some(lo)) => {
                    out.push(hi * 16 + lo);
                    i += 3;
                }
                _ => {
                    out.push(b'%');
                    i += 1;
                }
            },
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_first(query: Option<&str>, name: &str) -> Option<String> {
    let query = query.unwrap_or("");
    for part in query.split('&') {
        if part.is_empty() {
            continue;
        }
        let (k, v) = part.split_once('=').unwrap_or((part, ""));
        if form_decode(k) == name {
            return Some(form_decode(v));
        }
    }
    None
}

async fn read(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let query = request.uri().query().map(str::to_owned);
    let result = async {
        let target = target_for(&state, &headers, &slug)?;
        let actor = target
            .authority
            .actor(&target.host, &slug, &headers)
            .await?;
        let date = query_first(query.as_deref(), "date").ok_or_else(invalid_date)?;
        if !valid_iso_date(&date) {
            return Err(invalid_date());
        }
        let snapshot = target
            .snapshot
            .snapshot(&actor, &target.host, &headers)
            .await?;
        let mut data = read_daily_plan(target.store.as_ref(), &actor, &date, &snapshot).await?;
        canonicalize_links(&mut data, &target.holding_slug);
        Ok(data)
    }
    .await;
    respond(result)
}

/// POST gate order mirrors the retained route: Origin, then
/// `Idempotency-Key`, then authority, then the JSON body.
async fn save(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target_for(&state, &headers, &slug)?;
        if let Some(origin) = unique_header(&headers, header::ORIGIN)?.filter(|v| !v.is_empty())
            && origin != target.origin
        {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "ORIGIN_FORBIDDEN",
                "Use the application origin.",
            ));
        }
        let key = unique_header(&headers, KEY_HEADER)?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid(
                    "COMMAND_KEY_REQUIRED",
                    "Provide an Idempotency-Key to save your plan.",
                )
            })?;
        let actor = target
            .authority
            .actor(&target.host, &slug, &headers)
            .await?;
        let bytes = to_bytes(request.into_body(), DAILY_PLAN_MAX_BODY)
            .await
            .map_err(|_| BusinessError::invalid("INVALID_JSON", "Use valid JSON."))?;
        let body: Value = serde_json::from_slice(&bytes)
            .map_err(|_| BusinessError::invalid("INVALID_JSON", "Use valid JSON."))?;
        let snapshot = target
            .snapshot
            .snapshot(&actor, &target.host, &headers)
            .await?;
        let saved = save_daily_plan(
            target.store.as_ref(),
            target.replay.as_ref(),
            &actor,
            &body,
            &key,
            (target.now_ms)(),
            &snapshot,
        )
        .await?;
        let mut data = saved.wire();
        canonicalize_links(&mut data, &target.holding_slug);
        Ok(data)
    }
    .await;
    respond(result)
}

fn respond(result: Result<Value, BusinessError>) -> Response {
    match result {
        Ok(data) => ok(data),
        Err(error) => error_response(error),
    }
}

/// Build the native router over composition-supplied ports. One exact
/// `(host, holding_slug)` target each.
pub fn daily_plan_router(targets: Vec<DailyPlanTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.host.chars().count() > 253
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(validation("Use exact distinct registered Holding targets."));
        }
    }
    if configured.is_empty() {
        return Err(validation("Use exact distinct registered Holding targets."));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/daily-plan",
            get(read).post(save),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeStore {
        row: Option<PlanRow>,
        writes: Arc<Mutex<Vec<(String, i64, i64)>>>,
    }

    impl DailyPlanStore for FakeStore {
        fn read<'a>(
            &'a self,
            _: &'a DailyPlanActor,
            _: &'a str,
        ) -> DailyPlanFuture<'a, Option<PlanRow>> {
            let row = self.row.clone();
            Box::pin(async move { Ok(row) })
        }
        fn write<'a>(&'a self, write: &'a DailyPlanWrite<'a>) -> DailyPlanFuture<'a, ()> {
            let DailyPlanWrite {
                date,
                items_json: _,
                version,
                key,
                now_ms,
                expected_version: expected,
                ..
            } = write;
            self.writes
                .lock()
                .unwrap()
                .push((format!("{date}:{key}:{now_ms}"), *version, *expected));
            Box::pin(async move { Ok(()) })
        }
    }

    struct NoReplay;
    impl DailyPlanReplayPort for NoReplay {
        fn replay<'a>(
            &'a self,
            _: &'a DailyPlanActor,
            _: &'a str,
            _: &'a str,
            _: &'a DailyPlanSave,
        ) -> DailyPlanFuture<'a, Option<DailyPlanResult>> {
            Box::pin(async move { Ok(None) })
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

    fn actor() -> DailyPlanActor {
        DailyPlanActor {
            company_id: "company-1".into(),
            user_id: "user-1".into(),
        }
    }

    fn fact(queue: WorkQueue, action_kind: Option<&str>, next_action: &str) -> WorkItemFact {
        WorkItemFact {
            id: "t1".into(),
            kind: "task".into(),
            queue,
            can_act: Some(true),
            action_kind: action_kind.map(str::to_owned),
            category: None,
            setup_reason: None,
            relationships: Vec::new(),
            updated_at: 10,
            source_id: None,
            presentation: Some(
                crate::domain::work_card_availability::WorkItemPresentation {
                    title: "Title".into(),
                    detail: "Detail".into(),
                    status: "open".into(),
                    due_at: Some(99),
                    responsible_queue: "team".into(),
                    next_action: next_action.into(),
                    blocker: None,
                },
            ),
            href: "/work/t1".into(),
        }
    }

    #[test]
    fn fact_mapper_carries_presentation_verbatim() {
        let mapped =
            snapshot_work_from_fact(&fact(WorkQueue::Waiting, Some("override"), "")).unwrap();
        assert_eq!(mapped.kind, "task");
        assert_eq!(mapped.id, "t1");
        assert_eq!(mapped.href, "/work/t1");
        assert_eq!(mapped.title, "Title");
        assert_eq!(mapped.detail, "Detail");
        assert_eq!(mapped.status, "open");
        assert_eq!(mapped.due_at, Some(99));
        assert_eq!(mapped.updated_at, 10);
        assert_eq!(mapped.queue, "waiting");
        assert!(mapped.is_override);
        assert_eq!(mapped.variant(), "override");
        // Empty next_action stays present (`Some("")`), never filtered.
        assert_eq!(mapped.next_action.as_deref(), Some(""));
        assert_eq!(mapped.wire()["nextAction"], "");
        assert_eq!(mapped.wire()["dueAt"], 99);
        assert_eq!(mapped.wire()["title"], "Title");
        assert_eq!(mapped.wire()["status"], "open");
    }

    #[test]
    fn fact_mapper_names_every_queue_and_record_variant() {
        for (queue, name) in [
            (WorkQueue::Todo, "todo"),
            (WorkQueue::Waiting, "waiting"),
            (WorkQueue::Completed, "completed"),
        ] {
            let mapped = snapshot_work_from_fact(&fact(queue, Some("work"), "Go")).unwrap();
            assert_eq!(mapped.queue, name);
            assert!(!mapped.is_override);
            assert_eq!(mapped.next_action.as_deref(), Some("Go"));
        }
    }

    #[test]
    fn fact_without_presentation_is_none_and_skipped() {
        let mut bare = fact(WorkQueue::Todo, None, "Go");
        bare.presentation = None;
        assert_eq!(snapshot_work_from_fact(&bare), None);
        let snapshot = daily_plan_snapshot_from_facts(
            &[bare, fact(WorkQueue::Todo, None, "Go")],
            &["otherFlowWork"],
        );
        assert_eq!(snapshot.items.len(), 1);
        assert_eq!(snapshot.items[0].id, "t1");
        assert!(snapshot.unavailable_sources);
        let available = daily_plan_snapshot_from_facts(&[], &[]);
        assert!(available.items.is_empty());
        assert!(!available.unavailable_sources);
    }

    #[tokio::test]
    async fn read_resolves_and_hides_stale_references() {
        let store = FakeStore {
            row: Some(PlanRow {
                items_json: r#"[{"type":"task","id":"t1","variant":"record","startMinute":null,"plannedMinutes":null},{"type":"task","id":"gone","variant":"record","startMinute":60,"plannedMinutes":30}]"#.into(),
                version: 3,
            }),
            ..Default::default()
        };
        let snapshot = DailyPlanSnapshot {
            items: vec![
                work("task", "t1", "todo", 10, false),
                work("task", "t2", "completed", 11, false),
                work("task", "t3", "todo", 12, true),
            ],
            unavailable_sources: false,
        };
        let view = read_daily_plan(&store, &actor(), "2026-12-14", &snapshot)
            .await
            .unwrap();
        assert_eq!(view["version"], 3);
        assert_eq!(view["ownerKey"], r#"["company-1","user-1"]"#);
        assert_eq!(view["hiddenCount"], 1);
        assert_eq!(view["items"][0]["sourceUpdatedAt"], 10);
        assert_eq!(view["items"][0]["work"]["id"], "t1");
        // completed excluded from choices; override variant preserved.
        assert_eq!(view["choices"].as_array().unwrap().len(), 2);
        assert_eq!(view["choices"][1]["variant"], "override");
    }

    #[tokio::test]
    async fn save_gates_changed_and_missing_items() {
        let store = FakeStore::default();
        let snapshot = DailyPlanSnapshot {
            items: vec![work("task", "t1", "todo", 10, false)],
            unavailable_sources: false,
        };
        let changed = serde_json::json!({"date":"2026-12-14","expectedVersion":0,"items":[{"type":"task","id":"t1","sourceUpdatedAt":9}]});
        let err = save_daily_plan(&store, &NoReplay, &actor(), &changed, "k1", 42, &snapshot)
            .await
            .unwrap_err();
        assert_eq!(err.code, "PLAN_ITEM_CHANGED");
        assert_eq!(err.kind, FailureKind::Conflict);

        let missing = serde_json::json!({"date":"2026-12-14","expectedVersion":0,"items":[{"type":"task","id":"nope","sourceUpdatedAt":1}]});
        let err = save_daily_plan(&store, &NoReplay, &actor(), &missing, "k1", 42, &snapshot)
            .await
            .unwrap_err();
        assert_eq!(err.code, "PLAN_ITEM_UNAVAILABLE");
        let down = DailyPlanSnapshot {
            items: vec![],
            unavailable_sources: true,
        };
        let err = save_daily_plan(&store, &NoReplay, &actor(), &missing, "k1", 42, &down)
            .await
            .unwrap_err();
        assert_eq!(err.code, "PLAN_SOURCE_UNAVAILABLE");
        assert_eq!(err.kind, FailureKind::Unavailable);

        let ok_body = serde_json::json!({"date":"2026-12-14","expectedVersion":0,"items":[{"type":"task","id":"t1","startMinute":60,"plannedMinutes":30,"sourceUpdatedAt":10}]});
        let saved = save_daily_plan(&store, &NoReplay, &actor(), &ok_body, "k1", 42, &snapshot)
            .await
            .unwrap();
        assert_eq!(
            saved,
            DailyPlanResult {
                date: "2026-12-14".into(),
                version: 1
            }
        );
        assert_eq!(
            store.writes.lock().unwrap().clone(),
            vec![("2026-12-14:k1:42".to_owned(), 1, 0)]
        );
    }

    #[test]
    fn schema_mirrors_ts_refinements() {
        assert!(valid_iso_date("2024-02-29"));
        assert!(!valid_iso_date("2026-02-29"));
        assert!(!valid_iso_date("2026-13-01"));
        assert!(!valid_iso_date("2026-1-01"));
        assert!(!valid_iso_date(""));
        let dup = serde_json::json!({"date":"2026-12-14","expectedVersion":0,"items":[{"type":"task","id":"t1","sourceUpdatedAt":1},{"type":"task","id":"t1","sourceUpdatedAt":1}]});
        assert_eq!(
            parse_daily_plan_save(&dup).unwrap_err().message,
            "Add each work item only once per day."
        );
        let untimed = serde_json::json!({"date":"2026-12-14","expectedVersion":0,"items":[{"type":"task","id":"t1","startMinute":60,"sourceUpdatedAt":1}]});
        assert_eq!(
            parse_daily_plan_save(&untimed).unwrap_err().message,
            "Set a duration for a timed work block."
        );
        let overflow = serde_json::json!({"date":"2026-12-14","expectedVersion":0,"items":[{"type":"task","id":"t1","startMinute":1400,"plannedMinutes":60,"sourceUpdatedAt":1}]});
        assert_eq!(
            parse_daily_plan_save(&overflow).unwrap_err().message,
            "Finish the time block within the selected day."
        );
        let strict =
            serde_json::json!({"date":"2026-12-14","expectedVersion":0,"items":[],"surprise":true});
        assert!(parse_daily_plan_save(&strict).is_err());
    }

    #[test]
    fn canonical_links_prefix_only_known_workspace_hrefs() {
        let mut value = serde_json::json!({"href": "/work/actions", "apiHref": "/api/x", "other": "/work"});
        canonicalize_links(&mut value, "acme");
        assert_eq!(value["href"], "/holdings/acme/work/actions");
        assert_eq!(value["apiHref"], "/api/x");
        assert_eq!(value["other"], "/work");
    }

    #[test]
    fn query_first_decodes_and_first_wins() {
        assert_eq!(
            query_first(Some("d%61te=%32%30%32%36-%30%39-%32%36&date=garbage"), "date"),
            Some("2026-09-26".to_owned())
        );
        assert_eq!(
            query_first(Some("date=garbage&date=2026-09-26"), "date"),
            Some("garbage".to_owned())
        );
        assert_eq!(
            query_first(Some("date=%ZZ"), "date"),
            Some("%ZZ".to_owned())
        );
        assert_eq!(query_first(Some("other=1"), "date"), None);
        assert_eq!(query_first(None, "date"), None);
    }

    struct FakeAuthority;

    impl DailyPlanAuthority for FakeAuthority {
        fn actor<'a>(
            &'a self,
            _host: &'a str,
            _holding_slug: &'a str,
            _headers: &'a HeaderMap,
        ) -> DailyPlanFuture<'a, DailyPlanActor> {
            Box::pin(async move {
                Ok(DailyPlanActor {
                    company_id: "company-1".into(),
                    user_id: "user-1".into(),
                })
            })
        }
    }

    struct FakeSnapshot;

    impl DailyPlanSnapshotPort for FakeSnapshot {
        fn snapshot<'a>(
            &'a self,
            _actor: &'a DailyPlanActor,
            _host: &'a str,
            _headers: &'a HeaderMap,
        ) -> DailyPlanFuture<'a, DailyPlanSnapshot> {
            Box::pin(async move {
                Ok(DailyPlanSnapshot {
                    items: vec![SnapshotWork {
                        kind: "task".into(),
                        id: "task-1".into(),
                        title: "Title".into(),
                        detail: "Detail".into(),
                        href: "/work/actions".into(),
                        status: "open".into(),
                        queue: "todo".into(),
                        due_at: None,
                        updated_at: 10,
                        next_action: Some("Do it".into()),
                        is_override: false,
                    }],
                    unavailable_sources: false,
                })
            })
        }
    }

    async fn start() -> std::net::SocketAddr {
        use erpx_platform_runtime_server::public::http_support::serve;
        let router = daily_plan_router(vec![DailyPlanTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            authority: Arc::new(FakeAuthority),
            snapshot: Arc::new(FakeSnapshot),
            store: Arc::new(FakeStore::default()),
            replay: Arc::new(NoReplay),
            now_ms: Arc::new(|| 42),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        addr
    }

    async fn http(addr: std::net::SocketAddr, raw: &str) -> (u16, Value, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(Value::Null),
            text,
        )
    }

    async fn raw_exact(addr: std::net::SocketAddr, raw: &str) -> (u16, String, String) {
        let (status, _, text) = http(addr, raw).await;
        let mut parts = text.splitn(2, "\r\n\r\n");
        let head = parts.next().unwrap_or("").to_ascii_lowercase();
        let body = parts.next().unwrap_or("").to_owned();
        (status, head, body)
    }

    #[tokio::test]
    async fn http_ported_pins() {
        let addr = start().await;
        let host = "Host: acme.example.test\r\nConnection: close\r\n\r\n";
        // Success GET: href canonicalized with the registered slug.
        let raw = format!("GET /api/v1/holdings/acme/daily-plan?date=2026-09-26 HTTP/1.1\r\n{host}");
        let (status, body, text) = http(addr, &raw).await;
        assert_eq!(status, 200);
        assert_eq!(
            body["data"]["choices"][0]["href"],
            "/holdings/acme/work/actions"
        );
        assert!(text.contains("private, no-store"));
        // Encoded date and encoded name decode before validation.
        for suffix in ["?date=%32%30%32%36-%30%39-%32%36", "?d%61te=2026-09-26"] {
            let raw = format!("GET /api/v1/holdings/acme/daily-plan{suffix} HTTP/1.1\r\n{host}");
            assert_eq!(http(addr, &raw).await.0, 200, "{suffix}");
        }
        // First `date` wins.
        let raw = format!(
            "GET /api/v1/holdings/acme/daily-plan?date=2026-09-26&date=garbage HTTP/1.1\r\n{host}"
        );
        assert_eq!(http(addr, &raw).await.0, 200);
        let raw = format!(
            "GET /api/v1/holdings/acme/daily-plan?date=garbage&date=2026-09-26 HTTP/1.1\r\n{host}"
        );
        let (status, body, _) = http(addr, &raw).await;
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "VALIDATION_FAILED");
        assert_eq!(
            body["error"]["message"],
            "date must be a valid ISO date."
        );
        // Missing, empty and malformed dates: B date body.
        for suffix in ["", "?date=", "?date=garbage", "?date=%ZZ"] {
            let raw = format!("GET /api/v1/holdings/acme/daily-plan{suffix} HTTP/1.1\r\n{host}");
            let (status, _, body) = raw_exact(addr, &raw).await;
            assert_eq!(status, 422, "{suffix}");
            assert_eq!(
                body,
                r#"{"error":{"code":"VALIDATION_FAILED","message":"date must be a valid ISO date."}}"#,
                "{suffix}"
            );
        }
        // Unknown holding resolves before the date rule, GET and POST.
        let raw = format!("GET /api/v1/holdings/other/daily-plan HTTP/1.1\r\n{host}");
        let (status, _, body) = raw_exact(addr, &raw).await;
        assert_eq!(status, 404);
        assert_eq!(body, r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#);
        let raw = "POST /api/v1/holdings/other/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://evil.example.test\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
        let (status, _, body) = raw_exact(addr, raw).await;
        assert_eq!(status, 404);
        assert_eq!(body, r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#);
        // POST success with empty items.
        let body_in = r#"{"date":"2026-09-26","expectedVersion":0,"items":[]}"#;
        let raw = format!(
            "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nIdempotency-Key: plan-key-0001\r\nConnection: close\r\n\r\n{body_in}",
            body_in.len()
        );
        let (status, body, _) = http(addr, &raw).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["date"], "2026-09-26");
        assert_eq!(body["data"]["version"], 1);
        // Empty Origin passes (absent under the TS truthiness guard).
        let raw = format!(
            "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin:\r\nContent-Type: application/json\r\nContent-Length: {}\r\nIdempotency-Key: plan-key-0001\r\nConnection: close\r\n\r\n{body_in}",
            body_in.len()
        );
        assert_eq!(http(addr, &raw).await.0, 200);
        // Evil Origin.
        let raw = "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://evil.example.test\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
        let (status, _, body) = raw_exact(addr, raw).await;
        assert_eq!(status, 403);
        assert_eq!(
            body,
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#
        );
        // Missing and empty key.
        for key_line in ["", "Idempotency-Key:\r\n"] {
            let raw = format!(
                "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 2\r\n{key_line}Connection: close\r\n\r\n{{}}"
            );
            let (status, _, body) = raw_exact(addr, &raw).await;
            assert_eq!(status, 422);
            assert_eq!(
                body,
                r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Provide an Idempotency-Key to save your plan."}}"#
            );
        }
        // Duplicate Origin and duplicate key: B duplicate-header body.
        let dup_origin = "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nOrigin: https://acme.example.test\r\nContent-Length: 2\r\nIdempotency-Key: plan-key-0001\r\nConnection: close\r\n\r\n{}";
        let (status, _, body) = raw_exact(addr, dup_origin).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            r#"{"error":{"code":"VALIDATION_FAILED","message":"Duplicate header."}}"#
        );
        let dup_key = "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 2\r\nIdempotency-Key: plan-key-0001\r\nIdempotency-Key: plan-key-0002\r\nConnection: close\r\n\r\n{}";
        let (status, _, body) = raw_exact(addr, dup_key).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            r#"{"error":{"code":"VALIDATION_FAILED","message":"Duplicate header."}}"#
        );
        // Non-JSON and non-object bodies: B bodies.
        let raw = "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 8\r\nIdempotency-Key: plan-key-0001\r\nConnection: close\r\n\r\nnot json";
        let (status, _, body) = raw_exact(addr, raw).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            r#"{"error":{"code":"INVALID_JSON","message":"Use valid JSON."}}"#
        );
        let raw = "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 2\r\nIdempotency-Key: plan-key-0001\r\nConnection: close\r\n\r\n[]";
        let (status, _, body) = raw_exact(addr, raw).await;
        assert_eq!(status, 422);
        assert_eq!(
            body,
            r#"{"error":{"code":"VALIDATION_FAILED","message":"Daily plan must be an object."}}"#
        );
    }
}
