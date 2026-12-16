//! PostgreSQL suggestion sources for the G13 read, mirroring the retained
//! TS adapter (`adapters/social-text.ts`):
//!
//! - tags: the pinned `social_text_tag_suggestions` owner statement via
//!   [`super::notification_statement::plan_values_statement`] (binds:
//!   pattern, companyId, userId, now, now), executed on the Holding pool.
//! - mention accounts: `pc_collab_text_mention_accounts` SQL
//!   (`SELECT DISTINCT user_id FROM assignments WHERE company_id=? AND
//!   revoked_at IS NULL AND valid_from<=? AND valid_until>?`) on the
//!   Holding pool, rendered with `$n` placeholders.
//! - principals: the identity owner's Control read
//!   (`collaboration_mention_principals`).
//! - assistant name: `ag_rd_home_ai_name` SQL
//!   (`SELECT home_ai_name FROM ai_company_settings WHERE company_id=?`)
//!   on the Holding pool.
//! - record search: injected [`RecordSearchPort`]; composition binds the
//!   records native search (session-cookie transport) there.
//!
//! Every failure is a typed `BusinessError`; no read fails open to `[]`.

use super::notification_statement::{NotificationStatementInput, plan_values_statement};
use crate::application::social_text_suggestions::{
    SearchHit, SuggestionPrincipal, SuggestionSources,
};
use erpx_identity_access_server::public::collaboration_mention_principals::collaboration_mention_principals;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::Row;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "SOCIAL_TEXT_SUGGESTIONS_UNAVAILABLE",
        "The social text suggestions service is unavailable.",
    )
}

/// `$n` rendering of `SQL_COLLAB_TEXT_MENTION_ACCOUNTS` (identity control
/// read plan `pc_collab_text_mention_accounts`).
pub const MENTION_ACCOUNTS_SQL: &str = "SELECT DISTINCT user_id FROM assignments WHERE company_id=$1 AND revoked_at IS NULL AND valid_from<=$2 AND valid_until>$3";

/// `$n` rendering of the Agent `ag_rd_home_ai_name` statement.
pub const HOME_AI_NAME_SQL: &str =
    "SELECT home_ai_name FROM ai_company_settings WHERE company_id=$1";

/// Record reference search port, bound by composition (the retained TS
/// transport forwards the caller's session cookie to the records native
/// search route). `query` already carries the `@` prefix exactly as TS
/// builds it (`@q`, or bare `@` for an empty query).
pub trait RecordSearchPort: Send + Sync {
    fn search_references<'a>(
        &'a self,
        query: &'a str,
        cookie: Option<&'a str>,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<SearchHit>, BusinessError>> + Send + 'a>>;
}

/// Fail-closed search port for bindings without a records search: the TS
/// read propagates the search failure instead of returning empty hits.
pub struct UnavailableRecordSearch;

impl RecordSearchPort for UnavailableRecordSearch {
    fn search_references<'a>(
        &'a self,
        _query: &'a str,
        _cookie: Option<&'a str>,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<SearchHit>, BusinessError>> + Send + 'a>> {
        Box::pin(async move { Err(unavailable()) })
    }
}

/// Holding-pool sources plus the Control principal read and the injected
/// record search.
pub struct PgSuggestionSources {
    holding: DatabasePool,
    control: DatabasePool,
    search: Arc<dyn RecordSearchPort>,
}

impl PgSuggestionSources {
    pub fn new(
        holding: DatabasePool,
        control: DatabasePool,
        search: Arc<dyn RecordSearchPort>,
    ) -> Self {
        Self { holding, control, search }
    }

    /// Render the pinned tag statement with `$n` placeholders via the
    /// shared owner planner; bind order stays pattern/company/user/now/now.
    fn tag_statement(
        pattern: &str,
        company_id: &str,
        user_id: &str,
        now_ms: i64,
    ) -> Result<(String, Vec<serde_json::Value>), BusinessError> {
        let input = NotificationStatementInput {
            values_json: Some(
                serde_json::json!([pattern, company_id, user_id, now_ms, now_ms]).to_string(),
            ),
            ..Default::default()
        };
        let stmt = plan_values_statement("social_text_tag_suggestions", &input)
            .ok_or_else(unavailable)??;
        let mut sql = String::with_capacity(stmt.sql.len() + 8);
        let mut index = 0usize;
        for ch in stmt.sql.chars() {
            if ch == '?' {
                index += 1;
                sql.push('$');
                sql.push_str(&index.to_string());
            } else {
                sql.push(ch);
            }
        }
        Ok((sql, stmt.values))
    }
}

impl SuggestionSources for PgSuggestionSources {
    async fn tag_suggestions(
        &self,
        pattern: &str,
        company_id: &str,
        user_id: &str,
        now_ms: i64,
    ) -> Result<Vec<String>, BusinessError> {
        let (sql, values) = Self::tag_statement(pattern, company_id, user_id, now_ms)?;
        // SQL is the pinned owner statement with `?` rendered to `$n`;
        // no caller text is spliced.
        let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()));
        for value in &values {
            query = match value {
                serde_json::Value::String(s) => query.bind(s.clone()),
                serde_json::Value::Number(n) => match n.as_i64() {
                    Some(v) => query.bind(v),
                    None => return Err(unavailable()),
                },
                _ => return Err(unavailable()),
            };
        }
        let rows = query
            .fetch_all(self.holding.raw())
            .await
            .map_err(|_| unavailable())?;
        rows.into_iter()
            .map(|row| row.try_get::<String, _>("tag").map_err(|_| unavailable()))
            .collect()
    }

    async fn mention_account_ids(
        &self,
        company_id: &str,
        now_ms: i64,
    ) -> Result<Vec<String>, BusinessError> {
        let rows = sqlx::query(MENTION_ACCOUNTS_SQL)
            .bind(company_id)
            .bind(now_ms)
            .bind(now_ms)
            .fetch_all(self.holding.raw())
            .await
            .map_err(|_| unavailable())?;
        rows.into_iter()
            .map(|row| row.try_get::<String, _>("user_id").map_err(|_| unavailable()))
            .collect()
    }

    async fn mention_principals(
        &self,
        ids: &[String],
    ) -> Result<Vec<SuggestionPrincipal>, BusinessError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let principals = collaboration_mention_principals(&self.control, ids).await?;
        Ok(principals
            .into_iter()
            .map(|p| SuggestionPrincipal {
                user_id: p.user_id,
                display_name: p.display_name,
            })
            .collect())
    }

    async fn assistant_name(
        &self,
        company_id: &str,
    ) -> Result<Option<String>, BusinessError> {
        let row = sqlx::query(HOME_AI_NAME_SQL)
            .bind(company_id)
            .fetch_optional(self.holding.raw())
            .await
            .map_err(|_| unavailable())?;
        match row {
            Some(row) => Ok(Some(
                row.try_get::<String, _>("home_ai_name")
                    .map_err(|_| unavailable())?,
            )),
            None => Ok(None),
        }
    }

    async fn search_references(
        &self,
        query: &str,
        cookie: Option<&str>,
    ) -> Result<Vec<SearchHit>, BusinessError> {
        self.search.search_references(query, cookie).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tag_statement_uses_owner_plan_with_dollar_placeholders() {
        let (sql, values) =
            PgSuggestionSources::tag_statement("al%", "c1", "u1", 42).unwrap();
        assert!(sql.starts_with("SELECT DISTINCT t.tag FROM social_topics t WHERE lower(t.tag) LIKE $1 AND EXISTS(SELECT 1 FROM social_posts p WHERE p.company_id=$2"), "{}", &sql[..120.min(sql.len())]);
        assert!(sql.ends_with("ORDER BY t.tag LIMIT 12"));
        assert!(!sql.contains('?'));
        assert_eq!(values.len(), 5);
        assert_eq!(values[0], serde_json::json!("al%"));
        assert_eq!(values[1], serde_json::json!("c1"));
        assert_eq!(values[2], serde_json::json!("u1"));
        assert_eq!(values[3], serde_json::json!(42));
        assert_eq!(values[4], serde_json::json!(42));
    }

    #[test]
    fn unavailable_search_fails_closed() {
        let search = UnavailableRecordSearch;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let err = rt.block_on(async { search.search_references("@a", None).await });
        assert!(err.is_err());
    }
}
