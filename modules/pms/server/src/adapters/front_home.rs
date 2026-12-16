//! Owner-local Front catch-all executors for the PMS home legs (S5):
//! `pms_home_read` (G9 home aggregate, G7 hotel-sources, G8 hotel-record
//! via the S4 detail port, G10 postView, G11 postComments, G12 handover
//! acknowledgement view, G13 beta suggestions) and `pms_home_write`
//! (P10 publish draft gate, P11 post actions, P12 handover
//! acknowledgement), mirroring retained TS `pmsHomeRead`/`pmsHomeWrite`
//! (`application/home-api.ts`), `pmsHome`/`pmsHotelSources`
//! (`application/home.ts`) and `taskView` (`domain/home.ts`) exactly.
//!
//! Cross-owner rows (collaboration posts/drafts/actions/suggestions and
//! the operations handover acknowledgement) and the pinned PMS home
//! reads arrive through [`PmsHomePorts`], which composition (lead S0)
//! binds to the PMS Pg pinned-read adapters, the collab
//! `SocialFrontExecutor` and the operations ack handlers. The
//! work-projection ingress already applied the origin gate, the Front
//! actor resolution, the idempotency-key presence rule and (for P12)
//! the `x-erpx-handover-version` header parse; this module re-checks
//! the retained schemas fail-closed and mints no session, scope, actor
//! or permission. `front_pms.rs` (S4) is untouched; G8 delegates to the
//! ports' `hotel_record`, which S0 binds to the S4 executor.
//!
//! When composition binds the collab executor, `social_available` is
//! true on the ingress and the P9 unavailable-handover branch is
//! unreachable there; the P10/P11 bodies here stay the direct-bind
//! form of the same collab Rust drafts/actions.
use crate::domain::home_metrics::{PmsHotelMetric, PmsHotelMetricsFacts};
use crate::domain::pms_work::{PmsWorkActor, PmsWorkItem, PmsWorkRow};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::{future::Future, pin::Pin, sync::Arc};

pub type PmsHomeFuture<'a, T> = Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub const MAX_SAFE_VERSION: i64 = 9_007_199_254_740_991;
/// Retained task page size (`pmsTaskPage` limit default 12).
pub const TASK_PAGE_SIZE: usize = 12;
/// Retained hotel-sources page size.
pub const HOTEL_SOURCES_PAGE: usize = 30;

/// Verified Front actor facts for one home invocation, supplied by
/// composition from `FrontActorFacts`: ids/scope mirror the retained
/// `WorkContext` fields the TS home application reads, `permissions`
/// is the actor's granted permission set, `beta` is the work-context
/// beta flag, and `now_ms` is the application clock.
pub struct PmsHomeContext<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub company_id: &'a str,
    pub user_id: &'a str,
    pub branch_id: Option<&'a str>,
    pub department_id: Option<&'a str>,
    pub assignment_id: Option<&'a str>,
    pub permissions: &'a [String],
    pub beta: bool,
    pub cookie: Option<&'a str>,
    pub now_ms: i64,
}

impl<'a> PmsHomeContext<'a> {
    pub fn has_permission(&self, permission: &str) -> bool {
        self.permissions.iter().any(|held| held == permission)
    }

    /// Retained `requirePermission` surface (403 `PERMISSION_REQUIRED`).
    pub fn require(&self, permission: &str) -> Result<(), BusinessError> {
        if self.has_permission(permission) {
            Ok(())
        } else {
            Err(BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            ))
        }
    }

    fn work_actor(&self) -> PmsWorkActor {
        PmsWorkActor {
            user_id: self.user_id.to_owned(),
            company_id: self.company_id.to_owned(),
            branch_id: self.branch_id.map(str::to_owned),
            department_id: self.department_id.map(str::to_owned),
            beta: self.beta,
            assignment_id: self.assignment_id.map(str::to_owned),
            permissions: self.permissions.to_vec(),
        }
    }
}

/// One `pms_rd_hotel_money` row (pinned read, composition-executed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotelMoneyRow {
    pub id: String,
    pub room_revenue: i64,
    pub receivable: i64,
    pub advance: i64,
    pub deposit: i64,
}

/// One `pms_rd_hotel_sources` row (pinned read, composition-executed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotelSourceRow {
    pub id: String,
    pub kind: String,
    pub version: i64,
    pub data_json: String,
}

/// One `pms_rd_home_task_counts` row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskCountRow {
    pub label: String,
    pub count: i64,
    pub urgent: i64,
}

/// Readable-post scope facts (`readablePost` branch/department columns).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReadablePostScope {
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
}

/// The retained `homePosts` filter for the G9 feed leg.
#[derive(Clone, Debug)]
pub struct HomePostsQuery<'a> {
    pub limit: usize,
    pub before: Option<i64>,
    pub before_id: Option<&'a str>,
    pub property_id: Option<&'a str>,
    pub purpose_handover: bool,
}

/// Cross-owner and pinned-read ports composition binds for the home
/// executors. PMS rows come from the pinned owner statements
/// (`pms_rd_hotel_money`, `pms_rd_hotel_sources`,
/// `pms_rd_home_tasks`, `pms_rd_home_task_counts` planners); collab
/// rows delegate to the collab `SocialFrontExecutor`; the handover
/// legs delegate to the operations ack handlers. `hotel_record` is
/// the S4 front detail (`pmsWorkspace(view=detail, frontMode=true)`).
pub trait PmsHomePorts: Send + Sync {
    fn hotel_metrics<'a>(
        &'a self,
        facts: &'a PmsHotelMetricsFacts,
    ) -> PmsHomeFuture<'a, Vec<PmsHotelMetric>>;
    fn hotel_money<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        property_id: Option<&'a str>,
    ) -> PmsHomeFuture<'a, Vec<HotelMoneyRow>>;
    /// Rows starting at `offset`, at most one probe row past the page.
    fn hotel_sources<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        property_id: &'a str,
        metric: &'a str,
        business_date: &'a str,
        offset: i64,
    ) -> PmsHomeFuture<'a, Vec<HotelSourceRow>>;
    fn home_task_rows<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        mine: bool,
        property_id: Option<&'a str>,
        label: Option<&'a str>,
    ) -> PmsHomeFuture<'a, Vec<PmsWorkRow>>;
    fn home_task_counts<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        property_id: Option<&'a str>,
        mine: bool,
    ) -> PmsHomeFuture<'a, Vec<TaskCountRow>>;
    fn readable_post_ids<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        ids: &'a [String],
        now_ms: i64,
    ) -> PmsHomeFuture<'a, Vec<String>>;
    fn recipients<'a>(&'a self, context: &'a PmsHomeContext<'a>) -> PmsHomeFuture<'a, Vec<Value>>;
    fn hotel_record<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        record_id: &'a str,
        property: &'a str,
    ) -> PmsHomeFuture<'a, Value>;
    fn readable_post<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        post_id: &'a str,
    ) -> PmsHomeFuture<'a, ReadablePostScope>;
    fn post_view<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        post_id: &'a str,
    ) -> PmsHomeFuture<'a, Value>;
    fn post_comments<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        post_id: &'a str,
        cursor: Option<&'a str>,
    ) -> PmsHomeFuture<'a, Value>;
    fn home_posts<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        query: &'a HomePostsQuery<'a>,
    ) -> PmsHomeFuture<'a, Value>;
    fn text_suggestions<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        trigger: &'a str,
        q: &'a str,
    ) -> PmsHomeFuture<'a, Value>;
    fn handover_acknowledgement<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        post_id: &'a str,
    ) -> PmsHomeFuture<'a, Value>;
    fn social_save_draft<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        input: Value,
        key: &'a str,
    ) -> PmsHomeFuture<'a, Value>;
    fn social_publish_draft<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        draft_id: &'a str,
        version: i64,
        key: &'a str,
    ) -> PmsHomeFuture<'a, Value>;
    fn social_post_action<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        post_id: &'a str,
        input: Value,
        key: &'a str,
    ) -> PmsHomeFuture<'a, Value>;
    fn acknowledge_handover<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        post_id: &'a str,
        key: &'a str,
        version: Option<i64>,
    ) -> PmsHomeFuture<'a, Value>;
}

/// Mirror of the work-projection `pms_home_read`/`pms_home_write`
/// ports, for lead S0 composition binding.
pub trait PmsHomeExecutor: Send + Sync {
    fn pms_home_read<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        segments: &'a [String],
        query: &'a [(String, String)],
    ) -> PmsHomeFuture<'a, Value>;
    fn pms_home_write<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        segments: &'a [String],
        body: Value,
        key: &'a str,
        handover_version: Option<i64>,
    ) -> PmsHomeFuture<'a, Value>;
}

/// [`PmsHomeExecutor`] over the bound [`PmsHomePorts`].
pub struct PortsPmsHomeExecutor {
    ports: Arc<dyn PmsHomePorts>,
}

impl PortsPmsHomeExecutor {
    pub fn new(ports: Arc<dyn PmsHomePorts>) -> Self {
        Self { ports }
    }
}

impl PmsHomeExecutor for PortsPmsHomeExecutor {
    fn pms_home_read<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        segments: &'a [String],
        query: &'a [(String, String)],
    ) -> PmsHomeFuture<'a, Value> {
        Box::pin(
            async move { front_pms_home_read(self.ports.as_ref(), context, segments, query).await },
        )
    }

    fn pms_home_write<'a>(
        &'a self,
        context: &'a PmsHomeContext<'a>,
        segments: &'a [String],
        body: Value,
        key: &'a str,
        handover_version: Option<i64>,
    ) -> PmsHomeFuture<'a, Value> {
        Box::pin(async move {
            front_pms_home_write(
                self.ports.as_ref(),
                context,
                segments,
                body,
                key,
                handover_version,
            )
            .await
        })
    }
}

fn invalid(message: &'static str) -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", message)
}

fn not_found(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::new(FailureKind::NotFound, code, message)
}

fn internal_error() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "INTERNAL_ERROR",
        "The request could not be completed.",
    )
}

/// JS string length (UTF-16 code units), as Zod `.max()` counts.
fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}

/// First query value (`URLSearchParams.get` semantics).
fn query_first<'a>(query: &'a [(String, String)], name: &str) -> Option<&'a str> {
    query
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

/// Last query value (`Object.fromEntries(search)` semantics, G9 only).
fn query_last<'a>(query: &'a [(String, String)], name: &str) -> Option<&'a str> {
    query
        .iter()
        .rev()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

fn bounded_param(
    query: &[(String, String)],
    name: &str,
    max: usize,
) -> Result<Option<String>, BusinessError> {
    match query_last(query, name) {
        None => Ok(None),
        Some(value) if utf16_len(value) <= max => Ok(Some(value.to_owned())),
        Some(_) => Err(invalid("Request validation failed.")),
    }
}

/// `z.coerce.number().int().positive()` over a query string.
fn coerce_positive_int(raw: &str) -> Option<i64> {
    let trimmed = raw.trim();
    if let Ok(value) = trimmed.parse::<i64>() {
        return (value > 0 && value <= MAX_SAFE_VERSION).then_some(value);
    }
    let value = trimmed.parse::<f64>().ok()?;
    if value.fract() == 0.0 && value >= 1.0 && value <= MAX_SAFE_VERSION as f64 {
        Some(value as i64)
    } else {
        None
    }
}

/// Strict ISO calendar date (`YYYY-MM-DD`, real month/day).
fn valid_iso_date(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let digits = |range: std::ops::Range<usize>| bytes[range].iter().all(|b| b.is_ascii_digit());
    if !digits(0..4) || !digits(5..7) || !digits(8..10) {
        return false;
    }
    let year: i64 = value[0..4].parse().unwrap_or(-1);
    let month: u32 = value[5..7].parse().unwrap_or(0);
    let day: u32 = value[8..10].parse().unwrap_or(0);
    if !(1..=12).contains(&month) || day == 0 {
        return false;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if leap => 29,
        _ => 28,
    };
    day <= days
}

// --- List-page cursor (retained `readListPageRows` wire format) ---
// Cursor payload is `base64url(JSON {key,id,reverse,scope})` with
// `scope = sha256_hex(JSON.stringify([[company,branch,user,assignment,
// property,mine,label], false, size]))`; `undefined` members serialize
// as `null`, exactly as `JSON.stringify` renders array holes.

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

fn b64url_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        out.push(B64[(b[0] >> 2) as usize] as char);
        out.push(B64[(((b[0] & 0x03) << 4) | (b[1] >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64[(((b[1] & 0x0f) << 2) | (b[2] >> 6)) as usize] as char);
        }
        if chunk.len() > 2 {
            out.push(B64[(b[2] & 0x3f) as usize] as char);
        }
    }
    out
}

fn b64url_decode(text: &str) -> Option<Vec<u8>> {
    let mut table = [255u8; 256];
    for (index, byte) in B64.iter().enumerate() {
        table[*byte as usize] = index as u8;
    }
    let body = text.trim_end_matches('=');
    if body.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    let mut acc = 0u32;
    let mut nbits = 0u32;
    for byte in body.bytes() {
        let value = table[byte as usize];
        if value == 255 {
            return None;
        }
        acc = (acc << 6) | value as u32;
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            out.push((acc >> nbits) as u8);
        }
    }
    Some(out)
}

fn json_string(value: &Value) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| "null".to_owned())
}

fn task_scope_hash(
    context: &PmsHomeContext<'_>,
    property_id: Option<&str>,
    mine: bool,
    label: Option<&str>,
) -> String {
    let scope: Vec<Value> = vec![
        json!(context.company_id),
        context.branch_id.map_or(Value::Null, |v| json!(v)),
        json!(context.user_id),
        context.assignment_id.map_or(Value::Null, |v| json!(v)),
        property_id.map_or(Value::Null, |v| json!(v)),
        json!(mine),
        label.map_or(Value::Null, |v| json!(v)),
    ];
    let outer = Value::Array(vec![
        Value::Array(scope),
        json!(false),
        json!(TASK_PAGE_SIZE),
    ]);
    let digest = Sha256::digest(json_string(&outer).as_bytes());
    hex::encode(digest)
}

#[derive(Clone, Debug)]
struct TaskCursor {
    key: String,
    id: String,
    reverse: bool,
}

fn invalid_cursor() -> BusinessError {
    BusinessError::invalid("INVALID_CURSOR", "Restart this search to load results.")
}

fn decode_task_cursor(raw: &str, scope: &str) -> Result<TaskCursor, BusinessError> {
    if raw.chars().count() > 4096 {
        return Err(invalid_cursor());
    }
    let bytes = b64url_decode(raw).ok_or_else(invalid_cursor)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| invalid_cursor())?;
    let get = |key: &str| value.get(key);
    if get("scope").and_then(Value::as_str) != Some(scope) {
        return Err(invalid_cursor());
    }
    let key = get("key")
        .and_then(Value::as_str)
        .ok_or_else(invalid_cursor)?;
    let id = get("id")
        .and_then(Value::as_str)
        .ok_or_else(invalid_cursor)?;
    let reverse = get("reverse")
        .and_then(Value::as_bool)
        .ok_or_else(invalid_cursor)?;
    Ok(TaskCursor {
        key: key.to_owned(),
        id: id.to_owned(),
        reverse,
    })
}

fn encode_task_cursor(row: &PmsWorkRow, reverse: bool, scope: &str) -> String {
    let mut map = Map::new();
    map.insert("key".into(), json!(row.page_key));
    map.insert("id".into(), json!(row.id));
    map.insert("reverse".into(), json!(reverse));
    map.insert("scope".into(), json!(scope));
    b64url_encode(json_string(&Value::Object(map)).as_bytes())
}

/// TS `taskView` wire shape over the tested Rust projection field for
/// field (`type:"pms"` added, the projection-only `kind` dropped,
/// `responsibleQueue` omitted when the TS value is undefined).
fn task_value(item: &PmsWorkItem) -> Value {
    let mut map = Map::new();
    map.insert("id".into(), json!(item.id));
    map.insert("type".into(), json!("pms"));
    map.insert("sourceKind".into(), json!(item.source_kind));
    map.insert("sourceVersion".into(), json!(item.source_version));
    map.insert("propertyId".into(), json!(item.property_id));
    map.insert(
        "source".into(),
        json!({
            "kind": item.source.kind,
            "id": item.source.id,
            "version": item.source.version,
            "href": item.source.href,
            "label": item.source.label,
        }),
    );
    map.insert("actionKind".into(), json!(item.action_kind));
    map.insert("propertyName".into(), json!(item.property_name));
    map.insert("businessDate".into(), json!(item.business_date));
    map.insert("section".into(), json!(item.section));
    map.insert("label".into(), json!(item.label));
    map.insert("urgent".into(), json!(item.urgent));
    map.insert("title".into(), json!(item.title));
    map.insert("detail".into(), json!(item.detail));
    map.insert("href".into(), json!(item.href));
    map.insert("status".into(), json!(item.status));
    map.insert("updatedAt".into(), json!(item.updated_at));
    map.insert("queue".into(), json!(item.queue.as_str()));
    map.insert("canAct".into(), json!(item.can_act));
    if let Some(queue) = &item.responsible_queue {
        map.insert("responsibleQueue".into(), json!(queue));
    }
    map.insert("nextAction".into(), json!(item.next_action));
    map.insert("blocker".into(), json!(item.blocker));
    map.insert("relationships".into(), json!(item.relationships));
    Value::Object(map)
}

/// Retained `taskPageSlice` + list-page reader composition (forward
/// pages only in the options the home read passes; reverse cursors
/// walk back exactly as the retained reader does).
fn task_page(
    context: &PmsHomeContext<'_>,
    mut rows: Vec<PmsWorkRow>,
    property_id: Option<&str>,
    mine: bool,
    label: Option<&str>,
    cursor_raw: Option<&str>,
) -> Result<Value, BusinessError> {
    let scope = task_scope_hash(context, property_id, mine, label);
    let cursor = match cursor_raw {
        None => None,
        Some(raw) if raw.is_empty() => None,
        Some(raw) => Some(decode_task_cursor(raw, &scope)?),
    };
    let reverse = cursor.as_ref().is_some_and(|c| c.reverse);
    let descending = reverse;
    rows.sort_by(|a, b| a.page_key.cmp(&b.page_key).then_with(|| a.id.cmp(&b.id)));
    let filtered: Vec<PmsWorkRow> = match &cursor {
        None => rows,
        Some(c) => rows
            .into_iter()
            .filter(|row| {
                let after =
                    (row.page_key.as_str(), row.id.as_str()) > (c.key.as_str(), c.id.as_str());
                let before =
                    (row.page_key.as_str(), row.id.as_str()) < (c.key.as_str(), c.id.as_str());
                if descending { before } else { after }
            })
            .collect(),
    };
    let limit = TASK_PAGE_SIZE + 1;
    let mut sliced: Vec<PmsWorkRow> = if descending {
        let skip = filtered.len().saturating_sub(limit);
        let mut tail: Vec<PmsWorkRow> = filtered.into_iter().skip(skip).collect();
        tail.reverse();
        tail
    } else {
        filtered.into_iter().take(limit).collect()
    };
    let overflow = sliced.len() > TASK_PAGE_SIZE;
    sliced.truncate(TASK_PAGE_SIZE);
    if reverse {
        sliced.reverse();
    }
    let actor = context.work_actor();
    let items: Vec<Value> = sliced
        .iter()
        .map(|row| task_value(&row.view(&actor)))
        .collect();
    // Retained: previous exists when items exist and (reverse ?
    // overflow : a cursor was supplied).
    let previous_cursor = (!sliced.is_empty()
        && ((reverse && overflow) || (!reverse && cursor.is_some())))
    .then(|| sliced.first())
    .flatten()
    .map(|row| encode_task_cursor(row, true, &scope));
    let next_cursor =
        if !sliced.is_empty() && ((!reverse && overflow) || (reverse && cursor.is_some())) {
            sliced
                .last()
                .map(|row| encode_task_cursor(row, false, &scope))
        } else {
            None
        };
    Ok(json!({
        "items": items,
        "nextCursor": next_cursor,
        "previousCursor": previous_cursor,
        "hasMore": next_cursor.is_some(),
    }))
}

/// Retained `pmsHotelOverview`: metrics rows with the financial block
/// only under `pms.reports`, occupancy/adr/revpar derived exactly.
async fn hotel_overview(
    ports: &dyn PmsHomePorts,
    context: &PmsHomeContext<'_>,
    property_id: Option<&str>,
) -> Result<Vec<Value>, BusinessError> {
    let facts = PmsHotelMetricsFacts {
        company_id: context.company_id.to_owned(),
        branch_id: context.branch_id.map(str::to_owned),
        property_id: property_id.map(str::to_owned),
    };
    let rows = ports.hotel_metrics(&facts).await?;
    let money: Vec<HotelMoneyRow> = if context.has_permission("pms.reports") {
        ports.hotel_money(context, property_id).await?
    } else {
        Vec::new()
    };
    Ok(rows
        .into_iter()
        .map(|row| {
            let financial = money.iter().find(|item| item.id == row.id);
            let revenue = financial.map(|item| item.room_revenue);
            let capacity = row.capacity;
            let sold = row.sold;
            let mut map = Map::new();
            map.insert("id".into(), json!(row.id));
            map.insert("name".into(), json!(row.name));
            map.insert("branchId".into(), json!(row.branch_id));
            map.insert("businessDate".into(), json!(row.business_date));
            map.insert("state".into(), json!(row.state));
            map.insert("capacity".into(), json!(capacity));
            map.insert("sold".into(), json!(sold));
            map.insert("inspected".into(), json!(row.inspected));
            map.insert("roomCount".into(), json!(row.room_count));
            map.insert("arrivals".into(), json!(row.arrivals));
            map.insert("departures".into(), json!(row.departures));
            map.insert(
                "currency".into(),
                json!(row.currency.as_deref().unwrap_or("")),
            );
            map.insert(
                "occupancy".into(),
                if capacity != 0 {
                    json!(sold as f64 / capacity as f64)
                } else {
                    Value::Null
                },
            );
            map.insert(
                "roomRevenue".into(),
                revenue.map_or(Value::Null, |value| json!(value)),
            );
            map.insert(
                "adr".into(),
                match revenue {
                    Some(value) if sold != 0 => json!(value as f64 / sold as f64),
                    _ => Value::Null,
                },
            );
            map.insert(
                "revpar".into(),
                match revenue {
                    Some(value) if capacity != 0 => json!(value as f64 / capacity as f64),
                    _ => Value::Null,
                },
            );
            map.insert(
                "receivable".into(),
                financial.map_or(Value::Null, |item| json!(item.receivable)),
            );
            map.insert(
                "advance".into(),
                financial.map_or(Value::Null, |item| json!(item.advance)),
            );
            map.insert(
                "deposit".into(),
                financial.map_or(Value::Null, |item| json!(item.deposit)),
            );
            Value::Object(map)
        })
        .collect())
}

/// Retained projected source-data keys (`pmsHotelSources` filter).
const SOURCE_DATA_KEYS: &[&str] = &[
    "name",
    "number",
    "description",
    "kind",
    "state",
    "cleanliness",
    "active",
    "roomId",
    "guestAccountId",
    "arrival",
    "departure",
    "date",
    "reference",
    "quantity",
    "net",
    "service",
    "tax",
    "total",
];

async fn hotel_sources_leg(
    ports: &dyn PmsHomePorts,
    context: &PmsHomeContext<'_>,
    segment: &str,
    query: &[(String, String)],
) -> Result<Value, BusinessError> {
    let metric = query_first(query, "metric").unwrap_or_default();
    if !matches!(metric, "occupancy" | "adr" | "revpar" | "room_revenue") {
        return Err(invalid("Request validation failed."));
    }
    let business_date = query_first(query, "businessDate").unwrap_or_default();
    if !valid_iso_date(business_date) {
        return Err(invalid("Request validation failed."));
    }
    let page: i64 = match query_first(query, "page") {
        None => 1,
        Some(raw) => {
            let trimmed = raw.trim();
            let parsed = trimmed
                .parse::<i64>()
                .ok()
                .filter(|value| (1..=100_000).contains(value))
                .or_else(|| {
                    trimmed.parse::<f64>().ok().and_then(|value| {
                        (value.fract() == 0.0 && (1..=100_000).contains(&(value as i64)))
                            .then_some(value as i64)
                    })
                });
            parsed.ok_or_else(|| invalid("Request validation failed."))?
        }
    };
    if context.department_id.is_some() || context.beta {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PMS_BRANCH_REQUIRED",
            "Choose a Company or Branch.",
        ));
    }
    if metric != "occupancy" {
        context.require("pms.reports")?;
    }
    let hotels = hotel_overview(ports, context, Some(segment)).await?;
    let Some(hotel) = hotels.into_iter().next() else {
        return Err(not_found(
            "PMS_NOT_FOUND",
            "Hotel not found in this workspace.",
        ));
    };
    if hotel.get("businessDate").and_then(Value::as_str) != Some(business_date) {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "PMS_BUSINESS_DATE_CHANGED",
            "The hotel business date changed. Reload the overview.",
        ));
    }
    let offset = (page - 1) * HOTEL_SOURCES_PAGE as i64;
    let rows = ports
        .hotel_sources(context, segment, metric, business_date, offset)
        .await?;
    let has_next = rows.len() > HOTEL_SOURCES_PAGE;
    let mut mapped = Vec::with_capacity(HOTEL_SOURCES_PAGE);
    for row in rows.into_iter().take(HOTEL_SOURCES_PAGE) {
        let data: Value = serde_json::from_str(&row.data_json).map_err(|_| internal_error())?;
        let filtered = match &data {
            Value::Object(map) => Value::Object(
                map.iter()
                    .filter(|(key, _)| SOURCE_DATA_KEYS.contains(&key.as_str()))
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect(),
            ),
            other => other.clone(),
        };
        mapped.push(json!({
            "id": row.id,
            "kind": row.kind,
            "version": row.version,
            "data": filtered,
        }));
    }
    Ok(json!({
        "hotel": hotel,
        "metric": metric,
        "rows": mapped,
        "page": page,
        "hasNext": has_next,
    }))
}

/// Retained `assertPostScope` over the readable-post port.
async fn assert_post_scope(
    ports: &dyn PmsHomePorts,
    context: &PmsHomeContext<'_>,
    post_id: &str,
) -> Result<(), BusinessError> {
    let post = ports.readable_post(context, post_id).await?;
    let branch_clash = context
        .branch_id
        .is_some_and(|actor| post.branch_id.as_deref().is_some_and(|p| p != actor));
    let department_clash = context
        .department_id
        .is_some_and(|actor| post.department_id.as_deref().is_some_and(|p| p != actor));
    if branch_clash || department_clash {
        return Err(not_found(
            "POST_NOT_FOUND",
            "This conversation is unavailable in this workspace.",
        ));
    }
    Ok(())
}

struct HomeQuery {
    property: Option<String>,
    view: Option<String>,
    label: Option<String>,
    task_cursor: Option<String>,
    before: Option<i64>,
    before_id: Option<String>,
    post: Option<String>,
}

/// Retained `homeQuery` schema over the decoded pairs (last value wins,
/// as `Object.fromEntries(search)` keeps it).
fn parse_home_query(query: &[(String, String)]) -> Result<HomeQuery, BusinessError> {
    let view = bounded_param(query, "view", usize::MAX)?;
    if let Some(view) = &view {
        if !matches!(view.as_str(), "mine" | "team" | "handover" | "company") {
            return Err(invalid("Request validation failed."));
        }
    }
    let label = bounded_param(query, "label", usize::MAX)?;
    if let Some(label) = &label {
        if !matches!(
            label.as_str(),
            "arrivals"
                | "departures"
                | "housekeeping"
                | "inspection"
                | "transfers"
                | "corrections"
                | "refunds"
                | "variance"
                | "shift"
                | "night"
        ) {
            return Err(invalid("Request validation failed."));
        }
    }
    let before = match query_last(query, "before") {
        None => None,
        Some(raw) => {
            Some(coerce_positive_int(raw).ok_or_else(|| invalid("Request validation failed."))?)
        }
    };
    Ok(HomeQuery {
        property: bounded_param(query, "property", 160)?,
        view,
        label,
        task_cursor: bounded_param(query, "taskCursor", 4096)?,
        before,
        before_id: bounded_param(query, "beforeId", 160)?,
        post: bounded_param(query, "post", 160)?,
    })
}

/// Retained `loaded` feed ids: a JSON array of ≤100 strings ≤160.
fn parse_loaded(query: &[(String, String)]) -> Result<Option<Vec<String>>, BusinessError> {
    let Some(raw) = query_first(query, "loaded") else {
        return Ok(None);
    };
    let invalid = || {
        BusinessError::new(
            FailureKind::InvalidInput,
            "INVALID_FEED_IDS",
            "Refresh the feed to continue.",
        )
    };
    let value: Value = serde_json::from_str(raw).map_err(|_| invalid())?;
    let Some(items) = value.as_array() else {
        return Err(invalid());
    };
    if items.len() > 100 {
        return Err(invalid());
    }
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(text) = item.as_str() else {
            return Err(invalid());
        };
        if utf16_len(text) > 160 {
            return Err(invalid());
        }
        out.push(text.to_owned());
    }
    Ok(Some(out))
}

/// Retained `pmsHome` assembly.
async fn home_aggregate(
    ports: &dyn PmsHomePorts,
    context: &PmsHomeContext<'_>,
    parsed: HomeQuery,
    loaded: Option<Vec<String>>,
) -> Result<Value, BusinessError> {
    if context.department_id.is_some() || context.beta {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "PMS_BRANCH_REQUIRED",
            "Choose a company or branch.",
        ));
    }
    let hotels = hotel_overview(ports, context, parsed.property.as_deref()).await?;
    if parsed.property.is_some() && hotels.is_empty() {
        return Err(not_found(
            "PMS_NOT_FOUND",
            "Hotel not found in this workspace.",
        ));
    }
    let loaded_ids = loaded.unwrap_or_default();
    let readable_ids = if loaded_ids.is_empty() {
        Vec::new()
    } else {
        ports
            .readable_post_ids(context, &loaded_ids, context.now_ms)
            .await?
    };
    let mine = parsed.view.as_deref() == Some("mine");
    let rows = ports
        .home_task_rows(
            context,
            mine,
            parsed.property.as_deref(),
            parsed.label.as_deref(),
        )
        .await?;
    let tasks = task_page(
        context,
        rows,
        parsed.property.as_deref(),
        mine,
        parsed.label.as_deref(),
        parsed.task_cursor.as_deref(),
    )?;
    let count_rows = ports
        .home_task_counts(context, parsed.property.as_deref(), mine)
        .await?;
    let counts: Vec<Value> = count_rows
        .into_iter()
        .map(|row| {
            json!({
                "label": row.label,
                "count": row.count,
                "urgent": row.urgent,
            })
        })
        .collect();
    let posts: Value = match &parsed.post {
        Some(post_id) => json!([ports.post_view(context, post_id).await?]),
        None => {
            ports
                .home_posts(
                    context,
                    &HomePostsQuery {
                        limit: 8,
                        before: parsed.before,
                        before_id: parsed.before_id.as_deref(),
                        property_id: parsed.property.as_deref(),
                        purpose_handover: parsed.view.as_deref() == Some("handover"),
                    },
                )
                .await?
        }
    };
    let feed_has_more = posts.as_array().is_some_and(|items| items.len() == 8);
    let people = ports.recipients(context).await?;
    let can_finance =
        context.has_permission("finance.read") && context.has_permission("pms.reports");
    let view = parsed.view.clone().unwrap_or_else(|| "team".to_owned());
    let mut out = Map::new();
    out.insert("updatedAt".into(), json!(context.now_ms));
    out.insert("hotels".into(), json!(hotels));
    out.insert("tasks".into(), tasks);
    out.insert("counts".into(), json!(counts));
    out.insert("posts".into(), posts);
    out.insert("readablePostIds".into(), json!(readable_ids));
    out.insert("canFinance".into(), json!(can_finance));
    out.insert("feedHasMore".into(), json!(feed_has_more));
    out.insert("people".into(), json!(people));
    out.insert("userId".into(), json!(context.user_id));
    out.insert("view".into(), json!(view));
    Ok(Value::Object(out))
}

/// `front_pms_home_read` dispatch, branch order mirrored from retained
/// `pmsHomeRead` (hotel-sources/hotel-record, empty-path aggregate with
/// its post-scope assert and `loaded` parse, then scope-asserted
/// posts/handover legs, then beta suggestions).
pub async fn front_pms_home_read(
    ports: &dyn PmsHomePorts,
    context: &PmsHomeContext<'_>,
    segments: &[String],
    query: &[(String, String)],
) -> Result<Value, BusinessError> {
    context.require("pms.read")?;
    if segments.len() == 2 && segments[0] == "hotel-sources" {
        return hotel_sources_leg(ports, context, &segments[1], query).await;
    }
    if segments.len() == 2 && segments[0] == "hotel-record" {
        let property = query_first(query, "property").filter(|value| !value.is_empty());
        let Some(property) = property else {
            return Err(invalid("Request validation failed."));
        };
        return ports.hotel_record(context, &segments[1], property).await;
    }
    if segments.is_empty() {
        let parsed = parse_home_query(query)?;
        if let Some(post_id) = &parsed.post {
            assert_post_scope(ports, context, post_id).await?;
        }
        let loaded = parse_loaded(query)?;
        return home_aggregate(ports, context, parsed, loaded).await;
    }
    if segments.len() >= 2 && (segments[0] == "posts" || segments[0] == "handover") {
        assert_post_scope(ports, context, &segments[1]).await?;
    }
    if segments.len() == 2 && segments[0] == "posts" {
        return ports.post_view(context, &segments[1]).await;
    }
    if segments.len() == 3 && segments[0] == "posts" && segments[2] == "comments" {
        return ports
            .post_comments(context, &segments[1], query_first(query, "cursor"))
            .await;
    }
    if segments.len() == 3 && segments[0] == "handover" && segments[2] == "acknowledgement" {
        return ports.handover_acknowledgement(context, &segments[1]).await;
    }
    if segments.join("/") == "beta/suggestions" {
        let trigger = query_first(query, "trigger").unwrap_or_default();
        let q = query_first(query, "q").unwrap_or_default();
        if !matches!(trigger, "@" | "#") || utf16_len(q) > 160 {
            return Err(invalid("Request validation failed."));
        }
        return ports.text_suggestions(context, trigger, q).await;
    }
    Err(not_found("NOT_FOUND", "Not found."))
}

/// Retained draft-schema gate for the publish write (P10): the body
/// must be an object with a `body` string of at most 30000 UTF-16
/// units and, when present, a known `purpose`; a handover purpose is
/// the retained 422, checked after the schema as in TS.
fn publish_draft_gate(input: &Value) -> Result<(), BusinessError> {
    let Some(map) = input.as_object() else {
        return Err(invalid("Request validation failed."));
    };
    let body = map
        .get("body")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("Request validation failed."))?;
    if utf16_len(body) > 30_000 {
        return Err(invalid("Request validation failed."));
    }
    let purpose = match map.get("purpose") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) => Some(text.as_str()),
        Some(_) => return Err(invalid("Request validation failed.")),
    };
    if let Some(purpose) = purpose {
        if !matches!(
            purpose,
            "update" | "plan" | "blocker" | "handover" | "announcement"
        ) {
            return Err(invalid("Request validation failed."));
        }
        if purpose == "handover" {
            return Err(BusinessError::invalid(
                "HANDOVER_SOURCES_REQUIRED",
                "Use the handover form to choose work and recipients.",
            ));
        }
    }
    Ok(())
}

/// Retained strict post-action schema (P11): object with only
/// `action|body|active|expectedVersion|mentions|richContent`, the
/// front action enum, body ≤30000, positive expected version.
fn post_action_gate(input: &Value) -> Result<(), BusinessError> {
    let Some(map) = input.as_object() else {
        return Err(invalid("Request validation failed."));
    };
    for key in map.keys() {
        if !matches!(
            key.as_str(),
            "action" | "body" | "active" | "expectedVersion" | "mentions" | "richContent"
        ) {
            return Err(invalid("Request validation failed."));
        }
    }
    let action = map
        .get("action")
        .and_then(Value::as_str)
        .ok_or_else(|| invalid("Request validation failed."))?;
    if !matches!(
        action,
        "comment" | "appreciate" | "follow" | "edit" | "retract"
    ) {
        return Err(invalid("Request validation failed."));
    }
    if let Some(body) = map.get("body") {
        let Some(text) = body.as_str() else {
            return Err(invalid("Request validation failed."));
        };
        if utf16_len(text) > 30_000 {
            return Err(invalid("Request validation failed."));
        }
    }
    if let Some(active) = map.get("active") {
        if !active.is_boolean() {
            return Err(invalid("Request validation failed."));
        }
    }
    if let Some(version) = map.get("expectedVersion") {
        let valid = version
            .as_i64()
            .is_some_and(|value| value >= 1 && value <= MAX_SAFE_VERSION)
            || version
                .as_u64()
                .is_some_and(|value| value >= 1 && value as u64 <= MAX_SAFE_VERSION as u64);
        if !valid {
            return Err(invalid("Request validation failed."));
        }
    }
    Ok(())
}

/// `front_pms_home_write` dispatch (P10–P12). The publish leg derives
/// the publish key as `key + "-publish"` exactly as the retained
/// TS-fallback and the ingress native leg do.
pub async fn front_pms_home_write(
    ports: &dyn PmsHomePorts,
    context: &PmsHomeContext<'_>,
    segments: &[String],
    body: Value,
    key: &str,
    handover_version: Option<i64>,
) -> Result<Value, BusinessError> {
    context.require("pms.read")?;
    if segments.len() == 1 && segments[0] == "publish" {
        publish_draft_gate(&body)?;
        let saved = ports.social_save_draft(context, body, key).await?;
        let draft_id = saved
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(internal_error)?;
        let version = saved
            .get("version")
            .and_then(Value::as_i64)
            .ok_or_else(internal_error)?;
        let derived = format!("{key}-publish");
        return ports
            .social_publish_draft(context, draft_id, version, &derived)
            .await;
    }
    if segments.len() == 3 && segments[0] == "handover" && segments[2] == "acknowledgement" {
        assert_post_scope(ports, context, &segments[1]).await?;
        if let Some(version) = handover_version {
            if !(1..=MAX_SAFE_VERSION).contains(&version) {
                return Err(BusinessError::invalid(
                    "HANDOVER_VERSION_INVALID",
                    "Provide the handover version shown on this page.",
                ));
            }
        }
        return ports
            .acknowledge_handover(context, &segments[1], key, handover_version)
            .await;
    }
    if segments.len() == 2 && segments[0] == "posts" {
        assert_post_scope(ports, context, &segments[1]).await?;
        post_action_gate(&body)?;
        return ports
            .social_post_action(context, &segments[1], body, key)
            .await;
    }
    Err(not_found("NOT_FOUND", "Not found."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Fake {
        calls: Mutex<Vec<String>>,
        metrics: Vec<PmsHotelMetric>,
        money: Vec<HotelMoneyRow>,
        sources: Vec<HotelSourceRow>,
        tasks: Vec<PmsWorkRow>,
        counts: Vec<TaskCountRow>,
        scope: ReadablePostScope,
        posts_len: usize,
        saved_version: i64,
    }

    impl Fake {
        fn note(&self, call: &str) {
            self.calls.lock().unwrap().push(call.to_owned());
        }
        fn called(&self, prefix: &str) -> Vec<String> {
            self.calls
                .lock()
                .unwrap()
                .iter()
                .filter(|c| c.starts_with(prefix))
                .cloned()
                .collect()
        }
    }

    impl PmsHomePorts for Fake {
        fn hotel_metrics<'a>(
            &'a self,
            _facts: &'a PmsHotelMetricsFacts,
        ) -> PmsHomeFuture<'a, Vec<PmsHotelMetric>> {
            self.note("metrics");
            let rows = self.metrics.clone();
            Box::pin(async move { Ok(rows) })
        }
        fn hotel_money<'a>(
            &'a self,
            _ctx: &'a PmsHomeContext<'a>,
            _property_id: Option<&'a str>,
        ) -> PmsHomeFuture<'a, Vec<HotelMoneyRow>> {
            self.note("money");
            let rows = self.money.clone();
            Box::pin(async move { Ok(rows) })
        }
        fn hotel_sources<'a>(
            &'a self,
            _ctx: &'a PmsHomeContext<'a>,
            _property_id: &'a str,
            _metric: &'a str,
            _business_date: &'a str,
            offset: i64,
        ) -> PmsHomeFuture<'a, Vec<HotelSourceRow>> {
            self.note(&format!("sources:{offset}"));
            let rows = self.sources.clone();
            Box::pin(async move { Ok(rows) })
        }
        fn home_task_rows<'a>(
            &'a self,
            _ctx: &'a PmsHomeContext<'a>,
            _mine: bool,
            _property_id: Option<&'a str>,
            _label: Option<&'a str>,
        ) -> PmsHomeFuture<'a, Vec<PmsWorkRow>> {
            self.note("tasks");
            let rows = self.tasks.clone();
            Box::pin(async move { Ok(rows) })
        }
        fn home_task_counts<'a>(
            &'a self,
            _ctx: &'a PmsHomeContext<'a>,
            _property_id: Option<&'a str>,
            _mine: bool,
        ) -> PmsHomeFuture<'a, Vec<TaskCountRow>> {
            self.note("counts");
            let rows = self.counts.clone();
            Box::pin(async move { Ok(rows) })
        }
        fn readable_post_ids<'a>(
            &'a self,
            _ctx: &'a PmsHomeContext<'a>,
            ids: &'a [String],
            _now_ms: i64,
        ) -> PmsHomeFuture<'a, Vec<String>> {
            self.note(&format!("readable:{}", ids.join(",")));
            let out = ids.to_vec();
            Box::pin(async move { Ok(out) })
        }
        fn recipients<'a>(&'a self, _ctx: &'a PmsHomeContext<'a>) -> PmsHomeFuture<'a, Vec<Value>> {
            self.note("people");
            Box::pin(async move { Ok(vec![json!({"id": "u2", "name": "Bo"})]) })
        }
        fn hotel_record<'a>(
            &'a self,
            _ctx: &'a PmsHomeContext<'a>,
            record_id: &'a str,
            property: &'a str,
        ) -> PmsHomeFuture<'a, Value> {
            self.note(&format!("record:{record_id}:{property}"));
            Box::pin(async move { Ok(json!({"id": record_id, "property": property})) })
        }
        fn readable_post<'a>(
            &'a self,
            _ctx: &'a PmsHomeContext<'a>,
            post_id: &'a str,
        ) -> PmsHomeFuture<'a, ReadablePostScope> {
            self.note(&format!("scope:{post_id}"));
            let scope = self.scope.clone();
            Box::pin(async move { Ok(scope) })
        }
        fn post_view<'a>(
            &'a self,
            _ctx: &'a PmsHomeContext<'a>,
            post_id: &'a str,
        ) -> PmsHomeFuture<'a, Value> {
            self.note(&format!("view:{post_id}"));
            Box::pin(async move { Ok(json!({"id": post_id})) })
        }
        fn post_comments<'a>(
            &'a self,
            _ctx: &'a PmsHomeContext<'a>,
            post_id: &'a str,
            cursor: Option<&'a str>,
        ) -> PmsHomeFuture<'a, Value> {
            self.note(&format!("comments:{post_id}:{cursor:?}"));
            Box::pin(async move { Ok(json!({"items": []})) })
        }
        fn home_posts<'a>(
            &'a self,
            _ctx: &'a PmsHomeContext<'a>,
            query: &'a HomePostsQuery<'a>,
        ) -> PmsHomeFuture<'a, Value> {
            self.note(&format!(
                "posts:{}:{}:{}",
                query.limit,
                query.purpose_handover,
                query.before.unwrap_or(0)
            ));
            let len = self.posts_len;
            Box::pin(async move {
                Ok(Value::Array(
                    (0..len).map(|i| json!({"id": format!("p{i}")})).collect(),
                ))
            })
        }
        fn text_suggestions<'a>(
            &'a self,
            _ctx: &'a PmsHomeContext<'a>,
            trigger: &'a str,
            q: &'a str,
        ) -> PmsHomeFuture<'a, Value> {
            self.note(&format!("suggest:{trigger}:{q}"));
            Box::pin(async move { Ok(json!([{"kind": "tag", "targetId": q}])) })
        }
        fn handover_acknowledgement<'a>(
            &'a self,
            _ctx: &'a PmsHomeContext<'a>,
            post_id: &'a str,
        ) -> PmsHomeFuture<'a, Value> {
            self.note(&format!("ackview:{post_id}"));
            Box::pin(async move { Ok(json!({"postId": post_id, "acknowledged": false})) })
        }
        fn social_save_draft<'a>(
            &'a self,
            _ctx: &'a PmsHomeContext<'a>,
            _input: Value,
            key: &'a str,
        ) -> PmsHomeFuture<'a, Value> {
            self.note(&format!("save:{key}"));
            let version = self.saved_version;
            Box::pin(async move { Ok(json!({"id": "draft-1", "version": version})) })
        }
        fn social_publish_draft<'a>(
            &'a self,
            _ctx: &'a PmsHomeContext<'a>,
            draft_id: &'a str,
            version: i64,
            key: &'a str,
        ) -> PmsHomeFuture<'a, Value> {
            self.note(&format!("publish:{draft_id}:{version}:{key}"));
            Box::pin(async move { Ok(json!({"id": "post-1", "version": 1})) })
        }
        fn social_post_action<'a>(
            &'a self,
            _ctx: &'a PmsHomeContext<'a>,
            post_id: &'a str,
            input: Value,
            key: &'a str,
        ) -> PmsHomeFuture<'a, Value> {
            self.note(&format!("action:{post_id}:{key}:{}", input["action"]));
            Box::pin(async move { Ok(json!({"id": post_id})) })
        }
        fn acknowledge_handover<'a>(
            &'a self,
            _ctx: &'a PmsHomeContext<'a>,
            post_id: &'a str,
            key: &'a str,
            version: Option<i64>,
        ) -> PmsHomeFuture<'a, Value> {
            self.note(&format!("ack:{post_id}:{key}:{version:?}"));
            Box::pin(async move { Ok(json!({"postId": post_id, "acknowledged": true})) })
        }
    }

    fn metric(id: &str) -> PmsHotelMetric {
        PmsHotelMetric {
            id: id.into(),
            name: "Riverside".into(),
            branch_id: "branch-1".into(),
            business_date: "2026-11-04".into(),
            state: "open".into(),
            currency: Some("THB".into()),
            room_count: 10,
            inspected: 3,
            capacity: 4,
            sold: 2,
            arrivals: 1,
            departures: 0,
        }
    }

    fn task_row(id: &str, page_key: &str) -> PmsWorkRow {
        PmsWorkRow {
            id: id.into(),
            property_id: "prop-1".into(),
            kind: "transfer".into(),
            data: json!({"state": "pending", "recordedBy": "other"}),
            version: 3,
            updated_at: 100,
            company_id: "co-1".into(),
            branch_id: "branch-1".into(),
            property_name: "Riverside".into(),
            business_date: "2026-11-04".into(),
            label: "transfers".into(),
            urgent: true,
            actionable: true,
            room_number: None,
            page_key: page_key.into(),
        }
    }

    fn base_fake() -> Fake {
        Fake {
            metrics: vec![metric("prop-1")],
            money: vec![HotelMoneyRow {
                id: "prop-1".into(),
                room_revenue: 800,
                receivable: 10,
                advance: 20,
                deposit: 30,
            }],
            counts: vec![TaskCountRow {
                label: "transfers".into(),
                count: 2,
                urgent: 1,
            }],
            tasks: vec![task_row("t1", "1")],
            saved_version: 1,
            ..Fake::default()
        }
    }

    fn context<'a>(headers: &'a HeaderMap) -> PmsHomeContext<'a> {
        PmsHomeContext {
            host: "acme.jesadakorn.com",
            holding_slug: "acme",
            headers,
            company_id: "co-1",
            user_id: "user-1",
            branch_id: Some("branch-1"),
            department_id: None,
            assignment_id: Some("asg-1"),
            permissions: &[],
            beta: false,
            cookie: None,
            now_ms: 42,
        }
    }

    fn owned_perms(perms: &[&str]) -> Vec<String> {
        perms.iter().map(|p| (*p).to_owned()).collect()
    }

    fn segs(parts: &[&str]) -> Vec<String> {
        parts.iter().map(|p| (*p).to_owned()).collect()
    }

    fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
        items
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    #[tokio::test]
    async fn home_aggregate_assembles_overview_tasks_and_feed_flags() {
        let mut fake = base_fake();
        fake.posts_len = 8;
        let headers = HeaderMap::new();
        let perms = owned_perms(&["pms.read", "pms.reports", "finance.read"]);
        let ctx = PmsHomeContext {
            permissions: &perms,
            ..context(&headers)
        };
        let out = front_pms_home_read(&fake, &ctx, &[], &pairs(&[("loaded", "[\"p1\"]")]))
            .await
            .unwrap();
        assert_eq!(out["view"], "team");
        assert_eq!(out["userId"], "user-1");
        assert_eq!(out["updatedAt"], 42);
        assert_eq!(out["hotels"][0]["occupancy"], json!(0.5));
        assert_eq!(out["hotels"][0]["adr"], json!(400.0));
        assert_eq!(out["hotels"][0]["revpar"], json!(200.0));
        assert_eq!(out["hotels"][0]["roomRevenue"], 800);
        assert_eq!(out["tasks"]["items"][0]["type"], "pms");
        assert_eq!(out["tasks"]["items"][0]["queue"], "todo");
        assert_eq!(
            out["tasks"]["items"][0]["href"],
            "/finance/hotels?property=prop-1&transfer=t1"
        );
        assert!(out["tasks"]["items"][0].get("kind").is_none());
        assert_eq!(
            out["counts"][0],
            json!({"label": "transfers", "count": 2, "urgent": 1})
        );
        assert_eq!(out["feedHasMore"], true);
        assert_eq!(out["canFinance"], true);
        assert_eq!(out["readablePostIds"], json!(["p1"]));
        assert!(fake.called("money").len() == 1);
    }

    #[tokio::test]
    async fn home_aggregate_without_reports_skips_money_block() {
        let fake = base_fake();
        let headers = HeaderMap::new();
        let perms = owned_perms(&["pms.read"]);
        let ctx = PmsHomeContext {
            permissions: &perms,
            ..context(&headers)
        };
        let out = front_pms_home_read(&fake, &ctx, &[], &[]).await.unwrap();
        assert_eq!(out["hotels"][0]["roomRevenue"], Value::Null);
        assert_eq!(out["hotels"][0]["adr"], Value::Null);
        assert_eq!(out["hotels"][0]["occupancy"], json!(0.5));
        assert_eq!(out["canFinance"], false);
        assert!(fake.called("money").is_empty());
    }

    #[tokio::test]
    async fn home_aggregate_department_and_missing_property_gates() {
        let fake = base_fake();
        let headers = HeaderMap::new();
        let perms = owned_perms(&["pms.read"]);
        let dept_ctx = PmsHomeContext {
            permissions: &perms,
            department_id: Some("dept-1"),
            ..context(&headers)
        };
        let err = front_pms_home_read(&fake, &dept_ctx, &[], &[])
            .await
            .unwrap_err();
        assert_eq!(err.code, "PMS_BRANCH_REQUIRED");
        assert_eq!(err.message, "Choose a company or branch.");

        let mut empty = base_fake();
        empty.metrics = vec![];
        let ctx = PmsHomeContext {
            permissions: &perms,
            ..context(&headers)
        };
        let err = front_pms_home_read(&empty, &ctx, &[], &pairs(&[("property", "prop-9")]))
            .await
            .unwrap_err();
        assert_eq!(err.code, "PMS_NOT_FOUND");
    }

    #[tokio::test]
    async fn home_read_requires_pms_read() {
        let fake = base_fake();
        let headers = HeaderMap::new();
        let perms = owned_perms(&["finance.read"]);
        let ctx = PmsHomeContext {
            permissions: &perms,
            ..context(&headers)
        };
        let err = front_pms_home_read(&fake, &ctx, &[], &[])
            .await
            .unwrap_err();
        assert_eq!(err.code, "PERMISSION_REQUIRED");
        assert!(fake.calls.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn loaded_ids_must_be_bounded_json_array() {
        let fake = base_fake();
        let headers = HeaderMap::new();
        let perms = owned_perms(&["pms.read"]);
        let ctx = PmsHomeContext {
            permissions: &perms,
            ..context(&headers)
        };
        for bad in ["nope", "[1]", "[\""] {
            let err = front_pms_home_read(&fake, &ctx, &[], &pairs(&[("loaded", bad)]))
                .await
                .unwrap_err();
            assert_eq!(err.code, "INVALID_FEED_IDS", "{bad}");
        }
    }

    #[tokio::test]
    async fn hotel_sources_gates_paginate_and_filter() {
        let mut fake = base_fake();
        fake.sources = (0..31)
            .map(|i| HotelSourceRow {
                id: format!("r{i}"),
                kind: "room".into(),
                version: 1,
                data_json: json!({"number": "101", "secret": "x", "state": "dirty"}).to_string(),
            })
            .collect();
        let headers = HeaderMap::new();
        let perms = owned_perms(&["pms.read"]);
        let ctx = PmsHomeContext {
            permissions: &perms,
            ..context(&headers)
        };
        let out = front_pms_home_read(
            &fake,
            &ctx,
            &segs(&["hotel-sources", "prop-1"]),
            &pairs(&[
                ("metric", "occupancy"),
                ("businessDate", "2026-11-04"),
                ("page", "2"),
            ]),
        )
        .await
        .unwrap();
        assert_eq!(out["page"], 2);
        assert_eq!(out["hasNext"], true);
        assert_eq!(out["rows"].as_array().unwrap().len(), 30);
        assert_eq!(out["rows"][0]["data"]["state"], "dirty");
        assert!(out["rows"][0]["data"].get("secret").is_none());
        assert!(fake.called("sources:30").len() == 1);

        // adr requires pms.reports.
        let err = front_pms_home_read(
            &fake,
            &ctx,
            &segs(&["hotel-sources", "prop-1"]),
            &pairs(&[("metric", "adr"), ("businessDate", "2026-11-04")]),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "PERMISSION_REQUIRED");

        // Stale business date is a conflict.
        let err = front_pms_home_read(
            &fake,
            &ctx,
            &segs(&["hotel-sources", "prop-1"]),
            &pairs(&[("metric", "occupancy"), ("businessDate", "2026-11-03")]),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "PMS_BUSINESS_DATE_CHANGED");
    }

    #[tokio::test]
    async fn post_scope_assert_runs_before_view_comments_and_bogus_paths() {
        let mut fake = base_fake();
        fake.scope = ReadablePostScope {
            branch_id: Some("branch-9".into()),
            department_id: None,
        };
        let headers = HeaderMap::new();
        let perms = owned_perms(&["pms.read"]);
        let ctx = PmsHomeContext {
            permissions: &perms,
            ..context(&headers)
        };
        let err = front_pms_home_read(&fake, &ctx, &segs(&["posts", "p1"]), &[])
            .await
            .unwrap_err();
        assert_eq!(err.code, "POST_NOT_FOUND");
        assert!(fake.called("view:").is_empty());

        let err = front_pms_home_read(&fake, &ctx, &segs(&["posts", "p1", "bogus"]), &[])
            .await
            .unwrap_err();
        assert_eq!(err.code, "POST_NOT_FOUND");

        fake.scope = ReadablePostScope::default();
        let out = front_pms_home_read(
            &fake,
            &ctx,
            &segs(&["posts", "p1", "comments"]),
            &pairs(&[("cursor", "9:c0")]),
        )
        .await
        .unwrap();
        assert_eq!(out["items"], json!([]));
        assert!(fake.called("comments:p1").len() == 1);
        let err = front_pms_home_read(&fake, &ctx, &segs(&["posts", "p1", "bogus"]), &[])
            .await
            .unwrap_err();
        assert_eq!(err.code, "NOT_FOUND");
    }

    #[tokio::test]
    async fn hotel_record_and_suggestions_dispatch() {
        let fake = base_fake();
        let headers = HeaderMap::new();
        let perms = owned_perms(&["pms.read"]);
        let ctx = PmsHomeContext {
            permissions: &perms,
            ..context(&headers)
        };
        let err = front_pms_home_read(&fake, &ctx, &segs(&["hotel-record", "r1"]), &[])
            .await
            .unwrap_err();
        assert_eq!(err.code, "VALIDATION_FAILED");
        let out = front_pms_home_read(
            &fake,
            &ctx,
            &segs(&["hotel-record", "r1"]),
            &pairs(&[("property", "prop-1")]),
        )
        .await
        .unwrap();
        assert_eq!(out["id"], "r1");
        let out = front_pms_home_read(
            &fake,
            &ctx,
            &segs(&["beta", "suggestions"]),
            &pairs(&[("trigger", "#"), ("q", "al")]),
        )
        .await
        .unwrap();
        assert_eq!(out[0]["targetId"], "al");
        let err = front_pms_home_read(
            &fake,
            &ctx,
            &segs(&["beta", "suggestions"]),
            &pairs(&[("trigger", "!"), ("q", "al")]),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "VALIDATION_FAILED");
    }

    #[tokio::test]
    async fn task_cursor_round_trips_and_rejects_wrong_scope() {
        let mut fake = base_fake();
        fake.tasks = (0..15)
            .map(|i| task_row(&format!("t{i:02}"), &format!("{i:02}")))
            .collect();
        let headers = HeaderMap::new();
        let perms = owned_perms(&["pms.read"]);
        let ctx = PmsHomeContext {
            permissions: &perms,
            ..context(&headers)
        };
        let page1 = front_pms_home_read(&fake, &ctx, &[], &[]).await.unwrap();
        let items = page1["tasks"]["items"].as_array().unwrap();
        assert_eq!(items.len(), 12);
        assert_eq!(items[0]["id"], "t00");
        let next = page1["tasks"]["nextCursor"].as_str().unwrap().to_owned();
        assert_eq!(page1["tasks"]["hasMore"], true);
        assert_eq!(page1["tasks"]["previousCursor"], Value::Null);

        let page2 = front_pms_home_read(&fake, &ctx, &[], &pairs(&[("taskCursor", &next)]))
            .await
            .unwrap();
        let items2 = page2["tasks"]["items"].as_array().unwrap();
        assert_eq!(items2.len(), 3);
        assert_eq!(items2[0]["id"], "t12");
        assert_eq!(page2["tasks"]["nextCursor"], Value::Null);
        let prev = page2["tasks"]["previousCursor"]
            .as_str()
            .unwrap()
            .to_owned();

        let back = front_pms_home_read(&fake, &ctx, &[], &pairs(&[("taskCursor", &prev)]))
            .await
            .unwrap();
        let items_back = back["tasks"]["items"].as_array().unwrap();
        assert_eq!(items_back.len(), 12);
        assert_eq!(items_back[0]["id"], "t00");

        let err = front_pms_home_read(
            &fake,
            &ctx,
            &[],
            &pairs(&[("taskCursor", "aGVsbG8"), ("view", "mine")]),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "INVALID_CURSOR");
    }

    #[tokio::test]
    async fn write_publish_gates_handover_and_derives_publish_key() {
        let fake = base_fake();
        let headers = HeaderMap::new();
        let perms = owned_perms(&["pms.read"]);
        let ctx = PmsHomeContext {
            permissions: &perms,
            ..context(&headers)
        };
        let err = front_pms_home_write(
            &fake,
            &ctx,
            &segs(&["publish"]),
            json!({"body": "hi", "purpose": "handover"}),
            "key-0001",
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "HANDOVER_SOURCES_REQUIRED");
        assert!(fake.called("save:").is_empty());

        let out = front_pms_home_write(
            &fake,
            &ctx,
            &segs(&["publish"]),
            json!({"body": "hi", "purpose": "update"}),
            "key-0001",
            None,
        )
        .await
        .unwrap();
        assert_eq!(out["id"], "post-1");
        assert!(fake.called("publish:draft-1:1:key-0001-publish").len() == 1);

        let err = front_pms_home_write(
            &fake,
            &ctx,
            &segs(&["publish"]),
            json!({"body": "x".repeat(30_001)}),
            "key-0001",
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "VALIDATION_FAILED");
    }

    #[tokio::test]
    async fn write_post_action_schema_and_ack_version() {
        let fake = base_fake();
        let headers = HeaderMap::new();
        let perms = owned_perms(&["pms.read"]);
        let ctx = PmsHomeContext {
            permissions: &perms,
            ..context(&headers)
        };
        let err = front_pms_home_write(
            &fake,
            &ctx,
            &segs(&["posts", "p1"]),
            json!({"action": "comment", "surprise": 1}),
            "key-0002",
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "VALIDATION_FAILED");
        let err = front_pms_home_write(
            &fake,
            &ctx,
            &segs(&["posts", "p1"]),
            json!({"action": "hide"}),
            "key-0002",
            None,
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "VALIDATION_FAILED");

        let out = front_pms_home_write(
            &fake,
            &ctx,
            &segs(&["posts", "p1"]),
            json!({"action": "comment", "body": "reply"}),
            "key-0002",
            None,
        )
        .await
        .unwrap();
        assert_eq!(out["id"], "p1");

        let err = front_pms_home_write(
            &fake,
            &ctx,
            &segs(&["handover", "p1", "acknowledgement"]),
            json!({}),
            "key-0003",
            Some(0),
        )
        .await
        .unwrap_err();
        assert_eq!(err.code, "HANDOVER_VERSION_INVALID");
        let out = front_pms_home_write(
            &fake,
            &ctx,
            &segs(&["handover", "p1", "acknowledgement"]),
            json!({}),
            "key-0003",
            Some(3),
        )
        .await
        .unwrap();
        assert_eq!(out["acknowledged"], true);
        assert!(fake.called("ack:p1:key-0003:Some(3)").len() == 1);
    }

    #[test]
    fn iso_date_validation_is_strict() {
        assert!(valid_iso_date("2026-11-04"));
        assert!(valid_iso_date("2024-02-29"));
        assert!(!valid_iso_date("2026-02-29"));
        assert!(!valid_iso_date("2026-13-01"));
        assert!(!valid_iso_date("2026-11-4"));
        assert!(!valid_iso_date(""));
    }
}
