use super::native_read::bind;
use super::native_read_http::{
    NativeReadPlanBackend, NativeReadPlanFuture, NativeReadPlanRequest, plan,
};
use crate::public::native_read::{BindField, invalid, is_owner_lock, plan as registry_plan};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::{Map, Value};
use sqlx::postgres::{PgArguments, PgRow};
use sqlx::query::Query;
use sqlx::{AssertSqlSafe, Column, PgConnection, Row, TypeInfo};

pub struct PgMarketingReadBackend {
    pool: DatabasePool,
}

impl PgMarketingReadBackend {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_READ_PLAN_UNAVAILABLE",
        "The Marketing read service is unavailable.",
    )
}

fn renumber_placeholders(sql: &str, bind_count: usize) -> Result<String, BusinessError> {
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
        return Err(unavailable());
    }
    Ok(out)
}

fn integer_field(field: BindField) -> bool {
    matches!(
        field,
        BindField::Version | BindField::FromMs | BindField::ToMs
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

impl NativeReadPlanBackend for PgMarketingReadBackend {
    fn plan<'a>(&'a self, request: NativeReadPlanRequest<'a>) -> NativeReadPlanFuture<'a> {
        let value = plan(request.kind, request.scope);
        Box::pin(async move { value })
    }

    fn execute<'a>(&'a self, request: NativeReadPlanRequest<'a>) -> NativeReadPlanFuture<'a> {
        Box::pin(async move {
            if is_owner_lock(request.kind) {
                return plan(request.kind, request.scope);
            }
            let planned = plan(request.kind, request.scope)?;
            let caller = planned
                .get("caller")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?;
            let bound = bind(request.kind, &request.scope.as_scope())?;
            let entry = registry_plan(request.kind).ok_or_else(invalid)?;
            let fields = entry.binds.to_vec();
            let sql = renumber_placeholders(bound.sql, bound.binds.len())?;
            let kind = bound.kind;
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
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => unavailable(),
                })?;
            Ok(serde_json::json!({
                "kind": kind,
                "caller": caller,
                "rows": rows,
            }))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::public::native_read::RD_FORM_CONTENT_ROW;

    #[test]
    fn renumber_rejects_placeholder_drift() {
        assert_eq!(
            renumber_placeholders("SELECT ? , ?", 2).unwrap(),
            "SELECT $1 , $2"
        );
        assert_eq!(
            renumber_placeholders("SELECT ?", 2).unwrap_err().code,
            "MARKETING_READ_PLAN_UNAVAILABLE"
        );
    }

    #[test]
    fn integer_binds_are_version_and_range_fields_only() {
        let entry = registry_plan(RD_FORM_CONTENT_ROW).unwrap();
        let flags: Vec<bool> = entry
            .binds
            .iter()
            .map(|field| integer_field(*field))
            .collect();
        assert_eq!(flags, vec![false, false, true]);
        assert!(integer_field(BindField::FromMs));
        assert!(integer_field(BindField::ToMs));
        assert!(!integer_field(BindField::CompanyId));
        assert!(!integer_field(BindField::WorkIds));
    }
}
