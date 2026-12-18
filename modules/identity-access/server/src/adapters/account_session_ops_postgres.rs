//! Postgres effects for [`SessionOpsRepository`]: resolve the
//! presenting session with the shared `read_session`, then delete
//! session families through the same `expire_family` sign-out uses
//! (BA hard-deletes the row; the native family delete also removes
//! Holding child rows, bindings and device rows). Declared from
//! `account_sessions` until the lead wiring moves it to `mod.rs`.

use crate::adapters::{
    account_holding_bindings::ConfiguredHoldingRegistry,
    account_postgres::{expire_family, finish, options},
    account_sessions::{lock_session_writes, read_session},
};
use crate::{
    application::{
        account_ports::{AccountFuture, DeviceProof},
        account_revocation::AccountWorkContextInvalidation,
        account_session_ops::SessionOpsRepository,
    },
    domain::{
        account_auth::{PasswordHash, RequestAudience, SecretDigest, unauthorized},
        environment::valid_environment,
    },
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgUnitOfWork};
use erpx_platform_shared_server::public::BusinessError;
use std::sync::Arc;

/// BA `findSession(token)` scoped to the presenting user: a foreign
/// token resolves to no row and revokes nothing.
const SQL_SESSION_ID_BY_TOKEN: &str = "SELECT id FROM session WHERE token=$1 AND \"userId\"=$2";
/// BA `deleteUserSessions(userId)`: every row of the user.
const SQL_USER_SESSION_IDS: &str = "SELECT id FROM session WHERE \"userId\"=$1";
/// BA `/revoke-other-sessions` candidates: unexpired rows only.
const SQL_USER_SESSION_IDS_UNEXPIRED: &str = r#"SELECT id FROM session WHERE "userId"=$1 AND "expiresAt"::timestamptz>to_timestamp($2::double precision/1000)"#;
/// Parent link of the presenting Holding child session, if any.
const SQL_BINDING_PARENT: &str =
    "SELECT parent_session_id FROM sso_session_bindings WHERE session_id=$1 AND environment=$2";
/// The credential-account password row for `validatePassword`
/// (same provider/issuer predicates as `SQL_CREDENTIAL`).
const SQL_CREDENTIAL_PASSWORD: &str = r#"SELECT a.password FROM "user" u JOIN account a ON a."userId"=u.id AND a."providerId"='credential' AND a."accountId"=u.id AND a.issuer='local:credential' WHERE u.id=$1 LIMIT 1"#;

pub struct PostgresSessionOpsRepository {
    unit: PgUnitOfWork,
    holdings: Arc<ConfiguredHoldingRegistry>,
    environment: String,
    invalidation: Arc<dyn AccountWorkContextInvalidation>,
}

impl PostgresSessionOpsRepository {
    pub fn from_control_database(
        pool: DatabasePool,
        environment: String,
        invalidation: Arc<dyn AccountWorkContextInvalidation>,
        holdings: Arc<ConfiguredHoldingRegistry>,
    ) -> Result<Self, BusinessError> {
        if !valid_environment(&environment) {
            return Err(BusinessError::invalid(
                "ACCOUNT_ENVIRONMENT_UNAVAILABLE",
                "The Account environment has not been enabled.",
            ));
        }
        Ok(Self {
            unit: PgUnitOfWork::new(pool),
            holdings,
            environment,
            invalidation,
        })
    }
}

impl SessionOpsRepository for PostgresSessionOpsRepository {
    fn revoke_session(
        &self,
        proof: DeviceProof,
        audience: RequestAudience,
        target: Option<SecretDigest>,
        now: i64,
    ) -> AccountFuture<'_, ()> {
        Box::pin(async move {
            finish(
                self.unit
                    .run_once(options(), |connection| {
                        let proof = proof.clone();
                        let audience = audience.clone();
                        let environment = self.environment.clone();
                        let holdings = self.holdings.clone();
                        let invalidation = self.invalidation.clone();
                        Box::pin(async move {
                            lock_session_writes(connection).await?;
                            let session = read_session(
                                connection,
                                &proof,
                                &audience,
                                &environment,
                                now,
                                &holdings,
                            )
                            .await?
                            .ok_or_else(unauthorized)?;
                            if let Some(target) = target {
                                let id: Option<String> =
                                    sqlx::query_scalar(SQL_SESSION_ID_BY_TOKEN)
                                        .bind(target.as_str())
                                        .bind(&session.user.id)
                                        .fetch_optional(&mut *connection)
                                        .await?;
                                if let Some(id) = id {
                                    expire_family(
                                        connection,
                                        &id,
                                        &environment,
                                        &holdings,
                                        invalidation.as_ref(),
                                    )
                                    .await?;
                                }
                            }
                            Ok(())
                        })
                    })
                    .await,
            )
        })
    }

    fn revoke_sessions(
        &self,
        proof: DeviceProof,
        audience: RequestAudience,
        now: i64,
    ) -> AccountFuture<'_, ()> {
        Box::pin(async move {
            finish(
                self.unit
                    .run_once(options(), |connection| {
                        let proof = proof.clone();
                        let audience = audience.clone();
                        let environment = self.environment.clone();
                        let holdings = self.holdings.clone();
                        let invalidation = self.invalidation.clone();
                        Box::pin(async move {
                            lock_session_writes(connection).await?;
                            let session = read_session(
                                connection,
                                &proof,
                                &audience,
                                &environment,
                                now,
                                &holdings,
                            )
                            .await?
                            .ok_or_else(unauthorized)?;
                            let ids: Vec<String> = sqlx::query_scalar(SQL_USER_SESSION_IDS)
                                .bind(&session.user.id)
                                .fetch_all(&mut *connection)
                                .await?;
                            for id in ids {
                                expire_family(
                                    connection,
                                    &id,
                                    &environment,
                                    &holdings,
                                    invalidation.as_ref(),
                                )
                                .await?;
                            }
                            Ok(())
                        })
                    })
                    .await,
            )
        })
    }

    fn revoke_other_sessions(
        &self,
        proof: DeviceProof,
        audience: RequestAudience,
        now: i64,
    ) -> AccountFuture<'_, ()> {
        Box::pin(async move {
            finish(
                self.unit
                    .run_once(options(), |connection| {
                        let proof = proof.clone();
                        let audience = audience.clone();
                        let environment = self.environment.clone();
                        let holdings = self.holdings.clone();
                        let invalidation = self.invalidation.clone();
                        Box::pin(async move {
                            lock_session_writes(connection).await?;
                            let session = read_session(
                                connection,
                                &proof,
                                &audience,
                                &environment,
                                now,
                                &holdings,
                            )
                            .await?
                            .ok_or_else(unauthorized)?;
                            // Keep the presenting row and, for a Holding
                            // child, its Account parent: deleting the
                            // parent family would delete the presenter.
                            let mut keep = vec![session.id.clone()];
                            let parent: Option<Option<String>> =
                                sqlx::query_scalar(SQL_BINDING_PARENT)
                                    .bind(&session.id)
                                    .bind(&environment)
                                    .fetch_optional(&mut *connection)
                                    .await?;
                            if let Some(Some(parent)) = parent {
                                keep.push(parent);
                            }
                            let ids: Vec<String> =
                                sqlx::query_scalar(SQL_USER_SESSION_IDS_UNEXPIRED)
                                    .bind(&session.user.id)
                                    .bind(now)
                                    .fetch_all(&mut *connection)
                                    .await?;
                            for id in ids {
                                if keep.contains(&id) {
                                    continue;
                                }
                                expire_family(
                                    connection,
                                    &id,
                                    &environment,
                                    &holdings,
                                    invalidation.as_ref(),
                                )
                                .await?;
                            }
                            Ok(())
                        })
                    })
                    .await,
            )
        })
    }

    fn credential_password(
        &self,
        proof: DeviceProof,
        audience: RequestAudience,
        now: i64,
    ) -> AccountFuture<'_, Option<PasswordHash>> {
        Box::pin(async move {
            finish(
                self.unit
                    .run_once(options(), |connection| {
                        let proof = proof.clone();
                        let audience = audience.clone();
                        let environment = self.environment.clone();
                        let holdings = self.holdings.clone();
                        Box::pin(async move {
                            lock_session_writes(connection).await?;
                            let session = read_session(
                                connection,
                                &proof,
                                &audience,
                                &environment,
                                now,
                                &holdings,
                            )
                            .await?
                            .ok_or_else(unauthorized)?;
                            let stored: Option<String> =
                                sqlx::query_scalar::<_, Option<String>>(SQL_CREDENTIAL_PASSWORD)
                                    .bind(&session.user.id)
                                    .fetch_optional(&mut *connection)
                                    .await?
                                    .flatten();
                            match stored {
                                None => Ok(None),
                                Some(value) => Ok(Some(PasswordHash::new(value)?)),
                            }
                        })
                    })
                    .await,
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Every revocation statement stays scoped to the presenting
    // session's user (the BA ownership check), and the credential
    // read keeps the local-credential predicates of `SQL_CREDENTIAL`.
    #[test]
    fn revocation_sql_scopes_to_the_presenting_user() {
        assert!(SQL_SESSION_ID_BY_TOKEN.contains("token=$1"));
        assert!(SQL_SESSION_ID_BY_TOKEN.contains("\"userId\"=$2"));
        assert!(SQL_USER_SESSION_IDS.contains("\"userId\"=$1"));
        assert!(SQL_USER_SESSION_IDS_UNEXPIRED.contains("\"userId\"=$1"));
        assert!(SQL_USER_SESSION_IDS_UNEXPIRED.contains("\"expiresAt\""));
        assert!(SQL_CREDENTIAL_PASSWORD.contains("a.\"providerId\"='credential'"));
        assert!(SQL_CREDENTIAL_PASSWORD.contains("a.issuer='local:credential'"));
        assert!(SQL_CREDENTIAL_PASSWORD.contains("u.id=$1"));
    }
}
