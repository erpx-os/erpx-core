//! Native execution for the allow-listed Operations owner reads.
//!
//! The `command-plan` route in [`super::operations_http`] only *plans*: it
//! returns the Rust-owned SQL and TypeScript prepares, binds and executes it
//! on the caller's already-open unit. This module is the executing successor
//! for reads that may run on an owner connection of their own. It resolves a
//! kind through the same registry and fragment assembly the plan route uses
//! ([`resolve_read`], shared with `plan_read` so planned and executed bytes
//! cannot drift), renumbers `?` binds to `$n` outside string literals, binds
//! JSON values separately and runs the statement with sqlx. No caller SQL is
//! ever accepted; an unknown kind, a bind-count mismatch, an unsafe fragment
//! or a correlated `EXISTS(...)` fragment fails closed with the plan route's
//! malformed error bytes.
//!
//! Two execution surfaces share the one resolver:
//! - [`PgOperationsRead`] on a caller-owned `&mut PgConnection` (composition
//!   units that already hold a transaction, so reads still observe the
//!   caller's uncommitted effects), and
//! - [`router_for_holdings`], a pool-backed
//!   `POST /api/v1/holdings/{holding_slug}/operations/read-execute` route
//!   returning `{data:{results:[...]}}`.
//!
//! Reads that guard or compose inside a caller transaction (Workflow
//! assertion guards, fragment embedding) keep the plan route: executing them
//! on a separate connection would lose the caller's unit. The lead owns the
//! composition mount line, the gateway pin and the TypeScript cutover.

use crate::adapters::native_operations_read_sql::{
    assembled_fragment_read, assembled_fragment2_read, is_fragment_read, read_statement,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, routing::post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};
use sqlx::{AssertSqlSafe, Column, PgConnection, PgPool, Row, TypeInfo};
use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

/// Native mount requested for the executing owner read route.
pub const READ_EXECUTE_PATH: &str = "/api/v1/holdings/{holding_slug}/operations/read-execute";

/// Same bounded body as the plan route (`operations_http::PLAN_READ_BODY_LIMIT`):
/// read-plan bodies may carry a validated purchase fragment.
const BODY_LIMIT: usize = 256 * 1024;

/// The plan route's malformed error, byte-for-byte: every validation failure
/// on either surface maps to the same status, code and message.
fn malformed() -> BusinessError {
    BusinessError::invalid(
        "OPERATIONS_REQUEST_INVALID",
        "Use one Operations queue read.",
    )
}

/// Execution failure bytes, matching the TypeScript bridge's fail-closed
/// error (`native-operations-read.ts` `unavailable()`).
fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "OPERATIONS_NATIVE_READ_UNAVAILABLE",
        "The native Operations read service is unavailable.",
    )
}

fn configuration_invalid() -> BusinessError {
    BusinessError::invalid(
        "OPERATIONS_READ_INVALID",
        "Use exact distinct registered Holding targets.",
    )
}

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

/// Resolve one read kind through the allow-listed registry, exactly like the
/// plan route: a fragment kind splices the validated purchase fragment (and,
/// for two-fragment kinds, the prefix and scheduled segments) at its fixed
/// markers; binds stay in caller order (template binds, then fragment binds).
/// Every malformed branch of the plan route resolves to `None` here.
pub fn resolve_read(
    kind: &str,
    values: &[Value],
    runtime_predicate: Option<&str>,
    runtime_prefix: Option<&str>,
    runtime_scheduled: Option<&str>,
) -> Option<(String, Vec<Value>)> {
    let statement = read_statement(kind)?;
    let (sql, bind_count) = match (runtime_predicate, runtime_prefix, runtime_scheduled) {
        (Some(fragment), Some(prefix), Some(scheduled)) => {
            let assembled = assembled_fragment2_read(kind, fragment, prefix, scheduled)?.ok()?;
            (
                assembled,
                statement.bind_count
                    + fragment.matches('?').count()
                    + prefix.matches('?').count()
                    + scheduled.matches('?').count(),
            )
        }
        (Some(fragment), None, None) => {
            let assembled = assembled_fragment_read(kind, fragment)?.ok()?;
            (
                assembled,
                statement.bind_count + fragment.matches('?').count(),
            )
        }
        (None, None, None) => {
            if is_fragment_read(kind) {
                return None;
            }
            (statement.sql.to_owned(), statement.bind_count)
        }
        _ => return None,
    };
    if values.len() != bind_count {
        return None;
    }
    Some((sql, values.to_vec()))
}

/// Whether a resolved statement may run standalone. Correlated fragments
/// (a bare `EXISTS(...)` predicate) compose into a caller statement and stay
/// plan-only; only `SELECT`/`WITH` statements execute here.
pub fn is_executable(sql: &str) -> bool {
    let head: String = sql
        .trim_start()
        .chars()
        .take_while(|ch| ch.is_ascii_alphabetic())
        .collect();
    head.eq_ignore_ascii_case("SELECT") || head.eq_ignore_ascii_case("WITH")
}

/// Renumber `?` placeholders to `$n` outside single-quoted and double-quoted
/// literals (`''` escapes honoured), matching the Commerce read-exec
/// precedent.
pub fn sql_with_dollar_binds(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut bind = 0usize;
    let mut chars = sql.chars().peekable();
    let mut in_single = false;
    let mut in_double = false;
    while let Some(ch) = chars.next() {
        if in_single {
            out.push(ch);
            if ch == '\'' {
                if chars.peek() == Some(&'\'') {
                    out.push(chars.next().expect("escaped quote"));
                } else {
                    in_single = false;
                }
            }
            continue;
        }
        if in_double {
            out.push(ch);
            if ch == '"' {
                in_double = false;
            }
            continue;
        }
        match ch {
            '\'' => {
                in_single = true;
                out.push(ch);
            }
            '"' => {
                in_double = true;
                out.push(ch);
            }
            '?' => {
                bind += 1;
                out.push('$');
                out.push_str(&bind.to_string());
            }
            _ => out.push(ch),
        }
    }
    out
}

type BoundQuery<'q> = sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>;

/// PostgreSQL form of one JSON bind, mirroring the TypeScript driver's
/// `boundValues` (`native-plan.ts`): every array and object serialises to
/// its JSON text form; scalars pass through untouched. No statement in the
/// read registry consumes a native PostgreSQL array (no `ANY(`), so an
/// array never binds as one — fractional or oversized elements therefore
/// survive exactly as JSON text instead of being dropped or rerouted.
#[derive(Debug, PartialEq)]
enum Bound {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
}

fn bound(value: &Value) -> Bound {
    match value {
        Value::Null => Bound::Null,
        Value::Bool(flag) => Bound::Bool(*flag),
        // Integral numbers bind as i64. Anything else binds as f64: the
        // TypeScript driver only ever sends JS doubles, so a fractional
        // value, or an integer beyond i64, reaches PostgreSQL as the same
        // double TS sent.
        Value::Number(number) => match number.as_i64() {
            Some(integer) => Bound::Int(integer),
            None => Bound::Float(number.as_f64().unwrap_or(0.0)),
        },
        Value::String(text) => Bound::Text(text.clone()),
        Value::Array(_) | Value::Object(_) => Bound::Text(value.to_string()),
    }
}

/// Bind one JSON value in its [`bound`] form.
fn bind<'q>(query: BoundQuery<'q>, value: &'q Value) -> BoundQuery<'q> {
    match bound(value) {
        Bound::Null => query.bind(Option::<&str>::None),
        Bound::Bool(flag) => query.bind(flag),
        Bound::Int(integer) => query.bind(integer),
        Bound::Float(fraction) => query.bind(fraction),
        Bound::Text(text) => query.bind(text),
    }
}

fn cell<T>(row: &sqlx::postgres::PgRow, index: usize) -> Result<Option<T>, BusinessError>
where
    T: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
{
    row.try_get::<Option<T>, _>(index)
        .map_err(|_| unavailable())
}

/// Map one row to a JSON object by column type, in column order. Unknown
/// types decode as text; a decode failure fails the whole read closed
/// instead of silently nulling the cell.
pub(crate) fn row_json(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let mut object = Map::new();
    for (index, column) in row.columns().iter().enumerate() {
        let value = match column.type_info().name() {
            "BOOL" => cell::<bool>(row, index)?.map(Value::Bool),
            "INT2" => cell::<i16>(row, index)?.map(|v| serde_json::json!(i64::from(v))),
            "INT4" => cell::<i32>(row, index)?.map(|v| serde_json::json!(i64::from(v))),
            "INT8" => cell::<i64>(row, index)?.map(|v| serde_json::json!(v)),
            "FLOAT4" | "FLOAT8" | "NUMERIC" => {
                cell::<f64>(row, index)?.map(|v| serde_json::json!(v))
            }
            "JSON" | "JSONB" => cell::<Value>(row, index)?,
            "DATE" => {
                cell::<sqlx::types::time::Date>(row, index)?.map(|v| Value::String(v.to_string()))
            }
            "TIMESTAMP" => cell::<sqlx::types::time::PrimitiveDateTime>(row, index)?
                .map(|v| Value::String(v.to_string())),
            "TIMESTAMPTZ" => cell::<sqlx::types::time::OffsetDateTime>(row, index)?
                .map(|v| Value::String(v.to_string())),
            "UUID" => cell::<sqlx::types::Uuid>(row, index)?.map(|v| Value::String(v.to_string())),
            _ => cell::<String>(row, index)?.map(Value::String),
        };
        object.insert(column.name().to_owned(), value.unwrap_or(Value::Null));
    }
    Ok(Value::Object(object))
}

/// Bind every value onto a query over the renumbered Rust-owned statement.
/// The SQL text is the allow-listed owner statement with only its `?`
/// placeholders renumbered; values bind separately, never spliced.
/// `persistent(false)`: one kind reused with heterogeneous JSON binds must
/// not cache the first execution's parameter types.
fn bind_values<'q>(mut query: BoundQuery<'q>, values: &'q [Value]) -> BoundQuery<'q> {
    query = query.persistent(false);
    for value in values {
        query = bind(query, value);
    }
    query
}

/// The owner read execution future for one bounded row list.
pub type OperationsReadExecFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<Value>, BusinessError>> + Send + 'a>>;

/// Owner executor port. Implementations run one already-resolved owner
/// statement (still carrying `?` placeholders; PostgreSQL implementations
/// renumber before binding) and return its rows as JSON objects.
pub trait OperationsReadExec: Send + Sync {
    fn execute<'a>(&'a self, sql: &'a str, binds: &'a [Value]) -> OperationsReadExecFuture<'a>;
}

/// Pool-backed executor for the HTTP route.
pub struct PgOperationsReadExec {
    pool: PgPool,
}

impl PgOperationsReadExec {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool: pool.raw().clone(),
        }
    }
}

impl OperationsReadExec for PgOperationsReadExec {
    fn execute<'a>(&'a self, sql: &'a str, binds: &'a [Value]) -> OperationsReadExecFuture<'a> {
        Box::pin(async move {
            let owned = sql_with_dollar_binds(sql);
            let rows = bind_values(sqlx::query(AssertSqlSafe(owned.as_str())), binds)
                .fetch_all(&self.pool)
                .await
                .map_err(|_| unavailable())?;
            rows.iter().map(row_json).collect()
        })
    }
}

/// Executing read on a caller-owned connection (composition unit): the read
/// observes the caller's uncommitted effects, exactly like the former
/// TypeScript caller-unit execution.
pub struct PgOperationsRead<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgOperationsRead<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    /// Execute one allow-listed standalone read and return every row.
    pub async fn run(
        &mut self,
        kind: &str,
        values: &[Value],
        runtime_predicate: Option<&str>,
        runtime_prefix: Option<&str>,
        runtime_scheduled: Option<&str>,
    ) -> Result<Vec<Value>, BusinessError> {
        let (sql, binds) = resolve_read(
            kind,
            values,
            runtime_predicate,
            runtime_prefix,
            runtime_scheduled,
        )
        .ok_or_else(malformed)?;
        if !is_executable(&sql) {
            return Err(malformed());
        }
        let owned = sql_with_dollar_binds(&sql);
        let rows = bind_values(sqlx::query(AssertSqlSafe(owned.as_str())), &binds)
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        rows.iter().map(row_json).collect()
    }

    /// Execute one allow-listed standalone read and return its first row.
    pub async fn run_first(
        &mut self,
        kind: &str,
        values: &[Value],
        runtime_predicate: Option<&str>,
        runtime_prefix: Option<&str>,
        runtime_scheduled: Option<&str>,
    ) -> Result<Option<Value>, BusinessError> {
        Ok(self
            .run(
                kind,
                values,
                runtime_predicate,
                runtime_prefix,
                runtime_scheduled,
            )
            .await?
            .into_iter()
            .next())
    }
}

/// One registered Holding target for the executing read route. Host and
/// holding slug only; binds carry the tenant scope inside the allow-listed
/// statement itself.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OperationsReadExecTarget {
    pub host: String,
    pub holding_slug: String,
}

struct OperationsReadExecState {
    readers: BTreeMap<(String, String), Arc<dyn OperationsReadExec>>,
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

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(malformed());
    }
    first
        .map(|value| value.to_str().map_err(|_| malformed()))
        .transpose()
}

fn target(
    state: &OperationsReadExecState,
    headers: &HeaderMap,
    slug: &str,
) -> Result<Arc<dyn OperationsReadExec>, BusinessError> {
    let host = unique_header(headers, header::HOST)?
        .filter(|value| !value.is_empty())
        .ok_or_else(missing)?;
    state
        .readers
        .get(&(host.to_owned(), slug.to_owned()))
        .cloned()
        .ok_or_else(missing)
}

/// Executing read. Validation order mirrors the plan route exactly: target,
/// query, content type, bounded body, JSON object, kind, values, runtime
/// fragments, resolution. Extra members (the bridge's `now`) are ignored,
/// exactly as the plan route ignores them; SQL text is never taken from the
/// wire on either surface.
async fn read_execute(
    State(state): State<Arc<OperationsReadExecState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        let reader = target(&state, request.headers(), &slug)?;
        if request.uri().query().is_some() {
            return Err(malformed());
        }
        let headers = request.headers().clone();
        if !unique_header(&headers, header::CONTENT_TYPE)?.is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("application/json"))
        }) {
            return Err(malformed());
        }
        let bytes = to_bytes(request.into_body(), BODY_LIMIT)
            .await
            .map_err(|_| malformed())?;
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| malformed())?;
        let object = value.as_object().ok_or_else(malformed)?;
        let kind = object
            .get("kind")
            .and_then(Value::as_str)
            .ok_or_else(malformed)?;
        let values = object
            .get("values")
            .and_then(Value::as_array)
            .ok_or_else(malformed)?;
        let runtime_predicate = match object.get("runtimePredicate") {
            None => None,
            Some(value) => Some(value.as_str().ok_or_else(malformed)?),
        };
        let runtime_prefix = match object.get("runtimePrefix") {
            None => None,
            Some(value) => Some(value.as_str().ok_or_else(malformed)?),
        };
        let runtime_scheduled = match object.get("runtimeScheduled") {
            None => None,
            Some(value) => Some(value.as_str().ok_or_else(malformed)?),
        };
        let (sql, binds) = resolve_read(
            kind,
            values,
            runtime_predicate,
            runtime_prefix,
            runtime_scheduled,
        )
        .ok_or_else(malformed)?;
        if !is_executable(&sql) {
            return Err(malformed());
        }
        let rows = reader.execute(&sql, &binds).await?;
        Ok::<_, BusinessError>(serde_json::json!({"data": {"results": rows}}))
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

fn router_state(
    targets: Vec<(OperationsReadExecTarget, Arc<dyn OperationsReadExec>)>,
) -> Result<Arc<OperationsReadExecState>, BusinessError> {
    let mut readers = BTreeMap::new();
    for (target, reader) in targets {
        if target.host.is_empty()
            || target.holding_slug.is_empty()
            || readers
                .insert((target.host.clone(), target.holding_slug.clone()), reader)
                .is_some()
        {
            return Err(configuration_invalid());
        }
    }
    if readers.is_empty() {
        return Err(configuration_invalid());
    }
    Ok(Arc::new(OperationsReadExecState { readers }))
}

/// Composition-facing constructor: one shared pool for all targets.
pub fn router(
    pool: DatabasePool,
    targets: Vec<OperationsReadExecTarget>,
) -> Result<Router, BusinessError> {
    router_for_holdings(
        targets
            .into_iter()
            .map(|target| (target, pool.clone()))
            .collect(),
    )
}

/// Composition-facing constructor: one pool-backed reader per Holding.
pub fn router_for_holdings(
    targets: Vec<(OperationsReadExecTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let state = router_state(
        targets
            .into_iter()
            .map(|(target, pool)| {
                (
                    target,
                    Arc::new(PgOperationsReadExec::new(pool)) as Arc<dyn OperationsReadExec>,
                )
            })
            .collect(),
    )?;
    Ok(Router::new()
        .route(READ_EXECUTE_PATH, post(read_execute))
        .with_state(state))
}

/// Reader-injected variant used by unit tests and by composition when a
/// shared owner reader already exists.
pub fn router_with_reader(
    reader: Arc<dyn OperationsReadExec>,
    targets: Vec<OperationsReadExecTarget>,
) -> Result<Router, BusinessError> {
    let state = router_state(
        targets
            .into_iter()
            .map(|target| (target, reader.clone()))
            .collect(),
    )?;
    Ok(Router::new()
        .route(READ_EXECUTE_PATH, post(read_execute))
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_operations_read_sql::{
        RD_APP_UPLOAD_TASK_STATE, RD_BETA_MANAGEMENT_TASK_FILE_OWNER, RD_FIELD_POLICY,
        RD_OPERATIONS_QUEUE_POLICIES, RD_STAFF_TASK_READ_ROW_FRAG,
        RD_WORK_TASK_ALERT_RECIPIENT_FRAG2, assembled_fragment_read, assembled_fragment2_read,
        read_statement,
    };
    use erpx_platform_runtime_server::public::http_support::serve;
    use serde_json::json;
    use std::sync::Mutex;

    fn strings(count: usize) -> Vec<Value> {
        (0..count)
            .map(|index| json!(format!("value-{index}")))
            .collect()
    }

    #[test]
    fn resolver_returns_the_registry_statement_byte_exact() {
        for (kind, binds) in [
            (RD_APP_UPLOAD_TASK_STATE, 2),
            (RD_OPERATIONS_QUEUE_POLICIES, 1),
            (RD_FIELD_POLICY, 2),
        ] {
            let statement = read_statement(kind).expect("read kind");
            let values = strings(binds);
            let (sql, resolved) = resolve_read(kind, &values, None, None, None).expect("plan");
            assert_eq!(sql, statement.sql, "{kind}");
            assert_eq!(resolved, values, "{kind}");
            assert!(is_executable(&sql), "{kind}");
        }
    }

    #[test]
    fn resolver_fails_closed_on_unknown_kind_and_bind_mismatch() {
        assert!(resolve_read("operations_rd_unknown", &[], None, None, None).is_none());
        // Write-registry kinds never resolve as reads.
        assert!(
            resolve_read(
                "operations_write_staff_task_version_step",
                &strings(3),
                None,
                None,
                None,
            )
            .is_none()
        );
        assert!(resolve_read(RD_APP_UPLOAD_TASK_STATE, &strings(1), None, None, None).is_none());
        assert!(resolve_read(RD_APP_UPLOAD_TASK_STATE, &strings(3), None, None, None).is_none());
        // A fragment on a plain kind, or a partial fragment set, never resolves.
        assert!(
            resolve_read(
                RD_APP_UPLOAD_TASK_STATE,
                &strings(2),
                Some("TRUE"),
                None,
                None
            )
            .is_none()
        );
        assert!(
            resolve_read(
                RD_APP_UPLOAD_TASK_STATE,
                &strings(2),
                Some("TRUE"),
                Some("x"),
                None
            )
            .is_none()
        );
    }

    #[test]
    fn resolver_fragment_assembly_matches_the_registry_byte_exact() {
        let statement = read_statement(RD_STAFF_TASK_READ_ROW_FRAG).expect("fragment kind");
        assert_eq!(statement.bind_count, 10);
        let (sql, _) = resolve_read(
            RD_STAFF_TASK_READ_ROW_FRAG,
            &strings(10),
            Some("TRUE"),
            None,
            None,
        )
        .expect("assembled");
        assert_eq!(
            sql,
            assembled_fragment_read(RD_STAFF_TASK_READ_ROW_FRAG, "TRUE")
                .expect("kind")
                .expect("safe fragment")
        );
        // Fragment binds extend the template count in caller order.
        let (sql, binds) = resolve_read(
            RD_STAFF_TASK_READ_ROW_FRAG,
            &strings(11),
            Some("t.company_id=?"),
            None,
            None,
        )
        .expect("assembled with fragment bind");
        assert!(sql.contains("t.company_id=?"), "{sql}");
        assert_eq!(binds.len(), 11);
        // Unsafe or empty fragments and a missing fragment fail closed.
        assert!(
            resolve_read(
                RD_STAFF_TASK_READ_ROW_FRAG,
                &strings(10),
                Some(""),
                None,
                None
            )
            .is_none()
        );
        assert!(
            resolve_read(
                RD_STAFF_TASK_READ_ROW_FRAG,
                &strings(10),
                Some("TRUE; DROP TABLE staff_tasks"),
                None,
                None,
            )
            .is_none()
        );
        assert!(
            resolve_read(RD_STAFF_TASK_READ_ROW_FRAG, &strings(10), None, None, None).is_none()
        );
    }

    #[test]
    fn resolver_fragment2_assembly_matches_the_registry_byte_exact() {
        let statement = read_statement(RD_WORK_TASK_ALERT_RECIPIENT_FRAG2).expect("frag2 kind");
        assert_eq!(statement.bind_count, 3);
        let (sql, _) = resolve_read(
            RD_WORK_TASK_ALERT_RECIPIENT_FRAG2,
            &strings(3),
            Some("TRUE"),
            Some("WITH viewer AS (SELECT 1 AS id) "),
            Some("TRUE"),
        )
        .expect("assembled frag2");
        assert_eq!(
            sql,
            assembled_fragment2_read(
                RD_WORK_TASK_ALERT_RECIPIENT_FRAG2,
                "TRUE",
                "WITH viewer AS (SELECT 1 AS id) ",
                "TRUE",
            )
            .expect("kind")
            .expect("safe fragments")
        );
        assert!(sql.starts_with("WITH viewer AS (SELECT 1 AS id) SELECT"));
        assert!(is_executable(&sql));
        // Single-fragment channel on a two-fragment template fails closed.
        assert!(
            resolve_read(
                RD_WORK_TASK_ALERT_RECIPIENT_FRAG2,
                &strings(3),
                Some("TRUE"),
                None,
                None,
            )
            .is_none()
        );
    }

    #[test]
    fn correlated_fragments_resolve_for_planning_but_never_execute() {
        let statement = read_statement(RD_BETA_MANAGEMENT_TASK_FILE_OWNER).expect("read kind");
        let (sql, binds) =
            resolve_read(RD_BETA_MANAGEMENT_TASK_FILE_OWNER, &[], None, None, None).expect("plan");
        assert_eq!(sql, statement.sql);
        assert!(binds.is_empty());
        assert!(!is_executable(&sql));
        assert!(is_executable("SELECT 1"));
        assert!(is_executable("  select 1"));
        assert!(is_executable("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(!is_executable("EXISTS(SELECT 1)"));
        assert!(!is_executable("UPDATE staff_tasks SET version=version+1"));
    }

    #[test]
    fn bound_arrays_serialise_to_json_text_like_ts_bound_values() {
        // TS `boundValues` JSON-stringifies every array; the registry has
        // no `ANY(`, so no array binds as a native PostgreSQL array.
        for (value, text) in [
            (json!([]), "[]"),
            (json!(["a", "b"]), "[\"a\",\"b\"]"),
            (json!([1, 2, -3]), "[1,2,-3]"),
            // Fractional elements survive as JSON text; the former
            // all-number PG-array arm silently dropped them.
            (json!([1, 1.5, 2]), "[1,1.5,2]"),
            (json!([2.5]), "[2.5]"),
            // Oversized integers survive exactly inside JSON text.
            (json!([u64::MAX]), "[18446744073709551615]"),
            (json!([1, "a", true, null]), "[1,\"a\",true,null]"),
            (json!([[1, 2], {"k": 1}]), "[[1,2],{\"k\":1}]"),
            (json!([{"s": "x\"y"}]), "[{\"s\":\"x\\\"y\"}]"),
        ] {
            assert_eq!(bound(&value), Bound::Text(text.to_owned()), "{value}");
            // The text form round-trips to the exact caller value.
            let parsed: Value = serde_json::from_str(text).expect("json text");
            assert_eq!(parsed, value, "{text}");
        }
    }

    #[test]
    fn bound_scalars_mirror_ts_number_handling() {
        assert_eq!(bound(&Value::Null), Bound::Null);
        assert_eq!(bound(&json!(true)), Bound::Bool(true));
        assert_eq!(bound(&json!("task-1")), Bound::Text("task-1".to_owned()));
        assert_eq!(bound(&json!(7)), Bound::Int(7));
        assert_eq!(bound(&json!(-7)), Bound::Int(-7));
        assert_eq!(bound(&json!(i64::MIN)), Bound::Int(i64::MIN));
        // Fractional scalars bind as f64, as the JS double TS sent.
        assert_eq!(bound(&json!(1.5)), Bound::Float(1.5));
        assert_eq!(bound(&json!(-0.25)), Bound::Float(-0.25));
        // An integer beyond i64 was a JS double on the wire; it binds f64.
        assert_eq!(
            bound(&json!(u64::MAX)),
            Bound::Float(u64::MAX as f64),
            "scalar u64 beyond i64::MAX mirrors the TS double"
        );
        // Objects serialise to JSON text, exactly like arrays.
        let object = json!({"b": 1, "a": [true, null]});
        match bound(&object) {
            Bound::Text(text) => {
                let parsed: Value = serde_json::from_str(&text).expect("json text");
                assert_eq!(parsed, object);
            }
            other => panic!("object must bind as JSON text, got {other:?}"),
        }
    }

    #[test]
    fn dollar_binds_renumber_outside_literals_only() {
        assert_eq!(
            sql_with_dollar_binds("SELECT '?' , \"?\" FROM t WHERE a=? AND b='it''s ?' AND c=?"),
            "SELECT '?' , \"?\" FROM t WHERE a=$1 AND b='it''s ?' AND c=$2"
        );
        assert_eq!(sql_with_dollar_binds("SELECT 1"), "SELECT 1");
    }

    struct FakeExec {
        seen: Arc<Mutex<Vec<(String, Vec<Value>)>>>,
        rows: Vec<Value>,
        fail: bool,
    }

    impl OperationsReadExec for FakeExec {
        fn execute<'a>(&'a self, sql: &'a str, binds: &'a [Value]) -> OperationsReadExecFuture<'a> {
            self.seen
                .lock()
                .unwrap()
                .push((sql.to_owned(), binds.to_vec()));
            let rows = self.rows.clone();
            let fail = self.fail;
            Box::pin(async move {
                if fail {
                    return Err(unavailable());
                }
                Ok(rows)
            })
        }
    }

    fn exec_target() -> OperationsReadExecTarget {
        OperationsReadExecTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
        }
    }

    async fn serve_fake(fake: Arc<FakeExec>) -> u16 {
        let router = router_with_reader(fake, vec![exec_target()]).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let _ = serve(listener, router).await;
        });
        port
    }

    async fn http(port: u16, raw: String) -> (u16, Value) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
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
        (status, serde_json::from_str(body).unwrap_or(Value::Null))
    }

    fn post(host: &str, path_suffix: &str, body: &str, content_type: Option<&str>) -> String {
        let mut raw = format!(
            "POST /api/v1/holdings/acme/operations/read-execute{path_suffix} HTTP/1.1\r\nHost: {host}\r\nContent-Length: {}\r\nConnection: close\r\n",
            body.len()
        );
        if let Some(content_type) = content_type {
            raw.push_str(&format!("Content-Type: {content_type}\r\n"));
        }
        raw.push_str("\r\n");
        raw.push_str(body);
        raw
    }

    fn assert_malformed(status: u16, body: &Value) {
        assert_eq!(status, 422);
        assert_eq!(body["error"]["code"], "OPERATIONS_REQUEST_INVALID");
        assert_eq!(body["error"]["message"], "Use one Operations queue read.");
    }

    #[tokio::test]
    async fn executes_a_planned_read_and_returns_its_rows() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port = serve_fake(Arc::new(FakeExec {
            seen: seen.clone(),
            rows: vec![json!({"state": "open"})],
            fail: false,
        }))
        .await;
        // The bridge envelope carries `now`; the plan route ignores it and
        // the executing route does the same.
        let body = json!({
            "kind": RD_APP_UPLOAD_TASK_STATE,
            "values": ["task-1", "company-1"],
            "now": 1_700_000_000_000_i64,
        })
        .to_string();
        let (status, body) = http(
            port,
            post("acme.example.test", "", &body, Some("application/json")),
        )
        .await;
        assert_eq!(status, 200);
        assert_eq!(body["data"]["results"], json!([{"state": "open"}]));
        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 1);
        // The executor receives the exact planned statement (the PostgreSQL
        // implementation renumbers its placeholders before binding).
        let statement = read_statement(RD_APP_UPLOAD_TASK_STATE).expect("read kind");
        assert_eq!(seen[0].0, statement.sql);
        assert_eq!(seen[0].1, vec![json!("task-1"), json!("company-1")]);
    }

    #[tokio::test]
    async fn executes_a_fragment_read_with_the_spliced_statement() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port = serve_fake(Arc::new(FakeExec {
            seen: seen.clone(),
            rows: vec![],
            fail: false,
        }))
        .await;
        let mut values = strings(10);
        values.push(json!("company-1"));
        let body = json!({
            "kind": RD_STAFF_TASK_READ_ROW_FRAG,
            "values": values,
            "runtimePredicate": "t.company_id=?",
        })
        .to_string();
        let (status, _) = http(
            port,
            post("acme.example.test", "", &body, Some("application/json")),
        )
        .await;
        assert_eq!(status, 200);
        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen.len(), 1);
        assert!(seen[0].0.contains("t.company_id=?"), "{}", seen[0].0);
        assert_eq!(seen[0].1.len(), 11);
    }

    #[tokio::test]
    async fn validation_errors_match_the_plan_route_bytes() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let port = serve_fake(Arc::new(FakeExec {
            seen: seen.clone(),
            rows: vec![],
            fail: false,
        }))
        .await;
        let good = json!({"kind": RD_APP_UPLOAD_TASK_STATE, "values": ["task-1", "company-1"]})
            .to_string();
        // Unknown target.
        let (status, body) = http(
            port,
            post("attacker.example.test", "", &good, Some("application/json")),
        )
        .await;
        assert_eq!(status, 404);
        assert_eq!(body["error"]["code"], "NOT_FOUND");
        assert_eq!(body["error"]["message"], "Not found.");
        // Query, content type, malformed JSON.
        let (status, body) = http(
            port,
            post(
                "acme.example.test",
                "?probe=1",
                &good,
                Some("application/json"),
            ),
        )
        .await;
        assert_malformed(status, &body);
        let (status, body) = http(port, post("acme.example.test", "", &good, None)).await;
        assert_malformed(status, &body);
        let (status, body) = http(
            port,
            post(
                "acme.example.test",
                "",
                "not-json",
                Some("application/json"),
            ),
        )
        .await;
        assert_malformed(status, &body);
        // Envelope shape: unknown kind, bind mismatch, missing kind,
        // non-array values, non-string fragment.
        for payload in [
            json!({"kind": "operations_rd_unknown", "values": []}).to_string(),
            json!({"kind": RD_APP_UPLOAD_TASK_STATE, "values": ["only-one"]}).to_string(),
            json!({"values": []}).to_string(),
            json!({"kind": RD_APP_UPLOAD_TASK_STATE, "values": "task-1"}).to_string(),
            json!({"kind": RD_APP_UPLOAD_TASK_STATE, "values": ["a", "b"], "runtimePredicate": 7})
                .to_string(),
            // Correlated fragment: planned, never executed here.
            json!({"kind": RD_BETA_MANAGEMENT_TASK_FILE_OWNER, "values": []}).to_string(),
            // Caller SQL is never accepted as a statement source.
            json!({"kind": "operations_rd_unknown", "values": [], "sql": "SELECT 1"}).to_string(),
        ] {
            let (status, body) = http(
                port,
                post("acme.example.test", "", &payload, Some("application/json")),
            )
            .await;
            assert_malformed(status, &body);
        }
        assert!(seen.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn execution_failure_fails_closed_with_the_bridge_bytes() {
        let port = serve_fake(Arc::new(FakeExec {
            seen: Arc::new(Mutex::new(Vec::new())),
            rows: vec![],
            fail: true,
        }))
        .await;
        let body = json!({"kind": RD_APP_UPLOAD_TASK_STATE, "values": ["task-1", "company-1"]})
            .to_string();
        let (status, body) = http(
            port,
            post("acme.example.test", "", &body, Some("application/json")),
        )
        .await;
        assert_eq!(status, 503);
        assert_eq!(body["error"]["code"], "OPERATIONS_NATIVE_READ_UNAVAILABLE");
        assert_eq!(
            body["error"]["message"],
            "The native Operations read service is unavailable."
        );
    }

    #[test]
    fn configuration_requires_exact_distinct_holdings() {
        let fake = Arc::new(FakeExec {
            seen: Arc::new(Mutex::new(Vec::new())),
            rows: vec![],
            fail: false,
        });
        assert!(router_with_reader(fake.clone(), vec![exec_target()]).is_ok());
        assert!(router_with_reader(fake.clone(), vec![exec_target(), exec_target()]).is_err());
        assert!(router_with_reader(fake, vec![]).is_err());
    }
}
