use crate::{
    adapters::workflow_wave3_http::{
        WorkflowWave3Backend, WorkflowWave3ExecuteBackend, WorkflowWave3ExecuteFuture,
        WorkflowWave3ExecutePlanFuture, WorkflowWave3Future, WorkflowWave3Request,
    },
    application::workflow_wave3::{WorkflowWave3Command, WorkflowWave3Port, plan_workflow_wave3},
    domain::workflow_wave3::WorkflowWave3Statement,
};
use erpx_platform_runtime_server::public::http_support::{HeaderMap, header};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::{PgArguments, PgConnection};
use sqlx::{Arguments, Column, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;

fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "WORKFLOW_WAVE3_WRITE_INVALID",
        "Review the Workflow owner write request.",
    )
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "WORKFLOW_WAVE3_UNAVAILABLE",
        "The native Workflow store is unavailable.",
    )
}

fn persistence(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

pub fn pg_sql(sql: &str) -> String {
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
    out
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
                } else if let Some(unsigned) = number.as_u64() {
                    let int = i64::try_from(unsigned).map_err(|_| invalid())?;
                    arguments.add(int).map_err(|_| invalid())?;
                } else if let Some(float) = number.as_f64().filter(|float| float.is_finite()) {
                    arguments.add(float).map_err(|_| invalid())?;
                } else {
                    return Err(invalid());
                }
            }
            Value::String(text) => arguments.add(text.clone()).map_err(|_| invalid())?,
            Value::Array(items) => {
                if items.is_empty() {
                    return Err(invalid());
                }
                if items.iter().all(|item| matches!(item, Value::String(_))) {
                    let texts: Vec<String> = items
                        .iter()
                        .map(|item| item.as_str().expect("checked string element").to_owned())
                        .collect();
                    arguments.add(texts).map_err(|_| invalid())?;
                } else if items.iter().all(|item| matches!(item, Value::Number(_))) {
                    let numbers: Vec<&serde_json::Number> = items
                        .iter()
                        .map(|item| item.as_number().expect("checked number element"))
                        .collect();
                    if numbers.iter().any(|number| {
                        number
                            .as_u64()
                            .is_some_and(|unsigned| i64::try_from(unsigned).is_err())
                    }) {
                        return Err(invalid());
                    }
                    if numbers.iter().all(|number| {
                        number.as_i64().is_some()
                            || number
                                .as_u64()
                                .is_some_and(|unsigned| i64::try_from(unsigned).is_ok())
                    }) {
                        let ints: Vec<i64> = numbers
                            .iter()
                            .map(|number| {
                                number
                                    .as_i64()
                                    .or_else(|| number.as_u64().map(|u| u as i64))
                                    .expect("checked integer element")
                            })
                            .collect();
                        arguments.add(ints).map_err(|_| invalid())?;
                    } else {
                        if numbers.iter().any(|number| {
                            number.as_i64().is_some()
                                || number
                                    .as_u64()
                                    .is_some_and(|unsigned| i64::try_from(unsigned).is_ok())
                        }) {
                            return Err(invalid());
                        }
                        let mut floats = Vec::with_capacity(numbers.len());
                        for number in &numbers {
                            match number.as_f64() {
                                Some(float) if float.is_finite() => floats.push(float),
                                _ => return Err(invalid()),
                            }
                        }
                        arguments.add(floats).map_err(|_| invalid())?;
                    }
                } else {
                    return Err(invalid());
                }
            }
            Value::Object(_) => arguments.add(value.to_string()).map_err(|_| invalid())?,
        }
    }
    Ok(arguments)
}

pub fn returns_rows(sql: &str) -> bool {
    let head = sql.trim_start().to_ascii_lowercase();
    head.starts_with("select") || head.starts_with("with")
}

fn executes_alone(sql: &str) -> bool {
    let normalized = sql.split_whitespace().collect::<Vec<_>>().join(" ");
    let tokens: Vec<String> = normalized
        .split(' ')
        .map(|token| token.to_ascii_lowercase())
        .collect();
    let mut index = 0;
    while index < tokens.len() {
        let target = match tokens[index].as_str() {
            "insert" if tokens.get(index + 1).is_some_and(|next| next.as_str() == "into") => {
                tokens.get(index + 2)
            }
            "delete" if tokens.get(index + 1).is_some_and(|next| next.as_str() == "from") => {
                tokens.get(index + 2)
            }
            "update" if !tokens.get(index + 1).is_some_and(|next| next.as_str() == "of") => {
                tokens.get(index + 1)
            }
            _ => None,
        };
        if let Some(target) = target {
            let name = target
                .split('(')
                .next()
                .unwrap_or_default()
                .trim_matches(|character| character == '"' || character == ',');
            if !matches!(name, "command_receipts" | "audit_events" | "outbox_events") {
                return false;
            }
        }
        index += 1;
    }
    true
}

fn caller_unit_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Forbidden,
        "WORKFLOW_WAVE3_CALLER_UNIT_REQUIRED",
        "Execute this Workflow transition on the caller's unit with its durable receipt, audit and outbox.",
    )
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
                return Ok(Value::from(float));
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

pub fn row_to_json(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let mut object = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name().to_owned();
        let value = cell(row, column)?;
        object.insert(name, value);
    }
    Ok(Value::Object(object))
}

pub async fn execute_workflow_wave3_statement(
    connection: &mut PgConnection,
    statement: &WorkflowWave3Statement,
) -> Result<Value, BusinessError> {
    let arguments = bind_values(&statement.values)?;
    let sql = pg_sql(&statement.sql);
    if returns_rows(&statement.sql) {
        let rows = sqlx::query_with(sqlx::AssertSqlSafe(sql), arguments)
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
        let result = sqlx::query_with(sqlx::AssertSqlSafe(sql), arguments)
            .execute(&mut *connection)
            .await
            .map_err(|_| unavailable())?;
        Ok(serde_json::json!({"affected": result.rows_affected()}))
    }
}

pub async fn execute_workflow_wave3(
    connection: &mut PgConnection,
    command: &WorkflowWave3Command,
) -> Result<Value, PgTransactionError<BusinessError>> {
    let statement = plan_workflow_wave3(command).map_err(PgTransactionError::Business)?;
    execute_workflow_wave3_statement(connection, &statement)
        .await
        .map_err(PgTransactionError::Business)
}

pub async fn workflow_wave3_statement(
    connection: &mut PgConnection,
    command: &WorkflowWave3Command,
) -> Result<WorkflowWave3Statement, PgTransactionError<BusinessError>> {
    let _ = connection;
    plan_workflow_wave3(command).map_err(PgTransactionError::Business)
}

pub struct PgWorkflowWave3Executor {
    pool: DatabasePool,
}

impl PgWorkflowWave3Executor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub async fn execute(&self, command: &WorkflowWave3Command) -> Result<Value, BusinessError> {
        let statement = plan_workflow_wave3(command)?;
        if !executes_alone(&statement.sql) {
            return Err(caller_unit_required());
        }
        PgUnitOfWork::new(self.pool.clone())
            .run(TransactionOptions::default(), move |connection| {
                let statement = statement.clone();
                Box::pin(async move {
                    execute_workflow_wave3_statement(connection, &statement)
                        .await
                        .map_err(PgTransactionError::Business)
                })
            })
            .await
            .map_err(persistence)
    }
}

fn unique_header(headers: &HeaderMap, name: header::HeaderName) -> Result<String, BusinessError> {
    let mut values = headers.get_all(name).iter();
    let first = values
        .next()
        .and_then(|value| std::str::from_utf8(value.as_bytes()).ok())
        .ok_or_else(invalid)?
        .to_owned();
    if values.next().is_some() {
        return Err(invalid());
    }
    Ok(first)
}

fn unauthenticated() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "WORKFLOW_WAVE3_UNAUTHENTICATED",
        "Sign in with a current work context.",
    )
}

fn actor_context_of(request: &WorkflowWave3Request) -> Result<(), BusinessError> {
    for name in ["x-erpx-context-user", "x-erpx-context-assignment"] {
        let value = unique_header(request.headers, header::HeaderName::from_static(name))
            .map_err(|_| unauthenticated())?;
        if value.is_empty() || value.chars().count() > 200 {
            return Err(unauthenticated());
        }
    }
    Ok(())
}

fn verify_company_binds(
    statement: &WorkflowWave3Statement,
    company: &str,
) -> Result<(), BusinessError> {
    for index in crate::domain::workflow_wave3::company_bind_indices(&statement.sql) {
        let bound = statement
            .values
            .get(index - 1)
            .and_then(Value::as_str)
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Forbidden,
                    "WORKFLOW_WAVE3_TENANT_MISMATCH",
                    "The command belongs to another Company.",
                )
            })?;
        if bound != company {
            return Err(BusinessError::new(
                FailureKind::Forbidden,
                "WORKFLOW_WAVE3_TENANT_MISMATCH",
                "The command belongs to another Company.",
            ));
        }
    }
    Ok(())
}

fn company_header(request: &WorkflowWave3Request) -> Result<String, BusinessError> {
    let company = unique_header(
        request.headers,
        header::HeaderName::from_static("x-erpx-context-company"),
    )?;
    if company.is_empty() || company.chars().count() > 200 {
        return Err(invalid());
    }
    Ok(company)
}

fn scope_of(request: &WorkflowWave3Request) -> Result<String, BusinessError> {
    let name: &'static str = if request.holding_slug.is_empty() {
        "x-erpx-context-company"
    } else {
        "x-erpx-context-holding"
    };
    let scope = unique_header(request.headers, header::HeaderName::from_static(name))?;
    if scope.is_empty() || scope.chars().count() > 200 {
        return Err(invalid());
    }
    Ok(scope)
}

fn command_of(request: &WorkflowWave3Request) -> WorkflowWave3Command {
    WorkflowWave3Command {
        kind: request.kind.to_owned(),
        values: request.values.to_vec(),
        now: request.now,
    }
}

impl WorkflowWave3Backend for PgWorkflowWave3Executor {
    fn statement<'a>(&'a self, request: WorkflowWave3Request<'a>) -> WorkflowWave3Future<'a> {
        Box::pin(async move {
            scope_of(&request)?;
            actor_context_of(&request)?;
            let statement = plan_workflow_wave3(&command_of(&request))?;
            verify_company_binds(&statement, &company_header(&request)?)?;
            Ok(statement)
        })
    }

    fn execute_plan<'a>(
        &'a self,
        request: WorkflowWave3Request<'a>,
    ) -> WorkflowWave3ExecutePlanFuture<'a> {
        Box::pin(async move {
            scope_of(&request)?;
            actor_context_of(&request)?;
            let command = command_of(&request);
            let statement = plan_workflow_wave3(&command)?;
            verify_company_binds(&statement, &company_header(&request)?)?;
            self.execute(&command).await.map(Some)
        })
    }
}

impl WorkflowWave3ExecuteBackend for PgWorkflowWave3Executor {
    fn execute<'a>(
        &'a self,
        _kind: &'a str,
        _values: &'a [Value],
        _now: i64,
        _key: &'a str,
    ) -> WorkflowWave3ExecuteFuture<'a> {
        Box::pin(async move {
            Err(BusinessError::new(
                FailureKind::Forbidden,
                "WORKFLOW_WAVE3_AUTHORITY_REQUIRED",
                "The wave3 execute backend requires a validated actor context.",
            ))
        })
    }
}

impl WorkflowWave3Port for PgWorkflowWave3Executor {
    fn statement<'a>(
        &'a self,
        command: &'a WorkflowWave3Command,
    ) -> std::pin::Pin<
        Box<
            dyn std::future::Future<Output = Result<WorkflowWave3Statement, BusinessError>>
                + Send
                + 'a,
        >,
    > {
        Box::pin(async move { plan_workflow_wave3(command) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pg_sql_numbers_placeholders_outside_literals() {
        assert_eq!(
            pg_sql("SELECT '?' , ?::text, \"a?b\", (?,?)"),
            "SELECT '?' , $1::text, \"a?b\", ($2,$3)"
        );
        assert_eq!(pg_sql("SELECT 'it''s ?', ?"), "SELECT 'it''s ?', $1");
        assert_eq!(pg_sql("UPDATE t SET x=?"), "UPDATE t SET x=$1");
    }

    #[test]
    fn bind_values_accept_scalars_and_owner_arrays() {
        assert!(
            bind_values(&[
                Value::Null,
                Value::Bool(true),
                json!(42),
                json!(-7),
                json!(1.5),
                json!("company-1"),
                json!(["a", "b"]),
                json!([1, 2]),
                json!([1.5, 2.5]),
                json!({"a": 1}),
            ])
            .is_ok()
        );
    }

    #[test]
    fn bind_values_rejects_unbindable_numbers_and_arrays() {
        assert!(bind_values(&[json!(u64::MAX)]).is_err());
        assert!(bind_values(&[json!([1, u64::MAX])]).is_err());
        assert!(bind_values(&[json!([9007199254740993u64, 1.5])]).is_err());
        assert!(bind_values(&[json!([1.5, 2])]).is_err());
        assert!(bind_values(&[json!([])]).is_err());
        assert!(bind_values(&[json!(["a", 1])]).is_err());
        assert!(bind_values(&[json!([true])]).is_err());
        assert!(bind_values(&[json!([[1]])]).is_err());
    }

    #[test]
    fn planned_statement_converts_with_exact_bind_count() {
        let command = WorkflowWave3Command {
            kind: crate::domain::workflow_wave3::COMMAND_RECEIPT.to_owned(),
            values: vec![
                json!("key-00001"),
                json!("flow.assign"),
                json!("user-1"),
                json!("f".repeat(64)),
                json!("record-1"),
                json!("{}"),
                json!(42),
                json!("{}"),
            ],
            now: 42,
        };
        let statement = plan_workflow_wave3(&command).unwrap();
        let converted = pg_sql(&statement.sql);
        assert!(!converted.contains('?'), "{converted}");
        for index in 1..=statement.values.len() {
            assert!(converted.contains(&format!("${index}")), "{converted}");
        }
        assert!(!returns_rows(&statement.sql));
    }

    #[test]
    fn row_returning_classification_covers_select_and_with() {
        assert!(returns_rows("SELECT 1"));
        assert!(returns_rows("  select id from t"));
        assert!(returns_rows("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(!returns_rows("UPDATE t SET x=1"));
        assert!(!returns_rows("INSERT INTO t VALUES(1) RETURNING id"));
    }

    #[test]
    fn standalone_execution_allows_reads_and_durable_ledger_only() {
        assert!(executes_alone(
            "SELECT id FROM approval_instances WHERE company_id=?"
        ));
        assert!(executes_alone("LOCK TABLE approval_instances IN SHARE MODE"));
        assert!(executes_alone(
            "INSERT INTO command_receipts(command_id) VALUES(?)"
        ));
        assert!(executes_alone("INSERT INTO audit_events(id) VALUES(?)"));
        assert!(executes_alone("INSERT INTO outbox_events(id) VALUES(?)"));
        assert!(executes_alone(
            "WITH candidates AS MATERIALIZED (SELECT id FROM outbox_events FOR UPDATE OF e SKIP LOCKED) UPDATE outbox_events SET claim_until=? RETURNING id"
        ));
        assert!(!executes_alone(
            "UPDATE approval_instances SET state=? WHERE id=?"
        ));
        assert!(!executes_alone(
            "INSERT INTO approval_decisions(id) VALUES(?)"
        ));
        assert!(!executes_alone("DELETE FROM approval_steps WHERE id=?"));
    }

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut headers = HeaderMap::new();
        for (name, value) in pairs {
            headers.insert(
                header::HeaderName::from_static(name),
                header::HeaderValue::from_str(value).unwrap(),
            );
        }
        headers
    }

    fn request<'a>(
        headers: &'a HeaderMap,
        holding_slug: &'a str,
        values: &'a [Value],
    ) -> WorkflowWave3Request<'a> {
        WorkflowWave3Request {
            host: "acme.example.test",
            holding_slug,
            headers,
            kind: crate::domain::workflow_wave3::COMMAND_RECEIPT,
            values,
            now: 42,
            key: "key-00001",
        }
    }

    fn dead_executor() -> PgWorkflowWave3Executor {
        use erpx_platform_runtime_server::public::postgres::{DatabaseConfig, connect_pool_lazy};
        let config = DatabaseConfig::from_url("postgres://127.0.0.1:1/erpx").unwrap();
        let pool = connect_pool_lazy(
            &config,
            erpx_platform_runtime_server::public::postgres::PoolLimits {
                max_connections: 1,
                acquire_timeout: std::time::Duration::from_millis(200),
            },
        )
        .unwrap();
        PgWorkflowWave3Executor::new(pool)
    }

    #[test]
    fn scope_resolves_company_or_holding_header() {
        let company = headers(&[("x-erpx-context-company", "company-1")]);
        assert_eq!(
            scope_of(&request(&company, "", &updater_command())).unwrap(),
            "company-1"
        );
        let holding = headers(&[("x-erpx-context-holding", "acme")]);
        assert_eq!(
            scope_of(&request(&holding, "acme", &updater_command())).unwrap(),
            "acme"
        );
        assert!(scope_of(&request(&company, "acme", &updater_command())).is_err());
        let empty = headers(&[]);
        assert!(scope_of(&request(&empty, "", &updater_command())).is_err());
    }

    #[test]
    fn scope_rejects_duplicate_and_oversized_headers() {
        let mut duplicate = headers(&[("x-erpx-context-company", "company-1")]);
        duplicate.append(
            header::HeaderName::from_static("x-erpx-context-company"),
            header::HeaderValue::from_static("company-2"),
        );
        assert!(scope_of(&request(&duplicate, "", &updater_command())).is_err());
        let oversized = headers(&[("x-erpx-context-company", &"c".repeat(201))]);
        assert!(scope_of(&request(&oversized, "", &updater_command())).is_err());
        let at_limit = headers(&[("x-erpx-context-company", &"c".repeat(200))]);
        assert!(scope_of(&request(&at_limit, "", &updater_command())).is_ok());
        let unicode_at_limit = headers(&[("x-erpx-context-company", &"é".repeat(200))]);
        assert!(scope_of(&request(&unicode_at_limit, "", &updater_command())).is_ok());
        let unicode_over_limit = headers(&[("x-erpx-context-company", &"é".repeat(201))]);
        assert!(scope_of(&request(&unicode_over_limit, "", &updater_command())).is_err());
    }

    #[tokio::test]
    async fn statement_requires_scope_header() {
        let executor = dead_executor();
        let values = updater_command();
        let scoped = headers(&[
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-assignment", "assignment-1"),
        ]);
        let statement = <PgWorkflowWave3Executor as WorkflowWave3Backend>::statement(
            &executor,
            request(&scoped, "", &values),
        )
        .await
        .unwrap();
        assert!(!statement.sql.is_empty());
        let unscoped = headers(&[]);
        let error = <PgWorkflowWave3Executor as WorkflowWave3Backend>::statement(
            &executor,
            request(&unscoped, "", &values),
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "WORKFLOW_WAVE3_WRITE_INVALID");
    }

    #[tokio::test]
    async fn execute_plan_dead_pool_is_unavailable_not_planned() {
        let executor = dead_executor();
        let values = updater_command();
        let scoped = headers(&[
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-assignment", "assignment-1"),
        ]);
        let error = executor
            .execute_plan(request(&scoped, "", &values))
            .await
            .unwrap_err();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "WORKFLOW_WAVE3_UNAVAILABLE");
        let error = <PgWorkflowWave3Executor as WorkflowWave3ExecuteBackend>::execute(
            &executor,
            crate::domain::workflow_wave3::COMMAND_RECEIPT,
            &values,
            42,
            "key-00001",
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "WORKFLOW_WAVE3_AUTHORITY_REQUIRED");
    }

    #[tokio::test]
    async fn execute_plan_rejects_company_bind_outside_scope() {
        let executor = dead_executor();
        let scoped = headers(&[
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-assignment", "assignment-1"),
        ]);
        let other_company = vec![json!("company-2")];
        let mut scoped_request = request(&scoped, "", &other_company);
        scoped_request.kind = crate::domain::workflow_wave3::WF_NATIVE_FLOW_ROUTES_BY_COMPANY;
        let error = executor.execute_plan(scoped_request).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "WORKFLOW_WAVE3_TENANT_MISMATCH");
        let unscoped = headers(&[("x-erpx-context-company", "company-1")]);
        let updater = updater_command();
        let mut unscoped_request = request(&unscoped, "", &updater);
        unscoped_request.kind = crate::domain::workflow_wave3::WF_NATIVE_FLOW_ROUTES_BY_COMPANY;
        let error = executor.execute_plan(unscoped_request).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Unauthenticated);
        assert_eq!(error.code, "WORKFLOW_WAVE3_UNAUTHENTICATED");
    }

    #[tokio::test]
    async fn statement_and_execute_plan_reject_company_bind_outside_company_header() {
        let executor = dead_executor();
        let scoped = headers(&[
            ("x-erpx-context-holding", "acme"),
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-assignment", "assignment-1"),
        ]);
        let other_company = vec![json!("company-2")];
        let mut statement_request = request(&scoped, "acme", &other_company);
        statement_request.kind = crate::domain::workflow_wave3::WF_NATIVE_FLOW_ROUTES_BY_COMPANY;
        let error = <PgWorkflowWave3Executor as WorkflowWave3Backend>::statement(
            &executor,
            statement_request,
        )
        .await
        .unwrap_err();
        assert_eq!(error.code, "WORKFLOW_WAVE3_TENANT_MISMATCH");
        let mut second_request = request(&scoped, "acme", &other_company);
        second_request.kind = crate::domain::workflow_wave3::WF_NATIVE_FLOW_ROUTES_BY_COMPANY;
        let error = executor.execute_plan(second_request).await.unwrap_err();
        assert_eq!(error.code, "WORKFLOW_WAVE3_TENANT_MISMATCH");
    }

    #[tokio::test]
    async fn application_port_plans_supported_kind_without_pool() {
        let executor = dead_executor();
        let command = WorkflowWave3Command {
            kind: crate::domain::workflow_wave3::COMMAND_RECEIPT.to_owned(),
            values: updater_command(),
            now: 42,
        };
        let statement =
            <PgWorkflowWave3Executor as WorkflowWave3Port>::statement(&executor, &command)
                .await
                .unwrap();
        let planned = plan_workflow_wave3(&command).unwrap();
        assert_eq!(statement.sql, planned.sql);
        assert_eq!(statement.values, planned.values);
    }

    #[tokio::test]
    async fn application_port_refuses_unsupported_kind() {
        let executor = dead_executor();
        let command = WorkflowWave3Command {
            kind: "workflow.unknown".to_owned(),
            values: Vec::new(),
            now: 42,
        };
        let error = <PgWorkflowWave3Executor as WorkflowWave3Port>::statement(&executor, &command)
            .await
            .unwrap_err();
        assert_eq!(error.code, "WORKFLOW_WAVE3_WRITE_INVALID");
    }

    #[tokio::test]
    async fn execute_plan_refuses_transition_without_caller_unit_ledger() {
        let executor = dead_executor();
        let scoped = headers(&[
            ("x-erpx-context-company", "company-1"),
            ("x-erpx-context-user", "user-1"),
            ("x-erpx-context-assignment", "assignment-1"),
        ]);
        let transition = vec![json!(42), json!("expense"), json!("record-1")];
        let mut transition_request = request(&scoped, "", &transition);
        transition_request.kind = crate::domain::workflow_wave3::WF_OPENAPPROVAL;
        let error = executor.execute_plan(transition_request).await.unwrap_err();
        assert_eq!(error.kind, FailureKind::Forbidden);
        assert_eq!(error.code, "WORKFLOW_WAVE3_CALLER_UNIT_REQUIRED");
    }

    fn updater_command() -> Vec<Value> {
        vec![
            json!("key-00001"),
            json!("flow.assign"),
            json!("user-1"),
            json!("f".repeat(64)),
            json!("record-1"),
            json!("{}"),
            json!(42),
            json!("{}"),
        ]
    }
}
