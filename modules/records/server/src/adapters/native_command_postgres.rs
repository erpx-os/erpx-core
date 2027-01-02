//! Owner Postgres adapter for native Records write statements. The only place
//! in the migrated path that holds SQL text; it executes admitted statements on
//! the caller-owned serializable connection and never opens a transaction.
use crate::application::native_command::{NativeCommandFuture, NativeCommandRepository};
use crate::domain::native_command;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::PgArguments;
use sqlx::{Arguments, AssertSqlSafe, Connection, PgConnection};

pub const MAX_TEXT: usize = 64 * 1024;

fn bounded(text: &str) -> Result<(), BusinessError> {
    if text.chars().count() > MAX_TEXT {
        return Err(native_command::invalid());
    }
    Ok(())
}

pub fn bind_values(values: &[Value]) -> Result<PgArguments, BusinessError> {
    let mut arguments = PgArguments::default();
    for value in values {
        match value {
            Value::Null => arguments
                .add(Option::<String>::None)
                .map_err(|_| native_command::invalid())?,
            Value::Bool(flag) => arguments
                .add(*flag)
                .map_err(|_| native_command::invalid())?,
            Value::Number(number) => {
                if let Some(integer) = number.as_i64() {
                    arguments
                        .add(integer)
                        .map_err(|_| native_command::invalid())?;
                } else if let Some(float) = number.as_f64().filter(|v| v.is_finite()) {
                    arguments
                        .add(float)
                        .map_err(|_| native_command::invalid())?;
                } else {
                    return Err(native_command::invalid());
                }
            }
            Value::String(text) => {
                bounded(text)?;
                arguments
                    .add(text.clone())
                    .map_err(|_| native_command::invalid())?;
            }
            Value::Array(items) => {
                if items.iter().all(|item| matches!(item, Value::String(_))) {
                    let mut texts = Vec::with_capacity(items.len());
                    for item in items {
                        let text = item.as_str().unwrap_or_default();
                        bounded(text)?;
                        texts.push(text.to_owned());
                    }
                    arguments
                        .add(texts)
                        .map_err(|_| native_command::invalid())?;
                } else if let Some(ints) =
                    items.iter().map(Value::as_i64).collect::<Option<Vec<_>>>()
                {
                    arguments.add(ints).map_err(|_| native_command::invalid())?;
                } else if items.iter().all(|item| item.is_number()) {
                    let floats: Vec<f64> = items
                        .iter()
                        .map(|item| item.as_f64().unwrap_or_default())
                        .collect();
                    if floats.iter().any(|v| !v.is_finite()) {
                        return Err(native_command::invalid());
                    }
                    arguments
                        .add(floats)
                        .map_err(|_| native_command::invalid())?;
                } else {
                    let text = value.to_string();
                    bounded(&text)?;
                    arguments
                        .add(text)
                        .map_err(|_| native_command::invalid())?;
                }
            }
            Value::Object(_) => {
                let text = value.to_string();
                bounded(&text)?;
                arguments
                    .add(text)
                    .map_err(|_| native_command::invalid())?;
            }
        }
    }
    Ok(arguments)
}

pub struct PgNativeCommandRepository<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgNativeCommandRepository<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    pub fn connection(&mut self) -> Option<&mut PgConnection> {
        Some(&mut *self.connection)
    }
}

impl crate::native_command::application::StatementRegistry
    for PgNativeCommandRepository<'_>
{
    fn statement(
        &self,
        kind: &str,
    ) -> Option<crate::domain::native_command::StatementFacts> {
        crate::adapters::native_command_sql::facts(kind)
    }
}

impl NativeCommandRepository for PgNativeCommandRepository<'_> {
    fn execute<'a>(
        &'a mut self,
        sql: &'static str,
        values: Vec<Value>,
        key: &'a str,
    ) -> NativeCommandFuture<'a, u64> {
        Box::pin(async move {
            if !self.connection.is_in_transaction() {
                return Err(native_command::unavailable());
            }
            sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended($1, 0))")
                .bind(key)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| native_command::unavailable())?;
            let receipt: Option<Option<String>> = sqlx::query_scalar(
                "SELECT result_json FROM command_receipts WHERE command_id=$1",
            )
            .bind(key)
            .fetch_optional(&mut *self.connection)
            .await
            .map_err(|_| native_command::unavailable())?;
            if let Some(result_json) = receipt {
                let expected = crate::adapters::native_command_sql::kind_for_sql(sql)
                    .unwrap_or_default();
                let replayed = result_json
                    .as_deref()
                    .and_then(|text| serde_json::from_str::<Value>(text).ok())
                    .filter(|value| value.get("kind").and_then(Value::as_str) == Some(expected))
                    .and_then(|value| value.get("rows").and_then(Value::as_u64));
                match replayed {
                    Some(rows) => return Ok(rows),
                    None => {
                        return Err(BusinessError::new(
                            FailureKind::Conflict,
                            "IDEMPOTENCY_CONFLICT",
                            "This command key belongs to a different request.",
                        ))
                    }
                }
            }
            let arguments = bind_values(&values)?;
            let result = sqlx::query_with(AssertSqlSafe(sql), arguments)
                .execute(&mut *self.connection)
                .await
                .map_err(|_| native_command::unavailable())?;
            Ok(result.rows_affected())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scalar_and_array_values_are_accepted_by_the_binder() {
        let values = vec![
            json!("text"),
            json!(42),
            json!(1.5),
            json!(true),
            json!(["a", "b"]),
            json!(null),
            json!({"k": 1}),
            json!([1.5, 2]),
            json!([1, 2]),
        ];
        assert!(bind_values(&values).is_ok());
    }

    #[test]
    fn binder_counts_text_in_unicode_scalars() {
        assert!(bind_values(&[json!("\u{1f600}".repeat(MAX_TEXT))]).is_ok());
        assert!(bind_values(&[json!("\u{00e9}".repeat(MAX_TEXT))]).is_ok());
        assert!(bind_values(&[json!("\u{00e9}".repeat(MAX_TEXT + 1))]).is_err());
        assert!(bind_values(&[json!(vec!["\u{1f600}".repeat(MAX_TEXT)])]).is_ok());
        assert!(bind_values(&[json!(vec!["\u{00e9}".repeat(MAX_TEXT + 1)])]).is_err());
        assert!(bind_values(&[json!({"k": "\u{00e9}".repeat(MAX_TEXT)})]).is_err());
    }
}
