use crate::adapters::actor_context::{PosActorContext, require_company_header};
use crate::adapters::owner_writes::{PosOwnerStatement, owner_write_statement, supported};
use crate::adapters::owner_writes_http::{
    PosOwnerWriteBackend, PosOwnerWriteExecuteFuture, PosOwnerWriteFuture, PosOwnerWriteRequest,
};
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, CommandKey, CompanyId, FailureKind};
use serde_json::Value;
use sqlx::postgres::PgConnection;
use sqlx::{AssertSqlSafe, Column, Connection, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "POS_OWNER_WRITE_EXECUTE_INVALID",
        "Use one allow-listed POS owner statement.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_OWNER_WRITE_EXECUTE_UNAVAILABLE",
        "The POS owner statement execution is unavailable.",
    )
}

pub fn transaction_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "POS_OWNER_WRITE_TRANSACTION_REQUIRED",
        "The POS owner statement lock requires the caller's transaction.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start();
    head.get(..6).is_some_and(|prefix| prefix.eq_ignore_ascii_case("select"))
        || head
            .get(..4)
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case("with"))
}

pub fn requires_tx(sql: &str) -> bool {
    let upper = sql.to_ascii_uppercase();
    upper.contains("FOR UPDATE")
        || upper.contains("FOR SHARE")
        || upper.contains("PG_ADVISORY")
        || upper.trim_start().starts_with("LOCK TABLE")
}

pub fn pg_sql(sql: &str, binds: usize) -> Result<String, BusinessError> {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut bind = 0_usize;
    let mut seen = 0_usize;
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
                seen += 1;
                out.push('$');
                out.push_str(&bind.to_string());
            }
            _ => out.push(character),
        }
    }
    if seen != binds {
        return Err(invalid());
    }
    Ok(out)
}

type BoundQuery<'q> = sqlx::query::Query<'q, sqlx::Postgres, sqlx::postgres::PgArguments>;

fn bind<'q>(query: BoundQuery<'q>, value: &'q Value) -> Result<BoundQuery<'q>, BusinessError> {
    Ok(match value {
        Value::Null => query.bind(None::<&str>),
        Value::Bool(flag) => query.bind(*flag),
        Value::Number(number) => match number.as_i64() {
            Some(integer) => query.bind(integer),
            None => query.bind(number.as_f64().ok_or_else(invalid)?),
        },
        Value::String(text) => query.bind(text.as_str()),
        Value::Array(items) => {
            if !items.is_empty() && items.iter().all(|item| item.is_string()) {
                query.bind(
                    items
                        .iter()
                        .map(|item| item.as_str().unwrap_or_default().to_owned())
                        .collect::<Vec<_>>(),
                )
            } else if !items.is_empty()
                && items
                    .iter()
                    .all(|item| item.is_number() && item.as_i64().is_some())
            {
                query.bind(
                    items
                        .iter()
                        .filter_map(|item| item.as_i64())
                        .collect::<Vec<_>>(),
                )
            } else {
                return Err(invalid());
            }
        }
        Value::Object(_) => query.bind(value.to_string()),
    })
}

pub fn bind_batch<'q>(
    mut query: BoundQuery<'q>,
    values: &'q [Value],
) -> Result<BoundQuery<'q>, BusinessError> {
    for value in values {
        query = bind(query, value)?;
    }
    Ok(query)
}

fn cell(row: &sqlx::postgres::PgRow, column: &sqlx::postgres::PgColumn) -> Result<Value, BusinessError> {
    let name = column.name();
    match column.type_info().name() {
        "VOID" => Ok(Value::Null),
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
            .map(|value| Value::from(i64::from(value)))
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
        "NUMERIC" => {
            if let Ok(Some(text)) = row.try_get::<Option<String>, _>(name) {
                return Ok(Value::String(text));
            }
            if let Ok(None::<String>) = row.try_get::<Option<String>, _>(name) {
                return Ok(Value::Null);
            }
            match row.try_get::<Option<f64>, _>(name) {
                Ok(Some(value)) => serde_json::Number::from_f64(value)
                    .map(Value::Number)
                    .ok_or_else(unavailable),
                Ok(None) => Ok(Value::Null),
                Err(_) => Err(unavailable()),
            }
        }
        "DATE" => match row.try_get::<Option<sqlx::types::time::Date>, _>(name) {
            Ok(Some(value)) => Ok(Value::String(value.to_string())),
            Ok(None) => Ok(Value::Null),
            Err(_) => Err(unavailable()),
        },
        "TIMESTAMP" => match row.try_get::<Option<sqlx::types::time::PrimitiveDateTime>, _>(name) {
            Ok(Some(value)) => Ok(Value::String(value.to_string())),
            Ok(None) => Ok(Value::Null),
            Err(_) => Err(unavailable()),
        },
        "TIMESTAMPTZ" => match row.try_get::<Option<sqlx::types::time::OffsetDateTime>, _>(name) {
            Ok(Some(value)) => Ok(Value::String(value.to_string())),
            Ok(None) => Ok(Value::Null),
            Err(_) => Err(unavailable()),
        },
        "UUID" => match row.try_get::<Option<sqlx::types::Uuid>, _>(name) {
            Ok(Some(value)) => Ok(Value::String(value.to_string())),
            Ok(None) => Ok(Value::Null),
            Err(_) => Err(unavailable()),
        },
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
            if let Ok(Some(items)) = row.try_get::<Option<Vec<String>>, _>(name) {
                return Ok(Value::Array(
                    items.into_iter().map(Value::String).collect(),
                ));
            }
            if let Ok(None::<Vec<String>>) = row.try_get::<Option<Vec<String>>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(value) = row.try_get::<Option<Value>, _>(name) {
                return Ok(value.unwrap_or(Value::Null));
            }
            Err(unavailable())
        }
    }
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

pub async fn execute_owner_statement(
    connection: &mut PgConnection,
    kind: &str,
    statement: &PosOwnerStatement,
) -> Result<Value, BusinessError> {
    let _ = kind;
    if requires_tx(&statement.sql) && !connection.is_in_transaction() {
        return Err(transaction_required());
    }
    let sql = pg_sql(&statement.sql, statement.values.len())?;
    let query = bind_batch(sqlx::query(AssertSqlSafe(sql)), &statement.values)?;
    if returns_rows(&statement.sql) {
        let rows = query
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
        Ok(serde_json::json!({"rows": rows}))
    } else {
        let result = query
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(serde_json::json!({"affected": result.rows_affected()}))
    }
}

pub struct PgPosOwnerWriteExecutor {
    pool: DatabasePool,
}

impl PgPosOwnerWriteExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub async fn execute(
        &self,
        company: &CompanyId,
        kind: &str,
        values: Vec<Value>,
        key: &str,
    ) -> Result<Value, BusinessError> {
        let _ = CommandKey::new(key)?;
        let company = company.clone();
        let kind = kind.to_owned();
        let key = key.to_owned();
        PgUnitOfWork::new(self.pool.clone())
            .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let kind = kind.clone();
                let values = values.clone();
                let key = key.clone();
                Box::pin(async move {
                    let receipt = receipt_id(company.as_str(), &key);
                    let hash = request_hash(&kind, &values);
                    let stored = sqlx::query(
                        "SELECT company_id,request_hash,result_json FROM pos_receipts WHERE id=$1",
                    )
                    .bind(&receipt)
                    .fetch_optional(&mut *connection)
                    .await
                    .map_err(|_| PgTransactionError::Business(unavailable()))?;
                    if let Some(row) = stored {
                        let stored_company: String = row
                            .try_get("company_id")
                            .map_err(|_| PgTransactionError::Business(unavailable()))?;
                        let stored_hash: String = row
                            .try_get("request_hash")
                            .map_err(|_| PgTransactionError::Business(unavailable()))?;
                        if stored_company != company.as_str() || stored_hash != hash {
                            return Err(PgTransactionError::Business(idempotency_conflict()));
                        }
                        let result_text: String = row
                            .try_get("result_json")
                            .map_err(|_| PgTransactionError::Business(unavailable()))?;
                        let result: Value = serde_json::from_str(&result_text)
                            .map_err(|_| PgTransactionError::Business(unavailable()))?;
                        if !shape_ok(&result) {
                            return Err(PgTransactionError::Business(unavailable()));
                        }
                        return Ok(result);
                    }
                    let statement =
                        owner_write_statement(connection, &company, &kind, values).await?;
                    let result = execute_owner_statement(connection, &kind, &statement)
                        .await
                        .map_err(PgTransactionError::Business)?;
                    if !shape_ok(&result) {
                        return Err(PgTransactionError::Business(unavailable()));
                    }
                    let inserted = sqlx::query(
                        "INSERT INTO pos_receipts(id,company_id,request_hash,result_json,created_at) VALUES($1,$2,$3,$4,floor(extract(epoch FROM clock_timestamp())*1000)::bigint) ON CONFLICT(id) DO NOTHING",
                    )
                    .bind(&receipt)
                    .bind(company.as_str())
                    .bind(&hash)
                    .bind(result.to_string())
                    .execute(&mut *connection)
                    .await
                    .map_err(|_| PgTransactionError::Business(unavailable()))?;
                    if inserted.rows_affected() == 0 {
                        return Err(PgTransactionError::Business(idempotency_conflict()));
                    }
                    Ok(result)
                })
            })
            .await
            .map_err(persistence)
    }
}

pub fn idempotency_conflict() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "POS_OWNER_WRITE_IDEMPOTENCY_CONFLICT",
        "The Idempotency-Key was already used for a different POS owner write.",
    )
}

fn digest(text: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn receipt_id(company: &str, key: &str) -> String {
    format!("pos-owner-write:{}", digest(&format!("{company}\n{key}")))
}

pub fn request_hash(kind: &str, values: &[Value]) -> String {
    let body = serde_json::to_string(values).unwrap_or_default();
    digest(&format!("{kind}\n{body}"))
}

pub fn shape_ok(value: &Value) -> bool {
    value.is_object()
        && !value
            .as_object()
            .is_some_and(|object| object.contains_key("sql") || object.contains_key("values"))
}

pub const EXECUTE_ONLY: &[&str] = &["attach_stagebackfillspecializedattachmentseffect13_5"];

pub fn planned_only(kind: &str) -> bool {
    supported(kind) && !EXECUTE_ONLY.contains(&kind)
}

pub fn plan_value(kind: &str, statement: &PosOwnerStatement) -> Option<Value> {
    if !planned_only(kind) {
        return None;
    }
    Some(serde_json::json!({"sql": statement.sql, "values": statement.values}))
}

pub fn plan_shape_ok(value: &Value) -> bool {
    value.as_object().is_some_and(|object| {
        matches!(object.get("sql"), Some(Value::String(_)))
            && matches!(object.get("values"), Some(Value::Array(_)))
    })
}

fn company_invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "POS_OWNER_WRITE_INVALID",
        "Review the POS owner write request.",
    )
}

fn resolve_company(actor: &PosActorContext, headers: &HeaderMap) -> Result<CompanyId, BusinessError> {
    require_company_header(actor, headers)?;
    actor.validate()?;
    CompanyId::new(actor.company_id.clone()).map_err(|_| company_invalid())
}

pub struct PgPosOwnerWriteBackend {
    pool: DatabasePool,
}

impl PgPosOwnerWriteBackend {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PosOwnerWriteBackend for PgPosOwnerWriteBackend {
    fn statement<'a>(&'a self, request: PosOwnerWriteRequest<'a>) -> PosOwnerWriteFuture<'a> {
        Box::pin(async move {
            let company = resolve_company(&request.actor, request.headers)?;
            let kind = request.kind.to_owned();
            let values = request.values.to_vec();
            PgUnitOfWork::new(self.pool.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let company = company.clone();
                    let kind = kind.clone();
                    let values = values.clone();
                    Box::pin(async move {
                        owner_write_statement(connection, &company, &kind, values).await
                    })
                })
                .await
                .map_err(persistence)
        })
    }

    fn execute_plan<'a>(
        &'a self,
        request: PosOwnerWriteRequest<'a>,
    ) -> PosOwnerWriteExecuteFuture<'a> {
        Box::pin(async move {
            let company = resolve_company(&request.actor, request.headers)?;
            if planned_only(request.kind) {
                let kind = request.kind.to_owned();
                let values = request.values.to_vec();
                let planned_kind = kind.clone();
                let statement = PgUnitOfWork::new(self.pool.clone())
                    .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                        let company = company.clone();
                        let kind = kind.clone();
                        let values = values.clone();
                        Box::pin(async move {
                            owner_write_statement(connection, &company, &kind, values).await
                        })
                    })
                    .await
                    .map_err(persistence)?;
                return Ok(plan_value(&planned_kind, &statement));
            }
            let value = PgPosOwnerWriteExecutor::new(self.pool.clone())
                .execute(
                    &company,
                    request.kind,
                    request.values.to_vec(),
                    request.key,
                )
                .await?;
            Ok(Some(value))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pg_sql_numbers_binds_outside_quotes_only() {
        assert_eq!(
            pg_sql("SELECT * FROM t WHERE a=? AND b='x?y' AND c=?", 2).unwrap(),
            "SELECT * FROM t WHERE a=$1 AND b='x?y' AND c=$2"
        );
        assert_eq!(
            pg_sql(r#"SELECT "weird?col" FROM t WHERE a=?"#, 1).unwrap(),
            r#"SELECT "weird?col" FROM t WHERE a=$1"#
        );
        assert!(pg_sql("SELECT * FROM t WHERE a=?", 2).is_err());
        assert!(pg_sql("LOCK TABLE t IN SHARE MODE", 0).is_ok());
        assert!(pg_sql("LOCK TABLE t IN SHARE MODE", 1).is_err());
    }

    #[test]
    fn statement_classification_separates_rows_locks_and_writes() {
        assert!(returns_rows("SELECT id FROM pos_sales WHERE id=?"));
        assert!(returns_rows("  select id FROM pos_sales"));
        assert!(returns_rows("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(returns_rows("SELECT pg_advisory_xact_lock(hashtext(?))"));
        assert!(!returns_rows("INSERT INTO pos_sales VALUES(?)"));
        assert!(!returns_rows("UPDATE pos_sales SET state=?"));
        assert!(!returns_rows("LOCK TABLE pos_sales IN SHARE MODE"));
        assert!(requires_tx("SELECT * FROM pos_sales WHERE id=? FOR UPDATE"));
        assert!(requires_tx("SELECT * FROM pos_sales WHERE id=? FOR SHARE"));
        assert!(requires_tx("SELECT pg_advisory_xact_lock(hashtextextended(?,0))"));
        assert!(requires_tx("LOCK TABLE pos_sales IN SHARE MODE"));
        assert!(requires_tx("  LOCK TABLE pos_sales IN SHARE MODE"));
        assert!(!requires_tx("SELECT id FROM pos_sales WHERE id=?"));
        assert!(!requires_tx("UPDATE pos_sales SET state=? WHERE id=?"));
    }

    #[test]
    fn bind_batch_accepts_scalars_and_text_arrays_only() {
        let query = sqlx::query(AssertSqlSafe("SELECT $1,$2,$3,$4,$5,$6"));
        assert!(bind_batch(
            query,
            &[
                Value::Null,
                Value::Bool(true),
                json!(42),
                json!(1.5),
                json!("sale-1"),
                json!(["a", "b"])
            ]
        )
        .is_ok());
        let query = sqlx::query(AssertSqlSafe("SELECT $1"));
        assert!(bind_batch(query, &[json!(["a", 1])]).is_err());
        let query = sqlx::query(AssertSqlSafe("SELECT $1"));
        assert!(bind_batch(query, &[json!([])]).is_err());
    }

    fn actor(company: &str) -> PosActorContext {
        PosActorContext::new(
            "user-1",
            "assignment-1",
            company,
            None,
            None,
            Vec::new(),
            Vec::new(),
            false,
            false,
            false,
        )
    }

    #[test]
    fn resolve_company_takes_company_from_actor_and_compares_header() {
        let mut headers = HeaderMap::new();
        assert_eq!(
            resolve_company(&actor("acme-co"), &headers).unwrap().as_str(),
            "acme-co"
        );
        headers.insert("x-erpx-context-company", "acme-co".parse().unwrap());
        assert!(resolve_company(&actor("acme-co"), &headers).is_ok());
        headers.insert("x-erpx-context-company", "other-co".parse().unwrap());
        assert_eq!(
            resolve_company(&actor("acme-co"), &headers).unwrap_err().code,
            "POS_ACTOR_SCOPE_MISMATCH"
        );
        let mut headers = HeaderMap::new();
        headers.insert("x-erpx-context-company", "a".repeat(200).parse().unwrap());
        assert!(resolve_company(&actor(&"a".repeat(200)), &headers).is_ok());
        let headers = HeaderMap::new();
        let error = resolve_company(&actor(&"é".repeat(200)), &headers).unwrap_err();
        assert_eq!(error.code, "POS_ACTOR_SESSION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        let bad = actor("bad/company");
        let error = resolve_company(&bad, &headers).unwrap_err();
        assert_eq!(error.code, "POS_ACTOR_SESSION_REQUIRED");
        assert_eq!(error.kind, FailureKind::Unauthenticated);
    }

    #[test]
    fn receipt_and_hash_bind_company_key_kind_and_values() {
        assert_eq!(receipt_id("acme-co", "key-00000001"), receipt_id("acme-co", "key-00000001"));
        assert_ne!(receipt_id("acme-co", "key-00000001"), receipt_id("other-co", "key-00000001"));
        assert_ne!(receipt_id("acme-co", "key-00000001"), receipt_id("acme-co", "key-00000002"));
        assert!(receipt_id("acme-co", "key-00000001").starts_with("pos-owner-write:"));
        assert_eq!(
            request_hash("kind-a", &[json!("a"), json!(1)]),
            request_hash("kind-a", &[json!("a"), json!(1)])
        );
        assert_ne!(
            request_hash("kind-a", &[json!("a")]),
            request_hash("kind-a", &[json!("victim")])
        );
        assert_ne!(
            request_hash("kind-a", &[json!("a")]),
            request_hash("kind-b", &[json!("a")])
        );
        assert_eq!(idempotency_conflict().code, "POS_OWNER_WRITE_IDEMPOTENCY_CONFLICT");
        assert_eq!(idempotency_conflict().kind, FailureKind::Conflict);
    }

    #[test]
    fn shape_ok_rejects_statement_leaks_and_non_objects() {
        assert!(shape_ok(&json!({"rows": []})));
        assert!(shape_ok(&json!({"affected": 1})));
        assert!(!shape_ok(&json!({"sql": "SELECT 1", "values": []})));
        assert!(!shape_ok(&json!({"values": []})));
        assert!(!shape_ok(&json!([1, 2])));
        assert!(!shape_ok(&json!("rows")));
        assert!(!shape_ok(&Value::Null));
    }

    #[test]
    fn planned_only_registry_is_every_supported_kind_except_the_execute_only_kind() {
        assert!(!planned_only(
            "attach_stagebackfillspecializedattachmentseffect13_5"
        ));
        assert!(planned_only("core_writeposregisters1_206"));
        assert!(planned_only("core_writeposreceipts1_172"));
        assert!(planned_only("pos_readposjobs1_245"));
        assert!(!planned_only("not_a_pos_owner_write"));
        for kind in crate::adapters::owner_writes::KINDS {
            assert_eq!(
                planned_only(kind),
                *kind != "attach_stagebackfillspecializedattachmentseffect13_5",
                "{kind}"
            );
        }
    }

    #[test]
    fn plan_value_returns_sql_and_values_for_planned_kinds_without_executing() {
        let statement = PosOwnerStatement {
            sql: "UPDATE pos_registers SET name=? WHERE id=?".to_owned(),
            values: vec![json!("Retail"), json!("register-1")],
        };
        let value = plan_value("core_writeposregisters3_251", &statement)
            .expect("planned kind must return its statement");
        assert_eq!(value["sql"], "UPDATE pos_registers SET name=? WHERE id=?");
        assert_eq!(value["values"], json!(["Retail", "register-1"]));
        assert!(plan_shape_ok(&value));
        assert!(!shape_ok(&value));
    }

    #[test]
    fn plan_value_returns_none_for_the_execute_kind_so_the_caller_must_execute() {
        let statement = PosOwnerStatement {
            sql: "UPDATE pos_product_images SET attachment_set_id=? WHERE id=?".to_owned(),
            values: vec![json!("set-1"), json!("image-1")],
        };
        assert!(plan_value(
            "attach_stagebackfillspecializedattachmentseffect13_5",
            &statement
        )
        .is_none());
        let executed = json!({"affected": 1});
        assert!(shape_ok(&executed));
        assert!(!plan_shape_ok(&executed));
        assert!(!plan_shape_ok(&json!({"rows": []})));
        assert!(!plan_shape_ok(&json!({"sql": "SELECT 1"})));
        assert!(!plan_shape_ok(&json!({"values": []})));
    }
}
