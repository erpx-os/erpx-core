//! Identity-owned collaboration mention-principal reads ported from
//! `adapters/collaboration-mention-principals.ts`
//! (`collaborationMentionPrincipals`).
//!
//! The statement is the byte-pinned Control read-plan statement
//! (`pc_principal_display_ids`) rendered with PostgreSQL `$n`
//! placeholders for sqlx; the JSON id-list bind is validated through
//! the same `control_read_plan::plan` boundary the TypeScript adapter
//! resolves, so an out-of-bound input fails before any SQL runs. The
//! read runs on the Control pool (principal display names live on
//! the Control `principals` table), exactly as the retained adapter
//! receives its `control` argument. No HTTP route exists for this
//! read in the identity owner: Collaboration's social-text
//! application consumes this port behind its own mention route,
//! mirroring `records_principal_search`.
use super::control_read_plan::{PC_PRINCIPAL_DISPLAY_IDS, plan};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde_json::json;
use sqlx::{Executor, PgConnection, Postgres, Row};

/// `$n` rendering of `SQL_PRINCIPAL_DISPLAY_IDS` (bind: JSON id list).
pub const PRINCIPALS_SQL: &str = r#"SELECT user_id,display_name FROM principals WHERE status='active' AND user_id IN (SELECT jsonb_array_elements_text($1::jsonb)) ORDER BY display_name,user_id"#;

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "COLLABORATION_MENTION_PRINCIPALS_UNAVAILABLE",
        "The native collaboration mention principals service is unavailable.",
    )
}

/// One Control principal row from `collaborationMentionPrincipals`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MentionPrincipal {
    pub user_id: String,
    pub display_name: String,
}

/// JSON-list bind for `pc_principal_display_ids`:
/// `JSON.stringify(ids)` in the retained TS adapter.
pub fn principals_bind(ids: &[String]) -> Result<String, BusinessError> {
    let encoded = serde_json::to_string(ids).map_err(|_| unavailable())?;
    plan(PC_PRINCIPAL_DISPLAY_IDS, &[json!(encoded)])?;
    Ok(encoded)
}

async fn principals_with<'c, E>(
    control: E,
    ids: &[String],
) -> Result<Vec<MentionPrincipal>, BusinessError>
where
    E: Executor<'c, Database = Postgres>,
{
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let encoded = principals_bind(ids)?;
    let rows = sqlx::query(PRINCIPALS_SQL)
        .bind(encoded)
        .fetch_all(control)
        .await
        .map_err(|_| unavailable())?;
    rows.into_iter()
        .map(|row| {
            Ok(MentionPrincipal {
                user_id: row.try_get("user_id").map_err(|_| unavailable())?,
                display_name: row.try_get("display_name").map_err(|_| unavailable())?,
            })
        })
        .collect()
}

/// Active principals for exactly the caller-visible ids; empty input
/// short-circuits without SQL (the retained TS adapter executes the
/// empty JSON list, which selects no rows).
pub async fn collaboration_mention_principals(
    control: &DatabasePool,
    ids: &[String],
) -> Result<Vec<MentionPrincipal>, BusinessError> {
    principals_with(control.raw(), ids).await
}

/// The same read on the caller's already-open Control transaction.
pub async fn collaboration_mention_principals_on(
    control: &mut PgConnection,
    ids: &[String],
) -> Result<Vec<MentionPrincipal>, BusinessError> {
    principals_with(&mut *control, ids).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::control_read_plan::SQL_PRINCIPAL_DISPLAY_IDS;

    fn normalized(sql: &str) -> String {
        let mut out = String::new();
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
        out
    }

    #[test]
    fn sql_matches_the_pinned_read_plan_statement() {
        assert_eq!(PRINCIPALS_SQL, normalized(SQL_PRINCIPAL_DISPLAY_IDS));
    }

    #[test]
    fn principals_bind_keeps_the_retained_ts_encoding() {
        assert_eq!(
            principals_bind(&["u1".to_owned(), "u2".to_owned()]).unwrap(),
            r#"["u1","u2"]"#
        );
        assert_eq!(principals_bind(&[]).unwrap(), "[]");
    }

    #[test]
    fn out_of_bound_inputs_fail_before_sql() {
        let oversized = vec!["x".repeat(5000)];
        assert!(principals_bind(&oversized).is_err());
    }
}
