//! Owner-local HTTP ingress for the native Work reports read.
//!
//! Transport facts only: registered Host/Holding target, exact origin,
//! query validation and JSON/CSV rendering, mirroring the retained
//! `work/reports/route.ts`. The Account session, current work authority
//! (`requireWorkContext`), owner candidate/flow/people/audit facts and
//! the native PostgreSQL projection totals/page stay composition
//! responsibilities supplied through the backend trait — exactly the
//! port shape of the TS adapter `work-reports.ts`.
use crate::adapters::work_intake_review_http::query_param;
use crate::domain::navigation_wire::canonical_envelope;
use crate::domain::work_reports::{
    ReportQuery, build_row, candidate_passes, lookup_maps, merge_audit, page_routes,
    parse_report_query, report_options, resolve_period, work_report_csv,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State, StatusCode,
    body::Body, get, header,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

pub type WorkReportsHttpFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

pub struct WorkReportsHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
}

/// Authorized actor facts (`requireWorkContext` parity).
#[derive(Clone, Debug)]
pub struct WorkReportsActorContext {
    pub company_id: String,
}

/// The policy-scoped projection handed to the native report read,
/// mirroring `{mode, scoped, start, end, page}` in the retained adapter.
#[derive(Clone, Debug)]
pub struct WorkReportsProjection {
    pub mode: String,
    /// `JSON.stringify(rows)` of the authorized assembled rows.
    pub scoped: String,
    pub start: i64,
    pub end: i64,
    pub page: i64,
}

/// Native projection counts; `None` renders zeroes, as retained.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WorkReportsCounts {
    pub total: i64,
    pub open: i64,
    pub drafts: i64,
    pub unknown: i64,
    pub blocked: i64,
    pub units: f64,
}

/// Composition owns the Account session, current work role, owner facts
/// and the native report projection read.
pub trait WorkReportsBackend: Send + Sync {
    fn actor_context<'a>(
        &'a self,
        request: WorkReportsHttpRequest<'a>,
    ) -> WorkReportsHttpFuture<'a, WorkReportsActorContext>;
    fn candidates<'a>(
        &'a self,
        request: WorkReportsHttpRequest<'a>,
        context: &'a WorkReportsActorContext,
    ) -> WorkReportsHttpFuture<'a, Vec<Value>>;
    fn access<'a>(
        &'a self,
        request: WorkReportsHttpRequest<'a>,
        context: &'a WorkReportsActorContext,
        flow_kind: &'a str,
        id: &'a str,
    ) -> WorkReportsHttpFuture<'a, ()>;
    fn flow<'a>(
        &'a self,
        request: WorkReportsHttpRequest<'a>,
        context: &'a WorkReportsActorContext,
        flow_kind: &'a str,
        id: &'a str,
    ) -> WorkReportsHttpFuture<'a, Value>;
    fn people<'a>(
        &'a self,
        request: WorkReportsHttpRequest<'a>,
        context: &'a WorkReportsActorContext,
    ) -> WorkReportsHttpFuture<'a, Vec<Value>>;
    fn nodes<'a>(
        &'a self,
        request: WorkReportsHttpRequest<'a>,
        context: &'a WorkReportsActorContext,
    ) -> WorkReportsHttpFuture<'a, Vec<Value>>;
    fn decisions<'a>(
        &'a self,
        request: WorkReportsHttpRequest<'a>,
        context: &'a WorkReportsActorContext,
        ids_json: &'a str,
    ) -> WorkReportsHttpFuture<'a, Vec<Value>>;
    fn events<'a>(
        &'a self,
        request: WorkReportsHttpRequest<'a>,
        context: &'a WorkReportsActorContext,
        ids_json: &'a str,
    ) -> WorkReportsHttpFuture<'a, Vec<Value>>;
    fn saved_routes<'a>(
        &'a self,
        request: WorkReportsHttpRequest<'a>,
        context: &'a WorkReportsActorContext,
        ids_json: &'a str,
    ) -> WorkReportsHttpFuture<'a, Vec<Value>>;
    fn counts<'a>(
        &'a self,
        request: WorkReportsHttpRequest<'a>,
        context: &'a WorkReportsActorContext,
        projection: &'a WorkReportsProjection,
    ) -> WorkReportsHttpFuture<'a, Option<WorkReportsCounts>>;
    fn money<'a>(
        &'a self,
        request: WorkReportsHttpRequest<'a>,
        context: &'a WorkReportsActorContext,
        projection: &'a WorkReportsProjection,
    ) -> WorkReportsHttpFuture<'a, Vec<(String, i64)>>;
    fn estimates<'a>(
        &'a self,
        request: WorkReportsHttpRequest<'a>,
        context: &'a WorkReportsActorContext,
        projection: &'a WorkReportsProjection,
    ) -> WorkReportsHttpFuture<'a, Vec<(String, i64)>>;
    fn stage_counts<'a>(
        &'a self,
        request: WorkReportsHttpRequest<'a>,
        context: &'a WorkReportsActorContext,
        projection: &'a WorkReportsProjection,
    ) -> WorkReportsHttpFuture<'a, Vec<Value>>;
    fn page<'a>(
        &'a self,
        request: WorkReportsHttpRequest<'a>,
        context: &'a WorkReportsActorContext,
        projection: &'a WorkReportsProjection,
    ) -> WorkReportsHttpFuture<'a, Vec<Value>>;
    fn all_rows<'a>(
        &'a self,
        request: WorkReportsHttpRequest<'a>,
        context: &'a WorkReportsActorContext,
        projection: &'a WorkReportsProjection,
    ) -> WorkReportsHttpFuture<'a, Vec<Value>>;
    fn now_millis(&self) -> i64;
}

pub struct WorkReportsHttpTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn WorkReportsBackend>,
}

pub struct WorkReportsHttpState {
    targets: BTreeMap<(String, String), WorkReportsHttpTarget>,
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
        HeaderValue::from_static("private, no-store"),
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

fn json_response(status: StatusCode, value: Value) -> Response {
    let mut response = (status, Json(value)).into_response();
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
    json_response(
        status,
        json!({"error": {"code": error.code, "message": error.message}}),
    )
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

/// Decoded query pairs in order, mirroring `Object.fromEntries(query)`.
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

impl WorkReportsHttpState {
    pub fn new(targets: Vec<WorkReportsHttpTarget>) -> Result<Self, BusinessError> {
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
    ) -> Result<&'a WorkReportsHttpTarget, BusinessError> {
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
        let parsed: ReportQuery = parse_report_query(&query_pairs(query))?;
        let export_all = query_param(query, "format").as_deref() == Some("csv");
        let target = self.target(headers, holding_slug)?;
        let request = || WorkReportsHttpRequest {
            host: &target.host,
            holding_slug: &target.holding_slug,
            headers,
        };
        let backend = &target.backend;
        let context = backend.actor_context(request()).await?;
        let now = backend.now_millis();
        let (from, to, start, end) = resolve_period(&parsed, now)?;
        let candidates = backend.candidates(request(), &context).await?;
        let people = backend.people(request(), &context).await?;
        let nodes = backend.nodes(request(), &context).await?;
        let (names, node_names) = lookup_maps(&people, &nodes);
        let mut rows: Vec<Value> = Vec::new();
        for candidate in &candidates {
            if !candidate_passes(&parsed, candidate) {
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
            match backend.access(request(), &context, kind, id).await {
                Ok(()) => {}
                Err(error)
                    if matches!(error.kind, FailureKind::Forbidden | FailureKind::NotFound) =>
                {
                    continue;
                }
                Err(error) => return Err(error),
            }
            let flow = backend.flow(request(), &context, kind, id).await?;
            let owner_id = flow
                .get("current")
                .and_then(|current| current.get("primary"))
                .and_then(|primary| primary.get("userId"))
                .and_then(Value::as_str);
            if !parsed.owner.is_empty() && owner_id != Some(&parsed.owner) {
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
        let decisions = backend.decisions(request(), &context, &ids_json).await?;
        let events = backend.events(request(), &context, &ids_json).await?;
        let saved_routes = backend.saved_routes(request(), &context, &ids_json).await?;
        merge_audit(&mut rows, &decisions, &events, &names, now);
        let projection = WorkReportsProjection {
            mode: parsed.mode.clone(),
            scoped: serde_json::to_string(&rows).unwrap_or_else(|_| "[]".into()),
            start,
            end,
            page: parsed.page,
        };
        let counts = backend.counts(request(), &context, &projection).await?;
        let money = backend.money(request(), &context, &projection).await?;
        let estimates = backend.estimates(request(), &context, &projection).await?;
        let stage_counts = backend
            .stage_counts(request(), &context, &projection)
            .await?;
        let page = backend.page(request(), &context, &projection).await?;
        let all_rows = if export_all {
            backend.all_rows(request(), &context, &projection).await?
        } else {
            Vec::new()
        };
        if export_all {
            let mut response =
                (StatusCode::OK, Body::from(work_report_csv(&all_rows))).into_response();
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/csv; charset=utf-8"),
            );
            response.headers_mut().insert(
                header::CONTENT_DISPOSITION,
                HeaderValue::from_static("attachment; filename=\"work-report.csv\""),
            );
            return Ok(secured(response));
        }
        let counts = counts.unwrap_or_default();
        let page_ids: Vec<String> = page
            .iter()
            .filter_map(|row| row.get("id").and_then(Value::as_str).map(str::to_owned))
            .collect();
        let estimates_map: serde_json::Map<String, Value> = estimates
            .into_iter()
            .map(|(currency, amount)| (currency, json!(amount)))
            .collect();
        let money_map: serde_json::Map<String, Value> = money
            .into_iter()
            .map(|(currency, amount)| (currency, json!(amount)))
            .collect();
        let page_value = json!({
            "query": {
                "from": from,
                "to": to,
                "type": parsed.kind,
                "status": parsed.status,
                "branch": parsed.branch,
                "department": parsed.department,
                "requester": parsed.requester,
                "owner": parsed.owner,
                "page": parsed.page,
                "mode": parsed.mode,
            },
            "total": counts.total,
            "open": counts.open,
            "drafts": counts.drafts,
            "unknownSubmissionDates": counts.unknown,
            "blocked": counts.blocked,
            "leaveUnits": counts.units,
            "estimates": estimates_map,
            "money": money_map,
            "stageCounts": stage_counts,
            "rows": page,
            "savedRoutes": page_routes(&page_ids, &saved_routes),
            "options": report_options(&rows),
        });
        Ok(json_response(
            StatusCode::OK,
            canonical_envelope(page_value),
        ))
    }
}

async fn read_handler(
    State(state): State<Arc<WorkReportsHttpState>>,
    Path(holding_slug): Path<String>,
    request: Request,
) -> Response {
    let query = request.uri().query().map(str::to_owned);
    state
        .read(request.headers(), &holding_slug, query.as_deref())
        .await
}

pub fn work_reports_router(targets: Vec<WorkReportsHttpTarget>) -> Result<Router, BusinessError> {
    let state = Arc::new(WorkReportsHttpState::new(targets)?);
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

    impl WorkReportsBackend for Fake {
        fn actor_context<'a>(
            &'a self,
            _: WorkReportsHttpRequest<'a>,
        ) -> WorkReportsHttpFuture<'a, WorkReportsActorContext> {
            Box::pin(async move {
                Ok(WorkReportsActorContext {
                    company_id: "c1".into(),
                })
            })
        }
        fn candidates<'a>(
            &'a self,
            _: WorkReportsHttpRequest<'a>,
            _: &'a WorkReportsActorContext,
        ) -> WorkReportsHttpFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(vec![candidate("e1"), candidate("hidden")]) })
        }
        fn access<'a>(
            &'a self,
            _: WorkReportsHttpRequest<'a>,
            _: &'a WorkReportsActorContext,
            _: &'a str,
            id: &'a str,
        ) -> WorkReportsHttpFuture<'a, ()> {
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
            _: WorkReportsHttpRequest<'a>,
            _: &'a WorkReportsActorContext,
            _: &'a str,
            _: &'a str,
        ) -> WorkReportsHttpFuture<'a, Value> {
            Box::pin(async move {
                Ok(json!({
                    "current": {"primary": {"userId": "u2", "name": "Boss"}, "teamName": "Team", "action": "Review"},
                    "blocker": null, "history": [],
                }))
            })
        }
        fn people<'a>(
            &'a self,
            _: WorkReportsHttpRequest<'a>,
            _: &'a WorkReportsActorContext,
        ) -> WorkReportsHttpFuture<'a, Vec<Value>> {
            Box::pin(async move {
                Ok(vec![
                    json!({"user_id": "u1", "legal_name": "Requester One"}),
                ])
            })
        }
        fn nodes<'a>(
            &'a self,
            _: WorkReportsHttpRequest<'a>,
            _: &'a WorkReportsActorContext,
        ) -> WorkReportsHttpFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn decisions<'a>(
            &'a self,
            _: WorkReportsHttpRequest<'a>,
            _: &'a WorkReportsActorContext,
            _: &'a str,
        ) -> WorkReportsHttpFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn events<'a>(
            &'a self,
            _: WorkReportsHttpRequest<'a>,
            _: &'a WorkReportsActorContext,
            _: &'a str,
        ) -> WorkReportsHttpFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn saved_routes<'a>(
            &'a self,
            _: WorkReportsHttpRequest<'a>,
            _: &'a WorkReportsActorContext,
            _: &'a str,
        ) -> WorkReportsHttpFuture<'a, Vec<Value>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn counts<'a>(
            &'a self,
            _: WorkReportsHttpRequest<'a>,
            _: &'a WorkReportsActorContext,
            _: &'a WorkReportsProjection,
        ) -> WorkReportsHttpFuture<'a, Option<WorkReportsCounts>> {
            Box::pin(async move {
                Ok(Some(WorkReportsCounts {
                    total: 1,
                    open: 1,
                    drafts: 0,
                    unknown: 1,
                    blocked: 0,
                    units: 0.0,
                }))
            })
        }
        fn money<'a>(
            &'a self,
            _: WorkReportsHttpRequest<'a>,
            _: &'a WorkReportsActorContext,
            _: &'a WorkReportsProjection,
        ) -> WorkReportsHttpFuture<'a, Vec<(String, i64)>> {
            Box::pin(async move { Ok(vec![("THB".into(), 500)]) })
        }
        fn estimates<'a>(
            &'a self,
            _: WorkReportsHttpRequest<'a>,
            _: &'a WorkReportsActorContext,
            _: &'a WorkReportsProjection,
        ) -> WorkReportsHttpFuture<'a, Vec<(String, i64)>> {
            Box::pin(async move { Ok(Vec::new()) })
        }
        fn stage_counts<'a>(
            &'a self,
            _: WorkReportsHttpRequest<'a>,
            _: &'a WorkReportsActorContext,
            _: &'a WorkReportsProjection,
        ) -> WorkReportsHttpFuture<'a, Vec<Value>> {
            Box::pin(
                async move { Ok(vec![json!({"stage": "Review", "count": 1, "oldest": null})]) },
            )
        }
        fn page<'a>(
            &'a self,
            _: WorkReportsHttpRequest<'a>,
            _: &'a WorkReportsActorContext,
            projection: &'a WorkReportsProjection,
        ) -> WorkReportsHttpFuture<'a, Vec<Value>> {
            Box::pin(async move {
                let rows: Vec<Value> = serde_json::from_str(&projection.scoped).unwrap_or_default();
                Ok(rows)
            })
        }
        fn all_rows<'a>(
            &'a self,
            _: WorkReportsHttpRequest<'a>,
            _: &'a WorkReportsActorContext,
            projection: &'a WorkReportsProjection,
        ) -> WorkReportsHttpFuture<'a, Vec<Value>> {
            Box::pin(async move {
                let rows: Vec<Value> = serde_json::from_str(&projection.scoped).unwrap_or_default();
                Ok(rows)
            })
        }
        fn now_millis(&self) -> i64 {
            0
        }
    }

    fn state() -> WorkReportsHttpState {
        WorkReportsHttpState::new(vec![WorkReportsHttpTarget {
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

    fn headers(origin: Option<&str>) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert("host", "holding.erpxbrowser.test:3102".parse().unwrap());
        if let Some(origin) = origin {
            headers.insert("origin", origin.parse().unwrap());
        }
        headers
    }

    #[test]
    fn json_read_skips_forbidden_candidates_and_hides_all_rows() {
        let response = block_on(state().read(
            &headers(Some("http://127.0.0.1:3102")),
            "acme",
            Some("type=expense"),
        ));
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = block_on(body_bytes(response));
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["data"]["total"], 1);
        assert_eq!(value["data"]["money"], json!({"THB": 500}));
        assert_eq!(value["data"]["rows"].as_array().unwrap().len(), 1);
        assert_eq!(value["data"]["rows"][0]["id"], "e1");
        assert!(value["data"].get("allRows").is_none());
        assert_eq!(value["data"]["options"]["statuses"], json!(["pending"]));
    }

    #[test]
    fn csv_read_returns_the_attachment_with_bom() {
        let response = block_on(state().read(
            &headers(Some("http://127.0.0.1:3102")),
            "acme",
            Some("format=csv"),
        ));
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
        assert!(
            text.contains("\"\"Type\"\",\"\"ID\"\"")
                || text.contains("Type,ID")
                || text.contains("\"Type\"")
        );
        assert!(text.contains("Taxi"));
    }

    #[test]
    fn invalid_query_and_reversed_dates_are_422() {
        let response = block_on(state().read(
            &headers(Some("http://127.0.0.1:3102")),
            "acme",
            Some("mode=bogus"),
        ));
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let response = block_on(state().read(
            &headers(Some("http://127.0.0.1:3102")),
            "acme",
            Some("from=2026-02-01&to=2026-01-01"),
        ));
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let bytes = block_on(body_bytes(response));
        let value: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["error"]["code"], "REPORT_DATES");
    }

    #[test]
    fn router_rejects_duplicate_targets() {
        let backend: Arc<dyn WorkReportsBackend> = Arc::new(Fake);
        let target = || WorkReportsHttpTarget {
            host: "holding.erpxbrowser.test:3102".into(),
            holding_slug: "acme".into(),
            origin: "http://127.0.0.1:3102".into(),
            backend: backend.clone(),
        };
        assert!(work_reports_router(vec![target()]).is_ok());
        assert!(work_reports_router(vec![target(), target()]).is_err());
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
}
