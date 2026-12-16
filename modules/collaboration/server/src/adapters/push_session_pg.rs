//! Postgres owner rows for push registration/removal on a caller-owned unit.
//!
//! SQL is the exact retired TS literals (also retained as `wf1a7` owner-write
//! statements) with `?` renumbered to `$n`. The caller owns the serializable
//! transaction; this adapter never opens or commits one.
use crate::application::push_session::{EndpointOwner, PushSessionUnit, StoredSubscription};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::BusinessError;
use sqlx::{PgConnection, Row};

type Error = PgTransactionError<BusinessError>;

/// `push_jobs_remove`
pub const SQL_PUSH_JOBS_REMOVE: &str = "DELETE FROM push_delivery_jobs WHERE subscription_id=$1";
/// `push_subscription_remove`
pub const SQL_PUSH_SUBSCRIPTION_REMOVE: &str = "DELETE FROM push_subscriptions WHERE id=$1";
/// `push_disable_owner`
pub const SQL_PUSH_DISABLE_OWNER: &str = "UPDATE push_preferences SET enabled=false,updated_at=$1 WHERE company_id=$2 AND user_id=$3 AND NOT EXISTS(SELECT 1 FROM push_subscriptions WHERE company_id=$4 AND user_id=$5)";
/// `push_enable_preferences`
pub const SQL_PUSH_ENABLE_PREFERENCES: &str = "INSERT INTO push_preferences(company_id,user_id,enabled,updated_at) VALUES($1,$2,true,$3) ON CONFLICT(company_id,user_id) DO UPDATE SET enabled=true,updated_at=excluded.updated_at";
/// `push_subscription_store`
pub const SQL_PUSH_SUBSCRIPTION_STORE: &str = "INSERT INTO push_subscriptions(id,company_id,user_id,session_id,origin,inbox_path,endpoint_hash,sealed_subscription,created_at,updated_at,scan_at,cursor_at,cursor_id) VALUES($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13) ON CONFLICT(company_id,endpoint_hash) DO UPDATE SET user_id=excluded.user_id,session_id=excluded.session_id,origin=excluded.origin,inbox_path=excluded.inbox_path,sealed_subscription=excluded.sealed_subscription,updated_at=excluded.updated_at,scan_at=CASE WHEN push_subscriptions.user_id=excluded.user_id AND push_subscriptions.session_id=excluded.session_id THEN push_subscriptions.scan_at ELSE excluded.scan_at END,cursor_at=CASE WHEN push_subscriptions.user_id=excluded.user_id AND push_subscriptions.session_id=excluded.session_id THEN push_subscriptions.cursor_at ELSE excluded.cursor_at END,cursor_id=CASE WHEN push_subscriptions.user_id=excluded.user_id AND push_subscriptions.session_id=excluded.session_id THEN push_subscriptions.cursor_id ELSE '' END,created_at=CASE WHEN push_subscriptions.user_id=excluded.user_id AND push_subscriptions.session_id=excluded.session_id THEN push_subscriptions.created_at ELSE excluded.created_at END";
/// `push_endpoint_remove`
pub const SQL_PUSH_ENDPOINT_REMOVE: &str = "DELETE FROM push_subscriptions WHERE company_id=$1 AND user_id=$2 AND session_id=$3 AND endpoint_hash=$4";
/// `push_session_remove`
pub const SQL_PUSH_SESSION_REMOVE: &str =
    "DELETE FROM push_subscriptions WHERE company_id=$1 AND user_id=$2 AND session_id=$3";
/// `web_push_subscription_table`
pub const SQL_PUSH_SUBSCRIPTION_TABLE: &str =
    "SELECT to_regclass('push_subscriptions')::text AS name";
/// `push_subscription_revoke`
pub const SQL_PUSH_SUBSCRIPTION_REVOKE: &str =
    "DELETE FROM push_subscriptions WHERE user_id=$1 AND session_id=$2 RETURNING company_id";
/// `push-endpoint-owner` (native lane 16 read)
pub const SQL_PUSH_ENDPOINT_OWNER: &str =
    "SELECT id,user_id,session_id FROM push_subscriptions WHERE company_id=$1 AND endpoint_hash=$2";

/// Application unit over the caller's serializable connection.
pub struct PgPushSessionUnit<'c> {
    connection: &'c mut PgConnection,
}

impl<'c> PgPushSessionUnit<'c> {
    pub fn new(connection: &'c mut PgConnection) -> Self {
        Self { connection }
    }
}

impl PushSessionUnit for PgPushSessionUnit<'_> {
    type Error = Error;

    async fn endpoint_owner(
        &mut self,
        company_id: &str,
        endpoint_hash: &str,
    ) -> Result<Option<EndpointOwner>, Error> {
        let row = sqlx::query(SQL_PUSH_ENDPOINT_OWNER)
            .bind(company_id)
            .bind(endpoint_hash)
            .fetch_optional(&mut *self.connection)
            .await?;
        match row {
            Some(row) => Ok(Some(EndpointOwner {
                id: row.try_get("id")?,
                user_id: row.try_get("user_id")?,
                session_id: row.try_get("session_id")?,
            })),
            None => Ok(None),
        }
    }

    async fn remove_previous_jobs(&mut self, subscription_id: &str) -> Result<(), Error> {
        sqlx::query(SQL_PUSH_JOBS_REMOVE)
            .bind(subscription_id)
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }

    async fn remove_previous_subscription(&mut self, subscription_id: &str) -> Result<(), Error> {
        sqlx::query(SQL_PUSH_SUBSCRIPTION_REMOVE)
            .bind(subscription_id)
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }

    async fn disable_owner(
        &mut self,
        now: i64,
        company_id: &str,
        user_id: &str,
    ) -> Result<(), Error> {
        sqlx::query(SQL_PUSH_DISABLE_OWNER)
            .bind(now)
            .bind(company_id)
            .bind(user_id)
            .bind(company_id)
            .bind(user_id)
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }

    async fn enable_preferences(
        &mut self,
        company_id: &str,
        user_id: &str,
        now: i64,
    ) -> Result<(), Error> {
        sqlx::query(SQL_PUSH_ENABLE_PREFERENCES)
            .bind(company_id)
            .bind(user_id)
            .bind(now)
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }

    async fn store_subscription(&mut self, stored: &StoredSubscription) -> Result<(), Error> {
        sqlx::query(SQL_PUSH_SUBSCRIPTION_STORE)
            .bind(&stored.id)
            .bind(&stored.company_id)
            .bind(&stored.user_id)
            .bind(&stored.session_id)
            .bind(&stored.origin)
            .bind(&stored.inbox_path)
            .bind(&stored.endpoint_hash)
            .bind(&stored.sealed_subscription)
            .bind(stored.now)
            .bind(stored.now)
            .bind(stored.now)
            .bind(stored.now)
            .bind("")
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }

    async fn remove_endpoint(
        &mut self,
        company_id: &str,
        user_id: &str,
        session_id: &str,
        endpoint_hash: &str,
    ) -> Result<(), Error> {
        sqlx::query(SQL_PUSH_ENDPOINT_REMOVE)
            .bind(company_id)
            .bind(user_id)
            .bind(session_id)
            .bind(endpoint_hash)
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }

    async fn remove_session_devices(
        &mut self,
        company_id: &str,
        user_id: &str,
        session_id: &str,
    ) -> Result<(), Error> {
        sqlx::query(SQL_PUSH_SESSION_REMOVE)
            .bind(company_id)
            .bind(user_id)
            .bind(session_id)
            .execute(&mut *self.connection)
            .await?;
        Ok(())
    }

    async fn subscription_table_exists(&mut self) -> Result<bool, Error> {
        let name: Option<String> = sqlx::query_scalar(SQL_PUSH_SUBSCRIPTION_TABLE)
            .fetch_optional(&mut *self.connection)
            .await?
            .flatten();
        Ok(name.is_some())
    }

    async fn revoke_session_devices(
        &mut self,
        user_id: &str,
        session_id: &str,
    ) -> Result<Vec<String>, Error> {
        let rows = sqlx::query(SQL_PUSH_SUBSCRIPTION_REVOKE)
            .bind(user_id)
            .bind(session_id)
            .fetch_all(&mut *self.connection)
            .await?;
        let mut companies = Vec::with_capacity(rows.len());
        for row in &rows {
            companies.push(row.try_get::<String, _>("company_id")?);
        }
        Ok(companies)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statements_match_wf1a7_literals_with_pg_placeholders() {
        // Cross-check against the retained wf1a7 owner-write literals: only the
        // placeholder renumbering (? -> $n) may differ.
        let pairs: [(&str, &str); 8] = [
            (
                SQL_PUSH_JOBS_REMOVE,
                crate::adapters::wf1a7::owner_sql(crate::adapters::wf1a7::PUSH_JOBS_REMOVE)
                    .unwrap(),
            ),
            (
                SQL_PUSH_SUBSCRIPTION_REMOVE,
                crate::adapters::wf1a7::owner_sql(crate::adapters::wf1a7::PUSH_SUBSCRIPTION_REMOVE)
                    .unwrap(),
            ),
            (
                SQL_PUSH_DISABLE_OWNER,
                crate::adapters::wf1a7::owner_sql(crate::adapters::wf1a7::PUSH_DISABLE_OWNER)
                    .unwrap(),
            ),
            (
                SQL_PUSH_ENABLE_PREFERENCES,
                crate::adapters::wf1a7::owner_sql(crate::adapters::wf1a7::PUSH_ENABLE_PREFERENCES)
                    .unwrap(),
            ),
            (
                SQL_PUSH_SUBSCRIPTION_STORE,
                crate::adapters::wf1a7::owner_sql(crate::adapters::wf1a7::PUSH_SUBSCRIPTION_STORE)
                    .unwrap(),
            ),
            (
                SQL_PUSH_ENDPOINT_REMOVE,
                crate::adapters::wf1a7::owner_sql(crate::adapters::wf1a7::PUSH_ENDPOINT_REMOVE)
                    .unwrap(),
            ),
            (
                SQL_PUSH_SESSION_REMOVE,
                crate::adapters::wf1a7::owner_sql(crate::adapters::wf1a7::PUSH_SESSION_REMOVE)
                    .unwrap(),
            ),
            (
                SQL_PUSH_SUBSCRIPTION_REVOKE,
                crate::adapters::wf1a7::owner_sql(crate::adapters::wf1a7::PUSH_SUBSCRIPTION_REVOKE)
                    .unwrap(),
            ),
        ];
        for (pg, wf) in pairs {
            let wf_pg = wf.replace('?', "__PLACEHOLDER__");
            let mut renumbered = String::new();
            let mut rest = pg;
            // Rebuild pg text with a single placeholder token, then compare.
            let mut idx = 1;
            loop {
                let marker = format!("${idx}");
                match rest.find(&marker) {
                    Some(pos) => {
                        renumbered.push_str(&rest[..pos]);
                        renumbered.push_str("__PLACEHOLDER__");
                        rest = &rest[pos + marker.len()..];
                        idx += 1;
                    }
                    None => {
                        renumbered.push_str(rest);
                        break;
                    }
                }
            }
            assert_eq!(renumbered, wf_pg);
        }
    }
}
