//! Owner-local axum ingress for the exact-path Operations route
//! (`GET|POST /api/v1/holdings/{holding_slug}/operations`).
//!
//! This is the public successor of the retained Next handler: reads and
//! Operations-owned commands delegate to the existing
//! [`OperationsHttpBackend`] composition port, while the two field-routing
//! reads the handler used to run through the TypeScript caller-unit bridge
//! (`nativeFieldException`/`nativeFieldPolicy`) now execute owner-locally
//! through the allow-listed read registry on the Holding pool. Field-owned
//! records and creates, and the GET detail-miss fallback, delegate to the
//! injected [`FieldOperationsPort`] (the native Field Operations loopback);
//! unbound, they fail closed with the field client's unavailable code.
//! Success returns the browser `{data}` envelope only — the transport
//! `context` of the private sub-paths never crosses this ingress.

use crate::adapters::native_operations_read_exec::{
    is_executable, resolve_read, OperationsReadExec, PgOperationsReadExec,
};
use crate::adapters::native_operations_read_sql::{RD_FIELD_EXCEPTION, RD_FIELD_POLICY};
use crate::adapters::operations_http::{
    OperationsHttpBackend, OperationsHttpCommand, OperationsHttpCommandRequest,
    OperationsHttpReadKind, OperationsHttpReadRequest,
};
use crate::domain::field_policy::field_only_policy;
use crate::domain::native_r3_operations::{
    browser_envelope, classify_routing, expected_receipt, prelude_origin, receipt_matches,
    FieldRouting, PreludeError, BODY_LIMIT, FIELD_SERVICE_ORDER, OPERATIONS_PATH,
};
use crate::domain::operations_commands::{
    ChangeExceptionCommand, DraftPolicyCommand, OpenExceptionCommand, ReviewPolicyCommand,
};
use erpx_platform_runtime_server::public::http_support::{
    body::to_bytes,
    header,
    routing::{get, post},
    serde_json, HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response,
    Router, State, StatusCode,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind, RecordId};
use serde_json::Value;
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const CONTEXT_COMPANY: HeaderName = HeaderName::from_static("x-erpx-context-company");
const IDEMPOTENCY_KEY: HeaderName = HeaderName::from_static("idempotency-key");
const QUERY_LIMIT: usize = 2 * 1024;

/// Bounded-read future for a field-routing decision.
pub type FieldRoutingFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Routing-fact port: whether one stored exception/policy is field-owned.
/// Production binds [`PgFieldRoutingPort`]; no SQL crosses this trait.
pub trait FieldRoutingPort: Send + Sync {
    fn exception_is_field<'a>(
        &'a self,
        id: &'a str,
        company_id: &'a str,
    ) -> FieldRoutingFuture<'a, bool>;
    fn policy_is_field<'a>(
        &'a self,
        id: &'a str,
        company_id: &'a str,
    ) -> FieldRoutingFuture<'a, bool>;
}

/// Pool-backed routing port. Executes the exact registry statements the
/// TypeScript bridge planned (`operations_rd_field_exception` /
/// `operations_rd_field_policy`, binds `[id, company_id]`) on the Holding
/// pool — the routing decision no longer executes on a caller TS unit.
pub struct PgFieldRoutingPort {
    exec: PgOperationsReadExec,
}

impl PgFieldRoutingPort {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            exec: PgOperationsReadExec::new(pool),
        }
    }
}

fn routing_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "OPERATIONS_NATIVE_READ_UNAVAILABLE",
        "The native Operations read service is unavailable.",
    )
}

async fn routing_rows(
    exec: &PgOperationsReadExec,
    kind: &str,
    id: &str,
    company_id: &str,
) -> Result<Vec<Value>, BusinessError> {
    let binds = [
        Value::String(id.to_owned()),
        Value::String(company_id.to_owned()),
    ];
    let (sql, values) =
        resolve_read(kind, &binds, None, None, None).ok_or_else(routing_unavailable)?;
    if !is_executable(&sql) {
        return Err(routing_unavailable());
    }
    exec.execute(&sql, &values).await
}

impl FieldRoutingPort for PgFieldRoutingPort {
    fn exception_is_field<'a>(
        &'a self,
        id: &'a str,
        company_id: &'a str,
    ) -> FieldRoutingFuture<'a, bool> {
        Box::pin(async move {
            let rows = routing_rows(&self.exec, RD_FIELD_EXCEPTION, id, company_id).await?;
            Ok(rows
                .first()
                .and_then(|row| row.get("source_kind"))
                .and_then(Value::as_str)
                == Some(FIELD_SERVICE_ORDER))
        })
    }

    fn policy_is_field<'a>(
        &'a self,
        id: &'a str,
        company_id: &'a str,
    ) -> FieldRoutingFuture<'a, bool> {
        Box::pin(async move {
            let rows = routing_rows(&self.exec, RD_FIELD_POLICY, id, company_id).await?;
            let Some(row) = rows.first() else {
                return Ok(false);
            };
            let Some(raw) = row.get("source_kinds_json").and_then(Value::as_str) else {
                return Ok(false);
            };
            let kinds: Value = serde_json::from_str(raw).unwrap_or(Value::Null);
            Ok(field_only_policy(&kinds))
        })
    }
}

/// Bounded-read future for one field-operations call.
pub type FieldOperationsFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// Native Field Operations loopback port (composition-bound). Mirrors the
/// retained handler's `nativeFieldOperations` calls: strict Origin + key
/// forwarding for commands, `GET` workspace/detail for the detail-miss
/// fallback. Implementations re-validate the work context and the reply
/// shape exactly like the field client; the router additionally validates
/// command receipts against the domain expectation.
pub trait FieldOperationsPort: Send + Sync {
    /// `None` when the actor lacks the `field_service` module (the retained
    /// handler never calls Field Operations in that case).
    fn fallback_detail<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &'a str,
        company_id: &'a str,
        id: &'a str,
    ) -> FieldOperationsFuture<'a, Option<Value>>;
    /// Forward one field-owned command with its original bounded bytes and
    /// key; returns the reply `data` receipt.
    fn command<'a>(
        &'a self,
        headers: &'a HeaderMap,
        holding_slug: &'a str,
        company_id: &'a str,
        body: &'a str,
        key: &'a str,
    ) -> FieldOperationsFuture<'a, Value>;
}

/// Fail-closed field port used until composition binds the loopback. The
/// code is the field client's unavailable code for this surface
/// (`NATIVE_FIELD_OPERATIONS_UNAVAILABLE`, 503).
pub struct UnboundFieldOperationsPort;

fn field_unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_FIELD_OPERATIONS_UNAVAILABLE",
        "The native Field Operations service is unavailable.",
    )
}

impl FieldOperationsPort for UnboundFieldOperationsPort {
    fn fallback_detail<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _holding_slug: &'a str,
        _company_id: &'a str,
        _id: &'a str,
    ) -> FieldOperationsFuture<'a, Option<Value>> {
        Box::pin(async move { Err(field_unavailable()) })
    }

    fn command<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _holding_slug: &'a str,
        _company_id: &'a str,
        _body: &'a str,
        _key: &'a str,
    ) -> FieldOperationsFuture<'a, Value> {
        Box::pin(async move { Err(field_unavailable()) })
    }
}

/// One exact registered Holding target.
#[derive(Clone)]
pub struct NativeR3OperationsTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin, e.g. `https://acme.jesadakorn.com`.
    pub origin: String,
    /// Company bound to this Holding target; routing reads and the field
    /// loopback are scoped to it.
    pub company_id: String,
    pub operations: Arc<dyn OperationsHttpBackend>,
    pub routing: Arc<dyn FieldRoutingPort>,
    pub field: Arc<dyn FieldOperationsPort>,
}

impl NativeR3OperationsTarget {
    pub fn new(
        host: String,
        holding_slug: String,
        origin: String,
        company_id: String,
        pool: DatabasePool,
        operations: Arc<dyn OperationsHttpBackend>,
    ) -> Self {
        Self {
            host,
            holding_slug,
            origin,
            company_id,
            operations,
            routing: Arc::new(PgFieldRoutingPort::new(pool)),
            field: Arc::new(UnboundFieldOperationsPort),
        }
    }

    pub fn with_field(mut self, field: Arc<dyn FieldOperationsPort>) -> Self {
        self.field = field;
        self
    }

    pub fn with_routing(mut self, routing: Arc<dyn FieldRoutingPort>) -> Self {
        self.routing = routing;
        self
    }
}

struct OperationsState {
    targets: BTreeMap<(String, String), NativeR3OperationsTarget>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn malformed() -> BusinessError {
    BusinessError::invalid(
        "OPERATIONS_REQUEST_INVALID",
        "Use one Operations queue read.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "NATIVE_OPERATIONS_UNAVAILABLE",
        "The native Operations service is unavailable.",
    )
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

fn bounded(body: Value) -> Response {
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

fn unique_header<'a>(
    headers: &'a HeaderMap,
    name: HeaderName,
) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first.map(|value| value.to_str().map_err(|_| malformed())).transpose()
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
                (1..=5).contains(&port.len()) && port.bytes().all(|byte| byte.is_ascii_digit())
            })
    })
}

fn target<'a>(
    state: &'a OperationsState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a NativeR3OperationsTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(|| missing())
}

/// Company scope for routing/field calls: the gateway context header must
/// be unique and agree with the registered target Company.
fn scoped_company<'a>(
    target: &'a NativeR3OperationsTarget,
    headers: &'a HeaderMap,
) -> Result<&'a str, BusinessError> {
    let company = unique_header(headers, CONTEXT_COMPANY)?.ok_or_else(routing_unavailable)?;
    if company != target.company_id {
        return Err(routing_unavailable());
    }
    Ok(company)
}

fn query_id(request: &Request) -> Result<Option<String>, BusinessError> {
    let Some(query) = request.uri().query() else {
        return Ok(None);
    };
    if query.len() > QUERY_LIMIT {
        return Err(malformed());
    }
    let mut id = None;
    for pair in query.split('&') {
        let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
        if name == "id" {
            if id.is_some() {
                return Err(malformed());
            }
            let decoded = percent_decode(value)?;
            id = Some(RecordId::new(decoded)?.as_str().to_owned());
        }
    }
    Ok(id)
}

fn percent_decode(value: &str) -> Result<String, BusinessError> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = bytes.get(index + 1).copied().and_then(hex);
            let low = bytes.get(index + 2).copied().and_then(hex);
            let (Some(high), Some(low)) = (high, low) else {
                return Err(malformed());
            };
            out.push(high * 16 + low);
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(out).map_err(|_| malformed())
}

fn hex(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

/// Exact-path Operations router. Per-Holding targets carry the registered
/// Host/slug/origin/Company plus the Operations, routing and field ports.
pub fn native_r3_operations_http_router(
    targets: Vec<NativeR3OperationsTarget>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || target.company_id.is_empty()
            || !valid_origin(&target.origin)
            || configured
                .insert((target.host.clone(), target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(BusinessError::invalid(
                "OPERATIONS_CONFIGURATION_INVALID",
                "Use exact distinct registered Holding targets.",
            ));
        }
    }
    Ok(Router::new()
        .route(
            OPERATIONS_PATH,
            get(read_operations).post(command_operations),
        )
        .with_state(Arc::new(OperationsState {
            targets: configured,
        })))
}

fn command_error(code: &'static str, message: &'static str) -> BusinessError {
    BusinessError::invalid(code, message)
}

fn origin_forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "ORIGIN_FORBIDDEN",
        "Use the application origin.",
    )
}

fn prelude_failed(error: PreludeError) -> BusinessError {
    match error {
        PreludeError::OriginForbidden => origin_forbidden(),
        PreludeError::KeyRequired => {
            command_error("COMMAND_KEY_REQUIRED", "Idempotency-Key is required.")
        }
        PreludeError::BodyTooLarge => command_error(
            "VALIDATION_FAILED",
            "The command exceeds its bounded input.",
        ),
        PreludeError::InvalidJson => command_error("INVALID_JSON", "Use a JSON command."),
        PreludeError::EntityRequired => command_error(
            "OPERATIONS_ENTITY_REQUIRED",
            "Choose a policy or exception command.",
        ),
    }
}

/// Mirror of the private sub-path decoder (`operations_http::decode_command`):
/// entity selects the domain command shape; validation failures keep the
/// retained `OPERATIONS_INPUT_INVALID` codes per branch.
fn decode_command(mut value: Value) -> Result<OperationsHttpCommand, BusinessError> {
    let object = value.as_object_mut().ok_or_else(|| {
        command_error(
            "OPERATIONS_REQUEST_INVALID",
            "Use a JSON Operations command object.",
        )
    })?;
    let entity = object
        .remove("entity")
        .and_then(|value| value.as_str().map(str::to_owned))
        .ok_or_else(|| {
            command_error(
                "OPERATIONS_ENTITY_REQUIRED",
                "Choose a policy or exception command.",
            )
        })?;
    let id = object.get("id").and_then(Value::as_str).map(str::to_owned);
    let value = Value::Object(object.clone());
    match (entity.as_str(), id) {
        ("exception", None) => serde_json::from_value::<OpenExceptionCommand>(value)
            .map(OperationsHttpCommand::OpenException)
            .map_err(|_| {
                command_error(
                    "OPERATIONS_INPUT_INVALID",
                    "Review the exception opening request.",
                )
            }),
        ("exception", Some(_)) => serde_json::from_value::<ChangeExceptionCommand>(value)
            .map(OperationsHttpCommand::ChangeException)
            .map_err(|_| {
                command_error(
                    "OPERATIONS_INPUT_INVALID",
                    "Review the exception decision request.",
                )
            }),
        ("policy", None) => serde_json::from_value::<DraftPolicyCommand>(value)
            .map(OperationsHttpCommand::DraftPolicy)
            .map_err(|_| {
                command_error(
                    "OPERATIONS_INPUT_INVALID",
                    "Review the queue policy draft request.",
                )
            }),
        ("policy", Some(_)) => serde_json::from_value::<ReviewPolicyCommand>(value)
            .map(OperationsHttpCommand::ReviewPolicy)
            .map_err(|_| {
                command_error(
                    "OPERATIONS_INPUT_INVALID",
                    "Review the queue policy decision request.",
                )
            }),
        _ => Err(command_error(
            "OPERATIONS_ENTITY_REQUIRED",
            "Choose a policy or exception command.",
        )),
    }
}

async fn read_operations(
    State(state): State<Arc<OperationsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        let id = query_id(&request)?;
        let headers = request.headers().clone();
        let _ = to_bytes(request.into_body(), 0)
            .await
            .map_err(|_| malformed())?;
        let kind = match &id {
            Some(id) => OperationsHttpReadKind::Detail(id.clone()),
            None => OperationsHttpReadKind::Workspace,
        };
        match target
            .operations
            .read(OperationsHttpReadRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                kind,
            })
            .await
        {
            Ok(reply) => Ok(browser_envelope(reply.data)),
            Err(error) => {
                let Some(id) = id else {
                    return Err(error);
                };
                if error.kind != FailureKind::NotFound {
                    return Err(error);
                }
                // Detail-miss fallback: the field port owns the module gate
                // (the retained handler checks `field_service` membership
                // before calling); `None` restores the mapped 404 bytes.
                let mapped = BusinessError::new(
                    FailureKind::NotFound,
                    error.code.clone(),
                    "Operations exception not found in this scope.",
                );
                let Ok(company) = scoped_company(target, &headers) else {
                    return Err(mapped);
                };
                let company = company.to_owned();
                match target
                    .field
                    .fallback_detail(&headers, &target.holding_slug, &company, &id)
                    .await
                {
                    Ok(Some(data)) => Ok(browser_envelope(data)),
                    Ok(None) => Err(mapped),
                    Err(field_error) => Err(field_error),
                }
            }
        }
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

async fn command_operations(
    State(state): State<Arc<OperationsState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let target = target(&state, request.headers(), &slug)?;
        if request.uri().query().is_some_and(|query| !query.is_empty()) {
            return Err(command_error(
                "OPERATIONS_REQUEST_INVALID",
                "Use one Operations command path.",
            ));
        }
        let headers = request.headers().clone();
        // Retained prelude order: present-Origin → key → bounded body →
        // JSON → entity. Body bytes are read once and forwarded verbatim
        // to the field owner when field-owned.
        prelude_origin(unique_header(&headers, header::ORIGIN)?, &target.origin)
            .map_err(prelude_failed)?;
        let key = unique_header(&headers, IDEMPOTENCY_KEY)?
            .filter(|value| !value.is_empty())
            .ok_or_else(|| prelude_failed(PreludeError::KeyRequired))?;
        let key = key.to_owned();
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| prelude_failed(PreludeError::BodyTooLarge))?;
        let body = String::from_utf8_lossy(&bytes).into_owned();
        let input: Value =
            serde_json::from_str(&body).map_err(|_| prelude_failed(PreludeError::InvalidJson))?;
        let entity = input.get("entity").and_then(Value::as_str);
        if !input.is_object() || !matches!(entity, Some("policy" | "exception")) {
            return Err(prelude_failed(PreludeError::EntityRequired));
        }
        let is_field = match classify_routing(&input) {
            FieldRouting::LookupException(id) => {
                let company = scoped_company(target, &headers)?.to_owned();
                target.routing.exception_is_field(&id, &company).await?
            }
            FieldRouting::LookupPolicy(id) => {
                let company = scoped_company(target, &headers)?.to_owned();
                target.routing.policy_is_field(&id, &company).await?
            }
            FieldRouting::FieldCreate => true,
            FieldRouting::Operations => false,
        };
        if is_field {
            // Field branch re-checks Origin strictly (absent Origin fails
            // here even though the prelude passed it).
            if unique_header(&headers, header::ORIGIN)? != Some(target.origin.as_str()) {
                return Err(origin_forbidden());
            }
            let company = scoped_company(target, &headers)?.to_owned();
            let data = target
                .field
                .command(&headers, &target.holding_slug, &company, &body, &key)
                .await?;
            let valid = expected_receipt(&input, &key)
                .is_some_and(|expectation| receipt_matches(&expectation, &data));
            if !valid {
                return Err(BusinessError::new(
                    FailureKind::Unavailable,
                    "NATIVE_FIELD_OPERATIONS_RESPONSE_INVALID",
                    "The native Service parts setup is unavailable.",
                ));
            }
            return Ok(browser_envelope(data));
        }
        let command = decode_command(input)?;
        let key = CommandKey::new(key)?;
        let reply = target
            .operations
            .command(OperationsHttpCommandRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                key,
                command,
            })
            .await?;
        Ok(browser_envelope(reply.data))
    }
    .await;
    match result {
        Ok(data) => bounded(data),
        Err(error) => error_response(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::operations_http::{OperationsHttpFuture, OperationsHttpResponse};
    use crate::domain::native_r3_operations::merge_field_detail;
    use erpx_platform_runtime_server::public::http_support::serve;
    use serde_json::json;
    use std::sync::Mutex;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[derive(Default)]
    struct Probe {
        seen: Mutex<Vec<String>>,
    }

    impl Probe {
        fn record(&self, label: String) {
            self.seen.lock().unwrap().push(label);
        }
        fn seen(&self) -> Vec<String> {
            self.seen.lock().unwrap().clone()
        }
    }

    struct FakeOperations {
        probe: Arc<Probe>,
    }

    impl OperationsHttpBackend for FakeOperations {
        fn read<'a>(
            &'a self,
            request: OperationsHttpReadRequest<'a>,
        ) -> OperationsHttpFuture<'a, OperationsHttpResponse> {
            Box::pin(async move {
                match request.kind {
                    OperationsHttpReadKind::Workspace => {
                        self.probe.record("workspace".to_owned());
                        Ok(OperationsHttpResponse {
                            data: json!({"exceptions": [], "actorId": "user-1"}),
                            context: json!({"userId": "user-1"}),
                        })
                    }
                    OperationsHttpReadKind::Detail(id) => {
                        self.probe.record(format!("detail:{id}"));
                        if id == "field-1" {
                            return Err(BusinessError::new(
                                FailureKind::NotFound,
                                "OPERATIONS_NOT_FOUND",
                                "gone",
                            ));
                        }
                        Ok(OperationsHttpResponse {
                            data: json!({"row": {"id": id}}),
                            context: json!({"userId": "user-1"}),
                        })
                    }
                }
            })
        }

        fn command<'a>(
            &'a self,
            request: OperationsHttpCommandRequest<'a>,
        ) -> OperationsHttpFuture<'a, OperationsHttpResponse> {
            Box::pin(async move {
                let label = match &request.command {
                    OperationsHttpCommand::OpenException(_) => "open-exception",
                    OperationsHttpCommand::ChangeException(cmd) => {
                        self.probe.record(format!("change-exception:{}", cmd.id));
                        return Ok(OperationsHttpResponse {
                            data: json!({"id": cmd.id, "status": "closed", "version": 2}),
                            context: json!({"userId": "user-1"}),
                        });
                    }
                    OperationsHttpCommand::DraftPolicy(_) => "draft-policy",
                    OperationsHttpCommand::ReviewPolicy(_) => "review-policy",
                };
                self.probe.record(label.to_owned());
                Ok(OperationsHttpResponse {
                    data: json!({"id": "x-1", "status": "open", "version": 1}),
                    context: json!({"userId": "user-1"}),
                })
            })
        }
    }

    struct FakeRouting;

    impl FieldRoutingPort for FakeRouting {
        fn exception_is_field<'a>(
            &'a self,
            id: &'a str,
            _company_id: &'a str,
        ) -> FieldRoutingFuture<'a, bool> {
            Box::pin(async move { Ok(id == "field-1") })
        }

        fn policy_is_field<'a>(
            &'a self,
            id: &'a str,
            _company_id: &'a str,
        ) -> FieldRoutingFuture<'a, bool> {
            Box::pin(async move { Ok(id == "field-pol-1") })
        }
    }

    struct FakeField {
        probe: Arc<Probe>,
    }

    impl FieldOperationsPort for FakeField {
        fn fallback_detail<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _holding_slug: &'a str,
            _company_id: &'a str,
            id: &'a str,
        ) -> FieldOperationsFuture<'a, Option<Value>> {
            Box::pin(async move {
                self.probe.record(format!("field-fallback:{id}"));
                if id != "field-1" {
                    return Ok(None);
                }
                Ok(merge_field_detail(
                    json!({"exceptions": [], "actorId": "user-1"}),
                    &json!({
                        "row": {"id": "field-1"},
                        "source": {"kind": "field_service_order"},
                        "history": [],
                        "canWrite": true,
                        "canReview": false,
                    }),
                ))
            })
        }

        fn command<'a>(
            &'a self,
            _headers: &'a HeaderMap,
            _holding_slug: &'a str,
            _company_id: &'a str,
            body: &'a str,
            key: &'a str,
        ) -> FieldOperationsFuture<'a, Value> {
            Box::pin(async move {
                self.probe.record(format!("field-command:{body}"));
                let input: Value = serde_json::from_str(body).expect("json");
                let expectation = expected_receipt(&input, key).expect("expectation");
                Ok(json!({
                    "id": expectation.id,
                    "status": expectation.statuses[0],
                    "version": expectation.version,
                }))
            })
        }
    }

    fn target(probe: Arc<Probe>) -> NativeR3OperationsTarget {
        NativeR3OperationsTarget {
            host: "acme.example.test".to_owned(),
            holding_slug: "acme".to_owned(),
            origin: "https://acme.example.test".to_owned(),
            company_id: "company-1".to_owned(),
            operations: Arc::new(FakeOperations {
                probe: probe.clone(),
            }),
            routing: Arc::new(FakeRouting),
            field: Arc::new(FakeField { probe }),
        }
    }

    async fn roundtrip(addr: std::net::SocketAddr, raw: String) -> (u16, String) {
        let mut stream = tokio::net::TcpStream::connect(addr).await.expect("connect");
        stream.write_all(raw.as_bytes()).await.expect("write");
        let mut bytes = Vec::new();
        stream.read_to_end(&mut bytes).await.expect("read");
        let text = String::from_utf8_lossy(&bytes).to_string();
        let status = text
            .lines()
            .next()
            .and_then(|line| line.split_whitespace().nth(1))
            .and_then(|value| value.parse().ok())
            .expect("status line");
        let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, body)
    }

    fn post(body: &str, origin: bool, key: bool) -> String {
        let mut head = String::from(
            "POST /api/v1/holdings/acme/operations HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-company: company-1\r\n",
        );
        if origin {
            head.push_str("Origin: https://acme.example.test\r\n");
        }
        if key {
            head.push_str("Idempotency-Key: key-one-1\r\n");
        }
        head.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        ));
        head
    }

    fn get(path: &str) -> String {
        format!(
            "GET {path} HTTP/1.1\r\nHost: acme.example.test\r\nx-erpx-context-company: company-1\r\nConnection: close\r\n\r\n"
        )
    }

    #[tokio::test]
    async fn exact_path_dispatches_reads_fallback_and_commands() {
        let probe = Arc::new(Probe::default());
        let router = native_r3_operations_http_router(vec![target(probe.clone())]).expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });

        let (status, body) = roundtrip(addr, get("/api/v1/holdings/acme/operations")).await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("\"actorId\""), "{body}");
        assert!(!body.contains("context"), "{body}");

        let (status, body) =
            roundtrip(addr, get("/api/v1/holdings/acme/operations?id=ops-1")).await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("ops-1"), "{body}");

        let (status, body) =
            roundtrip(addr, get("/api/v1/holdings/acme/operations?id=field-1")).await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("field_service_order"), "{body}");
        assert!(body.contains("\"canWrite\":true"), "{body}");

        let (status, body) =
            roundtrip(addr, get("/api/v1/holdings/acme/operations?id=missing-1")).await;
        assert_eq!(status, 404, "{body}");
        assert!(
            body.contains("Operations exception not found in this scope."),
            "{body}"
        );

        let (status, body) = roundtrip(
            addr,
            post(
                r#"{"entity":"exception","id":"ops-1","action":"close","expectedVersion":1,"reason":"Done now"}"#,
                true,
                true,
            ),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("\"status\":\"closed\""), "{body}");

        let (status, body) = roundtrip(
            addr,
            post(
                r#"{"entity":"exception","id":"field-1","action":"close","expectedVersion":1,"reason":"Done now"}"#,
                true,
                true,
            ),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("\"id\":\"field-1\""), "{body}");

        let (status, body) = roundtrip(
            addr,
            post(
                r#"{"entity":"policy","area":"ops","name":"Queue","targetMinutes":30,"sourceKinds":["staff_task","field_service_order"]}"#,
                true,
                true,
            ),
        )
        .await;
        assert_eq!(status, 200, "{body}");
        assert!(body.contains("queue-policy-key-one-1"), "{body}");

        let bad_origin = "POST /api/v1/holdings/acme/operations HTTP/1.1\r\nHost: acme.example.test\r\nOrigin: https://other.example.test\r\nIdempotency-Key: key-one-1\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}";
        let (status, body) = roundtrip(addr, bad_origin.to_owned()).await;
        assert_eq!(status, 403, "{body}");
        assert!(body.contains("ORIGIN_FORBIDDEN"), "{body}");

        let (status, body) = roundtrip(addr, post("{}", true, false)).await;
        assert_eq!(status, 422, "{body}");
        assert!(body.contains("COMMAND_KEY_REQUIRED"), "{body}");

        let (status, body) = roundtrip(addr, post("not-json", true, true)).await;
        assert_eq!(status, 422, "{body}");
        assert!(body.contains("INVALID_JSON"), "{body}");

        let (status, body) = roundtrip(addr, post(r#"{"entity":"other"}"#, true, true)).await;
        assert_eq!(status, 422, "{body}");
        assert!(body.contains("OPERATIONS_ENTITY_REQUIRED"), "{body}");

        let (status, body) = roundtrip(
            addr,
            post(
                r#"{"entity":"exception","id":"field-1","action":"close","expectedVersion":1,"reason":"Done now"}"#,
                false,
                true,
            ),
        )
        .await;
        assert_eq!(status, 403, "{body}");
        assert!(body.contains("ORIGIN_FORBIDDEN"), "{body}");

        server.abort();
        let seen = probe.seen();
        assert!(seen.contains(&"workspace".to_owned()), "{seen:?}");
        assert!(seen.contains(&"detail:field-1".to_owned()), "{seen:?}");
        assert!(
            seen.contains(&"field-fallback:field-1".to_owned()),
            "{seen:?}"
        );
        assert!(
            seen.contains(&"change-exception:ops-1".to_owned()),
            "{seen:?}"
        );
        assert!(
            seen.iter().any(|label| label.starts_with("field-command:")),
            "{seen:?}"
        );
    }

    #[tokio::test]
    async fn unbound_field_port_fails_closed() {
        let probe = Arc::new(Probe::default());
        let mut unbound = target(probe);
        unbound.field = Arc::new(UnboundFieldOperationsPort);
        let router = native_r3_operations_http_router(vec![unbound]).expect("router");
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let addr = listener.local_addr().expect("addr");
        let server = tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        let (status, body) = roundtrip(
            addr,
            post(
                r#"{"entity":"policy","area":"ops","name":"Queue","targetMinutes":30,"sourceKinds":["field_service_order"]}"#,
                true,
                true,
            ),
        )
        .await;
        assert_eq!(status, 503, "{body}");
        assert!(
            body.contains("NATIVE_FIELD_OPERATIONS_UNAVAILABLE"),
            "{body}"
        );
        server.abort();
    }
}
