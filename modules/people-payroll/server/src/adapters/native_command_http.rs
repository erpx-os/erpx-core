//! Owner-local axum ingress for native people-payroll write commands.
//!
//! Transport facts only: exact registered Holding host/origin, one bounded
//! Idempotency-Key, a typed allow-listed command kind with a full-parity
//! positional payload and a bounded JSON body. The router never resolves a
//! session, mints authority, opens a transaction or holds SQL; those remain
//! composition responsibilities behind [`NativeCommandHttpBackend`]. Writes are
//! executed by the owner Postgres adapter inside the composition unit together
//! with the receipt/audit/outbox ledger, so no TypeScript SQL path exists.
use crate::adapters::native_command_sql::statement;
use crate::domain::native_command::NativeCommand;
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, FailureKind};
use std::collections::BTreeMap;
use std::{future::Future, pin::Pin, sync::Arc};

const BODY_LIMIT: usize = 64 * 1024;
const ORIGIN_HEADER: HeaderName = HeaderName::from_static("origin");
const KEY_HEADER: HeaderName = HeaderName::from_static("idempotency-key");

pub type NativeCommandHttpFuture<'a> =
    Pin<Box<dyn Future<Output = Result<NativeCommandHttpResponse, BusinessError>> + Send + 'a>>;

/// The admitted command handed to composition. `command.kind` has already
/// passed the owner allow-list and `command.values` matches its bind arity.
pub struct NativeCommandHttpRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub command: &'a NativeCommand,
    pub key: &'a CommandKey,
}

#[derive(Clone, Debug)]
pub struct NativeCommandHttpResponse {
    pub data: serde_json::Value,
    pub context: serde_json::Value,
}

impl NativeCommandHttpResponse {
    pub fn value(self) -> serde_json::Value {
        serde_json::json!({"data": self.data, "context": self.context})
    }
}

/// Composition-owned actor/authority/transaction adapter.
pub trait NativeCommandHttpBackend: Send + Sync {
    fn execute<'a>(&'a self, request: NativeCommandHttpRequest<'a>) -> NativeCommandHttpFuture<'a>;

    /// Return the fixed receipt/audit/outbox SQL for the caller-unit ledger.
    /// The default fails closed; composition that supports caller-unit ledgers
    /// overrides it with the same SQL its executing route uses.
    fn plan_ledger<'a>(
        &'a self,
        _request: NativeCommandHttpRequest<'a>,
    ) -> NativeCommandHttpFuture<'a> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PEOPLE_PAYROLL_NATIVE_LEDGER_PLAN_UNSUPPORTED",
                "The native people-payroll ledger plan is unavailable.",
            ))
        })
    }

    /// Return the fixed transaction-local command assertion for a guard kind.
    /// The default fails closed; composition that supports caller-unit guards
    /// overrides it with the owner condition registry.
    fn plan_guard<'a>(
        &'a self,
        _request: NativeCommandHttpRequest<'a>,
    ) -> NativeCommandHttpFuture<'a> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PEOPLE_PAYROLL_NATIVE_GUARD_PLAN_UNSUPPORTED",
                "The native people-payroll guard plan is unavailable.",
            ))
        })
    }

    /// Return the fixed caller-unit lock statement for a lock kind.
    fn plan_lock<'a>(
        &'a self,
        _request: NativeCommandHttpRequest<'a>,
    ) -> NativeCommandHttpFuture<'a> {
        Box::pin(async {
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "PEOPLE_PAYROLL_NATIVE_LOCK_PLAN_UNSUPPORTED",
                "The native people-payroll lock plan is unavailable.",
            ))
        })
    }
}

pub type PeoplePayrollPlanExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<serde_json::Value, BusinessError>> + Send + 'a>>;

pub struct PeoplePayrollPlanExecuteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub sql: &'a str,
    pub values: &'a [serde_json::Value],
}

pub trait PeoplePayrollPlanExecutePort: Send + Sync {
    fn execute_plan<'a>(
        &'a self,
        request: PeoplePayrollPlanExecuteRequest<'a>,
    ) -> PeoplePayrollPlanExecuteFuture<'a>;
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
    plan_executor: Option<Arc<dyn PeoplePayrollPlanExecutePort>>,
    companies: BTreeMap<String, Arc<dyn NativeCommandHttpBackend>>,
    /// Test-profile fallback for unregistered fixture companies; the
    /// backend's default pool serves them on the caller's unit.
    default_company: Option<Arc<dyn NativeCommandHttpBackend>>,
}

fn merge_executed(statement: &mut serde_json::Value, executed: serde_json::Value) {
    match executed {
        serde_json::Value::Object(object) => {
            if let serde_json::Value::Object(planned) = statement {
                planned.extend(object);
            }
        }
        other => {
            statement["rows"] = other;
        }
    }
}

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "PEOPLE_PAYROLL_NATIVE_COMMAND_INVALID",
        "Use one bounded native people-payroll command.",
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
        "PEOPLE_PAYROLL_NATIVE_CONFIG_INVALID",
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
    origin.starts_with("https://")
        && origin.chars().count() > 8
        && !origin.ends_with('/')
        && !origin[8..].contains('/')
        && !origin.contains('@')
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug.chars().count() <= 128
        && slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'))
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

fn bounded(value: serde_json::Value) -> Response {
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
    let target = state
        .targets
        .get(&(host, slug.to_owned()))
        .ok_or_else(missing)?;
    match unique_header(headers, ORIGIN_HEADER)? {
        Some(origin) if origin == target.origin => Ok(()),
        _ => Err(forbidden()),
    }
    .map(|()| target)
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
    let command = NativeCommand::parse(&value)?;
    Ok(command)
}

/// Lock plans are fixed `LOCK TABLE` statements and legitimately bind no
/// positional values; parse them with the same bounds but allow an empty set.
async fn bounded_lock_body(request: Request) -> Result<NativeCommand, BusinessError> {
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
    NativeCommand::parse_read(&value)
}

async fn command(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let key = mutation_key(&headers)?;
        let command = bounded_body(request).await?;
        if statement(&command.kind).is_none() {
            return Err(invalid());
        }
        target
            .backend
            .execute(NativeCommandHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: &command,
                key: &key,
            })
            .await
            .map(|reply| reply.value())
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

/// Browser-facing caller-unit read plan. The kind is resolved against the
/// owner's native read registry; the exact SQL is returned for the caller to
/// prepare and run on its own already-open unit. No SQL is accepted from the
/// wire, no write ledger is touched and nothing is executed here.
async fn plan_read(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        // Fragment kinds carry a validated caller-unit permission/purchase
        // fragment spliced at the template marker (Operations/Collaboration
        // precedent). Their assembled arity can exceed the write-envelope
        // MAX_VALUES cap, so this branch parses the read envelope directly
        // under the same kind/value bounds and the exact assembled arity
        // check below; the bounded body caps total size.
        let (kind, sql, values): (String, String, Vec<serde_json::Value>) =
            if let Some(runtime_predicate) = value.get("runtimePredicate") {
                let fragment = runtime_predicate.as_str().ok_or_else(invalid)?;
                let kind = value
                    .get("kind")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(invalid)?;
                if kind.is_empty()
                    || kind.chars().count() > 120
                    || !kind
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
                {
                    return Err(invalid());
                }
                if let Some(now) = value.get("now") {
                    match now {
                        serde_json::Value::Null => {}
                        serde_json::Value::Number(number) => {
                            if !number.as_i64().is_some_and(|now| now >= 0) {
                                return Err(invalid());
                            }
                        }
                        _ => return Err(invalid()),
                    }
                }
                let values = value
                    .get("values")
                    .and_then(serde_json::Value::as_array)
                    .cloned()
                    .ok_or_else(invalid)?;
                if values
                    .iter()
                    .any(|item| item.to_string().chars().count() > 16 * 1024)
                {
                    return Err(invalid());
                }
                let statement =
                    crate::adapters::native_read_sql::read_statement(kind).ok_or_else(invalid)?;
                let sql =
                    crate::adapters::native_read_sql::assembled_fragment_read(kind, fragment)
                        .and_then(|result| result.ok())
                        .ok_or_else(invalid)?;
                if values.len() != statement.bind_count + fragment.matches('?').count() {
                    return Err(invalid());
                }
                (kind.to_owned(), sql, values)
            } else {
                let command = NativeCommand::parse_read(&value)?;
                if !crate::adapters::native_read_sql::is_read(&command.kind) {
                    return Err(invalid());
                }
                if crate::adapters::native_read_sql::is_fragment_read(&command.kind) {
                    return Err(invalid());
                }
                if crate::adapters::native_read_sql::is_dynamic_read(&command.kind) {
                    let (sql, values) = crate::adapters::native_read_sql::dynamic_statement(
                        &command.kind,
                        &command.values,
                    )
                    .ok_or_else(invalid)?;
                    (command.kind.clone(), sql, values)
                } else {
                    let statement = crate::adapters::native_read_sql::read_statement(
                        &command.kind,
                    )
                    .ok_or_else(invalid)?;
                    if command.values.len() != statement.bind_count {
                        return Err(invalid());
                    }
                    (
                        command.kind.clone(),
                        statement.sql.to_owned(),
                        command.values.clone(),
                    )
                }
            };
        let executed = match &state.plan_executor {
            Some(executor) => Some(
                executor
                    .execute_plan(PeoplePayrollPlanExecuteRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &headers,
                        kind: &kind,
                        sql: &sql,
                        values: &values,
                    })
                    .await?,
            ),
            None => None,
        };
        let mut planned = serde_json::json!({ "sql": sql, "values": values });
        if let Some(executed) = executed {
            merge_executed(&mut planned, executed);
        }
        Ok(serde_json::json!({ "statements": [planned] }))
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({ "data": data })),
        Err(error) => error_response(error),
    }
}

/// Caller-unit write plan. The owner resolves the exact allow-listed SQL for a
/// bounded command family; the caller executes it on its already-open unit.
/// Nothing is executed here and no ledger is written.
async fn plan_write(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        let command = NativeCommand::parse(&value)?;
        let primary = statement(&command.kind).ok_or_else(invalid)?;
        if command.values.len() != primary.bind_count {
            return Err(invalid());
        }
        let (primary_sql, primary_values) = planned(primary.sql, &command.values)?;
        let mut statements = vec![serde_json::json!({
            "kind": command.kind,
            "sql": primary_sql,
            "values": primary_values,
        })];
        for followup in &command.followups {
            let next = statement(&followup.kind).ok_or_else(invalid)?;
            if followup.values.len() != next.bind_count {
                return Err(invalid());
            }
            let (next_sql, next_values) = planned(next.sql, &followup.values)?;
            statements.push(serde_json::json!({
                "kind": followup.kind,
                "sql": next_sql,
                "values": next_values,
            }));
        }
        if let Some(executor) = &state.plan_executor {
            for planned_statement in &mut statements {
                let kind = planned_statement
                    .get("kind")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(invalid)?
                    .to_owned();
                let sql = planned_statement
                    .get("sql")
                    .and_then(serde_json::Value::as_str)
                    .ok_or_else(invalid)?
                    .to_owned();
                let values = planned_statement
                    .get("values")
                    .and_then(serde_json::Value::as_array)
                    .ok_or_else(invalid)?
                    .clone();
                let executed = executor
                    .execute_plan(PeoplePayrollPlanExecuteRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &headers,
                        kind: &kind,
                        sql: &sql,
                        values: &values,
                    })
                    .await?;
                merge_executed(planned_statement, executed);
            }
        }
        Ok(serde_json::json!({ "statements": statements }))
    }
    .await;
    match result {
        Ok(data) => bounded(serde_json::json!({ "data": data })),
        Err(error) => error_response(error),
    }
}

/// Convert the owner's positional `$n` placeholders to the caller driver's
/// `?` form. The SQL text itself is still owner-authored and never accepted
/// from the wire.
fn planned(
    sql: &str,
    values: &[serde_json::Value],
) -> Result<(String, Vec<serde_json::Value>), BusinessError> {
    let bytes = sql.as_bytes();
    let mut out = String::with_capacity(sql.len());
    let mut expanded = Vec::new();
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'$' {
            let mut end = index + 1;
            while end < bytes.len() && bytes[end].is_ascii_digit() {
                end += 1;
            }
            if end > index + 1 {
                let number = std::str::from_utf8(&bytes[index + 1..end])
                    .map_err(|_| invalid())?
                    .parse::<usize>()
                    .map_err(|_| invalid())?;
                let value = values.get(number.wrapping_sub(1)).ok_or_else(invalid)?;
                out.push('?');
                expanded.push(value.clone());
                index = end;
                continue;
            }
        }
        out.push(bytes[index] as char);
        index += 1;
    }
    Ok((out, expanded))
}

/// Company-keyed system route for workers holding a Company id but no browser
/// WorkContext. Reachable only on the private native API.
async fn company_command(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let backend = state
            .companies
            .get(&company_id)
            .or(state.default_company.as_ref())
            .ok_or_else(missing)?
            .clone();
        let headers = request.headers().clone();
        let key = mutation_key(&headers)?;
        let command = bounded_body(request).await?;
        if statement(&command.kind).is_none() {
            return Err(invalid());
        }
        backend
            .execute(NativeCommandHttpRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: &key,
            })
            .await
            .map(|reply| reply.value())
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

/// Caller-unit ledger plan on the Holding route. The owner returns only the
/// receipt/audit/outbox SQL; the caller executes it in its open transaction.
async fn ledger_plan(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let key = mutation_key(&headers)?;
        let command = bounded_body(request).await?;
        if command.kind != "pp_command_receipt" {
            return Err(invalid());
        }
        target
            .backend
            .plan_ledger(NativeCommandHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: &command,
                key: &key,
            })
            .await
            .map(|reply| reply.value())
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

async fn company_ledger_plan(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let backend = state
            .companies
            .get(&company_id)
            .or(state.default_company.as_ref())
            .ok_or_else(missing)?
            .clone();
        let headers = request.headers().clone();
        let key = mutation_key(&headers)?;
        let command = bounded_body(request).await?;
        if command.kind != "pp_command_receipt" {
            return Err(invalid());
        }
        backend
            .plan_ledger(NativeCommandHttpRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: &key,
            })
            .await
            .map(|reply| reply.value())
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

/// Caller-unit assertion plan on the Holding route. The owner returns the
/// fixed `command_assertions` INSERT for the guard kind; the caller executes it
/// in its open transaction.
async fn guard_plan(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let key = mutation_key(&headers)?;
        if request.uri().query().is_some() {
            return Err(invalid());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| invalid())?;
        let value: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        // Workforce flow-source guards resolve owner-locally from the read
        // registry conditions. Their assembled arity can exceed the
        // write-envelope MAX_VALUES cap (65 binds), so this branch parses
        // the envelope directly under the same kind/value bounds and the
        // exact registered arity check; the bounded body caps total size.
        if let Some(kind) = value.get("kind").and_then(serde_json::Value::as_str)
            && let Some(guard) =
                crate::adapters::native_read_sql::flow_source_guard_statement(kind)
        {
            let step = value
                .get("operation")
                .and_then(serde_json::Value::as_str)
                .filter(|step| !step.is_empty() && step.chars().count() <= 180)
                .ok_or_else(invalid)?;
            if let Some(now) = value.get("now") {
                match now {
                    serde_json::Value::Null => {}
                    serde_json::Value::Number(number) => {
                        if !number.as_i64().is_some_and(|now| now >= 0) {
                            return Err(invalid());
                        }
                    }
                    _ => return Err(invalid()),
                }
            }
            let values = value
                .get("values")
                .and_then(serde_json::Value::as_array)
                .cloned()
                .ok_or_else(invalid)?;
            if values.len() != guard.bind_count
                || values
                    .iter()
                    .any(|item| item.to_string().chars().count() > 16 * 1024)
            {
                return Err(invalid());
            }
            let company = headers
                .get("x-erpx-context-company")
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default()
                .to_owned();
            let sql = format!(
                "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN ({}) THEN 1 ELSE 0 END)",
                guard.sql
            );
            let mut data = serde_json::json!({ "sql": sql, "values": [] });
            if let Some(executor) = &state.plan_executor {
                let condition = format!("SELECT ({}) AS allowed", guard.sql);
                let executed = executor
                    .execute_plan(PeoplePayrollPlanExecuteRequest {
                        host: &target.host,
                        holding_slug: &target.holding_slug,
                        headers: &headers,
                        kind,
                        sql: &condition,
                        values: &values,
                    })
                    .await?;
                merge_executed(&mut data, executed);
            }
            let mut planned = vec![serde_json::json!(key.as_str()), serde_json::json!(step)];
            planned.extend(values);
            data["values"] = serde_json::Value::Array(planned);
            return Ok(serde_json::json!({
                "data": data,
                "context": { "companyId": company },
            }));
        }
        let kind = value
            .get("kind")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let command = if crate::adapters::native_guard_sql::guard_statement(kind).is_some() {
            NativeCommand::parse_guard(&value)?
        } else {
            NativeCommand::parse(&value)?
        };
        if !command.kind.starts_with("pp_guard_") || command.operation.is_none() {
            return Err(invalid());
        }
        target
            .backend
            .plan_guard(NativeCommandHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: &command,
                key: &key,
            })
            .await
            .map(|reply| reply.value())
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

async fn company_guard_plan(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let backend = state
            .companies
            .get(&company_id)
            .or(state.default_company.as_ref())
            .ok_or_else(missing)?
            .clone();
        let headers = request.headers().clone();
        let key = mutation_key(&headers)?;
        let command = bounded_body(request).await?;
        if !command.kind.starts_with("pp_guard_") || command.operation.is_none() {
            return Err(invalid());
        }
        backend
            .plan_guard(NativeCommandHttpRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: &key,
            })
            .await
            .map(|reply| reply.value())
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

/// Caller-unit lock plan on the Holding route.
async fn lock_plan(
    State(state): State<Arc<AppState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let headers = request.headers().clone();
    let result = async {
        let target = target(&state, &headers, &slug)?;
        let key = mutation_key(&headers)?;
        let command = bounded_lock_body(request).await?;
        if !(command.kind.starts_with("pp_lock_") || command.kind.starts_with("pp_tx_")) {
            return Err(invalid());
        }
        let kind = command.kind.clone();
        let reply = target
            .backend
            .plan_lock(NativeCommandHttpRequest {
                host: &target.host,
                holding_slug: &target.holding_slug,
                headers: &headers,
                command: &command,
                key: &key,
            })
            .await?;
        let mut value = reply.value();
        if let Some(executor) = &state.plan_executor {
            let data = value
                .get("data")
                .and_then(serde_json::Value::as_object)
                .ok_or_else(invalid)?;
            let sql = data
                .get("sql")
                .and_then(serde_json::Value::as_str)
                .ok_or_else(invalid)?
                .to_owned();
            let values = data
                .get("values")
                .and_then(serde_json::Value::as_array)
                .ok_or_else(invalid)?
                .clone();
            let executed = executor
                .execute_plan(PeoplePayrollPlanExecuteRequest {
                    host: &target.host,
                    holding_slug: &target.holding_slug,
                    headers: &headers,
                    kind: &kind,
                    sql: &sql,
                    values: &values,
                })
                .await?;
            let data = value
                .get_mut("data")
                .ok_or_else(invalid)?;
            merge_executed(data, executed);
        }
        Ok(value)
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

async fn company_lock_plan(
    State(state): State<Arc<AppState>>,
    Path(company_id): Path<String>,
    request: Request,
) -> Response {
    let result = async {
        let backend = state
            .companies
            .get(&company_id)
            .or(state.default_company.as_ref())
            .ok_or_else(missing)?
            .clone();
        let headers = request.headers().clone();
        let key = mutation_key(&headers)?;
        let command = bounded_lock_body(request).await?;
        if !(command.kind.starts_with("pp_lock_") || command.kind.starts_with("pp_tx_")) {
            return Err(invalid());
        }
        backend
            .plan_lock(NativeCommandHttpRequest {
                host: "",
                holding_slug: "",
                headers: &headers,
                command: &command,
                key: &key,
            })
            .await
            .map(|reply| reply.value())
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

/// Browser-facing router: exact registered Holding host/origin + one key.
pub fn native_command_router(
    targets: Vec<NativeCommandHttpTarget>,
) -> Result<Router, BusinessError> {
    native_command_router_with_plan_executor(targets, None)
}

pub fn native_command_router_with_plan_executor(
    targets: Vec<NativeCommandHttpTarget>,
    plan_executor: Option<Arc<dyn PeoplePayrollPlanExecutePort>>,
) -> Result<Router, BusinessError> {
    let mut configured = BTreeMap::new();
    for target in targets {
        let host = target.host.split(':').next().unwrap_or_default().to_owned();
        if host.is_empty()
            || !valid_slug(&target.holding_slug)
            || !valid_origin(&target.origin)
            || configured
                .insert((host, target.holding_slug.clone()), target)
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
            "/api/v1/holdings/{holding_slug}/people-payroll/native-command",
            post(command),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people-payroll/command-plan",
            post(plan_read),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people-payroll/write-plan",
            post(plan_write),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people-payroll/ledger-plan",
            post(ledger_plan),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people-payroll/guard-plan",
            post(guard_plan),
        )
        .route(
            "/api/v1/holdings/{holding_slug}/people-payroll/lock-plan",
            post(lock_plan),
        )
        .with_state(Arc::new(AppState {
            targets: configured,
            plan_executor,
            companies: BTreeMap::new(),
            default_company: None,
        })))
}

/// Private system router keyed by exact Company id.
pub fn native_command_company_router(
    pairs: Vec<(String, Arc<dyn NativeCommandHttpBackend>)>,
) -> Result<Router, BusinessError> {
    native_command_company_router_with_default(pairs, None)
}

/// Company-keyed router with an optional default backend for unregistered
/// companies (Test-profile fixture companies).
pub fn native_command_company_router_with_default(
    pairs: Vec<(String, Arc<dyn NativeCommandHttpBackend>)>,
    default_company: Option<Arc<dyn NativeCommandHttpBackend>>,
) -> Result<Router, BusinessError> {
    let mut companies = BTreeMap::new();
    for (company, backend) in pairs {
        if company.is_empty() || companies.insert(company, backend).is_some() {
            return Err(configuration_invalid());
        }
    }
    Ok(Router::new()
        .route(
            "/api/v1/companies/{company_id}/people-payroll/native-command",
            post(company_command),
        )
        .route(
            "/api/v1/companies/{company_id}/people-payroll/ledger-plan",
            post(company_ledger_plan),
        )
        .route(
            "/api/v1/companies/{company_id}/people-payroll/guard-plan",
            post(company_guard_plan),
        )
        .route(
            "/api/v1/companies/{company_id}/people-payroll/lock-plan",
            post(company_lock_plan),
        )
        .with_state(Arc::new(AppState {
            targets: BTreeMap::new(),
            plan_executor: None,
            companies,
            default_company,
        })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::http_support::{StatusCode as Code, body::Body};
    use serde_json::json;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Probe {
        seen: Mutex<Vec<(String, String)>>,
    }
    impl NativeCommandHttpBackend for Probe {
        fn execute<'a>(
            &'a self,
            request: NativeCommandHttpRequest<'a>,
        ) -> NativeCommandHttpFuture<'a> {
            self.seen.lock().unwrap().push((
                request.command.kind.clone(),
                request.key.as_str().to_owned(),
            ));
            Box::pin(async {
                Ok(NativeCommandHttpResponse {
                    data: json!({"kind":"tech_provision_stmt_4","rows":1}),
                    context: json!({}),
                })
            })
        }

        fn plan_guard<'a>(
            &'a self,
            request: NativeCommandHttpRequest<'a>,
        ) -> NativeCommandHttpFuture<'a> {
            self.seen.lock().unwrap().push((
                format!("guard:{}", request.command.kind),
                request.command.operation.clone().unwrap_or_default(),
            ));
            Box::pin(async {
                Ok(NativeCommandHttpResponse {
                    data: json!({"sql":"INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,1)","values":[]}),
                    context: json!({}),
                })
            })
        }

        fn plan_lock<'a>(
            &'a self,
            request: NativeCommandHttpRequest<'a>,
        ) -> NativeCommandHttpFuture<'a> {
            self.seen.lock().unwrap().push((
                format!("lock:{}", request.command.kind),
                request.key.as_str().to_owned(),
            ));
            Box::pin(async {
                Ok(NativeCommandHttpResponse {
                    data: json!({"sql":"SELECT id FROM hr_engagements WHERE id=? FOR UPDATE","values":[]}),
                    context: json!({}),
                })
            })
        }
    }

    fn state(target: NativeCommandHttpTarget) -> Arc<AppState> {
        state_with_executor(target, None)
    }

    fn state_with_executor(
        target: NativeCommandHttpTarget,
        plan_executor: Option<Arc<dyn PeoplePayrollPlanExecutePort>>,
    ) -> Arc<AppState> {
        Arc::new(AppState {
            targets: BTreeMap::from([((target.host.clone(), target.holding_slug.clone()), target)]),
            plan_executor,
            companies: BTreeMap::new(),
            default_company: None,
        })
    }

    struct ProbeExecutor {
        seen: Arc<Mutex<Vec<String>>>,
        deny: bool,
    }

    impl PeoplePayrollPlanExecutePort for ProbeExecutor {
        fn execute_plan<'a>(
            &'a self,
            request: PeoplePayrollPlanExecuteRequest<'a>,
        ) -> PeoplePayrollPlanExecuteFuture<'a> {
            self.seen.lock().unwrap().push(format!(
                "{}|{}|{}|{}|{}",
                request.host,
                request.holding_slug,
                request.kind,
                request.sql,
                serde_json::to_string(request.values).unwrap()
            ));
            let deny = self.deny;
            Box::pin(async move {
                if deny {
                    return Err(BusinessError::new(
                        FailureKind::Forbidden,
                        "PLAN_DENIED",
                        "Denied.",
                    ));
                }
                Ok(json!({"rows": [{"id": "person-1"}]}))
            })
        }
    }

    fn executor_target(backend: Arc<dyn NativeCommandHttpBackend>) -> NativeCommandHttpTarget {
        NativeCommandHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend,
        }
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
    fn configuration_rejects_unregistered_or_invalid_targets() {
        let backend: Arc<dyn NativeCommandHttpBackend> = Arc::new(Probe::default());
        let good = NativeCommandHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: backend.clone(),
        };
        assert!(native_command_router(vec![good.clone()]).is_ok());
        let mut bad = good.clone();
        bad.origin = "http://acme.example.test".into();
        assert!(native_command_router(vec![bad]).is_err());
        assert!(native_command_router(vec![good.clone(), good]).is_err());
    }

    #[tokio::test]
    async fn requires_exact_origin_and_key_and_forwards_admitted_kind() {
        let probe = Arc::new(Probe::default());
        let state = state(NativeCommandHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: probe.clone(),
        });
        let body = r#"{"kind":"tech_provision_stmt_4","values":["id",[]],"now":1}"#;
        let response = command(
            State(state.clone()),
            Path("acme".into()),
            post(Some("https://evil.test"), Some("pp-key-0001"), body),
        )
        .await;
        assert_eq!(response.status(), Code::FORBIDDEN);
        let response = command(
            State(state.clone()),
            Path("acme".into()),
            post(Some("https://acme.example.test"), None, body),
        )
        .await;
        assert_eq!(response.status(), Code::UNPROCESSABLE_ENTITY);
        let response = command(
            State(state),
            Path("acme".into()),
            post(Some("https://acme.example.test"), Some("pp-key-0001"), body),
        )
        .await;
        assert_eq!(response.status(), Code::OK);
        assert_eq!(
            probe.seen.lock().unwrap().as_slice(),
            &[("tech_provision_stmt_4".to_owned(), "pp-key-0001".to_owned())]
        );
    }

    #[tokio::test]
    async fn guard_plan_admits_registered_guard_kinds() {
        let probe = Arc::new(Probe::default());
        let state = state(NativeCommandHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: probe.clone(),
        });
        let response = guard_plan(
            State(state.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("pp-key-0003"),
                r#"{"kind":"pp_guard_engagement_version_scoped","operation":"command-1","values":["e","c",1,null,null,null,null],"now":1}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), Code::OK);
        assert_eq!(
            probe.seen.lock().unwrap().as_slice(),
            &[(
                "guard:pp_guard_engagement_version_scoped".to_owned(),
                "command-1".to_owned()
            )]
        );
    }

    #[tokio::test]
    async fn lock_plan_admits_registered_lock_kinds() {
        let probe = Arc::new(Probe::default());
        let state = state(NativeCommandHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: probe.clone(),
        });
        let response = lock_plan(
            State(state.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("pp-key-0004"),
                r#"{"kind":"pp_lock_engagement","values":["e"],"now":1}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), Code::OK);
        assert_eq!(
            probe.seen.lock().unwrap().as_slice(),
            &[(
                "lock:pp_lock_engagement".to_owned(),
                "pp-key-0004".to_owned()
            )]
        );
    }

    #[tokio::test]
    async fn lock_plan_admits_table_locks_without_binds() {
        let probe = Arc::new(Probe::default());
        let state = state(NativeCommandHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: probe.clone(),
        });
        let response = lock_plan(
            State(state.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("pp-key-0005"),
                r#"{"kind":"pp_lock_table_queued_authority","values":[],"now":1}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), Code::OK);
        assert_eq!(
            probe.seen.lock().unwrap().as_slice(),
            &[(
                "lock:pp_lock_table_queued_authority".to_owned(),
                "pp-key-0005".to_owned()
            )]
        );
    }

    #[tokio::test]
    async fn unknown_kind_is_rejected_before_the_backend() {
        let probe = Arc::new(Probe::default());
        let state = state(NativeCommandHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: probe.clone(),
        });
        let response = command(
            State(state),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("pp-key-0002"),
                r#"{"kind":"not_a_statement","values":[1]}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), Code::UNPROCESSABLE_ENTITY);
        assert!(probe.seen.lock().unwrap().is_empty());
    }
    #[tokio::test]
    async fn fragment_read_plan_splices_fragment_and_checks_assembled_arity() {
        let probe = Arc::new(Probe::default());
        let state = state(NativeCommandHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: probe.clone(),
        });
        let response = plan_read(
            State(state.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("pp-key-0006"),
                r#"{"kind":"people_payroll_rd_people_clearance_notification_frag","values":["id-1","company-1"],"now":1,"runtimePredicate":"FALSE"}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), Code::OK);
        let bytes = erpx_platform_runtime_server::public::http_support::body::to_bytes(
            response.into_body(),
            64 * 1024,
        )
        .await
        .unwrap();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(text.contains("(FALSE)"), "{text}");
        assert!(!text.contains("__ERPX_PURCHASE_FRAGMENT__"), "{text}");
        // Fragment kinds without a fragment, with unsafe fragments, or with
        // assembled-arity mismatches fail closed.
        for body in [
            r#"{"kind":"people_payroll_rd_people_clearance_notification_frag","values":["id-1","company-1"],"now":1}"#,
            r#"{"kind":"people_payroll_rd_people_clearance_notification_frag","values":["id-1","company-1"],"now":1,"runtimePredicate":"TRUE; DROP TABLE t"}"#,
            r#"{"kind":"people_payroll_rd_people_clearance_notification_frag","values":["id-1","company-1","extra"],"now":1,"runtimePredicate":"FALSE"}"#,
            r#"{"kind":"people_payroll_rd_payroll_record_actual","values":["id-1"],"now":1,"runtimePredicate":"TRUE"}"#,
        ] {
            let response = plan_read(
                State(state.clone()),
                Path("acme".into()),
                post(Some("https://acme.example.test"), Some("pp-key-0006"), body),
            )
            .await;
            assert_eq!(response.status(), Code::UNPROCESSABLE_ENTITY, "{body}");
        }
    }

    #[tokio::test]
    async fn guard_plan_resolves_workforce_flow_source_guards_locally() {
        let probe = Arc::new(Probe::default());
        let state = state(NativeCommandHttpTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
            origin: "https://acme.example.test".into(),
            backend: probe.clone(),
        });
        let run = |state: Arc<AppState>, body: String| async move {
            guard_plan(
                State(state),
                Path("acme".into()),
                post(
                    Some("https://acme.example.test"),
                    Some("pp-key-0007"),
                    &body,
                ),
            )
            .await
        };
        // 29-bind kind resolves locally without consulting the backend.
        let body = json!({
            "kind": "pp_guard_workforce_flow_source_noevidence_noauth_nohr",
            "operation": "workforce-flow-source",
            "values": vec!["v"; 29],
            "now": 1,
        })
        .to_string();
        let response = run(state.clone(), body).await;
        assert_eq!(response.status(), Code::OK);
        let bytes = erpx_platform_runtime_server::public::http_support::body::to_bytes(
            response.into_body(),
            64 * 1024,
        )
        .await
        .unwrap();
        let text = String::from_utf8(bytes.to_vec()).unwrap();
        assert!(text.contains("INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (EXISTS(SELECT 1 FROM(SELECT ?::text id"), "{text}");
        assert!(probe.seen.lock().unwrap().is_empty());
        // The 65-bind kind is admitted by exact registered arity.
        let body = json!({
            "kind": "pp_guard_workforce_flow_source_evidence_auth_hr",
            "operation": "workforce-flow-source",
            "values": vec!["v"; 65],
            "now": 1,
        })
        .to_string();
        let response = run(state.clone(), body).await;
        assert_eq!(response.status(), Code::OK);
        // Arity mismatches fail closed.
        let body = json!({
            "kind": "pp_guard_workforce_flow_source_noevidence_noauth_nohr",
            "operation": "workforce-flow-source",
            "values": vec!["v"; 28],
            "now": 1,
        })
        .to_string();
        let response = run(state.clone(), body).await;
        assert_eq!(response.status(), Code::UNPROCESSABLE_ENTITY);
        assert!(probe.seen.lock().unwrap().is_empty());
    }

    async fn plan_body(response: Response) -> (StatusCode, serde_json::Value) {
        let status = response.status();
        let bytes = erpx_platform_runtime_server::public::http_support::body::to_bytes(
            response.into_body(),
            64 * 1024,
        )
        .await
        .unwrap();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null),
        )
    }

    #[tokio::test]
    async fn plan_read_executes_static_and_fragment_reads_with_full_payload() {
        let backend = Arc::new(Probe::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let executor: Arc<dyn PeoplePayrollPlanExecutePort> = Arc::new(ProbeExecutor {
            seen: seen.clone(),
            deny: false,
        });
        let state = state_with_executor(
            executor_target(backend.clone()),
            Some(executor),
        );
        let response = plan_read(
            State(state.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("pp-key-0010"),
                r#"{"kind":"people_payroll_rd_exec_active_person","values":["company-1","user-1"],"now":1}"#,
            ),
        )
        .await;
        let (status, payload) = plan_body(response).await;
        assert_eq!(status, Code::OK, "{payload}");
        assert_eq!(
            payload["data"]["statements"][0]["values"],
            json!(["company-1", "user-1"])
        );
        assert_eq!(
            payload["data"]["statements"][0]["rows"][0]["id"],
            "person-1"
        );
        assert!(
            payload["data"]["statements"][0]["sql"]
                .as_str()
                .is_some_and(|sql| sql.starts_with("SELECT legal_name FROM hr_people")),
            "{payload}"
        );
        let response = plan_read(
            State(state.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("pp-key-0011"),
                r#"{"kind":"people_payroll_rd_people_clearance_notification_frag","values":["id-1","company-1"],"now":1,"runtimePredicate":"FALSE"}"#,
            ),
        )
        .await;
        let (status, payload) = plan_body(response).await;
        assert_eq!(status, Code::OK, "{payload}");
        assert!(payload["data"]["statements"][0]["sql"]
            .as_str()
            .is_some_and(|sql| sql.contains("(FALSE)")));
        assert_eq!(payload["data"]["statements"][0]["rows"][0]["id"], "person-1");
        assert_eq!(seen.lock().unwrap().len(), 2);
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn plan_read_executor_preserves_not_found_origin_and_denial() {
        let backend = Arc::new(Probe::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let executor: Arc<dyn PeoplePayrollPlanExecutePort> = Arc::new(ProbeExecutor {
            seen: seen.clone(),
            deny: false,
        });
        let state = state_with_executor(executor_target(backend), Some(executor));
        let body = r#"{"kind":"people_payroll_rd_exec_active_person","values":["company-1","user-1"],"now":1}"#;
        let response = plan_read(
            State(state.clone()),
            Path("unknown".into()),
            post(Some("https://acme.example.test"), Some("pp-key-0012"), body),
        )
        .await;
        let (status, payload) = plan_body(response).await;
        assert_eq!(status, Code::NOT_FOUND, "{payload}");
        assert_eq!(payload["error"]["code"], "NOT_FOUND");
        let response = plan_read(
            State(state.clone()),
            Path("acme".into()),
            post(Some("https://evil.test"), Some("pp-key-0012"), body),
        )
        .await;
        let (status, payload) = plan_body(response).await;
        assert_eq!(status, Code::FORBIDDEN, "{payload}");
        assert_eq!(payload["error"]["code"], "ORIGIN_FORBIDDEN");
        let response = plan_read(
            State(state.clone()),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("pp-key-0012"),
                r#"{"kind":"not_a_real_read","values":[1],"now":1}"#,
            ),
        )
        .await;
        assert_eq!(response.status(), Code::UNPROCESSABLE_ENTITY);
        assert!(seen.lock().unwrap().is_empty());
        let denying: Arc<dyn PeoplePayrollPlanExecutePort> = Arc::new(ProbeExecutor {
            seen: seen.clone(),
            deny: true,
        });
        let denied_state = state_with_executor(
            executor_target(Arc::new(Probe::default())),
            Some(denying),
        );
        let response = plan_read(
            State(denied_state),
            Path("acme".into()),
            post(Some("https://acme.example.test"), Some("pp-key-0013"), body),
        )
        .await;
        let (status, payload) = plan_body(response).await;
        assert_eq!(status, Code::FORBIDDEN, "{payload}");
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
    }

    #[tokio::test]
    async fn plan_read_without_executor_stays_plan_only() {
        let state = state(executor_target(Arc::new(Probe::default())));
        let response = plan_read(
            State(state),
            Path("acme".into()),
            post(
                Some("https://acme.example.test"),
                Some("pp-key-0014"),
                r#"{"kind":"people_payroll_rd_exec_active_person","values":["company-1","user-1"],"now":1}"#,
            ),
        )
        .await;
        let (status, payload) = plan_body(response).await;
        assert_eq!(status, Code::OK, "{payload}");
        assert!(payload["data"]["statements"][0].get("rows").is_none());
        assert!(payload["data"]["statements"][0]["sql"].as_str().is_some());
    }

    #[test]
    fn origin_and_slug_bounds_count_unicode_scalars() {
        assert!(valid_slug(&"a".repeat(128)));
        assert!(!valid_slug(&"a".repeat(129)));
        assert!(valid_origin("https://é.example.test"));
        assert!(!valid_origin("https://"));
    }

    #[tokio::test]
    async fn plan_write_executes_primary_and_followups_with_full_payload() {
        let backend = Arc::new(Probe::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let executor: Arc<dyn PeoplePayrollPlanExecutePort> = Arc::new(ProbeExecutor {
            seen: seen.clone(),
            deny: false,
        });
        let write_state = state_with_executor(executor_target(backend.clone()), Some(executor));
        let body = r#"{"kind":"tech_provision_stmt_4","values":["id-1",[]],"now":1,"statements":[{"kind":"tech_provision_stmt_5","values":["g-1","a-1"]}]}"#;
        let response = plan_write(
            State(write_state),
            Path("acme".into()),
            post(Some("https://acme.example.test"), Some("pp-key-0020"), body),
        )
        .await;
        let (status, payload) = plan_body(response).await;
        assert_eq!(status, Code::OK, "{payload}");
        assert_eq!(payload["data"]["statements"].as_array().unwrap().len(), 2);
        assert_eq!(payload["data"]["statements"][0]["kind"], "tech_provision_stmt_4");
        assert_eq!(payload["data"]["statements"][0]["rows"][0]["id"], "person-1");
        assert_eq!(payload["data"]["statements"][0]["values"].as_array().unwrap().len(), 2);
        assert_eq!(payload["data"]["statements"][0]["values"][1], "id-1");
        assert_eq!(payload["data"]["statements"][1]["kind"], "tech_provision_stmt_5");
        assert_eq!(payload["data"]["statements"][1]["rows"][0]["id"], "person-1");
        assert_eq!(payload["data"]["statements"][1]["values"], json!(["a-1", "g-1"]));
        assert_eq!(seen.lock().unwrap().len(), 2);
        assert!(seen.lock().unwrap()[1].contains("UPDATE people_provision_grants"));
        assert!(backend.seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn plan_write_denial_and_without_executor() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let denying: Arc<dyn PeoplePayrollPlanExecutePort> = Arc::new(ProbeExecutor {
            seen: seen.clone(),
            deny: true,
        });
        let denied_state = state_with_executor(
            executor_target(Arc::new(Probe::default())),
            Some(denying),
        );
        let body = r#"{"kind":"tech_provision_stmt_4","values":["id-1",[]],"now":1}"#;
        let response = plan_write(
            State(denied_state),
            Path("acme".into()),
            post(Some("https://acme.example.test"), Some("pp-key-0021"), body),
        )
        .await;
        let (status, payload) = plan_body(response).await;
        assert_eq!(status, Code::FORBIDDEN, "{payload}");
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
        let plain_state = state(executor_target(Arc::new(Probe::default())));
        let response = plan_write(
            State(plain_state),
            Path("acme".into()),
            post(Some("https://acme.example.test"), Some("pp-key-0022"), body),
        )
        .await;
        let (status, payload) = plan_body(response).await;
        assert_eq!(status, Code::OK, "{payload}");
        assert!(payload["data"]["statements"][0].get("rows").is_none());
        assert!(payload["data"]["statements"][0]["sql"].as_str().is_some());
    }

    #[tokio::test]
    async fn lock_plan_executes_backend_statement_with_full_payload() {
        let backend = Arc::new(Probe::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let executor: Arc<dyn PeoplePayrollPlanExecutePort> = Arc::new(ProbeExecutor {
            seen: seen.clone(),
            deny: false,
        });
        let lock_state = state_with_executor(executor_target(backend.clone()), Some(executor));
        let body = r#"{"kind":"pp_lock_engagement","values":["e"],"now":1}"#;
        let response = lock_plan(
            State(lock_state),
            Path("acme".into()),
            post(Some("https://acme.example.test"), Some("pp-key-0023"), body),
        )
        .await;
        let (status, payload) = plan_body(response).await;
        assert_eq!(status, Code::OK, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["id"], "person-1");
        assert_eq!(
            payload["data"]["sql"],
            "SELECT id FROM hr_engagements WHERE id=? FOR UPDATE"
        );
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert!(seen.lock().unwrap()[0].contains("pp_lock_engagement"));
        assert!(seen.lock().unwrap()[0].contains("SELECT id FROM hr_engagements"));
        assert_eq!(backend.seen.lock().unwrap().len(), 1);
        let denying: Arc<dyn PeoplePayrollPlanExecutePort> = Arc::new(ProbeExecutor {
            seen: seen.clone(),
            deny: true,
        });
        let denied_state = state_with_executor(
            executor_target(Arc::new(Probe::default())),
            Some(denying),
        );
        let response = lock_plan(
            State(denied_state),
            Path("acme".into()),
            post(Some("https://acme.example.test"), Some("pp-key-0024"), body),
        )
        .await;
        let (status, payload) = plan_body(response).await;
        assert_eq!(status, Code::FORBIDDEN, "{payload}");
        assert_eq!(payload["error"]["code"], "PLAN_DENIED");
    }

    #[tokio::test]
    async fn guard_flow_source_executes_condition_with_full_payload() {
        let backend = Arc::new(Probe::default());
        let seen = Arc::new(Mutex::new(Vec::new()));
        let executor: Arc<dyn PeoplePayrollPlanExecutePort> = Arc::new(ProbeExecutor {
            seen: seen.clone(),
            deny: false,
        });
        let guard_state = state_with_executor(executor_target(backend.clone()), Some(executor));
        let body = json!({
            "kind": "pp_guard_workforce_flow_source_noevidence_noauth_nohr",
            "operation": "workforce-flow-source",
            "values": vec!["v"; 29],
            "now": 1,
        })
        .to_string();
        let response = guard_plan(
            State(guard_state),
            Path("acme".into()),
            post(Some("https://acme.example.test"), Some("pp-key-0025"), &body),
        )
        .await;
        let (status, payload) = plan_body(response).await;
        assert_eq!(status, Code::OK, "{payload}");
        assert_eq!(payload["data"]["rows"][0]["id"], "person-1");
        assert!(payload["data"]["sql"]
            .as_str()
            .is_some_and(|sql| sql.starts_with("INSERT INTO command_assertions")));
        assert_eq!(payload["data"]["values"].as_array().unwrap().len(), 31);
        assert_eq!(payload["data"]["values"][0], "pp-key-0025");
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert!(seen.lock().unwrap()[0].contains("AS allowed"));
        assert!(backend.seen.lock().unwrap().is_empty());
    }
}
