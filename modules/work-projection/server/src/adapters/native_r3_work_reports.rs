//! Native ingress for `GET /api/v1/holdings/{holdingSlug}/work/reports`
//! (R3, lane L14). Exact replacement for the retired TS handler
//! `platform/workplace/src/routes/api/v1/holdings/[holdingSlug]/work/reports/route.ts`:
//! GET only, `format=csv` attachment branch, otherwise the canonical
//! page envelope; both `Cache-Control: private, no-store`, no `ETag`
//! (TS sets none). Distinct from `POST .../work/native-report`.
//!
//! Owner facts stay with their owners: composition binds the SQL fact
//! ports (candidates, flow access/view, people, nodes, decisions,
//! events, saved routes from the owner crates) and the PostgreSQL
//! projection read (`adapters/work_report_read.rs` via
//! `adapters/work_report_facts.rs`, which executes SQL) through
//! [`NativeWorkReportsBackend`]. Verified authority (session +
//! `requireWorkContext`, including the 409 `WORK_CONTEXT_CHANGED` and
//! 503 `NATIVE_WORK_REPORT_CONFIGURATION_REQUIRED` fences) is supplied
//! by composition; this module mints nothing and runs no SQL itself.

use crate::adapters::work_intake_review_http::query_param;
use crate::adapters::work_report_facts::{ReportFacts, projection_of, read_report_facts};
use crate::adapters::work_reports_http::{WorkReportsCounts, WorkReportsProjection};
use crate::domain::native_r3_work_reports::{
    CACHE_CONTROL, CSV_CONTENT_TYPE, CSV_DISPOSITION, WorkReportsRequest, page_payload,
    parse_request, render_csv,
};
use crate::domain::navigation_wire::canonical_envelope;
use crate::domain::work_reports::{build_row, candidate_passes, lookup_maps, merge_audit};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::Body, get, header,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::PgConnection;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type NativeWorkReportsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct NativeWorkReportsRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Verified actor facts (`requireWorkContext` parity). Composition
/// verifies the Account session, the current work authority and the
/// Company membership, then returns `WORK_CONTEXT_CHANGED` (409, see
/// `domain::native_r3_work_reports::context_changed`) when the
/// authority snapshot is gone and
/// `NATIVE_WORK_REPORT_CONFIGURATION_REQUIRED` (503, see
/// `configuration_required`) when the native reader is unconfigured.
/// `company_id` feeds the candidates/people/nodes/decisions/events/
/// saved-routes ports; cookie-dependent flow access reads the `Cookie`
/// header from the request handed to each port.
#[derive(Clone, Debug)]
pub struct NativeWorkReportsActor {
    pub company_id: String,
}

/// The policy-scoped projection handed to the SQL read, mirroring
/// `{mode, scoped, start, end, page}` in the retained TS adapter.
#[derive(Clone, Debug)]
pub struct NativeWorkReportsProjection {
    pub mode: String,
    pub scoped: String,
    pub start: i64,
    pub end: i64,
    pub page: i64,
}

impl NativeWorkReportsProjection {
    /// The retained HTTP projection shape, for the owner fact ports in
    /// `work_report_facts` (`projection_of` → `read_report_facts`).
    pub fn http_projection(&self) -> WorkReportsProjection {
        WorkReportsProjection {
            mode: self.mode.clone(),
            scoped: self.scoped.clone(),
            start: self.start,
            end: self.end,
            page: self.page,
        }
    }
}

/// Composition owns the Account session/work authority, the owner SQL
/// fact ports and the PostgreSQL projection read.
///
/// Binding contract (TS `WorkReportUnit` parity):
/// - Fact ports run inside the composition policy read snapshot (the
///   retained `withPolicyReadSnapshot` fence); rows are only assembled
///   from records the snapshot authorizes.
/// - `access` maps the retained `requireFlowAccess` failures: 403 →
///   `FailureKind::Forbidden` and 404 → `FailureKind::NotFound` are
///   skipped silently per candidate; every other error aborts the read.
/// - `projection` is ONE call replacing the retained
///   counts/money/estimates/stageCounts/page/allRows ports (the TS
///   adapter already dedupes them onto one native read per
///   `exportAll` value). Implement it with [`read_projection_facts`]
///   over the Holding connection, or with the loopback native-report
///   read. `export_all` is true only on the CSV branch.
pub trait NativeWorkReportsBackend: Send + Sync {
    fn actor_context<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
    ) -> NativeWorkReportsFuture<'a, NativeWorkReportsActor>;
    fn candidates<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
        actor: &'a NativeWorkReportsActor,
    ) -> NativeWorkReportsFuture<'a, Vec<Value>>;
    fn access<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
        actor: &'a NativeWorkReportsActor,
        flow_kind: &'a str,
        id: &'a str,
    ) -> NativeWorkReportsFuture<'a, ()>;
    fn flow<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
        actor: &'a NativeWorkReportsActor,
        flow_kind: &'a str,
        id: &'a str,
    ) -> NativeWorkReportsFuture<'a, Value>;
    fn people<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
        actor: &'a NativeWorkReportsActor,
    ) -> NativeWorkReportsFuture<'a, Vec<Value>>;
    fn nodes<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
        actor: &'a NativeWorkReportsActor,
    ) -> NativeWorkReportsFuture<'a, Vec<Value>>;
    fn decisions<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
        actor: &'a NativeWorkReportsActor,
        ids_json: &'a str,
    ) -> NativeWorkReportsFuture<'a, Vec<Value>>;
    fn events<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
        actor: &'a NativeWorkReportsActor,
        ids_json: &'a str,
    ) -> NativeWorkReportsFuture<'a, Vec<Value>>;
    fn saved_routes<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
        actor: &'a NativeWorkReportsActor,
        ids_json: &'a str,
    ) -> NativeWorkReportsFuture<'a, Vec<Value>>;
    fn projection<'a>(
        &'a self,
        request: NativeWorkReportsRequest<'a>,
        actor: &'a NativeWorkReportsActor,
        projection: &'a NativeWorkReportsProjection,
        export_all: bool,
    ) -> NativeWorkReportsFuture<'a, ReportFacts>;
    fn now_millis(&self) -> i64;
}

/// Binding preparation for composition: runs the owner PostgreSQL
/// projection read (`adapters/work_report_read.rs` via
/// `work_report_facts`) once on the caller's Holding connection and
/// renders every port shape the route needs. A persistence failure
/// maps to 503 `WORK_REPORT_UNAVAILABLE`, mirroring the composition
/// native-report binding; the mode fence is unreachable for validated
/// requests (the query parser only yields period/open/drafts).
pub async fn read_projection_facts(
    connection: &mut PgConnection,
    projection: &NativeWorkReportsProjection,
    export_all: bool,
) -> Result<ReportFacts, BusinessError> {
    let http = projection.http_projection();
    let read = projection_of(&http)?;
    read_report_facts(connection, &read, export_all)
        .await
        .map_err(|_| {
            BusinessError::new(
                FailureKind::Unavailable,
                "WORK_REPORT_UNAVAILABLE",
                "The native Work report is unavailable.",
            )
        })
}

pub struct NativeWorkReportsTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn NativeWorkReportsBackend>,
}

pub struct NativeWorkReportsState {
    targets: BTreeMap<(String, String), NativeWorkReportsTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn input() -> BusinessError {
    BusinessError::invalid("VALIDATION_FAILED", "Use the current Work route.")
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn unique_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(input());
    }
    first
        .map(|value| value.to_str().map_err(|_| input()))
        .transpose()
}

fn valid_origin(origin: &str) -> bool {
    let Some((scheme, authority)) = origin.split_once("://") else {
        return false;
    };
    if !matches!(scheme, "https" | "http") || authority.is_empty() || authority.chars().count() > 255 {
        return false;
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (authority, None),
    };
    if host.is_empty()
        || host.chars().count() > 253
        || host.starts_with('.')
        || host.ends_with('.')
        || !host.split('.').all(|label| {
            !label.is_empty()
                && label.chars().count() <= 63
                && label
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                && !label.starts_with('-')
                && !label.ends_with('-')
        })
    {
        return false;
    }
    match port {
        None => true,
        Some(port) => {
            !port.is_empty()
                && port.chars().count() <= 5
                && port.bytes().all(|byte| byte.is_ascii_digit())
                && port.parse::<u16>().is_ok_and(|value| value > 0)
        }
    }
}

fn secured(mut response: Response) -> Response {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static(CACHE_CONTROL),
    );
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response.headers_mut().insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    response
}

fn json_response(value: Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    secured(response)
}

fn error_response(error: BusinessError) -> Response {
    let status = match error.kind {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    };
    let mut response = (
        status,
        Json(serde_json::json!({"error": {"code": error.code, "message": error.message}})),
    )
        .into_response();
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    secured(response)
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = |b: u8| match b {
                    b'0'..=b'9' => Some(b - b'0'),
                    b'a'..=b'f' => Some(b - b'a' + 10),
                    b'A'..=b'F' => Some(b - b'A' + 10),
                    _ => None,
                };
                match (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                    (Some(hi), Some(lo)) => {
                        out.push(hi * 16 + lo);
                        i += 3;
                    }
                    _ => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn query_pairs(query: Option<&str>) -> Vec<(String, String)> {
    let Some(query) = query else {
        return Vec::new();
    };
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((key, value)) => (percent_decode(key), percent_decode(value)),
            None => (percent_decode(pair), String::new()),
        })
        .collect()
}

impl NativeWorkReportsState {
    pub fn new(targets: Vec<NativeWorkReportsTarget>) -> Result<Self, BusinessError> {
        let mut configured = BTreeMap::new();
        for target in targets {
            if target.host.is_empty()
                || target.holding_slug.is_empty()
                || target.holding_slug.chars().count() > 128
                || !target.holding_slug.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'_' | b'-')
                })
                || !valid_origin(&target.origin)
                || configured
                    .insert((target.host.clone(), target.holding_slug.clone()), target)
                    .is_some()
            {
                return Err(BusinessError::invalid(
                    "WORK_REPORTS_HTTP_CONFIGURATION_INVALID",
                    "Use exact distinct registered Holding targets.",
                ));
            }
        }
        Ok(Self {
            targets: configured,
        })
    }

    fn target<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &str,
    ) -> Result<&'a NativeWorkReportsTarget, BusinessError> {
        let host = unique_header(headers, "host")?.ok_or_else(missing)?;
        let target = self
            .targets
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        let origin = unique_header(headers, "origin")?;
        if origin.is_some_and(|value| value != target.origin) {
            return Err(origin_forbidden());
        }
        Ok(target)
    }

    pub async fn read(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Response {
        match self.read_inner(headers, holding_slug, query).await {
            Ok(response) => response,
            Err(error) => error_response(error),
        }
    }

    async fn read_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        query: Option<&str>,
    ) -> Result<Response, BusinessError> {
        let target = self.target(headers, holding_slug)?;
        let request = || NativeWorkReportsRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers,
        };
        let backend = &target.backend;
        let actor = backend.actor_context(request()).await?;
        let now = backend.now_millis();
        let parsed: WorkReportsRequest = parse_request(&query_pairs(query), now)?;
        let export_all = query_param(query, "format").as_deref() == Some("csv");
        debug_assert_eq!(parsed.export_all, export_all);
        let candidates = backend.candidates(request(), &actor).await?;
        let people = backend.people(request(), &actor).await?;
        let nodes = backend.nodes(request(), &actor).await?;
        let (names, node_names) = lookup_maps(&people, &nodes);
        let mut rows: Vec<Value> = Vec::new();
        for candidate in &candidates {
            if !candidate_passes(&parsed.query, candidate) {
                continue;
            }
            let kind = candidate
                .get("kind")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let id = candidate
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default();
            match backend.access(request(), &actor, kind, id).await {
                Ok(()) => {}
                Err(error)
                    if matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound) =>
                {
                    continue;
                }
                Err(error) => return Err(error),
            }
            let flow = backend.flow(request(), &actor, kind, id).await?;
            let owner_id = flow
                .get("current")
                .and_then(|current| current.get("primary"))
                .and_then(|primary| primary.get("userId"))
                .and_then(Value::as_str);
            if !parsed.query.owner.is_empty() && owner_id != Some(parsed.query.owner.as_str()) {
                continue;
            }
            rows.push(build_row(candidate, &flow, &names, &node_names, now)?);
        }
        let ids_json = serde_json::to_string(
            &rows
                .iter()
                .map(|row| row.get("id").cloned().unwrap_or(Value::Null))
                .collect::<Vec<_>>(),
        )
        .unwrap_or_else(|_| "[]".to_owned());
        let decisions = backend.decisions(request(), &actor, &ids_json).await?;
        let events = backend.events(request(), &actor, &ids_json).await?;
        let saved_routes = backend.saved_routes(request(), &actor, &ids_json).await?;
        merge_audit(&mut rows, &decisions, &events, &names, now);
        let projection = NativeWorkReportsProjection {
            mode: parsed.query.mode.clone(),
            scoped: serde_json::to_string(&rows).unwrap_or_else(|_| "[]".into()),
            start: parsed.start,
            end: parsed.end,
            page: parsed.query.page,
        };
        let facts = backend
            .projection(request(), &actor, &projection, export_all)
            .await?;
        if export_all {
            let mut response =
                (StatusCode::OK, Body::from(render_csv(&facts.all_rows))).into_response();
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static(CSV_CONTENT_TYPE),
            );
            response.headers_mut().insert(
                header::CONTENT_DISPOSITION,
                HeaderValue::from_static(CSV_DISPOSITION),
            );
            return Ok(secured(response));
        }
        let page_ids: Vec<String> = facts
            .rows
            .iter()
            .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_owned))
            .collect();
        let counts = facts
            .counts
            .map(|c: WorkReportsCounts| (c.total, c.open, c.drafts, c.unknown, c.blocked, c.units));
        let payload = page_payload(
            &parsed,
            counts,
            facts.money,
            facts.estimates,
            facts.stage_counts,
            facts.rows,
            &page_ids,
            &saved_routes,
            &rows,
        );
        Ok(json_response(canonical_envelope(payload)))
    }
}

async fn read_handler(
    State(state): State<Arc<NativeWorkReportsState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    state
        .read(request.headers(), &holding_slug, query.as_deref())
        .await
}

pub fn native_r3_work_reports_router(
    targets: Vec<NativeWorkReportsTarget>,
) -> Result<Router, BusinessError> {
    let state = Arc::new(NativeWorkReportsState::new(targets)?);
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/work/reports",
            get(read_handler),
        )
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn candidate(id: &str) -> Value {
        json!({
            "id": id, "kind": "expense", "type": "expense", "title": "Taxi",
            "status": "pending", "requester": "u1", "branch": null, "department": null,
            "currency": "THB", "amount": 500, "units": null,
            "submitted_at": 0, "created_at": 0, "updated_at": 0,
            "approval_json": null, "items_json": null,
        })
    }

    struct Fake;

    impl NativeWorkReportsBackend for Fake {
        fn actor_context<'a>(
            &'a self,
            _: NativeWorkReportsRequest<'a>,
        ) -> NativeWorkReportsFuture<'a, NativeWorkReportsActor> {
            Box::pin(async move {
                Ok(NativeWorkReportsActor {
                    company_id: "c1".into(),
                })
            })
        }
        fn candidates<'a>(
            &'a self,
            _: NativeWorkReportsRequest<'a>,
            _: &'a NativeWorkReportsActor,
        ) -> NativeWorkReportsFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![candidate("e1"), candidate("hidden")]) })
        }
        fn access<'a>(
            &'a self,
            _: NativeWorkReportsRequest<'a>,
            _: &'a NativeWorkReportsActor,
            _: &'a str,
            id: &'a str,
        ) -> NativeWorkReportsFuture<'a, ()> {
            Box::pin(async move {
                if id == "hidden" {
                    Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "FORBIDDEN",
                        "No access.",
                    ))
                } else {
                    Ok(())
                }
            })
        }
        fn flow<'a>(
            &'a self,
            _: NativeWorkReportsRequest<'a>,
            _: &'a NativeWorkReportsActor,
            _: &'a str,
            _: &'a str,
        ) -> NativeWorkReportsFuture<'a, Value> {
            Box::pin(async move {
                Ok(json!({
                    "current": {"primary": {"userId": "u2", "name": "Boss"}, "teamName": "Team", "action": "Review"},
                    "blocker": null, "history": [],
                }))
            })
        }
        fn people<'a>(
            &'a self,
            _: NativeWorkReportsRequest<'a>,
            _: &'a NativeWorkReportsActor,
        ) -> NativeWorkReportsFuture<'a, Vec<Value>> {
            Box::pin(async move {
                Ok(vec![
                    json!({"user_id": "u1", "legal_name": "Requester One"}),
                ])
            })
        }
        fn nodes<'a>(
            &'a self,
            _: NativeWorkReportsRequest<'a>,
            _: &'a NativeWorkReportsActor,
        ) -> NativeWorkReportsFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn decisions<'a>(
            &'a self,
            _: NativeWorkReportsRequest<'a>,
            _: &'a NativeWorkReportsActor,
            _: &'a str,
        ) -> NativeWorkReportsFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn events<'a>(
            &'a self,
            _: NativeWorkReportsRequest<'a>,
            _: &'a NativeWorkReportsActor,
            _: &'a str,
        ) -> NativeWorkReportsFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn saved_routes<'a>(
            &'a self,
            _: NativeWorkReportsRequest<'a>,
            _: &'a NativeWorkReportsActor,
            _: &'a str,
        ) -> NativeWorkReportsFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn projection<'a>(
            &'a self,
            _: NativeWorkReportsRequest<'a>,
            _: &'a NativeWorkReportsActor,
            projection: &'a NativeWorkReportsProjection,
            _export_all: bool,
        ) -> NativeWorkReportsFuture<'a, ReportFacts> {
            Box::pin(async move {
                let rows: Vec<Value> = serde_json::from_str(&projection.scoped).unwrap_or_default();
                Ok(ReportFacts {
                    counts: Some(WorkReportsCounts {
                        total: 1,
                        open: 1,
                        drafts: 0,
                        unknown: 1,
                        blocked: 0,
                        units: 0.0,
                    }),
                    money: vec![("THB".into(), 500)],
                    estimates: Vec::new(),
                    stage_counts: vec![json!({"stage": "Review", "count": 1, "oldest": null})],
                    rows: rows.clone(),
                    all_rows: rows,
                })
            })
        }
        fn now_millis(&self) -> i64 {
            0
        }
    }

    fn state() -> NativeWorkReportsState {
        NativeWorkReportsState::new(vec![NativeWorkReportsTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: Arc::new(Fake),
        }])
        .unwrap()
    }

    fn block_on<F: std::future::Future>(future: F) -> F::Output {
        tokio::runtime::Runtime::new().unwrap().block_on(future)
    }

    fn headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", "holding.erpxbrowser.test:3102".parse().unwrap());
        headers.insert("origin", "http://127.0.0.1:3102".parse().unwrap());
        headers
    }

    async fn body_bytes(response: Response) -> Vec<u8> {
        let bytes = erpx_platform_runtime_server::public::http_support::body::to_bytes(
            response.into_body(),
            usize::MAX,
        )
        .await
        .unwrap();
        bytes.to_vec()
    }

    #[test]
    fn json_read_skips_forbidden_and_hides_all_rows() {
        let response = block_on(state().read(&headers(), "acme", Some("type=expense")));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get("cache-control").unwrap(),
            "private, no-store"
        );
        assert!(response.headers().get("etag").is_none());
        let bytes = block_on(body_bytes(response));
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["data"]["total"], 1);
        assert_eq!(value["data"]["money"], json!({"THB": 500}));
        assert_eq!(value["data"]["rows"][0]["id"], "e1");
        assert!(value["data"].get("allRows").is_none());
    }

    #[test]
    fn csv_read_returns_attachment_with_bom() {
        let response = block_on(state().read(&headers(), "acme", Some("format=csv")));
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get("content-type").unwrap(),
            "text/csv; charset=utf-8"
        );
        assert_eq!(
            response.headers().get("content-disposition").unwrap(),
            "attachment; filename=\"work-report.csv\""
        );
        let bytes = block_on(body_bytes(response));
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with('\u{feff}'));
        assert!(text.contains("Taxi"));
    }

    #[test]
    fn http_projection_copies_every_field() {
        let projection = NativeWorkReportsProjection {
            mode: "open".into(),
            scoped: "[{\"id\":\"r1\"}]".into(),
            start: 10,
            end: 20,
            page: 2,
        };
        let http = projection.http_projection();
        assert_eq!(http.mode, "open");
        assert_eq!(http.scoped, "[{\"id\":\"r1\"}]");
        assert_eq!((http.start, http.end, http.page), (10, 20, 2));
        // The owner fact conversion accepts the converted shape.
        let read = projection_of(&http).unwrap();
        assert_eq!(read.page, 2);
    }

    #[test]
    fn duplicate_format_first_occurrence_wins() {
        // `URLSearchParams.get` parity: csv first → CSV branch.
        let response = block_on(state().read(&headers(), "acme", Some("format=csv&format=json")));
        assert_eq!(
            response.headers().get("content-type").unwrap(),
            "text/csv; charset=utf-8"
        );
        // json first → JSON branch.
        let response = block_on(state().read(&headers(), "acme", Some("format=json&format=csv")));
        assert_eq!(response.status(), StatusCode::OK);
        assert!(response.headers().get("content-disposition").is_none());
    }

    #[test]
    fn invalid_query_and_reversed_dates_are_422() {
        let response = block_on(state().read(&headers(), "acme", Some("mode=bogus")));
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let response =
            block_on(state().read(&headers(), "acme", Some("from=2026-02-01&to=2026-01-01")));
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bytes = block_on(body_bytes(response));
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["error"]["code"], "REPORT_DATES");
    }
}
