//! Native execution for the allow-listed Customer 360 timeline-metric
//! reads (`RD_TIMELINE_METRIC_MONTH` / `RD_TIMELINE_METRIC_SOURCE`) and
//! the portal package-obligations read (`RD_PORTAL_PACKAGE_OBLIGATIONS`).
//!
//! The read-plan route only *plans*: it returns the Rust-owned metric
//! statement and TypeScript prepares/binds/executes it on the caller's
//! database (`executeNativeAll`), so the metric pair never closed. This
//! module is the executing successor (SPEC D-A): it resolves a metric kind
//! through the same planner verbatim (`plan_timeline_metric`, flags
//! stripped in the planner), renumbers `?` binds to `$n` outside string
//! literals, binds JSON values separately and runs the statement on the
//! Holding pool. No caller SQL is ever accepted; an unknown kind, a
//! non-binary flag or a bind-count mismatch fails closed.
//!
//! The metric pair's sole caller holds no open write unit, so the pool
//! route runs autocommit. The obligations read and the portal-actions
//! sync lock also resolve here for caller-owned connections
//! (`execute_read` / `execute_lock`); the lock never runs autocommit on
//! the pool route. The support-purchase
//! axis stays TypeScript-side (SPEC D-C); only its resulting binds cross
//! the wire. The lead owns the composition mount line for the router.

use crate::adapters::native_360_read_sql::{
    RD_PORTAL_PACKAGE_OBLIGATIONS, RD_TIMELINE_METRIC_MONTH, RD_TIMELINE_METRIC_SOURCE, lock_for,
    plan_for, plan_timeline_metric,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};
use sqlx::{AssertSqlSafe, Column, Connection, PgConnection, PgPool, Row, TypeInfo};
use std::{collections::BTreeMap, sync::Arc};

/// Native mount requested for the executing metric read route.
pub const READ_EXECUTE_PATH: &str = "/api/v1/holdings/{holding_slug}/customer-360/read-execute";

const BODY_LIMIT: usize = 64 * 1024;
const MAX_VALUES: usize = 64;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_360_READ_INVALID",
        "Use one allow-listed native Customer 360 metric read kind with its exact binds.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_360_READ_UNAVAILABLE",
        "The native Customer 360 read service is unavailable.",
    )
}

fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Resolve one metric kind through the allow-listed planner. Only the two
/// timeline-metric kinds resolve; every other kind (the settlement
/// obligations kind, the sync lock kind, unknown kinds) returns `None`.
/// Flag stripping stays inside the planner; the returned binds are the
/// stripped positional values.
pub fn resolve_metric(kind: &str, values: &[Value]) -> Option<(String, Vec<Value>)> {
    match kind {
        RD_TIMELINE_METRIC_MONTH | RD_TIMELINE_METRIC_SOURCE => plan_timeline_metric(kind, values),
        _ => None,
    }
}

pub fn resolve_read(kind: &str, values: &[Value]) -> Option<(String, Vec<Value>)> {
    if let Some(resolved) = resolve_metric(kind, values) {
        return Some(resolved);
    }
    if kind != RD_PORTAL_PACKAGE_OBLIGATIONS {
        return None;
    }
    let plan = plan_for(kind, values.len()).ok()?;
    let company_id = values.first()?.as_str()?;
    if company_id.is_empty() || company_id.chars().count() > 200 {
        return None;
    }
    Some((plan.sql.to_owned(), values.to_vec()))
}

pub async fn execute_read(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<Vec<Value>, BusinessError> {
    let (sql, binds) = resolve_read(kind, values).ok_or_else(invalid)?;
    let owned = sql_with_dollar_binds(&sql);
    let rows = bind_values(sqlx::query(AssertSqlSafe(owned.as_str())), &binds)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    rows.iter().map(row_json).collect()
}

pub async fn execute_lock(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<(), BusinessError> {
    let lock = lock_for(kind, values.len()).map_err(|_| invalid())?;
    if !connection.is_in_transaction() {
        return Err(unavailable());
    }
    bind_values(
        sqlx::query(AssertSqlSafe(lock.sql.to_owned())),
        values,
    )
    .execute(&mut *connection)
    .await
    .map_err(|_| unavailable())?;
    Ok(())
}

/// Renumber `?` placeholders to `$n` outside single-quoted and double-quoted
/// literals (`''` escapes honoured), matching the Commerce precedent. The
/// metric fragments carry single-quoted literals (e.g. `'support.read'`),
/// so a naive replace would corrupt them.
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

/// Bind one JSON value, mirroring the Commerce precedent. Metric rows bind
/// strings, integral numbers and nulls (nullable branch/department scope);
/// arrays/objects keep the Commerce text fallback and fail closed at the
/// planner or the database.
fn bind<'q>(query: BoundQuery<'q>, value: &'q Value) -> BoundQuery<'q> {
    match value {
        Value::Null => query.bind(Option::<&str>::None),
        Value::Bool(flag) => query.bind(*flag),
        Value::Number(number) => match number.as_i64() {
            Some(integer) => query.bind(integer),
            None => query.bind(number.as_f64().unwrap_or(0.0)),
        },
        Value::String(text) => query.bind(text.as_str()),
        Value::Array(items) => {
            if items.iter().all(|item| matches!(item, Value::String(_))) {
                query.bind(
                    items
                        .iter()
                        .map(|item| item.as_str().unwrap_or_default().to_owned())
                        .collect::<Vec<_>>(),
                )
            } else if items.iter().all(|item| matches!(item, Value::Number(_))) {
                query.bind(items.iter().filter_map(Value::as_i64).collect::<Vec<_>>())
            } else {
                query.bind(value.to_string())
            }
        }
        Value::Object(_) => query.bind(value.to_string()),
    }
}

fn cell<T>(row: &sqlx::postgres::PgRow, index: usize) -> Result<Option<T>, BusinessError>
where
    T: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
{
    row.try_get::<Option<T>, _>(index)
        .map_err(|_| unavailable())
}

/// Map one row to a JSON object by column type (Commerce precedent). Metric
/// rows are two TEXT columns, so each row is exactly `{label, value}`; a
/// decode failure fails the whole read closed instead of silently
/// nulling the cell.
fn row_json(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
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
/// Audited: the SQL text is the allow-listed owner planner output with
/// only its `?` placeholders renumbered; values bind separately, never
/// spliced. `persistent(false)`: heterogeneous JSON binds must not cache
/// the first execution's parameter types (Commerce precedent). The caller
/// owns the renumbered text for the query's lifetime.
fn bind_values<'q>(mut query: BoundQuery<'q>, values: &'q [Value]) -> BoundQuery<'q> {
    query = query.persistent(false);
    for value in values {
        query = bind(query, value);
    }
    query
}

/// Pool-backed metric reader for the HTTP route. Autocommit only: no
/// caller-connection variant, by design (SPEC STOP-3).
struct PgCustomer360MetricReadPool {
    pool: PgPool,
}

impl PgCustomer360MetricReadPool {
    fn new(pool: DatabasePool) -> Self {
        Self {
            pool: pool.raw().clone(),
        }
    }

    async fn run(&self, kind: &str, values: &[Value]) -> Result<Vec<Value>, BusinessError> {
        let (sql, binds) = resolve_read(kind, values).ok_or_else(invalid)?;
        let owned = sql_with_dollar_binds(&sql);
        let rows = bind_values(sqlx::query(AssertSqlSafe(owned.as_str())), &binds)
            .fetch_all(&self.pool)
            .await
            .map_err(|_| unavailable())?;
        rows.iter().map(row_json).collect()
    }
}

/// One registered Holding target for the executing metric read route. Host
/// and holding slug only (Commerce precedent, SPEC D-D assumed shape);
/// binds carry the tenant scope inside the allow-listed statement itself.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Customer360MetricReadTarget {
    pub host: String,
    pub holding_slug: String,
}

fn valid_target(target: &Customer360MetricReadTarget) -> bool {
    !target.host.is_empty() && valid_slug(&target.holding_slug)
}

struct Customer360MetricReadState {
    readers: BTreeMap<(String, String), Arc<PgCustomer360MetricReadPool>>,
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
    (
        status,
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

fn missing() -> BusinessError {
    BusinessError::new(FailureKind::NotFound, "NOT_FOUND", "Not found.")
}

fn unique_header(
    headers: &HeaderMap,
    name: HeaderName,
) -> Result<Option<&str>, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values.next();
    if values.next().is_some() {
        return Err(invalid());
    }
    first
        .map(|value| value.to_str().map_err(|_| invalid()))
        .transpose()
}

/// Pure ingress decision shared by the handler and the Rust tests. No
/// caller SQL: a `sql` member is rejected outright; only the allow-listed
/// metric kind (resolved, flags included on the wire) and its positional
/// values cross the wire.
fn parse_execute_body(bytes: &[u8]) -> Result<(String, Vec<Value>), BusinessError> {
    let value: Value = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    if value.get("sql").is_some() {
        return Err(invalid());
    }
    let kind = value
        .get("kind")
        .and_then(Value::as_str)
        .ok_or_else(invalid)?;
    let values = value
        .get("values")
        .and_then(Value::as_array)
        .ok_or_else(invalid)?;
    if values.len() > MAX_VALUES {
        return Err(invalid());
    }
    if resolve_read(kind, values).is_none() {
        return Err(invalid());
    }
    Ok((kind.to_owned(), values.clone()))
}

async fn read_execute(
    State(state): State<Arc<Customer360MetricReadState>>,
    Path(slug): Path<String>,
    request: Request,
) -> Response {
    let result = async move {
        if !valid_slug(&slug) {
            return Err(invalid());
        }
        let (parts, body) = request.into_parts();
        if parts.uri.query().is_some_and(|value| !value.is_empty()) {
            return Err(invalid());
        }
        let host = unique_header(&parts.headers, header::HOST)?
            .filter(|value| !value.is_empty())
            .ok_or_else(missing)?;
        let reader = state
            .readers
            .get(&(host.to_owned(), slug))
            .ok_or_else(missing)?;
        let bytes = to_bytes(body, BODY_LIMIT).await.map_err(|_| invalid())?;
        let (kind, values) = parse_execute_body(&bytes)?;
        let rows = reader.run(&kind, &values).await?;
        Ok(serde_json::json!({"data": {"results": rows}}))
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

fn router_state(
    targets: Vec<(Customer360MetricReadTarget, DatabasePool)>,
) -> Result<Arc<Customer360MetricReadState>, BusinessError> {
    let mut readers = BTreeMap::new();
    for (target, pool) in targets {
        if !valid_target(&target)
            || readers
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    Arc::new(PgCustomer360MetricReadPool::new(pool)),
                )
                .is_some()
        {
            return Err(invalid());
        }
    }
    if readers.is_empty() {
        return Err(invalid());
    }
    Ok(Arc::new(Customer360MetricReadState { readers }))
}

/// Composition-facing constructor: one shared pool for all targets.
pub fn router(
    pool: DatabasePool,
    targets: Vec<Customer360MetricReadTarget>,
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
    targets: Vec<(Customer360MetricReadTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let state = router_state(targets)?;
    Ok(Router::new()
        .route(READ_EXECUTE_PATH, post(read_execute))
        .with_state(state))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_360_read_sql::{
        LK_PORTAL_ACTIONS_SOURCE, RD_PORTAL_PACKAGE_OBLIGATIONS, plan_for, plan_timeline_metric,
    };

    /// Wire values that plan for `kind` under `flags` (5 axis flags plus
    /// the smallest bind tail the planner accepts), mirroring the planner
    /// test discovery in `native_360_read_sql`.
    fn planned_values(kind: &str, flags: [u64; 5]) -> Vec<Value> {
        for len in 0..64usize {
            let mut values: Vec<Value> = flags.iter().map(|flag| serde_json::json!(flag)).collect();
            values.extend((0..len).map(|_| serde_json::json!("b")));
            if plan_timeline_metric(kind, &values).is_some() {
                return values;
            }
        }
        panic!("{kind} must plan for flags {flags:?}");
    }

    #[test]
    fn dollar_binds_renumber_outside_literals_only() {
        assert_eq!(
            sql_with_dollar_binds("SELECT '?' , \"?\" FROM t WHERE a=? AND b='it''s ?' AND c=?"),
            "SELECT '?' , \"?\" FROM t WHERE a=$1 AND b='it''s ?' AND c=$2"
        );
        assert_eq!(sql_with_dollar_binds("SELECT 1"), "SELECT 1");
        // Metric support-arm literal stays intact; real placeholders renumber.
        assert_eq!(
            sql_with_dollar_binds("SELECT ? WHERE r='support.read' AND x=?"),
            "SELECT $1 WHERE r='support.read' AND x=$2"
        );
    }

    #[test]
    fn resolve_metric_matches_plan_for_all_flag_combinations() {
        for n in 1..=32usize {
            let index = (n - 1) as u64;
            let flags = [
                index / 16 % 2,
                index / 8 % 2,
                index / 4 % 2,
                index / 2 % 2,
                index % 2,
            ];
            for kind in [RD_TIMELINE_METRIC_MONTH, RD_TIMELINE_METRIC_SOURCE] {
                let values = planned_values(kind, flags);
                let planned = plan_timeline_metric(kind, &values).expect("planner resolves");
                let resolved = resolve_metric(kind, &values).expect("resolver resolves");
                assert_eq!(resolved, planned, "{kind} variant {n} parity");
                // Fragments carry no literal `$`, so the renumbered bind
                // count is exactly the stripped bind count.
                assert!(!planned.0.contains('$'), "{kind} variant {n} no literal $");
                let renumbered = sql_with_dollar_binds(&planned.0);
                assert_eq!(
                    renumbered.matches('$').count(),
                    planned.1.len(),
                    "{kind} variant {n} renumbered bind count"
                );
                assert!(
                    renumbered.contains("label,count(*)::text value"),
                    "{kind} variant {n} typed row select list"
                );
                assert!(
                    renumbered.ends_with("GROUP BY 1 ORDER BY 1"),
                    "{kind} variant {n} deterministic order"
                );
            }
        }
    }

    #[test]
    fn resolve_metric_fails_closed_outside_the_metric_pair() {
        let good = planned_values(RD_TIMELINE_METRIC_MONTH, [0, 0, 0, 0, 0]);
        // Settlement pair and sync lock never resolve here (SPEC STOP-2).
        assert!(resolve_metric(RD_PORTAL_PACKAGE_OBLIGATIONS, &good).is_none());
        assert!(resolve_metric(LK_PORTAL_ACTIONS_SOURCE, &good).is_none());
        assert!(resolve_metric("c360_rd_timeline_metric_unknown", &good).is_none());
        assert!(resolve_metric("c360_rd_unknown", &good).is_none());
        // Non-binary flag, short values and bind mismatch fail closed.
        let mut bad_flag = good.clone();
        bad_flag[0] = serde_json::json!(2);
        assert!(resolve_metric(RD_TIMELINE_METRIC_MONTH, &bad_flag).is_none());
        assert!(resolve_metric(RD_TIMELINE_METRIC_MONTH, &good[..4]).is_none());
        assert!(resolve_metric(RD_TIMELINE_METRIC_MONTH, &good[..6]).is_none());
        let mut short_tail = good.clone();
        short_tail.pop();
        assert!(resolve_metric(RD_TIMELINE_METRIC_MONTH, &short_tail).is_none());
    }

    #[test]
    fn parse_execute_body_enforces_the_closed_envelope() {
        let values = planned_values(RD_TIMELINE_METRIC_SOURCE, [0, 1, 0, 1, 0]);
        let ok = serde_json::json!({"kind": RD_TIMELINE_METRIC_SOURCE, "values": values});
        let (kind, parsed) =
            parse_execute_body(ok.to_string().as_bytes()).expect("metric body parses");
        assert_eq!(kind, RD_TIMELINE_METRIC_SOURCE);
        // Flags travel on the wire; stripping stays in the planner.
        assert_eq!(parsed, values);

        let many = vec![Value::String("b".into()); MAX_VALUES + 1];
        for bad in [
            serde_json::json!({"kind": RD_TIMELINE_METRIC_SOURCE, "values": values, "sql": "SELECT 1"}),
            serde_json::json!({"values": values}),
            serde_json::json!({"kind": RD_TIMELINE_METRIC_SOURCE}),
            serde_json::json!({"kind": RD_TIMELINE_METRIC_SOURCE, "values": "b"}),
            serde_json::json!({"kind": RD_TIMELINE_METRIC_SOURCE, "values": many}),
            serde_json::json!({"kind": RD_PORTAL_PACKAGE_OBLIGATIONS, "values": values}),
            serde_json::json!({"kind": LK_PORTAL_ACTIONS_SOURCE, "values": values}),
            serde_json::json!({"kind": "c360_rd_unknown", "values": values}),
            serde_json::json!(["not-an-object"]),
        ] {
            assert!(
                parse_execute_body(bad.to_string().as_bytes()).is_err(),
                "must fail closed: {bad}"
            );
        }
        assert!(parse_execute_body(b"not json").is_err());
    }

    #[test]
    fn duplicate_host_headers_are_rejected() {
        let mut headers = HeaderMap::new();
        headers.append(header::HOST, HeaderValue::from_static("acme.example.com"));
        headers.append(header::HOST, HeaderValue::from_static("acme.example.com"));
        assert!(unique_header(&headers, header::HOST).is_err());
    }

    #[test]
    fn target_and_router_configuration_fail_closed() {
        assert!(router_state(Vec::new()).is_err());
        let good = Customer360MetricReadTarget {
            host: "acme.example.test".into(),
            holding_slug: "acme".into(),
        };
        assert!(valid_target(&good));
        assert!(!valid_target(&Customer360MetricReadTarget {
            host: String::new(),
            ..good.clone()
        }));
        assert!(!valid_target(&Customer360MetricReadTarget {
            holding_slug: "Bad Slug".into(),
            ..good
        }));
    }

    #[test]
    fn resolve_read_executes_obligations_by_company_id() {
        let (sql, binds) = resolve_read(
            RD_PORTAL_PACKAGE_OBLIGATIONS,
            &[serde_json::json!("company")],
        )
        .expect("obligations resolves");
        assert_eq!(
            sql,
            plan_for(RD_PORTAL_PACKAGE_OBLIGATIONS, 1)
                .expect("plan")
                .sql
        );
        assert_eq!(binds, vec![serde_json::json!("company")]);
        let renumbered = sql_with_dollar_binds(&sql);
        assert_eq!(renumbered.matches('?').count(), 0);
        assert!(renumbered.contains("$1::text company_id"));
        assert!(
            resolve_read(
                RD_PORTAL_PACKAGE_OBLIGATIONS,
                &[serde_json::json!("é".repeat(200))]
            )
            .is_some()
        );
        assert!(
            resolve_read(
                RD_PORTAL_PACKAGE_OBLIGATIONS,
                &[serde_json::json!("é".repeat(201))]
            )
            .is_none()
        );
        assert!(
            resolve_read(RD_PORTAL_PACKAGE_OBLIGATIONS, &[serde_json::json!("")]).is_none()
        );
        assert!(resolve_read(RD_PORTAL_PACKAGE_OBLIGATIONS, &[serde_json::json!(1)]).is_none());
        assert!(resolve_read(RD_PORTAL_PACKAGE_OBLIGATIONS, &[]).is_none());
        assert!(
            resolve_read(
                RD_PORTAL_PACKAGE_OBLIGATIONS,
                &[serde_json::json!("a"), serde_json::json!("b")]
            )
            .is_none()
        );
        assert!(resolve_read(LK_PORTAL_ACTIONS_SOURCE, &[]).is_none());
        assert!(
            resolve_metric(
                RD_PORTAL_PACKAGE_OBLIGATIONS,
                &[serde_json::json!("company")]
            )
            .is_none()
        );
        let (kind, values) = parse_execute_body(
            serde_json::json!({"kind": RD_PORTAL_PACKAGE_OBLIGATIONS, "values": ["company"]})
                .to_string()
                .as_bytes(),
        )
        .expect("obligations body parses");
        assert_eq!(kind, RD_PORTAL_PACKAGE_OBLIGATIONS);
        assert_eq!(values, vec![serde_json::json!("company")]);
        assert!(
            parse_execute_body(
                serde_json::json!({"kind": RD_PORTAL_PACKAGE_OBLIGATIONS, "values": ["é".repeat(201)]})
                    .to_string()
                    .as_bytes()
            )
            .is_err()
        );
        assert!(
            parse_execute_body(
                serde_json::json!({"kind": LK_PORTAL_ACTIONS_SOURCE, "values": []})
                    .to_string()
                    .as_bytes()
            )
            .is_err()
        );
    }
}
