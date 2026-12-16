//! Brand executive-metric postgres adapter: sqlx execution of the registered
//! `RD_METRIC_*` statements against the per-Holding pool.
//!
//! The statement is rebuilt with `QueryBuilder` from literal owner fragments
//! and positional binds. It is byte-identical (after `?` -> `$n`) to the exact
//! statement `native_read_sql::plan_brand_read` emits for the same kind; the
//! Organization node projection is the already-registered `ORG_NODES` source.

use crate::adapters::native_brand_metric::application::{BrandMetricFuture, BrandMetricRead};
use crate::adapters::native_brand_metric::domain::{
    validate, BrandMetricRequest, MetricKind, MetricRow,
};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;

/// Exact registered Organization node projection (same source as
/// `native_read_sql::ORG_NODES`).
const ORG_NODES: &str = "SELECT \"id\",\"kind\",\"slug\",\"display_name\",\"parent_id\",\"company_id\",\"branch_id\",\"status\",\"hierarchy_revision\" FROM organization_nodes";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "BRAND_METRIC_UNAVAILABLE",
        "The native Brand metric service is unavailable.",
    )
}

fn label_expr(kind: MetricKind) -> &'static str {
    match kind {
        MetricKind::ProfilesLabel => "'Configured profiles'",
        MetricKind::ProfilesBranch | MetricKind::UpdatesBranch => "b.display_name",
        MetricKind::UpdatesMonth => {
            "to_char(to_timestamp(p.updated_at/1000.0) AT TIME ZONE 'UTC','YYYY-MM')"
        }
    }
}

fn metric_query(request: &BrandMetricRequest) -> sqlx::QueryBuilder<sqlx::Postgres> {
    let mut query = sqlx::QueryBuilder::new(format!(
        "SELECT {} label,count(*)::text value FROM organization_brand_profiles p JOIN (",
        label_expr(request.kind)
    ));
    query.push(ORG_NODES);
    query.push(") b ON b.id=p.scope_id AND b.company_id=p.company_id AND b.kind='branch' AND b.status='active' WHERE p.scope_kind='branch' AND p.company_id=");
    query.push_bind(request.company_id.as_str());
    query.push(" AND (");
    query.push_bind(request.branch_id.as_deref());
    query.push("::text IS NULL OR p.scope_id=");
    query.push_bind(request.branch_id.as_deref());
    query.push(")");
    if let (Some(from), Some(to)) = (request.from, request.to_exclusive) {
        query.push(" AND p.updated_at>=");
        query.push_bind(from);
        query.push(" AND p.updated_at<");
        query.push_bind(to);
    }
    query.push(" GROUP BY 1 ORDER BY 1");
    query
}

/// Render the exact registered statement for one metric kind.
pub fn rendered_sql(request: &BrandMetricRequest) -> String {
    metric_query(request).into_sql().as_str().to_owned()
}

/// Pool-backed owner reader. The pool is the registered private Holding pool;
/// no TypeScript unit, plan or lock is involved in this read.
pub struct PgBrandMetricRead {
    pool: DatabasePool,
}

impl PgBrandMetricRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl BrandMetricRead for PgBrandMetricRead {
    fn metric_rows<'a>(
        &'a self,
        request: &'a BrandMetricRequest,
    ) -> BrandMetricFuture<'a, Vec<MetricRow>> {
        let pool = self.pool.clone();
        let request = request.clone();
        Box::pin(async move {
            validate(&request)?;
            let rows = metric_query(&request)
                .build()
                .fetch_all(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            rows.into_iter()
                .map(|row| {
                    Ok(MetricRow {
                        label: row.try_get::<String, _>("label").map_err(|_| unavailable())?,
                        value: row.try_get::<String, _>("value").map_err(|_| unavailable())?,
                    })
                })
                .collect()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::native_read_sql::{plan_brand_read, EvidenceFlags};
    use erpx_platform_runtime_server::public::http_support::serde_json::{json, Value};

    fn request(kind: MetricKind) -> BrandMetricRequest {
        BrandMetricRequest {
            kind,
            company_id: "co".into(),
            branch_id: Some("br".into()),
            from: kind.is_updates().then_some(1),
            to_exclusive: kind.is_updates().then_some(2),
        }
    }

    /// Convert the registered `?` statement into positional `$n` form.
    fn positional(sql: &str) -> String {
        let mut index = 0usize;
        let mut out = String::with_capacity(sql.len());
        for ch in sql.chars() {
            if ch == '?' {
                index += 1;
                out.push('$');
                out.push_str(&index.to_string());
            } else {
                out.push(ch);
            }
        }
        out
    }

    #[test]
    fn rendered_sql_matches_the_registered_owner_plan_byte_for_byte() {
        for kind in [
            MetricKind::ProfilesLabel,
            MetricKind::ProfilesBranch,
            MetricKind::UpdatesMonth,
            MetricKind::UpdatesBranch,
        ] {
            let mut values: Vec<Value> = vec![json!("co"), json!("br"), json!("br")];
            if kind.is_updates() {
                values.extend([json!(1), json!(2)]);
            }
            let planned = plan_brand_read(kind.as_str(), &values, EvidenceFlags::default()).unwrap();
            assert_eq!(rendered_sql(&request(kind)), positional(&planned.sql), "kind {}", kind.as_str());
        }
    }

    #[test]
    fn sql_never_contains_caller_text() {
        let mut req = request(MetricKind::UpdatesBranch);
        req.company_id = "co-DROP_TABLE_MARKER".into();
        let sql = rendered_sql(&req);
        assert!(!sql.contains("DROP_TABLE_MARKER"));
        assert!(sql.contains(ORG_NODES));
        assert!(sql.ends_with(" GROUP BY 1 ORDER BY 1"));
    }
}
