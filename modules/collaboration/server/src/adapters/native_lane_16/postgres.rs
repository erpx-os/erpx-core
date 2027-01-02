//! sqlx execution for lane 16. This is the only module that owns SQL text or
//! touches the pool. The constants are the byte-identical literals retired from
//! `adapters/people-app-entrypoint-facts.ts`; `render_sql` only translates the
//! PostgreSQL `?` placeholders to sqlx's `$n`, never a predicate or bind order.

use super::application::{LaneReadFuture, PushSettingsRead, SentNoticeRead};
use super::domain::TaskOrigin;
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::Row;

/// Exact retired TypeScript literal rendered by `socialTaskOriginBy('post_id','task_id')`.
pub const SQL_TASK_ORIGIN: &str = "SELECT post_id FROM social_task_origins WHERE task_id=?";

/// The task-origin read is Company-fenced on the native side. The owner adds
/// the scope predicate; the caller cannot select another Company's origin.
pub const SQL_TASK_ORIGIN_SCOPED: &str =
    "SELECT post_id FROM social_task_origins WHERE task_id=? AND company_id=?";

pub fn render_sql(literal: &str) -> String {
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

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "LANE_16_NATIVE_READ_UNAVAILABLE",
        "The native Collaboration sent-notice read is unavailable.",
    )
}

pub fn hash(value: &str) -> String {
    Sha256::digest(value.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Postgres-backed owner reader. Composition supplies the pool; no caller can
/// supply SQL, a predicate or a Company outside the routing target.
pub struct PgSentNoticeRead {
    pool: DatabasePool,
}

impl PgSentNoticeRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl SentNoticeRead for PgSentNoticeRead {
    fn task_origin<'a>(
        &'a self,
        company: &'a str,
        task: &'a str,
    ) -> LaneReadFuture<'a, Option<TaskOrigin>> {
        let pool = self.pool.clone();
        let company = company.to_owned();
        let task = task.to_owned();
        Box::pin(async move {
            let sql = render_sql(SQL_TASK_ORIGIN_SCOPED);
            let row = sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(task.as_str())
                .bind(company.as_str())
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.map(|row| {
                Ok(TaskOrigin {
                    post_id: row.try_get("post_id").map_err(|_| unavailable())?,
                })
            })
            .transpose()
        })
    }

    fn notice_delivery_count<'a>(
        &'a self,
        company: &'a str,
        event_key: &'a str,
    ) -> LaneReadFuture<'a, Option<i64>> {
        let pool = self.pool.clone();
        let company = company.to_owned();
        let event_key = event_key.to_owned();
        Box::pin(async move {
            let sql = render_sql(SQL_NOTICE_DELIVERY_COUNT);
            let n: i32 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                .bind(company.as_str())
                .bind(event_key.as_str())
                .fetch_one(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(Some(i64::from(n)))
        })
    }
}

/// Exact retired TypeScript literal for the push preferences read.
pub const SQL_PUSH_PREFERENCES: &str =
    "SELECT * FROM push_preferences WHERE company_id=? AND user_id=?";
/// Exact retired TypeScript literal for the per-session subscription count.
pub const SQL_PUSH_SESSION_COUNT: &str = "SELECT count(*)::int n FROM push_subscriptions WHERE company_id=? AND user_id=? AND session_id=?";
/// Exact retired TypeScript literal for the sent-notice delivery count. The
/// line break before `WHERE` is retained byte for byte from the retired
/// TypeScript literal (132 bytes, two binds).
pub const SQL_NOTICE_DELIVERY_COUNT: &str = "SELECT count(*)::int n FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id
        WHERE e.company_id=? AND e.event_key=?";
/// Exact retired TypeScript literal for the endpoint owner lookup.
pub const SQL_PUSH_ENDPOINT_OWNER: &str =
    "SELECT id,user_id,session_id FROM push_subscriptions WHERE company_id=? AND endpoint_hash=?";

/// Postgres-backed owner reader for the push registration reads.
pub struct PgPushSettingsRead {
    pool: DatabasePool,
}

impl PgPushSettingsRead {
    pub fn new(pool: DatabasePool) -> Self {
        Self { pool }
    }
}

impl PushSettingsRead for PgPushSettingsRead {
    fn preferences<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
    ) -> LaneReadFuture<'a, Option<serde_json::Value>> {
        let pool = self.pool.clone();
        let company = company.to_owned();
        let user = user.to_owned();
        Box::pin(async move {
            let sql = render_sql(SQL_PUSH_PREFERENCES);
            let row = sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(company.as_str())
                .bind(user.as_str())
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            let Some(row) = row else {
                return Ok(None);
            };
            Ok(Some(serde_json::json!({
                "enabled": row.try_get::<bool, _>("enabled").map_err(|_| unavailable())?,
                "work_enabled": row.try_get::<bool, _>("work_enabled").map_err(|_| unavailable())?,
                "mention_enabled": row.try_get::<bool, _>("mention_enabled").map_err(|_| unavailable())?,
                "system_enabled": row.try_get::<bool, _>("system_enabled").map_err(|_| unavailable())?,
                "calendar_enabled": row.try_get::<bool, _>("calendar_enabled").map_err(|_| unavailable())?,
                "notice_enabled": row.try_get::<bool, _>("notice_enabled").map_err(|_| unavailable())?,
                "quiet_start_minute": row.try_get::<Option<i32>, _>("quiet_start_minute").map_err(|_| unavailable())?,
                "quiet_end_minute": row.try_get::<Option<i32>, _>("quiet_end_minute").map_err(|_| unavailable())?,
            })))
        })
    }

    fn session_count<'a>(
        &'a self,
        company: &'a str,
        user: &'a str,
        session: &'a str,
    ) -> LaneReadFuture<'a, Option<i64>> {
        let pool = self.pool.clone();
        let company = company.to_owned();
        let user = user.to_owned();
        let session = session.to_owned();
        Box::pin(async move {
            let sql = render_sql(SQL_PUSH_SESSION_COUNT);
            let n: i32 = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
                .bind(company.as_str())
                .bind(user.as_str())
                .bind(session.as_str())
                .fetch_one(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            Ok(Some(i64::from(n)))
        })
    }

    fn endpoint_owner<'a>(
        &'a self,
        company: &'a str,
        hash: &'a str,
    ) -> LaneReadFuture<'a, Option<serde_json::Value>> {
        let pool = self.pool.clone();
        let company = company.to_owned();
        let hash = hash.to_owned();
        Box::pin(async move {
            let sql = render_sql(SQL_PUSH_ENDPOINT_OWNER);
            let row = sqlx::query(sqlx::AssertSqlSafe(sql))
                .bind(company.as_str())
                .bind(hash.as_str())
                .fetch_optional(pool.raw())
                .await
                .map_err(|_| unavailable())?;
            row.map(|row| {
                Ok(serde_json::json!({
                    "id": row.try_get::<String, _>("id").map_err(|_| unavailable())?,
                    "user_id": row.try_get::<String, _>("user_id").map_err(|_| unavailable())?,
                    "session_id": row.try_get::<String, _>("session_id").map_err(|_| unavailable())?,
                }))
            })
            .transpose()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sql_oracles_are_pinned() {
        assert_eq!(
            hash(SQL_TASK_ORIGIN),
            "908c925016c228ff04f3934739a7da0877bccda710e3107bc8588642034d6f14"
        );
    }

    #[test]
    fn rendered_sql_translates_placeholders_without_changing_predicates() {
        assert_eq!(
            render_sql(SQL_TASK_ORIGIN_SCOPED),
            "SELECT post_id FROM social_task_origins WHERE task_id=$1 AND company_id=$2"
        );
    }

    #[test]
    fn push_sql_oracles_are_pinned() {
        assert_eq!(
            hash(SQL_PUSH_PREFERENCES),
            "9d142bf18f7f9e8dd45b4266defc08836c026ec66ddc3a3c6470294bbd64ea43"
        );
        assert_eq!(
            hash(SQL_PUSH_SESSION_COUNT),
            "f9c7702f9fa7ab486acbddc5a6dab47d31fd74b2d27b5c14a7516acfc9081b0e"
        );
        assert_eq!(
            hash(SQL_PUSH_ENDPOINT_OWNER),
            "c155babcdfa2c74da37ab76d7bdf8af8f2e07c4abd0d86d173be9b1865de7592"
        );
        assert_eq!(
            render_sql(SQL_PUSH_SESSION_COUNT),
            "SELECT count(*)::int n FROM push_subscriptions WHERE company_id=$1 AND user_id=$2 AND session_id=$3"
        );
    }

    #[test]
    fn notice_delivery_sql_oracle_is_pinned() {
        assert_eq!(
            hash(SQL_NOTICE_DELIVERY_COUNT),
            "8265283da494d34215995a25b8abec42b1ae3ec63d27ce1daef3bd49a72852e1"
        );
        assert_eq!(
            render_sql(SQL_NOTICE_DELIVERY_COUNT),
            "SELECT count(*)::int n FROM inbox_deliveries d JOIN inbox_events e ON e.id=d.event_id\n        WHERE e.company_id=$1 AND e.event_key=$2"
        );
    }
}
