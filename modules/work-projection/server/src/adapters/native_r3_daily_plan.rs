//! Native HTTP ingress for `GET|POST /api/v1/holdings/{holding_slug}/daily-plan`
//! (R3, lane r15w24).
//!
//! Transport and persistence only: exact registered `(Host, holding_slug)`
//! target, the retained POST gate order (Origin, then `Idempotency-Key`,
//! then work authority, then the JSON body), and the retained
//! `ApiError`/`errorResponse` mapping with `Cache-Control: private, no-store`.
//! Pure schema/view/gate logic lives in `domain::native_r3_daily_plan`;
//! the stored-plan SQL below is verbatim from the mounted owner-write kinds
//! `wp_daily_plan_read` / `wp_daily_plan_write`
//! (`adapters/owner_write_postgres.rs`), including the
//! replay-before-upsert receipt probe under `wp-daily-plan:{key}` and the
//! stale-version conflict (`DAILY_PLAN_VERSION_CONFLICT`). Success bodies
//! pass through the full `canonicalDestinationLinks` port
//! (`domain::destination_links`), exactly as the retained route decorates
//! `{data}`. Authority, snapshot and replay stay behind composition ports.

use crate::domain::native_r3_daily_plan::{
    DailyPlanActor, DailyPlanResult, DailyPlanSave, DailyPlanSnapshot, PlanRow, SnapshotWork,
    gate_save_items, invalid_date, next_version, parse_daily_plan_save, record_id,
    resolve_read_view, stored_items_json, validation, write_receipt_id,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::Row;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type DailyPlanFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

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

/// Idempotent replay lookup (`replayCommand(..., "daily.plan.save", ...)`).
/// Composition enforces same-key/different-input conflicts
/// (`IDEMPOTENCY_CONFLICT`) behind this port, as the TS command store does.
pub trait DailyPlanReplayPort: Send + Sync {
    fn replay<'a>(
        &'a self,
        actor: &'a DailyPlanActor,
        key: &'a str,
        record_id: &'a str,
        input: &'a DailyPlanSave,
    ) -> DailyPlanFuture<'a, Option<DailyPlanResult>>;
}

/// Convert the prior daily-plan snapshot shape (`adapters::daily_plan`,
/// produced from in-process facts by `daily_plan_snapshot_from_facts`)
/// into this module's domain snapshot for composition wiring.
pub fn domain_snapshot_from_daily_plan(
    snapshot: &crate::adapters::daily_plan::DailyPlanSnapshot,
) -> DailyPlanSnapshot {
    DailyPlanSnapshot {
        items: snapshot
            .items
            .iter()
            .map(|item| SnapshotWork {
                kind: item.kind.clone(),
                id: item.id.clone(),
                title: item.title.clone(),
                detail: item.detail.clone(),
                href: item.href.clone(),
                status: item.status.clone(),
                queue: item.queue.clone(),
                due_at: item.due_at,
                updated_at: item.updated_at,
                next_action: item.next_action.clone(),
                is_override: item.is_override,
            })
            .collect(),
        unavailable_sources: snapshot.unavailable_sources,
    }
}

// ---------------------------------------------------------------------------
// sqlx store (verbatim owner-write statements)
// ---------------------------------------------------------------------------

/// `wp_daily_plan_read` verbatim (binds: company, user, date).
pub const SQL_DAILY_PLAN_READ: &str = "SELECT items_json,version FROM staff_daily_plans WHERE company_id=$1 AND user_id=$2 AND plan_date=$3";

/// `wp_daily_plan_write` verbatim (binds: company, user, date, items_json,
/// version, last_command_id, updated_at, expected_version).
pub const SQL_DAILY_PLAN_WRITE: &str = "INSERT INTO staff_daily_plans(company_id,user_id,plan_date,items_json,version,last_command_id,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7) ON CONFLICT(company_id,user_id,plan_date) DO UPDATE SET items_json=excluded.items_json,version=excluded.version,last_command_id=excluded.last_command_id,updated_at=excluded.updated_at WHERE staff_daily_plans.version=$8";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_WORK_UNAVAILABLE",
        "The native Work service is unavailable.",
    )
}

fn version_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "DAILY_PLAN_VERSION_CONFLICT",
        "The daily plan changed. Reload it before saving.",
    )
}

fn map_err(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub struct PgDailyPlanStore {
    pool: DatabasePool,
}

impl PgDailyPlanStore {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl DailyPlanStore for PgDailyPlanStore {
    fn read<'a>(
        &'a self,
        actor: &'a DailyPlanActor,
        date: &'a str,
    ) -> DailyPlanFuture<'a, Option<PlanRow>> {
        let unit = PgUnitOfWork::new(self.pool.clone());
        let (company, user, date) = (
            actor.company_id.clone(),
            actor.user_id.clone(),
            date.to_owned(),
        );
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (company, user, date) = (company.clone(), user.clone(), date.clone());
                Box::pin(async move {
                    let row = sqlx::query(SQL_DAILY_PLAN_READ)
                        .bind(company.as_str())
                        .bind(user.as_str())
                        .bind(date.as_str())
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| PgTransactionError::Business(unavailable()))?;
                    match row {
                        Some(row) => {
                            let business = |_| PgTransactionError::Business(unavailable());
                            Ok(Some(PlanRow {
                                items_json: row
                                    .try_get::<String, _>("items_json")
                                    .map_err(business)?,
                                version: row.try_get::<i64, _>("version").map_err(business)?,
                            }))
                        }
                        None => Ok(None),
                    }
                })
            })
            .await
            .map_err(map_err)
        })
    }

    fn write<'a>(&'a self, write: &'a DailyPlanWrite<'a>) -> DailyPlanFuture<'a, ()> {
        let DailyPlanWrite {
            actor,
            date,
            items_json,
            version,
            key,
            now_ms,
            expected_version,
        } = write;
        let (version, now_ms, expected_version) = (*version, *now_ms, *expected_version);
        let unit = PgUnitOfWork::new(self.pool.clone());
        let (company, user, date, items_json, key) = (
            actor.company_id.clone(),
            actor.user_id.clone(),
            (*date).to_owned(),
            (*items_json).to_owned(),
            (*key).to_owned(),
        );
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let (company, user, date, items_json, key) = (
                    company.clone(),
                    user.clone(),
                    date.clone(),
                    items_json.clone(),
                    key.clone(),
                );
                Box::pin(async move {
                    let receipt_id = write_receipt_id(&key);
                    let replay = sqlx::query("SELECT 1 FROM command_receipts WHERE command_id=$1")
                        .bind(&receipt_id)
                        .fetch_optional(&mut *connection)
                        .await
                        .map_err(|_| PgTransactionError::Business(unavailable()))?;
                    if replay.is_some() {
                        return Ok(());
                    }
                    let outcome = sqlx::query(SQL_DAILY_PLAN_WRITE)
                        .bind(company.as_str())
                        .bind(user.as_str())
                        .bind(date.as_str())
                        .bind(items_json.as_str())
                        .bind(version)
                        .bind(key.as_str())
                        .bind(now_ms)
                        .bind(expected_version)
                        .execute(&mut *connection)
                        .await
                        .map_err(|_| PgTransactionError::Business(unavailable()))?;
                    if outcome.rows_affected() == 0 {
                        return Err(PgTransactionError::Business(version_conflict()));
                    }
                    Ok(())
                })
            })
            .await
            .map_err(map_err)
        })
    }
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
    let authority = if let Some(authority) = origin.strip_prefix("https://") {
        authority
    } else if let Some(authority) = origin.strip_prefix("http://") {
        let host = authority.rsplit_once(':').map_or(authority, |(host, _)| host);
        if !host.ends_with(".erpxbrowser.test") {
            return false;
        }
        authority
    } else {
        return false;
    };
    !authority.is_empty()
        && !authority.ends_with('/')
        && !authority.contains('/')
        && !authority.contains('@')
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
    let body = crate::domain::destination_links::canonical_envelope(data);
    let mut response = (StatusCode::OK, Json(body)).into_response();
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
        let snapshot = target
            .snapshot
            .snapshot(&actor, &target.host, &headers)
            .await?;
        let row = target.store.read(&actor, &date).await?;
        resolve_read_view(&actor, &date, row.as_ref(), &snapshot)
    }
    .await;
    respond(result)
}

/// POST gate order mirrors the retained route: Origin, then
/// `Idempotency-Key`, then authority, then the JSON body; replay runs
/// before the visible/unchanged gate, exactly as in TS `saveDailyPlan`.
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
        let input = parse_daily_plan_save(&body)?;
        let record = record_id(&actor.company_id, &actor.user_id, &input.date);
        if let Some(prior) = target.replay.replay(&actor, &key, &record, &input).await? {
            return Ok(prior.wire());
        }
        gate_save_items(&input, &snapshot)?;
        let items_json = stored_items_json(&input);
        let result = DailyPlanResult {
            date: input.date.clone(),
            version: next_version(input.expected_version),
        };
        target
            .store
            .write(&DailyPlanWrite {
                actor: &actor,
                date: &input.date,
                items_json: &items_json,
                version: result.version,
                key: &key,
                now_ms: (target.now_ms)(),
                expected_version: input.expected_version,
            })
            .await?;
        Ok(result.wire())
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
pub fn daily_plan_r3_router(targets: Vec<DailyPlanTarget>) -> Result<Router, BusinessError> {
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
    use crate::domain::native_r3_daily_plan::PlanReference;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeStore {
        row: Option<PlanRow>,
        writes: Arc<Mutex<Vec<(String, String, i64, i64)>>>,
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
                items_json,
                version,
                key,
                now_ms,
                expected_version: expected,
                ..
            } = write;
            self.writes.lock().unwrap().push((
                (*date).to_owned(),
                format!("{items_json}:{key}:{now_ms}"),
                *version,
                *expected,
            ));
            Box::pin(async move { Ok(()) })
        }
    }

    struct FakeAuthority;

    impl DailyPlanAuthority for FakeAuthority {
        fn actor<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
            _: &'a HeaderMap,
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
            _: &'a DailyPlanActor,
            _: &'a str,
            _: &'a HeaderMap,
        ) -> DailyPlanFuture<'a, DailyPlanSnapshot> {
            Box::pin(async move {
                Ok(DailyPlanSnapshot {
                    items: vec![
                        SnapshotWork {
                            kind: "task".into(),
                            id: "task-1".into(),
                            title: "Title".into(),
                            detail: "Detail".into(),
                            href: "/work?view=actions".into(),
                            status: "open".into(),
                            queue: "todo".into(),
                            due_at: None,
                            updated_at: 10,
                            next_action: Some("Do it".into()),
                            is_override: false,
                        },
                        SnapshotWork {
                            kind: "task".into(),
                            id: "task-2".into(),
                            title: "Title 2".into(),
                            detail: "Detail 2".into(),
                            href: "/holdings/acme/work?view=actions&keep=1".into(),
                            status: "open".into(),
                            queue: "todo".into(),
                            due_at: None,
                            updated_at: 11,
                            next_action: Some("Do it".into()),
                            is_override: false,
                        },
                    ],
                    unavailable_sources: false,
                })
            })
        }
    }

    struct FakeReplay {
        prior: Option<DailyPlanResult>,
    }

    impl DailyPlanReplayPort for FakeReplay {
        fn replay<'a>(
            &'a self,
            _: &'a DailyPlanActor,
            _: &'a str,
            record: &'a str,
            _: &'a DailyPlanSave,
        ) -> DailyPlanFuture<'a, Option<DailyPlanResult>> {
            let prior = self
                .prior
                .as_ref()
                .filter(|_| record == "daily-plan:company-1:user-1:2026-09-26")
                .cloned();
            Box::pin(async move { Ok(prior) })
        }
    }

    fn target(store: FakeStore, prior: Option<DailyPlanResult>) -> DailyPlanTarget {
        DailyPlanTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            authority: Arc::new(FakeAuthority),
            snapshot: Arc::new(FakeSnapshot),
            store: Arc::new(store),
            replay: Arc::new(FakeReplay { prior }),
            now_ms: Arc::new(|| 42),
        }
    }

    async fn start(store: FakeStore, prior: Option<DailyPlanResult>) -> std::net::SocketAddr {
        use erpx_platform_runtime_server::public::http_support::serve;
        let router = daily_plan_r3_router(vec![target(store, prior)]).unwrap();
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

    async fn raw_exact(addr: std::net::SocketAddr, raw: &str) -> (u16, String) {
        let (status, _, text) = http(addr, raw).await;
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, body)
    }

    #[test]
    fn domain_snapshot_conversion_is_field_exact() {
        let source = crate::adapters::daily_plan::DailyPlanSnapshot {
            items: vec![crate::adapters::daily_plan::SnapshotWork {
                kind: "task".into(),
                id: "t1".into(),
                title: "T".into(),
                detail: "D".into(),
                href: "/work/t1".into(),
                status: "open".into(),
                queue: "waiting".into(),
                due_at: Some(9),
                updated_at: 7,
                next_action: Some(String::new()),
                is_override: true,
            }],
            unavailable_sources: true,
        };
        let converted = domain_snapshot_from_daily_plan(&source);
        assert_eq!(converted.items.len(), 1);
        assert_eq!(converted.items[0].due_at, Some(9));
        assert_eq!(converted.items[0].next_action.as_deref(), Some(""));
        assert!(converted.items[0].is_override);
        assert!(converted.unavailable_sources);
        assert_eq!(converted.items[0].wire()["variant"], "override");
    }

    #[tokio::test]
    async fn http_pins_match_retained_route() {
        let writes = Arc::new(Mutex::new(Vec::new()));
        let store = FakeStore {
            row: Some(PlanRow {
                items_json: r#"[{"type":"task","id":"task-1","variant":"record","startMinute":null,"plannedMinutes":null}]"#.into(),
                version: 3,
            }),
            writes: writes.clone(),
        };
        let addr = start(store, None).await;
        let host = "Host: acme.example.test\r\nConnection: close\r\n\r\n";

        // GET success: full canonicalDestinationLinks port (no slug prefix,
        // destination selection applied), Cache-Control retained.
        let raw =
            format!("GET /api/v1/holdings/acme/daily-plan?date=2026-09-26 HTTP/1.1\r\n{host}");
        let (status, body, text) = http(addr, &raw).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["version"], 3);
        assert_eq!(body["data"]["items"][0]["work"]["href"], "/work/actions");
        assert_eq!(
            body["data"]["choices"][1]["href"],
            "/holdings/acme/work/actions?keep=1"
        );
        assert!(text.contains("private, no-store"));

        // Missing/invalid date: first `date` wins, VALIDATION_FAILED body.
        for suffix in ["", "?date=", "?date=garbage"] {
            let raw = format!("GET /api/v1/holdings/acme/daily-plan{suffix} HTTP/1.1\r\n{host}");
            let (status, body_text) = raw_exact(addr, &raw).await;
            assert_eq!(status, 422, "{suffix}");
            assert_eq!(
                body_text,
                r#"{"error":{"code":"VALIDATION_FAILED","message":"date must be a valid ISO date."}}"#
            );
        }
        let raw = format!(
            "GET /api/v1/holdings/acme/daily-plan?date=garbage&date=2026-09-26 HTTP/1.1\r\n{host}"
        );
        assert_eq!(http(addr, &raw).await.0, 422);

        // Unknown holding target resolves first, GET and POST.
        let raw =
            format!("GET /api/v1/holdings/other/daily-plan?date=2026-09-26 HTTP/1.1\r\n{host}");
        let (status, body_text) = raw_exact(addr, &raw).await;
        assert_eq!(status, 404);
        assert_eq!(
            body_text,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );

        // POST gates: evil Origin, then missing key.
        let raw = "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://evil.example.test\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
        let (status, body_text) = raw_exact(addr, raw).await;
        assert_eq!(status, 403);
        assert_eq!(
            body_text,
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#
        );
        let raw = "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
        let (status, body_text) = raw_exact(addr, raw).await;
        assert_eq!(status, 422);
        assert_eq!(
            body_text,
            r#"{"error":{"code":"COMMAND_KEY_REQUIRED","message":"Provide an Idempotency-Key to save your plan."}}"#
        );

        // POST success with one visible, unchanged item.
        let body_in = r#"{"date":"2026-09-26","expectedVersion":3,"items":[{"type":"task","id":"task-1","startMinute":60,"plannedMinutes":30,"sourceUpdatedAt":10}]}"#;
        let raw = format!(
            "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nIdempotency-Key: plan-key-0001\r\nConnection: close\r\n\r\n{body_in}",
            body_in.len()
        );
        let (status, body, _) = http(addr, &raw).await;
        assert_eq!(status, 200);
        assert_eq!(
            body["data"],
            serde_json::json!({"date":"2026-09-26","version":4})
        );
        assert_eq!(
            writes.lock().unwrap().clone(),
            vec![(
                "2026-09-26".to_owned(),
                format!(
                    "{}:plan-key-0001:42",
                    Value::Array(vec![
                        PlanReference {
                            kind: "task".into(),
                            id: "task-1".into(),
                            variant: "record".into(),
                            start_minute: Some(60),
                            planned_minutes: Some(30),
                        }
                        .wire()
                    ])
                ),
                4,
                3
            )]
        );

        // Stale stamp: 409 PLAN_ITEM_CHANGED, no write.
        let body_in = r#"{"date":"2026-09-26","expectedVersion":4,"items":[{"type":"task","id":"task-1","sourceUpdatedAt":9}]}"#;
        let raw = format!(
            "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: {}\r\nIdempotency-Key: plan-key-0002\r\nConnection: close\r\n\r\n{body_in}",
            body_in.len()
        );
        let (status, body) = raw_exact(addr, &raw).await;
        assert_eq!(status, 409);
        assert_eq!(
            body,
            r#"{"error":{"code":"PLAN_ITEM_CHANGED","message":"A planned work item changed. Reload the plan before saving."}}"#
        );
        assert_eq!(writes.lock().unwrap().len(), 1);

        // Duplicate Idempotency-Key: VALIDATION_FAILED.
        let raw = "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: 2\r\nIdempotency-Key: plan-key-0001\r\nIdempotency-Key: plan-key-0002\r\nConnection: close\r\n\r\n{}";
        let (status, body_text) = raw_exact(addr, raw).await;
        assert_eq!(status, 422);
        assert_eq!(
            body_text,
            r#"{"error":{"code":"VALIDATION_FAILED","message":"Duplicate header."}}"#
        );
    }

    #[tokio::test]
    async fn replay_prior_short_circuits_the_write() {
        let writes = Arc::new(Mutex::new(Vec::new()));
        let store = FakeStore {
            writes: writes.clone(),
            ..Default::default()
        };
        let prior = DailyPlanResult {
            date: "2026-09-26".into(),
            version: 4,
        };
        let addr = start(store, Some(prior)).await;
        let body_in = r#"{"date":"2026-09-26","expectedVersion":3,"items":[]}"#;
        let raw = format!(
            "POST /api/v1/holdings/acme/daily-plan HTTP/1.1\r\nHost: acme.example.test\r\nContent-Length: {}\r\nIdempotency-Key: plan-key-0001\r\nConnection: close\r\n\r\n{body_in}",
            body_in.len()
        );
        let (status, body, _) = http(addr, &raw).await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["version"], 4);
        assert!(writes.lock().unwrap().is_empty());
    }
}
