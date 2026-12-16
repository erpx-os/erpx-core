//! Single native axum command ingress for all Organization owner writes.
//!
//! Transport facts only: exact registered Host/Holding target, exact browser
//! origin for mutations, one Idempotency-Key, a typed allow-listed `kind` and
//! bounded positional values. The router never supplies SQL text or mints an
//! actor; composition resolves the current session/authority and runs the
//! owner executor on one serializable unit with receipt/audit/outbox.
use crate::adapters::organization_owner_write::{
    admit_caller_receipt, owner_statement, statement_supported, supported,
    unbound_statement_supported, CallerReceiptEnvelope, OwnerWriteResult, COMMAND_RECEIPT,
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
        && slug.len() <= 128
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
        if command.statement_mode() {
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
    let mut company_targets = BTreeMap::new();
    for (company, backend) in pairs {
        if company.is_empty() || company.len() > 200 || company_targets.insert(company, backend).is_some() {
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
        })))
}

async fn write_company(
    State(state): State<Arc<AppState>>,
    Path(company): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let backend = state
            .company_targets
            .get(&company)
            .or(state.default_company.as_ref())
            .ok_or_else(missing)?;
        let mut headers = request.headers().clone();
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_str(&company).map_err(|_| malformed())?,
        );
        let headers = headers;
        let key = mutation_key(&headers)?;
        let command = decode(bounded_body(request).await?)?;
        backend
            .write(OwnerWriteRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: &key,
            })
            .await
    }
    .await;
    match result {
        Ok(result) => bounded(serde_json::json!({"data": result})),
        Err(error) => error_response(error),
    }
}

/// Plan one allow-listed unbound statement without a Company context. The
/// route is mounted on the private company router; it returns only owner SQL
/// and positional values and never touches a database.
async fn plan_unbound_statement(request: Request) -> Response {
    let result = async {
        let command = decode_unbound(bounded_body(request).await?)?;
        owner_statement(&command.kind, &command.values)
            .map(|(sql, values)| serde_json::json!({"sql": sql, "values": values}))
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
        target
            .backend
            .write(OwnerWriteRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: &command,
                key: &key,
            })
            .await
    }
    .await;
    match result {
        Ok(result) => bounded(serde_json::json!({"data": result})),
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
                    sql: None,
                    values: Vec::new(),
                })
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

    #[tokio::test]
    async fn actual_router_retains_target_origin_key_and_kind() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let router = organization_owner_write_router(vec![OrganizationOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: Arc::new(Probe { seen: seen.clone() }),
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
}
