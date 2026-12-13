//! sqlx/Postgres execution for the native handover-view staff-task
//! versions read.
//!
//! This is the only layer that owns SQL text or touches the pool for the
//! versions read. The statement is the byte-identical
//! `operations_handover_view_versions` owner literal retired from the
//! collaboration planner; `render_placeholders` only translates PostgreSQL
//! `?` placeholders to sqlx `$n`, never a predicate or bind order. Snapshot,
//! daily-plan, staff-directory and PMS facts stay composition ports.

use crate::application::native_r3_handover_view::{HandoverVersionsRead, ViewFuture};
use crate::domain::native_r3_handover_view::{render_versions_sql, unavailable_error};
use erpx_platform_runtime_server::public::postgres::DatabasePool;

/// Translate owner `?` placeholders to sqlx `$n` without changing any
/// other byte of the registered statement.
pub fn render_placeholders(literal: &str) -> String {
    let mut next = 0usize;
    literal
        .chars()
        .map(|c| {
            if c == '?' {
                next += 1;
                format!("${next}")
            } else {
                c.to_string()
            }
        })
        .collect()
}

/// Postgres-backed owner versions reader. Composition supplies the pool;
/// no caller can supply SQL, a predicate or a Company outside the routing
/// target.
pub struct PgHandoverVersionsSource {
    pool: DatabasePool,
}

impl PgHandoverVersionsSource {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl HandoverVersionsRead for PgHandoverVersionsSource {
    fn versions<'a>(
        &'a self,
        company: &'a str,
        ids: &'a [String],
    ) -> ViewFuture<'a, Vec<(String, i64)>> {
        let pool = self.pool.clone();
        let company = company.to_owned();
        let ids = ids.to_vec();
        Box::pin(async move {
            if ids.is_empty() {
                return Ok(Vec::new());
            }
            let sql = render_placeholders(&render_versions_sql(ids.len()));
            let mut query = sqlx::query_as::<_, (String, i64)>(sqlx::AssertSqlSafe(sql))
                .bind(company.as_str());
            for id in &ids {
                query = query.bind(id.as_str());
            }
            let rows = query
                .fetch_all(pool.raw())
                .await
                .map_err(|_| unavailable_error())?;
            Ok(rows
                .into_iter()
                .map(|(id, version)| (id, version))
                .collect())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::native_r3_handover_view::VIEW_T_FROM;

    #[test]
    fn postgres_rendering_keeps_owner_bytes_and_bind_order() {
        let rendered = render_placeholders(&render_versions_sql(2));
        assert!(rendered.contains("t.company_id=$1 AND t.id IN ($2,$3)"));
        assert!(rendered.contains("SELECT \"id\", \"company_id\", \"branch_id\""));
        assert!(rendered.contains("\"updated_at\" FROM staff_tasks) t"));
        assert!(VIEW_T_FROM.contains("FROM staff_tasks"));
        assert_eq!(rendered.matches('$').count(), 3);
    }
}
