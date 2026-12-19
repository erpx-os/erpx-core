//! Owner Postgres adapter for native marketing commands. The only place in the
//! migrated path that holds SQL text; it executes admitted statements on the
//! caller-owned serializable connection and never opens a transaction.
use crate::application::native_command::{NativeCommandFuture, NativeCommandRepository};
use crate::domain::native_command;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};
use sqlx::postgres::{PgArguments, PgRow};
use sqlx::query::Query;
use sqlx::{AssertSqlSafe, Column, Connection, PgConnection, Row, TypeInfo};

pub struct PgNativeCommandRepository<'a> {
    connection: &'a mut PgConnection,
    company: Option<String>,
}
impl<'a> PgNativeCommandRepository<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self {
            connection,
            company: None,
        }
    }
    pub fn with_company(connection: &'a mut PgConnection, company: &str) -> Self {
        Self {
            connection,
            company: Some(company.to_owned()),
        }
    }
}

fn forbidden() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "MARKETING_ACTOR_SCOPE_FORBIDDEN",
        "The requested scope is outside the current actor context.",
    )
}

type BoundQuery<'q> = Query<'q, sqlx::Postgres, PgArguments>;
fn bind(query: BoundQuery<'_>, value: Value) -> BoundQuery<'_> {
    match value {
        Value::Null => query.bind(Option::<&str>::None),
        Value::Bool(flag) => query.bind(flag),
        Value::Number(number) => match number.as_i64() {
            Some(i) => query.bind(i),
            None => query.bind(number.as_f64().unwrap_or(0.0)),
        },
        Value::String(text) => query.bind(text),
        Value::Array(items) => {
            if items.iter().all(|i| matches!(i, Value::String(_))) {
                query.bind(
                    items
                        .into_iter()
                        .map(|i| i.as_str().unwrap_or_default().to_owned())
                        .collect::<Vec<_>>(),
                )
            } else if items.iter().all(|i| matches!(i, Value::Number(_))) {
                query.bind(
                    items
                        .into_iter()
                        .filter_map(|i| i.as_i64())
                        .collect::<Vec<_>>(),
                )
            } else {
                query.bind(Value::Array(items).to_string())
            }
        }
        Value::Object(_) => query.bind(value.to_string()),
    }
}
fn bind_int(query: BoundQuery<'_>, value: Value) -> Result<BoundQuery<'_>, BusinessError> {
    let parsed = match &value {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    };
    match parsed {
        Some(integer) => Ok(query.bind(integer)),
        None => Err(native_command::invalid()),
    }
}

fn bind_batch<'q>(
    mut query: BoundQuery<'q>,
    values: Vec<Value>,
    int_binds: &[usize],
) -> Result<BoundQuery<'q>, BusinessError> {
    for (index, value) in values.into_iter().enumerate() {
        query = if int_binds.contains(&index) {
            bind_int(query, value)?
        } else {
            bind(query, value)
        };
    }
    Ok(query)
}
/// Decode one returned row into a JSON object keyed by column name. Dispatch
/// on the column's Postgres type: sqlx `try_get` rejects a Rust type whose
/// Postgres type differs (INT8 vs INT4, FLOAT8 vs FLOAT4), so probing i64/f64
/// for every column silently nulls INT2/INT4/FLOAT4 values. The public-limit
/// RETURNING count is INT8; the receipt probe `SELECT 1` is INT4.
fn row_json(row: &PgRow) -> Value {
    fn int<T>(row: &PgRow, name: &str) -> Option<Value>
    where
        T: for<'r> sqlx::Decode<'r, sqlx::Postgres> + sqlx::Type<sqlx::Postgres>,
        i64: From<T>,
    {
        row.try_get::<Option<T>, _>(name)
            .ok()
            .flatten()
            .map(|value| Value::from(i64::from(value)))
    }
    let mut object = Map::new();
    for column in row.columns() {
        let name = column.name();
        let value = match column.type_info().name() {
            "INT2" => int::<i16>(row, name),
            "INT4" => int::<i32>(row, name),
            "INT8" => int::<i64>(row, name),
            "FLOAT4" => row
                .try_get::<Option<f32>, _>(name)
                .ok()
                .flatten()
                .map(|value| Value::from(f64::from(value))),
            "FLOAT8" => row
                .try_get::<Option<f64>, _>(name)
                .ok()
                .flatten()
                .map(Value::from),
            "BOOL" => row
                .try_get::<Option<bool>, _>(name)
                .ok()
                .flatten()
                .map(Value::from),
            "JSON" | "JSONB" => row
                .try_get::<Option<sqlx::types::Json<Value>>, _>(name)
                .ok()
                .flatten()
                .map(|json| json.0),
            "TEXT" | "VARCHAR" | "BPCHAR" | "NAME" | "CHAR" => row
                .try_get::<Option<String>, _>(name)
                .ok()
                .flatten()
                .map(Value::from),
            _ => row
                .try_get::<Option<i64>, _>(name)
                .ok()
                .flatten()
                .map(Value::from)
                .or_else(|| {
                    row.try_get::<Option<f64>, _>(name)
                        .ok()
                        .flatten()
                        .map(Value::from)
                })
                .or_else(|| {
                    row.try_get::<Option<bool>, _>(name)
                        .ok()
                        .flatten()
                        .map(Value::from)
                })
                .or_else(|| {
                    row.try_get::<Option<String>, _>(name)
                        .ok()
                        .flatten()
                        .map(Value::from)
                })
                .or_else(|| {
                    row.try_get::<Option<sqlx::types::Json<Value>>, _>(name)
                        .ok()
                        .flatten()
                        .map(|json| json.0)
                }),
        }
        .unwrap_or(Value::Null);
        object.insert(name.to_owned(), value);
    }
    Value::Object(object)
}
impl NativeCommandRepository for PgNativeCommandRepository<'_> {
    fn connection(&mut self) -> Option<&mut PgConnection> {
        Some(&mut *self.connection)
    }
    fn execute<'a>(
        &'a mut self,
        sql: &'static str,
        values: Vec<Value>,
        _key: &'a str,
    ) -> NativeCommandFuture<'a, Vec<Value>> {
        Box::pin(async move {
            if !self.connection.is_in_transaction() {
                return Err(native_command::unavailable());
            }
            if let Some(index) =
                crate::adapters::native_command_sql::candidate_bind_for_sql(sql)
            {
                let Some(company) = self.company.as_deref() else {
                    return Err(forbidden());
                };
                let Some(candidate) = values.get(index).and_then(Value::as_str) else {
                    return Err(forbidden());
                };
                let owned: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM marketing_lead_candidates WHERE id=$1 AND company_id=$2)",
                )
                .bind(candidate)
                .bind(company)
                .fetch_one(&mut *self.connection)
                .await
                .map_err(|_| native_command::unavailable())?;
                if !owned {
                    return Err(forbidden());
                }
            }
            let int_binds = crate::adapters::native_command_sql::int_binds_for_sql(sql);
            let query = bind_batch(sqlx::query(AssertSqlSafe(sql)), values, int_binds)?;
            // `fetch_all` executes the statement and buffers its RETURNING rows.
            // A statement without RETURNING executes normally and yields no rows.
            let returned = query
                .fetch_all(&mut *self.connection)
                .await
                .map_err(|_| native_command::unavailable())?;
            Ok(returned.iter().map(row_json).collect())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn unparseable_declared_integer_is_invalid_input() {
        let query = sqlx::query(AssertSqlSafe("SELECT $1"));
        let error = bind_batch(query, vec![json!("not-a-number")], &[0]).err().unwrap();
        assert_eq!(error.kind, FailureKind::InvalidInput);
        assert_eq!(error.code, "MARKETING_NATIVE_COMMAND_INVALID");
        let query = sqlx::query(AssertSqlSafe("SELECT $1"));
        assert!(bind_batch(query, vec![json!("42")], &[0]).is_ok());
        let query = sqlx::query(AssertSqlSafe("SELECT $1"));
        assert_eq!(
            bind_batch(query, vec![json!(1.5)], &[0]).err().unwrap().kind,
            FailureKind::InvalidInput
        );
    }
}
