use crate::adapters::native_quality_lock_sql::lock_plan;
use crate::adapters::native_quality_read_sql::{
    plan_statement, RD_RECORD_SOURCE_RELEVANT_INBOX, RD_RECORD_SOURCE_RELEVANT_RECORDS,
    RD_RECORD_SOURCE_RELEVANT_STAFF,
};
use crate::adapters::quality_http::{
    QualityHttpBackend, QualityHttpCommandRequest, QualityHttpFuture, QualityHttpPlanRequest,
    QualityHttpReadReply, QualityHttpReadRequest,
};
use crate::application::quality::{QualityActor, QualityCancellationReceipt};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, header};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection, PgRow};
use sqlx::{Arguments, Column, Connection, Row, TypeInfo};
use std::{future::Future, pin::Pin, sync::Arc};

pub const MAX_ROWS: usize = 500;
pub const MAX_TEXT: usize = 16 * 1024;
const MAX_SAFE: i64 = 9_007_199_254_740_991;

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "QUALITY_PLAN_EXECUTE_INVALID",
        "Use one executable planned Quality statement.",
    )
}
pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "QUALITY_PLAN_EXECUTE_UNAVAILABLE",
        "The Quality plan execution is unavailable.",
    )
}
pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "QUALITY_PLAN_EXECUTE_TRANSACTION_REQUIRED",
        "The Quality plan lock requires the caller's transaction.",
    )
}
fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}
fn convert(sql: &str) -> (String, usize) {
    let mut out = String::with_capacity(sql.len() + 16);
    let mut bind = 0usize;
    let mut chars = sql.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\'' | '"' => {
                out.push(character);
                while let Some(next) = chars.next() {
                    out.push(next);
                    if next == character {
                        if chars.peek() == Some(&character) {
                            out.push(chars.next().unwrap());
                            continue;
                        }
                        break;
                    }
                }
            }
            '?' => {
                bind += 1;
                out.push('$');
                out.push_str(&bind.to_string());
            }
            _ => out.push(character),
        }
    }
    (out, bind)
}
pub fn pg_sql(sql: &str) -> String {
    convert(sql).0
}
pub fn placeholder_count(sql: &str) -> usize {
    convert(sql).1
}
fn bounded(text: &str) -> Result<(), BusinessError> {
    if text.chars().count() > MAX_TEXT {
        return Err(invalid());
    }
    Ok(())
}
pub fn bind_values(values: &[Value]) -> Result<PgArguments, BusinessError> {
    let mut arguments = PgArguments::default();
    for value in values {
        match value {
            Value::Null => arguments.add(Option::<String>::None).map_err(|_| invalid())?,
            Value::Bool(flag) => arguments.add(*flag).map_err(|_| invalid())?,
            Value::Number(number) => {
                if let Some(int) = number.as_i64() {
                    arguments.add(int).map_err(|_| invalid())?;
                } else if let Some(unsigned) = number.as_u64() {
                    let int = i64::try_from(unsigned).map_err(|_| invalid())?;
                    arguments.add(int).map_err(|_| invalid())?;
                } else if let Some(float) = number.as_f64() {
                    arguments.add(float).map_err(|_| invalid())?;
                } else {
                    return Err(invalid());
                }
            }
            Value::String(text) => {
                bounded(text)?;
                arguments.add(text.clone()).map_err(|_| invalid())?;
            }
            Value::Array(items) => {
                if items.iter().all(|item| matches!(item, Value::String(_))) {
                    let mut texts = Vec::with_capacity(items.len());
                    for item in items {
                        let text = item.as_str().unwrap_or_default();
                        bounded(text)?;
                        texts.push(text.to_owned());
                    }
                    arguments.add(texts).map_err(|_| invalid())?;
                } else if let Some(ints) = items.iter().map(Value::as_i64).collect::<Option<Vec<_>>>() {
                    arguments.add(ints).map_err(|_| invalid())?;
                } else {
                    let text = value.to_string();
                    bounded(&text)?;
                    arguments.add(text).map_err(|_| invalid())?;
                }
            }
            Value::Object(_) => {
                let text = value.to_string();
                bounded(&text)?;
                arguments.add(text).map_err(|_| invalid())?;
            }
        }
    }
    Ok(arguments)
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedPlan {
    pub kind: String,
    pub sql: String,
    pub binds: Vec<Value>,
    pub guard: bool,
    pub lock: bool,
    pub write: bool,
    pub fragment: bool,
}
pub fn is_lock_sql(sql: &str) -> bool {
    sql.contains("FOR UPDATE")
        || sql.contains("FOR SHARE")
        || sql.contains("LOCK TABLE")
        || sql.contains("pg_advisory_xact_lock")
}
pub fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start().to_ascii_uppercase();
    head.starts_with("SELECT") || head.starts_with("WITH")
}
pub fn is_fragment(kind: &str) -> bool {
    matches!(
        kind,
        RD_RECORD_SOURCE_RELEVANT_INBOX
            | RD_RECORD_SOURCE_RELEVANT_RECORDS
            | RD_RECORD_SOURCE_RELEVANT_STAFF
    )
}
pub fn executes_read(kind: &str) -> bool {
    plan_statement(kind).is_some_and(|statement| !is_fragment(kind) && !statement.sql.trim_start().to_ascii_uppercase().starts_with("INSERT") && !statement.sql.trim_start().to_ascii_uppercase().starts_with("UPDATE") && !statement.sql.trim_start().to_ascii_uppercase().starts_with("DELETE"))
}
pub fn executes_guard(kind: &str) -> bool {
    plan_statement(kind).is_some_and(|statement| statement.sql.trim_start().starts_with("EXISTS(") && !is_fragment(kind))
}
pub fn executes_write(kind: &str) -> bool {
    plan_statement(kind).is_some_and(|statement| {
        let head = statement.sql.trim_start().to_ascii_uppercase();
        head.starts_with("INSERT") || head.starts_with("UPDATE") || head.starts_with("DELETE")
    })
}
pub fn executes_plan(kind: &str) -> bool {
    (executes_read(kind) || executes_guard(kind) || executes_write(kind)) && !is_fragment(kind)
}
pub fn executes_lock(kind: &str) -> bool {
    lock_plan(kind).is_some()
}
pub fn resolves(kind: &str) -> bool {
    executes_plan(kind) || executes_lock(kind)
}
fn resolved(kind: &str, sql: &str, binds: Vec<Value>, guard: bool, lock: bool, write: bool, fragment: bool) -> Result<ResolvedPlan, BusinessError> {
    if placeholder_count(sql) != binds.len() {
        return Err(invalid());
    }
    Ok(ResolvedPlan {
        kind: kind.to_owned(),
        sql: sql.to_owned(),
        binds,
        guard,
        lock,
        write,
        fragment,
    })
}
pub fn resolve_plan(kind: &str, values: &[Value]) -> Result<ResolvedPlan, BusinessError> {
    if kind.chars().count() > 120 {
        return Err(invalid());
    }
    if let Some(sql) = lock_plan(kind) {
        if !values.is_empty() {
            return Err(invalid());
        }
        return resolved(kind, sql, values.to_vec(), false, true, false, false);
    }
    let statement = plan_statement(kind).ok_or_else(invalid)?;
    if values.len() != statement.bind_count {
        return Err(invalid());
    }
    let head = statement.sql.trim_start().to_ascii_uppercase();
    let guard = statement.sql.trim_start().starts_with("EXISTS(");
    let write = head.starts_with("INSERT") || head.starts_with("UPDATE") || head.starts_with("DELETE");
    resolved(kind, statement.sql, values.to_vec(), guard, false, write, is_fragment(kind))
}
pub fn row_to_json(row: &PgRow) -> Result<Value, BusinessError> {
    let mut object = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name();
        let value = cell(row, column)?;
        object.insert(name.to_owned(), value);
    }
    Ok(Value::Object(object))
}
fn safe_int(value: i64) -> Result<Value, BusinessError> {
    if value.unsigned_abs() > MAX_SAFE as u64 {
        return Err(unavailable());
    }
    Ok(Value::from(value))
}
fn cell(row: &PgRow, column: &sqlx::postgres::PgColumn) -> Result<Value, BusinessError> {
    let name = column.name();
    match column.type_info().name() {
        "BOOL" => Ok(row.try_get::<Option<bool>, _>(name).map_err(|_| unavailable())?.map(Value::from).unwrap_or(Value::Null)),
        "INT2" => Ok(match row.try_get::<Option<i16>, _>(name).map_err(|_| unavailable())? {
            Some(value) => Value::from(i64::from(value)),
            None => Value::Null,
        }),
        "INT4" => Ok(match row.try_get::<Option<i32>, _>(name).map_err(|_| unavailable())? {
            Some(value) => Value::from(i64::from(value)),
            None => Value::Null,
        }),
        "INT8" => Ok(match row.try_get::<Option<i64>, _>(name).map_err(|_| unavailable())? {
            Some(value) => safe_int(value)?,
            None => Value::Null,
        }),
        "FLOAT4" | "FLOAT8" => {
            let raw = row.try_get::<Option<f64>, _>(name).map_err(|_| unavailable())?;
            match raw {
                None => Ok(Value::Null),
                Some(value) => serde_json::Number::from_f64(value).map(Value::Number).ok_or_else(unavailable),
            }
        }
        "JSON" | "JSONB" => Ok(row.try_get::<Option<Value>, _>(name).map_err(|_| unavailable())?.unwrap_or(Value::Null)),
        "DATE" => Ok(match row.try_get::<Option<sqlx::types::time::Date>, _>(name).map_err(|_| unavailable())? {
            Some(value) => Value::String(value.to_string()),
            None => Value::Null,
        }),
        "TIME" => Ok(match row.try_get::<Option<sqlx::types::time::Time>, _>(name).map_err(|_| unavailable())? {
            Some(value) => Value::String(value.to_string()),
            None => Value::Null,
        }),
        "TIMESTAMP" => Ok(match row.try_get::<Option<sqlx::types::time::PrimitiveDateTime>, _>(name).map_err(|_| unavailable())? {
            Some(value) => Value::String(value.to_string()),
            None => Value::Null,
        }),
        "TIMESTAMPTZ" => Ok(match row.try_get::<Option<sqlx::types::time::OffsetDateTime>, _>(name).map_err(|_| unavailable())? {
            Some(value) => Value::String(value.to_string()),
            None => Value::Null,
        }),
        "UUID" => Ok(match row.try_get::<Option<sqlx::types::Uuid>, _>(name).map_err(|_| unavailable())? {
            Some(value) => Value::String(value.to_string()),
            None => Value::Null,
        }),
        _ => {
            if let Ok(Some(text)) = row.try_get::<Option<String>, _>(name) {
                return Ok(Value::String(text));
            }
            if let Ok(None::<String>) = row.try_get::<Option<String>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(Some(int)) = row.try_get::<Option<i64>, _>(name) {
                return Ok(safe_int(int)?);
            }
            if let Ok(None::<i64>) = row.try_get::<Option<i64>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(Some(float)) = row.try_get::<Option<f64>, _>(name) {
                return Ok(serde_json::Number::from_f64(float).map(Value::Number).ok_or_else(unavailable)?);
            }
            if let Ok(value) = row.try_get::<Option<Value>, _>(name) {
                return Ok(value.unwrap_or(Value::Null));
            }
            Err(unavailable())
        }
    }
}
pub async fn execute_plan_statement(connection: &mut PgConnection, sql: &str, values: &[Value], guard: bool) -> Result<Value, BusinessError> {
    if is_lock_sql(sql) && !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    if placeholder_count(sql) != values.len() {
        return Err(invalid());
    }
    let arguments = bind_values(values)?;
    let converted = pg_sql(sql);
    let effective = if guard { format!("SELECT ({converted}) AS allowed") } else { converted };
    if guard || returns_rows(sql) {
        let rows = sqlx::query_with(sqlx::AssertSqlSafe(effective), arguments).fetch_all(&mut *connection).await.map_err(|_| unavailable())?;
        if rows.len() > MAX_ROWS {
            return Err(unavailable());
        }
        let rows = rows.iter().map(row_to_json).collect::<Result<Vec<_>, _>>()?;
        Ok(serde_json::json!({"rows": rows}))
    } else {
        let result = sqlx::query_with(sqlx::AssertSqlSafe(effective), arguments).execute(&mut *connection).await.map_err(|_| unavailable())?;
        Ok(serde_json::json!({"affected": result.rows_affected()}))
    }
}
pub async fn execute_plan(connection: &mut PgConnection, kind: &str, values: &[Value]) -> Result<Value, BusinessError> {
    let resolved = resolve_plan(kind, values)?;
    if resolved.fragment {
        return Err(invalid());
    }
    execute_plan_statement(connection, &resolved.sql, &resolved.binds, resolved.guard).await
}
pub async fn execute_read_plan_on(connection: &mut PgConnection, kind: &str, values: &[Value]) -> Result<Option<Vec<Value>>, BusinessError> {
    let resolved = resolve_plan(kind, values)?;
    if resolved.fragment || resolved.lock {
        return Ok(None);
    }
    if resolved.write {
        return Err(invalid());
    }
    let executed = execute_plan_statement(connection, &resolved.sql, &resolved.binds, resolved.guard).await?;
    if let Some(rows) = executed.get("rows").and_then(Value::as_array) {
        return Ok(Some(rows.clone()));
    }
    Ok(Some(vec![executed]))
}
pub async fn execute_lock_plan_on(connection: &mut PgConnection, kind: &str, values: &[Value]) -> Result<Option<()>, BusinessError> {
    let resolved = resolve_plan(kind, values)?;
    if !resolved.lock {
        return Err(invalid());
    }
    execute_plan_statement(connection, &resolved.sql, &resolved.binds, resolved.guard).await?;
    Ok(Some(()))
}
pub type QualityPlanActorFuture<'a> =
    Pin<Box<dyn Future<Output = Result<PlanExecutionContext, BusinessError>> + Send + 'a>>;

#[derive(Clone, Debug)]
pub struct PlanExecutionContext {
    pub actor: QualityActor,
    pub origin: String,
}

pub trait QualityPlanActorPort: Send + Sync {
    fn context<'a>(
        &'a self,
        headers: &'a HeaderMap,
        host: &'a str,
        holding_slug: &'a str,
    ) -> QualityPlanActorFuture<'a>;
}

pub struct FailClosedQualityPlanActorPort;

impl QualityPlanActorPort for FailClosedQualityPlanActorPort {
    fn context<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _host: &'a str,
        _holding_slug: &'a str,
    ) -> QualityPlanActorFuture<'a> {
        Box::pin(async { Err(unavailable()) })
    }
}

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "QUALITY_PLAN_FORBIDDEN",
        "Use an authorized Quality assignment.",
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Tenant {
    Company,
    Branch,
    User,
}

fn placeholders(sql: &str) -> Vec<usize> {
    let mut positions = Vec::new();
    let mut quote: Option<char> = None;
    let mut chars = sql.char_indices().peekable();
    while let Some((index, character)) = chars.next() {
        match quote {
            Some(current) => {
                if character == current {
                    if chars.peek().map(|(_, next)| *next) == Some(current) {
                        chars.next();
                    } else {
                        quote = None;
                    }
                }
            }
            None if character == '\'' || character == '"' => quote = Some(character),
            None if character == '?' => positions.push(index),
            None => {}
        }
    }
    positions
}

fn tenant_binds(sql: &str) -> Vec<(usize, Tenant, bool)> {
    let positions = placeholders(sql);
    let mut binds = Vec::new();
    for (index, position) in positions.iter().enumerate() {
        let before: String = sql[..*position]
            .to_ascii_lowercase()
            .chars()
            .filter(|character| !character.is_whitespace())
            .collect();
        let mut after = sql[position + 1..].trim_start();
        if let Some(rest) = after.strip_prefix("::") {
            let cast_end = rest
                .find(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
                .unwrap_or(rest.len());
            after = rest[cast_end..].trim_start();
        }
        let mut alias = after.split(|character: char| {
            !(character.is_ascii_alphanumeric() || character == '_')
        });
        let alias_name = alias.next().unwrap_or_default().to_ascii_lowercase();
        let guard = alias_name == "is"
            && after[alias_name.len()..]
                .trim_start()
                .to_ascii_lowercase()
                .starts_with("null");
        let classified = match alias_name.as_str() {
            "company_id" => Some(Tenant::Company),
            "branch_id" => Some(Tenant::Branch),
            "user_id" => Some(Tenant::User),
            "department_id" => None,
            _ if before.ends_with("company_id=") => Some(Tenant::Company),
            _ if before.ends_with("branch_id=") => Some(Tenant::Branch),
            _ if before.ends_with("user_id=")
                || before.ends_with("created_by=")
                || before.ends_with("last_inspector=")
                || before.ends_with("user_id,") =>
            {
                Some(Tenant::User)
            }
            _ if guard => {
                let end = positions.get(index + 1).copied().unwrap_or(sql.len());
                let segment = sql[position + 1..end.min(position + 513)].to_ascii_lowercase();
                if segment.contains("branch_id=") {
                    Some(Tenant::Branch)
                } else if segment.contains("department_id=") {
                    None
                } else if segment.contains("created_by")
                    || segment.contains("user_id=")
                    || segment.contains("user_id,")
                {
                    Some(Tenant::User)
                } else if segment.contains("company_id=") {
                    Some(Tenant::Company)
                } else {
                    None
                }
            }
            _ => None,
        };
        if let Some(tenant) = classified {
            binds.push((index, tenant, guard));
        }
    }
    binds
}

fn validate_binds(
    context: &PlanExecutionContext,
    resolved: &ResolvedPlan,
) -> Result<(), BusinessError> {
    for (index, tenant, guard) in tenant_binds(&resolved.sql) {
        let value = &resolved.binds[index];
        match tenant {
            Tenant::Company => {
                if value.as_str() != Some(context.actor.company_id.as_str()) {
                    return Err(forbidden());
                }
            }
            Tenant::Branch => {
                let actor_branch = context.actor.branch_id.as_ref().map(|branch| branch.as_str());
                let allowed = match (value.as_str(), actor_branch) {
                    (Some(bind), Some(actor)) => bind == actor,
                    (None, None) => value.is_null(),
                    _ => false,
                };
                if !allowed {
                    return Err(forbidden());
                }
            }
            Tenant::User => {
                if value.is_null() && guard {
                    continue;
                }
                if value.as_str() != Some(context.actor.user_id.as_str()) {
                    return Err(forbidden());
                }
            }
        }
    }
    Ok(())
}

fn validate_rows(context: &PlanExecutionContext, rows: &[Value]) -> Result<(), BusinessError> {
    for row in rows {
        if let Some(company) = row.get("company_id").and_then(Value::as_str)
            && company != context.actor.company_id.as_str()
        {
            return Err(forbidden());
        }
    }
    Ok(())
}

pub fn validate_context(
    context: &PlanExecutionContext,
    headers: Option<&HeaderMap>,
) -> Result<(), BusinessError> {
    if context.origin.is_empty()
        || context.actor.department_id.is_some()
        || !context.actor.has("quality.read")
    {
        return Err(forbidden());
    }
    if let Some(headers) = headers {
        let mut values = headers.get_all(header::ORIGIN).iter();
        let first = values.next();
        if values.next().is_some() {
            return Err(invalid());
        }
        if let Some(value) = first {
            let origin = value.to_str().map_err(|_| invalid())?;
            if origin != context.origin {
                return Err(forbidden());
            }
        }
    }
    Ok(())
}

pub struct PgQualityPlanExecutor {
    pool: DatabasePool,
    actor: Arc<dyn QualityPlanActorPort>,
}
impl PgQualityPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool,
            actor: Arc::new(FailClosedQualityPlanActorPort),
        }
    }
    pub fn with_actor_port(pool: DatabasePool, actor: Arc<dyn QualityPlanActorPort>) -> Self {
        Self { pool, actor }
    }
    pub fn resolves(kind: &str) -> bool {
        resolves(kind)
    }
    pub async fn read_plan(
        &self,
        context: &PlanExecutionContext,
        kind: &str,
        values: &[Value],
    ) -> Result<Option<Vec<Value>>, BusinessError> {
        validate_context(context, None)?;
        let resolved = resolve_plan(kind, values)?;
        if resolved.fragment || resolved.lock || resolved.write {
            return Err(invalid());
        }
        validate_binds(context, &resolved)?;
        let unit = PgUnitOfWork::new(self.pool.clone());
        let rows = unit
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let resolved = resolved.clone();
                Box::pin(async move {
                    execute_read_plan_on(connection, &resolved.kind, &resolved.binds)
                        .await
                        .map(|rows| rows.unwrap_or_default())
                        .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(persistence)?;
        validate_rows(context, &rows)?;
        Ok(Some(rows))
    }
    pub async fn lock_plan(
        &self,
        context: &PlanExecutionContext,
        kind: &str,
        values: &[Value],
    ) -> Result<Option<()>, BusinessError> {
        validate_context(context, None)?;
        let resolved = resolve_plan(kind, values)?;
        if !resolved.lock {
            return Err(invalid());
        }
        validate_binds(context, &resolved)?;
        let unit = PgUnitOfWork::new(self.pool.clone());
        unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
            let resolved = resolved.clone();
            Box::pin(async move {
                execute_lock_plan_on(connection, &resolved.kind, &resolved.binds)
                    .await
                    .map(|executed| executed.unwrap_or_default())
                    .map_err(PgTransactionError::Business)
            })
        })
        .await
        .map(Some)
        .map_err(persistence)
    }
}
impl QualityHttpBackend for PgQualityPlanExecutor {
    fn read<'a>(&'a self, _request: QualityHttpReadRequest<'a>) -> QualityHttpFuture<'a, QualityHttpReadReply> {
        Box::pin(async { Err(unavailable()) })
    }
    fn cancel<'a>(&'a self, _request: QualityHttpCommandRequest<'a>) -> QualityHttpFuture<'a, QualityCancellationReceipt> {
        Box::pin(async { Err(unavailable()) })
    }
    fn execute_read_plan<'a>(&'a self, request: QualityHttpPlanRequest<'a>) -> QualityHttpFuture<'a, Option<Vec<Value>>> {
        Box::pin(async move {
            let context = self
                .actor
                .context(request.headers, request.host, request.holding_slug)
                .await?;
            validate_context(&context, Some(request.headers))?;
            self.read_plan(&context, request.kind, request.values).await
        })
    }
    fn execute_lock_plan<'a>(&'a self, request: QualityHttpPlanRequest<'a>) -> QualityHttpFuture<'a, Option<()>> {
        Box::pin(async move {
            let context = self
                .actor
                .context(request.headers, request.host, request.holding_slug)
                .await?;
            validate_context(&context, Some(request.headers))?;
            self.lock_plan(&context, request.kind, request.values).await
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_quality_lock_sql::lock_plans;
    use crate::adapters::native_quality_read_sql::*;
    use erpx_platform_shared_server::public::{CompanyId, RecordId, UserId};
    use serde_json::json;

    fn test_context(permissions: &[&str], department: bool) -> PlanExecutionContext {
        PlanExecutionContext {
            actor: QualityActor {
                user_id: UserId::new("user-1").unwrap(),
                company_id: CompanyId::new("company").unwrap(),
                branch_id: Some(RecordId::new("branch").unwrap()),
                department_id: department.then(|| RecordId::new("dept").unwrap()),
                permissions: permissions.iter().map(|value| value.to_string()).collect(),
            },
            origin: "https://acme.example.test".into(),
        }
    }
    fn dummies(count: usize) -> Vec<Value> {
        (0..count).map(|index| json!(index)).collect()
    }
    const PLAN_KINDS: &[&str] = &[
        RD_ATTACH_SPEC_CAS,
        RD_ATTACHMENT_DESCRIPTOR,
        RD_LEGACY_ATTACHMENT_SCOPE,
        RD_ATTACHMENT_SPEC_SCOPE,
        RD_HOLD_SOURCE,
        RD_HOLD_SOURCE_ROOT,
        RD_CURRENT_SCOPE,
        RD_PRODUCT_ENTRY_SOURCE,
        RD_ALERTS,
        RD_ATTACHMENT_PURCHASE_HOLD_SOURCE,
        RD_ATTACHMENT_PURCHASE_SPEC_SOURCE,
        RD_PURCHASE_SOURCE_ROWS,
        RD_ATTACHMENT_IMAGE_HOLD,
        RD_ATTACHMENT_IMAGE_SPEC,
        RD_HOLD_EVIDENCE_PARENT,
        RD_INSPECTION_EVIDENCE,
        RD_MANUFACTURING_OBLIGATIONS,
        RD_EXEC_METRIC_QUALITY_HOLDS_DEFAULT,
        RD_EXEC_METRIC_QUALITY_HOLDS_MONTH,
        RD_EXEC_METRIC_QUALITY_HOLDS_BRANCH,
        RD_EXEC_METRIC_QUALITY_RELEASES_MONTH,
        RD_EXEC_METRIC_QUALITY_RELEASES_STATUS,
        RD_EXEC_METRIC_QUALITY_RELEASES_BRANCH,
        RD_EXEC_METRIC_QUALITY_RELEASES_RELEASED,
        RD_EXEC_METRIC_INSPECTION_PASS_RATE_DEFAULT,
        RD_EXEC_METRIC_INSPECTION_PASS_RATE_MONTH,
        RD_EXEC_METRIC_INSPECTION_PASS_RATE_BRANCH,
        RD_EXEC_EVIDENCE_QUALITY_HOLDS_DEFAULT,
        RD_EXEC_EVIDENCE_QUALITY_HOLDS_CURSOR,
        RD_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY,
        RD_EXEC_EVIDENCE_QUALITY_HOLDS_QUERY_CURSOR,
        RD_EXEC_EVIDENCE_QUALITY_RELEASES_DEFAULT,
        RD_EXEC_EVIDENCE_QUALITY_RELEASES_CURSOR,
        RD_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY,
        RD_EXEC_EVIDENCE_QUALITY_RELEASES_QUERY_CURSOR,
        RD_CALENDAR_QUALITY_FACTS_OPEN,
        RD_CALENDAR_QUALITY_FACTS_ENFORCED,
        RD_SUPPLY_PACKAGE_OBLIGATIONS,
        RD_ATTACHMENT_READ_CURRENT_SCOPE_PLAIN,
        RD_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY,
        RD_ATTACHMENT_READ_CURRENT_SCOPE_HRSEAT,
        RD_ATTACHMENT_READ_CURRENT_SCOPE_AUTHORITY_HRSEAT,
        RD_ATTACHMENT_SPEC_VERSION_STEP,
        RD_ATTACHMENT_PURCHASE_GUARD_HOLD_INSPECT,
        RD_ATTACHMENT_PURCHASE_GUARD_HOLD_RELEASE,
        RD_ATTACHMENT_PURCHASE_GUARD_HOLD_HOLD,
        RD_ATTACHMENT_PURCHASE_GUARD_SPEC_RELEASE,
        RD_RECORD_SOURCE_VISIBLE_STAFF,
        RD_RECORD_SOURCE_VISIBLE_INBOX,
        RD_RECORD_SOURCE_VISIBLE_RECORDS,
        RD_RECORD_SOURCE_RELEVANT_RECORDS,
        RD_RECORD_SOURCE_RELEVANT_STAFF,
        RD_RECORD_SOURCE_RELEVANT_INBOX,
        RD_CUSTOMER_RETURN_ACTIVE_SPEC,
        RD_CUSTOMER_RETURN_HOLD_SPEC_GUARD,
        RD_CUSTOMER_RETURN_HOLD_INSERT,
        RD_CUSTOMER_RETURN_HOLD_NOTIFICATION,
    ];
    #[test]
    fn pg_sql_numbers_placeholders_outside_literals() {
        assert_eq!(pg_sql("SELECT '?' , ?::text, \"a?b\", (?,?)"), "SELECT '?' , $1::text, \"a?b\", ($2,$3)");
        assert_eq!(pg_sql("SELECT 'it''s ?', ?"), "SELECT 'it''s ?', $1");
        assert_eq!(pg_sql("LOCK TABLE t"), "LOCK TABLE t");
        assert_eq!(placeholder_count("SELECT ? , ?"), 2);
    }
    #[test]
    fn bind_values_counts_text_in_unicode_scalars() {
        assert!(bind_values(&[json!("\u{1f600}".repeat(MAX_TEXT))]).is_ok());
        assert!(bind_values(&[json!("\u{00e9}".repeat(MAX_TEXT))]).is_ok());
        assert!(bind_values(&[json!("\u{00e9}".repeat(MAX_TEXT + 1))]).is_err());
        assert!(bind_values(&[json!(vec!["\u{1f600}".repeat(MAX_TEXT)])]).is_ok());
        assert!(bind_values(&[json!(vec!["\u{00e9}".repeat(MAX_TEXT + 1)])]).is_err());
        assert!(bind_values(&[json!(vec![1, 2]), json!(true), Value::Null]).is_ok());
        assert!(bind_values(&[json!({"k": "\u{00e9}".repeat(MAX_TEXT)})]).is_err());
        assert_eq!(bind_values(&[json!("\u{00e9}".repeat(MAX_TEXT + 1))]).unwrap_err().code, "QUALITY_PLAN_EXECUTE_INVALID");
        assert!(bind_values(&[Value::Number(serde_json::Number::from(u64::MAX))]).is_err());
        assert!(bind_values(&[json!(i64::MAX)]).is_ok());
    }
    #[test]
    fn resolve_classifies_reads_guards_writes_locks_and_fragments() {
        let read = resolve_plan(RD_LEGACY_ATTACHMENT_SCOPE, &dummies(1)).unwrap();
        assert!(!read.guard && !read.lock && !read.write && !read.fragment);
        let guard = resolve_plan(RD_ATTACH_SPEC_CAS, &dummies(3)).unwrap();
        assert!(guard.guard && !guard.lock && !guard.write);
        let step = resolve_plan(RD_ATTACHMENT_SPEC_VERSION_STEP, &dummies(3)).unwrap();
        assert!(step.write && !step.guard && !step.lock);
        assert!(step.sql.starts_with("UPDATE inventory_quality_specs"));
        let insert = resolve_plan(RD_CUSTOMER_RETURN_HOLD_INSERT, &dummies(16)).unwrap();
        assert!(insert.write);
        for kind in [RD_RECORD_SOURCE_RELEVANT_RECORDS, RD_RECORD_SOURCE_RELEVANT_STAFF, RD_RECORD_SOURCE_RELEVANT_INBOX] {
            let fragment = resolve_plan(kind, &[]).unwrap();
            assert!(fragment.fragment, "{kind}");
            assert!(!executes_plan(kind), "{kind}");
            assert!(!resolves(kind), "{kind}");
            assert!(!PgQualityPlanExecutor::resolves(kind), "{kind}");
        }
        let lock = resolve_plan("quality_lock_supply_obligations", &[]).unwrap();
        assert!(lock.lock && lock.sql.starts_with("LOCK TABLE "));
        assert!(executes_lock("quality_lock_supply_obligations"));
        assert!(executes_guard(RD_ATTACH_SPEC_CAS));
        assert!(executes_write(RD_ATTACHMENT_SPEC_VERSION_STEP));
        assert!(executes_read(RD_LEGACY_ATTACHMENT_SCOPE));
    }
    #[test]
    fn resolve_rejects_forged_kinds_and_wrong_arity() {
        for kind in ["", "bogus", "SELECT * FROM inventory_quality_holds", "quality_rd_not_registered", "quality_rd_exec_metric_quality_holds_missing"] {
            assert_eq!(resolve_plan(kind, &dummies(2)).unwrap_err().code, "QUALITY_PLAN_EXECUTE_INVALID", "{kind}");
            assert!(!resolves(kind), "{kind}");
        }
        assert!(resolve_plan(RD_LEGACY_ATTACHMENT_SCOPE, &[]).is_err());
        assert!(resolve_plan(RD_LEGACY_ATTACHMENT_SCOPE, &dummies(2)).is_err());
        assert!(resolve_plan("quality_lock_supply_obligations", &dummies(1)).is_err());
        assert!(resolve_plan(RD_RECORD_SOURCE_RELEVANT_STAFF, &dummies(1)).is_err());
        assert!(resolve_plan(&"é".repeat(121), &[]).is_err());
        assert!(resolve_plan(&"é".repeat(120), &[]).is_err());
    }
    #[test]
    fn every_registered_kind_resolves_with_exact_arity() {
        assert_eq!(PLAN_KINDS.len(), 57);
        for kind in PLAN_KINDS {
            let statement = plan_statement(kind).unwrap_or_else(|| panic!("{kind}"));
            assert_eq!(placeholder_count(statement.sql), statement.bind_count, "{kind}");
            let resolved = resolve_plan(kind, &dummies(statement.bind_count)).unwrap_or_else(|_| panic!("{kind}"));
            assert_eq!(resolved.sql, statement.sql, "{kind}");
            assert_eq!(resolved.binds.len(), statement.bind_count, "{kind}");
            if resolved.fragment {
                assert!(is_fragment(kind), "{kind}");
                assert!(!resolves(kind), "{kind}");
            } else {
                assert!(resolves(kind), "{kind}");
                assert!(PgQualityPlanExecutor::resolves(kind), "{kind}");
            }
        }
        assert_eq!(lock_plans().len(), 8);
        for kind in lock_plans().keys() {
            let resolved = resolve_plan(kind, &[]).unwrap_or_else(|_| panic!("{kind}"));
            assert!(resolved.lock, "{kind}");
            assert_eq!(resolved.sql, lock_plan(kind).unwrap(), "{kind}");
            assert!(resolves(kind), "{kind}");
        }
    }
    #[test]
    fn lock_and_row_classification_separates_effects() {
        let lock = resolve_plan("quality_lock_supply_obligations", &[]).unwrap();
        assert!(is_lock_sql(&lock.sql) && !returns_rows(&lock.sql));
        let read = resolve_plan(RD_LEGACY_ATTACHMENT_SCOPE, &dummies(1)).unwrap();
        assert!(!is_lock_sql(&read.sql) && returns_rows(&read.sql));
        let guard = resolve_plan(RD_ATTACH_SPEC_CAS, &dummies(3)).unwrap();
        assert!(!returns_rows(&guard.sql));
        let write = resolve_plan(RD_ATTACHMENT_SPEC_VERSION_STEP, &dummies(3)).unwrap();
        assert!(!returns_rows(&write.sql) && !is_lock_sql(&write.sql));
    }
    #[test]
    fn context_requires_read_permission_no_department_and_matching_origin() {
        let valid = test_context(&["quality.read"], false);
        assert!(validate_context(&valid, None).is_ok());
        assert_eq!(
            validate_context(&test_context(&[], false), None).unwrap_err().code,
            "QUALITY_PLAN_FORBIDDEN"
        );
        assert_eq!(
            validate_context(&test_context(&["quality.read"], true), None)
                .unwrap_err()
                .code,
            "QUALITY_PLAN_FORBIDDEN"
        );
        let mut headers = HeaderMap::new();
        headers.insert(
            header::ORIGIN,
            "https://acme.example.test".parse().unwrap(),
        );
        assert!(validate_context(&valid, Some(&headers)).is_ok());
        headers.append(header::ORIGIN, "https://evil.example".parse().unwrap());
        assert_eq!(
            validate_context(&valid, Some(&headers)).unwrap_err().code,
            "QUALITY_PLAN_EXECUTE_INVALID"
        );
        let mut mismatch = HeaderMap::new();
        mismatch.insert(header::ORIGIN, "https://evil.example".parse().unwrap());
        assert_eq!(
            validate_context(&valid, Some(&mismatch)).unwrap_err().code,
            "QUALITY_PLAN_FORBIDDEN"
        );
        let mut empty_origin = test_context(&["quality.read"], false);
        empty_origin.origin.clear();
        assert_eq!(
            validate_context(&empty_origin, None).unwrap_err().code,
            "QUALITY_PLAN_FORBIDDEN"
        );
    }
    #[test]
    fn tenant_binds_derive_from_registry_statements() {
        assert_eq!(
            tenant_binds(plan_statement(RD_ATTACH_SPEC_CAS).unwrap().sql),
            vec![(1, Tenant::Company, false)]
        );
        assert_eq!(
            tenant_binds(plan_statement(RD_CURRENT_SCOPE).unwrap().sql),
            vec![
                (1, Tenant::User, false),
                (3, Tenant::Company, false),
                (4, Tenant::Branch, false)
            ]
        );
        assert_eq!(
            tenant_binds(plan_statement(RD_HOLD_SOURCE).unwrap().sql),
            vec![
                (1, Tenant::Company, false),
                (2, Tenant::Branch, true),
                (3, Tenant::Branch, false)
            ]
        );
        assert_eq!(
            tenant_binds(plan_statement(RD_ALERTS).unwrap().sql),
            vec![
                (0, Tenant::User, false),
                (1, Tenant::Company, false),
                (2, Tenant::Branch, true),
                (3, Tenant::Branch, false)
            ]
        );
        assert!(tenant_binds(plan_statement(RD_LEGACY_ATTACHMENT_SCOPE).unwrap().sql).is_empty());
        assert!(tenant_binds(plan_statement(RD_PURCHASE_SOURCE_ROWS).unwrap().sql).is_empty());
    }
    #[test]
    fn tenant_binds_reject_foreign_company_branch_and_user() {
        let context = test_context(&["quality.read"], false);
        let resolved = resolve_plan(RD_ATTACH_SPEC_CAS, &[json!("spec"), json!("company"), json!(2)]).unwrap();
        assert!(validate_binds(&context, &resolved).is_ok());
        let foreign = resolve_plan(RD_ATTACH_SPEC_CAS, &[json!("spec"), json!("company-other"), json!(2)]).unwrap();
        assert_eq!(
            validate_binds(&context, &foreign).unwrap_err().code,
            "QUALITY_PLAN_FORBIDDEN"
        );
        let null_branch = resolve_plan(
            RD_ALERTS,
            &[json!("user-1"), json!("company"), Value::Null, Value::Null],
        )
        .unwrap();
        assert_eq!(
            validate_binds(&context, &null_branch).unwrap_err().code,
            "QUALITY_PLAN_FORBIDDEN"
        );
        let own_alerts = resolve_plan(
            RD_ALERTS,
            &[json!("user-1"), json!("company"), json!("branch"), json!("branch")],
        )
        .unwrap();
        assert!(validate_binds(&context, &own_alerts).is_ok());
        let foreign_user = resolve_plan(
            RD_ALERTS,
            &[json!("user-2"), json!("company"), json!("branch"), json!("branch")],
        )
        .unwrap();
        assert_eq!(
            validate_binds(&context, &foreign_user).unwrap_err().code,
            "QUALITY_PLAN_FORBIDDEN"
        );
        let legacy = resolve_plan(RD_LEGACY_ATTACHMENT_SCOPE, &[json!("hold-1")]).unwrap();
        assert!(validate_binds(&context, &legacy).is_ok());
        let mut holding = test_context(&["quality.read"], false);
        holding.actor.branch_id = None;
        let holding_alerts = resolve_plan(
            RD_ALERTS,
            &[json!("user-1"), json!("company"), Value::Null, Value::Null],
        )
        .unwrap();
        assert!(validate_binds(&holding, &holding_alerts).is_ok());
        let named_branch = resolve_plan(
            RD_ALERTS,
            &[json!("user-1"), json!("company"), json!("branch"), json!("branch")],
        )
        .unwrap();
        assert_eq!(
            validate_binds(&holding, &named_branch).unwrap_err().code,
            "QUALITY_PLAN_FORBIDDEN"
        );
    }
    #[test]
    fn returned_rows_from_an_unscoped_kind_must_stay_in_actor_company() {
        let context = test_context(&["quality.read"], false);
        assert!(validate_rows(&context, &[json!({"company_id": "company"})]).is_ok());
        assert!(validate_rows(&context, &[json!({"allowed": true})]).is_ok());
        assert_eq!(
            validate_rows(&context, &[json!({"company_id": "company-other"})])
                .unwrap_err()
                .code,
            "QUALITY_PLAN_FORBIDDEN"
        );
    }
}
