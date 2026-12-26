use super::files_wave1b_http::{
    FilesPlanExecuteFuture, FilesPlanExecutePort, FilesPlanExecuteRequest,
};
use crate::domain::files_wave1b::is_read;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::PgArguments;
use sqlx::query::Query;
use sqlx::{AssertSqlSafe, Column, PgConnection, Row, TypeInfo};

pub const MAX_ROWS: usize = 5000;
pub const METADATA_MAX_ROWS: usize = 10_000;
pub const METADATA_MAX_BYTES: usize = 2 * 1024 * 1024;

pub fn invalid() -> BusinessError {
    BusinessError::new(
        FailureKind::InvalidInput,
        "FILES_PLAN_EXECUTE_INVALID",
        "Use one executable planned Files read.",
    )
}

pub fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "FILES_PLAN_EXECUTE_UNAVAILABLE",
        "The Files plan execution is unavailable.",
    )
}

fn words(sql: &str) -> Vec<String> {
    sql.to_ascii_uppercase()
        .split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

fn head_is(sql: &str, keyword: &str) -> bool {
    let head = sql.trim_start();
    head.get(..keyword.len())
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case(keyword))
        && head[keyword.len()..]
            .chars()
            .next()
            .is_none_or(|character| !(character.is_ascii_alphanumeric() || character == '_'))
}

pub fn returns_rows(sql: &str) -> bool {
    head_is(sql, "select") || head_is(sql, "with")
}

pub fn holds_transaction_lock(sql: &str) -> bool {
    let words = words(sql);
    words.iter().any(|word| word.contains("PG_ADVISORY"))
        || words.windows(2).any(|pair| {
            (pair[0] == "FOR"
                && matches!(pair[1].as_str(), "UPDATE" | "SHARE" | "NO" | "KEY"))
                || (pair[0] == "LOCK" && pair[1] == "TABLE")
        })
}

fn writes_rows(sql: &str) -> bool {
    words(sql)
        .iter()
        .any(|word| matches!(word.as_str(), "INSERT" | "UPDATE" | "DELETE" | "MERGE"))
}

pub fn executable_read(kind: &str, sql: &str) -> bool {
    is_read(kind) && returns_rows(sql) && !holds_transaction_lock(sql) && !writes_rows(sql)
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

type BoundQuery<'q> = Query<'q, sqlx::Postgres, PgArguments>;

fn bind(query: BoundQuery<'_>, value: Value) -> Result<BoundQuery<'_>, BusinessError> {
    match value {
        Value::Null => Ok(query.bind(Option::<&str>::None)),
        Value::Bool(flag) => Ok(query.bind(flag)),
        Value::Number(number) => {
            if let Some(integer) = number.as_i64() {
                Ok(query.bind(integer))
            } else if let Some(integer) = number.as_u64().filter(|v| *v <= i64::MAX as u64) {
                Ok(query.bind(integer as i64))
            } else if let Some(number) = number.as_f64().filter(|v| v.is_finite()) {
                Ok(query.bind(number))
            } else {
                Err(invalid())
            }
        }
        Value::String(text) => Ok(query.bind(text)),
        Value::Array(items) => {
            if items.is_empty() {
                return Err(invalid());
            }
            if items.iter().all(|item| matches!(item, Value::String(_))) {
                let texts: Vec<String> = items
                    .iter()
                    .map(|item| item.as_str().unwrap_or_default().to_owned())
                    .collect();
                Ok(query.bind(texts))
            } else if items.iter().all(|item| matches!(item, Value::Number(_))) {
                let mut integers = Vec::with_capacity(items.len());
                for item in items {
                    match item.as_i64() {
                        Some(integer) => integers.push(integer),
                        None => return Err(invalid()),
                    }
                }
                Ok(query.bind(integers))
            } else {
                Err(invalid())
            }
        }
        Value::Object(_) => Ok(query.bind(value.to_string())),
    }
}

fn bind_batch(
    mut query: BoundQuery<'_>,
    values: Vec<Value>,
) -> Result<BoundQuery<'_>, BusinessError> {
    for value in values {
        query = bind(query, value)?;
    }
    Ok(query)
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

pub fn row_to_json(row: &sqlx::postgres::PgRow) -> Result<Value, BusinessError> {
    let mut object = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name();
        let value = cell(row, column)?;
        object.insert(name.to_owned(), value);
    }
    Ok(Value::Object(object))
}

fn is_metadata_plan(sql: &str) -> bool {
    match crate::domain::files_wave1b::sql(crate::domain::files_wave1b::RD_FILES_ORPHAN_COLUMNS) {
        Some(registered) => question_form(registered) == sql || registered == sql,
        None => false,
    }
}

fn row_limit(sql: &str) -> usize {
    if is_metadata_plan(sql) {
        METADATA_MAX_ROWS
    } else {
        MAX_ROWS
    }
}

fn validate_metadata_rows(rows: &[Value]) -> Result<(), BusinessError> {
    if rows.len() > METADATA_MAX_ROWS {
        return Err(unavailable());
    }
    for row in rows {
        let object = match row.as_object() {
            Some(object) if object.len() == 2 => object,
            _ => return Err(unavailable()),
        };
        for key in ["table_name", "column_name"] {
            match object.get(key) {
                Some(Value::String(text)) if !text.is_empty() => {}
                _ => return Err(unavailable()),
            }
        }
    }
    if serde_json::to_vec(rows).map_err(|_| unavailable())?.len() > METADATA_MAX_BYTES {
        return Err(unavailable());
    }
    Ok(())
}

pub async fn execute_plan_statement(
    connection: &mut PgConnection,
    sql: &str,
    values: &[Value],
) -> Result<Value, BusinessError> {
    if !returns_rows(sql) || holds_transaction_lock(sql) || writes_rows(sql) {
        return Err(invalid());
    }
    let metadata = is_metadata_plan(sql);
    let limit = row_limit(sql);
    let sql = pg_sql(sql, values.len())?;
    let query = bind_batch(sqlx::query(AssertSqlSafe(sql)), values.to_vec())?;
    let rows = query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    if rows.len() > limit {
        return Err(unavailable());
    }
    let rows = rows
        .iter()
        .map(row_to_json)
        .collect::<Result<Vec<_>, _>>()?;
    if metadata {
        validate_metadata_rows(&rows)?;
    }
    Ok(serde_json::json!({"rows": rows}))
}

fn question_form(statement: &str) -> String {
    let mut out = String::with_capacity(statement.len());
    let mut chars = statement.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '$' {
            out.push(ch);
            continue;
        }
        while matches!(chars.peek(), Some(next) if next.is_ascii_digit()) {
            chars.next();
        }
        out.push('?');
    }
    out
}

fn registered_sql_matches(kind: &str, sql: &str, company: &str) -> bool {
    if kind == crate::domain::files_wave1b::RD_FILES_ORPHAN_REFERENCE {
        return crate::domain::files_wave1b::ORPHAN_REFERENCE_PAIRS
            .iter()
            .flat_map(|(table, columns)| {
                columns
                    .iter()
                    .filter_map(move |column| {
                        crate::domain::files_wave1b::orphan_reference_sql(table, column, company)
                    })
            })
            .any(|registered| question_form(&registered) == sql);
    }
    match crate::domain::files_wave1b::sql(kind) {
        Some(registered) => question_form(registered) == sql,
        None => false,
    }
}

pub struct PgFilesPlanExecutor {
    pool: DatabasePool,
}

impl PgFilesPlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    pub fn executes_read(kind: &str, sql: &str) -> bool {
        executable_read(kind, sql)
    }
}

impl FilesPlanExecutePort for PgFilesPlanExecutor {
    fn execute_plan<'a>(
        &'a self,
        request: FilesPlanExecuteRequest<'a>,
    ) -> FilesPlanExecuteFuture<'a> {
        Box::pin(async move {
            if request.host.is_empty()
                || request.holding_slug.is_empty()
                || !executable_read(request.kind, request.sql)
            {
                return Err(invalid());
            }
            pg_sql(request.sql, request.values.len())?;
            let company = super::files_wave1b_http::unique_header(
                request.headers,
                erpx_platform_runtime_server::public::http_support::HeaderName::from_static(
                    "x-erpx-context-company",
                ),
            )?
            .filter(|value| !value.is_empty())
            .ok_or_else(invalid)?;
            if !registered_sql_matches(request.kind, request.sql, company) {
                return Err(invalid());
            }
            let indexes = crate::domain::files_wave1b::company_bind_indexes(request.sql);
            if !crate::application::files_wave1b::company_binds_match(
                request.values,
                &indexes,
                company,
            ) {
                return Err(invalid());
            }
            let mut connection = self.pool.raw().acquire().await.map_err(|_| unavailable())?;
            let value =
                execute_plan_statement(&mut connection, request.sql, request.values).await?;
            Ok(value["rows"].clone())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::files_wave1b::RD_FILES_SET_BY_ID;

    #[test]
    fn pg_sql_renumbers_binds_outside_quotes_only() {
        assert_eq!(
            pg_sql("SELECT * FROM t WHERE a=? AND b='?' AND c=?", 2).unwrap(),
            "SELECT * FROM t WHERE a=$1 AND b='?' AND c=$2"
        );
        assert_eq!(pg_sql("SELECT 1", 0).unwrap(), "SELECT 1");
        assert!(pg_sql("SELECT * FROM t WHERE a=?", 2).is_err());
        assert!(pg_sql("SELECT * FROM t WHERE a=? AND b=?", 1).is_err());
    }

    #[test]
    fn classification_accepts_only_plain_owner_reads() {
        assert!(returns_rows("SELECT * FROM attachment_sets"));
        assert!(returns_rows("  select id FROM attachments"));
        assert!(returns_rows("WITH x AS (SELECT 1) SELECT * FROM x"));
        assert!(!returns_rows("EXISTS(SELECT 1 FROM attachment_sets)"));
        assert!(!returns_rows("UPDATE attachment_sets SET state=?"));
        assert!(executable_read(
            RD_FILES_SET_BY_ID,
            "SELECT * FROM attachment_sets WHERE id=?"
        ));
        assert!(executable_read(
            crate::domain::files_wave1b::RD_FILES_ORPHAN_REFERENCE,
            "SELECT candidate.key FROM attachments source"
        ));
        assert!(!executable_read(
            RD_FILES_SET_BY_ID,
            "SELECT * FROM attachment_sets WHERE id=? FOR UPDATE"
        ));
        assert!(!executable_read(
            crate::domain::files_wave1b::RD_FILES_ADVISORY,
            "SELECT pg_advisory_xact_lock(hashtextextended(?,0))"
        ));
        assert!(!executable_read("SR_001", "SELECT * FROM attachment_sets"));
        assert!(!executable_read(
            "files_guard_social_publish_image",
            "INSERT INTO command_assertions(command_id,step,ok) VALUES(?,?,CASE WHEN (SELECT true) THEN 1 ELSE 0 END)"
        ));
        assert!(!executable_read(
            RD_FILES_SET_BY_ID,
            "WITH gone AS (DELETE FROM attachment_sets WHERE id=? RETURNING id) SELECT id FROM gone"
        ));
        assert!(!executable_read(
            RD_FILES_SET_BY_ID,
            "SELECT id FROM attachment_sets WHERE id=? ON CONFLICT DO UPDATE SET state=?"
        ));
    }

    fn lazy_executor() -> PgFilesPlanExecutor {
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
        PgFilesPlanExecutor::new(pool)
    }

    #[test]
    fn registered_reads_classify_by_lock_only() {
        let mut locked = 0_usize;
        for (kind, sql) in crate::domain::files_wave1b::READS {
            if holds_transaction_lock(sql) {
                locked += 1;
                assert!(!PgFilesPlanExecutor::executes_read(kind, sql), "{kind}");
            } else {
                assert!(PgFilesPlanExecutor::executes_read(kind, sql), "{kind}");
            }
        }
        assert!(locked > 0);
        assert!(PgFilesPlanExecutor::executes_read(
            crate::domain::files_wave1b::RD_FILES_ORPHAN_REFERENCE,
            "SELECT candidate.key FROM attachments source"
        ));
        for kind in ["SR_001", "SR_056", "", "files_guard_social_publish_image"] {
            assert!(
                !PgFilesPlanExecutor::executes_read(kind, "SELECT * FROM attachment_sets"),
                "{kind}"
            );
        }
    }

    #[tokio::test]
    async fn executor_rejects_forged_kinds_and_writes_before_the_pool() {
        use crate::adapters::files_wave1b_http::{
            FilesPlanExecutePort, FilesPlanExecuteRequest,
        };
        use erpx_platform_runtime_server::public::http_support::{
            HeaderMap, HeaderName, HeaderValue,
        };
        let executor = lazy_executor();
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("company-1"),
        );
        let cases: [(&str, &str, Vec<Value>); 5] = [
            (
                "SR_001",
                "SELECT * FROM attachment_sets WHERE id=? AND company_id=?",
                vec![Value::String("set-1".into()), Value::String("company-1".into())],
            ),
            (
                RD_FILES_SET_BY_ID,
                "SELECT * FROM attachment_sets WHERE id=? AND company_id=? FOR UPDATE",
                vec![Value::String("set-1".into()), Value::String("company-1".into())],
            ),
            (
                RD_FILES_SET_BY_ID,
                "INSERT INTO attachment_sets(id,company_id) VALUES(?,?)",
                vec![Value::String("set-1".into()), Value::String("company-1".into())],
            ),
            (
                RD_FILES_SET_BY_ID,
                "WITH gone AS (DELETE FROM attachment_sets WHERE id=? RETURNING id) SELECT id FROM gone",
                vec![Value::String("set-1".into())],
            ),
            (
                RD_FILES_SET_BY_ID,
                "SELECT * FROM attachment_sets WHERE id=? AND company_id=?",
                vec![Value::String("set-1".into())],
            ),
        ];
        for (kind, sql, values) in &cases {
            let error = executor
                .execute_plan(FilesPlanExecuteRequest {
                    host: "acme.example.test",
                    holding_slug: "acme",
                    headers: &headers,
                    kind,
                    sql,
                    values,
                })
                .await
                .unwrap_err();
            assert_eq!(error.code, "FILES_PLAN_EXECUTE_INVALID", "{kind} {sql}");
        }
    }

    #[tokio::test]
    async fn executor_requires_tenant_scope_before_the_pool() {
        use crate::adapters::files_wave1b_http::{
            FilesPlanExecutePort, FilesPlanExecuteRequest,
        };
        use erpx_platform_runtime_server::public::http_support::{
            HeaderMap, HeaderName, HeaderValue,
        };
        let executor = lazy_executor();
        let mut headers = HeaderMap::new();
        headers.insert(
            HeaderName::from_static("x-erpx-context-company"),
            HeaderValue::from_static("company-1"),
        );
        let values = vec![
            Value::String("set-1".into()),
            Value::String("company-1".into()),
        ];
        for (host, holding_slug) in [("", "acme"), ("acme.example.test", ""), ("", "")] {
            let error = executor
                .execute_plan(FilesPlanExecuteRequest {
                    host,
                    holding_slug,
                    headers: &headers,
                    kind: RD_FILES_SET_BY_ID,
                    sql: "SELECT * FROM attachment_sets WHERE id=? AND company_id=?",
                    values: &values,
                })
                .await
                .unwrap_err();
            assert_eq!(error.code, "FILES_PLAN_EXECUTE_INVALID", "{host} {holding_slug}");
        }
    }

    #[test]
    fn metadata_limit_applies_only_to_the_exact_orphan_columns_plan() {
        let registered =
            crate::domain::files_wave1b::sql(crate::domain::files_wave1b::RD_FILES_ORPHAN_COLUMNS)
                .unwrap();
        let exact = question_form(registered);
        assert_eq!(MAX_ROWS, 5000);
        assert_eq!(METADATA_MAX_ROWS, 10_000);
        assert!(METADATA_MAX_ROWS > 6804 && 6804 > MAX_ROWS);
        assert!(is_metadata_plan(registered));
        assert!(is_metadata_plan(&exact));
        assert_eq!(row_limit(registered), METADATA_MAX_ROWS);
        assert_eq!(row_limit(&exact), METADATA_MAX_ROWS);
        for variant in [
            format!("{} ", exact),
            format!("{};", exact),
            format!("{} LIMIT 10000", exact),
            format!("{} OFFSET 5000", exact),
            exact.to_ascii_lowercase(),
            "SELECT table_name,column_name FROM information_schema.columns".to_owned(),
            String::new(),
        ] {
            assert!(!is_metadata_plan(&variant), "{variant}");
            assert_eq!(row_limit(&variant), MAX_ROWS, "{variant}");
        }
        let generic = question_form(crate::domain::files_wave1b::sql(RD_FILES_SET_BY_ID).unwrap());
        assert!(!is_metadata_plan(&generic));
        assert_eq!(row_limit(&generic), MAX_ROWS);
        assert_eq!(
            row_limit("SELECT * FROM attachment_sets WHERE id=?"),
            MAX_ROWS
        );
    }

    #[test]
    fn metadata_rows_accept_leased_scale_and_fail_closed_on_overflow() {
        let leased: Vec<Value> = (0..6804)
            .map(|index| {
                serde_json::json!({
                    "table_name": format!("table-{index}"),
                    "column_name": format!("column-{index}"),
                })
            })
            .collect();
        assert!(validate_metadata_rows(&leased).is_ok());
        assert!(validate_metadata_rows(&[]).is_ok());

        let over_rows: Vec<Value> = (0..=METADATA_MAX_ROWS)
            .map(|index| {
                serde_json::json!({
                    "table_name": format!("table-{index}"),
                    "column_name": format!("column-{index}"),
                })
            })
            .collect();
        assert_eq!(
            validate_metadata_rows(&over_rows).unwrap_err().code,
            "FILES_PLAN_EXECUTE_UNAVAILABLE"
        );

        let over_bytes = vec![serde_json::json!({
            "table_name": "table",
            "column_name": "x".repeat(METADATA_MAX_BYTES),
        })];
        assert_eq!(
            validate_metadata_rows(&over_bytes).unwrap_err().code,
            "FILES_PLAN_EXECUTE_UNAVAILABLE"
        );
    }

    #[test]
    fn metadata_rows_reject_untyped_shapes_without_truncation() {
        for rows in [
            vec![serde_json::json!({"table_name": "table"})],
            vec![serde_json::json!({"column_name": "column"})],
            vec![serde_json::json!({
                "table_name": "table",
                "column_name": "column",
                "extra": "value",
            })],
            vec![serde_json::json!({"table_name": "table", "column_name": 7})],
            vec![serde_json::json!({"table_name": "table", "column_name": null})],
            vec![serde_json::json!({"table_name": "", "column_name": "column"})],
            vec![serde_json::json!(["table", "column"])],
            vec![Value::Null],
        ] {
            assert_eq!(
                validate_metadata_rows(&rows).unwrap_err().code,
                "FILES_PLAN_EXECUTE_UNAVAILABLE",
                "{rows:?}"
            );
        }
    }

    #[test]
    fn orphan_present_probe_is_a_text_executable_read() {
        let statement =
            crate::domain::files_wave1b::sql(crate::domain::files_wave1b::RD_FILES_ORPHAN_PRESENT)
                .expect("owner statement");
        assert_eq!(
            statement,
            "SELECT to_regclass('attachment_orphan_preservations')::text present"
        );
        assert!(PgFilesPlanExecutor::executes_read(
            crate::domain::files_wave1b::RD_FILES_ORPHAN_PRESENT,
            statement
        ));
        assert_eq!(pg_sql(statement, 0).expect("zero binds"), statement);
    }

    #[test]
    fn ledger_sum_reads_cast_bigint_sums_for_executor_decoding() {
        for (kind, binds) in [
            (crate::domain::files_wave1b::RD_FILES_LEDGER_STORED_BYTES, 0),
            (crate::domain::files_wave1b::RD_FILES_USED_STORAGE, 1),
            (crate::domain::files_wave1b::RD_FILES_PENDING_STORAGE, 2),
            (
                crate::domain::files_wave1b::RD_FILES_BETA_MANAGEMENT_STORAGE,
                6,
            ),
        ] {
            let statement = crate::domain::files_wave1b::sql(kind).expect("owner statement");
            assert!(statement.contains("::bigint"), "{kind}");
            let planned = question_form(statement);
            assert!(
                PgFilesPlanExecutor::executes_read(kind, &planned),
                "{kind}"
            );
            let pg = pg_sql(&planned, binds).expect("binds");
            assert!(pg.contains("::bigint"), "{kind}");
            assert_eq!(pg.matches('$').count(), binds, "{kind}");
        }
        assert_eq!(
            crate::domain::files_wave1b::sql(
                crate::domain::files_wave1b::RD_FILES_LEDGER_STORED_BYTES
            )
            .expect("owner statement"),
            "SELECT COALESCE(sum(bytes),0)::bigint FROM attachment_storage_ledger WHERE state='stored'"
        );
    }
}
