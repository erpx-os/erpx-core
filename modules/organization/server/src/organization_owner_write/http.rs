//! Single native axum command ingress for all Organization owner writes.
//!
//! Transport facts only: exact registered Host/Holding target, exact browser
//! origin for mutations, one Idempotency-Key, a typed allow-listed `kind` and
//! bounded positional values. The router never supplies SQL text or mints an
//! actor; composition resolves the current session/authority and runs the
//! owner executor on one serializable unit with receipt/audit/outbox.
use crate::organization_owner_write::adapter::{
    admit_caller_receipt, is_dynamic_guard, lock_supported, owner_statement, plan_dynamic_guard,
    statement_supported, supported, unbound_statement_supported, CallerReceiptEnvelope,
    OwnerWriteResult, COMMAND_RECEIPT,
};
use crate::organization_owner_write::plan_execute::{
    resolves, unavailable as plan_unavailable, MAX_ROWS,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

/// One owner write command. `kind` is an owner allow-list discriminator and
/// `values` are positional arguments; caller input never carries SQL text.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OwnerWriteCommand {
    pub kind: String,
    pub values: Vec<serde_json::Value>,
    #[serde(default)]
    pub now: i64,
    /// `execute` (default) runs the write and ledger on the owner unit.
    /// `statement` returns authoritative owner SQL for a caller that must keep
    /// it inside its own cross-owner transaction.
    #[serde(default)]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// Optional caller receipt envelope for the ledger-only `command.receipt`
    /// kind. All fields are required together and validated before any I/O;
    /// legacy kinds must omit it entirely.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelope: Option<CallerReceiptEnvelope>,
}

impl OwnerWriteCommand {
    pub fn statement_mode(&self) -> bool {
        self.mode.as_deref() == Some("statement")
    }

    pub fn assertion_mode(&self) -> bool {
        self.mode.as_deref() == Some("assertion")
    }
}

/// One unbound statement plan. Only the closed lock and zero-Company system
/// read kinds are accepted; the route returns SQL text and never executes it.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UnboundStatementCommand {
    pub kind: String,
    #[serde(default)]
    pub values: Vec<serde_json::Value>,
}

fn decode_unbound(raw: serde_json::Value) -> Result<UnboundStatementCommand, BusinessError> {
    let command: UnboundStatementCommand =
        serde_json::from_value(raw).map_err(|_| malformed())?;
    if command.values.len() > 64 || !unbound_statement_supported(&command.kind) {
        return Err(malformed());
    }
    Ok(command)
}

pub type OwnerWriteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<OwnerWriteResult, BusinessError>> + Send + 'a>>;

pub struct OwnerWriteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: &'a OwnerWriteCommand,
    pub key: &'a CommandKey,
}

/// Composition-owned session/authority/unit adapter.
pub trait OrganizationOwnerWriteBackend: Send + Sync {
    fn write<'a>(&'a self, request: OwnerWriteRequest<'a>) -> OwnerWriteFuture<'a>;
}

pub type OrganizationPlanExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;

pub struct OrganizationPlanExecuteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub values: &'a [serde_json::Value],
    pub sql: Option<&'a str>,
}

pub trait OrganizationPlanExecutePort: Send + Sync {
    fn execute_plan<'a>(
        &'a self,
        request: OrganizationPlanExecuteRequest<'a>,
    ) -> OrganizationPlanExecuteFuture<'a>;
}

pub struct OrganizationOwnerWriteTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn OrganizationOwnerWriteBackend>,
}

struct AppState {
    targets: BTreeMap<(String, String), OrganizationOwnerWriteTarget>,
    company_targets: BTreeMap<String, Arc<dyn OrganizationOwnerWriteBackend>>,
    /// Test/worker fallback for a Company created after server start. The
    /// owner SQL still checks the Company and authority facts.
    default_company: Option<Arc<dyn OrganizationOwnerWriteBackend>>,
    default_statement_only: bool,
    plan_executor: Option<Arc<dyn OrganizationPlanExecutePort>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "ORGANIZATION_OWNER_WRITE_INVALID",
        "Use one bounded organization owner write.",
    )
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
        "ORGANIZATION_OWNER_WRITE_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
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
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
            && port.is_none_or(|port| {
                (1..=5).contains(&port.len())
                    && port.bytes().all(|byte| byte.is_ascii_digit())
                    && port.parse::<u16>().is_ok_and(|value| value > 0)
            })
    })
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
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

fn target<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a OrganizationOwnerWriteTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    let target = state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)?;
    let origin = unique_header(headers, ORIGIN_HEADER)?.ok_or_else(forbidden)?;
    if origin != target.origin {
        return Err(forbidden());
    }
    Ok(target)
}

fn decode(raw: serde_json::Value) -> Result<OwnerWriteCommand, BusinessError> {
    let mut command: OwnerWriteCommand = serde_json::from_value(raw).map_err(|_| malformed())?;
    if command.values.len() > 64 {
        return Err(malformed());
    }
    if command.kind == COMMAND_RECEIPT {
        if command.statement_mode() || command.assertion_mode() {
            return Err(malformed());
        }
        let envelope = command.envelope.take().ok_or_else(malformed)?;
        admit_caller_receipt(&envelope).map_err(|_| malformed())?;
        command.values = vec![
            serde_json::Value::String(envelope.operation),
            serde_json::Value::String(envelope.record_id),
            serde_json::Value::String(envelope.request_hash),
            serde_json::Value::String(
                serde_json::to_string(&envelope.result).map_err(|_| malformed())?,
            ),
            serde_json::Value::String(
                serde_json::to_string(&envelope.authority).map_err(|_| malformed())?,
            ),
        ];
    } else if command.envelope.is_some() {
        return Err(malformed());
    } else if command.assertion_mode() {
        if !is_dynamic_guard(&command.kind) || command.values.is_empty() {
            return Err(malformed());
        }
        let key = command.key.as_deref().ok_or_else(malformed)?;
        let step = command.step.as_deref().ok_or_else(malformed)?;
        if key.is_empty()
            || key.chars().count() > 200
            || step.is_empty()
            || step.chars().count() > 120
        {
            return Err(malformed());
        }
    } else if command.statement_mode() {
        // Read and caller-unit lock plans may be zero-bind. The owner
        // `owner_statement` arity check stays the final fail-closed gate.
        if !statement_supported(&command.kind) {
            return Err(malformed());
        }
    } else if !supported(&command.kind) || command.values.is_empty() {
        return Err(malformed());
    }
    Ok(command)
}

fn mutation_key(headers: &HeaderMap) -> Result<CommandKey, BusinessError> {
    unique_header(headers, KEY_HEADER)?
        .ok_or_else(|| {
            BusinessError::invalid(
                "COMMAND_KEY_REQUIRED",
                "Use a valid Idempotency-Key for this action.",
            )
        })
        .and_then(CommandKey::new)
}

async fn bounded_body(request: Request) -> Result<serde_json::Value, BusinessError> {
    if request.uri().query().is_some() {
        return Err(malformed());
    }
    let body = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| malformed())?;
    let body: serde_json::Value = serde_json::from_slice(&body).map_err(|_| malformed())?;
    if !body.is_object() {
        return Err(malformed());
    }
    Ok(body)
}

/// The one owner-write router. The composition root mounts it after supplying
/// exact registered Holding targets and a backend that resolves the session,
/// authority and serializable owner unit. System/worker callers that hold only
/// a Company id use the company-keyed route built by
/// [`organization_owner_write_company_router`].
pub fn organization_owner_write_router(
    targets: Vec<OrganizationOwnerWriteTarget>,
) -> Result<Router, BusinessError> {
    organization_owner_write_router_with_plan_executor(targets, None)
}

pub fn organization_owner_write_router_with_plan_executor(
    targets: Vec<OrganizationOwnerWriteTarget>,
    plan_executor: Option<Arc<dyn OrganizationPlanExecutePort>>,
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
            "/api/v1/holdings/{holding_slug}/organization/owner-write",
            post(write),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
            company_targets: BTreeMap::new(),
            default_company: None,
            default_statement_only: false,
            plan_executor,
        })))
}

/// Company-keyed system route for workers holding a Company id but no browser
/// WorkContext. Reachable only on the private native API.
pub fn organization_owner_write_company_router(
    pairs: Vec<(String, Arc<dyn OrganizationOwnerWriteBackend>)>,
) -> Result<Router, BusinessError> {
    organization_owner_write_company_router_with_default(pairs, None)
}

pub fn organization_owner_write_company_router_with_default(
    pairs: Vec<(String, Arc<dyn OrganizationOwnerWriteBackend>)>,
    default_company: Option<Arc<dyn OrganizationOwnerWriteBackend>>,
) -> Result<Router, BusinessError> {
    organization_owner_write_company_router_with_plan_executor(pairs, default_company, None)
}

pub fn organization_owner_write_company_router_with_default_statement_only(
    pairs: Vec<(String, Arc<dyn OrganizationOwnerWriteBackend>)>,
    default_company: Option<Arc<dyn OrganizationOwnerWriteBackend>>,
    default_statement_only: bool,
) -> Result<Router, BusinessError> {
    company_router(pairs, default_company, default_statement_only, None)
}

pub fn organization_owner_write_company_router_with_plan_executor(
    pairs: Vec<(String, Arc<dyn OrganizationOwnerWriteBackend>)>,
    default_company: Option<Arc<dyn OrganizationOwnerWriteBackend>>,
    plan_executor: Option<Arc<dyn OrganizationPlanExecutePort>>,
) -> Result<Router, BusinessError> {
    company_router(pairs, default_company, false, plan_executor)
}

fn company_router(
    pairs: Vec<(String, Arc<dyn OrganizationOwnerWriteBackend>)>,
    default_company: Option<Arc<dyn OrganizationOwnerWriteBackend>>,
    default_statement_only: bool,
    plan_executor: Option<Arc<dyn OrganizationPlanExecutePort>>,
) -> Result<Router, BusinessError> {
    let mut company_targets = BTreeMap::new();
    for (company, backend) in pairs {
        if company.is_empty() || company.chars().count() > 200 || company_targets.insert(company, backend).is_some() {
            return Err(configuration_invalid());
        }
    }
    if company_targets.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Router::new()
        .route(
            "/api/v1/companies/{company_id}/organization/owner-write",
            post(write_company),
        )
        .route(
            "/api/v1/organization/owner-write-plan",
            post(plan_unbound_statement),
        )
        .with_state(Arc::new(AppState {
            targets: BTreeMap::new(),
            company_targets,
            default_company,
            default_statement_only,
            plan_executor,
        })))
}

fn assertion_plan(command: &OwnerWriteCommand) -> Result<serde_json::Value, BusinessError> {
    let key = command.key.as_deref().ok_or_else(malformed)?;
    let step = command.step.as_deref().ok_or_else(malformed)?;
    let (sql, values) =
        plan_dynamic_guard(&command.kind, key, step, &command.values).ok_or_else(malformed)?;
    Ok(serde_json::json!({
        "kind": command.kind,
        "rows": 0,
        "version": 1,
        "sql": sql,
        "values": values,
    }))
}

async fn write_company(
    State(state): State<Arc<AppState>>,
    Path(company): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let mut headers = request.headers().clone();
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_str(&company).map_err(|_| malformed())?,
        );
        let headers = headers;
        let raw = bounded_body(request).await;
        let statement = matches!(
            raw.as_ref(),
            Ok(value) if value.get("mode").and_then(serde_json::Value::as_str) == Some("statement")
        );
        let backend = state
            .company_targets
            .get(&company)
            .or_else(|| {
                if state.default_statement_only && !statement {
                    None
                } else {
                    state.default_company.as_ref()
                }
            })
            .ok_or_else(missing)?;
        let key = mutation_key(&headers)?;
        let command = decode(raw?)?;
        if command.assertion_mode() {
            Ok(assertion_plan(&command)?)
        } else {
            let result = backend
                .write(OwnerWriteRequest {
                    host: "",
                    holding_slug: "",
                    headers: &headers,
                    command: &command,
                    key: &key,
                })
                .await?;
            Ok(serde_json::to_value(&result).map_err(|_| malformed())?)
        }
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

fn validated_executed(executed: serde_json::Value) -> Result<serde_json::Value, BusinessError> {
    let object = executed.as_object().ok_or_else(plan_unavailable)?;
    if let Some(rows) = object.get("rows") {
        let valid = rows.as_array().is_some_and(|items| {
            items.len() <= MAX_ROWS && items.iter().all(serde_json::Value::is_object)
        });
        if !valid {
            return Err(plan_unavailable());
        }
    }
    if let Some(affected) = object.get("affected") {
        if !affected.is_number() {
            return Err(plan_unavailable());
        }
    }
    if !object.contains_key("rows") && !object.contains_key("affected") {
        return Err(plan_unavailable());
    }
    Ok(executed)
}

/// Plan one allow-listed unbound statement without a Company context. The
/// route is mounted on the private company router; it returns only owner SQL
/// and positional values and never touches a database.
async fn plan_unbound_statement(
    State(state): State<Arc<AppState>>,
    request: Request,
) -> Response {
    let result = async {
        let headers = request.headers().clone();
        let command = decode_unbound(bounded_body(request).await?)?;
        let (sql, values) = owner_statement(&command.kind, &command.values)?;
        let mut data = serde_json::json!({"sql": sql, "values": values});
        if let Some(executor) = &state.plan_executor {
            if resolves(&command.kind) && !lock_supported(&command.kind) {
                let executed = executor
                    .execute_plan(OrganizationPlanExecuteRequest {
                        host: "",
                        holding_slug: "",
                        headers: &headers,
                        kind: &command.kind,
                        values: &values,
                        sql: None,
                    })
                    .await?;
                let executed = validated_executed(executed)?;
                if let serde_json::Value::Object(object) = &mut data {
                    if let Some(rows) = executed.get("rows") {
                        object.insert("rows".to_owned(), rows.clone());
                    }
                    if let Some(affected) = executed.get("affected") {
                        object.insert("affected".to_owned(), affected.clone());
                    }
                }
            }
        }
        Ok(data)
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(PgTransactionError::Business(error)) => error_response(error),
        Err(_) => error_response(BusinessError::new(
            FailureKind::Unavailable,
            "ORGANIZATION_STATEMENT_UNAVAILABLE",
            "The native Organization statement plan is unavailable.",
        )),
    }
}

async fn write(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let target = target(&state, request.headers(), &slug)?;
        let headers = request.headers().clone();
        let key = mutation_key(&headers)?;
        let command = decode(bounded_body(request).await?)?;
        if command.assertion_mode() {
            Ok(assertion_plan(&command)?)
        } else {
            let result = target
                .backend
                .write(OwnerWriteRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    command: &command,
                    key: &key,
                })
                .await?;
            Ok(serde_json::to_value(&result).map_err(|_| malformed())?)
        }
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({"data": data})),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct Noop;
    impl OrganizationOwnerWriteBackend for Noop {
        fn write<'a>(&'a self, _: OwnerWriteRequest<'a>) -> OwnerWriteFuture<'a> {
            Box::pin(async { Err(missing()) })
        }
    }

    #[test]
    fn target_configuration_requires_distinct_exact_holdings() {
        let backend = Arc::new(Noop);
        let target = || OrganizationOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(organization_owner_write_router(vec![target()]).is_ok());
        assert!(organization_owner_write_router(vec![target(), target()]).is_err());
        assert!(
            organization_owner_write_router(vec![OrganizationOwnerWriteTarget {
                origin: "http://acme.example.test".into(),
                ..target()
            }])
            .is_err()
        );
    }

    #[test]
    fn decode_rejects_unknown_kinds_and_empty_values() {
        assert!(decode(serde_json::json!({"kind":"not_a_kind","values":[1]})).is_err());
        assert!(decode(serde_json::json!({"kind":"node_archive","values":[]})).is_err());
        assert!(decode(serde_json::json!({"kind":"node_archive","values":["n","acme"],"now":1})).is_ok());
        // Zero-bind lock plans are statement-only; execute mode still rejects them.
        assert!(decode(serde_json::json!({"kind":"org_lock_attachment_read_sources","values":[],"mode":"statement"})).is_ok());
        assert!(decode(serde_json::json!({"kind":"org_lock_attachment_read_sources","values":[]})).is_err());
        assert!(decode(serde_json::json!({"kind":"org_lock_pms_branch_active","values":[],"mode":"statement"})).is_ok());
        // Unbound planning admits locks and the closed system read set only.
        assert!(decode_unbound(serde_json::json!({"kind":"org_read_system_commercial_companies","values":[]})).is_ok());
        assert!(decode_unbound(serde_json::json!({"kind":"org_lock_legacy_authority","values":[]})).is_ok());
        assert!(decode_unbound(serde_json::json!({"kind":"org_read_company_display_name","values":["company"]})).is_err());
        assert!(decode_unbound(serde_json::json!({"kind":"org_read_system_commercial_companies","values":[],"mode":"statement"})).is_err());
    }

    #[test]
    fn caller_receipt_decode_admits_only_one_bounded_envelope() {
        let raw = |operation: &str, record: &str, hash: &str, result: serde_json::Value, authority: serde_json::Value| {
            serde_json::json!({
                "kind": COMMAND_RECEIPT,
                "values": [],
                "envelope": {
                    "operation": operation,
                    "recordId": record,
                    "requestHash": hash,
                    "result": result,
                    "authority": authority,
                }
            })
        };
        let hash = "a".repeat(64);
        let command = decode(raw(
            "organization.draft.submit",
            "draft-1",
            &hash,
            serde_json::json!({"id":"draft-1","version":1}),
            serde_json::json!({"companyId":"acme"}),
        ))
        .expect("valid caller receipt");
        assert_eq!(command.kind, COMMAND_RECEIPT);
        assert_eq!(command.values.len(), 5);
        assert!(command.envelope.is_none());
        assert!(decode(raw("bad operation", "draft-1", &hash, serde_json::json!({}), serde_json::json!({}))).is_err());
        assert!(decode(raw("op", "bad\nid", &hash, serde_json::json!({}), serde_json::json!({}))).is_err());
        assert!(decode(raw("op", "draft-1", "xyz", serde_json::json!({}), serde_json::json!({}))).is_err());
        assert!(decode(raw("op", "draft-1", &hash, serde_json::json!("x".repeat(64 * 1024 + 1)), serde_json::json!({}))).is_err());
        assert!(decode(raw("op", "draft-1", &hash, serde_json::json!({}), serde_json::json!({"x":"y".repeat(16 * 1024 + 1)}))).is_err());
        assert!(decode(raw("op", "draft-1", &hash, serde_json::json!({}), serde_json::json!(["array"]))).is_err());
        assert!(decode(serde_json::json!({"kind":COMMAND_RECEIPT,"values":[]})).is_err());
        assert!(decode(serde_json::json!({"kind":"node_archive","values":["n","acme"],"envelope":{"operation":"op"}})).is_err());
        let mut statement = raw("op", "draft-1", &hash, serde_json::json!({}), serde_json::json!({}));
        statement["mode"] = serde_json::json!("statement");
        assert!(decode(statement).is_err());
    }

    struct Probe {
        seen: Arc<Mutex<Vec<String>>>,
        sql: Option<String>,
        values: Vec<serde_json::Value>,
    }
    impl OrganizationOwnerWriteBackend for Probe {
        fn write<'a>(&'a self, request: OwnerWriteRequest<'a>) -> OwnerWriteFuture<'a> {
            Box::pin(async move {
                self.seen.lock().unwrap().push(format!(
                    "{}:{}",
                    request.key.as_str(),
                    request.command.kind
                ));
                Ok(OwnerWriteResult {
                    kind: request.command.kind.clone(),
                    rows: 1,
                    version: 1,
                    sql: self.sql.clone(),
                    values: self.values.clone(),
                })
            })
        }
    }

    struct PlanProbe {
        seen: Arc<Mutex<Vec<String>>>,
        deny: bool,
    }
    impl OrganizationPlanExecutePort for PlanProbe {
        fn execute_plan<'a>(
            &'a self,
            request: OrganizationPlanExecuteRequest<'a>,
        ) -> OrganizationPlanExecuteFuture<'a> {
            Box::pin(async move {
                self.seen
                    .lock()
                    .unwrap()
                    .push(format!("{}:{}", request.kind, request.values.len()));
                if self.deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    ));
                }
                Ok(serde_json::json!({"rows": [{"company_id": "company-1"}]}))
            })
        }
    }

    struct BadShapeProbe;
    impl OrganizationPlanExecutePort for BadShapeProbe {
        fn execute_plan<'a>(
            &'a self,
            _request: OrganizationPlanExecuteRequest<'a>,
        ) -> OrganizationPlanExecuteFuture<'a> {
            Box::pin(async { Ok(serde_json::json!({"rows": [1, 2]})) })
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

    #[tokio::test]
    async fn actual_router_retains_target_origin_key_and_kind() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = organization_owner_write_router(vec![OrganizationOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe {
                seen: seen.clone(),
                sql: None,
                values: Vec::new(),
            }),
        }])
        .unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        let body = r#"{"kind":"node_archive","values":["node","acme"],"now":1}"#;
        let response = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/organization/owner-write HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://acme.example.test\r\nIdempotency-Key: command-key-1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(response.0, 200);
        assert_eq!(response.1["data"]["rows"], 1);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["command-key-1:node_archive".to_owned()]
        );
        let forbidden = http(
            addr,
            format!(
                "POST /api/v1/holdings/acme/organization/owner-write HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://other.example.test\r\nIdempotency-Key: command-key-2\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            ),
        )
        .await;
        assert_eq!(forbidden.0, 403);
        let _ = server.abort();
    }

    async fn serve(router: Router) -> (std::net::SocketAddr, tokio::task::JoinHandle<()>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let _ = erpx_platform_runtime_server::public::http_support::serve(listener, router).await;
        });
        (addr, server)
    }

    fn post(path: &str, host: &str, body: &str, extra: &str) -> String {
        format!(
            "POST {path} HTTP/1.1\r\nHost: {host}\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn plan_route_executes_unbound_reads_and_returns_locks_for_caller_unit() {
        let backend_seen = Arc::new(Mutex::new(Vec::new()));
        let plan_seen = Arc::new(Mutex::new(Vec::new()));
        let backend: Arc<dyn OrganizationOwnerWriteBackend> = Arc::new(Probe {
            seen: backend_seen.clone(),
            sql: None,
            values: Vec::new(),
        });
        let executor: Arc<dyn OrganizationPlanExecutePort> = Arc::new(PlanProbe {
            seen: plan_seen.clone(),
            deny: false,
        });
        let router = organization_owner_write_company_router_with_plan_executor(
            vec![("acme".to_owned(), backend)],
            None,
            Some(executor),
        )
        .unwrap();
        let (addr, server) = serve(router).await;
        let body = r#"{"kind":"org_read_system_commercial_companies","values":[]}"#;
        let (status, payload) = http(
            addr,
            post(
                "/api/v1/organization/owner-write-plan",
                "acme.example.test",
                body,
                "Idempotency-Key: plan-key-1\r\n",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            payload["data"]["rows"],
            serde_json::json!([{"company_id": "company-1"}])
        );
        assert!(payload["data"]["sql"]
            .as_str()
            .unwrap()
            .starts_with("SELECT id,slug,display_name AS name FROM organization_nodes"));
        assert_eq!(
            plan_seen.lock().unwrap().as_slice(),
            &["org_read_system_commercial_companies:0".to_owned()]
        );
        let lock_body = r#"{"kind":"org_lock_legacy_authority","values":[]}"#;
        let (status, payload) = http(
            addr,
            post(
                "/api/v1/organization/owner-write-plan",
                "acme.example.test",
                lock_body,
                "Idempotency-Key: plan-key-2\r\n",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert!(payload["data"]["sql"].is_string());
        assert!(payload["data"].get("rows").is_none());
        assert!(payload["data"].get("affected").is_none());
        assert_eq!(payload["data"]["values"], serde_json::json!([]));
        assert_eq!(
            plan_seen.lock().unwrap().as_slice(),
            &["org_read_system_commercial_companies:0".to_owned()]
        );
        let bad_body = r#"{"kind":"org_read_company_display_name","values":["company"]}"#;
        let (status, _) = http(
            addr,
            post(
                "/api/v1/organization/owner-write-plan",
                "acme.example.test",
                bad_body,
                "Idempotency-Key: plan-key-3\r\n",
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(plan_seen.lock().unwrap().len(), 1);
        let _ = server.abort();
    }

    #[tokio::test]
    async fn plan_route_without_executor_stays_plan_only() {
        let backend_seen = Arc::new(Mutex::new(Vec::new()));
        let backend: Arc<dyn OrganizationOwnerWriteBackend> = Arc::new(Probe {
            seen: backend_seen,
            sql: None,
            values: Vec::new(),
        });
        let router = organization_owner_write_company_router_with_default(
            vec![("acme".to_owned(), backend)],
            None,
        )
        .unwrap();
        let (addr, server) = serve(router).await;
        let body = r#"{"kind":"org_read_system_commercial_companies","values":[]}"#;
        let (status, payload) = http(
            addr,
            post(
                "/api/v1/organization/owner-write-plan",
                "acme.example.test",
                body,
                "Idempotency-Key: plan-key-1\r\n",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert!(payload["data"]["sql"].is_string());
        assert!(payload["data"].get("rows").is_none());
        let _ = server.abort();
    }

    #[tokio::test]
    async fn statement_mode_returns_owner_sql_for_caller_unit_without_executor_call() {
        let plan_seen = Arc::new(Mutex::new(Vec::new()));
        let executor: Arc<dyn OrganizationPlanExecutePort> = Arc::new(PlanProbe {
            seen: plan_seen.clone(),
            deny: false,
        });
        let read_backend: Arc<dyn OrganizationOwnerWriteBackend> = Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            sql: Some(
                "SELECT company_id FROM organization_nodes WHERE id=? AND kind='branch' AND status='active'"
                    .to_owned(),
            ),
            values: vec![serde_json::json!("branch-1")],
        });
        let router = organization_owner_write_company_router_with_plan_executor(
            vec![("acme".to_owned(), read_backend)],
            None,
            Some(executor),
        )
        .unwrap();
        let (addr, server) = serve(router).await;
        let body = r#"{"kind":"org_read_system_branch_company","values":["branch-1"],"mode":"statement","now":1}"#;
        let (status, payload) = http(
            addr,
            post(
                "/api/v1/companies/acme/organization/owner-write",
                "acme.example.test",
                body,
                "Idempotency-Key: statement-key-1\r\n",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert!(payload["data"]["sql"].is_string());
        assert_eq!(payload["data"]["values"], serde_json::json!(["branch-1"]));
        assert!(payload["data"].get("statementRows").is_none());
        assert!(payload["data"].get("statementAffected").is_none());
        assert!(plan_seen.lock().unwrap().is_empty());
        let _ = server.abort();

        let write_seen = Arc::new(Mutex::new(Vec::new()));
        let write_backend: Arc<dyn OrganizationOwnerWriteBackend> = Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            sql: Some("UPDATE organization_nodes SET display_name=? WHERE id=?".to_owned()),
            values: vec![serde_json::json!("Name"), serde_json::json!("node-1")],
        });
        let router = organization_owner_write_company_router_with_plan_executor(
            vec![("acme".to_owned(), write_backend)],
            None,
            Some(Arc::new(PlanProbe {
                seen: write_seen.clone(),
                deny: false,
            })),
        )
        .unwrap();
        let (addr, server) = serve(router).await;
        let write_body =
            r#"{"kind":"node_archive","values":["node-1","acme"],"mode":"statement","now":1}"#;
        let (status, payload) = http(
            addr,
            post(
                "/api/v1/companies/acme/organization/owner-write",
                "acme.example.test",
                write_body,
                "Idempotency-Key: statement-key-2\r\n",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert!(payload["data"]["sql"].is_string());
        assert_eq!(payload["data"]["values"], serde_json::json!(["Name", "node-1"]));
        assert!(payload["data"].get("statementRows").is_none());
        assert!(payload["data"].get("statementAffected").is_none());
        assert!(write_seen.lock().unwrap().is_empty());
        let _ = server.abort();

        let guard_seen = Arc::new(Mutex::new(Vec::new()));
        let guard_backend: Arc<dyn OrganizationOwnerWriteBackend> = Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            sql: Some(
                "EXISTS(SELECT 1 FROM organization_nodes WHERE id=? AND company_id=?)".to_owned(),
            ),
            values: vec![serde_json::json!("branch-1"), serde_json::json!("acme")],
        });
        let router = organization_owner_write_company_router_with_plan_executor(
            vec![("acme".to_owned(), guard_backend)],
            None,
            Some(Arc::new(PlanProbe {
                seen: guard_seen.clone(),
                deny: false,
            })),
        )
        .unwrap();
        let (addr, server) = serve(router).await;
        let guard_body =
            r#"{"kind":"org_guard_branch_active","values":["branch-1","acme"],"mode":"statement","now":1}"#;
        let (status, payload) = http(
            addr,
            post(
                "/api/v1/companies/acme/organization/owner-write",
                "acme.example.test",
                guard_body,
                "Idempotency-Key: statement-key-3\r\n",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert!(payload["data"]["sql"].is_string());
        assert_eq!(payload["data"]["values"], serde_json::json!(["branch-1", "acme"]));
        assert!(payload["data"].get("statementRows").is_none());
        assert!(payload["data"].get("statementAffected").is_none());
        assert!(guard_seen.lock().unwrap().is_empty());
        let _ = server.abort();
    }

    #[tokio::test]
    async fn plan_executor_invalid_shape_fails_closed() {
        let backend: Arc<dyn OrganizationOwnerWriteBackend> = Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            sql: None,
            values: Vec::new(),
        });
        let router = organization_owner_write_company_router_with_plan_executor(
            vec![("acme".to_owned(), backend)],
            None,
            Some(Arc::new(BadShapeProbe)),
        )
        .unwrap();
        let (addr, server) = serve(router).await;
        let body = r#"{"kind":"org_read_system_commercial_companies","values":[]}"#;
        let (status, payload) = http(
            addr,
            post(
                "/api/v1/organization/owner-write-plan",
                "acme.example.test",
                body,
                "Idempotency-Key: plan-key-bad\r\n",
            ),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(payload["error"]["code"], "ORGANIZATION_PLAN_EXECUTE_UNAVAILABLE");
        let _ = server.abort();
    }

    #[tokio::test]
    async fn plan_execution_preserves_origin_and_not_found_gates() {
        let plan_seen = Arc::new(Mutex::new(Vec::new()));
        let executor: Arc<dyn OrganizationPlanExecutePort> = Arc::new(PlanProbe {
            seen: plan_seen.clone(),
            deny: false,
        });
        let backend: Arc<dyn OrganizationOwnerWriteBackend> = Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            sql: Some("SELECT company_id FROM organization_nodes WHERE id=?".to_owned()),
            values: vec![serde_json::json!("branch-1")],
        });
        let router = organization_owner_write_router_with_plan_executor(
            vec![OrganizationOwnerWriteTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend,
            }],
            Some(executor),
        )
        .unwrap();
        let (addr, server) = serve(router).await;
        let body = r#"{"kind":"org_read_system_branch_company","values":["branch-1"],"mode":"statement","now":1}"#;
        let (status, _) = http(
            addr,
            post(
                "/api/v1/holdings/acme/organization/owner-write",
                "acme.example.test",
                body,
                "Origin: https://other.example.test\r\nIdempotency-Key: gate-key-1\r\n",
            ),
        )
        .await;
        assert_eq!(status, 403);
        let (status, _) = http(
            addr,
            post(
                "/api/v1/holdings/missing/organization/owner-write",
                "acme.example.test",
                body,
                "Origin: https://acme.example.test\r\nIdempotency-Key: gate-key-2\r\n",
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert!(plan_seen.lock().unwrap().is_empty());
        let _ = server.abort();
    }

    #[tokio::test]
    async fn plan_executor_denial_fails_closed_without_rows() {
        let backend: Arc<dyn OrganizationOwnerWriteBackend> = Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            sql: None,
            values: Vec::new(),
        });
        let executor: Arc<dyn OrganizationPlanExecutePort> = Arc::new(PlanProbe {
            seen: Arc::new(Mutex::new(Vec::new())),
            deny: true,
        });
        let router = organization_owner_write_company_router_with_plan_executor(
            vec![("acme".to_owned(), backend)],
            None,
            Some(executor),
        )
        .unwrap();
        let (addr, server) = serve(router).await;
        let body = r#"{"kind":"org_read_system_commercial_companies","values":[]}"#;
        let (status, payload) = http(
            addr,
            post(
                "/api/v1/organization/owner-write-plan",
                "acme.example.test",
                body,
                "Idempotency-Key: plan-key-1\r\n",
            ),
        )
        .await;
        assert_eq!(status, 403);
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
        let _ = server.abort();
    }

    #[test]
    fn company_configuration_counts_unicode_scalars_not_bytes() {
        let backend: Arc<dyn OrganizationOwnerWriteBackend> = Arc::new(Probe {
            seen: Arc::new(Mutex::new(Vec::new())),
            sql: None,
            values: Vec::new(),
        });
        let thai = "ก".repeat(200);
        assert!(thai.len() > 200);
        assert!(organization_owner_write_company_router(vec![(
            thai.clone(),
            backend.clone()
        )])
        .is_ok());
        assert!(organization_owner_write_company_router(vec![(
            "ก".repeat(201),
            backend
        )])
        .is_err());
    }

    #[test]
    fn decode_assertion_mode_admits_only_dynamic_guard_kinds() {
        for kind in [
            "org_guard_conversation_rollout_eng",
            "org_guard_conversation_rollout_built",
            "org_guard_executive_workspace_rollout_eng",
            "org_guard_executive_workspace_rollout_built",
        ] {
            assert!(
                decode(serde_json::json!({
                    "kind": kind,
                    "values": ["co1", "fragment"],
                    "key": "cmd-1",
                    "step": "conversation-rollout",
                    "mode": "assertion",
                    "now": 1
                }))
                .is_ok(),
                "{kind}"
            );
        }
        assert!(decode(serde_json::json!({"kind":"org_guard_conversation_rollout_open","values":["co1"],"key":"cmd-1","step":"conversation-rollout","mode":"assertion","now":1})).is_err());
        assert!(decode(serde_json::json!({"kind":"org_guard_conversation_rollout_eng","values":["co1","fragment"],"key":"cmd-1","mode":"assertion","now":1})).is_err());
        assert!(decode(serde_json::json!({"kind":"org_guard_conversation_rollout_eng","values":["co1","fragment"],"step":"conversation-rollout","mode":"assertion","now":1})).is_err());
        assert!(decode(serde_json::json!({"kind":"org_guard_conversation_rollout_eng","values":[],"key":"cmd-1","step":"conversation-rollout","mode":"assertion","now":1})).is_err());
        assert!(decode(serde_json::json!({"kind":"org_guard_conversation_rollout_eng","values":["co1","fragment"],"key":"","step":"conversation-rollout","mode":"assertion","now":1})).is_err());
        assert!(decode(serde_json::json!({"kind":"org_guard_conversation_rollout_eng","values":["co1","fragment"],"key":"cmd-1","step":"","mode":"assertion","now":1})).is_err());
        assert!(decode(serde_json::json!({"kind":COMMAND_RECEIPT,"values":[],"key":"cmd-1","step":"s","mode":"assertion","now":1})).is_err());
        assert!(decode(serde_json::json!({"kind":"node_archive","values":["n","acme"],"key":"cmd-1","step":"s","mode":"assertion","now":1})).is_err());
    }

    #[tokio::test]
    async fn assertion_mode_plans_without_backend_call_and_fails_closed_unbuilt() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let backend: Arc<dyn OrganizationOwnerWriteBackend> = Arc::new(Probe {
            seen: seen.clone(),
            sql: None,
            values: Vec::new(),
        });
        let router =
            organization_owner_write_company_router_with_default(vec![("acme".to_owned(), backend)], None)
                .unwrap();
        let (addr, server) = serve(router).await;
        let body = r#"{"kind":"org_guard_conversation_rollout_built","values":["acme"],"key":"cmd-1","step":"conversation-rollout","mode":"assertion","now":1}"#;
        let (status, payload) = http(
            addr,
            post(
                "/api/v1/companies/acme/organization/owner-write",
                "acme.example.test",
                body,
                "Idempotency-Key: assertion-key-1\r\n",
            ),
        )
        .await;
        assert_eq!(status, 422);
        assert_eq!(payload["error"]["code"], "ORGANIZATION_OWNER_WRITE_INVALID");
        assert!(seen.lock().unwrap().is_empty());
        let (status, _) = http(
            addr,
            post(
                "/api/v1/companies/unknown/organization/owner-write",
                "acme.example.test",
                body,
                "Idempotency-Key: assertion-key-2\r\n",
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert!(seen.lock().unwrap().is_empty());
        let _ = server.abort();
    }

    #[tokio::test]
    async fn statement_only_default_admits_unregistered_plans_and_denies_execute() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let backend: Arc<dyn OrganizationOwnerWriteBackend> = Arc::new(Probe {
            seen: seen.clone(),
            sql: Some("SELECT id,slug FROM organization_nodes WHERE id IN (?)".to_owned()),
            values: vec![serde_json::json!("unknown-co")],
        });
        let router = organization_owner_write_company_router_with_default_statement_only(
            vec![("acme".to_owned(), backend.clone())],
            Some(backend),
            true,
        )
        .unwrap();
        let (addr, server) = serve(router).await;
        let statement = r#"{"kind":"front_active_companies","values":["unknown-co"],"mode":"statement","now":1}"#;
        let (status, payload) = http(
            addr,
            post(
                "/api/v1/companies/unknown-co/organization/owner-write",
                "acme.example.test",
                statement,
                "Idempotency-Key: stmt-only-1\r\n",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert!(payload["data"]["sql"].is_string());
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &["stmt-only-1:front_active_companies".to_owned()]
        );
        let execute = r#"{"kind":"node_archive","values":["node-1","unknown-co"],"now":1}"#;
        let (status, payload) = http(
            addr,
            post(
                "/api/v1/companies/unknown-co/organization/owner-write",
                "acme.example.test",
                execute,
                "Idempotency-Key: stmt-only-2\r\n",
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(payload["error"]["code"], "NOT_FOUND");
        assert_eq!(payload["error"]["message"], "Not found.");
        assert_eq!(seen.lock().unwrap().len(), 1);
        let (status, _) = http(
            addr,
            post(
                "/api/v1/companies/acme/organization/owner-write",
                "acme.example.test",
                execute,
                "Idempotency-Key: stmt-only-3\r\n",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &[
                "stmt-only-1:front_active_companies".to_owned(),
                "stmt-only-3:node_archive".to_owned()
            ]
        );
        let _ = server.abort();

        let legacy_seen = Arc::new(Mutex::new(Vec::new()));
        let legacy: Arc<dyn OrganizationOwnerWriteBackend> = Arc::new(Probe {
            seen: legacy_seen.clone(),
            sql: None,
            values: Vec::new(),
        });
        let router = organization_owner_write_company_router_with_default(
            vec![("acme".to_owned(), legacy.clone())],
            Some(legacy),
        )
        .unwrap();
        let (addr, server) = serve(router).await;
        let (status, _) = http(
            addr,
            post(
                "/api/v1/companies/unknown-co/organization/owner-write",
                "acme.example.test",
                execute,
                "Idempotency-Key: legacy-1\r\n",
            ),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(
            legacy_seen.lock().unwrap().as_slice(),
            &["legacy-1:node_archive".to_owned()]
        );
        let _ = server.abort();

        let none_seen = Arc::new(Mutex::new(Vec::new()));
        let none_backend: Arc<dyn OrganizationOwnerWriteBackend> = Arc::new(Probe {
            seen: none_seen.clone(),
            sql: None,
            values: Vec::new(),
        });
        let router = organization_owner_write_company_router_with_default(
            vec![("acme".to_owned(), none_backend)],
            None,
        )
        .unwrap();
        let (addr, server) = serve(router).await;
        let (status, payload) = http(
            addr,
            post(
                "/api/v1/companies/unknown-co/organization/owner-write",
                "acme.example.test",
                statement,
                "Idempotency-Key: none-1\r\n",
            ),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(payload["error"]["code"], "NOT_FOUND");
        assert!(none_seen.lock().unwrap().is_empty());
        let _ = server.abort();
    }
}
