//! Owner-local axum ingress and serializable executor for native Workflow
//! commands.
//!
//! This is the sole write authority for the migrated `executeCommand` sites.
//! Transport facts only stay in the router: exact registered Holding
//! host/origin, one bounded Idempotency-Key and a typed, allow-listed command.
//! Every statement kind is admitted against the Workflow-owned statement
//! planner ([`crate::domain::workflow_wave3::plan`]) before any I/O; no caller
//! SQL crosses the wire. The caller-owned serializable unit executes the whole
//! family (business write, receipt, audit and outbox) through
//! [`execute_native_command`]; nothing here opens or commits a transaction.
use crate::domain::workflow_wave3;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::{PersistenceError, PgTransactionError};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::{AssertSqlSafe, Connection, PgConnection};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 256 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");
const MAX_STATEMENTS: usize = 64;

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "WORKFLOW_NATIVE_COMMAND_INVALID",
        "Use one bounded native Workflow command.",
    )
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
        "WORKFLOW_NATIVE_CONFIG_INVALID",
        "Use exact distinct registered Holding targets.",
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

fn bounded(value: Value) -> Response {
    let mut response = (StatusCode::OK, Json(value)).into_response();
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

/// Workflow-compatible receipt envelope carried by one native command.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeReceipt {
    pub operation: String,
    pub record_id: String,
    pub request_hash: String,
    pub result: Value,
    pub authority: Value,
    #[serde(default)]
    pub version: i64,
}

/// One owner statement: an allow-listed kind plus positional values only.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeStatement {
    pub kind: String,
    pub values: Vec<Value>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NativeCommand {
    pub kind: String,
    pub values: Vec<Value>,
    #[serde(default)]
    pub now: i64,
    #[serde(default)]
    pub receipt: Option<NativeReceipt>,
    #[serde(default)]
    pub statements: Vec<NativeStatement>,
}

impl NativeCommand {
    pub fn parse(value: &Value) -> Result<Self, BusinessError> {
        let command: Self = serde_json::from_value(value.clone()).map_err(|_| invalid())?;
        admit(&command)?;
        Ok(command)
    }
}

/// Admit the whole family before any I/O so a malformed follow-up cannot leave
/// a partially applied statement sequence behind.
pub fn admit(command: &NativeCommand) -> Result<(), BusinessError> {
    admit_statement(&command.kind, &command.values)?;
    if command.statements.len() > MAX_STATEMENTS {
        return Err(invalid());
    }
    for statement in &command.statements {
        admit_statement(&statement.kind, &statement.values)?;
    }
    if let Some(receipt) = &command.receipt
        && (receipt.operation.is_empty()
            || receipt.operation.chars().count() > 180
            || receipt.record_id.is_empty()
            || receipt.record_id.chars().count() > 200
            || !receipt.request_hash.chars().all(|c| c.is_ascii_hexdigit())
            || receipt.request_hash.chars().count() != 64)
    {
        return Err(invalid());
    }
    Ok(())
}

fn admit_statement(kind: &str, values: &[Value]) -> Result<(), BusinessError> {
    if values.is_empty() || values.len() > 64 {
        return Err(invalid());
    }
    workflow_wave3::plan(kind, values.to_vec()).map(|_| ())
}

pub type NativeCommandHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Value, BusinessError>> + Send + 'a>>;

pub struct NativeCommandHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: &'a NativeCommand,
    pub key: &'a CommandKey,
}

/// Composition-owned actor authority and serializable Holding transaction. The
/// router never mints a session, actor, Company or transaction.
pub trait NativeCommandHttpBackend: Send + Sync {
    fn execute<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a>;
}

#[derive(Clone)]
pub struct NativeCommandHttpTarget {
    pub host: String,
    pub holding_slug: String,
    pub origin: String,
    pub backend: Arc<dyn NativeCommandHttpBackend>,
}

struct AppState {
    targets: BTreeMap<(String, String), NativeCommandHttpTarget>,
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
    origin.starts_with("https://")
        && origin.chars().count() > 8
        && !origin.ends_with('/')
        && !origin[8..].contains('/')
        && !origin.contains('@')
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'-' | b'_')
        })
}

fn target<'a>(
    state: &'a AppState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<&'a NativeCommandHttpTarget, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?
        .split(':')
        .next()
        .unwrap_or_default()
        .to_owned();
    let configured = state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(missing)?;
    match unique_header(headers, ORIGIN_HEADER)? {
        Some(origin) if origin == configured.origin => Ok(()),
        _ => Err(forbidden()),
    }
    .map(|()| configured)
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

async fn bounded_body(request: Request) -> Result<NativeCommand, BusinessError> {
    if request.uri().query().is_some() {
        return Err(invalid());
    }
    let bytes = to_bytes(request.into_body(), BODY_LIMIT)
        .await
        .map_err(|_| invalid())?;
    let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if !value.is_object() {
        return Err(invalid());
    }
    NativeCommand::parse(&value)
}

async fn command(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let configured = target(&state, &headers, &slug)?;
        let key = mutation_key(&headers)?;
        let command = bounded_body(request).await?;
        configured
            .backend
            .execute(NativeCommandHttpRequest {
                host: &configured.host,
                holding_slug: &configured.holding_slug,
                headers: &headers,
                command: &command,
                key: &key,
            })
            .await
    }
    .await;
    match result {
        Ok(value) => bounded(serde_json::json!({"data": value, "context": {}})),
        Err(error) => error_response(error),
    }
}

/// Browser-facing router. One reader per exact registered Holding target; an
/// empty or duplicate configuration is rejected before any state is built.
pub fn native_command_router(
    targets: Vec<NativeCommandHttpTarget>,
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
            "/api/v1/holdings/{holding_slug}/workflow/native-command",
            post(command),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
        })))
}

/// Render owner `?` placeholders into sqlx's positional `$n` form.
fn render(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut n = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            n += 1;
            out.push('$');
            out.push_str(&n.to_string());
        } else {
            out.push(ch);
        }
    }
    out
}

type Error = PgTransactionError<BusinessError>;

fn unavailable() -> Error {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKFLOW_NATIVE_UNAVAILABLE",
        "The native Workflow unit is unavailable.",
    )
    .into()
}

fn bind(
    query: sqlx::query::Query<'_, sqlx::Postgres, sqlx::postgres::PgArguments>,
    value: Value,
) -> sqlx::query::Query<'_, sqlx::Postgres, sqlx::postgres::PgArguments> {
    match value {
        Value::Null => query.bind(Option::<&str>::None),
        Value::Bool(flag) => query.bind(flag),
        Value::Number(number) => match number.as_i64() {
            Some(integer) => query.bind(integer),
            None => query.bind(number.as_f64().unwrap_or(0.0)),
        },
        Value::String(text) => query.bind(text),
        Value::Array(items) => {
            if items.iter().all(|item| matches!(item, Value::String(_))) {
                let values: Vec<String> = items
                    .into_iter()
                    .map(|item| item.as_str().unwrap_or_default().to_owned())
                    .collect();
                query.bind(values)
            } else if items.iter().all(|item| matches!(item, Value::Number(_))) {
                let values: Vec<i64> = items.into_iter().filter_map(|item| item.as_i64()).collect();
                query.bind(values)
            } else {
                query.bind(Value::Array(items).to_string())
            }
        }
        Value::Object(_) => query.bind(value.to_string()),
    }
}

/// Execute one native command on the caller's serializable unit and write its
/// receipt, audit and outbox rows in that same unit. This is the only place in
/// the migrated path that holds executable SQL text for admitted statements.
/// It never opens a transaction, never mints authority and never accepts SQL
/// from the caller.
pub async fn execute_native_command(
    connection: &mut PgConnection,
    command: &NativeCommand,
    key: &str,
    actor: &str,
    assignment: &str,
    company: &str,
    now: i64,
) -> Result<Value, Error> {
    admit(command).map_err(Error::Business)?;
    if company.is_empty() || company.chars().count() > 200 {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "WORKFLOW_NATIVE_COMPANY_REQUIRED",
            "The current Company context is unavailable.",
        )
        .into());
    }
    if !connection.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *connection)
            .await?
            != "serializable"
    {
        return Err(PersistenceError::new("WORKFLOW_NATIVE_UNIT_REQUIRED").into());
    }

    let mut family = Vec::with_capacity(command.statements.len() + 1);
    family.push(
        workflow_wave3::plan(&command.kind, command.values.clone()).map_err(Error::Business)?,
    );
    for statement in &command.statements {
        family.push(
            workflow_wave3::plan(&statement.kind, statement.values.clone())
                .map_err(Error::Business)?,
        );
    }
    let mut rows = 0u64;
    for statement in &family {
        let rendered = render(&statement.sql);
        let mut query = sqlx::query(AssertSqlSafe(rendered.as_str()));
        for value in &statement.values {
            query = bind(query, value.clone());
        }
        rows += query.execute(&mut *connection).await?.rows_affected();
    }

    let receipt = command.receipt.as_ref().ok_or_else(unavailable)?;
    let stored = sqlx::query_scalar::<_, String>(
        "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(command_id) DO UPDATE SET command_id=excluded.command_id RETURNING request_hash",
    )
    .bind(key)
    .bind(&receipt.operation)
    .bind(actor)
    .bind(&receipt.request_hash)
    .bind(&receipt.record_id)
    .bind(receipt.result.to_string())
    .bind(now)
    .bind(receipt.authority.to_string())
    .fetch_one(&mut *connection)
    .await?;
    if stored != receipt.request_hash {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "IDEMPOTENCY_CONFLICT",
            "This command key belongs to a different request.",
        )
        .into());
    }
    sqlx::query(
        "INSERT INTO audit_events(id,command_id,actor_id,assignment_id,action,record_type,record_id,record_version,purpose,created_at,authority_json) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8,$5,$9,(SELECT authority_json FROM command_receipts WHERE command_id=$2))",
    )
    .bind(format!("wf-native-audit-{key}"))
    .bind(key)
    .bind(actor)
    .bind(assignment)
    .bind(&receipt.operation)
    .bind(receipt.operation.split('.').next().unwrap_or(&receipt.operation))
    .bind(&receipt.record_id)
    .bind(receipt.version.max(1))
    .bind(now)
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        "INSERT INTO outbox_events(id,command_id,event_type,aggregate_type,aggregate_id,aggregate_version,payload_json,created_at) \
         VALUES($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(format!("wf-native-outbox-{key}"))
    .bind(key)
    .bind(&receipt.operation)
    .bind(receipt.operation.split('.').next().unwrap_or(&receipt.operation))
    .bind(&receipt.record_id)
    .bind(receipt.version.max(1))
    .bind(receipt.result.to_string())
    .bind(now)
    .execute(&mut *connection)
    .await?;
    Ok(serde_json::json!({"ok": true, "rows": rows, "result": receipt.result}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn statement() -> NativeStatement {
        NativeStatement {
            kind: workflow_wave3::COMMAND_RECEIPT.to_owned(),
            values: vec![
                json!("key-00001"),
                json!("flow.assign"),
                json!("user-1"),
                json!("f".repeat(64)),
                json!("record-1"),
                json!("{}"),
                json!(42),
                json!("{}"),
            ],
        }
    }

    #[test]
    fn admits_only_owner_allow_listed_kinds() {
        let cmd = NativeCommand {
            kind: "not_a_real_kind".into(),
            values: vec![json!("a")],
            now: 0,
            receipt: None,
            statements: vec![],
        };
        assert!(NativeCommand::parse(&serde_json::to_value(cmd).unwrap()).is_err());
        let s = statement();
        let cmd = NativeCommand {
            kind: s.kind.clone(),
            values: s.values.clone(),
            now: 0,
            receipt: None,
            statements: vec![],
        };
        assert!(NativeCommand::parse(&serde_json::to_value(cmd).unwrap()).is_ok());
    }

    #[test]
    fn malformed_followup_is_rejected_before_any_io() {
        let mut bad = statement();
        bad.values = vec![json!("a")];
        let cmd = NativeCommand {
            kind: statement().kind,
            values: statement().values,
            now: 0,
            receipt: None,
            statements: vec![bad],
        };
        assert!(admit(&cmd).is_err());
    }

    #[test]
    fn receipt_text_bounds_count_unicode_scalars() {
        let receipt = |operation: String, record_id: String| NativeCommand {
            kind: statement().kind,
            values: statement().values,
            now: 0,
            receipt: Some(NativeReceipt {
                operation,
                record_id,
                request_hash: "f".repeat(64),
                result: json!({}),
                authority: json!({}),
                version: 1,
            }),
            statements: vec![],
        };
        assert!(admit(&receipt("é".repeat(180), "record-1".into())).is_ok());
        assert!(admit(&receipt("é".repeat(181), "record-1".into())).is_err());
        assert!(admit(&receipt("flow.assign".into(), "é".repeat(200))).is_ok());
        assert!(admit(&receipt("flow.assign".into(), "é".repeat(201))).is_err());
    }

    #[test]
    fn rejects_bad_receipt_fingerprint() {
        let cmd = NativeCommand {
            kind: statement().kind,
            values: statement().values,
            now: 0,
            receipt: Some(NativeReceipt {
                operation: "flow.assign".into(),
                record_id: "record-1".into(),
                request_hash: "short".into(),
                result: json!({}),
                authority: json!({}),
                version: 1,
            }),
            statements: vec![],
        };
        assert!(admit(&cmd).is_err());
    }
}
