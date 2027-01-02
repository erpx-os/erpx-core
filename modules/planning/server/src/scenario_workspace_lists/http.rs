//! Owner-local axum router for the Planning scenario workspace list reads.
//!
//! Transport facts only: an exact registered Host/Holding target, one bounded
//! Company header and an optional bounded branch query. The owner reader owns
//! the SQL, the projection and the scope. No TypeScript fallback and no caller
//! SQL crosses this port.

use super::application;
use super::domain::{
    KIND_EXECUTIVE_METRIC, KIND_EXECUTIVE_RECOMMENDATION, KIND_EXECUTIVE_SHORTAGE, LaneScope,
};
use super::postgres::PgLaneRead;
use crate::public::read_source;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode,
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const PLAN_BODY_LIMIT: usize = 8 * 1024;

fn within_plan_body_limit(body: &[u8]) -> bool {
    std::str::from_utf8(body).is_ok_and(|text| text.chars().count() <= PLAN_BODY_LIMIT)
}
const MAX_PLAN_VALUES: usize = 64;

/// Exact registered Holding target. Duplicate host/slug pairs are rejected.
pub struct LaneTarget {
    pub host: String,
    pub holding_slug: String,
}

struct LaneState {
    /// One reader per registered (host, holding_slug). `router_for_holdings`
    /// gives each Holding its own DatabasePool; `router_with_reader` shares a
    /// single injected reader for tests and single-pool deployments.
    readers: BTreeMap<(String, String), Arc<dyn application::LaneRead>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "PLANNING_LANE36_REQUEST_INVALID",
        "Use one unambiguous Planning scoped read.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "PLANNING_LANE36_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn plan_invalid() -> BusinessError {
    BusinessError::invalid(
        "PLANNING_READ_PLAN_INVALID",
        "Use one registered Planning owner read plan.",
    )
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

/// Read one optional bounded query value. Values are already restricted to the
/// safe identifier alphabet, so no percent-decoding is required or admitted.
fn query_value(query: Option<&str>, key: &str) -> Result<Option<String>, BusinessError> {
    let Some(query) = query else {
        return Ok(None);
    };
    let mut found: Option<String> = None;
    for pair in query.split('&') {
        let Some((name, value)) = pair.split_once('=') else {
            return Err(invalid());
        };
        if name != key {
            continue;
        }
        if found.is_some() || !super::domain::valid_scope(value) {
            return Err(invalid());
        }
        found = Some(value.to_owned());
    }
    Ok(found)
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

fn bounded(body: serde_json::Value) -> Response {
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

impl LaneState {
    /// Exact handler used by both the axum route and the owner tests.
    pub async fn read(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        kind: &str,
        query: Option<&str>,
    ) -> Response {
        match self.read_inner(headers, holding_slug, kind, query).await {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    pub async fn read_plan(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        body: &[u8],
    ) -> Response {
        match self.plan_inner(headers, holding_slug, body).await {
            Ok(value) => bounded(value),
            Err(error) => error_response(error),
        }
    }

    async fn plan_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        body: &[u8],
    ) -> Result<serde_json::Value, BusinessError> {
        let host = unique_header(headers, header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let reader = self
            .readers
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        if !within_plan_body_limit(body) {
            return Err(plan_invalid());
        }
        let parsed: serde_json::Value = serde_json::from_slice(body).map_err(|_| plan_invalid())?;
        let object = parsed.as_object().ok_or_else(plan_invalid)?;
        if object.len() != 2 {
            return Err(plan_invalid());
        }
        let kind = object
            .get("kind")
            .and_then(Value::as_str)
            .filter(|kind| kind.chars().count() <= 160)
            .ok_or_else(plan_invalid)?;
        let values = object
            .get("values")
            .and_then(Value::as_array)
            .filter(|values| values.len() <= MAX_PLAN_VALUES)
            .ok_or_else(plan_invalid)?;
        let plan = read_source::plan(kind).ok_or_else(plan_invalid)?;
        if values.len() != read_source::placeholder_count(plan.sql) {
            return Err(plan_invalid());
        }
        for value in values {
            match value {
                Value::Null => {}
                Value::String(text) if text.chars().count() <= 4096 => {}
                Value::Number(number) if number.is_i64() || number.is_u64() => {}
                Value::Bool(_) => {}
                _ => return Err(plan_invalid()),
            }
        }
        let executed = application::handle_plan(
            reader.as_ref(),
            application::LanePlanRequest {
                host,
                holding_slug,
                headers,
                kind,
                sql: plan.sql,
                values,
            },
        )
        .await?;
        let mut data = serde_json::json!({
            "kind": kind,
            "statements": [{"sql": plan.sql, "values": values}],
        });
        if let (Some(object), Some(target)) = (executed.as_object(), data.as_object_mut()) {
            for (key, value) in object {
                target.insert(key.clone(), value.clone());
            }
        }
        Ok(serde_json::json!({"data": data}))
    }

    async fn read_inner(
        &self,
        headers: &HeaderMap,
        holding_slug: &str,
        kind: &str,
        query: Option<&str>,
    ) -> Result<serde_json::Value, BusinessError> {
        let host = unique_header(headers, header::HOST)?
            .filter(|host| !host.is_empty())
            .ok_or_else(missing)?;
        let reader = self
            .readers
            .get(&(host.to_owned(), holding_slug.to_owned()))
            .ok_or_else(missing)?;
        let company = unique_header(headers, CONTEXT_COMPANY)?
            .filter(|value| super::domain::valid_id(value))
            .ok_or_else(invalid)?;
        let branch = query_value(query, "branch")?;
        let id = query_value(query, "id")?;
        let comparison = query_value(query, "comparisonScenarioId")?;
        let specification = query_value(query, "specificationId")?;
        let from = query_value(query, "from")?;
        let to = query_value(query, "to")?;
        let eligibility = query_value(query, "eligibility")?;
        let metric = query_value(query, "metric")?;
        let shape = query_value(query, "shape")?;
        let enforced = query_value(query, "enforced")?;
        let department = query_value(query, "department")?;
        let assignment = query_value(query, "assignment")?;
        let user_id = query_value(query, "userId")?;
        let role = query_value(query, "role")?;
        // Reject unrelated query keys so a caller cannot smuggle a predicate.
        if let Some(query) = query {
            for pair in query.split('&') {
                let name = pair.split_once('=').map(|(name, _)| name).unwrap_or(pair);
                if !matches!(
                    name,
                    "branch"
                        | "id"
                        | "comparisonScenarioId"
                        | "specificationId"
                        | "from"
                        | "to"
                        | "eligibility"
                        | "metric"
                        | "shape"
                        | "enforced"
                        | "department"
                        | "assignment"
                        | "userId"
                        | "role"
                ) {
                    return Err(invalid());
                }
            }
        }
        let scope = if kind == KIND_EXECUTIVE_METRIC {
            let enforced = match enforced.as_deref() {
                None | Some("false") => false,
                Some("true") => true,
                Some(_) => return Err(invalid()),
            };
            LaneScope::new_executive_metric(
                kind,
                company,
                branch.as_deref(),
                metric.as_deref(),
                shape.as_deref(),
                enforced,
                department.as_deref(),
                assignment.as_deref(),
                user_id.as_deref(),
                role.as_deref(),
                from.as_deref(),
                to.as_deref(),
            )?
        } else if matches!(
            kind,
            KIND_EXECUTIVE_SHORTAGE | KIND_EXECUTIVE_RECOMMENDATION
        ) {
            LaneScope::new_executive(
                kind,
                company,
                branch.as_deref(),
                id.as_deref(),
                from.as_deref(),
                to.as_deref(),
                eligibility.as_deref(),
            )?
        } else {
            LaneScope::new(
                kind,
                company,
                branch.as_deref(),
                id.as_deref(),
                comparison.as_deref(),
                specification.as_deref(),
            )?
        };
        application::handle(reader.as_ref(), scope).await
    }
}

/// Insert one reader per exact registered Holding target. Duplicate host/slug
/// pairs and empty configurations are rejected before any state is built.
fn state_with_readers(
    targets: Vec<(LaneTarget, Arc<dyn application::LaneRead>)>,
) -> Result<LaneState, BusinessError> {
    let mut readers = BTreeMap::new();
    for (target, reader) in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || readers
                .insert((target.host, target.holding_slug), reader)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if readers.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(LaneState { readers })
}

fn new_router(state: LaneState) -> Router {
    Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/planning/lane-36/{kind}",
            get(current),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/planning/read-plan",
            post(plan),
        )
        .with_state(Arc::new(state))
}

/// Build the native read router with one injected reader shared by every
/// target. Retained for tests and single-pool deployments.
pub fn router_with_reader(
    reader: Arc<dyn application::LaneRead>,
    targets: Vec<LaneTarget>,
) -> Result<Router, BusinessError> {
    let state = state_with_readers(
        targets
            .into_iter()
            .map(|target| (target, reader.clone()))
            .collect(),
    )?;
    Ok(new_router(state))
}

/// Build the native read router with a single pool shared by all targets.
pub fn router(pool: DatabasePool, targets: Vec<LaneTarget>) -> Result<Router, BusinessError> {
    router_with_reader(Arc::new(PgLaneRead::new(pool)), targets)
}

/// Build the native read router with one distinct `PgLaneRead`, and therefore
/// one distinct `DatabasePool`, per registered Holding. Composition pairs each
/// entry of `config.holdings` with its own pool; no cross-Holding pool reuse is
/// possible because the map is keyed by `(host, holding_slug)`.
pub fn router_for_holdings(
    targets: Vec<(LaneTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let state = state_with_readers(
        targets
            .into_iter()
            .map(|(target, pool)| {
                (
                    target,
                    Arc::new(PgLaneRead::new(pool)) as Arc<dyn application::LaneRead>,
                )
            })
            .collect(),
    )?;
    Ok(new_router(state))
}

async fn current(
    State(state): State<Arc<LaneState>>,
    Path((slug, kind)): Path<(String, String)>,
    request: Request,
) -> Response {
    state
        .read(request.headers(), &slug, &kind, request.uri().query())
        .await
}

async fn plan(
    State(state): State<Arc<LaneState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    if request.uri().query().is_some() {
        return error_response(plan_invalid());
    }
    let (parts, body) = request.into_parts();
    let bytes = match to_bytes(body, PLAN_BODY_LIMIT * 4).await {
        Ok(bytes) => bytes,
        Err(_) => return error_response(plan_invalid()),
    };
    state.read_plan(&parts.headers, &slug, &bytes).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::BusinessError as Error;
    use serde_json::json;

    struct Fake {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl Fake {
        fn new() -> Self {
            Self {
                seen: Arc::new(std::sync::Mutex::new(Vec::new())),
            }
        }
    }

    impl application::LaneRead for Fake {
        fn read<'a>(
            &'a self,
            scope: &'a LaneScope,
        ) -> application::LaneReadFuture<'a, crate::scenario_workspace_lists::domain::LaneData> {
            let scope = scope.clone();
            Box::pin(async move {
                Ok(crate::scenario_workspace_lists::domain::LaneData::List(vec![json!({
                    "kind": scope.kind,
                    "companyId": scope.company_id,
                    "branchId": scope.branch,
                })]))
            })
        }

        fn execute_plan<'a>(
            &'a self,
            request: application::LanePlanRequest<'a>,
        ) -> application::LaneReadFuture<'a, Value> {
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.kind,
                request.sql,
                serde_json::to_string(request.values).unwrap()
            ));
            let sql = request.sql.to_owned();
            Box::pin(async move {
                if sql.starts_with("UPDATE") {
                    Ok(json!({"affected": 1}))
                } else if sql.starts_with("SELECT") || sql.starts_with("WITH") {
                    Ok(json!({"rows": [{"id": "plan-row"}]}))
                } else {
                    Ok(json!({"value": true}))
                }
            })
        }
    }

    fn state() -> LaneState {
        fake_state().0
    }

    fn fake_state() -> (LaneState, Arc<std::sync::Mutex<Vec<String>>>) {
        let fake = Fake::new();
        let seen = fake.seen.clone();
        (
            state_with_readers(vec![(
                LaneTarget {
                    host: "acme.example.com".to_owned(),
                    holding_slug: "acme".to_owned(),
                },
                Arc::new(fake) as Arc<dyn application::LaneRead>,
            )])
            .unwrap(),
            seen,
        )
    }

    fn headers(company: &str) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(header::HOST, HeaderValue::from_static("acme.example.com"));
        headers.insert(CONTEXT_COMPANY, HeaderValue::from_str(company).unwrap());
        headers
    }

    #[tokio::test]
    async fn exact_target_and_company_are_required() {
        let state = state();
        let response = state
            .read(&headers("company-1"), "acme", "recommendations", None)
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get(header::CACHE_CONTROL).unwrap(),
            "private, no-store"
        );
        let wrong_host = state
            .read(&headers("company-1"), "other", "recommendations", None)
            .await;
        assert_eq!(wrong_host.status(), StatusCode::NOT_FOUND);
        let mut without_company = headers("company-1");
        without_company.remove(CONTEXT_COMPANY);
        let response = state
            .read(&without_company, "acme", "recommendations", None)
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[tokio::test]
    async fn plan_route_resolves_only_registered_kinds_and_exact_bind_counts() {
        let state = state();
        let body = br#"{"kind":"resources.guard-resource-version","values":["resource","company-1","branch-1",2]}"#;
        let response = state.read_plan(&headers("company-1"), "acme", body).await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = erpx_platform_runtime_server::public::http_support::body::to_bytes(
            response.into_body(),
            4096,
        )
        .await
        .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let statement = &value["data"]["statements"][0];
        assert_eq!(
            statement["sql"],
            "EXISTS(SELECT 1 FROM production_resources WHERE id=? AND company_id=? AND branch_id=? AND version=?)"
        );
        assert_eq!(statement["values"].as_array().unwrap().len(), 4);
        assert_eq!(value["data"]["kind"], "resources.guard-resource-version");
        assert_eq!(value["data"]["value"], true);

        let wrong_count =
            br#"{"kind":"resources.guard-resource-version","values":["resource","company-1"]}"#;
        assert_eq!(
            state
                .read_plan(&headers("company-1"), "acme", wrong_count)
                .await
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        let unknown = br#"{"kind":"bogus.read","values":[]}"#;
        assert_eq!(
            state
                .read_plan(&headers("company-1"), "acme", unknown)
                .await
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        let wrong_target =
            br#"{"kind":"resources.guard-resource-version","values":["r","c","b",1]}"#;
        assert_eq!(
            state
                .read_plan(&headers("company-1"), "other", wrong_target)
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
        let guard = br#"{"kind":"attachments.planning-scenario-version-guard","values":["scenario-1","company-1",2]}"#;
        let response = state.read_plan(&headers("company-1"), "acme", guard).await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = erpx_platform_runtime_server::public::http_support::body::to_bytes(
            response.into_body(),
            4096,
        )
        .await
        .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(
            value["data"]["statements"][0]["sql"],
            "EXISTS(SELECT 1 FROM planning_scenarios WHERE id=? AND company_id=? AND version=?)"
        );
        assert_eq!(value["data"]["value"], true);
        let package = br#"{"kind":"package.obligations","values":["company-1",true]}"#;
        let response = state
            .read_plan(&headers("company-1"), "acme", package)
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = erpx_platform_runtime_server::public::http_support::body::to_bytes(
            response.into_body(),
            8192,
        )
        .await
        .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["data"]["statements"][0]["values"][1], true);
        assert_eq!(value["data"]["rows"][0]["id"], "plan-row");
        let step =
            br#"{"kind":"attachments.planning-scenario-version-step","values":["now-1","scenario-1","company-1",2]}"#;
        let response = state.read_plan(&headers("company-1"), "acme", step).await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = erpx_platform_runtime_server::public::http_support::body::to_bytes(
            response.into_body(),
            8192,
        )
        .await
        .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["data"]["affected"], 1);
    }

    #[tokio::test]
    async fn plan_route_executes_with_full_payload_through_the_reader() {
        let (state, seen) = fake_state();
        let body = br#"{"kind":"resources.guard-resource-version","values":["resource-1","company-1","branch-1",2]}"#;
        let response = state.read_plan(&headers("company-1"), "acme", body).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            [
                "acme.example.com|acme|resources.guard-resource-version|EXISTS(SELECT 1 FROM production_resources WHERE id=? AND company_id=? AND branch_id=? AND version=?)|[\"resource-1\",\"company-1\",\"branch-1\",2]"
            ]
        );
    }

    #[tokio::test]
    async fn plan_execution_never_precedes_target_or_kind_checks() {
        let (state, seen) = fake_state();
        let valid = br#"{"kind":"resources.guard-resource-version","values":["r","c","b",1]}"#;
        assert_eq!(
            state
                .read_plan(&headers("company-1"), "other", valid)
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
        assert!(seen.lock().unwrap().is_empty());
        let unknown = br#"{"kind":"bogus.read","values":[]}"#;
        assert_eq!(
            state
                .read_plan(&headers("company-1"), "acme", unknown)
                .await
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert!(seen.lock().unwrap().is_empty());
        let wrong_count = br#"{"kind":"resources.guard-resource-version","values":["r","c"]}"#;
        assert_eq!(
            state
                .read_plan(&headers("company-1"), "acme", wrong_count)
                .await
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert!(seen.lock().unwrap().is_empty());
        let composite =
            br#"{"kind":"resources.guard-resource-version","values":[{"x":1},"c","b",1]}"#;
        assert_eq!(
            state
                .read_plan(&headers("company-1"), "acme", composite)
                .await
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn plan_execute_default_fails_closed_without_a_mounted_reader() {
        let state = state_with_readers(vec![(
            LaneTarget {
                host: "acme.example.com".to_owned(),
                holding_slug: "acme".to_owned(),
            },
            Arc::new(Marked("acme-pool")) as Arc<dyn application::LaneRead>,
        )])
        .unwrap();
        let body = br#"{"kind":"resources.guard-resource-version","values":["r","c","b",1]}"#;
        let response = state.read_plan(&headers("company-1"), "acme", body).await;
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let bytes = erpx_platform_runtime_server::public::http_support::body::to_bytes(
            response.into_body(),
            4096,
        )
        .await
        .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(value["error"]["code"], "PLANNING_LANE36_PLAN_UNAVAILABLE");
    }

    #[tokio::test]
    async fn executive_reads_require_id_window_and_closed_eligibility() {
        let state = state();
        let shortage = state
            .read(
                &headers("company-1"),
                "acme",
                KIND_EXECUTIVE_SHORTAGE,
                Some("id=scenario-1&from=2026-01-01&to=2026-12-31"),
            )
            .await;
        assert_eq!(shortage.status(), StatusCode::OK);
        let proposed = state
            .read(
                &headers("company-1"),
                "acme",
                KIND_EXECUTIVE_RECOMMENDATION,
                Some("id=recommendation-1&from=2026-01-01&to=2026-12-31&eligibility=proposed"),
            )
            .await;
        assert_eq!(proposed.status(), StatusCode::OK);
        for (kind, query) in [
            (
                KIND_EXECUTIVE_RECOMMENDATION,
                "id=recommendation-1&from=2026-01-01&to=2026-12-31",
            ),
            (
                KIND_EXECUTIVE_RECOMMENDATION,
                "id=recommendation-1&from=2026-01-01&to=2026-12-31&eligibility=approved",
            ),
            (
                KIND_EXECUTIVE_SHORTAGE,
                "id=scenario-1&from=2026-01-01&to=2026-12-31&eligibility=capacity",
            ),
            (KIND_EXECUTIVE_SHORTAGE, "id=scenario-1&from=2026-01-01"),
            (
                KIND_EXECUTIVE_SHORTAGE,
                "id=scenario-1&from=2026-01-01&to=2026/12/31",
            ),
        ] {
            let response = state
                .read(&headers("company-1"), "acme", kind, Some(query))
                .await;
            assert_eq!(
                response.status(),
                StatusCode::UNPROCESSABLE_ENTITY,
                "{query}"
            );
        }
    }

    #[tokio::test]
    async fn rejects_unknown_kind_and_unbounded_branch() {
        let state = state();
        let response = state
            .read(&headers("company-1"), "acme", "executive-bogus", None)
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        // Unknown kinds fail closed; the resources/calendar scoped lists are
        // closed scenario workspace list kinds served by this route.
        for kind in ["resources", "calendar"] {
            let response = state.read(&headers("company-1"), "acme", kind, None).await;
            assert_eq!(response.status(), StatusCode::OK, "{kind}");
        }
        let response = state
            .read(&headers("company-1"), "acme", "warehouses", None)
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let response = state
            .read(
                &headers("company-1"),
                "acme",
                "recommendations",
                Some("branch=x/y"),
            )
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let response = state
            .read(
                &headers("company-1"),
                "acme",
                "recommendations",
                Some("branch=b1&company_id=other"),
            )
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[tokio::test]
    async fn row_reads_require_closed_identity_query() {
        let state = state();
        assert_eq!(
            state
                .read(
                    &headers("company-1"),
                    "acme",
                    "scenario",
                    Some("id=s1&branch=b1"),
                )
                .await
                .status(),
            StatusCode::OK
        );
        assert_eq!(
            state
                .read(&headers("company-1"), "acme", "scenario", None)
                .await
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
        assert_eq!(
            state
                .read(
                    &headers("company-1"),
                    "acme",
                    "comparison",
                    Some("comparisonScenarioId=other&specificationId=spec&branch=b1"),
                )
                .await
                .status(),
            StatusCode::OK
        );
        assert_eq!(
            state
                .read(
                    &headers("company-1"),
                    "acme",
                    "scenario",
                    Some("id=s1&where=x"),
                )
                .await
                .status(),
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }

    #[tokio::test]
    async fn duplicate_or_empty_targets_are_rejected() {
        // Configuration validation is covered through the shared builder below.
        let duplicate = vec![
            LaneTarget {
                host: "acme.example.com".into(),
                holding_slug: "acme".into(),
            },
            LaneTarget {
                host: "acme.example.com".into(),
                holding_slug: "acme".into(),
            },
        ];
        assert!(validate_targets(&duplicate).is_err());
        assert!(validate_targets(&[]).is_err());
        let valid = vec![LaneTarget {
            host: "acme.example.com".into(),
            holding_slug: "acme".into(),
        }];
        assert!(validate_targets(&valid).is_ok());
    }

    /// Exercises the real target-validation path through injected readers.
    fn validate_targets(targets: &[LaneTarget]) -> Result<(), Error> {
        state_with_readers(
            targets
                .iter()
                .map(|target| {
                    (
                        LaneTarget {
                            host: target.host.clone(),
                            holding_slug: target.holding_slug.clone(),
                        },
                        Arc::new(Fake::new()) as Arc<dyn application::LaneRead>,
                    )
                })
                .collect(),
        )
        .map(|_| ())
    }

    /// Distinct injected readers stand in for distinct per-Holding pools:
    /// `router_for_holdings` builds one `PgLaneRead` per entry through the same
    /// state map and the same lookup used by this test.
    struct Marked(&'static str);

    impl application::LaneRead for Marked {
        fn read<'a>(
            &'a self,
            _scope: &'a LaneScope,
        ) -> application::LaneReadFuture<'a, crate::scenario_workspace_lists::domain::LaneData> {
            let marker = self.0;
            Box::pin(async move {
                Ok(crate::scenario_workspace_lists::domain::LaneData::List(vec![json!({
                    "reader": marker,
                })]))
            })
        }
    }

    async fn injected_marker(state: &LaneState, headers: &HeaderMap, slug: &str) -> String {
        let response = state.read(headers, slug, "recommendations", None).await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = erpx_platform_runtime_server::public::http_support::body::to_bytes(
            response.into_body(),
            usize::MAX,
        )
        .await
        .unwrap();
        let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        value["data"][0]["reader"].as_str().unwrap().to_owned()
    }

    #[tokio::test]
    async fn two_holdings_route_to_two_distinct_readers() {
        let state = state_with_readers(vec![
            (
                LaneTarget {
                    host: "acme.example.com".to_owned(),
                    holding_slug: "acme".to_owned(),
                },
                Arc::new(Marked("acme-pool")) as Arc<dyn application::LaneRead>,
            ),
            (
                LaneTarget {
                    host: "north.example.com".to_owned(),
                    holding_slug: "north".to_owned(),
                },
                Arc::new(Marked("north-pool")) as Arc<dyn application::LaneRead>,
            ),
        ])
        .unwrap();
        assert_eq!(state.readers.len(), 2);

        let acme = headers("company-1");
        let mut north = headers("company-1");
        north.insert(header::HOST, HeaderValue::from_static("north.example.com"));
        assert_eq!(injected_marker(&state, &acme, "acme").await, "acme-pool");
        assert_eq!(injected_marker(&state, &north, "north").await, "north-pool");
        // A crossed host/slug pair must not fall back to the other Holding's pool.
        assert_eq!(
            state
                .read(&north, "acme", "recommendations", None)
                .await
                .status(),
            StatusCode::NOT_FOUND
        );
    }

    #[tokio::test]
    async fn executive_metric_open_and_enforced_arms_are_required() {
        let state = state();
        let open = state
            .read(
                &headers("company-1"),
                "acme",
                "executive-metric",
                Some(
                    "metric=planning-shortage-scenarios&shape=month&from=2026-01-01&to=2026-12-31",
                ),
            )
            .await;
        assert_eq!(open.status(), StatusCode::OK);

        // Enforced arm without its actor binds is refused by the domain.
        let refused = state
            .read(
                &headers("company-1"),
                "acme",
                "executive-metric",
                Some(
                    "metric=planning-shortage-scenarios&shape=month&enforced=true&from=2026-01-01&to=2026-12-31",
                ),
            )
            .await;
        assert_eq!(refused.status(), StatusCode::UNPROCESSABLE_ENTITY);

        let enforced = state
            .read(
                &headers("company-1"),
                "acme",
                "executive-metric",
                Some(
                    "metric=proposed-planning-recommendations&shape=branch&enforced=true&assignment=assignment-1&userId=user-1&role=records.write&from=2026-01-01&to=2026-12-31",
                ),
            )
            .await;
        assert_eq!(enforced.status(), StatusCode::OK);

        // Open arm refuses smuggled enforced binds; bogus selector values fail.
        for query in [
            "metric=planning-shortage-scenarios&shape=month&department=dept-1&from=2026-01-01&to=2026-12-31",
            "metric=planning-shortage-scenarios&shape=month&enforced=yes&from=2026-01-01&to=2026-12-31",
            "metric=bogus&shape=month&from=2026-01-01&to=2026-12-31",
            "metric=planning-shortage-scenarios&shape=yearly&from=2026-01-01&to=2026-12-31",
            "shape=month&from=2026-01-01&to=2026-12-31",
        ] {
            let response = state
                .read(
                    &headers("company-1"),
                    "acme",
                    "executive-metric",
                    Some(query),
                )
                .await;
            assert_eq!(
                response.status(),
                StatusCode::UNPROCESSABLE_ENTITY,
                "query: {query}"
            );
        }
    }

    #[tokio::test]
    async fn plan_values_count_unicode_scalars() {
        let state = state();
        let at_limit = serde_json::json!({
            "kind": "resources.guard-resource-version",
            "values": ["resource", "ก".repeat(4096), "branch-1", 2],
        })
        .to_string();
        let response = state
            .read_plan(&headers("company-1"), "acme", at_limit.as_bytes())
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        let over_limit = serde_json::json!({
            "kind": "resources.guard-resource-version",
            "values": ["resource", "ก".repeat(4097), "branch-1", 2],
        })
        .to_string();
        let response = state
            .read_plan(&headers("company-1"), "acme", over_limit.as_bytes())
            .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    }

    #[test]
    fn plan_body_limit_counts_unicode_scalars_not_bytes() {
        let at_limit = "ก".repeat(PLAN_BODY_LIMIT);
        assert!(at_limit.len() > PLAN_BODY_LIMIT);
        assert!(within_plan_body_limit(at_limit.as_bytes()));
        assert!(!within_plan_body_limit(
            "ก".repeat(PLAN_BODY_LIMIT + 1).as_bytes()
        ));
        assert!(!within_plan_body_limit(&[0xff, 0xfe]));
    }

    #[test]
    fn state_trait_is_object_safe() {
        fn assert_object_safe(_: &dyn application::LaneRead) {}
        assert_object_safe(&Fake::new());
        fn assert_future(_: application::LaneReadFuture<'_, ()>) {}
        let _ = assert_future;
    }
}
