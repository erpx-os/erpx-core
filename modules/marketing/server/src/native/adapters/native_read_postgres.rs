use super::native_guard;
use super::native_read::bind;
use super::native_read_http::{
    NativeReadPlanBackend, NativeReadPlanFuture, NativeReadPlanRequest, plan,
};
use crate::native::adapters::native_read_impl::{BindField, invalid, plan as registry_plan};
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
        BindField::Version | BindField::FromMs | BindField::ToMs | BindField::NowMs
    )
}

fn declared_integer_binds(kind: &str, fields: &[BindField]) -> Vec<bool> {
    let mut flags: Vec<bool> = fields.iter().map(|field| integer_field(*field)).collect();
    if kind == "marketing-evidence-event" {
        for flag in flags.iter_mut().rev().take(2) {
            *flag = true;
        }
    }
    if kind.starts_with("marketing-evidence-search-event") {
        for (index, field) in fields.iter().enumerate() {
            if matches!(
                field,
                BindField::CommandId | BindField::Operation | BindField::ActorId
            ) {
                flags[index] = true;
            }
        }
    }
    flags
}

const MAX_TEXT_SCALARS: usize = 6000;

fn guard_sql(condition: &str) -> String {
    format!("SELECT ({condition}) AS allowed")
}

fn is_table_lock(sql: &str) -> bool {
    sql.trim_start().starts_with("LOCK TABLE")
}

type BoundQuery<'q> = Query<'q, sqlx::Postgres, PgArguments>;

fn bind_query<'q>(
    mut query: BoundQuery<'q>,
    kind: &str,
    fields: &[BindField],
    binds: &'q [Option<String>],
) -> Result<BoundQuery<'q>, BusinessError> {
    let integers = declared_integer_binds(kind, fields);
    for (value, integer) in binds.iter().zip(integers.iter()) {
        if *integer {
            let parsed = match value.as_deref() {
                None => None,
                Some(raw) => Some(raw.parse::<i64>().map_err(|_| invalid())?),
            };
            query = query.bind(parsed);
        } else {
            if value
                .as_deref()
                .is_some_and(|text| text.chars().count() > MAX_TEXT_SCALARS)
            {
                return Err(invalid());
            }
            query = query.bind(value.as_deref());
        }
    }
    Ok(query)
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
    kind: &str,
    sql: String,
    fields: Vec<BindField>,
    binds: Vec<Option<String>>,
) -> Result<Vec<Value>, BusinessError> {
    let query = bind_query(sqlx::query(AssertSqlSafe(sql)), kind, &fields, &binds)?;
    let rows = query
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(rows.iter().map(row_json).collect())
}

async fn execute_affected(
    connection: &mut PgConnection,
    kind: &str,
    sql: String,
    fields: Vec<BindField>,
    binds: Vec<Option<String>>,
) -> Result<u64, BusinessError> {
    let query = bind_query(sqlx::query(AssertSqlSafe(sql)), kind, &fields, &binds)?;
    let result = query
        .execute(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    Ok(result.rows_affected())
}

async fn fetch_value(
    pool: DatabasePool,
    kind: &str,
    sql: String,
    fields: Vec<BindField>,
    binds: Vec<Option<String>>,
) -> Result<Vec<Value>, BusinessError> {
    let kind = kind.to_owned();
    let unit = PgUnitOfWork::new(pool);
    unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
        let kind = kind.clone();
        let sql = sql.clone();
        let fields = fields.clone();
        let binds = binds.clone();
        Box::pin(async move {
            fetch_rows(connection, &kind, sql, fields, binds)
                .await
                .map_err(PgTransactionError::from)
        })
    })
    .await
    .map_err(|error| match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    })
}

async fn execute_value(
    pool: DatabasePool,
    kind: &str,
    sql: String,
    fields: Vec<BindField>,
    binds: Vec<Option<String>>,
) -> Result<u64, BusinessError> {
    let kind = kind.to_owned();
    let unit = PgUnitOfWork::new(pool);
    unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
        let kind = kind.clone();
        let sql = sql.clone();
        let fields = fields.clone();
        let binds = binds.clone();
        Box::pin(async move {
            execute_affected(connection, &kind, sql, fields, binds)
                .await
                .map_err(PgTransactionError::from)
        })
    })
    .await
    .map_err(|error| match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    })
}

impl NativeReadPlanBackend for PgMarketingReadBackend {
    fn plan<'a>(&'a self, request: NativeReadPlanRequest<'a>) -> NativeReadPlanFuture<'a> {
        let value = plan(request.kind, request.scope);
        Box::pin(async move { value })
    }

    fn execute<'a>(&'a self, request: NativeReadPlanRequest<'a>) -> NativeReadPlanFuture<'a> {
        Box::pin(async move {
            let effective =
                super::native_read_http::effective_read_scope(request.headers, request.kind, request.scope)?;
            if let Some(guard) = native_guard::guard(request.kind) {
                let binds = native_guard::bind_guard(request.kind, &effective.as_scope())?;
                let sql = renumber_placeholders(&guard_sql(guard.condition), binds.len())?;
                let rows = fetch_value(
                    self.pool.clone(),
                    request.kind,
                    sql,
                    guard.binds.to_vec(),
                    binds,
                )
                .await?;
                return Ok(serde_json::json!({
                    "kind": guard.kind,
                    "caller": "marketing.owner-guard",
                    "rows": rows,
                }));
            }
            if let Some(statement) = native_guard::statement(request.kind) {
                let binds =
                    native_guard::bind_statement(request.kind, &effective.as_scope())?;
                let sql = renumber_placeholders(statement.sql, binds.len())?;
                let affected = execute_value(
                    self.pool.clone(),
                    request.kind,
                    sql,
                    statement.binds.to_vec(),
                    binds,
                )
                .await?;
                return Ok(serde_json::json!({
                    "kind": statement.kind,
                    "caller": "marketing.owner-statement",
                    "affected": affected,
                }));
            }
            let planned = plan(request.kind, &effective)?;
            let caller = planned
                .get("caller")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?;
            let bound = bind(request.kind, &effective.as_scope())?;
            let entry = registry_plan(request.kind).ok_or_else(invalid)?;
            let fields = entry.binds.to_vec();
            let sql = renumber_placeholders(bound.sql, bound.binds.len())?;
            let kind = bound.kind;
            let binds = bound.binds.clone();
            let rows = if is_table_lock(&sql) {
                execute_value(self.pool.clone(), request.kind, sql, fields, binds).await?;
                Vec::new()
            } else {
                fetch_value(self.pool.clone(), request.kind, sql, fields, binds).await?
            };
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
    use crate::native::adapters::native_read_impl::RD_FORM_CONTENT_ROW;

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
        assert!(integer_field(BindField::NowMs));
        assert!(!integer_field(BindField::CompanyId));
        assert!(!integer_field(BindField::WorkIds));
    }

    #[test]
    fn declared_integer_binds_cover_evidence_range_channels() {
        let event = registry_plan(crate::native::adapters::native_read_impl::RD_EVIDENCE_EVENT).unwrap();
        let flags = declared_integer_binds(event.kind, event.binds);
        assert!(flags[6] && flags[7], "{flags:?}");
        let search = registry_plan(
            crate::native::adapters::native_read_impl::RD_EVIDENCE_SEARCH_EVENT_OPEN_DEFAULT,
        )
        .unwrap();
        let flags = declared_integer_binds(search.kind, search.binds);
        assert!(flags[5] && flags[6] && flags[7], "{flags:?}");
        assert!(!flags[0]);
        let plain = registry_plan(RD_FORM_CONTENT_ROW).unwrap();
        assert_eq!(
            declared_integer_binds(plain.kind, plain.binds),
            vec![false, false, true]
        );
    }

    #[test]
    fn unparseable_declared_integer_binds_are_invalid() {
        let entry = registry_plan(RD_FORM_CONTENT_ROW).unwrap();
        let bad_binds = [
            Some("asset-1".to_owned()),
            Some("company-1".to_owned()),
            Some("not-a-version".to_owned()),
        ];
        let bad = bind_query(
            sqlx::query(AssertSqlSafe("SELECT $1,$2,$3")),
            entry.kind,
            entry.binds,
            &bad_binds,
        );
        assert_eq!(bad.err().unwrap().code, "MARKETING_READ_PLAN_INVALID");
        let absent_binds = [
            Some("asset-1".to_owned()),
            Some("company-1".to_owned()),
            None,
        ];
        let absent = bind_query(
            sqlx::query(AssertSqlSafe("SELECT $1,$2,$3")),
            entry.kind,
            entry.binds,
            &absent_binds,
        );
        assert!(absent.is_ok());
    }

    #[test]
    fn guard_sql_wraps_the_exact_condition() {
        assert_eq!(
            guard_sql("EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND version=?)"),
            "SELECT (EXISTS(SELECT 1 FROM marketing_assets WHERE id=? AND version=?)) AS allowed"
        );
        assert!(is_table_lock("LOCK TABLE marketing_assets IN SHARE MODE"));
        assert!(!is_table_lock("SELECT id FROM marketing_assets WHERE id=? FOR SHARE"));
    }

    #[tokio::test]
    async fn pg_backend_executes_locks_guards_and_version_steps() {
        use crate::native::adapters::native_guard;
        use crate::native::adapters::native_read_http::NativeReadPlanScope;
        use crate::native::adapters::native_read_impl as kinds;
        use erpx_platform_runtime_server::public::http_support::HeaderMap;
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool_lazy,
        };

        let url = match std::env::var("ERPX_MARKETING_TEST_DATABASE_URL") {
            Ok(url) => url,
            Err(_) => {
                eprintln!("skipping pg_backend_executes_locks_guards_and_version_steps: ERPX_MARKETING_TEST_DATABASE_URL absent");
                return;
            }
        };
        let pool = connect_pool_lazy(
            &DatabaseConfig::from_url(&url).unwrap(),
            PoolLimits::default(),
        )
        .unwrap();
        let mut connection = pool.raw().acquire().await.unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(
            "
            DROP TABLE IF EXISTS marketing_assets,marketing_campaigns,marketing_asset_events,marketing_lead_candidates,marketing_engagement_events,marketing_campaign_costs,marketing_touches,marketing_public_receipts,marketing_public_limits,command_receipts,assignments CASCADE;
            CREATE TABLE marketing_assets(id text primary key,company_id text not null,kind text not null,status text not null,version bigint not null,updated_at bigint not null,configuration_json text,preview_json text,name text);
            CREATE TABLE marketing_campaigns(id text primary key,company_id text not null,version bigint not null);
            CREATE TABLE marketing_asset_events(id text primary key);
            CREATE TABLE marketing_lead_candidates(id text primary key);
            CREATE TABLE marketing_engagement_events(id text primary key);
            CREATE TABLE marketing_campaign_costs(id text primary key);
            CREATE TABLE marketing_touches(id text primary key);
            CREATE TABLE marketing_public_receipts(id text primary key);
            CREATE TABLE marketing_public_limits(id text primary key);
            CREATE TABLE command_receipts(id text primary key);
            CREATE TABLE assignments(id text primary key,user_id text not null,role text not null,company_id text not null,scope_kind text not null,scope_node_id text,modules_json text not null);
            CREATE OR REPLACE FUNCTION iam_assignment_active(text,bigint) RETURNS boolean LANGUAGE sql AS $$ SELECT true $$;
            CREATE OR REPLACE FUNCTION iam_principal_active(text,text,bigint) RETURNS boolean LANGUAGE sql AS $$ SELECT true $$;
            CREATE OR REPLACE FUNCTION iam_role_allows(text,text,text) RETURNS boolean LANGUAGE sql AS $$ SELECT true $$;
            INSERT INTO marketing_assets VALUES ('asset-1','company-1','content','active',3,1000,'{}','{}','Asset One'),('form-1','company-1','form','active',3,1000,'{}','{}','Form One'),('foreign-1','company-2','content','active',3,1000,'{}','{}','Foreign');
            INSERT INTO marketing_campaigns VALUES ('campaign-1','company-1',2),('foreign-campaign','company-2',2);
            INSERT INTO assignments VALUES ('assignment-1','user-1','owner','company-1','holding',NULL,'[\"marketing\"]'),('assignment-other','user-2','owner','company-1','holding',NULL,'[\"other\"]'),('assignment-empty','user-3','owner','company-1','holding',NULL,'[]');
            ",
        ))
        .execute(&mut *connection)
        .await
        .unwrap();
        drop(connection);

        let backend = PgMarketingReadBackend::new(pool.clone());
        let actor_headers = |scope: &NativeReadPlanScope| {
            let mut headers = HeaderMap::default();
            let mut insert = |name: &'static str, value: &str| {
                headers.insert(
                    erpx_platform_runtime_server::public::http_support::HeaderName::from_static(
                        name,
                    ),
                    erpx_platform_runtime_server::public::http_support::HeaderValue::from_str(
                        value,
                    )
                    .unwrap(),
                );
            };
            insert(
                "x-erpx-context-company",
                scope.company_id.as_deref().unwrap_or("company-1"),
            );
            insert(
                "x-erpx-context-user",
                scope.user_id.as_deref().unwrap_or("user-1"),
            );
            insert(
                "x-erpx-context-assignment",
                scope.assignment_id.as_deref().unwrap_or("assignment-1"),
            );
            insert(
                "x-erpx-context-role",
                scope.role.as_deref().unwrap_or("owner"),
            );
            insert(
                "x-erpx-context-permissions",
                "records.read,records.write,records.review,commerce.approve,finance.read",
            );
            headers
        };
        let scope = NativeReadPlanScope {
            asset_id: Some("asset-1".to_owned()),
            company_id: Some("company-1".to_owned()),
            version: Some(3),
            campaign_id: Some("campaign-1".to_owned()),
            assignment_id: Some("assignment-1".to_owned()),
            user_id: Some("user-1".to_owned()),
            role: Some("owner".to_owned()),
            now_ms: Some(1_700_000_000_000),
            ..NativeReadPlanScope::default()
        };
        let run = |kind: &'static str, scope: NativeReadPlanScope| {
            let backend = &backend;
            let headers = actor_headers(&scope);
            async move {
                backend
                    .execute(NativeReadPlanRequest {
                        host: "acme.example.test",
                        holding_slug: "acme",
                        headers: &headers,
                        kind,
                        scope: &scope,
                    })
                    .await
                    .unwrap_or_else(|error| panic!("{kind}: {error:?}"))
            }
        };

        let allowed = |value: &Value| value["rows"][0]["allowed"].as_bool().unwrap();

        let guard = run(native_guard::GUARD_ATTACHMENT_ASSET_VERSION, scope.clone()).await;
        assert!(allowed(&guard));
        let foreign = run(
            native_guard::GUARD_ATTACHMENT_ASSET_VERSION,
            NativeReadPlanScope {
                company_id: Some("company-2".to_owned()),
                ..scope.clone()
            },
        )
        .await;
        assert!(!allowed(&foreign));
        let wrong_version = run(
            native_guard::GUARD_ATTACHMENT_ASSET_VERSION,
            NativeReadPlanScope {
                version: Some(9),
                ..scope.clone()
            },
        )
        .await;
        assert!(!allowed(&wrong_version));

        let campaign_guard =
            run(native_guard::GUARD_ATTACHMENT_CAMPAIGN_VERSION, scope.clone()).await;
        assert!(!allowed(&campaign_guard));
        let campaign_guard = run(
            native_guard::GUARD_ATTACHMENT_CAMPAIGN_VERSION,
            NativeReadPlanScope {
                version: Some(2),
                ..scope.clone()
            },
        )
        .await;
        assert!(allowed(&campaign_guard));

        let content_guard = run(native_guard::GUARD_FORM_CONTENT_EXISTS, scope.clone()).await;
        assert!(allowed(&content_guard));
        let form_guard = run(
            native_guard::GUARD_FORM_CONTENT_EXISTS,
            NativeReadPlanScope {
                asset_id: Some("form-1".to_owned()),
                ..scope.clone()
            },
        )
        .await;
        assert!(!allowed(&form_guard));

        let module_guard = run(native_guard::GUARD_MODULE_MEMBER_EXISTS, scope.clone()).await;
        assert!(allowed(&module_guard));
        let other_module = run(
            native_guard::GUARD_MODULE_MEMBER_EXISTS,
            NativeReadPlanScope {
                assignment_id: Some("assignment-other".to_owned()),
                ..scope.clone()
            },
        )
        .await;
        assert!(!allowed(&other_module));
        let empty_module = run(
            native_guard::GUARD_MODULE_MEMBER_EXISTS,
            NativeReadPlanScope {
                assignment_id: Some("assignment-empty".to_owned()),
                ..scope.clone()
            },
        )
        .await;
        assert!(allowed(&empty_module));

        let file_guard = run(native_guard::GUARD_FILE_AUTHORITY, scope.clone()).await;
        assert!(allowed(&file_guard));
        let reviewer_guard = run(native_guard::GUARD_ATTACHMENT_REVIEWER, scope.clone()).await;
        assert!(allowed(&reviewer_guard));
        let foreign_file_guard = run(
            native_guard::GUARD_FILE_AUTHORITY,
            NativeReadPlanScope {
                company_id: Some("company-2".to_owned()),
                ..scope.clone()
            },
        )
        .await;
        assert!(!allowed(&foreign_file_guard));

        for kind in [
            kinds::LK_ATTACHMENT_READ,
            kinds::LK_PACKAGE_OBLIGATION,
            kinds::LK_PUBLIC_FORM_READ,
            kinds::LK_PURCHASE,
            kinds::LK_CRM_PURCHASE_SOURCE_READ,
        ] {
            let locked = run(kind, scope.clone()).await;
            assert_eq!(locked["rows"], serde_json::json!([]), "{kind}");
        }
        let content_lock = run(kinds::LK_FORM_CONTENT, scope.clone()).await;
        assert_eq!(content_lock["rows"].as_array().unwrap().len(), 1);
        let foreign_lock = run(
            kinds::LK_FORM_CONTENT,
            NativeReadPlanScope {
                company_id: Some("company-2".to_owned()),
                ..scope.clone()
            },
        )
        .await;
        assert_eq!(foreign_lock["rows"], serde_json::json!([]));
        let versioned_lock = run(
            kinds::LK_FORM_VERSIONED,
            NativeReadPlanScope {
                asset_id: Some("form-1".to_owned()),
                ..scope.clone()
            },
        )
        .await;
        assert_eq!(versioned_lock["rows"].as_array().unwrap().len(), 1);
        let stale_lock = run(
            kinds::LK_FORM_VERSIONED,
            NativeReadPlanScope {
                asset_id: Some("form-1".to_owned()),
                version: Some(9),
                ..scope.clone()
            },
        )
        .await;
        assert_eq!(stale_lock["rows"], serde_json::json!([]));

        let stepped = run(
            native_guard::STATEMENT_ATTACHMENT_ASSET_VERSION_STEP,
            scope.clone(),
        )
        .await;
        assert_eq!(stepped["affected"], serde_json::json!(1));
        let stepped_again = run(
            native_guard::STATEMENT_ATTACHMENT_ASSET_VERSION_STEP,
            scope.clone(),
        )
        .await;
        assert_eq!(stepped_again["affected"], serde_json::json!(0));
        let campaign_stepped = run(
            native_guard::STATEMENT_ATTACHMENT_CAMPAIGN_VERSION_STEP,
            NativeReadPlanScope {
                version: Some(2),
                ..scope.clone()
            },
        )
        .await;
        assert_eq!(campaign_stepped["affected"], serde_json::json!(1));
        let campaign_stepped_again = run(
            native_guard::STATEMENT_ATTACHMENT_CAMPAIGN_VERSION_STEP,
            NativeReadPlanScope {
                version: Some(2),
                ..scope.clone()
            },
        )
        .await;
        assert_eq!(campaign_stepped_again["affected"], serde_json::json!(0));

        let read = run(kinds::RD_ASSET_POINT, scope.clone()).await;
        assert_eq!(read["rows"].as_array().unwrap().len(), 1);

        let mut connection = pool.raw().acquire().await.unwrap();
        let asset: (i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(
            "SELECT version,updated_at FROM marketing_assets WHERE id='asset-1'",
        ))
        .fetch_one(&mut *connection)
        .await
        .unwrap();
        assert_eq!(asset, (4, 1_700_000_000_000));
        let campaign: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(
            "SELECT version FROM marketing_campaigns WHERE id='campaign-1'",
        ))
        .fetch_one(&mut *connection)
        .await
        .unwrap();
        assert_eq!(campaign, 3);
        let foreign_asset: i64 = sqlx::query_scalar(sqlx::AssertSqlSafe(
            "SELECT version FROM marketing_assets WHERE id='foreign-1'",
        ))
        .fetch_one(&mut *connection)
        .await
        .unwrap();
        assert_eq!(foreign_asset, 3);
    }
}
