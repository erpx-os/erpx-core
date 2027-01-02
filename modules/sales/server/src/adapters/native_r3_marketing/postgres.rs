//! PostgreSQL reads bound to a caller-owned SERIALIZABLE transaction.
use crate::adapters::native_r3_marketing::application::{
    DetailRows, MarketingFuture, MarketingInput, MarketingStore, WorkspaceRows,
};
use crate::adapters::native_r3_marketing::domain::{
    assets_sql, branches_sql, campaign_summary_sql, campaigns_sql, candidate_detail_sql,
    candidate_source_sql, candidates_sql, cost_sources_sql, creative_sql, form_content_sql,
    history_sql, presentation_refs, publications_sql, request_invalid,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::Value;
use sqlx::{Connection, PgConnection, Row, types::Json};

pub struct PgMarketingStore {
    pool: DatabasePool,
}
impl PgMarketingStore {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "MARKETING_READ_UNAVAILABLE",
        "The native Marketing read is unavailable.",
    )
}

fn numeric_overflow() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "DATABASE_NUMBER_OUT_OF_RANGE",
        "The request could not be completed.",
    )
}

/// `to_jsonb(row)` bypasses the TypeScript adapter's INT8/NUMERIC parsers.
/// Match its safe-number boundary before a JSON number can be rounded by JS.
/// Inspect only top-level columns: JSON/JSONB columns are returned as
/// serialized strings by that adapter, rather than recursively parsed there.
fn safe_row(value: Value) -> Result<Value, BusinessError> {
    const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
    let object = value.as_object().ok_or_else(unavailable)?;
    for value in object.values() {
        if let Value::Number(number) = value {
            let n = number.as_f64().ok_or_else(numeric_overflow)?;
            if !n.is_finite() || (n.fract() == 0.0 && n.abs() > MAX_SAFE) {
                return Err(numeric_overflow());
            }
        }
    }
    Ok(value)
}

async fn fetch_all(
    connection: &mut PgConnection,
    sql: sqlx::query::Query<'_, sqlx::Postgres, sqlx::postgres::PgArguments>,
) -> Result<Vec<Value>, BusinessError> {
    let rows = sql
        .fetch_all(&mut *connection)
        .await
        .map_err(|_| unavailable())?;
    rows.into_iter()
        .map(|row| {
            let value: Json<Value> = row.try_get("value").map_err(|_| unavailable())?;
            safe_row(value.0)
        })
        .collect()
}

/// Caller must establish and retain selected IAM and Marketing purchase
/// admission on this same connection before invoking this function
/// (see `backend.rs`); the purchase-source probe for detail runs there too.
pub async fn read_workspace_on_connection(
    c: &mut PgConnection,
    input: MarketingInput<'_>,
) -> Result<WorkspaceRows, BusinessError> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await
            .map_err(|_| unavailable())?
            != "serializable"
    {
        return Err(unavailable());
    }
    let assets = fetch_all(c, sqlx::query(assets_sql()).bind(input.company_id)).await?;
    let candidates = fetch_all(
        c,
        sqlx::query(sqlx::AssertSqlSafe(candidates_sql(input.enforced)))
            .bind(input.company_id)
            .bind(input.branch_id)
            .bind(input.department_id),
    )
    .await?;
    let branches = fetch_all(
        c,
        sqlx::query(branches_sql())
            .bind(input.company_id)
            .bind(input.branch_id),
    )
    .await?;
    let campaign_summary = fetch_all(
        c,
        sqlx::query(sqlx::AssertSqlSafe(campaign_summary_sql(input.enforced)))
            .bind(input.company_id)
            .bind(input.branch_id)
            .bind(input.department_id),
    )
    .await?;
    let campaigns = fetch_all(c, sqlx::query(campaigns_sql()).bind(input.company_id)).await?;
    let cost_sources = if input.can_link_cost && input.finance_history {
        fetch_all(c, sqlx::query(cost_sources_sql()).bind(input.company_id)).await?
    } else {
        Vec::new()
    };
    // Form readiness content/creative rows, one pair per form asset.
    let mut form_content: Vec<(String, Value)> = Vec::new();
    let mut form_media: Vec<(String, Value)> = Vec::new();
    for asset in &assets {
        if asset.get("kind").and_then(Value::as_str) != Some("form") {
            continue;
        }
        let asset_id = asset
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(unavailable)?
            .to_owned();
        let configuration = asset
            .get("configuration_json")
            .cloned()
            .unwrap_or(Value::Null);
        let refs = presentation_refs(&configuration)?;
        if let (Some(content_id), Some(version)) =
            (refs.content_asset_id.clone(), refs.content_version)
        {
            let rows = fetch_all(
                c,
                sqlx::query(form_content_sql())
                    .bind(input.company_id)
                    .bind(&content_id)
                    .bind(version),
            )
            .await?;
            if let Some(row) = rows.into_iter().next() {
                form_content.push((asset_id.clone(), row));
            }
        }
        if let (Some(publication_id), Some(content_id)) =
            (refs.media_publication_id, refs.content_asset_id)
        {
            let rows = fetch_all(
                c,
                sqlx::query(creative_sql())
                    .bind(&publication_id)
                    .bind(&publication_id)
                    .bind(input.company_id)
                    .bind(&content_id),
            )
            .await?;
            if let Some(row) = rows.into_iter().next() {
                form_media.push((asset_id, row));
            }
        }
    }
    let mut content_publications: Vec<(String, Vec<Value>)> = Vec::new();
    if input.publications_readable {
        for asset in &assets {
            if asset.get("kind").and_then(Value::as_str) == Some("content")
                && asset.get("status").and_then(Value::as_str) == Some("active")
            {
                let asset_id = asset
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or_else(unavailable)?
                    .to_owned();
                let items = fetch_all(
                    c,
                    sqlx::query(publications_sql())
                        .bind(input.company_id)
                        .bind(&asset_id),
                )
                .await?;
                content_publications.push((asset_id, items));
            }
        }
    }
    Ok(WorkspaceRows {
        assets,
        candidates,
        branches,
        campaign_summary,
        campaigns,
        cost_sources,
        form_content,
        form_media,
        content_publications,
    })
}

/// Detail rows on the caller's connection; the guarded purchase-source
/// probe runs in the backend before this read under enforcement.
pub async fn read_detail_on_connection(
    c: &mut PgConnection,
    input: MarketingInput<'_>,
    candidate_id: &str,
) -> Result<DetailRows, BusinessError> {
    if !c.is_in_transaction()
        || sqlx::query_scalar::<_, String>("SHOW transaction_isolation")
            .fetch_one(&mut *c)
            .await
            .map_err(|_| unavailable())?
            != "serializable"
    {
        return Err(unavailable());
    }
    let candidate = fetch_all(
        c,
        sqlx::query(candidate_detail_sql())
            .bind(input.company_id)
            .bind(input.branch_id)
            .bind(input.department_id)
            .bind(candidate_id),
    )
    .await?
    .into_iter()
    .next();
    let history = if candidate.is_some() {
        fetch_all(
            c,
            sqlx::query(history_sql())
                .bind(candidate_id)
                .bind(input.company_id),
        )
        .await?
    } else {
        Vec::new()
    };
    Ok(DetailRows { candidate, history })
}

/// Guarded candidate source probe (`marketing-purchase-source-candidate`).
pub async fn candidate_source_exists_on_connection(
    c: &mut PgConnection,
    input: MarketingInput<'_>,
    candidate_id: &str,
) -> Result<bool, BusinessError> {
    let found: Option<i64> = sqlx::query_scalar(candidate_source_sql())
        .bind(candidate_id)
        .bind(input.company_id)
        .bind(input.branch_id)
        .bind(input.department_id)
        .fetch_optional(&mut *c)
        .await
        .map_err(|_| unavailable())?;
    Ok(found.is_some())
}

impl MarketingStore for PgMarketingStore {
    fn workspace<'a>(&'a self, input: MarketingInput<'a>) -> MarketingFuture<'a, WorkspaceRows> {
        if input.company_id.is_empty() || input.user_id.is_empty() {
            return Box::pin(async { Err(request_invalid()) });
        }
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = input.company_id.to_owned();
        let branch = input.branch_id.map(str::to_owned);
        let department = input.department_id.map(str::to_owned);
        let user = input.user_id.to_owned();
        let candidate = input.candidate_id.map(str::to_owned);
        let (enforced, can_link_cost, finance_history, publications_readable) = (
            input.enforced,
            input.can_link_cost,
            input.finance_history,
            input.publications_readable,
        );
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let branch = branch.clone();
                let department = department.clone();
                let user = user.clone();
                let candidate = candidate.clone();
                Box::pin(async move {
                    let input = MarketingInput {
                        company_id: &company,
                        branch_id: branch.as_deref(),
                        department_id: department.as_deref(),
                        user_id: &user,
                        candidate_id: candidate.as_deref(),
                        enforced,
                        can_link_cost,
                        finance_history,
                        publications_readable,
                    };
                    read_workspace_on_connection(connection, input)
                        .await
                        .map_err(PgTransactionError::from)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }

    fn detail<'a>(
        &'a self,
        input: MarketingInput<'a>,
        candidate_id: &'a str,
    ) -> MarketingFuture<'a, DetailRows> {
        if input.company_id.is_empty() || input.user_id.is_empty() {
            return Box::pin(async { Err(request_invalid()) });
        }
        let unit = PgUnitOfWork::new(self.pool.clone());
        let company = input.company_id.to_owned();
        let branch = input.branch_id.map(str::to_owned);
        let department = input.department_id.map(str::to_owned);
        let user = input.user_id.to_owned();
        let candidate = input.candidate_id.map(str::to_owned);
        let target = candidate_id.to_owned();
        let (enforced, can_link_cost, finance_history, publications_readable) = (
            input.enforced,
            input.can_link_cost,
            input.finance_history,
            input.publications_readable,
        );
        Box::pin(async move {
            unit.run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                let company = company.clone();
                let branch = branch.clone();
                let department = department.clone();
                let user = user.clone();
                let candidate = candidate.clone();
                let target = target.clone();
                Box::pin(async move {
                    let input = MarketingInput {
                        company_id: &company,
                        branch_id: branch.as_deref(),
                        department_id: department.as_deref(),
                        user_id: &user,
                        candidate_id: candidate.as_deref(),
                        enforced,
                        can_link_cost,
                        finance_history,
                        publications_readable,
                    };
                    read_detail_on_connection(connection, input, &target)
                        .await
                        .map_err(PgTransactionError::from)
                })
            })
            .await
            .map_err(|error| match error {
                PgTransactionError::Business(error) => error,
                PgTransactionError::Persistence(_) => unavailable(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_only_unsafe_top_level_database_numbers() {
        assert!(safe_row(json!({"amount": 9_007_199_254_740_991_i64})).is_ok());
        assert_eq!(
            safe_row(json!({"amount": 9_007_199_254_740_992_i64}))
                .unwrap_err()
                .code,
            "DATABASE_NUMBER_OUT_OF_RANGE"
        );
        assert!(safe_row(json!({"amount": 1.25, "text": "9007199254740992"})).is_ok());
    }

    use erpx_platform_runtime_server::public::postgres::{
        DatabaseConfig, PoolLimits, connect_pool_lazy,
    };
    use std::time::Duration;

    fn store() -> PgMarketingStore {
        let config = DatabaseConfig::from_url("postgres://unused.invalid/erpx").unwrap();
        let pool = connect_pool_lazy(
            &config,
            PoolLimits {
                max_connections: 1,
                acquire_timeout: Duration::from_secs(1),
            },
        )
        .unwrap();
        PgMarketingStore::new(pool)
    }

    fn input() -> MarketingInput<'static> {
        MarketingInput {
            company_id: "company",
            branch_id: Some("branch"),
            department_id: None,
            user_id: "owner",
            candidate_id: None,
            enforced: true,
            can_link_cost: true,
            finance_history: true,
            publications_readable: true,
        }
    }

    #[tokio::test]
    async fn store_rejects_unscoped_input_without_a_database() {
        let mut unscoped = input();
        unscoped.company_id = "";
        let error = store().workspace(unscoped).await.unwrap_err();
        assert_eq!(error.code, "MARKETING_REQUEST_INVALID");
        let mut anonymous = input();
        anonymous.user_id = "";
        let error = store().detail(anonymous, "candidate-1").await.unwrap_err();
        assert_eq!(error.code, "MARKETING_REQUEST_INVALID");
    }

    #[test]
    fn statements_are_company_scoped_and_read_only() {
        for sql in [
            assets_sql().to_owned(),
            candidates_sql(true),
            candidates_sql(false),
            candidate_detail_sql().to_owned(),
            branches_sql().to_owned(),
            campaigns_sql().to_owned(),
        ] {
            assert!(sql.contains("company_id=$1") || sql.contains("company_id = $1"));
            let upper = sql.to_ascii_uppercase();
            let words: Vec<&str> = upper
                .split(|c: char| !c.is_ascii_alphanumeric())
                .collect();
            for word in ["INSERT", "UPDATE", "DELETE"] {
                assert!(!words.contains(&word));
            }
        }
    }
}
