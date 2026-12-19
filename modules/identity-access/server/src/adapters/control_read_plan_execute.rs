use crate::adapters::control_read_plan::{ControlReadPlan, plan};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection, PgRow};
use sqlx::{Arguments, Column, Row, TypeInfo};
use std::{future::Future, pin::Pin};

pub const MAX_ROWS: usize = 5000;
pub const MAX_TEXT: usize = 16 * 1024;

pub type ControlReadExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<Value>, BusinessError>> + Send + 'a>>;

pub struct ControlReadExecuteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub actor: &'a str,
    pub kind: &'a str,
    pub values: &'a [Value],
}

pub trait ControlReadExecutePort: Send + Sync {
    fn execute_read<'a>(
        &'a self,
        request: ControlReadExecuteRequest<'a>,
    ) -> ControlReadExecuteFuture<'a>;
}

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "IDENTITY_CONTROL_READ_EXECUTE_INVALID",
        "Use one executable native Control read plan.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "IDENTITY_CONTROL_READ_EXECUTE_UNAVAILABLE",
        "The native Identity Control read execution is unavailable.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn convert(sql: &str) -> (String, usize) {
    let mut existing = 0usize;
    let mut chars = sql.chars().peekable();
    while let Some(character) = chars.next() {
        match character {
            '\'' | '"' => {
                while let Some(next) = chars.next() {
                    if next == character {
                        if chars.peek() == Some(&character) {
                            chars.next();
                            continue;
                        }
                        break;
                    }
                }
            }
            '$' => {
                let mut digits = String::new();
                while let Some(next) = chars.peek() {
                    if next.is_ascii_digit() {
                        digits.push(chars.next().unwrap());
                    } else {
                        break;
                    }
                }
                if let Ok(value) = digits.parse::<usize>() {
                    existing = existing.max(value);
                }
            }
            _ => {}
        }
    }
    let mut out = String::with_capacity(sql.len() + 16);
    let mut bind = existing;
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

pub(crate) fn declared_casts(sql: &str, count: usize) -> Vec<Option<String>> {
    let bytes = sql.as_bytes();
    let skip_quote = |mut index: usize| -> usize {
        let quote = bytes[index];
        index += 1;
        while index < bytes.len() {
            if bytes[index] == quote {
                if bytes.get(index + 1) == Some(&quote) {
                    index += 2;
                    continue;
                }
                return index + 1;
            }
            index += 1;
        }
        index
    };
    let mut existing = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'\'' | b'"' => index = skip_quote(index),
            b'$' => {
                let start = index + 1;
                let mut end = start;
                while end < bytes.len() && bytes[end].is_ascii_digit() {
                    end += 1;
                }
                if end > start {
                    existing = existing.max(sql[start..end].parse().unwrap_or(0));
                }
                index = end.max(index + 1);
            }
            _ => index += 1,
        }
    }
    let mut casts: Vec<Option<String>> = vec![None; count];
    let mut ordinal = existing;
    let mut index = 0usize;
    while index < bytes.len() {
        let position = match bytes[index] {
            b'\'' | b'"' => {
                index = skip_quote(index);
                continue;
            }
            b'?' => {
                ordinal += 1;
                Some(ordinal)
            }
            b'$' => {
                let start = index + 1;
                let mut end = start;
                while end < bytes.len() && bytes[end].is_ascii_digit() {
                    end += 1;
                }
                if end > start {
                    ordinal = ordinal.max(sql[start..end].parse().unwrap_or(0));
                }
                sql[start..end].parse::<usize>().ok()
            }
            _ => None,
        };
        if let Some(position) = position {
            let after = if bytes[index] == b'$' {
                let mut end = index + 1;
                while end < bytes.len() && bytes[end].is_ascii_digit() {
                    end += 1;
                }
                end
            } else {
                index + 1
            };
            if bytes.get(after) == Some(&b':') && bytes.get(after + 1) == Some(&b':') {
                let type_start = after + 2;
                let mut type_end = type_start;
                while type_end < bytes.len()
                    && (bytes[type_end].is_ascii_alphanumeric()
                        || matches!(bytes[type_end], b'_' | b'[' | b']'))
                {
                    type_end += 1;
                }
                if type_end > type_start && (1..=count).contains(&position) {
                    casts[position - 1] =
                        Some(sql[type_start..type_end].to_ascii_lowercase());
                }
                index = type_end;
                continue;
            }
        }
        index += 1;
    }
    casts
}

pub fn bind_values(values: &[Value]) -> Result<PgArguments, BusinessError> {
    bind_typed(&[], values)
}

pub fn bind_values_typed(sql: &str, values: &[Value]) -> Result<PgArguments, BusinessError> {
    bind_typed(&declared_casts(sql, values.len()), values)
}

fn bind_typed(casts: &[Option<String>], values: &[Value]) -> Result<PgArguments, BusinessError> {
    let mut arguments = PgArguments::default();
    for (index, value) in values.iter().enumerate() {
        let cast = casts.get(index).and_then(Option::as_deref);
        match value {
            Value::Null => match cast {
                Some(
                    "bigint[]" | "integer[]" | "int[]" | "int4[]" | "int8[]" | "smallint[]"
                    | "int2[]",
                ) => arguments
                    .add(Option::<Vec<i64>>::None)
                    .map_err(|_| invalid())?,
                Some("boolean[]" | "bool[]") => arguments
                    .add(Option::<Vec<bool>>::None)
                    .map_err(|_| invalid())?,
                Some(kind) if kind.ends_with("[]") => arguments
                    .add(Option::<Vec<String>>::None)
                    .map_err(|_| invalid())?,
                Some("bigint" | "integer" | "int" | "int4" | "int8" | "smallint" | "int2") => {
                    arguments.add(Option::<i64>::None).map_err(|_| invalid())?
                }
                Some("boolean" | "bool") => arguments
                    .add(Option::<bool>::None)
                    .map_err(|_| invalid())?,
                Some("jsonb" | "json") => arguments
                    .add(Option::<Value>::None)
                    .map_err(|_| invalid())?,
                _ => arguments
                    .add(Option::<String>::None)
                    .map_err(|_| invalid())?,
            },
            Value::Bool(flag) => arguments.add(*flag).map_err(|_| invalid())?,
            Value::Number(number) => {
                if let Some(integer) = number.as_i64() {
                    arguments.add(integer).map_err(|_| invalid())?;
                } else if let Some(float) = number.as_f64() {
                    arguments.add(float).map_err(|_| invalid())?;
                } else {
                    return Err(invalid());
                }
            }
            Value::String(text) => {
                if text.chars().count() > MAX_TEXT {
                    return Err(invalid());
                }
                arguments.add(text.clone()).map_err(|_| invalid())?;
            }
            Value::Array(items) if matches!(cast, Some("jsonb" | "json")) => {
                let text = value.to_string();
                if text.chars().count() > MAX_TEXT {
                    return Err(invalid());
                }
                arguments.add(text).map_err(|_| invalid())?;
            }
            Value::Array(items) => {
                let kind = cast.filter(|kind| kind.ends_with("[]"));
                if matches!(
                    kind,
                    Some(
                        "bigint[]" | "integer[]" | "int[]" | "int4[]" | "int8[]" | "smallint[]"
                            | "int2[]"
                    )
                ) {
                    let integers = items
                        .iter()
                        .map(Value::as_i64)
                        .collect::<Option<Vec<_>>>()
                        .ok_or_else(invalid)?;
                    arguments.add(integers).map_err(|_| invalid())?;
                } else if matches!(kind, Some("boolean[]" | "bool[]")) {
                    let flags = items
                        .iter()
                        .map(Value::as_bool)
                        .collect::<Option<Vec<_>>>()
                        .ok_or_else(invalid)?;
                    arguments.add(flags).map_err(|_| invalid())?;
                } else if kind.is_some() {
                    if !items.iter().all(|item| matches!(item, Value::String(_))) {
                        return Err(invalid());
                    }
                    let mut texts = Vec::with_capacity(items.len());
                    for item in items {
                        let text = item.as_str().unwrap_or_default();
                        if text.chars().count() > MAX_TEXT {
                            return Err(invalid());
                        }
                        texts.push(text.to_owned());
                    }
                    arguments.add(texts).map_err(|_| invalid())?;
                } else if items.iter().all(|item| matches!(item, Value::String(_))) {
                    let mut texts = Vec::with_capacity(items.len());
                    for item in items {
                        let text = item.as_str().unwrap_or_default();
                        if text.chars().count() > MAX_TEXT {
                            return Err(invalid());
                        }
                        texts.push(text.to_owned());
                    }
                    arguments.add(texts).map_err(|_| invalid())?;
                } else if let Some(integers) =
                    items.iter().map(Value::as_i64).collect::<Option<Vec<_>>>()
                {
                    arguments.add(integers).map_err(|_| invalid())?;
                } else {
                    let text = value.to_string();
                    if text.chars().count() > MAX_TEXT {
                        return Err(invalid());
                    }
                    arguments.add(text).map_err(|_| invalid())?;
                }
            }
            Value::Object(_) => {
                let text = value.to_string();
                if text.chars().count() > MAX_TEXT {
                    return Err(invalid());
                }
                arguments.add(text).map_err(|_| invalid())?;
            }
        }
    }
    Ok(arguments)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlanClass {
    Guard,
    Rows,
    Affected,
    CallerUnit,
}

pub fn classify(sql: &str) -> PlanClass {
    let head = sql.trim_start().to_ascii_uppercase();
    if head.starts_with("BEGIN")
        || head.starts_with("COMMIT")
        || head.starts_with("ROLLBACK")
        || head.starts_with("SAVEPOINT")
        || head.starts_with("RELEASE")
        || head.starts_with("SET ")
        || head.starts_with("LOCK ")
        || sql.contains("pg_advisory_xact_lock")
        || sql.contains("pg_try_advisory_xact_lock")
    {
        return PlanClass::CallerUnit;
    }
    if head.starts_with("EXISTS(") || head.starts_with("NOT") || head.starts_with("(SELECT") {
        return PlanClass::Guard;
    }
    if head.starts_with("SELECT") || head.starts_with("WITH") {
        return PlanClass::Rows;
    }
    if head.starts_with("UPDATE") || head.starts_with("INSERT") || head.starts_with("DELETE") {
        if sql.to_ascii_uppercase().contains(" RETURNING ") {
            return PlanClass::Rows;
        }
        return PlanClass::Affected;
    }
    PlanClass::CallerUnit
}

pub fn resolves_plan(planned: &ControlReadPlan) -> bool {
    classify(planned.sql) != PlanClass::CallerUnit
}

pub fn executes_plan(kind: &str, values: &[Value]) -> Result<bool, BusinessError> {
    Ok(resolves_plan(&plan(kind, values)?))
}

fn cell(row: &PgRow, column: &sqlx::postgres::PgColumn) -> Result<Value, BusinessError> {
    let name = column.name();
    match column.type_info().name() {
        "BOOL" => Ok(row
            .try_get::<Option<bool>, _>(name)
            .map_err(|_| unavailable())?
            .map(Value::from)
            .unwrap_or(Value::Null)),
        "INT2" => Ok(row
            .try_get::<Option<i16>, _>(name)
            .map_err(|_| unavailable())?
            .map(|value| Value::from(i64::from(value)))
            .unwrap_or(Value::Null)),
        "INT4" => Ok(row
            .try_get::<Option<i32>, _>(name)
            .map_err(|_| unavailable())?
            .map(|value| Value::from(i64::from(value)))
            .unwrap_or(Value::Null)),
        "INT8" => Ok(row
            .try_get::<Option<i64>, _>(name)
            .map_err(|_| unavailable())?
            .map(Value::from)
            .unwrap_or(Value::Null)),
        "FLOAT4" | "FLOAT8" => {
            let raw = row
                .try_get::<Option<f64>, _>(name)
                .map_err(|_| unavailable())?;
            match raw {
                None => Ok(Value::Null),
                Some(value) => serde_json::Number::from_f64(value)
                    .map(Value::Number)
                    .ok_or_else(unavailable),
            }
        }
        "JSON" | "JSONB" => Ok(row
            .try_get::<Option<Value>, _>(name)
            .map_err(|_| unavailable())?
            .unwrap_or(Value::Null)),
        _ => {
            if let Ok(Some(text)) = row.try_get::<Option<String>, _>(name) {
                return Ok(Value::String(text));
            }
            if let Ok(None::<String>) = row.try_get::<Option<String>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(Some(integer)) = row.try_get::<Option<i64>, _>(name) {
                return Ok(Value::from(integer));
            }
            if let Ok(None::<i64>) = row.try_get::<Option<i64>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(Some(float)) = row.try_get::<Option<f64>, _>(name) {
                return Ok(serde_json::Number::from_f64(float)
                    .map(Value::Number)
                    .unwrap_or(Value::Null));
            }
            if let Ok(None::<f64>) = row.try_get::<Option<f64>, _>(name) {
                return Ok(Value::Null);
            }
            match row.try_get::<Option<Value>, _>(name) {
                Ok(value) => Ok(value.unwrap_or(Value::Null)),
                Err(_) => Err(unavailable()),
            }
        }
    }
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

pub async fn execute_statement(
    connection: &mut PgConnection,
    planned: &ControlReadPlan,
) -> Result<Option<Value>, BusinessError> {
    let class = classify(planned.sql);
    if class == PlanClass::CallerUnit {
        return Ok(None);
    }
    if placeholder_count(planned.sql) != planned.values.len() {
        return Err(invalid());
    }
    let arguments = bind_values_typed(planned.sql, &planned.values)?;
    let converted = pg_sql(planned.sql);
    let effective = if class == PlanClass::Guard {
        format!("SELECT ({converted}) AS allowed")
    } else {
        converted
    };
    match class {
        PlanClass::Guard | PlanClass::Rows => {
            let rows = sqlx::query_with(sqlx::AssertSqlSafe(effective), arguments)
                .fetch_all(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            if rows.len() > MAX_ROWS {
                return Err(unavailable());
            }
            let rows = rows
                .iter()
                .map(row_to_json)
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Some(serde_json::json!({"rows": rows})))
        }
        PlanClass::Affected => {
            let result = sqlx::query_with(sqlx::AssertSqlSafe(effective), arguments)
                .execute(&mut *connection)
                .await
                .map_err(|_| unavailable())?;
            Ok(Some(serde_json::json!({"affected": result.rows_affected()})))
        }
        PlanClass::CallerUnit => Ok(None),
    }
}

pub const ACTOR_EXISTS_SQL: &str = "SELECT EXISTS(SELECT 1 FROM \"user\" WHERE id=$1)";

pub struct PgControlReadExecutor {
    pool: DatabasePool,
}

impl PgControlReadExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
    pub fn resolves(kind: &str, values: &[Value]) -> Result<bool, BusinessError> {
        executes_plan(kind, values)
    }
}

impl ControlReadExecutePort for PgControlReadExecutor {
    fn execute_read<'a>(
        &'a self,
        request: ControlReadExecuteRequest<'a>,
    ) -> ControlReadExecuteFuture<'a> {
        Box::pin(async move {
            let planned = plan(request.kind, request.values)?;
            if classify(planned.sql) == PlanClass::CallerUnit {
                return Ok(None);
            }
            let actor = request.actor.to_owned();
            let unit = PgUnitOfWork::new(self.pool.clone());
            let outcome = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let planned = planned.clone();
                    let actor = actor.clone();
                    Box::pin(async move {
                        let known = sqlx::query_scalar::<_, bool>(ACTOR_EXISTS_SQL)
                            .bind(&actor)
                            .fetch_one(&mut *connection)
                            .await
                            .map_err(|_| PgTransactionError::Business(unavailable()))?;
                        if !known {
                            return Err(PgTransactionError::Business(BusinessError::new(
                                FailureKind::Forbidden,
                                "IDENTITY_CONTROL_READ_ACTOR_FORBIDDEN",
                                "The actor is not a known account.",
                            )));
                        }
                        match execute_statement(connection, &planned).await {
                            Ok(Some(value)) => Ok(value),
                            Ok(None) => Err(unavailable()),
                            Err(error) => Err(error),
                        }
                        .map_err(PgTransactionError::Business)
                    })
                })
                .await
                .map_err(persistence)?;
            Ok(Some(outcome))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::control_read_plan::{
        PC_APPROVAL_DECISION_ROLE, PC_ATTACHMENT_REVIEW_VERSION_STEP, PC_BEGIN_READ_COMMITTED,
        PC_COMMIT, PC_CONTEXT_RECEIPT, PC_IAM_CURRENT_AUTHORITY_GUARD,
        PC_LOCK_IAM_PERMISSIONS_SHARE, PC_SET_LOCK_TIMEOUT, PC_STAFF_PERSON_ASSIGNMENT_GUARD,
        PC_TECHNOLOGY_ADVISORY_LOCK, PC_TRANSACTION_RECEIPT_RECORD,
    };
    use serde_json::json;

    #[test]
    fn pg_sql_numbers_placeholders_outside_literals() {
        assert_eq!(
            pg_sql("SELECT '?', ?, \"a?b\", ?::text"),
            "SELECT '?', $1, \"a?b\", $2::text"
        );
        assert_eq!(pg_sql("SELECT 'it''s ?', ?"), "SELECT 'it''s ?', $1");
        assert_eq!(pg_sql("SELECT $1, ?"), "SELECT $1, $2");
        assert_eq!(placeholder_count("SELECT $1,$2,$3"), 3);
        assert_eq!(placeholder_count("SELECT ?,?"), 2);
        assert_eq!(placeholder_count("LOCK TABLE t"), 0);
    }

    #[test]
    fn bind_values_counts_text_in_unicode_scalars() {
        assert!(bind_values(&[json!("\u{1f600}".repeat(MAX_TEXT))]).is_ok());
        assert!(bind_values(&[json!("\u{00e9}".repeat(MAX_TEXT))]).is_ok());
        assert!(bind_values(&[json!("\u{00e9}".repeat(MAX_TEXT + 1))]).is_err());
        assert!(bind_values(&[json!(vec!["\u{1f600}".repeat(MAX_TEXT)])]).is_ok());
        assert!(bind_values(&[json!(vec!["\u{00e9}".repeat(MAX_TEXT + 1)])]).is_err());
        assert!(bind_values(&[json!(vec![1, 2]), json!(true), Value::Null]).is_ok());
        assert!(bind_values_typed(
            "SELECT $1::bigint,$2::text[],$3::jsonb,$4",
            &[Value::Null, Value::Null, Value::Null, Value::Null]
        )
        .is_ok());
        assert!(bind_values_typed(
            "SELECT ?::bigint,?::text[]",
            &[Value::Null, json!(["a", "b"])]
        )
        .is_ok());
        let casts = declared_casts("SELECT ?::bigint,?,$2::text[]", 4);
        assert_eq!(casts[0], None);
        assert_eq!(casts[1].as_deref(), Some("text[]"));
        assert_eq!(casts[2].as_deref(), Some("bigint"));
        assert_eq!(casts[3], None);
        let literal = declared_casts("SELECT '?::bigint', ?::int[]", 1);
        assert_eq!(literal[0].as_deref(), Some("int[]"));
        assert!(bind_values_typed("SELECT ?::bigint[]", &[json!([])]).is_ok());
        assert!(bind_values_typed("SELECT ?::bool[]", &[json!([true, false])]).is_ok());
        assert!(bind_values_typed("SELECT ?::bigint[]", &[json!(["a"])]).is_err());
        assert!(bind_values(&[json!({"k": "\u{00e9}".repeat(MAX_TEXT)})]).is_err());
    }

    #[test]
    fn classify_separates_rows_guards_effects_and_caller_unit() {
        assert_eq!(classify("SELECT id FROM t WHERE id=?"), PlanClass::Rows);
        assert_eq!(
            classify("WITH x AS (SELECT 1) SELECT * FROM x"),
            PlanClass::Rows
        );
        assert_eq!(classify("EXISTS(SELECT 1 FROM t)"), PlanClass::Guard);
        assert_eq!(classify(" NOT EXISTS(SELECT 1 FROM t) AND x"), PlanClass::Guard);
        assert_eq!(classify("(SELECT COUNT(*) FROM t)=1"), PlanClass::Guard);
        assert_eq!(
            classify("UPDATE t SET v=v+1 WHERE id=?"),
            PlanClass::Affected
        );
        assert_eq!(
            classify("UPDATE t SET v=v+1 WHERE id=? RETURNING id"),
            PlanClass::Rows
        );
        assert_eq!(classify("INSERT INTO t VALUES(?)"), PlanClass::Affected);
        assert_eq!(classify("LOCK TABLE t IN SHARE MODE"), PlanClass::CallerUnit);
        assert_eq!(
            classify("BEGIN ISOLATION LEVEL SERIALIZABLE"),
            PlanClass::CallerUnit
        );
        assert_eq!(classify("COMMIT"), PlanClass::CallerUnit);
        assert_eq!(classify("SET LOCAL lock_timeout='5s'"), PlanClass::CallerUnit);
        assert_eq!(
            classify("SELECT pg_try_advisory_xact_lock(1) AS available"),
            PlanClass::CallerUnit
        );
        assert_eq!(classify("SAVEPOINT s"), PlanClass::CallerUnit);
    }

    #[test]
    fn registered_kinds_resolve_to_their_execution_class() {
        let cases: [(&str, Vec<Value>, bool); 11] = [
            (PC_CONTEXT_RECEIPT, vec![json!("key-1")], true),
            (PC_APPROVAL_DECISION_ROLE, vec![json!("a1"), json!("c1")], true),
            (
                PC_STAFF_PERSON_ASSIGNMENT_GUARD,
                vec![
                    json!("u1"),
                    json!("c1"),
                    json!("u2"),
                    json!("c2"),
                    json!(1_700_000_000_000_i64),
                    json!(1_700_000_000_000_i64),
                ],
                true,
            ),
            (
                PC_IAM_CURRENT_AUTHORITY_GUARD,
                vec![
                    Value::Null,
                    json!("c1"),
                    json!("u1"),
                    Value::Null,
                    json!("a1"),
                    Value::Null,
                    json!("c1"),
                    json!("u1"),
                    json!("u1"),
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    Value::Null,
                    json!("company-1"),
                    json!("user-1"),
                    Value::Null,
                    json!("company-1"),
                    json!("user-1"),
                    Value::Null,
                    Value::Null,
                ],
                true,
            ),
            (
                PC_ATTACHMENT_REVIEW_VERSION_STEP,
                vec![json!("a1"), json!(3)],
                true,
            ),
            (
                PC_TRANSACTION_RECEIPT_RECORD,
                vec![
                    json!("r1"),
                    json!("c1"),
                    json!("u1"),
                    json!("h1"),
                    json!("{}"),
                    json!(7),
                ],
                true,
            ),
            (PC_LOCK_IAM_PERMISSIONS_SHARE, vec![], false),
            (PC_BEGIN_READ_COMMITTED, vec![], false),
            (PC_COMMIT, vec![], false),
            (PC_SET_LOCK_TIMEOUT, vec![], false),
            (PC_TECHNOLOGY_ADVISORY_LOCK, vec![], false),
        ];
        for (kind, values, executable) in &cases {
            assert_eq!(executes_plan(kind, values).unwrap(), *executable, "{kind}");
            assert_eq!(
                PgControlReadExecutor::resolves(kind, values).unwrap(),
                *executable,
                "{kind}"
            );
        }
        assert_eq!(classify(&plan(PC_CONTEXT_RECEIPT, &[json!("k")]).unwrap().sql), PlanClass::Rows);
        assert_eq!(
            classify(&plan(PC_APPROVAL_DECISION_ROLE, &[json!("a"), json!("c")]).unwrap().sql),
            PlanClass::Guard
        );
        assert_eq!(
            classify(
                &plan(PC_ATTACHMENT_REVIEW_VERSION_STEP, &[json!("a"), json!(1)])
                    .unwrap()
                    .sql
            ),
            PlanClass::Affected
        );
        assert_eq!(
            classify(
                &plan(
                    PC_TRANSACTION_RECEIPT_RECORD,
                    &[json!("r"), json!("c"), json!("u"), json!("h"), json!("{}"), json!(1)],
                )
                .unwrap()
                .sql
            ),
            PlanClass::Affected
        );
    }

    #[test]
    fn forged_kinds_and_wrong_arity_never_resolve() {
        for kind in ["", "arbitrary_sql", "SELECT * FROM iam_receipts", "pc_not_registered"] {
            assert!(executes_plan(kind, &[json!("x")]).is_err(), "{kind}");
        }
        assert!(executes_plan(PC_CONTEXT_RECEIPT, &[json!("a"), json!("b")]).is_err());
        assert!(executes_plan(PC_CONTEXT_RECEIPT, &[]).is_err());
        assert!(executes_plan(PC_CONTEXT_RECEIPT, &[json!(1)]).is_err());
    }
}
