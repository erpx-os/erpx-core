//! Native Marketing read-plan axum ingress.
//!
//! Transport facts only: an exact registered Host/Holding target, browser
//! Origin, a closed owner read kind and a bounded caller scope. The scope is
//! planned by the owner against the frozen `ReadPlan` registry; no SQL is
//! accepted from the wire and no TypeScript fallback exists. The returned
//! statement is executed by the caller on its own unit, so caller filters and
//! the caller's single SQL snapshot stay inside the caller's transaction.
use crate::native::adapters::native_guard;
use crate::native::adapters::native_read::{ReadScope, bind};
use crate::native::adapters::actor_context::ActorContext;
use crate::native::adapters::native_read_impl::{
    BindField, invalid, is_owner_lock, is_owner_read, plan as registry_plan,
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
    pub version: Option<i64>,
    pub campaign_id: Option<String>,
    pub command_id: Option<String>,
    pub operation: Option<String>,
    pub record_id: Option<String>,
    pub actor_id: Option<String>,
    pub submission_key: Option<String>,
    pub assignment_id: Option<String>,
    pub user_id: Option<String>,
    pub role: Option<String>,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub work_ids: Option<String>,
    /// Executive engagement range lower bound, epoch milliseconds.
    pub from_ms: Option<i64>,
    /// Executive engagement range upper bound (exclusive), epoch milliseconds.
    pub to_ms: Option<i64>,
    pub now_ms: Option<i64>,
}

impl NativeReadPlanScope {
    pub(crate) fn as_scope(&self) -> ReadScope<'_> {
        ReadScope {
            asset_id: self.asset_id.as_deref(),
            company_id: self.company_id.as_deref(),
            version: self.version,
            campaign_id: self.campaign_id.as_deref(),
            command_id: self.command_id.as_deref(),
            operation: self.operation.as_deref(),
            record_id: self.record_id.as_deref(),
            actor_id: self.actor_id.as_deref(),
            submission_key: self.submission_key.as_deref(),
            assignment_id: self.assignment_id.as_deref(),
            user_id: self.user_id.as_deref(),
            role: self.role.as_deref(),
            branch_id: self.branch_id.as_deref(),
            department_id: self.department_id.as_deref(),
            work_ids: self.work_ids.as_deref(),
            from_ms: self.from_ms,
            to_ms: self.to_ms,
            now_ms: self.now_ms,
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

    fn execute<'a>(&'a self, request: NativeReadPlanRequest<'a>) -> NativeReadPlanFuture<'a> {
        self.plan(request)
    }
}

pub type MarketingPlanExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;

pub struct MarketingPlanExecuteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub scope: &'a NativeReadPlanScope,
}

pub trait MarketingPlanExecutePort: Send + Sync {
    fn execute_plan<'a>(
        &'a self,
        request: MarketingPlanExecuteRequest<'a>,
    ) -> MarketingPlanExecuteFuture<'a>;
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
    plan_executor: Option<Arc<dyn MarketingPlanExecutePort>>,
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
        "MARKETING_READ_ROUTE_CONFIG_INVALID",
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
        scope.campaign_id.as_deref(),
        scope.command_id.as_deref(),
        scope.operation.as_deref(),
        scope.record_id.as_deref(),
        scope.actor_id.as_deref(),
        scope.submission_key.as_deref(),
        scope.assignment_id.as_deref(),
        scope.user_id.as_deref(),
        scope.role.as_deref(),
        scope.branch_id.as_deref(),
        scope.department_id.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        if value.is_empty() || value.chars().count() > 200 {
            return Err(invalid());
        }
    }
    // The work-filter ids channel carries a whole JSON text array inside the
    // 8 KiB body limit, so it is bounded separately from the 200-char fields.
    if let Some(work_ids) = scope.work_ids.as_deref()
        && (work_ids.is_empty() || work_ids.chars().count() > 6000)
    {
        return Err(invalid());
    }
    Ok(())
}

fn executes(kind: &str) -> bool {
    is_owner_read(kind)
        || is_owner_lock(kind)
        || native_guard::is_guard(kind)
        || native_guard::is_statement(kind)
}

fn contact_kind(kind: &str) -> bool {
    kind == "marketing-candidate-point"
        || kind == "marketing-work-pending"
        || kind == "marketing-work-pending-purchased"
        || kind == "marketing-purchase-source-candidate"
        || kind.starts_with("marketing-evidence")
}

fn company_scoped(kind: &str) -> bool {
    if let Some(guard) = native_guard::guard(kind) {
        return guard.binds.contains(&BindField::CompanyId);
    }
    if let Some(statement) = native_guard::statement(kind) {
        return statement.binds.contains(&BindField::CompanyId);
    }
    registry_plan(kind).is_some_and(|entry| entry.scope.company)
}

fn user_bound(kind: &str) -> bool {
    native_guard::guard(kind).is_some_and(|guard| guard.binds.contains(&BindField::UserId))
}

pub(crate) fn effective_read_scope(
    headers: &HeaderMap,
    kind: &str,
    scope: &NativeReadPlanScope,
) -> Result<NativeReadPlanScope, BusinessError> {
    if !company_scoped(kind) {
        return Ok(scope.clone());
    }
    let write = native_guard::is_statement(kind);
    let contact = contact_kind(kind);
    let actor = ActorContext::required(headers, contact || write || user_bound(kind))?;
    actor.check_company(scope.company_id.as_deref())?;
    if write {
        actor.require_user()?;
        actor.require_assignment()?;
    }
    if contact {
        actor.require_permission("records.read")?;
    }
    let mut effective = scope.clone();
    effective.company_id = Some(actor.company_id.clone());
    effective.branch_id = actor.effective_branch(scope.branch_id.as_deref())?;
    effective.department_id = actor.effective_department(scope.department_id.as_deref())?;
    if kind != "marketing-evidence-event" {
        effective.user_id = actor.identity_user(scope.user_id.as_deref())?;
        effective.assignment_id = actor.identity_assignment(scope.assignment_id.as_deref())?;
        effective.role = actor.identity_role(scope.role.as_deref())?;
        if !kind.starts_with("marketing-evidence-search-event") {
            effective.actor_id = actor.identity_user(scope.actor_id.as_deref())?;
        }
    }
    Ok(effective)
}

/// Plan a closed read kind on the owner registry. The caller receives the exact
/// static SQL and its ordered binds; the owner never sees a live row.
pub fn plan(kind: &str, scope: &NativeReadPlanScope) -> Result<serde_json::Value, BusinessError> {
    if native_guard::is_statement(kind) {
        let statement = native_guard::statement_plan(kind)?;
        bounded_scope(scope)?;
        let values = native_guard::bind_statement(kind, &scope.as_scope())?;
        return Ok(serde_json::json!({
            "kind": statement.kind,
            "caller": "marketing.owner-statement",
            "sql": statement.sql,
            "binds": statement.bind_count,
            "values": values,
        }));
    }
    if native_guard::is_guard(kind) {
        let guard = native_guard::plan(kind)?;
        bounded_scope(scope)?;
        let values = native_guard::bind_guard(kind, &scope.as_scope())?;
        return Ok(serde_json::json!({
            "kind": guard.kind,
            "caller": "marketing.owner-guard",
            "condition": guard.condition,
            "binds": guard.bind_count,
            "values": values,
        }));
    }
    if !is_owner_read(kind) && !is_owner_lock(kind) {
        return Err(invalid());
    }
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

/// Build the exact Holding-target plan router. Every target must be a distinct
/// registered host/slug pair with a valid browser Origin. The same route plans
/// closed reads and fixed caller-unit guard conditions.
pub fn native_marketing_read_router(
    targets: Vec<NativeReadPlanTarget>,
) -> Result<Router, BusinessError> {
    native_marketing_read_router_with_plan_executor(targets, None)
}

pub fn native_marketing_read_router_with_plan_executor(
    targets: Vec<NativeReadPlanTarget>,
    plan_executor: Option<Arc<dyn MarketingPlanExecutePort>>,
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
            "/api/v1/holdings/{holding_slug}/marketing/read-plan",
            post(read_plan),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
            plan_executor,
        })))
}

/// Resolve one exact registered target from the request host or Origin and the
/// path slug. The Origin must match the registered application origin.
fn resolve_target<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a NativeReadPlanTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|v| !v.is_empty())
        .ok_or_else(missing)?
        .to_owned();
    let origin = unique_header(headers, ORIGIN_HEADER)?.ok_or_else(forbidden)?;
    // fetch() forbids overriding Host, so native loopback POSTs arrive with a
    // loopback Host. Fall back to the validated Origin host; the exact Origin
    // check below still applies to the selected target.
    let target = state
        .targets
        .get(&(host, slug.to_owned()))
        .or_else(|| {
            origin
                .strip_prefix("https://")
                .map(|rest| match rest.rsplit_once(':') {
                    Some((h, _)) => h,
                    None => rest,
                })
                .and_then(|h| state.targets.get(&(h.to_owned(), slug.to_owned())))
        })
        .ok_or_else(missing)?;
    if origin != target.origin {
        return Err(forbidden());
    }
    Ok(target)
}

async fn read_plan(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let target = resolve_target(&state, &headers, &slug)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let envelope: PlanEnvelope = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if envelope.kind.is_empty() || envelope.kind.chars().count() > 120 {
            return Err(invalid());
        }
        if !executes(&envelope.kind) {
            return Err(invalid());
        }
        if let Some(executor) = &state.plan_executor {
            if executes(&envelope.kind) {
                let effective_scope =
                    effective_read_scope(&headers, &envelope.kind, &envelope.scope)?;
                let mut planned = plan(&envelope.kind, &effective_scope)?;
                let executed = executor
                    .execute_plan(MarketingPlanExecuteRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &headers,
                        kind: &envelope.kind,
                        scope: &effective_scope,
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
        if native_guard::is_statement(&envelope.kind) {
            effective_read_scope(&headers, &envelope.kind, &envelope.scope)?;
            let stmt = native_guard::statement_plan(&envelope.kind)?;
            return Ok(serde_json::json!({
                "kind": stmt.kind,
                "caller": "marketing.owner-statement",
                "sql": stmt.sql,
                "binds": stmt.bind_count,
            }));
        }
        if native_guard::is_guard(&envelope.kind) {
            effective_read_scope(&headers, &envelope.kind, &envelope.scope)?;
            let guard = native_guard::plan(&envelope.kind)?;
            return Ok(serde_json::json!({
                "kind": guard.kind,
                "caller": "marketing.owner-guard",
                "condition": guard.condition,
                "binds": guard.bind_count,
            }));
        }
        if !is_owner_read(&envelope.kind) && !is_owner_lock(&envelope.kind) {
            return Err(invalid());
        }
        let effective_scope = effective_read_scope(&headers, &envelope.kind, &envelope.scope)?;
        target
            .backend
            .execute(NativeReadPlanRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind: &envelope.kind,
                scope: &effective_scope,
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
    use crate::native::adapters::native_read_impl as kinds;
    use erpx_platform_runtime_server::public::http_support::serve;

    fn scope() -> NativeReadPlanScope {
        NativeReadPlanScope {
            asset_id: Some("asset-1".into()),
            company_id: Some("company-1".into()),
            version: Some(3),
            campaign_id: Some("campaign-1".into()),
            command_id: Some("command-1".into()),
            operation: Some("marketing.asset.activate".into()),
            record_id: Some("record-1".into()),
            actor_id: Some("actor-1".into()),
            submission_key: Some("submission-1".into()),
            assignment_id: Some("assignment-1".into()),
            user_id: Some("user-1".into()),
            role: Some("owner".into()),
            branch_id: None,
            department_id: Some("department-1".into()),
            work_ids: Some("[\"candidate-1\"]".into()),
            from_ms: Some(1_704_067_200_000),
            to_ms: Some(1_735_689_600_000),
            now_ms: Some(1_700_000_000_000),
        }
    }

    #[test]
    fn every_registered_kind_plans_an_exact_static_statement() {
        for kind in kinds::kinds() {
            let value = plan(kind, &scope()).unwrap_or_else(|e| panic!("{kind}: {e:?}"));
            let statement = &value["statement"];
            let sql = statement["sql"].as_str().unwrap();
            assert_eq!(sql, kinds::plan(kind).unwrap().sql, "{kind}");
            let values = statement["values"].as_array().unwrap();
            assert_eq!(values.len(), sql.matches('?').count(), "{kind}");
        }
    }

    #[test]
    fn every_registered_lock_plans_an_exact_static_statement() {
        for kind in kinds::lock_kinds() {
            let value = plan(kind, &scope()).unwrap_or_else(|e| panic!("{kind}: {e:?}"));
            let statement = &value["statement"];
            let sql = statement["sql"].as_str().unwrap();
            assert_eq!(sql, kinds::plan(kind).unwrap().sql, "{kind}");
            let values = statement["values"].as_array().unwrap();
            assert_eq!(values.len(), sql.matches('?').count(), "{kind}");
        }
    }

    #[test]
    fn form_binds_preserve_asset_company_version_order() {
        let value = plan(kinds::RD_FORM_CONTENT_ROW, &scope()).unwrap();
        assert_eq!(
            value["statement"]["values"],
            serde_json::json!(["asset-1", "company-1", "3"])
        );
        let public = plan(kinds::RD_FORM_PUBLIC, &scope()).unwrap();
        assert_eq!(
            public["statement"]["values"],
            serde_json::json!(["asset-1"])
        );
        let campaign = plan(kinds::RD_CAMPAIGN_EXISTS, &scope()).unwrap();
        assert_eq!(
            campaign["statement"]["values"],
            serde_json::json!(["campaign-1", "company-1"])
        );
    }

    #[test]
    fn receipt_guard_wire_scope_plans_five_ordered_values() {
        let value = plan(kinds::RD_COMMAND_RECEIPT_PRIOR, &scope()).unwrap();
        assert_eq!(
            value["statement"]["sql"],
            "SELECT 1 FROM command_receipts WHERE command_id=? AND operation=? AND record_id=? AND actor_id=? AND authority_json::jsonb->>'companyId'=?"
        );
        assert_eq!(
            value["statement"]["values"],
            serde_json::json!([
                "command-1",
                "marketing.asset.activate",
                "record-1",
                "actor-1",
                "company-1"
            ])
        );
    }

    #[test]
    fn unknown_kind_and_invalid_scope_fail_closed() {
        assert_eq!(
            plan("bogus.read", &scope()).unwrap_err().code,
            "MARKETING_READ_PLAN_INVALID"
        );
        assert_eq!(
            plan(kinds::RD_ASSET_POINT, &NativeReadPlanScope::default())
                .unwrap_err()
                .code,
            "MARKETING_READ_SCOPE_REQUIRED"
        );
        let long = NativeReadPlanScope {
            asset_id: Some("x".repeat(201)),
            ..scope()
        };
        assert_eq!(
            plan(kinds::RD_ASSET_POINT, &long).unwrap_err().code,
            "MARKETING_READ_PLAN_INVALID"
        );
    }

    #[test]
    fn guard_and_statement_plans_bind_the_full_scope() {
        let guard = plan(native_guard::GUARD_ATTACHMENT_REVIEWER, &scope()).unwrap();
        assert_eq!(guard["caller"], serde_json::json!("marketing.owner-guard"));
        assert_eq!(guard["binds"], serde_json::json!(9));
        assert_eq!(
            guard["values"],
            serde_json::json!([
                "assignment-1",
                "user-1",
                "owner",
                "assignment-1",
                "user-1",
                "owner",
                "company-1",
                null,
                "department-1",
            ])
        );
        let statement = plan(
            native_guard::STATEMENT_ATTACHMENT_ASSET_VERSION_STEP,
            &scope(),
        )
        .unwrap();
        assert_eq!(
            statement["caller"],
            serde_json::json!("marketing.owner-statement")
        );
        assert_eq!(statement["binds"], serde_json::json!(4));
        assert_eq!(
            statement["values"],
            serde_json::json!(["1700000000000", "asset-1", "company-1", "3"])
        );
        assert_eq!(
            plan(
                native_guard::GUARD_ATTACHMENT_ASSET_VERSION,
                &NativeReadPlanScope::default(),
            )
            .unwrap_err()
            .code,
            "MARKETING_READ_SCOPE_REQUIRED"
        );
        assert_eq!(
            plan("marketing_guard_unknown", &scope()).unwrap_err().code,
            "MARKETING_READ_PLAN_INVALID"
        );
    }

    #[test]
    fn guard_plan_returns_the_exact_owner_condition() {
        let guard = native_guard::plan(native_guard::GUARD_FORM_CONTENT_EXISTS).unwrap();
        assert_eq!(
            guard.condition,
            "EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND kind='content' AND status='active' AND version=?)"
        );
        assert_eq!(guard.bind_count, 3);
        assert_eq!(
            native_guard::plan("marketing_guard_unknown")
                .unwrap_err()
                .code,
            "MARKETING_GUARD_PLAN_INVALID"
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
        assert!(native_marketing_read_router(vec![target()]).is_ok());
        assert!(native_marketing_read_router(vec![]).is_err());
        assert!(native_marketing_read_router(vec![target(), target()]).is_err());
        assert!(valid_origin("https://acme.example.test:3443"));
        assert!(!valid_origin("http://acme.example.test"));
        assert!(valid_slug("acme-dev_1"));
        assert!(!valid_slug("Acme"));
    }

    #[test]
    fn scope_bounds_count_unicode_scalars() {
        let wide = NativeReadPlanScope {
            asset_id: Some("é".repeat(200)),
            ..scope()
        };
        let value = plan(kinds::RD_ASSET_POINT, &wide).unwrap();
        assert_eq!(
            value["statement"]["values"][0],
            serde_json::json!("é".repeat(200))
        );
        let over = NativeReadPlanScope {
            asset_id: Some("é".repeat(201)),
            ..scope()
        };
        assert_eq!(
            plan(kinds::RD_ASSET_POINT, &over).unwrap_err().code,
            "MARKETING_READ_PLAN_INVALID"
        );
        let wide_ids = NativeReadPlanScope {
            work_ids: Some("😀".repeat(6000)),
            ..scope()
        };
        assert!(plan(kinds::RD_ASSET_POINT, &wide_ids).is_ok());
        let over_ids = NativeReadPlanScope {
            work_ids: Some("😀".repeat(6001)),
            ..scope()
        };
        assert_eq!(
            plan(kinds::RD_ASSET_POINT, &over_ids).unwrap_err().code,
            "MARKETING_READ_PLAN_INVALID"
        );
    }

    #[test]
    fn effective_scope_comes_from_actor_headers() {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-role", "owner"),
            ("x-erpx-workspace-branch", "branch-1"),
            ("x-erpx-context-permissions", "records.read"),
        ] {
            headers.insert(
                HeaderName::from_static(name),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        let mut foreign = scope();
        foreign.company_id = Some("company-2".into());
        assert_eq!(
            effective_read_scope(&headers, kinds::RD_ASSET_POINT, &foreign)
                .unwrap_err()
                .code,
            "MARKETING_ACTOR_SCOPE_FORBIDDEN"
        );
        let mut widened = scope();
        widened.branch_id = None;
        widened.actor_id = Some("user-1".into());
        let effective =
            effective_read_scope(&headers, kinds::RD_EVIDENCE_CANDIDATE, &widened).unwrap();
        assert_eq!(effective.branch_id.as_deref(), Some("branch-1"));
        assert_eq!(effective.company_id.as_deref(), Some("company-1"));
        assert_eq!(
            effective_read_scope(
                &HeaderMap::new(),
                kinds::RD_ASSET_POINT,
                &scope(),
            )
            .unwrap_err()
            .code,
            "MARKETING_ACTOR_CONTEXT_REQUIRED"
        );
    }

    #[test]
    fn search_event_cursor_actor_id_survives_header_user() {
        let mut headers = HeaderMap::new();
        for (name, value) in [
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-assignment", "assignment-1"),
            ("x-erpx-context-role", "owner"),
            ("x-erpx-context-permissions", "records.read"),
        ] {
            headers.insert(
                HeaderName::from_static(name),
                HeaderValue::from_str(value).unwrap(),
            );
        }
        let cursor_scope = NativeReadPlanScope {
            company_id: Some("company-1".into()),
            actor_id: Some("1700000000000".into()),
            user_id: Some("user-1".into()),
            assignment_id: Some("assignment-1".into()),
            role: Some("owner".into()),
            ..NativeReadPlanScope::default()
        };
        let effective = effective_read_scope(
            &headers,
            kinds::RD_EVIDENCE_SEARCH_EVENT_OPEN_CURSOR,
            &cursor_scope,
        )
        .unwrap();
        assert_eq!(effective.actor_id.as_deref(), Some("1700000000000"));
        assert_eq!(effective.user_id.as_deref(), Some("user-1"));
        assert_eq!(effective.assignment_id.as_deref(), Some("assignment-1"));
    }

    #[test]
    fn body_identity_without_header_is_rejected() {
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_str("company-1").unwrap(),
        );
        assert_eq!(
            effective_read_scope(&headers, kinds::RD_ASSET_POINT, &scope())
                .unwrap_err()
                .code,
            "MARKETING_ACTOR_SCOPE_FORBIDDEN"
        );
    }

    struct Probe {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl NativeReadPlanBackend for Probe {
        fn plan<'a>(&'a self, request: NativeReadPlanRequest<'a>) -> NativeReadPlanFuture<'a> {
            let value = plan(request.kind, request.scope);
            Box::pin(async move { value })
        }

        fn execute<'a>(&'a self, request: NativeReadPlanRequest<'a>) -> NativeReadPlanFuture<'a> {
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}|{}",
                request.kind,
                request.scope.asset_id.as_deref().unwrap_or("-"),
                request.scope.company_id.as_deref().unwrap_or("-"),
                request
                    .scope
                    .version
                    .map_or_else(|| "-".to_owned(), |version| version.to_string()),
            ));
            let kind = request.kind.to_owned();
            Box::pin(async move {
                Ok(serde_json::json!({
                    "kind": kind,
                    "caller": "marketing.owner-read",
                    "rows": [{"id": "asset-1"}],
                }))
            })
        }
    }

    async fn http(addr: std::net::SocketAddr, raw: String) -> (u16, serde_json::Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(raw.as_bytes()).await.unwrap();
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.unwrap();
        let text = String::from_utf8_lossy(&bytes);
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .unwrap();
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("");
        (
            status,
            serde_json::from_str(body).unwrap_or(serde_json::Value::Null),
        )
    }

    fn read_request(path: &str, origin: &str, body: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: {origin}\r\nx-erpx-context-company: company-1\r\nx-erpx-context-user: user-1\r\nx-erpx-context-assignment: assignment-1\r\nx-erpx-context-role: owner\r\nx-erpx-context-permissions: records.read,records.write,finance.read\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn read_route_executes_through_registered_backend() {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let router = native_marketing_read_router(vec![NativeReadPlanTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe { seen: seen.clone() }),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let body = r#"{"kind":"marketing-asset-point","scope":{"assetId":"asset-1","companyId":"company-1","version":3}}"#;
        let executed = http(
            addr,
            read_request(
                "/api/v1/holdings/acme/marketing/read-plan",
                "https://acme.example.test",
                body,
            ),
        )
        .await;
        assert_eq!(executed.0, 200, "{}", executed.1);
        assert_eq!(executed.1["data"]["rows"][0]["id"], "asset-1");
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["marketing-asset-point|asset-1|company-1|3".to_owned()]
        );
        let forbidden = http(
            addr,
            read_request(
                "/api/v1/holdings/acme/marketing/read-plan",
                "https://other.example.test",
                body,
            ),
        )
        .await;
        assert_eq!(forbidden.0, 403, "{}", forbidden.1);
        let missing = http(
            addr,
            read_request(
                "/api/v1/holdings/unknown/marketing/read-plan",
                "https://acme.example.test",
                body,
            ),
        )
        .await;
        assert_eq!(missing.0, 404, "{}", missing.1);
        let unknown = http(
            addr,
            read_request(
                "/api/v1/holdings/acme/marketing/read-plan",
                "https://acme.example.test",
                r#"{"kind":"bogus.read","scope":{}}"#,
            ),
        )
        .await;
        assert_eq!(unknown.0, 422, "{}", unknown.1);
        assert_eq!(seen.lock().unwrap().len(), 1);
        let _ = server.abort();
    }

    struct PlanProbe {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
        deny: bool,
    }

    impl MarketingPlanExecutePort for PlanProbe {
        fn execute_plan<'a>(
            &'a self,
            request: MarketingPlanExecuteRequest<'a>,
        ) -> MarketingPlanExecuteFuture<'a> {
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
                Ok(serde_json::json!([{"id": "asset-1", "company_id": "company-1"}]))
            })
        }
    }

    #[tokio::test]
    async fn read_route_with_executor_executes_reads_locks_guards_and_statements() {
        let backend_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let plan_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let executor: Arc<dyn MarketingPlanExecutePort> = Arc::new(PlanProbe {
            seen: plan_seen.clone(),
            deny: false,
        });
        let router = native_marketing_read_router_with_plan_executor(
            vec![NativeReadPlanTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(Probe {
                    seen: backend_seen.clone(),
                }),
            }],
            Some(executor),
        )
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let full_scope = r#""assetId":"asset-1","companyId":"company-1","version":3,"campaignId":"campaign-1","commandId":"command-1","operation":"marketing.asset.activate","recordId":"record-1","actorId":"user-1","submissionKey":"submission-1","assignmentId":"assignment-1","userId":"user-1","role":"owner","departmentId":"department-1","workIds":"[\"candidate-1\"]""#;
        let body = format!(r#"{{"kind":"marketing-asset-point","scope":{{{full_scope}}}}}"#);
        let executed = http(
            addr,
            read_request(
                "/api/v1/holdings/acme/marketing/read-plan",
                "https://acme.example.test",
                &body,
            ),
        )
        .await;
        assert_eq!(executed.0, 200, "{}", executed.1);
        assert_eq!(
            executed.1["data"]["rows"][0]["id"],
            serde_json::json!("asset-1")
        );
        assert!(executed.1["data"]["statement"]["sql"]
            .as_str()
            .unwrap()
            .starts_with("SELECT"));
        assert_eq!(
            plan_seen.lock().unwrap().as_slice(),
            &["acme.example.test|acme|marketing-asset-point".to_owned()]
        );
        assert!(backend_seen.lock().unwrap().is_empty());
        let lock_body = format!(r#"{{"kind":"marketing-lock-form-versioned","scope":{{{full_scope}}}}}"#);
        let locked = http(
            addr,
            read_request(
                "/api/v1/holdings/acme/marketing/read-plan",
                "https://acme.example.test",
                &lock_body,
            ),
        )
        .await;
        assert_eq!(locked.0, 200, "{}", locked.1);
        assert!(locked.1["data"]["statement"]["sql"].is_string());
        assert!(locked.1["data"]["rows"].is_array());
        assert_eq!(
            plan_seen.lock().unwrap().as_slice(),
            &[
                "acme.example.test|acme|marketing-asset-point".to_owned(),
                "acme.example.test|acme|marketing-lock-form-versioned".to_owned(),
            ]
        );
        let guard_body =
            format!(r#"{{"kind":"marketing_guard_form_content_exists","scope":{{{full_scope}}}}}"#);
        let guarded = http(
            addr,
            read_request(
                "/api/v1/holdings/acme/marketing/read-plan",
                "https://acme.example.test",
                &guard_body,
            ),
        )
        .await;
        assert_eq!(guarded.0, 200, "{}", guarded.1);
        assert_eq!(
            guarded.1["data"]["condition"],
            serde_json::json!("EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND kind='content' AND status='active' AND version=?)")
        );
        assert_eq!(guarded.1["data"]["binds"], serde_json::json!(3));
        assert!(guarded.1["data"]["rows"].is_array());
        let unscoped_guard = http(
            addr,
            read_request(
                "/api/v1/holdings/acme/marketing/read-plan",
                "https://acme.example.test",
                r#"{"kind":"marketing_guard_form_content_exists"}"#,
            ),
        )
        .await;
        assert_eq!(unscoped_guard.0, 422, "{}", unscoped_guard.1);
        assert_eq!(
            unscoped_guard.1["error"]["code"],
            serde_json::json!("MARKETING_READ_SCOPE_REQUIRED")
        );
        assert_eq!(plan_seen.lock().unwrap().len(), 3);
        let statement_body = format!(r#"{{"kind":"marketing_attachment_asset_version_step","scope":{{{full_scope},"nowMs":1700000000000}}}}"#);
        let stepped = http(
            addr,
            read_request(
                "/api/v1/holdings/acme/marketing/read-plan",
                "https://acme.example.test",
                &statement_body,
            ),
        )
        .await;
        assert_eq!(stepped.0, 200, "{}", stepped.1);
        assert_eq!(
            stepped.1["data"]["sql"],
            serde_json::json!("UPDATE marketing_assets SET version=version+1,updated_at=? WHERE id=? AND company_id=? AND version=?")
        );
        assert!(stepped.1["data"]["rows"].is_array());
        assert_eq!(plan_seen.lock().unwrap().len(), 4);
        let forbidden = http(
            addr,
            read_request(
                "/api/v1/holdings/acme/marketing/read-plan",
                "https://other.example.test",
                &body,
            ),
        )
        .await;
        assert_eq!(forbidden.0, 403, "{}", forbidden.1);
        let missing = http(
            addr,
            read_request(
                "/api/v1/holdings/unknown/marketing/read-plan",
                "https://acme.example.test",
                &body,
            ),
        )
        .await;
        assert_eq!(missing.0, 404, "{}", missing.1);
        let unknown = http(
            addr,
            read_request(
                "/api/v1/holdings/acme/marketing/read-plan",
                "https://acme.example.test",
                r#"{"kind":"bogus.read","scope":{}}"#,
            ),
        )
        .await;
        assert_eq!(unknown.0, 422, "{}", unknown.1);
        assert_eq!(plan_seen.lock().unwrap().len(), 4);
        assert!(backend_seen.lock().unwrap().is_empty());
        let _ = server.abort();
    }

    #[tokio::test]
    async fn read_route_with_denying_executor_fails_closed() {
        let plan_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let executor: Arc<dyn MarketingPlanExecutePort> = Arc::new(PlanProbe {
            seen: plan_seen.clone(),
            deny: true,
        });
        let router = native_marketing_read_router_with_plan_executor(
            vec![NativeReadPlanTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: Arc::new(Probe {
                    seen: Arc::new(std::sync::Mutex::new(Vec::new())),
                }),
            }],
            Some(executor),
        )
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let body = r#"{"kind":"marketing-asset-point","scope":{"assetId":"asset-1","companyId":"company-1","version":3}}"#;
        let denied = http(
            addr,
            read_request(
                "/api/v1/holdings/acme/marketing/read-plan",
                "https://acme.example.test",
                body,
            ),
        )
        .await;
        assert_eq!(denied.0, 403, "{}", denied.1);
        assert_eq!(denied.1["error"]["code"], serde_json::json!("PLAN_DENIED"));
        assert_eq!(plan_seen.lock().unwrap().len(), 1);
        let _ = server.abort();
    }

    #[tokio::test]
    async fn plan_only_guard_and_statement_require_actor_scope() {
        let router = native_marketing_read_router(vec![NativeReadPlanTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe {
                seen: Arc::new(std::sync::Mutex::new(Vec::new())),
            }),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let guard_body = r#"{"kind":"marketing_guard_form_content_exists","scope":{"assetId":"asset-1","companyId":"company-1","version":3}}"#;
        let scoped = http(
            addr,
            read_request(
                "/api/v1/holdings/acme/marketing/read-plan",
                "https://acme.example.test",
                guard_body,
            ),
        )
        .await;
        assert_eq!(scoped.0, 200, "{}", scoped.1);
        assert_eq!(
            scoped.1["data"]["condition"],
            serde_json::json!("EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND company_id=? AND kind='content' AND status='active' AND version=?)")
        );
        let unscoped = format!(
            "POST /api/v1/holdings/acme/marketing/read-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nx-erpx-context-user: user-1\r\nx-erpx-context-assignment: assignment-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            guard_body.len(),
            guard_body
        );
        let denied_guard = http(addr, unscoped).await;
        assert_eq!(denied_guard.0, 403, "{}", denied_guard.1);
        assert_eq!(
            denied_guard.1["error"]["code"],
            serde_json::json!("MARKETING_ACTOR_CONTEXT_REQUIRED")
        );
        let statement_body = r#"{"kind":"marketing_attachment_asset_version_step","scope":{"assetId":"asset-1","companyId":"company-1","version":3,"nowMs":1700000000000}}"#;
        let unscoped_statement = format!(
            "POST /api/v1/holdings/acme/marketing/read-plan HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nx-erpx-context-user: user-1\r\nx-erpx-context-assignment: assignment-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            statement_body.len(),
            statement_body
        );
        let denied_statement = http(addr, unscoped_statement).await;
        assert_eq!(denied_statement.0, 403, "{}", denied_statement.1);
        assert_eq!(
            denied_statement.1["error"]["code"],
            serde_json::json!("MARKETING_ACTOR_CONTEXT_REQUIRED")
        );
        let _ = server.abort();
    }
}
