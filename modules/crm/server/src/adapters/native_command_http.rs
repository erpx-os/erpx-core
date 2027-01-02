//! Native axum command ingress for the crm owner-write slice.
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeCommand {
    pub kind: String,
    pub values: Vec<Value>,
    #[serde(default)]
    pub now: i64,
}

pub type NativeCommandHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;
pub struct NativeCommandHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: &'a NativeCommand,
    pub key: &'a str,
}
pub trait NativeCommandHttpBackend: Send + Sync {
    fn execute<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a>;
}
pub struct NativeCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn NativeCommandHttpBackend>,
}
pub type CrmPlanExecuteFuture<'a> = Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;
pub struct CrmPlanExecuteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub values: &'a [Value],
}
pub trait CrmPlanExecutePort: Send + Sync {
    fn execute_plan<'a>(&'a self, request: CrmPlanExecuteRequest<'a>) -> CrmPlanExecuteFuture<'a>;
    fn validate_plan<'a>(&'a self, request: CrmPlanExecuteRequest<'a>) -> CrmPlanExecuteFuture<'a>;
}
struct AppState {
    targets: BTreeMap<(String, String), NativeCommandHttpTarget>,
    companies: BTreeMap<String, Arc<dyn NativeCommandHttpBackend>>,
    plan_executor: Option<Arc<dyn CrmPlanExecutePort>>,
}
fn with_executed(mut data: Value, executed: Value) -> Result<Value, BusinessError> {
    let Value::Object(values) = executed else {
        return Err(crate::adapters::crm_plan_execute::unavailable());
    };
    if let Some(rows) = values.get("rows") {
        let valid = rows.as_array().is_some_and(|items| items.len() <= crate::adapters::crm_plan_execute::MAX_ROWS && items.iter().all(Value::is_object));
        if !valid {
            return Err(crate::adapters::crm_plan_execute::unavailable());
        }
    }
    if let Some(affected) = values.get("affected") {
        if !affected.is_number() {
            return Err(crate::adapters::crm_plan_execute::unavailable());
        }
    }
    if let Value::Object(object) = &mut data {
        object.extend(values);
    }
    Ok(data)
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "CRM_NATIVE_COMMAND_INVALID",
        "Use one bounded native crm command.",
    )
}
fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}
fn status(k: FailureKind) -> StatusCode {
    match k {
        FailureKind::InvalidInput => StatusCode::UNPROCESSABLE_ENTITY,
        FailureKind::Unauthenticated => StatusCode::UNAUTHORIZED,
        FailureKind::Forbidden => StatusCode::FORBIDDEN,
        FailureKind::NotFound => StatusCode::NOT_FOUND,
        FailureKind::Conflict => StatusCode::CONFLICT,
        FailureKind::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
    }
}
fn error_response(e: BusinessError) -> Response {
    (
        status(e.kind),
        Json(serde_json::json!({"error":{"code":e.code,"message":e.message}})),
    )
        .into_response()
}
fn bounded(body: Value) -> Response {
    let mut r = (StatusCode::OK, Json(body)).into_response();
    for (n, v) in [
        (header::CACHE_CONTROL, "private, no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    ] {
        r.headers_mut().insert(n, HeaderValue::from_static(v));
    }
    r
}
fn unique(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut v = headers.get_all(name).iter();
    let first = v.next();
    if v.next().is_some() {
        return Err(invalid());
    }
    first.map(|x| x.to_str().map_err(|_| invalid())).transpose()
}
fn valid_origin(s: &str) -> bool {
    s.strip_prefix("https://").is_some_and(|rest| {
        let (h, _) = match rest.rsplit_once(':') {
            Some((h, _)) => (h, Some(())),
            None => (rest, None),
        };
        !h.is_empty()
            && !h
                .bytes()
                .any(|b| matches!(b, b'/' | b'?' | b'#' | b'@' | b':'))
    })
}
fn valid_slug(s: &str) -> bool {
    !s.is_empty()
        && s.chars().count() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
}
fn target<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a NativeCommandHttpTarget, BusinessError> {
    let host = unique(headers, header::HOST)?
        .filter(|v| !v.is_empty())
        .ok_or_else(missing)?;
    let t = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    if unique(headers, ORIGIN_HEADER)?.is_some_and(|v| v != t.origin) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    Ok(t)
}
fn values_bounded(values: &[Value]) -> bool {
    values.iter().all(|value| match value {
        Value::String(text) => text.chars().count() + 2 <= crate::domain::native_command::MAX_VALUE_SCALARS,
        Value::Null | Value::Bool(_) | Value::Number(_) => true,
        other => other.to_string().chars().count() <= crate::domain::native_command::MAX_VALUE_SCALARS,
    })
}
fn decode(raw: Value) -> Result<NativeCommand, BusinessError> {
    let c: NativeCommand = serde_json::from_value(raw).map_err(|_| invalid())?;
    if c.kind.is_empty()
        || c.kind.chars().count() > 120
        || c.values.is_empty()
        || c.values.len() > 64
        || !values_bounded(&c.values)
        || !crate::adapters::native_command_sql::supported(&c.kind)
    {
        return Err(invalid());
    }
    Ok(c)
}
async fn write(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let t = target(&state, &headers, &slug)?;
        let key = unique(&headers, KEY_HEADER)?
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
            })
            .and_then(CommandKey::new)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let command = decode(raw)?;
        t.backend
            .execute(NativeCommandHttpRequest {
                host: &t.host,
                holding_slug: &t.holding_slug,
                headers: &headers,
                command: &command,
                key: key.as_str(),
            })
            .await
    }
    .await;
    match result {
        Ok(v) => bounded(v),
        Err(e) => error_response(e),
    }
}
async fn company_write(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let backend = state.companies.get(&company_id).ok_or_else(missing)?;
        let key = unique(&headers, KEY_HEADER)?
            .filter(|v| !v.is_empty())
            .ok_or_else(|| {
                BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key.")
            })
            .and_then(CommandKey::new)?;
        let body = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let raw: Value = serde_json::from_slice(&body).map_err(|_| invalid())?;
        let command = decode(raw)?;
        backend
            .execute(NativeCommandHttpRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: key.as_str(),
            })
            .await
    }
    .await;
    match result {
        Ok(v) => bounded(v),
        Err(e) => error_response(e),
    }
}

/// Parse a caller-unit read request. Reads are allow-listed against the owner
/// read registry, never the write statement registry, and carry no ledger key.
fn read_command(value: Value) -> Result<NativeCommand, BusinessError> {
    let c: NativeCommand = serde_json::from_value(value).map_err(|_| invalid())?;
    if c.kind.is_empty()
        || c.kind.chars().count() > 120
        || c.values.is_empty()
        || c.values.len() > 64
        || !values_bounded(&c.values)
    {
        return Err(invalid());
    }
    Ok(c)
}

async fn plan_read(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let t = target(&state, &headers, &slug)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        let command = read_command(value)?;
        let (sql, values) = planned_read(&command.kind, &command.values).ok_or_else(invalid)?;
        if !crate::adapters::crm_plan_execute::executes_plan(&command.kind) {
            return Err(invalid());
        }
        let executor = state
            .plan_executor
            .as_ref()
            .ok_or_else(crate::adapters::crm_plan_execute::unavailable)?;
        let request = CrmPlanExecuteRequest {
            host: &t.host,
            holding_slug: &t.holding_slug,
            headers: &headers,
            kind: &command.kind,
            values: &command.values,
        };
        let data = if caller_unit_version_step(&command.kind) {
            executor.validate_plan(request).await?;
            serde_json::json!({
                "statements": [{ "sql": sql, "values": values }]
            })
        } else {
            let executed = executor.execute_plan(request).await?;
            with_executed(
                serde_json::json!({
                    "statements": [{ "sql": sql, "values": values }]
                }),
                executed,
            )?
        };
        Ok(data)
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({ "data": data })),
        Err(error) => error_response(error),
    }
}

async fn plan_lock(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let t = target(&state, &headers, &slug)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let command: NativeCommand = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if !command.kind.starts_with("crm_lock_")
            || command.kind.chars().count() > 120
            || command.values.len() > 64
            || !values_bounded(&command.values)
        {
            return Err(invalid());
        }
        let lock =
            crate::adapters::native_lock_sql::lock_statement(&command.kind).ok_or_else(invalid)?;
        if command.values.len() != lock.bind_count {
            return Err(invalid());
        }
        let executor = state
            .plan_executor
            .as_ref()
            .ok_or_else(crate::adapters::crm_plan_execute::unavailable)?;
        executor
            .validate_plan(CrmPlanExecuteRequest {
                host: &t.host,
                holding_slug: &t.holding_slug,
                headers: &headers,
                kind: &command.kind,
                values: &command.values,
            })
            .await?;
        Ok(serde_json::json!({
            "statements": [{ "sql": lock.sql, "values": command.values }]
        }))
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({ "data": data })),
        Err(error) => error_response(error),
    }
}

/// Resolve a caller-unit read plan to the exact SQL and the values to
/// execute. Enforcement-mode base kinds (family-25) carry the
/// commerce-package enforcement mode as the leading plan value: the
/// planner selects the per-mode statement and strips the mode, so the
/// executed binds stay identical to the retired TypeScript kind
/// selection. Every other kind keeps its exact-count value echo.
fn planned_read(kind: &str, values: &[Value]) -> Option<(&'static str, Vec<Value>)> {
    if crate::adapters::native_read_sql::is_enforcement_mode_kind(kind) {
        let mode = values.first()?.as_str()?;
        let statement = crate::adapters::native_read_sql::enforcement_mode_statement(kind, mode)?;
        if values.len() != statement.bind_count + 1 {
            return None;
        }
        return Some((statement.sql, values[1..].to_vec()));
    }
    let (sql, bind_count) = planned_statement(kind)?;
    if values.len() != bind_count {
        return None;
    }
    Some((sql, values.to_vec()))
}

fn caller_unit_version_step(kind: &str) -> bool {
    kind == crate::adapters::native_read_sql::CRM_WRITE_ATTACHMENT_ACCOUNT_VERSION_STEP
        || kind == crate::adapters::native_read_sql::CRM_WRITE_ATTACHMENT_OPPORTUNITY_VERSION_STEP
        || kind
            == crate::adapters::native_read_access_sql::CRM_RD_ATTACHMENT_CURRENT_PLAIN
        || kind == crate::adapters::native_read_access_sql::CRM_RD_ATTACHMENT_CURRENT_HR
        || kind
            == crate::adapters::native_read_access_sql::CRM_RD_ATTACHMENT_CURRENT_AUTHORITY
        || kind
            == crate::adapters::native_read_access_sql::CRM_RD_ATTACHMENT_CURRENT_AUTHORITY_HR
}

/// Resolve an allow-listed owner statement. Reads, guard conditions and
/// attachment version-step writes (resolved only from the separate writes
/// registry) share the plan route; unknown kinds are never resolvable.
fn planned_statement(kind: &str) -> Option<(&'static str, usize)> {
    if let Some(read) = crate::adapters::native_read_sql::read_statement(kind) {
        return Some((read.sql, read.bind_count));
    }
    if let Some(guard) = crate::adapters::native_guard_sql::guard_statement(kind) {
        return Some((guard.condition, guard.bind_count));
    }
    crate::adapters::native_read_sql::write_statement(kind)
        .map(|write| (write.sql, write.bind_count))
}

/// Private Company-keyed router for workers with no browser WorkContext.
pub fn native_company_command_router(
    companies: Vec<String>,
    backend: Arc<dyn NativeCommandHttpBackend>,
) -> Result<Router, BusinessError> {
    let pairs = companies
        .into_iter()
        .map(|c| (c, backend.clone()))
        .collect::<BTreeMap<_, _>>();
    if pairs.is_empty() {
        return Err(BusinessError::invalid(
            "CRM_NATIVE_COMMAND_CONFIGURATION_INVALID",
            "Use at least one Company target.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/companies/{company_id}/crm/native-command",
            post(company_write),
        )
        .with_state(Arc::new(AppState {
            targets: BTreeMap::new(),
            companies: pairs,
            plan_executor: None,
        })))
}

pub fn native_command_router(
    targets: Vec<NativeCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    native_command_router_with_plan_executor(targets, None)
}

pub fn native_command_router_with_plan_executor(
    targets: Vec<NativeCommandHttpTarget>,
    plan_executor: Option<Arc<dyn CrmPlanExecutePort>>,
) -> Result<Router, BusinessError> {
    let mut cfg = BTreeMap::new();
    for t in targets {
        if t.host.is_empty()
            || !valid_slug(&t.holding_slug)
            || !valid_origin(&t.origin)
            || cfg
                .insert((t.host.clone(), t.holding_slug.clone()), t)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "CRM_NATIVE_COMMAND_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    if cfg.is_empty() {
        return Err(BusinessError::invalid(
            "CRM_NATIVE_COMMAND_CONFIGURATION_INVALID",
            "Use exact distinct registered Holding targets.",
        ));
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/crm/native-command",
            post(write),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/crm/command-plan",
            post(plan_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/crm/lock-plan",
            post(plan_lock),
        )
        .with_state(Arc::new(AppState {
            targets: cfg,
            companies: BTreeMap::new(),
            plan_executor,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn binds(n: usize) -> Vec<Value> {
        (0..n).map(|i| json!(i)).collect()
    }

    fn with_mode(mode: &str, n: usize) -> Vec<Value> {
        let mut values = vec![json!(mode)];
        values.extend(binds(n));
        values
    }

    fn registered_sql(kind: &str) -> &'static str {
        crate::adapters::native_read_sql::read_statement(kind)
            .expect("registered kind")
            .sql
    }

    #[test]
    fn enforcement_mode_kinds_strip_the_leading_mode_and_select_per_mode_sql() {
        // Family-25: one wire shape per surface — base kind plus the
        // leading mode value — yielding the exact per-mode registered
        // SQL with the mode stripped from the executed binds.
        let pairs = [
            (
                "crm_rd_lead_records",
                "crm_rd_lead_records_filtered",
                7usize,
            ),
            (
                "crm_rd_identity_accounts",
                "crm_rd_identity_accounts_filtered",
                6,
            ),
            (
                "crm_rd_identity_contacts",
                "crm_rd_identity_contacts_filtered",
                6,
            ),
            (
                "crm_rd_identity_guest_links",
                "crm_rd_identity_guest_links_filtered",
                8,
            ),
        ];
        for (base, filtered_kind, count) in pairs {
            let (sql, values) =
                planned_read(base, &with_mode("disabled", count)).expect("disabled plan");
            assert_eq!(sql, registered_sql(base), "{base} disabled bytes");
            assert_eq!(values, binds(count), "{base} disabled binds stripped");
            for mode in ["shadow", "enforced"] {
                let (sql, values) =
                    planned_read(base, &with_mode(mode, count)).expect("filtered plan");
                assert_eq!(sql, registered_sql(filtered_kind), "{base} {mode} bytes");
                assert_eq!(values, binds(count), "{base} {mode} binds stripped");
            }
            // Missing mode, non-string mode, unknown mode and wrong
            // executed-bind counts never plan.
            assert!(
                planned_read(base, &binds(count)).is_none(),
                "{base} no mode"
            );
            assert!(planned_read(base, &[]).is_none(), "{base} empty");
            let mut numeric = vec![json!(1)];
            numeric.extend(binds(count));
            assert!(
                planned_read(base, &numeric).is_none(),
                "{base} numeric mode"
            );
            assert!(
                planned_read(base, &with_mode("bogus", count)).is_none(),
                "{base} bogus mode"
            );
            assert!(
                planned_read(base, &with_mode("enforced", count - 1)).is_none(),
                "{base} short binds"
            );
            assert!(
                planned_read(base, &with_mode("enforced", count + 1)).is_none(),
                "{base} long binds"
            );
        }
    }

    #[test]
    fn non_mode_kinds_keep_the_exact_count_echo() {
        let values = vec![json!("activity-1"), json!("company")];
        let (sql, planned) =
            planned_read("crm_rd_collab_notification_lead", &values).expect("legacy plan");
        assert_eq!(sql, registered_sql("crm_rd_collab_notification_lead"));
        assert_eq!(planned, values);
        assert!(planned_read("crm_rd_collab_notification_lead", &values[..1]).is_none());
        // A filtered kind planned by name keeps its exact-count echo for
        // owner-internal consumers.
        let filtered_values = binds(7);
        let (sql, planned) =
            planned_read("crm_rd_lead_records_filtered", &filtered_values).expect("direct plan");
        assert_eq!(sql, registered_sql("crm_rd_lead_records_filtered"));
        assert_eq!(planned, filtered_values);
        assert!(planned_read("crm_rd_not_registered", &values).is_none());
    }

    struct ProbeBackend {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl NativeCommandHttpBackend for ProbeBackend {
        fn execute<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(request.command.kind.clone());
                Ok(json!({}))
            })
        }
    }

    struct ProbeExecutor {
        seen: Arc<std::sync::Mutex<Vec<String>>>,
        result: Value,
        deny: bool,
    }

    impl CrmPlanExecutePort for ProbeExecutor {
        fn execute_plan<'a>(&'a self, request: CrmPlanExecuteRequest<'a>) -> CrmPlanExecuteFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!("{}|{}|{}|{}", request.host, request.holding_slug, request.kind, serde_json::to_string(request.values).unwrap_or_default()));
                if self.deny {
                    return Err(BusinessError::new(FailureKind::Forbidden, "PLAN_DENIED", "Denied."));
                }
                Ok(self.result.clone())
            })
        }

        fn validate_plan<'a>(&'a self, request: CrmPlanExecuteRequest<'a>) -> CrmPlanExecuteFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!("validate|{}|{}|{}|{}", request.host, request.holding_slug, request.kind, serde_json::to_string(request.values).unwrap_or_default()));
                if self.deny {
                    return Err(BusinessError::new(FailureKind::Forbidden, "PLAN_DENIED", "Denied."));
                }
                Ok(json!({}))
            })
        }
    }

    fn plan_state(plan_executor: Option<Arc<dyn CrmPlanExecutePort>>) -> (Arc<AppState>, Arc<std::sync::Mutex<Vec<String>>>) {
        let backend_seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut targets = BTreeMap::new();
        targets.insert(
            ("acme.example.test".to_owned(), "acme".to_owned()),
            NativeCommandHttpTarget {
                host: "acme.example.test".to_owned(),
                holding_slug: "acme".to_owned(),
                origin: "https://acme.example.test".to_owned(),
                backend: Arc::new(ProbeBackend { seen: backend_seen.clone() }),
            },
        );
        (Arc::new(AppState { targets, companies: BTreeMap::new(), plan_executor }), backend_seen)
    }

    fn make_executor(result: Value, deny: bool) -> (Arc<dyn CrmPlanExecutePort>, Arc<std::sync::Mutex<Vec<String>>>) {
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        (Arc::new(ProbeExecutor { seen: seen.clone(), result, deny }), seen)
    }

    fn post_plan(host: &str, origin: Option<&str>, body: &str) -> Request {
        use erpx_platform_runtime_server::public::http_support::body::Body;
        let mut builder = Request::builder().method("POST").uri("/api/v1/holdings/acme/crm/command-plan").header(header::HOST, host).header(header::CONTENT_TYPE, "application/json");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    async fn planned_with(state: Arc<AppState>, slug: &str, request: Request) -> (u16, Value) {
        let response = plan_read(State(state), Path(slug.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    async fn locked_with(state: Arc<AppState>, slug: &str, request: Request) -> (u16, Value) {
        let response = plan_lock(State(state), Path(slug.to_owned()), request).await;
        let status = response.status().as_u16();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }

    #[tokio::test]
    async fn executed_read_returns_rows_with_full_payload() {
        let (executor, seen) = make_executor(json!({"rows": [{"lead_id": "lead-1"}]}), false);
        let (state, backend_seen) = plan_state(Some(executor));
        let body = r#"{"kind":"crm_rd_collab_notification_lead","values":["activity-1","company-1"]}"#;
        let (status, payload) = planned_with(state, "acme", post_plan("acme.example.test", Some("https://acme.example.test"), body)).await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["lead_id"], "lead-1");
        assert_eq!(payload["data"]["statements"][0]["sql"], "SELECT lead_id FROM crm_lead_activities WHERE id=? AND company_id=?");
        assert_eq!(payload["data"]["statements"][0]["values"], json!(["activity-1", "company-1"]));
        assert_eq!(seen.lock().unwrap().as_slice(), ["acme.example.test|acme|crm_rd_collab_notification_lead|[\"activity-1\",\"company-1\"]"]);
        assert!(backend_seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn executed_guard_write_and_mode_execute_with_raw_values() {
        let (executor, seen) = make_executor(json!({"rows": [{"allowed": true}]}), false);
        let (state, _) = plan_state(Some(executor));
        let guard_body = r#"{"kind":"crm_guard_workflow_context","values":["s","c","u","a",1,1]}"#;
        let (status, payload) = planned_with(state.clone(), "acme", post_plan("acme.example.test", Some("https://acme.example.test"), guard_body)).await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["allowed"], true);
        assert!(payload["data"]["statements"][0]["sql"].as_str().is_some());
        let (executor, seen_write) = make_executor(json!({"affected": 1}), false);
        let (state, _) = plan_state(Some(executor));
        let write_body = r#"{"kind":"crm_write_command_assertion_clear","values":["cmd-1"]}"#;
        let (status, payload) = planned_with(state, "acme", post_plan("acme.example.test", Some("https://acme.example.test"), write_body)).await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["affected"], 1);
        assert_eq!(payload["data"]["statements"][0]["values"], json!(["cmd-1"]));
        assert_eq!(seen_write.lock().unwrap().len(), 1);
        let (executor, seen_mode) = make_executor(json!({"rows": []}), false);
        let (state, _) = plan_state(Some(executor));
        let mut mode_values = vec![json!("disabled")];
        mode_values.extend(binds(7));
        let mode_body = serde_json::json!({"kind": "crm_rd_lead_records", "values": mode_values}).to_string();
        let (status, payload) = planned_with(state, "acme", post_plan("acme.example.test", Some("https://acme.example.test"), &mode_body)).await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["rows"], json!([]));
        assert_eq!(payload["data"]["statements"][0]["values"], json!(binds(7)));
        let recorded = seen_mode.lock().unwrap();
        assert_eq!(recorded.len(), 1);
        assert!(recorded[0].contains("\"disabled\""), "{}", recorded[0]);
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn attachment_version_steps_validate_without_executing() {
        for (kind, sql, validate_seen) in [
            (
                "crm_write_attachment_account_version_step",
                "UPDATE crm_accounts SET version=version+1,updated_at=? WHERE id=? AND version=?",
                "validate|acme.example.test|acme|crm_write_attachment_account_version_step|[111,\"target-1\",3]",
            ),
            (
                "crm_write_attachment_opportunity_version_step",
                "UPDATE crm_opportunities SET version=version+1,updated_at=? WHERE id=? AND version=?",
                "validate|acme.example.test|acme|crm_write_attachment_opportunity_version_step|[111,\"target-1\",3]",
            ),
        ] {
            let (executor, seen) = make_executor(json!({"affected": 1}), false);
            let (state, backend_seen) = plan_state(Some(executor));
            let body = serde_json::json!({"kind": kind, "values": [111, "target-1", 3]}).to_string();
            let (status, payload) = planned_with(state.clone(), "acme", post_plan("acme.example.test", Some("https://acme.example.test"), &body)).await;
            assert_eq!(status, 200, "{payload}");
            assert_eq!(payload["data"]["statements"][0]["sql"], sql);
            assert_eq!(payload["data"]["statements"][0]["values"], json!([111, "target-1", 3]));
            assert!(payload["data"].get("affected").is_none(), "{payload}");
            assert!(payload["data"].get("rows").is_none(), "{payload}");
            assert_eq!(seen.lock().unwrap().as_slice(), [validate_seen]);
            assert!(backend_seen.lock().unwrap().is_empty());
            let short_body = serde_json::json!({"kind": kind, "values": [111, "target-1"]}).to_string();
            let (status, _) = planned_with(state.clone(), "acme", post_plan("acme.example.test", Some("https://acme.example.test"), &short_body)).await;
            assert_eq!(status, 422);
            assert_eq!(seen.lock().unwrap().len(), 1);
        }
        let (executor, seen_deny) = make_executor(json!({"affected": 1}), true);
        let (state, _) = plan_state(Some(executor));
        let body = r#"{"kind":"crm_write_attachment_account_version_step","values":[111,"target-1",3]}"#;
        let (status, payload) = planned_with(state, "acme", post_plan("acme.example.test", Some("https://acme.example.test"), body)).await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
        assert!(payload.get("data").is_none(), "{payload}");
        assert_eq!(seen_deny.lock().unwrap().as_slice(), ["validate|acme.example.test|acme|crm_write_attachment_account_version_step|[111,\"target-1\",3]"]);
    }

    #[tokio::test]
    async fn attachment_current_reads_validate_without_executing() {
        for (kind, count) in [
            (
                crate::adapters::native_read_access_sql::CRM_RD_ATTACHMENT_CURRENT_PLAIN,
                19usize,
            ),
            (
                crate::adapters::native_read_access_sql::CRM_RD_ATTACHMENT_CURRENT_HR,
                23,
            ),
            (
                crate::adapters::native_read_access_sql::CRM_RD_ATTACHMENT_CURRENT_AUTHORITY,
                25,
            ),
            (
                crate::adapters::native_read_access_sql::CRM_RD_ATTACHMENT_CURRENT_AUTHORITY_HR,
                29,
            ),
        ] {
            assert!(caller_unit_version_step(kind), "{kind}");
            let (executor, seen) = make_executor(json!({"rows": [{"?column?": 1}]}), false);
            let (state, backend_seen) = plan_state(Some(executor));
            let values = binds(count);
            let body = serde_json::json!({"kind": kind, "values": values}).to_string();
            let (status, payload) = planned_with(
                state.clone(),
                "acme",
                post_plan("acme.example.test", Some("https://acme.example.test"), &body),
            )
            .await;
            assert_eq!(status, 200, "{payload}");
            assert_eq!(
                payload["data"]["statements"][0]["sql"].as_str(),
                Some(registered_sql(kind))
            );
            assert_eq!(payload["data"]["statements"][0]["values"], json!(values));
            assert!(payload["data"].get("rows").is_none(), "{payload}");
            assert!(payload["data"].get("affected").is_none(), "{payload}");
            assert_eq!(
                seen.lock().unwrap().as_slice(),
                [format!(
                    "validate|acme.example.test|acme|{kind}|{}",
                    serde_json::to_string(&values).unwrap()
                )]
            );
            assert!(backend_seen.lock().unwrap().is_empty());
            let short =
                serde_json::json!({"kind": kind, "values": binds(count - 1)}).to_string();
            let (status, _) = planned_with(
                state.clone(),
                "acme",
                post_plan("acme.example.test", Some("https://acme.example.test"), &short),
            )
            .await;
            assert_eq!(status, 422);
            let (status, _) = planned_with(
                state.clone(),
                "acme",
                post_plan("other.example.test", Some("https://acme.example.test"), &body),
            )
            .await;
            assert_eq!(status, 404);
            let (status, payload) = planned_with(
                state.clone(),
                "acme",
                post_plan("acme.example.test", Some("https://evil.example.test"), &body),
            )
            .await;
            assert_eq!(status, 403, "{payload}");
            assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN");
            assert_eq!(seen.lock().unwrap().len(), 1);
        }
        assert!(!caller_unit_version_step("crm_rd_attachment_account_image"));
        assert!(!caller_unit_version_step("crm_rd_attachment_current_bogus"));
        let kind = crate::adapters::native_read_access_sql::CRM_RD_ATTACHMENT_CURRENT_AUTHORITY;
        let (executor, seen_deny) = make_executor(json!({"rows": []}), true);
        let (state, _) = plan_state(Some(executor));
        let body = serde_json::json!({"kind": kind, "values": binds(25)}).to_string();
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), &body),
        )
        .await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
        assert!(payload.get("data").is_none(), "{payload}");
        assert_eq!(
            seen_deny.lock().unwrap().as_slice(),
            [format!(
                "validate|acme.example.test|acme|{kind}|{}",
                serde_json::to_string(&binds(25)).unwrap()
            )]
        );
        let (state, _) = plan_state(None);
        let (status, payload) = planned_with(
            state,
            "acme",
            post_plan("acme.example.test", Some("https://acme.example.test"), &body),
        )
        .await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "CRM_PLAN_EXECUTE_UNAVAILABLE");
        assert!(payload.get("data").is_none(), "{payload}");
    }

    #[tokio::test]
    async fn lock_plan_validates_without_executing() {
        let (executor, seen) = make_executor(json!({"rows": [{"session_id": "s1"}]}), false);
        let (state, backend_seen) = plan_state(Some(executor));
        let body = r#"{"kind":"crm_lock_workflow_active_context","values":["s1","c1"]}"#;
        let (status, payload) = locked_with(state.clone(), "acme", post_plan("acme.example.test", Some("https://acme.example.test"), body)).await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["statements"][0]["sql"], "SELECT session_id FROM active_work_contexts WHERE session_id=? AND company_id=? FOR UPDATE");
        assert_eq!(payload["data"]["statements"][0]["values"], json!(["s1", "c1"]));
        assert!(payload["data"].get("rows").is_none(), "{payload}");
        assert!(payload["data"].get("affected").is_none(), "{payload}");
        assert_eq!(seen.lock().unwrap().as_slice(), ["validate|acme.example.test|acme|crm_lock_workflow_active_context|[\"s1\",\"c1\"]"]);
        assert!(backend_seen.lock().unwrap().is_empty());
        let (executor, seen_table) = make_executor(json!({"affected": 0}), false);
        let (state, _) = plan_state(Some(executor));
        let table_body = r#"{"kind":"crm_lock_purchase_sources","values":[]}"#;
        let (status, payload) = locked_with(state.clone(), "acme", post_plan("acme.example.test", Some("https://acme.example.test"), table_body)).await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(payload["data"]["statements"][0]["sql"], crate::adapters::native_lock_sql::lock_statement(crate::adapters::native_lock_sql::CRM_LOCK_PURCHASE_SOURCES).unwrap().sql);
        assert_eq!(payload["data"]["statements"][0]["values"], json!([]));
        assert!(payload["data"].get("affected").is_none(), "{payload}");
        assert!(payload["data"].get("rows").is_none(), "{payload}");
        assert_eq!(seen_table.lock().unwrap().as_slice(), ["validate|acme.example.test|acme|crm_lock_purchase_sources|[]"]);
        for body in [
            r#"{"kind":"crm_lock_workflow_active_context","values":["only"]}"#,
            r#"{"kind":"crm_lock_not_registered","values":[]}"#,
            r#"{"kind":"crm_lock_purchase_sources","values":["x"]}"#,
        ] {
            let (status, _) = locked_with(state.clone(), "acme", post_plan("acme.example.test", Some("https://acme.example.test"), body)).await;
            assert_eq!(status, 422, "{body}");
        }
        assert_eq!(seen_table.lock().unwrap().len(), 1);
        let (executor, seen_deny) = make_executor(json!({"rows": []}), true);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = locked_with(state, "acme", post_plan("acme.example.test", Some("https://acme.example.test"), table_body)).await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
        assert!(payload.get("data").is_none(), "{payload}");
        assert_eq!(seen_deny.lock().unwrap().as_slice(), ["validate|acme.example.test|acme|crm_lock_purchase_sources|[]"]);
    }

    #[tokio::test]
    async fn fragments_unknown_kinds_and_wrong_arity_never_execute() {
        let (executor, seen) = make_executor(json!({"rows": [{"id": "x"}]}), false);
        let (state, _) = plan_state(Some(executor));
        for body in [
            r#"{"kind":"crm_rd_source_scope_records","values":[]}"#,
            r#"{"kind":"crm_rd_source_scope_records","values":["x"]}"#,
            r#"{"kind":"crm_rd_select_body_head","values":[]}"#,
            r#"{"kind":"crm_rd_not_registered","values":["x"]}"#,
            r#"{"kind":"crm_rd_collab_notification_lead","values":["only"]}"#,
            r#"{"kind":"SELECT * FROM crm_leads","values":["x"]}"#,
        ] {
            let (status, _) = planned_with(state.clone(), "acme", post_plan("acme.example.test", Some("https://acme.example.test"), body)).await;
            assert_eq!(status, 422, "{body}");
        }
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn authorization_gates_precede_execution() {
        let (executor, seen) = make_executor(json!({"rows": [{"id": "x"}]}), false);
        let (state, _) = plan_state(Some(executor));
        let body = r#"{"kind":"crm_rd_collab_notification_lead","values":["a","c"]}"#;
        let (status, _) = planned_with(state.clone(), "acme", post_plan("other.example.test", Some("https://acme.example.test"), body)).await;
        assert_eq!(status, 404);
        let (status, _) = planned_with(state.clone(), "unknown", post_plan("acme.example.test", Some("https://acme.example.test"), body)).await;
        assert_eq!(status, 404);
        let (status, payload) = planned_with(state.clone(), "acme", post_plan("acme.example.test", Some("https://evil.example.test"), body)).await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN");
        assert!(seen.lock().unwrap().is_empty());
        let lock_body = r#"{"kind":"crm_lock_purchase_sources","values":[]}"#;
        let (status, _) = locked_with(state.clone(), "acme", post_plan("other.example.test", Some("https://acme.example.test"), lock_body)).await;
        assert_eq!(status, 404);
        let (status, _) = locked_with(state.clone(), "unknown", post_plan("acme.example.test", Some("https://acme.example.test"), lock_body)).await;
        assert_eq!(status, 404);
        let (status, payload) = locked_with(state.clone(), "acme", post_plan("acme.example.test", Some("https://evil.example.test"), lock_body)).await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN");
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn executor_denial_and_invalid_rows_fail_closed() {
        let body = r#"{"kind":"crm_rd_collab_notification_lead","values":["a","c"]}"#;
        let (executor, seen) = make_executor(json!({"rows": [{"id": "x"}]}), true);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = planned_with(state, "acme", post_plan("acme.example.test", Some("https://acme.example.test"), body)).await;
        assert_eq!(status, 403, "{payload}");
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
        assert!(payload["data"].get("rows").is_none());
        assert_eq!(seen.lock().unwrap().len(), 1);
        let (executor, _) = make_executor(json!({"rows": [1, 2]}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, payload) = planned_with(state, "acme", post_plan("acme.example.test", Some("https://acme.example.test"), body)).await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "CRM_PLAN_EXECUTE_UNAVAILABLE");
        let oversized = Value::Array(vec![json!({"id": 1}); crate::adapters::crm_plan_execute::MAX_ROWS + 1]);
        let (executor, _) = make_executor(json!({"rows": oversized}), false);
        let (state, _) = plan_state(Some(executor));
        let (status, _) = planned_with(state, "acme", post_plan("acme.example.test", Some("https://acme.example.test"), body)).await;
        assert_eq!(status, 503);
    }

    #[tokio::test]
    async fn without_executor_plan_routes_fail_closed() {
        let (state, _) = plan_state(None);
        let body = r#"{"kind":"crm_rd_collab_notification_lead","values":["a","c"]}"#;
        let (status, payload) = planned_with(state.clone(), "acme", post_plan("acme.example.test", Some("https://acme.example.test"), body)).await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "CRM_PLAN_EXECUTE_UNAVAILABLE");
        assert!(payload.get("data").is_none(), "{payload}");
        let lock_body = r#"{"kind":"crm_lock_purchase_sources","values":[]}"#;
        let (status, payload) = locked_with(state.clone(), "acme", post_plan("acme.example.test", Some("https://acme.example.test"), lock_body)).await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "CRM_PLAN_EXECUTE_UNAVAILABLE");
        assert!(payload.get("data").is_none(), "{payload}");
        let step_body = r#"{"kind":"crm_write_attachment_opportunity_version_step","values":[111,"target-1",3]}"#;
        let (status, payload) = planned_with(state, "acme", post_plan("acme.example.test", Some("https://acme.example.test"), step_body)).await;
        assert_eq!(status, 503, "{payload}");
        assert_eq!(payload["error"]["code"], "CRM_PLAN_EXECUTE_UNAVAILABLE");
        assert!(payload.get("data").is_none(), "{payload}");
    }

    #[tokio::test]
    async fn oversized_text_values_rejected_in_scalars_before_execution() {
        let (executor, seen) = make_executor(json!({"rows": []}), false);
        let (state, _) = plan_state(Some(executor));
        let limit = crate::domain::native_command::MAX_VALUE_SCALARS;
        let at_limit = serde_json::json!({"kind": "crm_rd_collab_notification_lead", "values": ["\u{1f600}".repeat(limit - 2), "company-1"]}).to_string();
        let (status, payload) = planned_with(state.clone(), "acme", post_plan("acme.example.test", Some("https://acme.example.test"), &at_limit)).await;
        assert_eq!(status, 200, "{payload}");
        assert_eq!(seen.lock().unwrap().len(), 1);
        let over_limit = serde_json::json!({"kind": "crm_rd_collab_notification_lead", "values": ["\u{00e9}".repeat(limit - 1), "company-1"]}).to_string();
        let (status, payload) = planned_with(state.clone(), "acme", post_plan("acme.example.test", Some("https://acme.example.test"), &over_limit)).await;
        assert_eq!(status, 422, "{payload}");
        assert_eq!(seen.lock().unwrap().len(), 1);
    }

    #[test]
    fn slug_bound_counts_unicode_scalars_before_ascii_shape() {
        assert!(valid_slug(&"a".repeat(128)));
        assert!(!valid_slug(&"a".repeat(129)));
        assert!(!valid_slug(&"\u{00e9}".repeat(128)));
    }
}
