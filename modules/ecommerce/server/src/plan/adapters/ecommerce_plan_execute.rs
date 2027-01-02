use crate::plan::adapters::ecommerce_command_plan_http::ATTACHMENT_VERSION_STEP;
use crate::read_tail::adapters::ecommerce_read_tail_r16;
use crate::read_tail::adapters::ecommerce_read_tail_r32;
use crate::read_tail::adapters::ecommerce_read_tail_r33;
use crate::shared::domain::command::request_invalid;
use erpx_platform_runtime_server::public::http_support::HeaderMap;
use erpx_platform_runtime_server::public::native_command::{
    FeaturePredicateConfig, scheduled_predicate,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::postgres::PgArguments;
use sqlx::{Arguments, AssertSqlSafe, Column, Row, TypeInfo};
use std::future::Future;
use std::pin::Pin;

pub const MAX_ROWS: usize = 5000;
pub const MAX_TEXT: usize = 8192;

pub type EcommercePlanExecuteFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Option<Value>, BusinessError>> + Send + 'a>>;

pub struct EcommercePlanExecuteRequest<'a> {
    pub host: &'a str,
    pub holding_slug: &'a str,
    pub headers: &'a HeaderMap,
    pub kind: &'a str,
    pub values: &'a [Value],
}

pub trait EcommercePlanExecutor: Send + Sync {
    fn execute_read<'a>(
        &'a self,
        request: EcommercePlanExecuteRequest<'a>,
    ) -> EcommercePlanExecuteFuture<'a>;
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ECOMMERCE_PLAN_UNAVAILABLE",
        "The native Ecommerce plan execution is unavailable.",
    )
}

pub fn resolve_read(kind: &str, values: &[Value]) -> Option<&'static str> {
    if let Some(statement) = ecommerce_read_tail_r16::plan(kind) {
        if statement.category == ecommerce_read_tail_r16::PlanCategory::Read
            && statement.bind_count == values.len()
        {
            return Some(statement.sql);
        }
        return None;
    }
    if let Some(statement) = ecommerce_read_tail_r33::plan(kind) {
        if statement.category == ecommerce_read_tail_r33::PlanCategory::Read
            && statement.tokens.is_empty()
            && statement.bind_count == values.len()
        {
            return Some(statement.sql);
        }
        return None;
    }
    None
}

pub fn resolve_guard(kind: &str, values: &[Value]) -> Option<&'static str> {
    if let Some(statement) = ecommerce_read_tail_r16::plan(kind)
        && statement.category == ecommerce_read_tail_r16::PlanCategory::Guard
        && statement.bind_count == values.len()
    {
        return Some(statement.sql);
    }
    None
}

pub fn resolve_step(kind: &str, values: &[Value]) -> Option<&'static str> {
    if kind == ATTACHMENT_VERSION_STEP && values.len() == 3 {
        return ecommerce_read_tail_r32::attachment_version_step("ecommerce_listing");
    }
    None
}

fn assignment_read(alias: &str, permission: &str) -> String {
    format!(
        "EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id={alias}.company_id\n    AND iam_assignment_active(g.id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_principal_active(g.user_id,g.company_id,floor(extract(epoch FROM clock_timestamp())*1000)::bigint)\n    AND iam_role_allows(g.role,g.company_id,'{permission}')\n    AND (g.scope_kind='holding' OR g.scope_kind='branch' AND g.scope_node_id={alias}.branch_id OR g.scope_kind='department' AND g.scope_node_id={alias}.department_id))"
    )
}

fn feature_fill(
    feature: Option<&FeaturePredicateConfig>,
    company: &str,
) -> Result<Option<String>, BusinessError> {
    match feature {
        Some(config) => scheduled_predicate(config, company, "ecommerce")
            .map(Some)
            .map_err(|_| unavailable()),
        None => Ok(None),
    }
}

pub fn fill_r33(
    kind: &str,
    values: &[Value],
    feature: Option<&FeaturePredicateConfig>,
) -> Result<Option<String>, BusinessError> {
    let Some(statement) = ecommerce_read_tail_r33::plan(kind) else {
        return Ok(None);
    };
    if statement.bind_count != values.len() {
        return Ok(None);
    }
    let sql = match kind {
        ecommerce_read_tail_r33::RD_FILE_REVIEWER
        | ecommerce_read_tail_r33::GD_FILE_REVIEW => statement
            .sql
            .replace(
                ecommerce_read_tail_r33::TOKEN_ASSIGNMENT_RECORDS_REVIEW,
                &assignment_read("ecommerce_file_review", "records.review"),
            )
            .replace(
                ecommerce_read_tail_r33::TOKEN_ASSIGNMENT_COMMERCE_APPROVE,
                &assignment_read("ecommerce_file_review", "commerce.approve"),
            ),
        ecommerce_read_tail_r33::GD_FILE_AUTHORITY => statement.sql.replace(
            ecommerce_read_tail_r33::TOKEN_ASSIGNMENT_COMMERCE_SALES,
            &assignment_read("ecommerce_file_scope", "commerce.sales"),
        ),
        ecommerce_read_tail_r33::RD_FILE_ALLOWED => {
            let Some(fill) = feature_fill(feature, "ecommerce_file.company_id")? else {
                return Ok(None);
            };
            statement
                .sql
                .replace(ecommerce_read_tail_r33::TOKEN_FEATURE_PREDICATE, &fill)
        }
        ecommerce_read_tail_r33::RD_PURCHASE_RELEASE => {
            let Some(fill) = feature_fill(feature, "ecommerce_release.company_id")? else {
                return Ok(None);
            };
            statement
                .sql
                .replace(ecommerce_read_tail_r33::TOKEN_FEATURE_PREDICATE, &fill)
        }
        ecommerce_read_tail_r33::GD_FILE_MODULE => {
            let Some(fill) = feature_fill(feature, "ecommerce_file_release.company_id")? else {
                return Ok(None);
            };
            statement
                .sql
                .replace(ecommerce_read_tail_r33::TOKEN_FEATURE_PREDICATE, &fill)
        }
        _ => return Ok(None),
    };
    if sql.matches('?').count() != values.len()
        || statement.tokens.iter().any(|token| sql.contains(*token))
    {
        return Err(unavailable());
    }
    Ok(Some(sql))
}

fn r33_executes(kind: &str, values: &[Value]) -> bool {
    matches!(
        kind,
        ecommerce_read_tail_r33::RD_FILE_ALLOWED
            | ecommerce_read_tail_r33::RD_FILE_REVIEWER
            | ecommerce_read_tail_r33::RD_PURCHASE_RELEASE
            | ecommerce_read_tail_r33::GD_FILE_AUTHORITY
            | ecommerce_read_tail_r33::GD_FILE_REVIEW
            | ecommerce_read_tail_r33::GD_FILE_MODULE
    ) && ecommerce_read_tail_r33::plan(kind)
        .is_some_and(|statement| statement.bind_count == values.len())
}

pub fn command_plan_executes(kind: &str, values: &[Value]) -> bool {
    resolve_read(kind, values).is_some()
        || resolve_guard(kind, values).is_some()
        || resolve_step(kind, values).is_some()
        || r33_executes(kind, values)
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
                .map_err(|_| request_invalid())?,
            Value::Bool(flag) => arguments.add(*flag).map_err(|_| request_invalid())?,
            Value::Number(number) => {
                if let Some(int) = number.as_i64() {
                    arguments.add(int).map_err(|_| request_invalid())?;
                } else if let Some(float) = number.as_f64() {
                    arguments.add(float).map_err(|_| request_invalid())?;
                } else {
                    return Err(request_invalid());
                }
            }
            Value::String(text) => {
                if text.chars().count() > MAX_TEXT {
                    return Err(request_invalid());
                }
                arguments.add(text.clone()).map_err(|_| request_invalid())?;
            }
            Value::Array(_) | Value::Object(_) => return Err(request_invalid()),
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
                return Ok(Value::from(float));
            }
            if let Ok(None::<f64>) = row.try_get::<Option<f64>, _>(name) {
                return Ok(Value::Null);
            }
            if let Ok(value) = row.try_get::<Option<Value>, _>(name) {
                return Ok(value.unwrap_or(Value::Null));
            }
            Err(unavailable())
        }
    }
}

pub struct PgEcommercePlanExecutor {
    pool: DatabasePool,
    feature: Option<FeaturePredicateConfig>,
}

impl PgEcommercePlanExecutor {
    pub fn new(pool: DatabasePool) -> Self {
        Self {
            pool,
            feature: None,
        }
    }

    pub fn new_with_feature_policy(
        pool: DatabasePool,
        feature: FeaturePredicateConfig,
    ) -> Self {
        Self {
            pool,
            feature: Some(feature),
        }
    }

    pub async fn execute(
        &self,
        kind: &str,
        values: &[Value],
    ) -> Result<Option<Value>, BusinessError> {
        if let Some(sql) = resolve_read(kind, values) {
            let arguments = bind_values(values)?;
            let rows = sqlx::query_with(AssertSqlSafe(pg_sql(sql)), arguments)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            if rows.len() > MAX_ROWS {
                return Err(unavailable());
            }
            let rows = rows
                .iter()
                .map(row_to_json)
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(Some(Value::Array(rows)));
        }
        if let Some(sql) = resolve_guard(kind, values) {
            let arguments = bind_values(values)?;
            let wrapped = format!("SELECT ({}) AS allowed", pg_sql(sql));
            let rows = sqlx::query_with(AssertSqlSafe(wrapped), arguments)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            if rows.len() > MAX_ROWS {
                return Err(unavailable());
            }
            let rows = rows
                .iter()
                .map(row_to_json)
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(Some(Value::Array(rows)));
        }
        if let Some(sql) = resolve_step(kind, values) {
            let owned = pg_sql(sql);
            let binds = values.to_vec();
            let affected = PgUnitOfWork::new(self.pool.clone())
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let binds = binds.clone();
                    let owned = owned.clone();
                    Box::pin(async move {
                        let arguments = bind_values(&binds).map_err(PgTransactionError::Business)?;
                        let result = sqlx::query_with(AssertSqlSafe(owned), arguments)
                            .execute(&mut *connection)
                            .await
                            .map_err(|_| PgTransactionError::Business(unavailable()))?;
                        Ok::<_, PgTransactionError<BusinessError>>(result.rows_affected())
                    })
                })
                .await
                .map_err(|error| match error {
                    PgTransactionError::Business(error) => error,
                    PgTransactionError::Persistence(_) => unavailable(),
                })?;
            return Ok(Some(serde_json::json!([{ "affected": affected }])));
        }
        if let Some(sql) = fill_r33(kind, values, self.feature.as_ref())? {
            let guard = ecommerce_read_tail_r33::plan(kind).is_some_and(|statement| {
                statement.category == ecommerce_read_tail_r33::PlanCategory::Guard
            });
            let statement = if guard {
                format!("SELECT ({}) AS allowed", pg_sql(&sql))
            } else {
                pg_sql(&sql)
            };
            let arguments = bind_values(values)?;
            let rows = sqlx::query_with(AssertSqlSafe(statement), arguments)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            if rows.len() > MAX_ROWS {
                return Err(unavailable());
            }
            let rows = rows
                .iter()
                .map(row_to_json)
                .collect::<Result<Vec<_>, _>>()?;
            return Ok(Some(Value::Array(rows)));
        }
        Ok(None)
    }
}

impl EcommercePlanExecutor for PgEcommercePlanExecutor {
    fn execute_read<'a>(
        &'a self,
        request: EcommercePlanExecuteRequest<'a>,
    ) -> EcommercePlanExecuteFuture<'a> {
        Box::pin(async move { self.execute(request.kind, request.values).await })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn standalone_reads_guard_and_step_execute() {
        let texts = |n: usize| vec![json!("x"); n];
        for (kind, binds) in [
            ("ecommerce_rd_listing_witness", 2),
            ("ecommerce_rd_listing_image", 2),
            ("ecommerce_rd_listing_channel_row", 2),
            ("ecommerce_rd_purchase_module_assignment", 2),
            ("ecommerce_rd_purchase_receipt", 5),
            ("ecommerce_guard_listing_version", 3),
            ("ecommerce_attachment_version_step", 3),
            ("ecommerce_rd_file_allowed", 3),
            ("ecommerce_rd_file_reviewer", 9),
            ("ecommerce_rd_purchase_release", 1),
            ("ecommerce_guard_file_authority", 6),
            ("ecommerce_guard_file_review", 9),
            ("ecommerce_guard_file_module", 3),
        ] {
            assert!(command_plan_executes(kind, &texts(binds)), "{kind}");
            assert!(!command_plan_executes(kind, &texts(binds - 1)), "{kind}");
            assert!(!command_plan_executes(kind, &texts(binds + 1)), "{kind}");
        }
        for (kind, binds) in [
            ("ecommerce_rd_package_obligations", 1),
            ("ecommerce_unknown_kind", 0),
        ] {
            assert!(!command_plan_executes(kind, &texts(binds)), "{kind}");
            assert!(resolve_read(kind, &texts(binds)).is_none(), "{kind}");
        }
        assert!(resolve_read("ecommerce_rd_file_allowed", &texts(3)).is_none());
        assert!(resolve_read("ecommerce_guard_file_authority", &texts(6)).is_none());
    }

    #[test]
    fn r33_assignment_fills_are_byte_exact() {
        let reviewer = fill_r33(
            "ecommerce_rd_file_reviewer",
            &vec![json!("x"); 9],
            None,
        )
        .unwrap()
        .unwrap();
        assert_eq!(reviewer.len(), 1296);
        assert_eq!(reviewer.matches('?').count(), 9);
        assert!(reviewer
            .contains("iam_role_allows(g.role,g.company_id,'records.review')"));
        assert!(reviewer
            .contains("iam_role_allows(g.role,g.company_id,'commerce.approve')"));
        assert!(reviewer.contains("g.company_id=ecommerce_file_review.company_id"));
        let authority = fill_r33(
            "ecommerce_guard_file_authority",
            &vec![json!("x"); 6],
            None,
        )
        .unwrap()
        .unwrap();
        assert_eq!(authority.matches('?').count(), 6);
        assert!(authority.starts_with(
            "(SELECT EXISTS(SELECT 1 FROM assignments g WHERE g.id=? AND g.user_id=? AND g.role=? AND g.company_id=ecommerce_file_scope.company_id\n    AND iam_assignment_active("
        ));
        assert!(authority.contains("iam_role_allows(g.role,g.company_id,'commerce.sales')"));
        let review = fill_r33(
            "ecommerce_guard_file_review",
            &vec![json!("x"); 9],
            None,
        )
        .unwrap()
        .unwrap();
        assert_eq!(review.matches('?').count(), 9);
        assert!(review.starts_with("(SELECT (EXISTS(SELECT 1 FROM assignments g WHERE"));
        assert!(fill_r33("ecommerce_rd_file_reviewer", &[json!("x"), json!("x"), json!("x"), json!("x"), json!("x"), json!("x"), json!("x"), json!("x")], None)
            .unwrap()
            .is_none());
        assert!(fill_r33("ecommerce_rd_package_obligations", &[json!("x")], None)
            .unwrap()
            .is_none());
        assert!(fill_r33("ecommerce_rd_purchase_receipt", &vec![json!("x"); 5], None)
            .unwrap()
            .is_none());
    }

    #[test]
    fn r33_feature_fills_require_policy_and_fail_closed() {
        let dev = FeaturePredicateConfig {
            production: false,
            rollout_active_sql: String::new(),
            engineering_sql: None,
            engineering_modules: Vec::new(),
            release_modules: Vec::new(),
        };
        for (kind, binds) in [
            ("ecommerce_rd_file_allowed", 3),
            ("ecommerce_rd_purchase_release", 1),
            ("ecommerce_guard_file_module", 3),
        ] {
            assert!(
                fill_r33(kind, &[json!("x"), json!("x"), json!("x")][..binds], None)
                    .unwrap()
                    .is_none(),
                "{kind}"
            );
        }
        let allowed = fill_r33(
            "ecommerce_rd_file_allowed",
            &[json!("x"), json!("x"), json!("x")],
            Some(&dev),
        )
        .unwrap()
        .unwrap();
        assert!(allowed.contains(" AND TRUE allowed "));
        assert_eq!(allowed.matches('?').count(), 3);
        let release = fill_r33(
            "ecommerce_rd_purchase_release",
            &[json!("x")],
            Some(&dev),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            release,
            "SELECT TRUE allowed FROM (SELECT ?::text company_id) ecommerce_release"
        );
        let module = fill_r33(
            "ecommerce_guard_file_module",
            &[json!("x"), json!("x"), json!("x")],
            Some(&dev),
        )
        .unwrap()
        .unwrap();
        assert!(module.contains(
            "(SELECT TRUE FROM (SELECT ?::text company_id) ecommerce_file_release)"
        ));
        assert_eq!(module.matches('?').count(), 3);
        let mut prod = dev.clone();
        prod.production = true;
        prod.release_modules = vec!["ecommerce".to_owned()];
        assert_eq!(
            fill_r33("ecommerce_rd_file_allowed", &[json!("x"), json!("x"), json!("x")], Some(&prod))
                .unwrap_err()
                .code,
            "ECOMMERCE_PLAN_UNAVAILABLE"
        );
        prod.rollout_active_sql =
            "(f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE))"
                .to_owned();
        let filled = fill_r33(
            "ecommerce_rd_purchase_release",
            &[json!("x")],
            Some(&prod),
        )
        .unwrap()
        .unwrap();
        assert!(filled.contains(
            "EXISTS(SELECT 1 FROM company_feature_rollouts f WHERE f.company_id=ecommerce_release.company_id AND f.module_id='ecommerce' AND (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)))"
        ));
        assert_eq!(filled.matches('?').count(), 1);
    }

    #[test]
    fn guard_and_step_resolve_the_frozen_statements() {
        let guard = resolve_guard("ecommerce_guard_listing_version", &[json!("a"), json!("b"), json!(3)]).unwrap();
        assert_eq!(guard, ecommerce_read_tail_r16::LISTING_VERSION_GUARD);
        let wrapped = pg_sql(&format!("SELECT ({guard}) AS allowed"));
        assert!(!wrapped.contains('?'));
        assert_eq!(wrapped.matches('$').count(), 3);
        assert!(resolve_guard("ecommerce_guard_listing_version", &[json!("a")]).is_none());
        assert!(resolve_guard("ecommerce_rd_listing_witness", &[json!("a"), json!("b")]).is_none());
        let step = resolve_step("ecommerce_attachment_version_step", &[json!(7), json!("listing-1"), json!(3)]).unwrap();
        assert_eq!(step, ecommerce_read_tail_r32::LISTING_VERSION_STEP);
        assert!(resolve_step("ecommerce_attachment_version_step", &[json!(7), json!("listing-1")]).is_none());
        assert!(resolve_step("ecommerce_listing_version_step", &[json!(7), json!("listing-1"), json!(3)]).is_none());
        for (kind, binds) in [
            ("ecommerce_rd_file_allowed", 3),
            ("ecommerce_guard_file_authority", 6),
            ("ecommerce_rd_package_obligations", 1),
        ] {
            assert!(resolve_guard(kind, &[json!("x"), json!("x"), json!("x"), json!("x"), json!("x"), json!("x")][..binds]).is_none(), "{kind}");
            assert!(resolve_step(kind, &[json!("x"), json!("x"), json!("x"), json!("x"), json!("x"), json!("x")][..binds]).is_none(), "{kind}");
        }
    }

    #[test]
    fn resolved_statements_are_the_frozen_standalone_templates() {
        let reads =
            resolve_read("ecommerce_rd_listing_witness", &[json!("a"), json!("b")]).unwrap();
        assert_eq!(reads, ecommerce_read_tail_r16::LISTING_WITNESS_READ);
        assert_eq!(reads.matches('?').count(), 2);
        let receipt = resolve_read(
            "ecommerce_rd_purchase_receipt",
            &[json!("a"), json!("b"), json!("c"), json!("d"), json!("e")],
        )
        .unwrap();
        assert_eq!(receipt, ecommerce_read_tail_r33::PURCHASE_RECEIPT_READ);
        assert!(!receipt.contains('{'));
    }

    #[test]
    fn pg_sql_numbers_placeholders_outside_literals() {
        assert_eq!(
            pg_sql("SELECT '?' , ?::text, \"a?b\", (?,?)"),
            "SELECT '?' , $1::text, \"a?b\", ($2,$3)"
        );
        assert_eq!(pg_sql("SELECT 'it''s ?', ?"), "SELECT 'it''s ?', $1");
        for kind in [
            "ecommerce_rd_listing_witness",
            "ecommerce_rd_purchase_receipt",
        ] {
            let values = vec![json!("x"); if kind.ends_with("receipt") { 5 } else { 2 }];
            let sql = pg_sql(resolve_read(kind, &values).unwrap());
            assert!(!sql.contains('?'), "{kind}");
            assert_eq!(sql.matches('$').count(), values.len(), "{kind}");
        }
    }

    #[test]
    fn bind_values_accept_scalars_and_reject_composite_values() {
        assert!(
            bind_values(&[
                Value::Null,
                Value::Bool(true),
                json!(42),
                json!(-7),
                json!(1.5),
                json!("listing-1"),
            ])
            .is_ok()
        );
        assert_eq!(
            bind_values(&[json!([1, 2])]).unwrap_err().code,
            "ECOMMERCE_REQUEST_INVALID"
        );
        assert_eq!(
            bind_values(&[json!({"a": 1})]).unwrap_err().code,
            "ECOMMERCE_REQUEST_INVALID"
        );
        assert!(bind_values(&[json!("é".repeat(MAX_TEXT))]).is_ok());
        assert!(bind_values(&[json!("😀".repeat(MAX_TEXT))]).is_ok());
        assert_eq!(
            bind_values(&[json!("é".repeat(MAX_TEXT + 1))]).unwrap_err().code,
            "ECOMMERCE_REQUEST_INVALID"
        );
        assert_eq!(
            bind_values(&[json!("😀".repeat(MAX_TEXT + 1))]).unwrap_err().code,
            "ECOMMERCE_REQUEST_INVALID"
        );
    }

    #[tokio::test]
    async fn pg_executor_runs_guard_and_step_against_postgres() {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool,
        };
        use sqlx::{Connection, Row, postgres::PgConnectOptions};
        use std::{str::FromStr, time::Duration};
        let Ok(admin_url) = std::env::var("ERPX_TEST_ADMIN_URL") else {
            return;
        };
        let admin_options =
            PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
        let mut admin = sqlx::PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        let token = format!(
            "{}{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let name = format!("erpx_dev_ecommerce_plan_{token}");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE \"{name}\" TEMPLATE template0")))
            .execute(&mut admin)
            .await
            .unwrap();
        let config = DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
        let pool = connect_pool(
            &config,
            PoolLimits {
                max_connections: 2,
                acquire_timeout: Duration::from_secs(5),
            },
        )
        .await
        .unwrap();
        sqlx::raw_sql(
            "CREATE TABLE ecommerce_channels(id text PRIMARY KEY,company_id text NOT NULL);\
             CREATE TABLE ecommerce_listings(id text PRIMARY KEY,channel_id text NOT NULL,product_id text NOT NULL,title text NOT NULL,currency text NOT NULL,price_minor bigint NOT NULL,status text NOT NULL,created_by text NOT NULL,reviewed_by text,version bigint NOT NULL,created_at bigint NOT NULL,updated_at bigint NOT NULL);\
             INSERT INTO ecommerce_channels VALUES('channel-1','company-1'),('channel-2','company-2');\
             INSERT INTO ecommerce_listings VALUES('listing-1','channel-1','product-1','Title','THB',100,'published','creator','reviewer',3,100,100),('listing-2','channel-2','product-1','Title','THB',100,'published','creator','reviewer',3,100,100)",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let executor = PgEcommercePlanExecutor::new(pool.clone());
        let guard = |company: &str, version: i64| {
            vec![json!("listing-1"), json!(company), json!(version)]
        };
        assert_eq!(
            executor
                .execute("ecommerce_guard_listing_version", &guard("company-1", 3))
                .await
                .unwrap(),
            Some(json!([{ "allowed": true }]))
        );
        assert_eq!(
            executor
                .execute("ecommerce_guard_listing_version", &guard("company-2", 3))
                .await
                .unwrap(),
            Some(json!([{ "allowed": false }]))
        );
        assert_eq!(
            executor
                .execute("ecommerce_guard_listing_version", &guard("company-1", 2))
                .await
                .unwrap(),
            Some(json!([{ "allowed": false }]))
        );
        assert_eq!(
            executor
                .execute("ecommerce_guard_listing_version", &[json!("listing-1")])
                .await
                .unwrap(),
            None
        );
        assert_eq!(
            executor
                .execute(
                    "ecommerce_attachment_version_step",
                    &[json!(200), json!("listing-1"), json!(3)]
                )
                .await
                .unwrap(),
            Some(json!([{ "affected": 1 }]))
        );
        let row = sqlx::query("SELECT version,updated_at FROM ecommerce_listings WHERE id='listing-1'")
            .fetch_one(pool.raw())
            .await
            .unwrap();
        assert_eq!(row.get::<i64, _>("version"), 4);
        assert_eq!(row.get::<i64, _>("updated_at"), 200);
        assert_eq!(
            executor
                .execute(
                    "ecommerce_attachment_version_step",
                    &[json!(200), json!("listing-1"), json!(3)]
                )
                .await
                .unwrap(),
            Some(json!([{ "affected": 0 }]))
        );
        assert_eq!(
            executor
                .execute(
                    "ecommerce_attachment_version_step",
                    &[json!(200), json!("listing-missing"), json!(1)]
                )
                .await
                .unwrap(),
            Some(json!([{ "affected": 0 }]))
        );
        assert_eq!(
            executor
                .execute(
                    "ecommerce_rd_file_allowed",
                    &[json!("a"), json!("company-1"), json!("company-1")]
                )
                .await
                .unwrap(),
            None
        );
        pool.close().await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
            .execute(&mut admin)
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn pg_executor_runs_r33_kinds_against_postgres() {
        use erpx_platform_runtime_server::public::postgres::{
            DatabaseConfig, PoolLimits, connect_pool,
        };
        use sqlx::{Connection, postgres::PgConnectOptions};
        use std::{str::FromStr, time::Duration};
        let Ok(admin_url) = std::env::var("ERPX_TEST_ADMIN_URL") else {
            return;
        };
        let admin_options =
            PgConnectOptions::from_str(&admin_url).expect("invalid test admin URL");
        let mut admin = sqlx::PgConnection::connect_with(&admin_options)
            .await
            .expect("test administrator unavailable");
        let token = format!(
            "{}{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let name = format!("erpx_dev_ecommerce_r33_{token}");
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE \"{name}\" TEMPLATE template0"
        )))
        .execute(&mut admin)
        .await
        .unwrap();
        let config = DatabaseConfig::from_options(admin_options.clone().database(&name)).unwrap();
        let pool = connect_pool(
            &config,
            PoolLimits {
                max_connections: 2,
                acquire_timeout: Duration::from_secs(5),
            },
        )
        .await
        .unwrap();
        sqlx::raw_sql(
            "CREATE TABLE assignments(id text PRIMARY KEY,user_id text NOT NULL,role text NOT NULL,company_id text NOT NULL,branch_id text,department_id text,scope_kind text NOT NULL,scope_node_id text,modules_json text NOT NULL);\
             CREATE TABLE iam_roles(company_id text NOT NULL,id text NOT NULL,status text NOT NULL,published_revision bigint NOT NULL);\
             CREATE TABLE iam_role_revisions(company_id text NOT NULL,role_id text NOT NULL,revision bigint NOT NULL,permissions_json jsonb NOT NULL);\
             CREATE TABLE company_feature_rollouts(company_id text NOT NULL,module_id text NOT NULL,rollout_state text NOT NULL);\
             CREATE FUNCTION iam_assignment_active(gid text,at_time bigint) RETURNS boolean LANGUAGE sql STABLE AS $$ SELECT EXISTS(SELECT 1 FROM assignments a WHERE a.id=gid) $$;\
             CREATE FUNCTION iam_principal_active(user_key text,company_key text,at_time bigint) RETURNS boolean LANGUAGE sql STABLE AS $$ SELECT NOT EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=user_key AND a.company_id<>company_key AND a.id='__never__') AND EXISTS(SELECT 1 FROM assignments a WHERE a.user_id=user_key AND a.company_id=company_key) $$;\
             CREATE FUNCTION iam_role_allows(role_key text,company_key text,permission_key text) RETURNS boolean LANGUAGE sql STABLE AS $$ SELECT EXISTS(SELECT 1 FROM iam_roles r JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id AND v.revision=r.published_revision WHERE r.id=role_key AND r.company_id IN ('*',company_key) AND r.status='active' AND v.permissions_json @> jsonb_build_array(permission_key)) $$;\
             INSERT INTO assignments VALUES('a1','u1','r-sales','company-1','b1','d1','holding',NULL,'[\"ecommerce\"]'),('a2','u2','r-viewer','company-1','b1','d1','department','d1','[\"ecommerce\"]'),('a3','u3','r-sales','company-2','b1','d1','holding',NULL,'[\"ecommerce\"]');\
             INSERT INTO iam_roles VALUES('company-1','r-sales','active',1),('company-1','r-viewer','active',1);\
             INSERT INTO iam_role_revisions VALUES('company-1','r-sales',1,'[\"commerce.sales\",\"commerce.approve\"]'),('company-1','r-viewer',1,'[\"records.review\"]');\
             INSERT INTO company_feature_rollouts VALUES('company-1','ecommerce','pilot'),('company-2','ecommerce','available')",
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let policy = FeaturePredicateConfig {
            production: true,
            rollout_active_sql: "(CASE WHEN f.module_id='legal' THEN f.rollout_state IN ('pilot','available') AND FALSE ELSE (f.rollout_state='pilot' OR (f.rollout_state='available' AND FALSE)) END)"
                .to_owned(),
            engineering_sql: None,
            engineering_modules: Vec::new(),
            release_modules: vec!["ecommerce".to_owned()],
        };
        let executor = PgEcommercePlanExecutor::new_with_feature_policy(pool.clone(), policy);
        let plain = PgEcommercePlanExecutor::new(pool.clone());
        let allowed = |value: bool| Some(json!([{ "allowed": value }]));
        assert_eq!(
            plain
                .execute(
                    "ecommerce_rd_file_allowed",
                    &[json!("a1"), json!("company-1"), json!("company-1")]
                )
                .await
                .unwrap(),
            None
        );
        assert_eq!(
            executor
                .execute(
                    "ecommerce_rd_file_allowed",
                    &[json!("a1"), json!("company-1"), json!("company-1")]
                )
                .await
                .unwrap(),
            allowed(true)
        );
        assert_eq!(
            executor
                .execute(
                    "ecommerce_rd_file_allowed",
                    &[json!("a3"), json!("company-2"), json!("company-2")]
                )
                .await
                .unwrap(),
            allowed(false)
        );
        assert_eq!(
            executor
                .execute(
                    "ecommerce_rd_file_allowed",
                    &[json!("a1"), json!("company-2"), json!("company-2")]
                )
                .await
                .unwrap(),
            allowed(false)
        );
        let reviewer = |assignment: &str, user: &str, role: &str, dept: &str| {
            vec![
                json!(assignment),
                json!(user),
                json!(role),
                json!(assignment),
                json!(user),
                json!(role),
                json!("company-1"),
                json!("b1"),
                json!(dept),
            ]
        };
        assert_eq!(
            executor
                .execute(
                    "ecommerce_rd_file_reviewer",
                    &reviewer("a1", "u1", "r-sales", "d1")
                )
                .await
                .unwrap(),
            allowed(true)
        );
        assert_eq!(
            executor
                .execute(
                    "ecommerce_rd_file_reviewer",
                    &reviewer("a2", "u2", "r-viewer", "d1")
                )
                .await
                .unwrap(),
            allowed(true)
        );
        assert_eq!(
            executor
                .execute(
                    "ecommerce_rd_file_reviewer",
                    &reviewer("a2", "u2", "r-viewer", "d2")
                )
                .await
                .unwrap(),
            allowed(false)
        );
        assert_eq!(
            executor
                .execute("ecommerce_rd_purchase_release", &[json!("company-1")])
                .await
                .unwrap(),
            allowed(true)
        );
        assert_eq!(
            executor
                .execute("ecommerce_rd_purchase_release", &[json!("company-2")])
                .await
                .unwrap(),
            allowed(false)
        );
        assert_eq!(
            executor
                .execute(
                    "ecommerce_guard_file_authority",
                    &[
                        json!("a1"),
                        json!("u1"),
                        json!("r-sales"),
                        json!("company-1"),
                        json!("b1"),
                        json!("d1")
                    ]
                )
                .await
                .unwrap(),
            allowed(true)
        );
        assert_eq!(
            executor
                .execute(
                    "ecommerce_guard_file_authority",
                    &[
                        json!("a2"),
                        json!("u2"),
                        json!("r-viewer"),
                        json!("company-1"),
                        json!("b1"),
                        json!("d1")
                    ]
                )
                .await
                .unwrap(),
            allowed(false)
        );
        assert_eq!(
            executor
                .execute(
                    "ecommerce_guard_file_review",
                    &reviewer("a1", "u1", "r-sales", "d1")
                )
                .await
                .unwrap(),
            allowed(true)
        );
        assert_eq!(
            executor
                .execute(
                    "ecommerce_guard_file_module",
                    &[json!("a1"), json!("company-1"), json!("company-1")]
                )
                .await
                .unwrap(),
            allowed(true)
        );
        assert_eq!(
            executor
                .execute(
                    "ecommerce_guard_file_module",
                    &[json!("a3"), json!("company-2"), json!("company-2")]
                )
                .await
                .unwrap(),
            allowed(false)
        );
        assert_eq!(
            executor
                .execute("ecommerce_rd_package_obligations", &[json!("company-1")])
                .await
                .unwrap(),
            None
        );
        assert_eq!(
            executor
                .execute(
                    "ecommerce_rd_file_reviewer",
                    &reviewer("a1", "u1", "r-sales", "d1")[..8]
                )
                .await
                .unwrap(),
            None
        );
        pool.close().await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("DROP DATABASE \"{name}\"")))
            .execute(&mut admin)
            .await
            .unwrap();
    }
}
