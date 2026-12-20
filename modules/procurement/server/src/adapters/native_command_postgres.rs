//! Owner Postgres adapter for native Procurement write statements. The only place
//! in the migrated path that holds SQL text; it executes admitted statements on
//! the caller-owned serializable connection and never opens a transaction.
use crate::application::native_command::{NativeCommandFuture, NativeCommandRepository};
use crate::domain::native_command;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::postgres::PgArguments;
use sqlx::query::Query;
use sqlx::{AssertSqlSafe, Connection, PgConnection};

pub struct PgNativeCommandRepository<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgNativeCommandRepository<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }
}

type BoundQuery<'q> = Query<'q, sqlx::Postgres, PgArguments>;

pub(crate) fn bind(query: BoundQuery<'_>, value: Value) -> BoundQuery<'_> {
    bind_typed(query, value, false)
}

pub(crate) fn bind_typed(query: BoundQuery<'_>, value: Value, int_null: bool) -> BoundQuery<'_> {
    match value {
        Value::Null if int_null => query.bind(Option::<i64>::None),
        Value::Null => query.bind(Option::<&str>::None),
        Value::Bool(flag) => query.bind(flag),
        Value::Number(number) => match number.as_i64() {
            Some(integer) => query.bind(integer),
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

pub(crate) fn bind_batch(mut query: BoundQuery<'_>, values: Vec<Value>) -> BoundQuery<'_> {
    for value in values {
        query = bind(query, value);
    }
    query
}

pub(crate) fn bind_batch_typed<'a>(
    mut query: BoundQuery<'a>,
    values: Vec<Value>,
    int_nulls: &[usize],
) -> BoundQuery<'a> {
    for (index, value) in values.into_iter().enumerate() {
        query = bind_typed(query, value, int_nulls.contains(&index));
    }
    query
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
    ) -> NativeCommandFuture<'a, u64> {
        Box::pin(async move {
            if !self.connection.is_in_transaction() {
                return Err(native_command::unavailable());
            }
            let int_nulls = crate::adapters::native_command_sql::statement_by_sql(sql)
                .map_or(&[][..], |statement| statement.int_nulls);
            let query = bind_batch_typed(sqlx::query(AssertSqlSafe(sql)), values, int_nulls);
            let result = query
                .execute(&mut *self.connection)
                .await
                .map_err(|_| native_command::unavailable())?;
            Ok(result.rows_affected())
        })
    }
}

fn positional(sql: &str) -> String {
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

pub struct PgNativePlannedWriteExecutor<'a> {
    connection: &'a mut PgConnection,
}

impl<'a> PgNativePlannedWriteExecutor<'a> {
    pub fn new(connection: &'a mut PgConnection) -> Self {
        Self { connection }
    }

    pub async fn execute(
        &mut self,
        kind: &str,
        values: Vec<Value>,
    ) -> Result<u64, BusinessError> {
        let statement =
            crate::adapters::native_command_sql::planned_write_statement(kind)
                .ok_or_else(native_command::invalid)?;
        if values.len() != statement.bind_count {
            return Err(native_command::invalid());
        }
        let sql = positional(statement.sql);
        let result = bind_batch_typed(
            sqlx::query(AssertSqlSafe(sql.as_str())),
            values,
            statement.int_nulls,
        )
            .execute(&mut *self.connection)
            .await
            .map_err(|_| native_command::unavailable())?;
        Ok(result.rows_affected())
    }
}

pub async fn native_procurement_planned_write(
    pool: &DatabasePool,
    kind: &str,
    values: Vec<Value>,
) -> Result<u64, BusinessError> {
    let mut connection = pool
        .raw()
        .acquire()
        .await
        .map_err(|_| native_command::unavailable())?;
    PgNativePlannedWriteExecutor::new(&mut connection)
        .execute(kind, values)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn scalar_and_array_values_are_accepted_by_the_binder() {
        let mut query = sqlx::query(AssertSqlSafe(
            "UPDATE t SET a=$1,b=$2,c=$3,d=$4,e=$5 WHERE id=$6",
        ));
        for value in [
            json!("text"),
            json!(42),
            json!(1.5),
            json!(true),
            json!(["a", "b"]),
            json!(null),
            json!({"k": 1}),
        ] {
            query = bind(query, value);
        }
        let _ = query;
    }

    #[test]
    fn typed_batch_binds_bigint_nulls_at_declared_positions() {
        let mut query = sqlx::query(AssertSqlSafe("INSERT INTO t VALUES($1,$2,$3,$4,$5,$6)"));
        query = bind_batch_typed(
            query,
            vec![json!("text"), json!(null), json!(3), json!(null), json!(null), json!(6)],
            &[1, 3],
        );
        let _ = query;
        let standalone = crate::adapters::native_command_sql::statement("procurement_stmt_13")
            .expect("rfq insert");
        assert_eq!(standalone.int_nulls, &[13, 14]);
        let line = crate::adapters::native_command_sql::statement("procurement_stmt_14")
            .expect("rfq line insert");
        assert_eq!(line.int_nulls, &[7, 8, 10]);
    }

    #[test]
    fn planned_write_positional_binds_stay_in_order() {
        for kind in [
            crate::adapters::native_command_sql::WRITE_ATTACHMENT_VERSION_RFQ,
            crate::adapters::native_command_sql::WRITE_ATTACHMENT_VERSION_BILL,
        ] {
            let statement =
                crate::adapters::native_command_sql::planned_write_statement(kind)
                    .expect("planned write kind");
            let converted = positional(statement.sql);
            assert!(!converted.contains('?'), "{kind}");
            assert_eq!(converted.matches('$').count(), statement.bind_count, "{kind}");
        }
        assert_eq!(
            positional("UPDATE t SET version=version+1,updated_at=? WHERE id=? AND version=?"),
            "UPDATE t SET version=version+1,updated_at=$1 WHERE id=$2 AND version=$3"
        );
    }
}
