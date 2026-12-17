//! Native Assets read-plan axum ingress.
//!
//! Transport facts only: an exact registered Host/Holding target, browser
//! Origin, a closed owner read kind and a bounded caller scope. The scope is
//! planned by the owner against the frozen `ReadPlan` registry; no SQL is
//! accepted from the wire and no TypeScript fallback exists. The returned
//! statement is executed by the caller on its own unit, so caller filters and
//! the caller's single SQL snapshot stay inside the caller's transaction.
use crate::adapters::native_read::{ReadScope, bind};
use crate::public::native_read::{
    invalid, is_owner_guard, is_owner_lock, is_owner_predicate, is_owner_read,
    plan as registry_plan,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 8 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");

/// The owner-planned statement for one closed read kind.
pub type NativeReadPlanFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;

/// Scope facts the live caller already resolved from its WorkContext. Wire
/// names mirror the owner `ReadScope` bind fields in wire order.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeReadPlanScope {
    pub asset_id: Option<String>,
    pub company_id: Option<String>,
    /// `packageId === 'assets'`; bound as a PG boolean.
    pub is_base: Option<bool>,
    pub target_id: Option<String>,
    pub assignment_id: Option<String>,
    pub user_id: Option<String>,
    pub role: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub finance_asset_id: Option<String>,
    pub witness: Option<String>,
    /// Executive retirements range lower bound, epoch milliseconds.
    pub from_ms: Option<i64>,
    /// Executive retirements range upper bound (exclusive), epoch milliseconds.
    pub to_ms: Option<i64>,
    /// Optional assignment version; absent binds SQL `NULL`.
    pub assignment_version: Option<i64>,
    /// Optional role revision; absent binds SQL `NULL`.
    pub role_revision: Option<i64>,
    /// Optional work-context session id; absent binds SQL `NULL`.
    pub session_id: Option<String>,
    /// Optional identity version; absent binds SQL `NULL`.
    pub identity_version: Option<i64>,
    /// Optional emergency expiry, epoch milliseconds; absent binds SQL `NULL`.
    pub emergency_until: Option<i64>,
    /// Current work-context revision; required on authority variants.
    pub revision: Option<i64>,
    /// Optional HR appointment version; absent binds SQL `NULL`.
    pub hr_appointment_version: Option<i64>,
}

impl NativeReadPlanScope {
    pub(crate) fn as_scope(&self) -> ReadScope<'_> {
        ReadScope {
            asset_id: self.asset_id.as_deref(),
            company_id: self.company_id.as_deref(),
            is_base: self.is_base,
            target_id: self.target_id.as_deref(),
            assignment_id: self.assignment_id.as_deref(),
            user_id: self.user_id.as_deref(),
            role: self.role.as_deref(),
            branch_id: self.branch_id.as_deref(),
            department_id: self.department_id.as_deref(),
            finance_asset_id: self.finance_asset_id.as_deref(),
            witness: self.witness.as_deref(),
            from_ms: self.from_ms,
            to_ms: self.to_ms,
            assignment_version: self.assignment_version,
            role_revision: self.role_revision,
            session_id: self.session_id.as_deref(),
            identity_version: self.identity_version,
            emergency_until: self.emergency_until,
            revision: self.revision,
            hr_appointment_version: self.hr_appointment_version,
        }
    }
}

pub struct NativeReadPlanRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub scope: &'a NativeReadPlanScope,
}

/// Pure owner backend. Composition injects it; it plans one exact static
/// statement and never opens a connection, commits or locks.
pub trait NativeReadPlanBackend: Send + Sync {
    fn plan<'a>(&'a self, request: NativeReadPlanRequest<'a>) -> NativeReadPlanFuture<'a>;
}

pub type AssetsPlanExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;

pub struct AssetsPlanExecuteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub scope: &'a NativeReadPlanScope,
}

pub trait AssetsPlanExecutePort: Send + Sync {
    fn execute_plan<'a>(
        &'a self,
        request: AssetsPlanExecuteRequest<'a>,
    ) -> AssetsPlanExecuteFuture<'a>;
}

fn executes(kind: &str) -> bool {
    is_owner_read(kind) || is_owner_guard(kind) || is_owner_lock(kind)
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct PlanEnvelope {
    kind: String,
    #[serde(default)]
    scope: NativeReadPlanScope,
}

pub struct NativeReadPlanTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn NativeReadPlanBackend>,
}

struct AppState {
    targets: BTreeMap<(String, String), NativeReadPlanTarget>,
    plan_executor: Option<Arc<dyn AssetsPlanExecutePort>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the registered application origin.",
    )
}
fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "ASSETS_READ_ROUTE_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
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

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        let (host, port) = match rest.rsplit_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        !host.is_empty()
            && !host
                .bytes()
                .any(|b| matches!(b, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|p| {
                (1..=5).contains(&p.chars().count())
                    && p.bytes().all(|b| b.is_ascii_digit())
                    && p.parse::<u16>().is_ok_and(|v| v > 0)
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}

fn bounded_scope(scope: &NativeReadPlanScope) -> Result<(), BusinessError> {
    for value in [
        scope.asset_id.as_deref(),
        scope.company_id.as_deref(),
        scope.target_id.as_deref(),
        scope.assignment_id.as_deref(),
        scope.user_id.as_deref(),
        scope.role.as_deref(),
        scope.branch_id.as_deref(),
        scope.department_id.as_deref(),
        scope.finance_asset_id.as_deref(),
        scope.witness.as_deref(),
        scope.session_id.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if value.is_empty() || value.chars().count() > 200 {
            return Err(invalid());
        }
    }
    Ok(())
}

/// Plan a closed owner kind on the registry. The caller receives the exact
/// static SQL and its ordered binds; the owner never sees a live row. Route
/// handlers enforce whether the kind belongs to the read, guard or lock set.
pub fn plan(kind: &str, scope: &NativeReadPlanScope) -> Result<serde_json::Value, BusinessError> {
    bounded_scope(scope)?;
    let caller = registry_plan(kind)
        .map(|entry| entry.caller)
        .ok_or_else(invalid)?;
    let bound = bind(kind, &scope.as_scope())?;
    Ok(serde_json::json!({
        "kind": bound.kind,
        "caller": caller,
        "statement": {"sql": bound.sql, "values": bound.binds},
    }))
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

fn bounded_response(body: serde_json::Value) -> Response {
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

/// Build the exact Holding-target read-plan router. Every target must be a
/// distinct registered host/slug pair with a valid browser Origin.
pub fn native_assets_read_router(
    targets: Vec<NativeReadPlanTarget>,
) -> Result<Router, BusinessError> {
    native_assets_read_router_with_plan_executor(targets, None)
}

pub fn native_assets_read_router_with_plan_executor(
    targets: Vec<NativeReadPlanTarget>,
    plan_executor: Option<Arc<dyn AssetsPlanExecutePort>>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if configured.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/assets/read-plan",
            post(read_plan),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/assets/guard-plan",
            post(guard_plan),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/assets/lock-plan",
            post(lock_plan),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/assets/predicate-plan",
            post(predicate_plan),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
            plan_executor,
        })))
}

async fn read_plan(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    plan_route(state, slug, request, is_owner_read).await
}

async fn guard_plan(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    plan_route(state, slug, request, is_owner_guard).await
}

async fn lock_plan(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    plan_route(state, slug, request, is_owner_lock).await
}

async fn predicate_plan(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    plan_route(state, slug, request, is_owner_predicate).await
}

async fn plan_route(
    state: Arc<AppState>,
    slug: String,
    request: Request,
    admitted: fn(&str) -> bool,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let host = unique_header(&headers, header::HOST)?
            .filter(|v| !v.is_empty())
            .ok_or_else(missing)?
            .to_owned();
        let origin = unique_header(&headers, ORIGIN_HEADER)?.ok_or_else(forbidden)?;
        // fetch() forbids overriding Host, so native loopback POSTs arrive with a
        // loopback Host. Fall back to the validated Origin host; the exact Origin
        // check below still applies to the selected target.
        let target = state
            .targets
            .get(&(host, slug.clone()))
            .or_else(|| {
                origin
                    .strip_prefix("https://")
                    .map(|rest| match rest.rsplit_once(':') {
                        Some((h, _)) => h,
                        None => rest,
                    })
                    .and_then(|h| state.targets.get(&(h.to_owned(), slug.clone())))
            })
            .ok_or_else(missing)?;
        if origin != target.origin {
            return Err(forbidden());
        }
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let envelope: PlanEnvelope = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if envelope.kind.is_empty()
            || envelope.kind.chars().count() > 120
            || !admitted(&envelope.kind)
        {
            return Err(invalid());
        }
        if let Some(executor) = &state.plan_executor {
            if executes(&envelope.kind) {
                let mut planned = plan(&envelope.kind, &envelope.scope)?;
                let executed = executor
                    .execute_plan(AssetsPlanExecuteRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &headers,
                        kind: &envelope.kind,
                        scope: &envelope.scope,
                    })
                    .await?;
                if let serde_json::Value::Object(object) = &mut planned {
                    match executed {
                        serde_json::Value::Object(values) => object.extend(values),
                        other => {
                            object.insert("rows".to_owned(), other);
                        }
                    }
                }
                return Ok(planned);
            }
        }
        target
            .backend
            .plan(NativeReadPlanRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind: &envelope.kind,
                scope: &envelope.scope,
            })
            .await
    }
    .await;
    match result {
        Ok(data) => bounded_response(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::native_read as kinds;

    fn scope() -> NativeReadPlanScope {
        NativeReadPlanScope {
            asset_id: Some("asset-1".into()),
            company_id: Some("company-1".into()),
            is_base: Some(true),
            target_id: Some("target-1".into()),
            assignment_id: Some("assignment-1".into()),
            user_id: Some("user-1".into()),
            role: Some("owner".into()),
            branch_id: None,
            department_id: Some("department-1".into()),
            finance_asset_id: Some("finance-1".into()),
            witness: Some("witness-1".into()),
            from_ms: Some(1_704_067_200_000),
            to_ms: Some(1_735_689_600_000),
            assignment_version: Some(7),
            role_revision: Some(3),
            session_id: Some("session-1".into()),
            identity_version: Some(2),
            emergency_until: Some(9_999_999_999_999),
            revision: Some(5),
            hr_appointment_version: Some(11),
        }
    }

    #[test]
    fn every_registered_kind_plans_an_exact_static_statement() {
        for kind in kinds::kinds()
            .chain(kinds::guard_kinds())
            .chain(kinds::lock_kinds())
        {
            let value = plan(kind, &scope()).unwrap_or_else(|e| panic!("{kind}: {e:?}"));
            let statement = &value["statement"];
            let sql = statement["sql"].as_str().unwrap();
            assert_eq!(sql, kinds::plan(kind).unwrap().sql, "{kind}");
            let values = statement["values"].as_array().unwrap();
            assert_eq!(values.len(), sql.matches('?').count(), "{kind}");
        }
        assert!(!kinds::is_owner_read(kinds::LK_ATTACHMENT_READ));
        assert!(kinds::is_owner_lock(kinds::LK_ATTACHMENT_READ));
        assert!(!kinds::is_owner_read(kinds::GD_OWNER_SOURCE));
        assert!(kinds::is_owner_guard(kinds::GD_OWNER_SOURCE));
    }

    #[test]
    fn guard_and_lock_kinds_keep_their_retired_bytes() {
        let guard = plan(kinds::GD_FILE_AUTHORITY, &scope()).unwrap();
        assert!(guard["statement"]["sql"]
            .as_str()
            .unwrap()
            .starts_with("(SELECT EXISTS("));
        let lock = plan(kinds::LK_ASSIGNMENT, &scope()).unwrap();
        assert_eq!(
            lock["statement"]["values"],
            serde_json::json!(["assignment-1", "company-1"])
        );
        let lock = plan(kinds::LK_FINANCE_ASSET, &scope()).unwrap();
        assert_eq!(lock["statement"]["sql"], "LOCK TABLE finance_assets IN SHARE MODE");
        assert_eq!(lock["statement"]["values"], serde_json::json!([]));
    }

    #[test]
    fn obligation_binds_preserve_company_and_boolean_order() {
        let value = plan(kinds::RD_OBLIGATIONS_BASE, &scope()).unwrap();
        assert_eq!(
            value["statement"]["values"],
            serde_json::json!(["company-1", "true"])
        );
        let image = plan(kinds::RD_FS_ASSET_ATTACHMENT_IMAGE, &scope()).unwrap();
        assert_eq!(
            image["statement"]["values"],
            serde_json::json!(["asset-1", "company-1"])
        );
    }

    #[test]
    fn unknown_kind_and_invalid_scope_fail_closed() {
        assert_eq!(
            plan("bogus.read", &scope()).unwrap_err().code,
            "ASSETS_READ_PLAN_INVALID"
        );
        assert_eq!(
            plan(
                kinds::RD_FS_ASSET_ATTACHMENT_IMAGE,
                &NativeReadPlanScope::default()
            )
            .unwrap_err()
            .code,
            "ASSETS_READ_SCOPE_REQUIRED"
        );
        let long = NativeReadPlanScope {
            asset_id: Some("x".repeat(201)),
            ..scope()
        };
        assert_eq!(
            plan(kinds::RD_FS_ASSET_ATTACHMENT_IMAGE, &long)
                .unwrap_err()
                .code,
            "ASSETS_READ_PLAN_INVALID"
        );
    }

    #[test]
    fn scope_bound_counts_unicode_scalars() {
        let wide = NativeReadPlanScope {
            target_id: Some("é".repeat(200)),
            ..scope()
        };
        let value = plan(kinds::RD_RECORD_ASSET_SOURCE, &wide).unwrap();
        assert_eq!(
            value["statement"]["values"][0],
            serde_json::json!("é".repeat(200))
        );
        let over = NativeReadPlanScope {
            target_id: Some("é".repeat(201)),
            ..scope()
        };
        assert_eq!(
            plan(kinds::RD_RECORD_ASSET_SOURCE, &over).unwrap_err().code,
            "ASSETS_READ_PLAN_INVALID"
        );
    }

    #[test]
    fn route_configuration_requires_distinct_registered_targets() {
        struct Noop;
        impl NativeReadPlanBackend for Noop {
            fn plan<'a>(&'a self, request: NativeReadPlanRequest<'a>) -> NativeReadPlanFuture<'a> {
                let value = plan(request.kind, request.scope);
                Box::pin(async move { value })
            }
        }
        let target = || NativeReadPlanTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Noop),
        };
        assert!(native_assets_read_router(vec![target()]).is_ok());
        assert!(native_assets_read_router(vec![]).is_err());
        assert!(native_assets_read_router(vec![target(), target()]).is_err());
        assert!(valid_origin("https://acme.example.test:3443"));
        assert!(!valid_origin("http://acme.example.test"));
        assert!(valid_slug("acme-dev_1"));
        assert!(!valid_slug("Acme"));
    }

    struct ProbeBackend {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl NativeReadPlanBackend for ProbeBackend {
        fn plan<'a>(&'a self, request: NativeReadPlanRequest<'a>) -> NativeReadPlanFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(request.kind.to_owned());
                plan(request.kind, request.scope)
            })
        }
    }

    struct ProbeExecutor {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
        deny: bool,
    }

    impl AssetsPlanExecutePort for ProbeExecutor {
        fn execute_plan<'a>(
            &'a self,
            request: AssetsPlanExecuteRequest<'a>,
        ) -> AssetsPlanExecuteFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}|{}|{}",
                    request.host, request.holding_slug, request.kind
                ));
                if self.deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    ));
                }
                if is_owner_lock(request.kind) {
                    Ok(serde_json::json!({"affected": 0}))
                } else {
                    Ok(serde_json::json!({"rows": [{"id": "asset-1"}]}))
                }
            })
        }
    }

    fn scope_json() -> serde_json::Value {
        serde_json::json!({
            "assetId": "asset-1",
            "companyId": "company-1",
            "isBase": true,
            "targetId": "target-1",
            "assignmentId": "assignment-1",
            "userId": "user-1",
            "role": "owner",
            "departmentId": "department-1",
            "financeAssetId": "finance-1",
            "witness": "witness-1",
            "fromMs": 1704067200000i64,
            "toMs": 1735689600000i64,
            "assignmentVersion": 7,
            "roleRevision": 3,
            "sessionId": "session-1",
            "identityVersion": 2,
            "emergencyUntil": 9999999999999i64,
            "revision": 5,
            "hrAppointmentVersion": 11
        })
    }

    async fn post(
        router: &Router,
        path: &str,
        origin: &str,
        body: &str,
    ) -> (StatusCode, serde_json::Value) {
        use erpx_platform_runtime_server::public::http_support::body::{Body, to_bytes};
        use tower::ServiceExt;
        let request = Request::builder()
            .method("POST")
            .uri(path)
            .header("host", "acme.example.test")
            .header("origin", origin)
            .header("content-type", "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
        )
    }

    #[tokio::test]
    async fn executor_routes_execute_reads_guards_and_locks_with_full_payload() {
        let backend_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let plan_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let executor: Arc<dyn AssetsPlanExecutePort> = Arc::new(ProbeExecutor {
            seen: plan_seen.clone(),
            deny: false,
        });
        let router = native_assets_read_router_with_plan_executor(
            vec![NativeReadPlanTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(ProbeBackend {
                    seen: backend_seen.clone(),
                }),
            }],
            Some(executor),
        )
        .unwrap();
        let read_body = serde_json::json!({
            "kind": kinds::RD_ATTACHMENT_DESCRIPTOR,
            "scope": scope_json()
        })
        .to_string();
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/assets/read-plan",
            "https://acme.example.test",
            &read_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["kind"], kinds::RD_ATTACHMENT_DESCRIPTOR);
        assert_eq!(payload["data"]["rows"][0]["id"], "asset-1");
        assert!(payload["data"]["statement"]["sql"].as_str().is_some());
        assert_eq!(payload["data"]["statement"]["values"], serde_json::json!(["target-1", "company-1"]));
        let guard_body = serde_json::json!({
            "kind": kinds::GD_FILE_AUTHORITY,
            "scope": scope_json()
        })
        .to_string();
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/assets/guard-plan",
            "https://acme.example.test",
            &guard_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["id"], "asset-1");
        assert!(payload["data"]["statement"]["sql"].as_str().is_some());
        let lock_body = serde_json::json!({
            "kind": kinds::LK_FINANCE_ASSET,
            "scope": scope_json()
        })
        .to_string();
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/assets/lock-plan",
            "https://acme.example.test",
            &lock_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["affected"], 0);
        assert_eq!(payload["data"]["statement"]["sql"], "LOCK TABLE finance_assets IN SHARE MODE");
        assert!(backend_seen.lock().unwrap().is_empty());
        assert_eq!(plan_seen.lock().unwrap().len(), 3);
        let predicate_body = serde_json::json!({
            "kind": kinds::PD_ACTUAL_ASSET,
            "scope": scope_json()
        })
        .to_string();
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/assets/predicate-plan",
            "https://acme.example.test",
            &predicate_body,
        )
        .await;
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert!(payload["data"]["statement"]["sql"].as_str().is_some());
        assert!(payload["data"].get("rows").is_none());
        assert_eq!(plan_seen.lock().unwrap().len(), 3);
        assert_eq!(
            backend_seen.lock().unwrap().as_slice(),
            &[kinds::PD_ACTUAL_ASSET.to_owned()]
        );
    }

    #[tokio::test]
    async fn executor_route_preserves_not_found_origin_and_denial_semantics() {
        let backend_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let plan_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let executor: Arc<dyn AssetsPlanExecutePort> = Arc::new(ProbeExecutor {
            seen: plan_seen.clone(),
            deny: false,
        });
        let router = native_assets_read_router_with_plan_executor(
            vec![NativeReadPlanTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(ProbeBackend {
                    seen: backend_seen.clone(),
                }),
            }],
            Some(executor),
        )
        .unwrap();
        let body = serde_json::json!({
            "kind": kinds::RD_ATTACHMENT_DESCRIPTOR,
            "scope": {"targetId": "target-1", "companyId": "company-1"}
        })
        .to_string();
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/unknown/assets/read-plan",
            "https://acme.example.test",
            &body,
        )
        .await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{payload}");
        assert_eq!(payload["error"]["code"], "NOT_FOUND");
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/assets/read-plan",
            "https://evil.example.test",
            &body,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{payload}");
        assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN");
        let (status, payload) = post(
            &router,
            "/api/v1/holdings/acme/assets/read-plan",
            "https://acme.example.test",
            r#"{"kind":"bogus.read","scope":{}}"#,
        )
        .await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{payload}");
        assert_eq!(payload["error"]["code"], "ASSETS_READ_PLAN_INVALID");
        assert!(plan_seen.lock().unwrap().is_empty());
        assert!(backend_seen.lock().unwrap().is_empty());
        let denying: Arc<dyn AssetsPlanExecutePort> = Arc::new(ProbeExecutor {
            seen: plan_seen.clone(),
            deny: true,
        });
        let denied_router = native_assets_read_router_with_plan_executor(
            vec![NativeReadPlanTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(ProbeBackend {
                    seen: backend_seen.clone(),
                }),
            }],
            Some(denying),
        )
        .unwrap();
        let (status, payload) = post(
            &denied_router,
            "/api/v1/holdings/acme/assets/read-plan",
            "https://acme.example.test",
            &body,
        )
        .await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{payload}");
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
        assert_eq!(plan_seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn slug_bound_counts_unicode_scalars_before_ascii_shape() {
        assert!(valid_slug(&"a".repeat(128)));
        assert!(!valid_slug(&"a".repeat(129)));
        assert!(valid_origin("https://acme.example.test:3443"));
        assert!(!valid_origin("https://acme.example.test:99999x"));
    }
}
