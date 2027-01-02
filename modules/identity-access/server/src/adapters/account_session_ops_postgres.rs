//! Postgres effects for [`SessionOpsRepository`]: resolve the
//! presenting session with the shared `read_session`, then delete
//! session families through the same `expire_family` sign-out uses
//! (BA hard-deletes the row; the native family delete also removes
//! Holding child rows, bindings and device rows). Declared from
//! `account_sessions` until the lead wiring moves it to `mod.rs`.

use crate::adapters::{
    account_holding_bindings::ConfiguredHoldingRegistry,
    account_postgres::{TxResult, expire_family, finish, options},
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
        account_revocation::{AccountRevocationTarget, RetiredAccountChild, reentry_required},
        environment::valid_environment,
    },
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgUnitOfWork};
use erpx_platform_shared_server::public::{BusinessError, HoldingId};
use sqlx::{PgConnection, Row};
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

async fn invalidate_victims(
    connection: &mut PgConnection,
    ids: &[String],
    keep: &[String],
    environment: &str,
    holdings: &ConfiguredHoldingRegistry,
    invalidation: &dyn AccountWorkContextInvalidation,
) -> TxResult<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let rows = sqlx::query(
        "SELECT s.id,s.\"userId\" user_id,p.\"userId\" parent_user,b.audience,b.environment FROM session s JOIN sso_session_bindings b ON b.session_id=s.id LEFT JOIN session p ON p.id=b.parent_session_id WHERE b.parent_session_id IS NOT NULL AND (s.id=ANY($1::text[]) OR b.parent_session_id=ANY($1::text[])) AND NOT s.id=ANY($2::text[]) ORDER BY s.id",
    )
    .bind(ids)
    .bind(keep)
    .fetch_all(&mut *connection)
    .await?;
    if rows.is_empty() {
        return Ok(());
    }
    let mut children = Vec::with_capacity(rows.len());
    for row in rows {
        let id: String = row.try_get("id")?;
        let user: String = row.try_get("user_id")?;
        let env: String = row.try_get("environment")?;
        let parent_user: Option<String> = row.try_get("parent_user")?;
        let orphan = parent_user.is_none() && ids.contains(&id);
        if (!orphan && parent_user.as_deref() != Some(user.as_str())) || env != environment {
            return Err(reentry_required().into());
        }
        let audience: String = row.try_get("audience")?;
        let child = match holdings.expected_for_audience(&RequestAudience::Holding {
            audience: audience.clone(),
        }) {
            Ok(holding) => RetiredAccountChild::from_registered_binding(
                id.clone(),
                user,
                &audience,
                &env,
                holding.holding_id.clone(),
            )?,
            Err(_) => RetiredAccountChild::from_binding(id.clone(), user, &audience, &env)?,
        };
        children.push(child);
    }
    let rows = sqlx::query(
        "SELECT holding_id,write_binding FROM holding_bindings WHERE status='active' ORDER BY holding_id",
    )
    .fetch_all(&mut *connection)
    .await?;
    let targets = rows
        .into_iter()
        .map(|row| {
            Ok(AccountRevocationTarget {
                holding_id: HoldingId::new(row.try_get::<String, _>("holding_id")?)?,
                write_binding: row.try_get("write_binding")?,
            })
        })
        .collect::<TxResult<Vec<_>>>()?;
    invalidation.invalidate(&targets, &children).await?;
    Ok(())
}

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
                                    let ids = vec![id.clone()];
                                    invalidate_victims(
                                        connection,
                                        &ids,
                                        &[],
                                        &environment,
                                        &holdings,
                                        invalidation.as_ref(),
                                    )
                                    .await?;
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
                            invalidate_victims(
                                connection,
                                &ids,
                                &[],
                                &environment,
                                &holdings,
                                invalidation.as_ref(),
                            )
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
                            let ids: Vec<String> = ids
                                .into_iter()
                                .filter(|id| !keep.contains(id))
                                .collect();
                            invalidate_victims(
                                connection,
                                &ids,
                                &keep,
                                &environment,
                                &holdings,
                                invalidation.as_ref(),
                            )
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
    use crate::adapters::account_holding_bindings::ConfiguredAccountHolding;
    use crate::application::account_ports::AccountRepository;
    use crate::domain::account_revocation::{AccountRevocationTarget, RetiredAccountChild};
    use crate::domain::account_auth::{AccountPolicy, HoldingOrigin, UserProfileUpdate};
    use crate::people_fixture as fixture;
    use erpx_platform_runtime_server::public::postgres::{
        MigrationTrack, load_migrations, migrate_database,
    };
    use erpx_platform_shared_server::public::{Clock, HoldingId, TimestampMillis};
    use std::path::Path;
    use std::sync::Mutex;

    const NOW: i64 = 1_800_000_000_000;
    const AUTH: i64 = NOW - 60_000;
    const T1: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const T2: &str = "dddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddddd";
    const T3: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
    const TC: &str = "ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff";
    const TF: &str = "9999999999999999999999999999999999999999999999999999999999999999";
    const BROWSER: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const COOKIE: &str = "cccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccccc";
    const T4: &str = "1111111111111111111111111111111111111111111111111111111111111111";
    const BROWSER2: &str = "2222222222222222222222222222222222222222222222222222222222222222";
    const COOKIE2: &str = "3333333333333333333333333333333333333333333333333333333333333333";
    const AUDIENCE: &str = "holding:development:h001:acme.example.test";

    struct StubInvalidation {
        children: Mutex<Vec<usize>>,
        ids: Mutex<Vec<String>>,
    }
    impl AccountWorkContextInvalidation for StubInvalidation {
        fn invalidate<'a>(
            &'a self,
            _: &'a [AccountRevocationTarget],
            children: &'a [RetiredAccountChild],
        ) -> AccountFuture<'a, ()> {
            Box::pin(async move {
                self.children.lock().unwrap().push(children.len());
                self.ids
                    .lock()
                    .unwrap()
                    .extend(children.iter().map(|c| c.session_id.as_str().to_owned()));
                Ok(())
            })
        }
    }

    struct FixedClock;
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(NOW)
        }
    }

    fn registry() -> Arc<ConfiguredHoldingRegistry> {
        let policy = AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: true,
            holdings: vec![HoldingOrigin {
                origin: "https://acme.example.test".into(),
                host: "acme.example.test".into(),
                audience: AUDIENCE.into(),
            }],
            products: vec![],
        };
        Arc::new(
            ConfiguredHoldingRegistry::new(
                &policy,
                vec![ConfiguredAccountHolding {
                    holding_id: HoldingId::new("h001").unwrap(),
                    slug: "acme".into(),
                    write_binding: "HOLDING_H001_DB".into(),
                    read_binding: "HOLDING_H001_READ_DB".into(),
                    files_binding: "HOLDING_H001_FILES".into(),
                }],
            )
            .unwrap(),
        )
    }

    fn proof() -> DeviceProof {
        DeviceProof {
            browser: Some(SecretDigest::new(COOKIE.into()).unwrap()),
            active: Some(SecretDigest::new(T1.into()).unwrap()),
            saved: Vec::new(),
        }
    }

    async fn seed_session(pool: &DatabasePool, id: &str, token: &str, user: &str, expires: i64) {
        sqlx::query(
            "INSERT INTO session(id,token,\"userId\",\"createdAt\",\"updatedAt\",\"expiresAt\") \
             VALUES($1,$2,$3,to_char(to_timestamp($4::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),to_char(to_timestamp($4::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),to_char(to_timestamp($5::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'))",
        )
        .bind(id)
        .bind(token)
        .bind(user)
        .bind(AUTH)
        .bind(expires)
        .execute(pool.raw())
        .await
        .unwrap();
    }

    async fn seed_binding(
        pool: &DatabasePool,
        session: &str,
        audience: &str,
        parent: Option<&str>,
        absolute: i64,
    ) {
        sqlx::query(
            "INSERT INTO sso_session_bindings(session_id,audience,environment,parent_session_id,authenticated_at,absolute_expires_at) VALUES($1,$2,'development',$3,$4,$5)",
        )
        .bind(session)
        .bind(audience)
        .bind(parent)
        .bind(AUTH)
        .bind(absolute)
        .execute(pool.raw())
        .await
        .unwrap();
    }

    async fn session_exists(pool: &DatabasePool, id: &str) -> bool {
        sqlx::query_scalar::<_, bool>("SELECT EXISTS(SELECT 1 FROM session WHERE id=$1)")
            .bind(id)
            .fetch_one(pool.raw())
            .await
            .unwrap()
    }

    #[test]
    fn revocation_sql_scopes_to_the_presenting_user() {
        assert!(SQL_SESSION_ID_BY_TOKEN.contains("token=$1"));
        assert!(SQL_SESSION_ID_BY_TOKEN.contains("\"userId\"=$2"));
        assert!(SQL_USER_SESSION_IDS.contains("\"userId\"=$1"));
        assert!(SQL_USER_SESSION_IDS_UNEXPIRED.contains("\"userId\"=$1"));
        assert!(SQL_USER_SESSION_IDS_UNEXPIRED.contains("\"expiresAt\""));
        assert!(!SQL_USER_SESSION_IDS_UNEXPIRED.contains("sso_session_bindings"));
        assert!(!SQL_USER_SESSION_IDS_UNEXPIRED.contains("audience"));
        assert!(!SQL_USER_SESSION_IDS_UNEXPIRED.contains("environment"));
        assert!(SQL_CREDENTIAL_PASSWORD.contains("a.\"providerId\"='credential'"));
        assert!(SQL_CREDENTIAL_PASSWORD.contains("a.issuer='local:credential'"));
        assert!(SQL_CREDENTIAL_PASSWORD.contains("u.id=$1"));
    }

    #[tokio::test]
    async fn revoke_and_self_legs_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(4, |pool| async move {
            let root =
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
            let files = load_migrations(root, MigrationTrack::Control).await.unwrap();
            migrate_database(&pool, MigrationTrack::Control, &files)
                .await
                .unwrap();
            sqlx::raw_sql(
                "INSERT INTO \"user\"(id,name,email,\"emailVerified\",image,\"createdAt\",\"updatedAt\") \
                 VALUES('user-1','Worker','user@example.test',1,'https://example.test/w.png',0,0),\
                 ('user-2','Other','other@example.test',1,NULL,0,0);\
                 INSERT INTO account(id,\"accountId\",\"providerId\",\"userId\",password,\"createdAt\",\"updatedAt\",issuer) \
                 VALUES('acc-1','user-1','credential','user-1',\
                 '$argon2id$v=19$m=19456,t=2,p=1$aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa',0,0,'local:credential');\
                 INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) \
                 VALUES('h001','acme','Acme','HOLDING_H001_DB','HOLDING_H001_READ_DB','HOLDING_H001_FILES','active');",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            seed_session(&pool, "parent-1", T1, "user-1", NOW + 5_000_000).await;
            seed_session(&pool, "parent-2", T2, "user-1", NOW + 5_000_000).await;
            seed_session(&pool, "parent-3", T3, "user-1", NOW + 5_000_000).await;
            seed_session(&pool, "child-1", TC, "user-1", NOW + 7_200_000).await;
            seed_session(&pool, "foreign-1", TF, "user-2", NOW + 5_000_000).await;
            seed_binding(&pool, "parent-1", "account", None, AUTH + 43_200_000).await;
            seed_binding(&pool, "parent-2", "account", None, AUTH + 43_200_000).await;
            seed_binding(&pool, "parent-3", "account", None, AUTH + 43_200_000).await;
            seed_binding(&pool, "child-1", AUDIENCE, Some("parent-1"), AUTH + 4_000_000).await;
            seed_binding(&pool, "foreign-1", "account", None, AUTH + 43_200_000).await;
            sqlx::query(
                "INSERT INTO account_device_browsers(id,active_session_id,revision,updated_at) VALUES($1,'parent-1',1,$2)",
            )
            .bind(BROWSER)
            .bind(NOW)
            .execute(pool.raw())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO account_device_accounts(session_id,browser_id,handle) VALUES('parent-1',$1,'worker-1')",
            )
            .bind(BROWSER)
            .execute(pool.raw())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO native_account_device_group_keys(cookie_digest,browser_id,created_at) VALUES($1,$2,$3)",
            )
            .bind(COOKIE)
            .bind(BROWSER)
            .bind(NOW)
            .execute(pool.raw())
            .await
            .unwrap();

            let invalidation = Arc::new(StubInvalidation {
                children: Mutex::new(Vec::new()),
                ids: Mutex::new(Vec::new()),
            });
            let ops = PostgresSessionOpsRepository::from_control_database(
                pool.clone(),
                "development".into(),
                invalidation.clone(),
                registry(),
            )
            .unwrap();
            let account = crate::adapters::account_postgres::PostgresAccountRepository::from_control_database(
                pool.clone(),
                "development".into(),
                true,
                invalidation.clone(),
                Arc::new(FixedClock),
                registry(),
            )
            .unwrap();
            let audience = RequestAudience::Account;

            let stored = ops
                .credential_password(proof(), audience.clone(), NOW)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                stored.as_str(),
                "$argon2id$v=19$m=19456,t=2,p=1$aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            );

            ops.revoke_session(
                proof(),
                audience.clone(),
                Some(SecretDigest::new(T2.into()).unwrap()),
                NOW,
            )
            .await
            .unwrap();
            assert!(!session_exists(&pool, "parent-2").await);
            assert!(session_exists(&pool, "parent-1").await);
            assert!(session_exists(&pool, "child-1").await);

            ops.revoke_session(
                proof(),
                audience.clone(),
                Some(SecretDigest::new(TF.into()).unwrap()),
                NOW,
            )
            .await
            .unwrap();
            assert!(session_exists(&pool, "foreign-1").await);

            seed_session(&pool, "parent-other", T4, "user-1", NOW + 5_000_000).await;
            seed_binding(&pool, "parent-other", "account", None, AUTH + 43_200_000).await;
            sqlx::query(
                "INSERT INTO account_device_browsers(id,active_session_id,revision,updated_at) VALUES($1,'parent-other',1,$2)",
            )
            .bind(BROWSER2)
            .bind(NOW)
            .execute(pool.raw())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO account_device_accounts(session_id,browser_id,handle) VALUES('parent-other',$1,'worker-other')",
            )
            .bind(BROWSER2)
            .execute(pool.raw())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO native_account_device_group_keys(cookie_digest,browser_id,created_at) VALUES($1,$2,$3)",
            )
            .bind(COOKIE2)
            .bind(BROWSER2)
            .bind(NOW)
            .execute(pool.raw())
            .await
            .unwrap();

            ops.revoke_session(
                DeviceProof {
                    browser: None,
                    active: Some(SecretDigest::new(TC.into()).unwrap()),
                    saved: Vec::new(),
                },
                RequestAudience::Holding {
                    audience: AUDIENCE.into(),
                },
                Some(SecretDigest::new(T4.into()).unwrap()),
                NOW,
            )
            .await
            .unwrap();
            assert!(!session_exists(&pool, "parent-other").await);
            assert!(session_exists(&pool, "parent-1").await);
            assert!(session_exists(&pool, "child-1").await);
            assert!(session_exists(&pool, "parent-3").await);
            assert!(session_exists(&pool, "foreign-1").await);

            let error = ops
                .revoke_session(
                    DeviceProof {
                        browser: Some(SecretDigest::new(COOKIE.into()).unwrap()),
                        active: Some(SecretDigest::new(TF.into()).unwrap()),
                        saved: Vec::new(),
                    },
                    audience.clone(),
                    Some(SecretDigest::new(T3.into()).unwrap()),
                    NOW,
                )
                .await
                .unwrap_err();
            assert_eq!(error.code, "UNAUTHORIZED");
            assert!(session_exists(&pool, "parent-1").await);
            assert!(session_exists(&pool, "child-1").await);
            assert!(session_exists(&pool, "parent-3").await);
            assert!(session_exists(&pool, "foreign-1").await);

            ops.revoke_other_sessions(proof(), audience.clone(), NOW)
                .await
                .unwrap();
            assert!(!session_exists(&pool, "parent-3").await);
            assert!(session_exists(&pool, "parent-1").await);
            assert!(!session_exists(&pool, "child-1").await);
            assert!(session_exists(&pool, "foreign-1").await);
            assert!(
                invalidation
                    .ids
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|id| id == "child-1")
            );

            let listed = account
                .list_sessions(proof(), audience.clone(), NOW)
                .await
                .unwrap();
            let mut ids = listed.iter().map(|row| row.id.as_str()).collect::<Vec<_>>();
            ids.sort_unstable();
            assert_eq!(ids, vec!["parent-1"]);

            let updated = account
                .update_user(
                    proof(),
                    audience.clone(),
                    UserProfileUpdate {
                        name: Some("Renamed Worker".into()),
                        image: Some(None),
                    },
                    NOW,
                )
                .await
                .unwrap();
            assert_eq!(updated.name, "Renamed Worker");
            assert_eq!(updated.image, None);
            let stamp: i64 = sqlx::query_scalar("SELECT \"updatedAt\" FROM \"user\" WHERE id='user-1'")
                .fetch_one(pool.raw())
                .await
                .unwrap();
            assert_eq!(stamp, NOW);

            seed_session(&pool, "child-2", "7777777777777777777777777777777777777777777777777777777777777777", "user-1", NOW + 7_200_000).await;
            seed_binding(&pool, "child-2", AUDIENCE, Some("parent-1"), AUTH + 4_000_000).await;
            seed_session(&pool, "parent-x", "tok-parent-x", "user-1", NOW + 5_000_000).await;
            seed_binding(&pool, "parent-x", "account", None, AUTH + 43_200_000).await;
            seed_session(&pool, "child-3", T2, "user-1", NOW + 7_200_000).await;
            seed_binding(&pool, "child-3", AUDIENCE, Some("parent-1"), AUTH + 4_000_000).await;
            seed_session(&pool, "child-h2", "tok-child-h2", "user-1", NOW + 7_200_000).await;
            seed_binding(&pool, "child-h2", "holding:development:h002:other.example.test", Some("parent-1"), AUTH + 4_000_000).await;
            seed_session(&pool, "legacy-1", "tok-legacy-1", "user-1", NOW + 5_000_000).await;
            seed_session(&pool, "expired-1", "tok-expired-1", "user-1", NOW - 1_000).await;
            let child2_token: String = sqlx::query_scalar("SELECT token FROM session WHERE id='child-2'")
                .fetch_one(pool.raw())
                .await
                .unwrap();

            ops.revoke_session(
                proof(),
                audience.clone(),
                Some(SecretDigest::new(T2.into()).unwrap()),
                NOW,
            )
            .await
            .unwrap();
            assert!(!session_exists(&pool, "child-3").await);
            assert!(session_exists(&pool, "parent-1").await);
            assert!(session_exists(&pool, "child-2").await);
            assert!(
                invalidation
                    .ids
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|id| id == "child-3")
            );

            ops.revoke_other_sessions(
                DeviceProof {
                    browser: None,
                    active: Some(SecretDigest::new(child2_token).unwrap()),
                    saved: Vec::new(),
                },
                RequestAudience::Holding {
                    audience: AUDIENCE.into(),
                },
                NOW,
            )
            .await
            .unwrap();
            assert!(session_exists(&pool, "child-2").await);
            assert!(!session_exists(&pool, "child-3").await);
            assert!(session_exists(&pool, "parent-1").await);
            assert!(!session_exists(&pool, "parent-x").await);
            assert!(!session_exists(&pool, "child-h2").await);
            assert!(!session_exists(&pool, "legacy-1").await);
            assert!(session_exists(&pool, "expired-1").await);
            assert!(session_exists(&pool, "foreign-1").await);
            assert!(
                invalidation
                    .ids
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|id| id == "child-h2")
            );
            assert!(
                !invalidation
                    .ids
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|id| id == "child-2")
            );

            let orphan1 = "4".repeat(64);
            seed_session(&pool, "orphan-1", &orphan1, "user-1", NOW + 7_200_000).await;
            seed_binding(&pool, "orphan-1", AUDIENCE, Some("parent-gone"), AUTH + 4_000_000).await;
            seed_session(&pool, "orphan-2", "tok-orphan-2", "user-1", NOW + 7_200_000).await;
            seed_binding(&pool, "orphan-2", AUDIENCE, Some("parent-gone"), AUTH + 4_000_000).await;

            ops.revoke_session(
                proof(),
                audience.clone(),
                Some(SecretDigest::new(orphan1).unwrap()),
                NOW,
            )
            .await
            .unwrap();
            assert!(!session_exists(&pool, "orphan-1").await);
            assert!(session_exists(&pool, "parent-1").await);
            assert!(
                invalidation
                    .ids
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|id| id == "orphan-1")
            );

            ops.revoke_other_sessions(proof(), audience.clone(), NOW)
                .await
                .unwrap();
            assert!(!session_exists(&pool, "orphan-2").await);
            assert!(session_exists(&pool, "parent-1").await);
            assert!(
                invalidation
                    .ids
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|id| id == "orphan-2")
            );

            seed_session(&pool, "orphan-3", "tok-orphan-3", "user-1", NOW + 7_200_000).await;
            seed_binding(&pool, "orphan-3", AUDIENCE, Some("parent-gone"), AUTH + 4_000_000).await;

            ops.revoke_sessions(proof(), audience.clone(), NOW)
                .await
                .unwrap();
            assert!(!session_exists(&pool, "parent-1").await);
            assert!(!session_exists(&pool, "child-2").await);
            assert!(!session_exists(&pool, "expired-1").await);
            assert!(session_exists(&pool, "foreign-1").await);
            assert!(!session_exists(&pool, "orphan-3").await);
            assert!(
                invalidation
                    .ids
                    .lock()
                    .unwrap()
                    .iter()
                    .any(|id| id == "orphan-3")
            );
            assert!(invalidation.children.lock().unwrap().iter().any(|n| *n > 0));
        })
        .await;
    }
}
