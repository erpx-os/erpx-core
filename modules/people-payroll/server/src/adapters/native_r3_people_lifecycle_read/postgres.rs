//! sqlx execution for the people-payroll-owned lifecycle reads.
//! Each statement is the registered `people_payroll_rd_lifecycle_*`
//! plan (`native_read_sql.rs`), `?` renumbered to `$n` and executed
//! on the holding pool, mirroring the retained `nativePeoplePayrollReadAll`
//! calls. Rows project dynamically (column types probed in order:
//! i64, f64, bool, text, json), as in the org-drafts slice.

use super::application::{LifecycleFuture, LifecycleReadStore};
use super::domain::{LifecycleActor, unavailable};
use crate::adapters::native_read_sql::{
    RD_LIFECYCLE_ACCESS_PACKAGES, RD_LIFECYCLE_ACTIVE_PEOPLE, RD_LIFECYCLE_GPO_JOBS,
    RD_LIFECYCLE_PREPARATION_TASKS, RD_LIFECYCLE_PREPARATION_TASKS_DIRECTORY, RD_LIFECYCLE_ROSTER,
    RD_LIFECYCLE_SETTINGS, read_statement,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::BusinessError;
use serde_json::Value;
use sqlx::{Column, Row};

/// `?` -> `$n` outside single-quoted literals (registry SQL shape).
pub fn numbered(sql: &str) -> String {
    let mut out = String::with_capacity(sql.len() + 8);
    let mut index = 0usize;
    let mut chars = sql.chars().peekable();
    let mut in_literal = false;
    while let Some(ch) = chars.next() {
        match ch {
            '\'' => {
                out.push(ch);
                if in_literal && chars.peek() == Some(&'\'') {
                    out.push(chars.next().unwrap());
                } else {
                    in_literal = !in_literal;
                }
            }
            '?' if !in_literal => {
                index += 1;
                out.push('$');
                out.push_str(&index.to_string());
            }
            _ => out.push(ch),
        }
    }
    out
}

fn statement_sql(kind: &str) -> Result<String, BusinessError> {
    let statement = read_statement(kind).ok_or_else(unavailable)?;
    Ok(numbered(statement.sql))
}

/// Dynamic row projection (column types probed in order:
/// i64, f64, bool, text, json — dates fall through to Value).
fn row_value(row: &sqlx::postgres::PgRow) -> Value {
    let mut map = serde_json::Map::new();
    for column in row.columns() {
        let name = column.name().to_owned();
        let value = if let Ok(value) = row.try_get::<i64, _>(name.as_str()) {
            Value::Number(value.into())
        } else if let Ok(value) = row.try_get::<f64, _>(name.as_str()) {
            serde_json::Number::from_f64(value).map_or(Value::Null, Value::Number)
        } else if let Ok(value) = row.try_get::<bool, _>(name.as_str()) {
            Value::Bool(value)
        } else if let Ok(value) = row.try_get::<String, _>(name.as_str()) {
            Value::String(value)
        } else if let Ok(value) = row.try_get::<Value, _>(name.as_str()) {
            value
        } else {
            Value::Null
        };
        map.insert(name, value);
    }
    Value::Object(map)
}

/// One Pg reader implementing the owned lifecycle read ports.
pub struct PgLifecycleRead {
    pool: DatabasePool,
}

impl PgLifecycleRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }

    async fn company_rows(
        &self,
        kind: &str,
        company_id: &str,
    ) -> Result<Vec<Value>, BusinessError> {
        let sql = statement_sql(kind)?;
        let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
            .bind(company_id)
            .fetch_all(self.pool.raw())
            .await
            .map_err(|_| unavailable())?;
        Ok(rows.iter().map(row_value).collect())
    }
}

impl LifecycleReadStore for PgLifecycleRead {
    fn packages<'a>(&'a self, company_id: &'a str) -> LifecycleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            self.company_rows(RD_LIFECYCLE_ACCESS_PACKAGES, company_id)
                .await
        })
    }

    fn settings<'a>(&'a self, company_id: &'a str) -> LifecycleFuture<'a, Option<Value>> {
        Box::pin(async move {
            let sql = statement_sql(RD_LIFECYCLE_SETTINGS)?;
            let row = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(company_id)
                .fetch_optional(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(row.as_ref().map(row_value))
        })
    }

    fn roster<'a>(
        &'a self,
        actor: &'a LifecycleActor,
        company_id: &'a str,
    ) -> LifecycleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let sql = statement_sql(RD_LIFECYCLE_ROSTER)?;
            let branch = actor.branch_id.clone();
            let department = actor.department_id.clone();
            let rows = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()))
                .bind(company_id)
                .bind(branch.clone())
                .bind(branch)
                .bind(department.clone())
                .bind(department)
                .fetch_all(self.pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(rows.iter().map(row_value).collect())
        })
    }

    fn tasks<'a>(&'a self, company_id: &'a str, hr_view: bool) -> LifecycleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            let kind = if hr_view {
                RD_LIFECYCLE_PREPARATION_TASKS
            } else {
                RD_LIFECYCLE_PREPARATION_TASKS_DIRECTORY
            };
            self.company_rows(kind, company_id).await
        })
    }

    fn gpo_jobs<'a>(&'a self, company_id: &'a str) -> LifecycleFuture<'a, Vec<Value>> {
        Box::pin(async move { self.company_rows(RD_LIFECYCLE_GPO_JOBS, company_id).await })
    }

    fn managers<'a>(&'a self, company_id: &'a str) -> LifecycleFuture<'a, Vec<Value>> {
        Box::pin(async move {
            self.company_rows(RD_LIFECYCLE_ACTIVE_PEOPLE, company_id)
                .await
        })
    }
}
