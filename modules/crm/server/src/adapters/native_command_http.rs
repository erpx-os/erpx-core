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
struct AppState {
    targets: BTreeMap<(String, String), NativeCommandHttpTarget>,
    companies: BTreeMap<String, Arc<dyn NativeCommandHttpBackend>>,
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
        && s.len() <= 128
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
fn decode(raw: Value) -> Result<NativeCommand, BusinessError> {
    let c: NativeCommand = serde_json::from_value(raw).map_err(|_| invalid())?;
    if c.kind.is_empty()
        || c.kind.len() > 120
        || c.values.is_empty()
        || c.values.len() > 64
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
    if c.kind.is_empty() || c.kind.len() > 120 || c.values.is_empty() || c.values.len() > 64 {
        return Err(invalid());
    }
    Ok(c)
}

/// Browser-facing caller-unit read plan. The kind is resolved against the
/// owner's native read and guard registries; the exact SQL is returned for the
/// caller to prepare and run on its own already-open unit. No SQL is accepted
/// from the wire, no write ledger is touched and nothing is executed here.
async fn plan_read(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let _target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        let command = read_command(value)?;
        let (sql, values) = planned_read(&command.kind, &command.values).ok_or_else(invalid)?;
        Ok(serde_json::json!({
            "statements": [{ "sql": sql, "values": values }]
        }))
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({ "data": data })),
        Err(error) => error_response(error),
    }
}

/// Plan a fixed caller-unit lock. The owner returns the registered statement
/// and the caller executes it on its already-open unit, preserving the caller's
/// transaction and lock order.
async fn plan_lock(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let _target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let command: NativeCommand = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if !command.kind.starts_with("crm_lock_")
            || command.kind.len() > 120
            || command.values.len() > 64
        {
            return Err(invalid());
        }
        let lock =
            crate::adapters::native_lock_sql::lock_statement(&command.kind).ok_or_else(invalid)?;
        if command.values.len() != lock.bind_count {
            return Err(invalid());
        }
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
        })))
}

pub fn native_command_router(
    targets: Vec<NativeCommandHttpTarget>,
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
}
