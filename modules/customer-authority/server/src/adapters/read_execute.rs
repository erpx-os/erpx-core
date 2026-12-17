use crate::adapters::owner_read_sql;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::PgArguments;
use sqlx::{Arguments, Column, PgConnection, Row, TypeInfo};

pub const MAX_ROWS: usize = 500;

pub fn invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_AUTHORITY_READ_EXECUTE_INVALID",
        "Use one allow-listed Customer Authority read.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_AUTHORITY_READ_EXECUTE_UNAVAILABLE",
        "The Customer Authority read is unavailable.",
    )
}

pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_AUTHORITY_READ_TRANSACTION_REQUIRED",
        "The Customer Authority read requires the caller's transaction.",
    )
}

pub fn positional_sql(sql: &str, bind_count: usize) -> Result<String, BusinessError> {
    if sql.matches('?').count() != bind_count {
        return Err(invalid());
    }
    let mut out = String::with_capacity(sql.len() + bind_count * 2);
    let mut ordinal = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            ordinal += 1;
            out.push('$');
            out.push_str(&ordinal.to_string());
        } else {
            out.push(ch);
        }
    }
    Ok(out)
}

pub fn resolve_sql(kind: &str, bind_count: usize) -> Result<String, BusinessError> {
    if let Some(read) = owner_read_sql::read_statement(kind) {
        if read.bind_count != bind_count {
            return Err(invalid());
        }
        return Ok(read.sql.to_owned());
    }
    if let Some(guard) = owner_read_sql::guard_statement(kind) {
        if guard.bind_count != bind_count {
            return Err(invalid());
        }
        return Ok(format!("SELECT ({}) AS guard", guard.condition));
    }
    if let Some(plan) = crate::public::portal_read::plan(kind) {
        if plan.binds.len() != bind_count {
            return Err(invalid());
        }
        return positional_sql(plan.sql, bind_count);
    }
    Err(invalid())
}

pub fn is_execute_kind(kind: &str) -> bool {
    owner_read_sql::is_read(kind)
        || owner_read_sql::is_guard(kind)
        || crate::public::portal_read::plan(kind).is_some()
}

pub fn bind_values(values: &[Value]) -> Result<PgArguments, BusinessError> {
    let mut arguments = PgArguments::default();
    for value in values {
        match value {
            Value::Null => arguments
                .add(Option::<String>::None)
                .map_err(|_| invalid())?,
            Value::Bool(flag) => arguments.add(*flag).map_err(|_| invalid())?,
            Value::Number(number) => {
                if let Some(int) = number.as_i64() {
                    arguments.add(int).map_err(|_| invalid())?;
                } else if let Some(float) = number.as_f64() {
                    arguments.add(float).map_err(|_| invalid())?;
                } else {
                    return Err(invalid());
                }
            }
            Value::String(text) => arguments.add(text.clone()).map_err(|_| invalid())?,
            _ => return Err(invalid()),
        }
    }
    Ok(arguments)
}

pub fn row_to_json(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let mut object = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name();
        let value = cell(row, column)?;
        object.insert(name.to_owned(), value);
    }
    Ok(Value::Object(object))
}

fn cell(
    row: &sqlx::postgres::PgRow,
    column: &sqlx::postgres::PgColumn,
) -> Result<Value, BusinessError> {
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
            .map(|v| Value::from(i64::from(v)))
            .unwrap_or(Value::Null)),
        "INT4" => Ok(row
            .try_get::<Option<i32>, _>(name)
            .map_err(|_| unavailable())?
            .map(|v| Value::from(i64::from(v)))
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
                Some(v) => serde_json::Number::from_f64(v)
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
            if let Ok(Some(int)) = row.try_get::<Option<i64>, _>(name) {
                return Ok(Value::from(int));
            }
            if let Ok(None::<i64>) = row.try_get::<Option<i64>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(Some(float)) = row.try_get::<Option<f64>, _>(name) {
                return serde_json::Number::from_f64(float)
                    .map(Value::Number)
                    .ok_or_else(unavailable);
            }
            if let Ok(None::<f64>) = row.try_get::<Option<f64>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(Some(flag)) = row.try_get::<Option<bool>, _>(name) {
                return Ok(Value::from(flag));
            }
            if let Ok(None::<bool>) = row.try_get::<Option<bool>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(value) = row.try_get::<Option<Value>, _>(name) {
                return Ok(value.unwrap_or(Value::Null));
            }
            Err(unavailable())
        }
    }
}

pub async fn execute_registered_read(
    connection: &mut PgConnection,
    kind: &str,
    values: &[Value],
) -> Result<Vec<Value>, BusinessError> {
    use sqlx::Connection;
    if !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    let sql = resolve_sql(kind, values.len())?;
    let rows = sqlx::query_with(sqlx::AssertSqlSafe(sql), bind_values(values)?)
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    if rows.len() > MAX_ROWS {
        return Err(unavailable());
    }
    rows.iter().map(row_to_json).collect()
}

pub struct PgCustomerAuthorityReadExecute<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgCustomerAuthorityReadExecute<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }

    pub async fn execute_read(
        &mut self,
        kind: &str,
        values: &[Value],
    ) -> Result<Vec<Value>, BusinessError> {
        execute_registered_read(self.connection, kind, values).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn resolves_owner_portal_and_guard_kinds() {
        let sql = resolve_sql("customer_authority_rd_access_events", 1).unwrap();
        assert!(sql.starts_with("SELECT version,action"), "{sql}");
        assert!(sql.contains("$1"), "{sql}");
        let guard = resolve_sql(owner_read_sql::GD_PORTAL_BINDING_VERSION, 3).unwrap();
        assert!(
            guard.starts_with("SELECT (EXISTS(SELECT 1 FROM customer_access_bindings"),
            "{guard}"
        );
        let portal = resolve_sql(crate::public::portal_read::RD_SUPPORT_THREADS, 3).unwrap();
        assert!(
            portal.contains("($2::text IS NULL OR request.user_id=$3)"),
            "{portal}"
        );
        assert!(!portal.contains('?'), "{portal}");
    }

    #[test]
    fn rejects_unknown_fragments_leases_and_bind_mismatch() {
        assert_eq!(
            resolve_sql("bogus.read", 0).unwrap_err().code,
            "CUSTOMER_AUTHORITY_READ_EXECUTE_INVALID"
        );
        assert!(resolve_sql("customer_authority_rd_access_events", 2).is_err());
        assert!(resolve_sql(crate::public::portal_read::RD_SUPPORT_THREADS, 2).is_err());
        for name in crate::public::portal_read::fragments() {
            assert!(resolve_sql(name, 0).is_err(), "{name}");
            assert!(!is_execute_kind(name), "{name}");
        }
        for entry in crate::public::portal_read::LOCKS {
            assert!(resolve_sql(entry.name, 0).is_err(), "{}", entry.name);
        }
        assert!(is_execute_kind("customer_authority_rd_access_events"));
        assert!(is_execute_kind(owner_read_sql::GD_PORTAL_FILE_RELEASE));
        assert!(is_execute_kind(crate::public::portal_read::RD_BINDING_LOCK));
    }

    #[test]
    fn positional_conversion_is_exact() {
        assert_eq!(positional_sql("SELECT ?,?", 2).unwrap(), "SELECT $1,$2");
        assert!(positional_sql("SELECT ?", 2).is_err());
        assert!(positional_sql("SELECT ?,?", 1).is_err());
    }

    #[test]
    fn bind_values_reject_composite_values() {
        assert!(bind_values(&[json!("a"), json!(1), json!(true), Value::Null]).is_ok());
        assert!(bind_values(&[json!({"x":1})]).is_err());
        assert!(bind_values(&[json!([1])]).is_err());
    }
}
