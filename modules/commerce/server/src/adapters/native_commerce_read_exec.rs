
use crate::adapters::native_commerce_read_sql::{
    RD_ATTACHMENT_WITNESS_FULFILLMENT, RD_ATTACHMENT_WITNESS_ORDER, RD_ATTACHMENT_WITNESS_RETURN,
    RD_EXPENSE_RECEIPT_SOURCE_IMAGE, RD_FLOW_DEFINITIONS_READY, RD_FLOW_DEFINITIONS_STOCK_GL,
    RD_FLOW_FULFILLMENT_PENDING, RD_FULFILLMENT, RD_FULFILLMENT_ORDER_ID,
    RD_ORDER_ATTACHMENT_PURCHASE, RD_ORDER_BY_SOURCE_ID, RD_POLICY_PURCHASE_ORDER,
    RD_POLICY_PURCHASE_ORDER_DESCRIPTOR, RD_POLICY_PURCHASE_RECEIPT,
    RD_POS_WAREHOUSE_BY_ID_ACTIVE, RD_POSTING_SETUP_PRODUCT_ENTRY_BUILT,
    RD_POSTING_SETUP_PRODUCT_ENTRY_ENG, RD_SERVICE_PARTS_POSTING_ENTRY_BUILT,
    RD_SERVICE_PARTS_POSTING_ENTRY_ENG, plan_commerce_built, plan_commerce_dynamic,
    plan_commerce_eng, read_statement, source_fragment,
};
use erpx_platform_runtime_server::public::http_support::{
    HeaderMap, HeaderName, HeaderValue, IntoResponse, Json, Path, Request, Response, Router, State,
    StatusCode, body::to_bytes, header, post, serde_json,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};
use sqlx::{AssertSqlSafe, Column, PgConnection, PgPool, Row, TypeInfo};
use std::future::Future;
use std::pin::Pin;
use std::{collections::BTreeMap, sync::Arc};

/// Native mount requested for the executing owner read route.
pub const READ_EXECUTE_PATH: &str = "/api/v1/holdings/{holding_slug}/commerce/read-execute";

const BODY_LIMIT: usize = 64 * 1024;
const MAX_VALUES: usize = 64;

fn invalid() -> BusinessError {
    BusinessError::invalid(
        "COMMERCE_READ_INVALID",
        "Use one allow-listed native Commerce read kind with its exact binds.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COMMERCE_READ_UNAVAILABLE",
        "The native Commerce read service is unavailable.",
    )
}

fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "COMMERCE_READ_SESSION_REQUIRED",
        "Use a current Commerce work session.",
    )
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommerceReadActor {
    pub user_id: String,
    pub company_id: String,
    pub commerce_read: bool,
}

fn valid_actor_id(value: &str) -> bool {
    !value.is_empty() && value.chars().count() <= 200 && !value.chars().any(char::is_control)
}

impl CommerceReadActor {
    pub fn new(user_id: &str, company_id: &str, commerce_read: bool) -> Self {
        Self {
            user_id: user_id.to_owned(),
            company_id: company_id.to_owned(),
            commerce_read,
        }
    }
    pub fn validate(&self) -> Result<(), BusinessError> {
        if !valid_actor_id(&self.user_id) || !valid_actor_id(&self.company_id) {
            return Err(session_required());
        }
        if !self.commerce_read {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "PERMISSION_REQUIRED",
                "Your selected role does not grant this permission.",
            ));
        }
        Ok(())
    }
}

pub type CommerceReadActorFuture<'a> =
    Pin<Box<dyn Future<Output = Result<CommerceReadActor, BusinessError>> + Send + 'a>>;

pub trait CommerceReadSessionPort: Send + Sync {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        holding_slug: &'a str,
        headers: &'a HeaderMap,
    ) -> CommerceReadActorFuture<'a>;
}

#[derive(Clone, Copy, Debug, Default)]
pub struct DenyCommerceReadSession;

impl CommerceReadSessionPort for DenyCommerceReadSession {
    fn resolve<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        _headers: &'a HeaderMap,
    ) -> CommerceReadActorFuture<'a> {
        Box::pin(async { Err(session_required()) })
    }
}

fn valid_slug(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// Resolve one read kind through the allow-listed planners. Dynamic built /
/// engineering posting-entry kinds substitute the compiled artifact stamp in
/// Rust; purchase-boundary dynamic kinds go through `plan_commerce_dynamic`;
/// The `G4 / migrate.commerce.residual-read-port` dotted kinds
/// (`product.*`, `warehouse.*`, `warehouses.*`, `settings.*`) resolve through
/// the owner-local residual registry (`public::native_read` plans) with the
/// same positional binds, so that slice executes here instead of staying
/// plan-only. Write-registry kinds never resolve here.
pub fn resolve_read(kind: &str, values: &[Value]) -> Option<(String, Vec<Value>)> {
    if source_fragment(kind).is_some() {
        return None;
    }
    if kind == RD_POSTING_SETUP_PRODUCT_ENTRY_BUILT || kind == RD_SERVICE_PARTS_POSTING_ENTRY_BUILT
    {
        return plan_commerce_built(kind, values);
    }
    if kind == RD_POSTING_SETUP_PRODUCT_ENTRY_ENG || kind == RD_SERVICE_PARTS_POSTING_ENTRY_ENG {
        return plan_commerce_eng(kind, values);
    }
    if let Some(plan) = plan_commerce_dynamic(kind, values) {
        return Some(plan);
    }
    if let Some(statement) = read_statement(kind) {
        if statement.bind_count != values.len() {
            return None;
        }
        return Some((statement.sql.to_owned(), values.to_vec()));
    }
    let plan = crate::public::native_read::plan(kind)?;
    if plan.binds.len() != values.len() {
        return None;
    }
    Some((plan.sql.to_owned(), values.to_vec()))
}

pub fn scoped_by_id(kind: &str) -> bool {
    matches!(
        kind,
        RD_FULFILLMENT
            | RD_EXPENSE_RECEIPT_SOURCE_IMAGE
            | RD_POS_WAREHOUSE_BY_ID_ACTIVE
            | RD_ORDER_BY_SOURCE_ID
            | RD_FLOW_FULFILLMENT_PENDING
            | RD_FLOW_DEFINITIONS_READY
            | RD_FLOW_DEFINITIONS_STOCK_GL
            | RD_FULFILLMENT_ORDER_ID
            | RD_ATTACHMENT_WITNESS_ORDER
            | RD_ATTACHMENT_WITNESS_FULFILLMENT
            | RD_ATTACHMENT_WITNESS_RETURN
            | RD_ORDER_ATTACHMENT_PURCHASE
            | RD_POLICY_PURCHASE_ORDER
            | RD_POLICY_PURCHASE_ORDER_DESCRIPTOR
            | RD_POLICY_PURCHASE_RECEIPT
    )
}

fn company_positions_in_sql(sql: &str) -> Vec<usize> {
    let mut positions = Vec::new();
    let mut bind = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    let mut chars = sql.char_indices().peekable();
    while let Some((index, ch)) = chars.next() {
        if in_single {
            if ch == '\'' {
                if chars.peek().is_some_and(|(_, next)| *next == '\'') {
                    chars.next();
                } else {
                    in_single = false;
                }
            }
            continue;
        }
        if in_double {
            if ch == '"' {
                in_double = false;
            }
            continue;
        }
        match ch {
            '\'' => in_single = true,
            '"' => in_double = true,
            '?' => {
                let tail: String = sql[..index]
                    .chars()
                    .rev()
                    .take_while(|c| !matches!(c, '(' | ','))
                    .collect::<String>()
                    .chars()
                    .rev()
                    .filter(|c| !c.is_whitespace())
                    .collect();
                if tail.ends_with("company_id=")
                    || tail.ends_with("\"company_id\"=")
                    || tail.ends_with("'companyId'=")
                {
                    positions.push(bind);
                }
                bind += 1;
            }
            _ => {}
        }
    }
    positions
}

pub fn resolve_read_scoped(
    kind: &str,
    values: &[Value],
    actor_id: &str,
    company_id: &str,
) -> Option<(String, Vec<Value>)> {
    if kind == RD_EXPENSE_RECEIPT_SOURCE_IMAGE {
        let statement = read_statement(kind)?;
        if values.len() + 2 != statement.bind_count {
            return None;
        }
        let mut binds = values.to_vec();
        binds.push(Value::String(company_id.to_owned()));
        binds.push(Value::String(actor_id.to_owned()));
        return Some((statement.sql.to_owned(), binds));
    }
    if scoped_by_id(kind) {
        let statement = read_statement(kind)?;
        if values.len() + 1 == statement.bind_count {
            let mut binds = values.to_vec();
            binds.push(Value::String(company_id.to_owned()));
            return Some((statement.sql.to_owned(), binds));
        }
        if values.len() == statement.bind_count
            && values.last() == Some(&Value::String(company_id.to_owned()))
        {
            return Some((statement.sql.to_owned(), values.to_vec()));
        }
        return None;
    }
    if kind == RD_POSTING_SETUP_PRODUCT_ENTRY_BUILT
        || kind == RD_SERVICE_PARTS_POSTING_ENTRY_BUILT
        || kind == RD_POSTING_SETUP_PRODUCT_ENTRY_ENG
        || kind == RD_SERVICE_PARTS_POSTING_ENTRY_ENG
    {
        return None;
    }
    if plan_commerce_dynamic(kind, values).is_some() {
        let mut rewritten = values.to_vec();
        rewritten[0] = Value::String(company_id.to_owned());
        return plan_commerce_dynamic(kind, &rewritten);
    }
    if source_fragment(kind).is_some() {
        return None;
    }
    if let Some(statement) = read_statement(kind) {
        if statement.bind_count != values.len() {
            return None;
        }
        let positions = company_positions_in_sql(statement.sql);
        if positions.is_empty() {
            return None;
        }
        let mut binds = values.to_vec();
        for position in positions {
            binds[position] = Value::String(company_id.to_owned());
        }
        return Some((statement.sql.to_owned(), binds));
    }
    let plan = crate::public::native_read::plan(kind)?;
    if plan.binds.len() != values.len() {
        return None;
    }
    let positions: Vec<usize> = plan
        .binds
        .iter()
        .enumerate()
        .filter_map(|(index, field)| {
            matches!(field, crate::public::native_read::BindField::CompanyId).then_some(index)
        })
        .collect();
    if positions.is_empty() {
        return None;
    }
    let mut binds = values.to_vec();
    for position in positions {
        binds[position] = Value::String(company_id.to_owned());
    }
    Some((plan.sql.to_owned(), binds))
}

pub fn command_plan_executes(kind: &str, values: &[Value]) -> bool {
    if source_fragment(kind).is_some() {
        return false;
    }
    if crate::adapters::native_commerce_read_sql::write_statement(kind).is_some() {
        return false;
    }
    if let Some(statement) = read_statement(kind) {
        return statement.bind_count == values.len();
    }
    resolve_read(kind, values).is_some()
}

pub async fn run_on_pool(
    pool: &PgPool,
    kind: &str,
    values: &[Value],
) -> Result<Vec<Value>, BusinessError> {
    let (sql, binds) = resolve_read(kind, values).ok_or_else(invalid)?;
    let owned = sql_with_dollar_binds(&sql);
    let rows = bind_values(sqlx::query(AssertSqlSafe(owned.as_str())), &binds)
        .fetch_all(pool)
        .await
        .map_err(|_| unavailable())?;
    rows.iter().map(row_json).collect()
}

pub async fn run_on_pool_scoped(
    pool: &PgPool,
    kind: &str,
    values: &[Value],
    actor_id: &str,
    company_id: &str,
) -> Result<Vec<Value>, BusinessError> {
    let (sql, binds) =
        resolve_read_scoped(kind, values, actor_id, company_id).ok_or_else(invalid)?;
    let owned = sql_with_dollar_binds(&sql);
    let rows = bind_values(sqlx::query(AssertSqlSafe(owned.as_str())), &binds)
        .fetch_all(pool)
        .await
        .map_err(|_| unavailable())?;
    rows.iter().map(row_json).collect()
}

pub async fn run_lock_on_pool(
    pool: &PgPool,
    kind: &str,
    values: &[Value],
) -> Result<u64, BusinessError> {
    let sql = crate::adapters::native_commerce_lock_sql::lock_plan(kind)
        .ok_or_else(invalid)?;
    let binds = crate::adapters::native_commerce_lock_sql::lock_plan_bind_count(kind)
        .ok_or_else(invalid)?;
    if binds != values.len() {
        return Err(invalid());
    }
    let owned = sql_with_dollar_binds(sql);
    let mut transaction = pool.begin().await.map_err(|_| unavailable())?;
    let affected = bind_values(sqlx::query(AssertSqlSafe(owned.as_str())), values)
        .execute(&mut *transaction)
        .await
        .map_err(|_| unavailable())?
        .rows_affected();
    transaction.commit().await.map_err(|_| unavailable())?;
    Ok(affected)
}

/// Renumber `?` placeholders to `$n` outside single-quoted and double-quoted
/// literals (`''` escapes honoured), matching the CRM workspace precedent.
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

/// Bind one JSON value, mirroring the Marketing native-commit precedent.
/// Numbers keep i64 when integral (money/minor columns) and fall back to
/// f64; arrays of strings/ints bind as PostgreSQL arrays (the
/// `?::text` + JSON-text shapes in the registry receive text form via the
/// object/other fallback, exactly as the TypeScript driver serialised them).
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

/// Map one row to a JSON object by column type (CRM workspace precedent).
/// Unknown types decode as text; a decode failure fails the whole read
/// closed instead of silently nulling the cell.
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
/// Audited: the SQL text is the allow-listed owner constant with only its
/// `?` placeholders renumbered; values bind separately, never spliced.
/// `persistent(false)`: one kind reused with heterogeneous JSON binds must
/// not cache the first execution's parameter types (owner-write precedent
/// in `owner_write_postgres::bind_all`). The caller owns the renumbered
/// text for the query's lifetime.
fn bind_values<'q>(mut query: BoundQuery<'q>, values: &'q [Value]) -> BoundQuery<'q> {
    query = query.persistent(false);
    for value in values {
        query = bind(query, value);
    }
    query
}

/// Executing read on a caller-owned connection (composition unit).
pub struct PgCommerceRead<'c> {
    connection: &'c mut PgConnection,
    user_id: String,
    company_id: String,
}

impl<'c> PgCommerceRead<'c> {
    pub fn new(
        connection: &'c mut PgConnection,
        user_id: &str,
        company_id: &str,
    ) -> Result<Self, BusinessError> {
        if !valid_actor_id(user_id) || !valid_actor_id(company_id) {
            return Err(session_required());
        }
        Ok(Self {
            connection,
            user_id: user_id.to_owned(),
            company_id: company_id.to_owned(),
        })
    }

    /// Execute one allow-listed read and return every row as a JSON object.
    pub async fn run(&mut self, kind: &str, values: &[Value]) -> Result<Vec<Value>, BusinessError> {
        let (sql, binds) = resolve_read_scoped(kind, values, &self.user_id, &self.company_id)
            .ok_or_else(invalid)?;
        let owned = sql_with_dollar_binds(&sql);
        let rows = bind_values(sqlx::query(AssertSqlSafe(owned.as_str())), &binds)
            .fetch_all(&mut *self.connection)
            .await
            .map_err(|_| unavailable())?;
        rows.iter().map(row_json).collect()
    }

    /// Execute one allow-listed read and return its first row, if any.
    pub async fn run_first(
        &mut self,
        kind: &str,
        values: &[Value],
    ) -> Result<Option<Value>, BusinessError> {
        Ok(self.run(kind, values).await?.into_iter().next())
    }
}

/// Pool-backed reader for the HTTP route.
struct PgCommerceReadPool {
    pool: PgPool,
}

impl PgCommerceReadPool {
    fn new(pool: DatabasePool) -> Self {
        Self {
            pool: pool.raw().clone(),
        }
    }

    async fn run(
        &self,
        kind: &str,
        values: &[Value],
        actor_id: &str,
        company_id: &str,
    ) -> Result<Vec<Value>, BusinessError> {
        run_on_pool_scoped(&self.pool, kind, values, actor_id, company_id).await
    }
}

/// One registered Holding target for the executing read route. Host and
/// holding slug only (native_r3 precedent); binds carry the tenant scope
/// inside the allow-listed statement itself.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CommerceReadTarget {
    pub host: String,
    pub holding_slug: String,
}

struct CommerceReadState {
    readers: BTreeMap<(String, String), Arc<PgCommerceReadPool>>,
    session: Arc<dyn CommerceReadSessionPort>,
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

async fn read_execute(
    State(state): State<Arc<CommerceReadState>>,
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
            .get(&(host.to_owned(), slug.clone()))
            .ok_or_else(missing)?;
        let actor = state
            .session
            .resolve(host, &slug, &parts.headers)
            .await?;
        actor.validate()?;
        let bytes = to_bytes(body, BODY_LIMIT).await.map_err(|_| invalid())?;
        let value: Value = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        // No caller SQL: a `sql` member is rejected outright; only the
        // allow-listed kind and its positional values cross the wire.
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
        let rows = reader
            .run(kind, values, &actor.user_id, &actor.company_id)
            .await?;
        Ok(serde_json::json!({"data": {"results": rows}}))
    }
    .await;
    match result {
        Ok(value) => bounded(value),
        Err(error) => error_response(error),
    }
}

fn router_state(
    targets: Vec<(CommerceReadTarget, DatabasePool)>,
) -> Result<Arc<CommerceReadState>, BusinessError> {
    router_state_with_session(targets, Arc::new(DenyCommerceReadSession))
}

fn router_state_with_session(
    targets: Vec<(CommerceReadTarget, DatabasePool)>,
    session: Arc<dyn CommerceReadSessionPort>,
) -> Result<Arc<CommerceReadState>, BusinessError> {
    let mut readers = BTreeMap::new();
    for (target, pool) in targets {
        if target.host.is_empty()
            || !valid_slug(&target.holding_slug)
            || readers
                .insert(
                    (target.host.clone(), target.holding_slug.clone()),
                    Arc::new(PgCommerceReadPool::new(pool)),
                )
                .is_some()
        {
            return Err(invalid());
        }
    }
    if readers.is_empty() {
        return Err(invalid());
    }
    Ok(Arc::new(CommerceReadState { readers, session }))
}

/// Composition-facing constructor: one shared pool for all targets.
pub fn router(
    pool: DatabasePool,
    targets: Vec<CommerceReadTarget>,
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
    targets: Vec<(CommerceReadTarget, DatabasePool)>,
) -> Result<Router, BusinessError> {
    let state = router_state(targets)?;
    Ok(Router::new()
        .route(READ_EXECUTE_PATH, post(read_execute))
        .with_state(state))
}

pub fn router_for_holdings_with_session(
    targets: Vec<(CommerceReadTarget, DatabasePool)>,
    session: Arc<dyn CommerceReadSessionPort>,
) -> Result<Router, BusinessError> {
    let state = router_state_with_session(targets, session)?;
    Ok(Router::new()
        .route(READ_EXECUTE_PATH, post(read_execute))
        .with_state(state))
}

pub fn router_with_session(
    pool: DatabasePool,
    targets: Vec<CommerceReadTarget>,
    session: Arc<dyn CommerceReadSessionPort>,
) -> Result<Router, BusinessError> {
    router_for_holdings_with_session(
        targets
            .into_iter()
            .map(|target| (target, pool.clone()))
            .collect(),
        session,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_commerce_read_sql::{
        RD_GUARD_ATTACHMENT_PURCHASE_ORDER_VERSION, read_statement,
    };

    #[test]
    fn dollar_binds_renumber_outside_literals_only() {
        assert_eq!(
            sql_with_dollar_binds("SELECT '?' , \"?\" FROM t WHERE a=? AND b='it''s ?' AND c=?"),
            "SELECT '?' , \"?\" FROM t WHERE a=$1 AND b='it''s ?' AND c=$2"
        );
        assert_eq!(sql_with_dollar_binds("SELECT 1"), "SELECT 1");
    }

    #[test]
    fn resolve_read_enforces_exact_binds_and_fails_closed() {
        let statement = read_statement("commerce_rd_settings_by_company").expect("read kind");
        let values = vec![Value::String("company".into()); statement.bind_count];
        let (sql, binds) = resolve_read("commerce_rd_settings_by_company", &values).expect("plan");
        assert_eq!(sql, statement.sql);
        assert_eq!(binds, values);
        assert_eq!(
            sql_with_dollar_binds(&sql).matches('$').count(),
            values.len()
        );
        // Bind-count mismatch, unknown kind and write kinds fail closed.
        assert!(
            resolve_read(
                "commerce_rd_settings_by_company",
                &values[..values.len() - 1]
            )
            .is_none()
        );
        assert!(resolve_read("commerce_rd_unknown", &[]).is_none());
        assert!(resolve_read("commerce_write_attachment_order_version_step", &[]).is_none());
    }

    #[test]
    fn resolve_read_covers_dynamic_and_rejects_fragment_kinds() {
        assert!(
            resolve_read(
                "purchase.assertion-eval",
                &[
                    Value::String("company-1".into()),
                    Value::String("support.tickets".into()),
                    Value::String("history".into()),
                ]
            )
            .is_some()
        );
        assert!(resolve_read("commerce_rd_sales_settlement_lines", &[]).is_none());
        assert!(resolve_read("commerce_rd_billing_test_finance_schema", &[]).is_some());
    }

    #[test]
    fn resolve_read_executes_every_residual_port_kind() {
        use crate::public::native_read as residual;
        for entry in residual::PLANS {
            let values = vec![
                Value::String("company-1".into());
                entry.binds.len()
            ];
            let (sql, binds) = resolve_read(entry.kind, &values)
                .unwrap_or_else(|| panic!("{} must execute", entry.kind));
            assert_eq!(sql, entry.sql, "{}", entry.kind);
            assert_eq!(binds, values, "{}", entry.kind);
            assert_eq!(
                sql_with_dollar_binds(&sql).matches('$').count(),
                values.len(),
                "{}",
                entry.kind
            );
            // Exact bind count: one fewer must fail closed.
            if !values.is_empty() {
                assert!(
                    resolve_read(entry.kind, &values[..values.len() - 1]).is_none(),
                    "{} short binds",
                    entry.kind
                );
            }
        }
        assert!(resolve_read("product.bogus", &[]).is_none());
    }

    #[test]
    fn command_plan_executes_bound_reads_only() {
        use crate::public::native_read as residual;
        assert_eq!(residual::PLANS.len(), 17);
        let text = |count: usize| vec![Value::String("x".into()); count];
        assert!(command_plan_executes(
            "commerce_rd_settings_by_company",
            &text(1)
        ));
        assert!(!command_plan_executes(
            "commerce_rd_settings_by_company",
            &text(0)
        ));
        assert!(command_plan_executes(
            "commerce_rd_guard_warehouse_product_active",
            &text(3)
        ));
        assert!(command_plan_executes(
            "commerce_rd_billing_test_finance_schema",
            &text(0)
        ));
        assert!(!command_plan_executes(
            "commerce_rd_billing_test_finance_schema",
            &text(1)
        ));
        assert!(!command_plan_executes(
            "commerce_rd_sales_settlement_lines",
            &text(0)
        ));
        assert!(!command_plan_executes(
            "commerce_write_attachment_order_version_step",
            &text(3)
        ));
        assert!(!command_plan_executes("commerce_rd_unknown", &text(0)));
        assert!(command_plan_executes(
            "purchase.assertion-eval",
            &[
                Value::String("company-1".into()),
                Value::String("support.tickets".into()),
                Value::String("history".into()),
            ]
        ));
        assert!(!command_plan_executes(
            "purchase.assertion-eval",
            &text(2)
        ));
        for entry in residual::PLANS {
            assert!(
                command_plan_executes(entry.kind, &text(entry.binds.len())),
                "{}",
                entry.kind
            );
            if !entry.binds.is_empty() {
                assert!(
                    !command_plan_executes(entry.kind, &text(entry.binds.len() - 1)),
                    "{}",
                    entry.kind
                );
            }
        }
    }

    #[tokio::test]
    async fn run_on_pool_fails_closed_without_a_database() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .connect_lazy("postgres://127.0.0.1:1/erpx")
            .expect("lazy pool");
        let error = run_on_pool(
            &pool,
            "commerce_rd_settings_by_company",
            &[Value::String("company-1".into())],
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "COMMERCE_READ_UNAVAILABLE");
        let error = run_on_pool(&pool, "commerce_rd_unknown", &[])
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMMERCE_READ_INVALID");
        let error = run_lock_on_pool(&pool, "commerce_lock_unknown", &[])
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMMERCE_READ_INVALID");
        let error = run_lock_on_pool(
            &pool,
            "commerce_lock_orders_writer",
            &[Value::String("company-1".into())],
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "COMMERCE_READ_INVALID");
        let error = run_lock_on_pool(&pool, "commerce_lock_orders_writer", &[])
            .await
            .unwrap_err();
        assert_eq!(error.code, "COMMERCE_READ_UNAVAILABLE");
    }

    #[test]
    fn scoped_by_id_kinds_derive_company_bind_from_actor() {
        for kind in [
            RD_FULFILLMENT,
            RD_POS_WAREHOUSE_BY_ID_ACTIVE,
            RD_ORDER_BY_SOURCE_ID,
            RD_FLOW_FULFILLMENT_PENDING,
            RD_FLOW_DEFINITIONS_READY,
            RD_FLOW_DEFINITIONS_STOCK_GL,
            RD_FULFILLMENT_ORDER_ID,
        ] {
            let wire = vec![Value::String("subject-1".into())];
            let (sql, binds) =
                resolve_read_scoped(kind, &wire, "user-actor", "company-actor")
                    .expect("scoped plan");
            assert!(sql.contains("company"), "{kind}: {sql}");
            assert_eq!(binds.len(), 2, "{kind}");
            assert_eq!(binds[1], Value::String("company-actor".into()), "{kind}");
            assert!(
                resolve_read_scoped(kind, &[], "user-actor", "company-actor").is_none(),
                "{kind} short binds"
            );
            assert!(
                resolve_read_scoped(
                    kind,
                    &[
                        Value::String("subject-1".into()),
                        Value::String("company-caller".into()),
                    ],
                    "user-actor",
                    "company-actor",
                )
                .is_none(),
                "{kind} caller company bind must fail closed"
            );
            let (full_sql2, full_binds2) = resolve_read_scoped(
                kind,
                &[
                    Value::String("subject-1".into()),
                    Value::String("company-actor".into()),
                ],
                "user-actor",
                "company-actor",
            )
            .expect("matching caller company bind");
            assert_eq!(full_sql2, sql, "{kind}");
            assert_eq!(full_binds2, binds, "{kind}");
            assert!(resolve_read(kind, &wire).is_none(), "{kind} unscoped wire binds");
            let (full_sql, full_binds) = resolve_read(
                kind,
                &[
                    Value::String("subject-1".into()),
                    Value::String("company-actor".into()),
                ],
            )
            .expect("full plan");
            assert_eq!(sql, full_sql, "{kind}");
            assert_eq!(binds, full_binds, "{kind}");
        }
        let (sql, binds) = resolve_read_scoped(
            RD_EXPENSE_RECEIPT_SOURCE_IMAGE,
            &[Value::String("command-1".into())],
            "user-actor",
            "company-actor",
        )
        .expect("scoped plan");
        assert_eq!(
            binds,
            vec![
                Value::String("command-1".into()),
                Value::String("company-actor".into()),
                Value::String("user-actor".into()),
            ]
        );
        assert!(sql.contains("r.actor_id=?"));
        assert!(
            resolve_read_scoped(
                RD_EXPENSE_RECEIPT_SOURCE_IMAGE,
                &[
                    Value::String("command-1".into()),
                    Value::String("company-caller".into()),
                ],
                "user-actor",
                "company-actor",
            )
            .is_none()
        );
        let statement = read_statement("commerce_rd_settings_by_company").expect("read kind");
        let values = vec![Value::String("company-caller".into()); statement.bind_count];
        let (sql, binds) = resolve_read_scoped(
            "commerce_rd_settings_by_company",
            &values,
            "user-actor",
            "company-actor",
        )
        .expect("scoped plan");
        assert_eq!(sql, statement.sql);
        assert_eq!(binds, vec![Value::String("company-actor".into())]);
        let (_, binds) = resolve_read_scoped(
            "commerce_rd_product_active",
            &[
                Value::String("product-1".into()),
                Value::String("company-caller".into()),
            ],
            "user-actor",
            "company-actor",
        )
        .expect("scoped plan");
        assert_eq!(
            binds,
            vec![
                Value::String("product-1".into()),
                Value::String("company-actor".into()),
            ]
        );
        assert!(
            resolve_read_scoped(
                "commerce_rd_fulfillment_totals",
                &[Value::String("fulfillment-1".into())],
                "user-actor",
                "company-actor",
            )
            .is_none()
        );
        assert!(
            resolve_read_scoped("warehouse.identity", &[], "user-actor", "company-actor")
                .is_none()
        );
        let (_, binds) = resolve_read_scoped(
            "settings.by-company",
            &[Value::String("company-caller".into())],
            "user-actor",
            "company-actor",
        )
        .expect("scoped plan");
        assert_eq!(binds, vec![Value::String("company-actor".into())]);
        let (_, binds) = resolve_read_scoped(
            "purchase.assertion-eval",
            &[
                Value::String("company-caller".into()),
                Value::String("support.tickets".into()),
                Value::String("history".into()),
            ],
            "user-actor",
            "company-actor",
        )
        .expect("scoped plan");
        assert_eq!(binds, vec![Value::String("company-actor".into())]);
    }

    #[test]
    fn scoped_by_id_attachment_purchase_kinds_append_actor_company() {
        for kind in [
            RD_ORDER_ATTACHMENT_PURCHASE,
            RD_POLICY_PURCHASE_ORDER,
            RD_POLICY_PURCHASE_ORDER_DESCRIPTOR,
            RD_POLICY_PURCHASE_RECEIPT,
        ] {
            assert!(scoped_by_id(kind), "{kind}");
            let statement = read_statement(kind).expect("read kind");
            assert_eq!(statement.bind_count, 2, "{kind}");
            assert!(statement.sql.contains("company_id=?"), "{kind}");
            assert!(statement.sql.contains("'purchase'"), "{kind}");
            let wire = vec![Value::String("target-1".into())];
            let (sql, binds) =
                resolve_read_scoped(kind, &wire, "user-actor", "company-actor")
                    .expect("scoped plan");
            assert_eq!(sql, statement.sql, "{kind}");
            assert_eq!(
                binds,
                vec![
                    Value::String("target-1".into()),
                    Value::String("company-actor".into()),
                ],
                "{kind}"
            );
            assert!(
                resolve_read_scoped(kind, &[], "user-actor", "company-actor").is_none(),
                "{kind} short binds"
            );
            assert!(
                resolve_read_scoped(
                    kind,
                    &[
                        Value::String("target-1".into()),
                        Value::String("company-caller".into()),
                    ],
                    "user-actor",
                    "company-actor",
                )
                .is_none(),
                "{kind} caller company bind must fail closed"
            );
            let (full_sql, full_binds) = resolve_read_scoped(
                kind,
                &[
                    Value::String("target-1".into()),
                    Value::String("company-actor".into()),
                ],
                "user-actor",
                "company-actor",
            )
            .expect("matching caller company bind");
            assert_eq!(full_sql, sql, "{kind}");
            assert_eq!(full_binds, binds, "{kind}");
            assert!(resolve_read(kind, &wire).is_none(), "{kind} unscoped wire binds");
            let (raw_sql, raw_binds) = resolve_read(
                kind,
                &[
                    Value::String("target-1".into()),
                    Value::String("company-actor".into()),
                ],
            )
            .expect("full plan");
            assert_eq!(sql, raw_sql, "{kind}");
            assert_eq!(binds, raw_binds, "{kind}");
        }
        for (kind, predicate) in [
            (
                RD_ATTACHMENT_WITNESS_ORDER,
                "FROM commerce_orders commerce_file_target WHERE commerce_file_target.id=? AND commerce_file_target.company_id=?",
            ),
            (
                RD_ATTACHMENT_WITNESS_FULFILLMENT,
                "FROM commerce_fulfillments commerce_file_target WHERE commerce_file_target.id=? AND EXISTS(SELECT 1 FROM commerce_orders parent WHERE parent.id=commerce_file_target.order_id AND parent.company_id=?)",
            ),
            (
                RD_ATTACHMENT_WITNESS_RETURN,
                "FROM commerce_returns commerce_file_target WHERE commerce_file_target.id=? AND commerce_file_target.company_id=?",
            ),
        ] {
            assert!(scoped_by_id(kind), "{kind}");
            let statement = read_statement(kind).expect("read kind");
            assert_eq!(statement.bind_count, 2, "{kind}");
            assert!(
                statement.sql.contains(predicate),
                "{kind}: {}",
                statement.sql
            );
            if kind == RD_ATTACHMENT_WITNESS_FULFILLMENT {
                assert!(
                    !statement.sql.contains("commerce_file_target.company_id=?"),
                    "{kind}: {}",
                    statement.sql
                );
            }
            let wire = vec![Value::String("target-1".into())];
            let (sql, binds) =
                resolve_read_scoped(kind, &wire, "user-actor", "company-actor")
                    .expect("scoped plan");
            assert_eq!(sql, statement.sql, "{kind}");
            assert_eq!(
                binds,
                vec![
                    Value::String("target-1".into()),
                    Value::String("company-actor".into()),
                ],
                "{kind}"
            );
            assert!(
                resolve_read_scoped(kind, &[], "user-actor", "company-actor").is_none(),
                "{kind} short binds"
            );
            assert!(
                resolve_read_scoped(
                    kind,
                    &[
                        Value::String("target-1".into()),
                        Value::String("company-caller".into()),
                    ],
                    "user-actor",
                    "company-actor",
                )
                .is_none(),
                "{kind} caller company bind must fail closed"
            );
            let (full_sql, full_binds) = resolve_read_scoped(
                kind,
                &[
                    Value::String("target-1".into()),
                    Value::String("company-actor".into()),
                ],
                "user-actor",
                "company-actor",
            )
            .expect("matching caller company bind");
            assert_eq!(full_sql, sql, "{kind}");
            assert_eq!(full_binds, binds, "{kind}");
            assert!(resolve_read(kind, &wire).is_none(), "{kind} unscoped wire binds");
            let (raw_sql, raw_binds) = resolve_read(
                kind,
                &[
                    Value::String("target-1".into()),
                    Value::String("company-actor".into()),
                ],
            )
            .expect("full plan");
            assert_eq!(sql, raw_sql, "{kind}");
            assert_eq!(binds, raw_binds, "{kind}");
        }
        assert!(
            !scoped_by_id(RD_GUARD_ATTACHMENT_PURCHASE_ORDER_VERSION),
            "guard"
        );
        let guard =
            read_statement(RD_GUARD_ATTACHMENT_PURCHASE_ORDER_VERSION).expect("read kind");
        assert_eq!(guard.bind_count, 3);
        assert_eq!(
            guard.sql,
            "EXISTS(SELECT 1 FROM commerce_orders WHERE id=? AND company_id=? AND version=? AND kind='purchase')"
        );
        assert!(
            resolve_read_scoped(
                RD_GUARD_ATTACHMENT_PURCHASE_ORDER_VERSION,
                &[Value::String("target-1".into())],
                "user-actor",
                "company-actor",
            )
            .is_none(),
            "guard must not append company"
        );
        assert!(
            resolve_read_scoped(
                RD_GUARD_ATTACHMENT_PURCHASE_ORDER_VERSION,
                &[
                    Value::String("target-1".into()),
                    Value::String("3".into()),
                ],
                "user-actor",
                "company-actor",
            )
            .is_none(),
            "guard company bind is not last and must not append"
        );
    }

    #[test]
    fn read_actor_requires_validated_commerce_context() {
        assert!(CommerceReadActor::new("user-1", "company-1", true).validate().is_ok());
        let denied = CommerceReadActor::new("user-1", "company-1", false)
            .validate()
            .unwrap_err();
        assert_eq!(denied.kind, FailureKind::Forbidden);
        for actor in [
            CommerceReadActor::new("", "company-1", true),
            CommerceReadActor::new("user-1", "", true),
            CommerceReadActor::new("bad\nid", "company-1", true),
        ] {
            let error = actor.validate().unwrap_err();
            assert_eq!(error.kind, FailureKind::Unauthenticated);
            assert_eq!(error.code, "COMMERCE_READ_SESSION_REQUIRED");
        }
    }

    #[test]
    fn duplicate_host_headers_are_rejected() {
        let mut headers = HeaderMap::new();
        headers.append(header::HOST, HeaderValue::from_static("acme.example.com"));
        headers.append(header::HOST, HeaderValue::from_static("acme.example.com"));
        assert!(unique_header(&headers, header::HOST).is_err());
    }

    #[test]
    fn empty_targets_are_rejected() {
        assert!(router_state(Vec::new()).is_err());
    }
}
