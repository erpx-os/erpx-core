//! Owner-local axum ingress and PostgreSQL store for native guided intake.
//!
//! The router accepts only exact registered Holding targets and forwards the
//! caller's Host, Origin, session and Work context to the injected authority
//! port. The store helpers below are the only SQL in this owner slice: every
//! write runs on the caller's already-open serializable unit through the
//! existing Agent owner-write ledger, and every guard is an owner-authored
//! statement staged through the same unit. Composition owns authority and
//! orchestration; no TypeScript writer is involved.

use crate::application::guided_intake::{
    GuidedIntakeOptions, GuidedIntakeRequest, GuidedIntakeResult, IntakeGovernance, IntakeSource,
    PrepareInput, PreviousIntake,
};
use erpx_agent_server::public::guided_intake_ports::{
    AiProviderSnapshot, GuidedIntakeStatement, GuidedIntakeStatementKind,
};
use erpx_agent_server::public::native_assistant_sources::{
    SQL_ASSISTANT_SOURCES, AssistantSourceRef, guide_reference,
};
use erpx_agent_server::public::owner_write::{
    AG_WORKSPACE_TURN_FAILED, AG_WORKSPACE_TURN_INSERT, AG_WORKSPACE_TURN_READY,
    OwnerWriteCommand, OwnerWriteError, PgOwnerWrite, execute_owner_write,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::get, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgConnection, Row};
use std::collections::BTreeMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

const BODY_LIMIT: usize = 16 * 1024;
const API_TRANSPORT_HEADER: HeaderName = HeaderName::from_static("x-erpx-api-transport");
const STORE_ERROR: &str = "AI_STORE_UNAVAILABLE";

fn invalid() -> BusinessError {
    BusinessError::invalid("GUIDED_INTAKE_REQUEST_INVALID", "Use one bounded guided-intake request.")
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Assistant intake not found.")
}

fn store_failed() -> BusinessError {
    BusinessError::new(FailureKind::Unavailable, STORE_ERROR, "The guided-intake store is unavailable.")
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
    let status = if error.code == "INTERNAL_ERROR" {
        StatusCode::INTERNAL_SERVER_ERROR
    } else {
        status(error.kind)
    };
    (
        status,
        Json(json!({"error":{"code":error.code,"message":error.message}})),
    )
        .into_response()
}

fn bounded(body: Value) -> Response {
    let mut response = (StatusCode::OK, Json(json!({"data": body}))).into_response();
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

fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_')
}

fn valid_origin(value: &str) -> bool {
    value
        .strip_prefix("https://")
        .is_some_and(|rest| !rest.is_empty() && !rest.contains('/') && !rest.contains('@'))
}

fn unique_header(headers: &HeaderMap, name: HeaderName) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first.map(|value| value.to_str().map_err(|_| invalid())).transpose()
}

/// One exact, registered `(Host, holding slug)` target with its browser origin.
#[derive(Clone, Debug)]
pub struct GuidedIntakeTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
}

pub struct GuidedIntakeHttpTarget {
    pub target: GuidedIntakeTarget,
    pub backend: Arc<dyn GuidedIntakeBackend>,
}

/// Composition-owned authority and orchestration seam. No SQL or pool here.
pub trait GuidedIntakeBackend: Send + Sync {
    fn options<'a>(
        &'a self,
        request: GuidedIntakeHttpRequest<'a>,
    ) -> Pin<Box<dyn Future<Output = Result<GuidedIntakeOptions, BusinessError>> + Send + 'a>>;

    fn prepare<'a>(
        &'a self,
        request: GuidedIntakeHttpRequest<'a>,
        input: PrepareInput,
    ) -> Pin<Box<dyn Future<Output = Result<GuidedIntakeResult, BusinessError>> + Send + 'a>>;
}

/// Bounded transport facts forwarded to the authority port. The key is present
/// only on POST; GET is read-only.
#[derive(Clone, Copy)]
pub struct GuidedIntakeHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub key: Option<&'a str>,
}

struct RouterState {
    targets: BTreeMap<(String, String), GuidedIntakeHttpTarget>,
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid("GUIDED_INTAKE_CONFIG_INVALID", "Use exact distinct registered Holding targets.")
}

/// Owner ingress. Composition supplies one backend per registered Holding.
pub fn router(targets: Vec<GuidedIntakeHttpTarget>) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for entry in targets {
        let target = entry.target;
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    GuidedIntakeHttpTarget { target, backend: entry.backend },
                )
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
            "/api/v1/holdings/{holding_slug}/assistant/intake",
            get(options).post(prepare),
        )
        .with_state(Arc::new(RouterState { targets: configured })))
}

/// One owner pool is intentionally not exposed here: the authority port owns
/// the caller's transaction. This constructor is the composition mount point.
pub fn router_with_backends(
    targets: impl IntoIterator<Item = (GuidedIntakeTarget, Arc<dyn GuidedIntakeBackend>)>,
) -> Result<Router, BusinessError> {
    router(
        targets
            .into_iter()
            .map(|(target, backend)| GuidedIntakeHttpTarget { target, backend })
            .collect(),
    )
}

fn target<'a>(
    state: &'a RouterState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a GuidedIntakeHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|host| !host.is_empty())
        .ok_or_else(missing)?;
    state
        .targets
        .get(&(host.to_owned(), slug.to_owned()))
        .ok_or_else(missing)
}

fn origin(target: &GuidedIntakeHttpTarget, headers: &HeaderMap) -> Result<(), BusinessError> {
    if unique_header(headers, header::ORIGIN)? != Some(target.target.origin.as_str()) {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "ORIGIN_FORBIDDEN",
            "Use the application origin.",
        ));
    }
    Ok(())
}

fn key(headers: &HeaderMap) -> Result<&str, BusinessError> {
    let raw = unique_header(headers, HeaderName::from_static("idempotency-key"))?
        .ok_or_else(|| BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key."))?;
    if raw.chars().count() < 8 || raw.chars().count() > 100 || !raw.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-') {
        return Err(BusinessError::invalid("COMMAND_KEY_REQUIRED", "Use a valid Idempotency-Key."));
    }
    Ok(raw)
}

fn content_type(headers: &HeaderMap) -> Result<(), BusinessError> {
    if !unique_header(headers, header::CONTENT_TYPE)?.is_some_and(|value| {
        value
            .split(';')
            .next()
            .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
    }) {
        return Err(invalid());
    }
    Ok(())
}

async fn body(request: Request) -> Result<Value, BusinessError> {
    let bytes = to_bytes(request.into_body(), BODY_LIMIT).await.map_err(|_| invalid())?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if !value.is_object() || serde_json::from_value::<PrepareInput>(value.clone()).is_err() {
        return Err(invalid());
    }
    Ok(value)
}

macro_rules! intake_expected_type {
    ($expected:literal, $value:expr) => {
        match $value {
            None => concat!("Invalid input: expected ", $expected, ", received undefined"),
            Some(Value::Null) => concat!("Invalid input: expected ", $expected, ", received null"),
            Some(Value::Bool(_)) => concat!("Invalid input: expected ", $expected, ", received boolean"),
            Some(Value::Number(_)) => concat!("Invalid input: expected ", $expected, ", received number"),
            Some(Value::String(_)) => concat!("Invalid input: expected ", $expected, ", received string"),
            Some(Value::Array(_)) => concat!("Invalid input: expected ", $expected, ", received array"),
            Some(Value::Object(_)) => concat!("Invalid input: expected ", $expected, ", received object"),
        }
    };
}

async fn public_body(request: Request) -> Result<PrepareInput, BusinessError> {
    let invalid_transport = || BusinessError::invalid("GUIDED_INTAKE_REQUEST_INVALID", "Review the guided-intake request.");
    let validation = |message| BusinessError::invalid("VALIDATION_FAILED", message);
    let bytes = to_bytes(request.into_body(), BODY_LIMIT).await.map_err(|_| invalid_transport())?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| {
        BusinessError::new(FailureKind::Unavailable, "INTERNAL_ERROR", "The request could not be completed.")
    })?;
    let fields = value.as_object().ok_or_else(|| validation(intake_expected_type!("object", Some(&value))))?;
    let raw_message = fields.get("message");
    let message = raw_message.and_then(Value::as_str)
        .ok_or_else(|| validation(intake_expected_type!("string", raw_message)))?
        .trim_matches(|character: char| character == '\u{feff}' || (character.is_whitespace() && character != '\u{85}'));
    match message.encode_utf16().count() {
        0..=2 => return Err(validation("Too small: expected string to have >=3 characters")),
        4001.. => return Err(validation("Too big: expected string to have <=4000 characters")),
        _ => {}
    }
    let path = fields.get("contextPath");
    let context_path = match path {
        None => "/home",
        Some(path) => path.as_str().ok_or_else(|| validation(intake_expected_type!("string", Some(path))))?,
    };
    match context_path.encode_utf16().count() {
        0 => return Err(validation("Too small: expected string to have >=1 characters")),
        1501.. => return Err(validation("Too big: expected string to have <=1500 characters")),
        _ => {}
    }
    let normalized = json!({"message": message, "contextPath": context_path});
    if message.chars().count() > 4000
        || context_path.chars().count() > 1500
        || normalized.to_string().chars().count() > 16_000
    {
        return Err(invalid_transport());
    }
    Ok(PrepareInput { message: message.to_owned(), context_path: context_path.to_owned() })
}

async fn options(
    State(state): State<Arc<RouterState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let target = target(&state, &headers, &slug)?;
        let public = unique_header(&headers, API_TRANSPORT_HEADER)? == Some("public");
        if !public && request.uri().query().is_some_and(|query| !query.is_empty()) {
            return Err(invalid());
        }
        origin(target, &headers)?;
        target
            .backend
            .options(GuidedIntakeHttpRequest {
                host: &target.target.host,
                holding_slug: &target.target.holding_slug,
                headers: &headers,
                key: None,
            })
            .await
    }
    .await;
    match result.and_then(|body| serde_json::to_value(body).map_err(|_| invalid())) {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

async fn prepare(
    State(state): State<Arc<RouterState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let headers = request.headers().clone();
        let target = target(&state, &headers, &slug)?;
        let public = unique_header(&headers, API_TRANSPORT_HEADER)? == Some("public");
        if !public && request.uri().query().is_some_and(|query| !query.is_empty()) {
            return Err(invalid());
        }
        origin(target, &headers)?;
        let key = key(&headers)?;
        let input = if public {
            public_body(request).await?
        } else {
            content_type(&headers)?;
            serde_json::from_value(body(request).await?).map_err(|_| invalid())?
        };
        if !input.valid() {
            return Err(invalid());
        }
        target
            .backend
            .prepare(
                GuidedIntakeHttpRequest {
                    host: &target.target.host,
                    holding_slug: &target.target.holding_slug,
                    headers: &headers,
                    key: Some(key),
                },
                input,
            )
            .await
    }
    .await;
    match result.and_then(|body| serde_json::to_value(body).map_err(|_| invalid())) {
        Ok(body) => bounded(body),
        Err(error) => error_response(error),
    }
}

// ---------------------------------------------------------------------------
// Owner store. All helpers borrow the caller's serializable connection; no
// helper opens a pool, starts a transaction or commits one.
// ---------------------------------------------------------------------------

fn bind_values<'q>(mut query: sqlx::query::Query<'q, sqlx::Postgres, <sqlx::Postgres as sqlx::Database>::Arguments>, values: &'q [Value]) -> sqlx::query::Query<'q, sqlx::Postgres, <sqlx::Postgres as sqlx::Database>::Arguments> {
    for value in values {
        query = match value {
            Value::Null => query.bind(Option::<String>::None),
            Value::Bool(value) => query.bind(*value),
            Value::Number(number) if number.is_i64() => query.bind(number.as_i64().unwrap_or(0)),
            Value::Number(number) if number.is_u64() => query.bind(number.as_u64().unwrap_or(0) as i64),
            Value::Number(number) => query.bind(number.as_f64().unwrap_or(0.0)),
            Value::String(value) => query.bind(value.clone()),
            other => query.bind(other.to_string()),
        };
    }
    query
}

/// Execute one owner-authored statement on the caller's unit. Workflow guard
/// statements retain `?` placeholders; Agent statements already use `$n`.
pub async fn stage_statement(
    connection: &mut PgConnection,
    sql: &str,
    values: &[Value],
) -> Result<(), BusinessError> {
    let placeholders = sql.matches('?').count();
    if placeholders == 0 {
        bind_values(sqlx::query(AssertSqlSafe(sql)), values)
            .execute(&mut *connection)
            .await
            .map_err(|_| store_failed())?;
        return Ok(());
    }
    if placeholders != values.len() {
        return Err(store_failed());
    }
    let mut rendered = String::with_capacity(sql.len() + placeholders * 3);
    let mut parts = sql.split('?');
    rendered.push_str(parts.next().unwrap_or_default());
    for index in 1..=placeholders {
        rendered.push('$');
        rendered.push_str(&index.to_string());
        rendered.push_str(parts.next().unwrap_or_default());
    }
    bind_values(sqlx::query(AssertSqlSafe(rendered.as_str())), values)
        .execute(&mut *connection)
        .await
        .map_err(|_| store_failed())?;
    Ok(())
}

/// Stage one typed guided-intake guard statement (lock or assertion).
pub async fn stage_guard(
    connection: &mut PgConnection,
    statement: &GuidedIntakeStatement,
) -> Result<(), BusinessError> {
    if statement.kind == GuidedIntakeStatementKind::Lock {
        // Locks are owner-authored `SELECT ... FOR SHARE` with positional binds.
        let mut query = sqlx::query(AssertSqlSafe(statement.sql.as_str()));
        for value in &statement.values {
            query = match value {
                Value::Null => query.bind(Option::<String>::None),
                Value::Bool(value) => query.bind(*value),
                Value::Number(number) if number.is_i64() => query.bind(number.as_i64().unwrap_or(0)),
                Value::Number(number) if number.is_u64() => query.bind(number.as_u64().unwrap_or(0) as i64),
                Value::Number(number) => query.bind(number.as_f64().unwrap_or(0.0)),
                Value::String(value) => query.bind(value.clone()),
                other => query.bind(other.to_string()),
            };
        }
        let _ = query.fetch_all(&mut *connection).await.map_err(|_| store_failed())?;
        return Ok(());
    }
    stage_statement(connection, &statement.sql, &statement.values).await
}

/// Serialize Company request reservations across all AI entry points, on the
/// caller's transaction (the advisory lock is released with that unit).
pub async fn request_quota_lock(connection: &mut PgConnection, company: &str) -> Result<(), BusinessError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(company)
        .execute(&mut *connection)
        .await
        .map_err(|_| store_failed())?;
    Ok(())
}

/// The exact retained turn-evidence projection, scoped to one request key.
pub async fn read_previous(connection: &mut PgConnection, id: &str) -> Result<Option<PreviousIntake>, BusinessError> {
    let row = sqlx::query(
        "SELECT t.user_id,t.company_id,t.assignment_id,t.scope_key,t.question,t.paths_json,t.state,t.sources_json,t.answer_json,t.private_session_id,e.governance_snapshot_json \
         FROM ai_workspace_turns t LEFT JOIN ai_invocation_evidence e ON e.turn_id=t.id WHERE t.id=$1 LIMIT 1",
    )
    .bind(id)
    .fetch_optional(&mut *connection)
    .await
    .map_err(|_| store_failed())?;
    let Some(row) = row else { return Ok(None) };
    Ok(Some(PreviousIntake {
        user_id: row.try_get("user_id").map_err(|_| store_failed())?,
        company_id: row.try_get("company_id").map_err(|_| store_failed())?,
        assignment_id: row.try_get("assignment_id").map_err(|_| store_failed())?,
        scope_key: row.try_get("scope_key").map_err(|_| store_failed())?,
        question: row.try_get("question").map_err(|_| store_failed())?,
        paths_json: row.try_get("paths_json").map_err(|_| store_failed())?,
        state: row.try_get("state").map_err(|_| store_failed())?,
        sources_json: row.try_get("sources_json").map_err(|_| store_failed())?,
        answer_json: row.try_get("answer_json").map_err(|_| store_failed())?,
        private_session_id: row.try_get("private_session_id").map_err(|_| store_failed())?,
        governance_snapshot_json: row.try_get("governance_snapshot_json").map_err(|_| store_failed())?,
    }))
}

async fn owner_write(
    connection: &mut PgConnection,
    kind: &'static str,
    values: Vec<Value>,
    company: &str,
    actor: &str,
    now: i64,
    key: String,
) -> Result<Value, OwnerWriteError> {
    let command = OwnerWriteCommand {
        kind,
        values: &values,
        company_id: company,
        actor_id: actor,
        now,
    };
    let mut writer = PgOwnerWrite::new(&mut *connection);
    execute_owner_write(&mut writer, &command, &key).await
}

/// Reserve the retained running turn through the Agent owner-write ledger.
pub async fn reserve_turn(
    connection: &mut PgConnection,
    request: &GuidedIntakeRequest,
    path: &str,
    governance: &IntakeGovernance,
    now: i64,
) -> Result<(), BusinessError> {
    owner_write(
        connection,
        AG_WORKSPACE_TURN_INSERT,
        vec![
            json!(request.key),
            json!(request.company_id),
            json!(request.user_id),
            json!(request.assignment_id),
            json!(request.scope_key),
            json!(format!("intake:{path}")),
            json!(request.message),
            json!(serde_json::to_string(&vec![path]).map_err(|_| store_failed())?),
            json!(now),
            json!(now),
            json!(governance.session_id),
        ],
        &request.company_id,
        &request.user_id,
        now,
        format!("ag-guided-turn:{}", request.key),
    )
    .await
    .map_err(|_| store_failed())?;
    Ok(())
}

/// Mark the reserved turn ready with the exact retained answer and source JSON.
pub async fn ready_turn(
    connection: &mut PgConnection,
    request: &GuidedIntakeRequest,
    result: &GuidedIntakeResult,
    sources_json: &str,
    now: i64,
) -> Result<(), BusinessError> {
    owner_write(
        connection,
        AG_WORKSPACE_TURN_READY,
        vec![
            json!(serde_json::to_string(result).map_err(|_| store_failed())?),
            json!(sources_json),
            json!(now),
            json!(request.key),
        ],
        &request.company_id,
        &request.user_id,
        now,
        format!("ag-guided-ready:{}", request.key),
    )
    .await
    .map_err(|_| store_failed())?;
    Ok(())
}

/// Mark the reserved turn failed with the retained error text.
pub async fn fail_turn(
    connection: &mut PgConnection,
    request: &GuidedIntakeRequest,
    message: &str,
    now: i64,
) -> Result<(), BusinessError> {
    owner_write(
        connection,
        AG_WORKSPACE_TURN_FAILED,
        vec![json!(message), json!(now), json!(request.key)],
        &request.company_id,
        &request.user_id,
        now,
        format!("ag-guided-failed:{}", request.key),
    )
    .await
    .map_err(|_| store_failed())?;
    Ok(())
}

/// The exact retained assistant-source projection, read on this unit.
pub async fn read_sources(
    connection: &mut PgConnection,
    company: &str,
    user: &str,
    assignment: &str,
    scope_key: &str,
    path: &str,
) -> Result<Vec<IntakeSource>, BusinessError> {
    let rows = sqlx::query(SQL_ASSISTANT_SOURCES)
        .bind(company)
        .bind(user)
        .bind(assignment)
        .bind(scope_key)
        .bind(path)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| store_failed())?;
    let mut sources = Vec::new();
    for row in rows {
        let raw: Option<String> = row.try_get("sources_json").map_err(|_| store_failed())?;
        let Some(raw) = raw else { continue };
        let values: Vec<AssistantSourceRef> =
            serde_json::from_str(&raw).map_err(|_| store_failed())?;
        for value in values {
            if value.path == path {
                sources.push(IntakeSource {
                    id: value.id,
                    title: value.title,
                    path: Some(value.path),
                    version: value.version,
                });
            }
        }
    }
    if sources.is_empty() {
        let guide = guide_reference(path)?;
        sources.push(IntakeSource {
            id: guide.id,
            title: guide.title,
            path: Some(guide.path),
            version: guide.version,
        });
    }
    Ok(sources)
}

/// Owner-owned SHA-256 digest (same owner SQL the Agent ledger uses).
pub async fn sha256_hex(connection: &mut PgConnection, value: &str) -> Result<String, BusinessError> {
    sqlx::query_scalar("SELECT encode(sha256(convert_to($1,'UTF8')),'hex')")
        .bind(value)
        .fetch_one(&mut *connection)
        .await
        .map_err(|_| store_failed())
}

/// Validate that a provider snapshot can be served by the supplied transport.
/// A BYOK connection (`connection_id`) needs its own credential; the deployment
/// transport must not be used with a different key.
pub fn transport_available(snapshot: &AiProviderSnapshot) -> Result<(), BusinessError> {
    if snapshot.connection_id.is_some() {
        return Err(BusinessError::new(
            FailureKind::Unavailable,
            "AI_BYOK_CREDENTIAL_UNAVAILABLE",
            "This provider connection needs its own credential. Continue manually or configure it in Administration.",
        ));
    }
    if snapshot.deployment_digest.is_none() {
        return Err(crate::application::guided_intake::ai_config_missing());
    }
    Ok(())
}

/// Build the production HTTPS transport used by the composition AI port.
/// This owner owns the crypto provider so composition needs no second TLS
/// dependency edge; every failure fails closed before any request is sent.
pub fn ai_http_client() -> Result<reqwest::Client, BusinessError> {
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let tls = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|_| store_failed())?
    .with_root_certificates(roots)
    .with_no_client_auth();
    reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .referer(false)
        .https_only(true)
        .timeout(std::time::Duration::from_secs(30))
        .connect_timeout(std::time::Duration::from_secs(5))
        .pool_max_idle_per_host(1)
        .build()
        .map_err(|_| store_failed())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ingress_configuration_rejects_ambiguous_and_invalid_targets() {
        let good = GuidedIntakeTarget {
            host: "acme.jesadakorn.com".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.jesadakorn.com".into(),
        };
        let backend: Arc<dyn GuidedIntakeBackend> = Arc::new(NoBackend);
        assert!(router_with_backends([(good.clone(), backend.clone())]).is_ok());
        assert!(router_with_backends([
            (good.clone(), backend.clone()),
            (GuidedIntakeTarget { origin: "https://other.jesadakorn.com".into(), ..good.clone() }, backend.clone()),
        ])
        .is_err());
        assert!(router_with_backends([(
            GuidedIntakeTarget { origin: "http://acme.jesadakorn.com".into(), ..good },
            backend,
        )])
        .is_err());
    }

    #[test]
    fn idempotency_key_shape_is_retained() {
        let mut headers = HeaderMap::new();
        headers.insert(HeaderName::from_static("idempotency-key"), HeaderValue::from_static("key-12345678"));
        assert_eq!(key(&headers).unwrap(), "key-12345678");
        headers.insert(HeaderName::from_static("idempotency-key"), HeaderValue::from_static("bad key"));
        assert!(key(&headers).is_err());
    }

    struct NoBackend;
    impl GuidedIntakeBackend for NoBackend {
        fn options<'a>(
            &'a self,
            _: GuidedIntakeHttpRequest<'a>,
        ) -> Pin<Box<dyn Future<Output = Result<GuidedIntakeOptions, BusinessError>> + Send + 'a>> {
            Box::pin(async { Err(invalid()) })
        }
        fn prepare<'a>(
            &'a self,
            _: GuidedIntakeHttpRequest<'a>,
            _: PrepareInput,
        ) -> Pin<Box<dyn Future<Output = Result<GuidedIntakeResult, BusinessError>> + Send + 'a>> {
            Box::pin(async { Err(invalid()) })
        }
    }

    #[tokio::test]
    async fn public_body_counts_unicode_scalars_not_bytes() {
        use erpx_platform_runtime_server::public::http_support::Body;
        let request = |message: String| {
            let body = serde_json::json!({"message": message}).to_string();
            Request::builder()
                .uri("/")
                .body(Body::from(body))
                .unwrap()
        };
        let accepted = public_body(request("漢".repeat(4000))).await.unwrap();
        assert_eq!(accepted.message.chars().count(), 4000);
        assert!(public_body(request("éé".to_owned())).await.is_err());
        assert!(public_body(request("漢".repeat(4001))).await.is_err());
    }
}
