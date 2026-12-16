//! Owner-local axum ingress for the native Finance owner-write slice.
//!
//! Transport facts only: exact registered Holding host/origin (browser route),
//! one bounded Idempotency-Key, a typed allow-listed `kind` and caller-owned
//! positional values. The router never resolves a session or mints authority;
//! composition resolves the current Company and validates the wrapped context.
//! The command executes the admitted DML in Rust on the caller-owned
//! serializable unit, with receipt/audit/outbox effects in that same unit. The
//! reply carries only an outcome and a trusted no-op sequencing statement for
//! the caller's existing batch order; no business SQL is returned or authored
//! in TypeScript.
use crate::application::finance_owner_write::{OwnerWriteFuture, OwnerWriteOutcome};
use crate::domain::finance_owner_write::{OwnerWriteEnvelope, invalid, supported, validate};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, json, post,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};

const BODY_LIMIT: usize = 512 * 1024;

/// One owner write command. `kind` is an owner allow-listed discriminator and
/// `values` are positional arguments, never SQL text.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OwnerWriteCommand {
    pub kind: String,
    pub values: Vec<Value>,
    #[serde(default)]
    pub now: i64,
    /// Optional workflow receipt identity. When present the owner writes the
    /// caller's operation/fingerprint/result/authority in the same unit.
    #[serde(default)]
    pub operation: Option<String>,
    #[serde(default)]
    pub record_id: Option<String>,
    #[serde(default)]
    pub request_hash: Option<String>,
    #[serde(default)]
    pub result: Option<Value>,
    #[serde(default)]
    pub authority: Option<Value>,
    /// Fragment-template reads only: caller-supplied capability fragments
    /// spliced at the template marker after allow-list validation. Absent
    /// for every write, guard and plain read kind.
    #[serde(default)]
    pub fragments: Option<Vec<String>>,
    /// Built/engineering fragment-template reads only: the rendered
    /// scheduled-feature fragment, admitted only when strict planner
    /// reconstruction from the artifact version / parsed engineering
    /// fields reproduces it byte-for-byte.
    #[serde(default)]
    pub scheduled_fragment: Option<String>,
}

impl OwnerWriteCommand {
    pub fn envelope(&self) -> OwnerWriteEnvelope {
        OwnerWriteEnvelope {
            operation: self.operation.clone(),
            record_id: self.record_id.clone(),
            request_hash: self.request_hash.clone(),
            result: self.result.clone(),
            authority: self.authority.clone(),
        }
    }
}

pub type FinanceOwnerWriteFuture<'a> = OwnerWriteFuture<'a, OwnerWriteOutcome>;

/// Trusted no-op sequencing statement returned after the write has executed in
/// Rust. It carries no business SQL and exists only so the TS caller can keep
/// its receipt/audit/outbox batch in the original order.
pub const SEQUENCING_STATEMENT: &str = "SELECT 1";

pub struct FinanceOwnerWriteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: &'a OwnerWriteCommand,
    pub key: &'a str,
}

/// Composition-owned session/context resolution. The owner router never mints
/// an actor, Company or authority.
pub trait FinanceOwnerWriteBackend: Send + Sync {
    fn execute<'a>(&'a self, request: FinanceOwnerWriteRequest<'a>) -> FinanceOwnerWriteFuture<'a>;
}

#[derive(Clone, Debug, Serialize)]
pub struct FinanceOwnerWriteResponse {
    pub data: OwnerWriteOutcome,
}

fn outcome_json(outcome: OwnerWriteOutcome) -> Value {
    let mut data = json!({"ok": true, "kind": outcome.kind, "rows": outcome.rows,
        "sequencing": {"sql": SEQUENCING_STATEMENT, "values": []}});
    if let Some(result) = outcome.result {
        data["result"] = result;
    }
    json!({"data": data})
}

#[derive(Clone)]
pub struct FinanceOwnerWriteTarget {
    pub host: String,
    pub holding_slug: String,
    /// Exact browser origin for this registered Holding.
    pub origin: String,
    pub backend: Arc<dyn FinanceOwnerWriteBackend>,
}

pub struct FinanceOwnerWriteHttpState {
    targets: BTreeMap<(String, String), FinanceOwnerWriteTarget>,
    company_targets: BTreeMap<String, Arc<dyn FinanceOwnerWriteBackend>>,
    /// Present only for a single registered Company. A static one-Company
    /// deployment keeps working when the private caller's Company path is a
    /// data fixture, while multiple targets stay fail-closed.
    default_company: Option<Arc<dyn FinanceOwnerWriteBackend>>,
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unique_header<'a>(
    headers: &'a HeaderMap,
    name: HeaderName,
) -> Result<Option<&'a str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

fn command_key(headers: &HeaderMap) -> Result<String, BusinessError> {
    let key = unique_header(headers, HeaderName::from_static("idempotency-key"))?
        .filter(|key| {
            (8..=180).contains(&key.len())
                && key
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'.' | b'-'))
        })
        .ok_or_else(invalid)?
        .to_owned();
    Ok(key)
}

fn valid_origin(origin: &str) -> bool {
    origin.strip_prefix("https://").is_some_and(|rest| {
        !rest.is_empty()
            && !rest
                .bytes()
                .any(|byte| matches!(byte, b'/' | b'?' | b'#' | b'@' | b':'))
    }) || origin
        .strip_prefix("http://127.0.0.1:")
        .is_some_and(|port| {
            !port.is_empty() && port.len() <= 5 && port.bytes().all(|byte| byte.is_ascii_digit())
        })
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

async fn decode(request: Request) -> Result<OwnerWriteCommand, BusinessError> {
    if request.uri().query().is_some() {
        return Err(invalid());
    }
    let content_type = unique_header(request.headers(), header::CONTENT_TYPE)?;
    if content_type != Some("application/json") {
        return Err(invalid());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid())?;
    if bytes.is_empty() || bytes.len() > BODY_LIMIT {
        return Err(invalid());
    }
    let command: OwnerWriteCommand = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if !supported(&command.kind) {
        return Err(invalid());
    }
    validate(&command.kind, &command.values)?;
    command.envelope().validate()?;
    Ok(command)
}

fn target<'a>(
    state: &'a FinanceOwnerWriteHttpState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a FinanceOwnerWriteTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?
        .split(':')
        .next()
        .unwrap_or_default()
        .to_owned();
    let target = state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(missing)?;
    match unique_header(headers, header::ORIGIN)? {
        Some(origin) if origin == target.origin => Ok(()),
        _ => Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        )),
    }
    .map(|()| target)
}

async fn write(
    State(state): State<Arc<FinanceOwnerWriteHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let host = headers
        .get(header::HOST)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default()
        .to_owned();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let key = command_key(&headers)?;
        let command = decode(request).await?;
        target
            .backend
            .execute(FinanceOwnerWriteRequest {
                host: &host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: &command,
                key: key.as_str(),
            })
            .await
    }
    .await;
    match result {
        Ok(outcome) => json_response(StatusCode::OK, outcome_json(outcome)),
        Err(error) => error_response(error),
    }
}

/// Company-keyed system route for workers holding a Company id but no browser
/// WorkContext. Reachable only on the private native API.
async fn company_write(
    State(state): State<Arc<FinanceOwnerWriteHttpState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let backend = state
            .company_targets
            .get(&company_id)
            .or(state.default_company.as_ref())
            .ok_or_else(missing)?;
        let key = command_key(request.headers())?;
        let headers = request.headers().clone();
        let command = decode(request).await?;
        backend
            .execute(FinanceOwnerWriteRequest {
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
        Ok(outcome) => json_response(StatusCode::OK, outcome_json(outcome)),
        Err(error) => error_response(error),
    }
}

/// Plan an owner-owned caller-unit read. No SQL is accepted from the wire: the
/// allow-listed read `kind` resolves to the exact statement in the native read
/// registry, which the TS caller prepares and executes on its own open unit.
/// Reads carry no write ledger and never execute here.
async fn plan_read(
    State(state): State<Arc<FinanceOwnerWriteHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let _target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        if unique_header(request.headers(), header::CONTENT_TYPE)? != Some("application/json") {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let command: OwnerWriteCommand = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if let Some(fragments) = &command.fragments {
            // Fragment-template channel (ops/collaboration precedent): the
            // kind must resolve to a registered template, every fragment
            // must pass the planner guards and byte-match the closed
            // allow-list, and the assembled statement must carry exactly
            // the template bind count before any caller value is planned.
            let statement =
                crate::adapters::native_finance_read_sql::fragment_template(&command.kind)
                    .ok_or_else(invalid)?;
            let assembled = match &command.scheduled_fragment {
                Some(scheduled) => crate::adapters::native_finance_read_sql::assembled_scheduled_fragment_read(
                    &command.kind,
                    fragments,
                    scheduled,
                ),
                None => crate::adapters::native_finance_read_sql::assembled_fragment_read(
                    &command.kind,
                    fragments,
                ),
            }
            .and_then(|result| result.ok())
            .ok_or_else(invalid)?;
            if command.values.len() != statement.bind_count
                || assembled.matches('?').count() != statement.bind_count
            {
                return Err(invalid());
            }
            return Ok(json!({
                "statements": [{ "sql": assembled, "values": command.values }]
            }));
        }
        if command.scheduled_fragment.is_some() {
            return Err(invalid());
        }
        if let Some(guard) = crate::adapters::native_finance_read_sql::guard_statement(&command.kind) {
            let operation = command.operation.as_deref().ok_or_else(invalid)?;
            if command.values.len() != guard.bind_count {
                return Err(invalid());
            }
            let key = unique_header(&headers, HeaderName::from_static("idempotency-key"))?;
            let mut values = vec![json!(key), json!(operation)];
            values.extend(command.values.iter().cloned());
            return Ok(json!({
                "statements": [{ "sql": format!("INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({}) THEN 1 ELSE 0 END)", guard.condition), "values": values }]
            }));
        }
        if crate::adapters::native_finance_read_sql::is_fragment_read(&command.kind) {
            return Err(invalid());
        }
        let statement = crate::adapters::native_finance_read_sql::read_statement(&command.kind)
            .ok_or_else(invalid)?;
        if command.values.len() != statement.bind_count {
            return Err(invalid());
        }
        Ok(json!({
            "statements": [{ "sql": statement.sql, "values": command.values }]
        }))
    }
    .await;
    match result {
        Ok(data) => json_response(StatusCode::OK, json!({"data": data})),
        Err(error) => error_response(error),
    }
}

/// Plan a fixed caller-unit lock. The owner returns the registered statement
/// and the caller batches it on its own open unit, preserving lock order and
/// the surrounding serializable transaction.
async fn plan_lock(
    State(state): State<Arc<FinanceOwnerWriteHttpState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let _target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        if unique_header(request.headers(), header::CONTENT_TYPE)? != Some("application/json") {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let command: OwnerWriteCommand = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        if !command.kind.starts_with("finance_lock_") {
            return Err(invalid());
        }
        let lock = crate::adapters::native_finance_lock_sql::lock_statement(&command.kind)
            .ok_or_else(invalid)?;
        if command.values.len() != lock.bind_count {
            return Err(invalid());
        }
        Ok(json!({
            "kind": command.kind,
            "statements": [{ "sql": lock.sql, "values": command.values }]
        }))
    }
    .await;
    match result {
        Ok(data) => json_response(StatusCode::OK, json!({"data": data})),
        Err(error) => error_response(error),
    }
}

/// Browser-facing router: exact registered Holding host/origin + one key.
pub fn owner_write_router(targets: Vec<FinanceOwnerWriteTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        let host = target.host.split(':').next().unwrap_or_default().to_owned();
        if host.is_empty()
            || target.holding_slug.is_empty()
            || target.holding_slug.len() > 128
            || !target.holding_slug.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
            })
            || !valid_origin(&target.origin)
            || configured
                .insert((host, target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/owner-write",
            post(write),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/command-plan",
            post(plan_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/lock-plan",
            post(plan_lock),
        )
        .with_state(Arc::new(FinanceOwnerWriteHttpState {
            targets: configured,
            company_targets: BTreeMap::new(),
            default_company: None,
        })))
}

/// Read-only command-plan router. It exposes only the owner read planner; the
/// browser owner-write route remains on the authenticated owner-write mount.
pub fn command_plan_router(targets: Vec<FinanceOwnerWriteTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        let host = target.host.split(':').next().unwrap_or_default().to_owned();
        if host.is_empty()
            || target.holding_slug.is_empty()
            || target.holding_slug.len() > 128
            || !target.holding_slug.bytes().all(|byte| {
                byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
            })
            || !valid_origin(&target.origin)
            || configured
                .insert((host, target.holding_slug.clone()), target)
                .is_some()
        {
            return Err(invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/holdings/{holding_slug}/finance/command-plan",
            post(plan_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/finance/lock-plan",
            post(plan_lock),
        )
        .with_state(Arc::new(FinanceOwnerWriteHttpState {
            targets: configured,
            company_targets: BTreeMap::new(),
            default_company: None,
        })))
}

/// System router keyed by exact Company id.
pub fn owner_write_company_router(
    pairs: Vec<(String, Arc<dyn FinanceOwnerWriteBackend>)>,
) -> Result<Router, BusinessError> {
    let mut company_targets = BTreeMap::new();
    for (company, backend) in pairs {
        if company.is_empty() || company_targets.insert(company, backend).is_some() {
            return Err(invalid());
        }
    }
    let default_company = if company_targets.len() == 1 {
        company_targets.values().next().cloned()
    } else {
        None
    };
    Ok(Router::new()
        .route(
            "/api/v1/companies/{company_id}/finance/owner-write",
            post(company_write),
        )
        .with_state(Arc::new(FinanceOwnerWriteHttpState {
            targets: BTreeMap::new(),
            company_targets,
            default_company,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::body::Body;
    use std::sync::Mutex;

    #[derive(Default)]
    struct FakeBackend {
        seen: Mutex<Vec<(String, String)>>,
        envelopes: Mutex<Vec<OwnerWriteEnvelope>>,
    }

    impl FinanceOwnerWriteBackend for FakeBackend {
        fn execute<'a>(
            &'a self,
            request: FinanceOwnerWriteRequest<'a>,
        ) -> FinanceOwnerWriteFuture<'a> {
            self.seen
                .lock()
                .unwrap()
                .push((request.command.kind.clone(), request.key.to_owned()));
            let envelope = request.command.envelope();
            self.envelopes.lock().unwrap().push(envelope.clone());
            let kind = request.command.kind.clone();
            Box::pin(async move {
                Ok(OwnerWriteOutcome {
                    kind,
                    rows: 1,
                    result: envelope.result,
                })
            })
        }
    }

    fn state(target: FinanceOwnerWriteTarget) -> Arc<FinanceOwnerWriteHttpState> {
        Arc::new(FinanceOwnerWriteHttpState {
            targets: BTreeMap::from([((target.host.clone(), target.holding_slug.clone()), target)]),
            company_targets: BTreeMap::new(),
            default_company: None,
        })
    }

    fn post(origin: Option<&str>, key: Option<&str>, body: &str) -> Request {
        let mut builder = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("content-type", "application/json");
        if let Some(origin) = origin {
            builder = builder.header("origin", origin);
        }
        if let Some(key) = key {
            builder = builder.header("idempotency-key", key);
        }
        builder.body(Body::from(body.to_owned())).unwrap()
    }

    #[test]
    fn configuration_rejects_unregistered_or_duplicate_targets() {
        let backend: Arc<dyn FinanceOwnerWriteBackend> = Arc::new(FakeBackend::default());
        let good = FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(owner_write_router(vec![good.clone()]).is_ok());
        let mut bad = good.clone();
        bad.origin = "http://acme.example.test".into();
        assert!(owner_write_router(vec![bad]).is_err());
        assert!(owner_write_router(vec![good.clone(), good]).is_err());
    }

    #[tokio::test]
    async fn write_requires_exact_origin_and_key_and_forwards_kind() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        });
        let body = r#"{"kind":"finance_stmt_1","values":[1,"id"],"now":1}"#;
        let response = write(
            State(state.clone()),
            Path("acme".into()),
            post(Some("https://evil.test"), Some("owner-key-0001"), body),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        let response = write(
            State(state.clone()),
            Path("acme".into()),
            post(Some("https://acme.example.test"), None, body),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let response = write(
            State(state),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-0001"),
                body,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let payload: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(payload["data"]["kind"], "finance_stmt_1");
        assert_eq!(payload["data"]["rows"], 1);
        assert_eq!(payload["data"]["sequencing"]["sql"], SEQUENCING_STATEMENT);
        assert_eq!(
            backend.seen.lock().unwrap().as_slice(),
            [("finance_stmt_1".to_owned(), "owner-key-0001".to_owned())]
        );
    }

    #[tokio::test]
    async fn unknown_kinds_are_rejected_before_the_backend() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        });
        let response = write(
            State(state),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-0002"),
                r#"{"kind":"not_an_owner_write","values":[1]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn sql_text_in_values_is_rejected() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        });
        let response = write(
            State(state),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-0003"),
                r#"{"kind":"finance_stmt_1","values":[{"sql":"DELETE FROM finance_journals"}]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn command_plan_returns_the_registered_read_statement() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        });
        let response = plan_read(
            State(state),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                None,
                r#"{"kind":"finance_rd_asset_policy_row","values":["company-1","policy-1"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let payload: Value = serde_json::from_slice(&bytes).unwrap();
        let planned = &payload["data"]["statements"][0];
        let expected =
            crate::adapters::native_finance_read_sql::read_statement("finance_rd_asset_policy_row")
                .expect("registered read")
                .sql;
        assert_eq!(planned["sql"], expected);
        assert_eq!(planned["values"][0], "company-1");
        assert_eq!(planned["values"][1], "policy-1");
        // A read plan never reaches the write backend.
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn command_plan_serves_the_fin4_read_family() {
        let backend = Arc::new(FakeBackend::default());
        let cases: &[(&str, &str)] = &[
            (
                "finance_rd_fin4_customer_party",
                r#"["party-1","company-1"]"#,
            ),
            (
                "finance_rd_fin4_revenue_contract_row",
                r#"["contract-1","company-1"]"#,
            ),
            (
                "finance_rd_fin4_payment_row",
                r#"["payment-1","company-1"]"#,
            ),
            (
                "finance_rd_fin4_active_chart_row",
                r#"["chart-1","company-1"]"#,
            ),
            ("finance_rd_fin4_period_row", r#"["period-1","company-1"]"#),
            ("finance_rd_fin4_bank_txn_row", r#"["txn-1","company-1"]"#),
            ("finance_rd_fin4_control_accounts", r#"["company-1"]"#),
            (
                "finance_rd_fin4_bank_closing",
                r#"["company-1","bank-1","2026-01-31"]"#,
            ),
            (
                "finance_rd_fin4_ledger_signed",
                r#"["company-1","account-1","2026-01-31"]"#,
            ),
        ];
        for (kind, values) in cases {
            let state = state(FinanceOwnerWriteTarget {
                host: "acme.example.test".into(),
                holding_slug: "acme".into(),
                origin: "https://acme.example.test".into(),
                backend: backend.clone(),
            });
            let body = format!(r#"{{"kind":"{kind}","values":{values}}}"#);
            let response = plan_read(
                State(state),
                Path("acme".into()),
                post(Some("https://acme.example.test"), None, &body),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK, "{kind}");
            let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
            let payload: Value = serde_json::from_slice(&bytes).unwrap();
            let expected = crate::adapters::native_finance_read_sql::read_statement(kind)
                .expect("registered read")
                .sql;
            assert_eq!(payload["data"]["statements"][0]["sql"], expected, "{kind}");
        }
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn command_plan_rejects_write_kinds_wrong_binds_and_foreign_origin() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        });

        // A write kind is never planable as a read.
        let response = plan_read(
            State(state.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                None,
                r#"{"kind":"finance_stmt_1","values":["company-1","id-1"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

        // The value count must match the planned statement's binds.
        let response = plan_read(
            State(state.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                None,
                r#"{"kind":"finance_rd_asset_policy_row","values":["company-1"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);

        // The registered origin is enforced for plan reads too.
        let response = plan_read(
            State(state),
            Path("acme".into()),
            post(
                Some("https://evil.test"),
                None,
                r#"{"kind":"finance_rd_asset_policy_row","values":["company-1","policy-1"]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn write_forwards_the_envelope_and_returns_the_caller_result() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        });
        let body = r#"{"kind":"currency_preference_insert","values":["company","user","THB",1],"now":1,"operation":"money.preference.set","recordId":"company:user","requestHash":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa","result":{"currency":"THB"},"authority":{"companyId":"company"}}"#;
        let response = write(
            State(state),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-envelope"),
                body,
            ),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let payload: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(payload["data"]["result"], json!({"currency": "THB"}));
        assert_eq!(payload["data"]["sequencing"]["sql"], SEQUENCING_STATEMENT);
        let envelopes = backend.envelopes.lock().unwrap();
        assert_eq!(envelopes.len(), 1);
        assert_eq!(
            envelopes[0].operation.as_deref(),
            Some("money.preference.set")
        );
        assert_eq!(envelopes[0].record_id.as_deref(), Some("company:user"));
        assert_eq!(
            envelopes[0].request_hash.as_deref(),
            Some("a".repeat(64).as_str())
        );
    }

    #[tokio::test]
    async fn write_rejects_unbounded_envelope_before_the_backend() {
        let backend = Arc::new(FakeBackend::default());
        let state = state(FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        });
        for body in [
            r#"{"kind":"currency_preference_insert","values":["a"],"operation":"bad operation"}"#,
            r#"{"kind":"currency_preference_insert","values":["a"],"requestHash":"short"}"#,
            r#"{"kind":"currency_preference_insert","values":["a"],"authority":[]}"#,
        ] {
            let response = write(
                State(state.clone()),
                Path("acme".into()),
                post(
                    Some("https://acme.example.test"),
                    Some("owner-key-invalid-env"),
                    body,
                ),
            )
            .await;
            assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
        }
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    async fn body_text(response: Response) -> (StatusCode, String) {
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, String::from_utf8(bytes.to_vec()).unwrap())
    }

    fn assert_secured(response: &Response) {
        assert_eq!(response.headers()["content-type"], "application/json");
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert_eq!(response.headers()["referrer-policy"], "no-referrer");
        assert_eq!(response.headers()["x-content-type-options"], "nosniff");
    }

    const INVALID_BODY: &str = r#"{"error":{"code":"FINANCE_OWNER_WRITE_INVALID","message":"Review the finance owner write request."}}"#;

    fn target(backend: Arc<dyn FinanceOwnerWriteBackend>) -> FinanceOwnerWriteTarget {
        FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
    }

    #[tokio::test]
    async fn write_success_exact_bytes_and_security_headers() {
        let backend = Arc::new(FakeBackend::default());
        let response = write(
            State(state(target(backend.clone()))),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-0004"),
                r#"{"kind":"finance_stmt_1","values":[1,"id"],"now":1}"#,
            ),
        )
        .await;
        assert_secured(&response);
        let (status, body) = body_text(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            body,
            r#"{"data":{"kind":"finance_stmt_1","ok":true,"rows":1,"sequencing":{"sql":"SELECT 1","values":[]}}}"#
        );
    }

    #[tokio::test]
    async fn write_errors_exact_bytes_status_and_headers() {
        let backend = Arc::new(FakeBackend::default());
        let mounted = state(target(backend.clone()));
        // Unknown holding: NOT_FOUND.
        let response = write(
            State(mounted.clone()),
            Path("nope".into()),
            post(
                Some("https://acme.example.test"),
                Some("owner-key-0005"),
                r#"{"kind":"finance_stmt_1","values":[1],"now":1}"#,
            ),
        )
        .await;
        assert_secured(&response);
        let (status, body) = body_text(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            body,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );
        // Foreign origin: ORIGIN_FORBIDDEN.
        let response = write(
            State(mounted.clone()),
            Path("acme".into()),
            post(
                Some("https://evil.test"),
                Some("owner-key-0005"),
                r#"{"kind":"finance_stmt_1","values":[1],"now":1}"#,
            ),
        )
        .await;
        assert_secured(&response);
        let (status, body) = body_text(response).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert_eq!(
            body,
            r#"{"error":{"code":"ORIGIN_FORBIDDEN","message":"Use the application origin."}}"#
        );
        // Missing idempotency key: FINANCE_OWNER_WRITE_INVALID.
        let response = write(
            State(mounted),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                None,
                r#"{"kind":"finance_stmt_1","values":[1],"now":1}"#,
            ),
        )
        .await;
        assert_secured(&response);
        let (status, body) = body_text(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(body, INVALID_BODY);
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn company_write_forwards_without_origin_and_rejects_unknown_company() {
        let backend = Arc::new(FakeBackend::default());
        let backend_dyn: Arc<dyn FinanceOwnerWriteBackend> = backend.clone();
        let mounted = Arc::new(FinanceOwnerWriteHttpState {
            targets: BTreeMap::new(),
            company_targets: BTreeMap::from([("company-1".to_owned(), backend_dyn)]),
            default_company: None,
        });
        let body = r#"{"kind":"finance_stmt_1","values":[1,"id"],"now":1}"#;
        // The TS system variant sends no Origin header.
        let response = company_write(
            State(mounted.clone()),
            Path("company-1".into()),
            post(None, Some("owner-key-0006"), body),
        )
        .await;
        assert_secured(&response);
        let (status, text) = body_text(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            text,
            r#"{"data":{"kind":"finance_stmt_1","ok":true,"rows":1,"sequencing":{"sql":"SELECT 1","values":[]}}}"#
        );
        let response = company_write(
            State(mounted),
            Path("company-9".into()),
            post(None, Some("owner-key-0006"), body),
        )
        .await;
        let (status, text) = body_text(response).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert_eq!(
            text,
            r#"{"error":{"code":"NOT_FOUND","message":"Not found."}}"#
        );
        assert_eq!(
            backend.seen.lock().unwrap().as_slice(),
            [("finance_stmt_1".to_owned(), "owner-key-0006".to_owned())]
        );
    }

    #[tokio::test]
    async fn lock_plan_returns_registered_statement_and_rejects_other_kinds() {
        let backend = Arc::new(FakeBackend::default());
        let mounted = state(target(backend.clone()));
        let response = plan_lock(
            State(mounted.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                None,
                r#"{"kind":"finance_lock_charts_dimensions_share","values":[]}"#,
            ),
        )
        .await;
        assert_secured(&response);
        let (status, text) = body_text(response).await;
        assert_eq!(status, StatusCode::OK);
        let payload: Value = serde_json::from_str(&text).unwrap();
        let lock = crate::adapters::native_finance_lock_sql::lock_statement(
            "finance_lock_charts_dimensions_share",
        )
        .expect("registered lock");
        assert_eq!(
            payload["data"]["kind"],
            "finance_lock_charts_dimensions_share"
        );
        assert_eq!(payload["data"]["statements"][0]["sql"], lock.sql);
        assert_eq!(payload["data"]["statements"][0]["values"], json!([]));
        // A read kind and a write kind are never planable as a lock.
        for body in [
            r#"{"kind":"finance_rd_asset_policy_row","values":["company-1","policy-1"]}"#,
            r#"{"kind":"finance_stmt_1","values":[1]}"#,
            r#"{"kind":"finance_lock_charts_dimensions_share","values":["extra"]}"#,
        ] {
            let response = plan_lock(
                State(mounted.clone()),
                Path("acme".into()),
                post(Some("https://acme.example.test"), None, body),
            )
            .await;
            let (status, text) = body_text(response).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
            assert_eq!(text, INVALID_BODY, "{body}");
        }
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn command_plan_router_matches_host_with_port() {
        let backend = Arc::new(FakeBackend::default());
        let registered = FinanceOwnerWriteTarget {
            host: "acme.example.test:8443".into(),
            ..target(backend.clone())
        };
        assert!(command_plan_router(vec![registered]).is_ok());
        // The TS read client sends Host = URL(origin).host, port included;
        // the lookup strips the port, so the registered key must strip it too.
        let mounted = state(FinanceOwnerWriteTarget {
            host: "acme.example.test".into(),
            ..target(backend.clone())
        });
        let request = Request::builder()
            .method("POST")
            .uri("/api/v1/holdings/acme/finance/command-plan")
            .header("host", "acme.example.test:8443")
            .header("origin", "https://acme.example.test")
            .header("content-type", "application/json")
            .body(Body::from(
                r#"{"kind":"finance_rd_asset_policy_row","values":["company-1","policy-1"]}"#,
            ))
            .unwrap();
        let response = plan_read(State(mounted), Path("acme".into()), request).await;
        assert_eq!(response.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn plan_routes_reject_non_json_content_type() {
        let backend = Arc::new(FakeBackend::default());
        let mounted = state(target(backend.clone()));
        let request = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("origin", "https://acme.example.test")
            .header("content-type", "text/plain")
            .body(Body::from(
                r#"{"kind":"finance_rd_asset_policy_row","values":["company-1","policy-1"]}"#,
            ))
            .unwrap();
        let response = plan_read(State(mounted.clone()), Path("acme".into()), request).await;
        let (status, text) = body_text(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(text, INVALID_BODY);
        let request = Request::builder()
            .method("POST")
            .header("host", "acme.example.test")
            .header("origin", "https://acme.example.test")
            .header("content-type", "text/plain")
            .body(Body::from(
                r#"{"kind":"finance_lock_charts_dimensions_share","values":[]}"#,
            ))
            .unwrap();
        let response = plan_lock(State(mounted), Path("acme".into()), request).await;
        let (status, text) = body_text(response).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(text, INVALID_BODY);
        assert!(backend.seen.lock().unwrap().is_empty());
    }
}
