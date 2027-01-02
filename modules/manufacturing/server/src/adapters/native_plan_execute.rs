use crate::adapters::native_command_http::{
    NativePlanExecuteFuture, NativeReadPlanBackend, NativeReadPlanFuture, NativeReadPlanRequest,
    bounded_scope,
};
use crate::adapters::native_command_sql::bind;
use crate::public::native_command::{BindField, invalid, is_owner_read};
use crate::public::native_plan::plan_write;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};
use sqlx::postgres::{PgArguments, PgRow};
use sqlx::query::Query;
use sqlx::{Arguments, AssertSqlSafe, Column, PgConnection, Row, TypeInfo};

pub struct PgNativePlanExecutor {
    pool: DatabasePool,
}

impl PgNativePlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub fn executes(kind: &str) -> bool {
        is_owner_read(kind)
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MANUFACTURING_NATIVE_PLAN_UNAVAILABLE",
        "The native Manufacturing plan execution is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

fn renumber(sql: &str, bind_count: usize) -> Result<String, BusinessError> {
    let mut out = String::with_capacity(sql.len() + bind_count * 2);
    let mut index = 0usize;
    for ch in sql.chars() {
        if ch == '?' {
            index += 1;
            out.push('$');
            out.push_str(&index.to_string());
        } else {
            out.push(ch);
        }
    }
    if index != bind_count {
        return Err(invalid());
    }
    Ok(out)
}

fn integer_field(field: BindField) -> bool {
    matches!(
        field,
        BindField::Version
            | BindField::Now
            | BindField::Ordinal
            | BindField::FromMs
            | BindField::ToMs
            | BindField::CursorPostedAt
            | BindField::Limit
            | BindField::AssignmentVersion
            | BindField::RoleRevision
            | BindField::IdentityVersion
            | BindField::EmergencyUntil
            | BindField::Revision
            | BindField::HrAppointmentVersion
    )
}

type BoundQuery<'q> = Query<'q, sqlx::Postgres, PgArguments>;

fn bind_query<'q>(
    mut query: BoundQuery<'q>,
    fields: &[BindField],
    binds: &'q [Option<String>],
) -> BoundQuery<'q> {
    for (field, value) in fields.iter().zip(binds.iter()) {
        if integer_field(*field) {
            let parsed = value.as_deref().and_then(|raw| raw.parse::<i64>().ok());
            query = query.bind(parsed);
        } else if matches!(field, BindField::Full) {
            let parsed = value.as_deref().and_then(|raw| raw.parse::<bool>().ok());
            query = query.bind(parsed);
        } else {
            query = query.bind(value.as_deref());
        }
    }
    query
}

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

async fn fetch_rows(
    connection: &mut PgConnection,
    sql: String,
    fields: Vec<BindField>,
    binds: Vec<Option<String>>,
) -> Result<Vec<Value>, BusinessError> {
    let query = bind_query(sqlx::query(AssertSqlSafe(sql)), &fields, &binds);
    let rows = query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(rows.iter().map(row_json).collect())
}

fn bind_write_values(values: &[Value]) -> Result<PgArguments, BusinessError> {
    let mut arguments = PgArguments::default();
    for value in values {
        match value {
            Value::Null => arguments
                .add(Option::<String>::None)
                .map_err(|_| invalid())?,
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
            Value::String(text) => arguments.add(text.clone()).map_err(|_| invalid())?,
            Value::Array(items) => {
                if items.iter().all(|item| matches!(item, Value::String(_))) {
                    let texts: Vec<String> = items
                        .iter()
                        .map(|item| item.as_str().unwrap_or_default().to_owned())
                        .collect();
                    arguments.add(texts).map_err(|_| invalid())?;
                } else if items.iter().all(|item| matches!(item, Value::Number(_))) {
                    let numbers: Vec<i64> = items.iter().filter_map(Value::as_i64).collect();
                    if numbers.len() != items.len() {
                        return Err(invalid());
                    }
                    arguments.add(numbers).map_err(|_| invalid())?;
                } else {
                    return Err(invalid());
                }
            }
            Value::Object(_) => return Err(invalid()),
        }
    }
    Ok(arguments)
}

impl NativeReadPlanBackend for PgNativePlanExecutor {
    fn plan<'a>(&'a self, request: NativeReadPlanRequest<'a>) -> NativeReadPlanFuture<'a> {
        Box::pin(
            async move { crate::adapters::native_command_http::plan(request.kind, request.scope) },
        )
    }

    fn execute_plan<'a>(
        &'a self,
        request: NativeReadPlanRequest<'a>,
    ) -> NativePlanExecuteFuture<'a> {
        Box::pin(async move {
            if !is_owner_read(request.kind) {
                return Ok(None);
            }
            bounded_scope(request.scope)?;
            let bound = bind(request.kind, &request.scope.as_scope())?;
            let entry = crate::public::native_command::plan(request.kind).ok_or_else(invalid)?;
            let fields = entry.binds.to_vec();
            if fields.len() != bound.binds.len() {
                return Err(invalid());
            }
            let sql = renumber(&bound.sql, bound.binds.len())?;
            let kind = bound.kind;
            let caller = bound.caller;
            let binds = bound.binds.clone();
            let unit = PgUnitOfWork::new(self.pool.clone());
            let rows = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let sql = sql.clone();
                    let fields = fields.clone();
                    let binds = binds.clone();
                    Box::pin(async move {
                        fetch_rows(connection, sql, fields, binds)
                            .await
                            .map_err(PgTransactionError::from)
                    })
                })
                .await
                .map_err(business)?;
            Ok(Some(serde_json::json!({
                "kind": kind,
                "caller": caller,
                "rows": rows,
            })))
        })
    }

    fn execute_write_plan<'a>(
        &'a self,
        _host: &'a str,
        _holding_slug: &'a str,
        kind: &'a str,
        values: &'a [Value],
    ) -> NativePlanExecuteFuture<'a> {
        Box::pin(async move {
            let sql_text = plan_write(kind, values.len()).ok_or_else(invalid)?;
            let sql = renumber(sql_text, values.len())?;
            let arguments = bind_write_values(values)?;
            let kind = kind.to_owned();
            let unit = PgUnitOfWork::new(self.pool.clone());
            let affected = unit
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let sql = sql.clone();
                    let arguments = arguments.clone();
                    Box::pin(async move {
                        let result = sqlx::query_with(AssertSqlSafe(sql), arguments)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| PgTransactionError::from(unavailable()))?;
                        Ok(result.rows_affected())
                    })
                })
                .await
                .map_err(business)?;
            Ok(Some(serde_json::json!({
                "kind": kind,
                "executed": true,
                "rows": affected,
            })))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_command_http::NativeReadPlanScope;
    use crate::public::native_command as kinds;

    #[test]
    fn renumber_replaces_sequentially_and_rejects_count_mismatch() {
        assert_eq!(
            renumber("SELECT * FROM t WHERE a=? AND b=?::text", 2).unwrap(),
            "SELECT * FROM t WHERE a=$1 AND b=$2::text"
        );
        assert!(renumber("SELECT ?", 0).is_err());
        assert!(renumber("SELECT 1", 1).is_err());
    }

    #[test]
    fn executor_gates_owner_reads_and_write_kinds() {
        assert!(PgNativePlanExecutor::executes(kinds::RD_SPECIFICATION));
        assert!(PgNativePlanExecutor::executes(kinds::RD_ORDERS));
        assert!(!PgNativePlanExecutor::executes(
            kinds::GUARD_APPROVED_SPECIFICATION
        ));
        assert!(!PgNativePlanExecutor::executes("bogus.read"));
    }

    #[test]
    fn write_binds_accept_full_scalars_and_reject_objects() {
        let arguments = bind_write_values(&[
            Value::String("2026-12-17".into()),
            Value::String("order-1".into()),
            serde_json::json!(3),
        ]);
        assert!(arguments.is_ok());
        assert!(bind_write_values(&[serde_json::json!({"x": 1})]).is_err());
        assert!(bind_write_values(&[serde_json::json!([true])]).is_err());
    }

    #[test]
    fn integer_and_bool_fields_are_typed() {
        assert!(integer_field(BindField::Version));
        assert!(integer_field(BindField::HrAppointmentVersion));
        assert!(!integer_field(BindField::CompanyId));
        assert!(!integer_field(BindField::Full));
    }

    #[tokio::test]
    async fn guard_and_unknown_kinds_fall_back_without_a_pool() {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };
        use std::time::Duration;
        let config = DatabaseConfig::from_url("postgres://unused.invalid/erpx").unwrap();
        let pool = connect_pool_lazy(
            &config,
            PoolLimits {
                max_connections: 1,
                acquire_timeout: Duration::from_secs(1),
            },
        )
        .unwrap();
        let executor = PgNativePlanExecutor::new(pool);
        let scope = NativeReadPlanScope {
            id: Some("spec-1".into()),
            company_id: Some("company-1".into()),
            ..NativeReadPlanScope::default()
        };
        let headers = erpx_platform_runtime_server::public::http_support::HeaderMap::new();
        let guard = executor
            .execute_plan(NativeReadPlanRequest {
                host: "acme.example.test",
                holding_slug: "acme",
                headers: &headers,
                kind: kinds::GUARD_APPROVED_SPECIFICATION,
                scope: &scope,
            })
            .await
            .unwrap();
        assert!(guard.is_none());
        let unknown = executor
            .execute_write_plan(
                "acme.example.test",
                "acme",
                "manufacturing_write_bogus",
                &[
                    Value::String("x".into()),
                    Value::String("x".into()),
                    Value::String("x".into()),
                ],
            )
            .await
            .unwrap_err();
        assert_eq!(unknown.kind, FailureKind::InvalidInput);
    }
}
