use super::account_group_recovery::browser_key;
use super::account_holding_bindings::ConfiguredHoldingRegistry;
use crate::domain::environment::valid_environment;
use crate::{
    application::account_ports::DeviceProof,
    domain::account_auth::{
        AccountSession, AccountUser, DeviceAccount, DeviceAccounts, MAXIMUM_SAVED_ACCOUNTS,
        RequestAudience, SessionRenewalMode, renewed_session_expiry, should_renew_session,
    },
};
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use sqlx::{PgConnection, Row, postgres::PgRow};

pub(crate) fn persistence() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "ACCOUNT_PERSISTENCE_UNAVAILABLE",
        "Account authentication is temporarily unavailable.",
    )
}

/// Acquire before the first authority read; the caller retains its Control transaction.
pub(crate) async fn lock_session_reads(connection: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("LOCK TABLE session IN SHARE MODE")
        .execute(&mut *connection)
        .await?;
    sqlx::query("LOCK TABLE account_device_browsers,account_device_accounts,native_account_device_group_keys,sso_session_bindings,\"user\",principals,holding_bindings IN SHARE MODE").execute(connection).await?;
    Ok(())
}

pub(crate) async fn lock_session_writes(connection: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("LOCK TABLE session IN EXCLUSIVE MODE")
        .execute(&mut *connection)
        .await?;
    sqlx::query(
        "LOCK TABLE account_device_browsers,account_device_accounts,native_account_device_group_keys IN SHARE ROW EXCLUSIVE MODE",
    )
    .execute(&mut *connection)
    .await?;
    sqlx::query(
        "LOCK TABLE sso_session_bindings,\"user\",principals,holding_bindings IN SHARE MODE",
    )
    .execute(connection)
    .await?;
    Ok(())
}

pub(crate) fn session_row(row: &PgRow) -> Result<AccountSession, sqlx::Error> {
    Ok(AccountSession {
        id: row.try_get("session_id")?,
        user: AccountUser {
            id: row.try_get("user_id")?,
            name: row.try_get("name")?,
            email: row.try_get("email")?,
            email_verified: row.try_get::<i64, _>("email_verified")? == 1,
            image: row.try_get("image")?,
        },
        authenticated_at: row.try_get("authenticated_at")?,
        expires_at: row.try_get("expires_at")?,
    })
}

pub(crate) struct LiveAccount {
    pub session: AccountSession,
    pub digest: String,
    pub handle: String,
    pub browser_id: String,
    pub selected: bool,
}

/// Better Auth sliding renewal for one central session row
/// (`updateAge` 30m, `expiresIn` 12h): when the row's last update is
/// due, extend `expiresAt` to `now + 12h` capped at the binding
/// absolute expiry and bump `updatedAt`. Row-only (no token
/// rotation, binding absolute unchanged); an already-expired row
/// is never renewed. Returns whether a row was updated. Caller
/// connection only — the enclosing unit retains the session leases.
pub(crate) async fn renew_central_session_expiry(
    connection: &mut PgConnection,
    session_id: &str,
    updated_at_ms: i64,
    absolute_expires_at_ms: i64,
    now: i64,
    mode: SessionRenewalMode,
) -> Result<bool, sqlx::Error> {
    if !should_renew_session(updated_at_ms, now, mode) {
        return Ok(false);
    }
    let Some(new_expiry) = renewed_session_expiry(now, absolute_expires_at_ms) else {
        return Ok(false);
    };
    if new_expiry <= now {
        return Ok(false);
    }
    let renewed = sqlx::query(
        "UPDATE session SET \"expiresAt\"=to_char(to_timestamp($2::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'), \
         \"updatedAt\"=to_char(to_timestamp($3::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') \
         WHERE id=$1 AND \"expiresAt\"::timestamptz>to_timestamp($3::double precision/1000)",
    )
    .bind(session_id)
    .bind(new_expiry)
    .bind(now)
    .execute(&mut *connection)
    .await?;
    Ok(renewed.rows_affected() == 1)
}

/// A browser grouping cookie is not proof of any saved account. Each row also needs its own secret.
pub(crate) async fn proven_accounts(
    connection: &mut PgConnection,
    proof: &DeviceProof,
    environment: &str,
    now: i64,
    renewal: SessionRenewalMode,
    handle: Option<&str>,
) -> Result<Vec<LiveAccount>, sqlx::Error> {
    let tokens = proof
        .active
        .iter()
        .map(|value| value.as_str().to_owned())
        .chain(
            proof
                .saved
                .iter()
                .map(|(_, value)| value.as_str().to_owned()),
        )
        .collect::<Vec<_>>();
    if tokens.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query(r#"SELECT s.id session_id,s."userId" user_id,s.token,a.handle,a.browser_id,u.name,u.email,u."emailVerified" email_verified,u.image,
      COALESCE(device.active_session_id=s.id,false) selected,b.authenticated_at,LEAST(b.absolute_expires_at,(EXTRACT(EPOCH FROM s."expiresAt"::timestamptz)*1000)::bigint) expires_at,b.absolute_expires_at,(EXTRACT(EPOCH FROM s."updatedAt"::timestamptz)*1000)::bigint session_updated_at
      FROM session s JOIN "user" u ON u.id=s."userId" JOIN sso_session_bindings b ON b.session_id=s.id
      JOIN account_device_accounts a ON a.session_id=s.id JOIN account_device_browsers device ON device.id=a.browser_id
      JOIN native_account_device_group_keys keys ON keys.browser_id=a.browser_id AND keys.revoked_at IS NULL
      LEFT JOIN principals p ON p.user_id=u.id
      WHERE s.token=ANY($1::text[]) AND b.audience='account' AND b.environment=$2 AND b.parent_session_id IS NULL
      AND b.authenticated_at<=$3 AND b.absolute_expires_at>$3 AND b.absolute_expires_at<=b.authenticated_at+43200000
      AND s."expiresAt"::timestamptz>to_timestamp($3::double precision/1000) AND COALESCE(p.status,'active')='active'
      AND ($4::text IS NULL OR a.handle=$4)
      ORDER BY u.name,a.handle"#).bind(tokens).bind(environment).bind(now).bind(handle).fetch_all(&mut *connection).await?;
    let mut accounts = Vec::new();
    for row in rows {
        let digest: String = row.try_get("token")?;
        let handle: String = row.try_get("handle")?;
        if !proof
            .active
            .as_ref()
            .is_some_and(|value| value.as_str() == digest)
            && !proof.saved.iter().any(|(supplied_handle, value)| {
                supplied_handle == &handle && value.as_str() == digest
            })
        {
            continue;
        }
        // BA sliding renewal on the central read path only (this
        // query is account-audience/parentless by construction;
        // child Holding sessions are read without renewal, as in TS).
        renew_central_session_expiry(
            connection,
            row.try_get::<String, _>("session_id")?.as_str(),
            row.try_get::<i64, _>("session_updated_at")?,
            row.try_get::<i64, _>("absolute_expires_at")?,
            now,
            renewal,
        )
        .await?;
        accounts.push(LiveAccount {
            session: session_row(&row)?,
            digest,
            handle,
            browser_id: row.try_get("browser_id")?,
            selected: row.try_get("selected")?,
        });
    }
    Ok(accounts)
}

pub(crate) async fn live_accounts(
    connection: &mut PgConnection,
    proof: &DeviceProof,
    environment: &str,
    now: i64,
    renewal: SessionRenewalMode,
) -> Result<Vec<LiveAccount>, sqlx::Error> {
    let Some(id) = browser_key(connection, proof.browser.as_ref()).await? else {
        return Ok(Vec::new());
    };
    Ok(
        proven_accounts(connection, proof, environment, now, renewal, None)
            .await?
            .into_iter()
            .filter(|account| account.browser_id == id.as_str())
            .collect(),
    )
}

pub(crate) async fn live_account_by_handle(
    connection: &mut PgConnection,
    proof: &DeviceProof,
    environment: &str,
    now: i64,
    renewal: SessionRenewalMode,
    handle: &str,
) -> Result<Option<LiveAccount>, sqlx::Error> {
    let Some(id) = browser_key(connection, proof.browser.as_ref()).await? else {
        return Ok(None);
    };
    Ok(proven_accounts(connection, proof, environment, now, renewal, Some(handle))
        .await?
        .into_iter()
        .find(|account| account.browser_id == id.as_str()))
}

pub(crate) async fn device_snapshot(
    connection: &mut PgConnection,
    proof: &DeviceProof,
    environment: &str,
    now: i64,
    renewal: SessionRenewalMode,
) -> Result<DeviceAccounts, sqlx::Error> {
    let Some(browser) = browser_key(connection, proof.browser.as_ref()).await? else {
        return Ok(DeviceAccounts::empty());
    };
    let row =
        sqlx::query("SELECT revision,active_session_id FROM account_device_browsers WHERE id=$1")
            .bind(browser.as_str())
            .fetch_optional(&mut *connection)
            .await?;
    let Some(row) = row else {
        return Ok(DeviceAccounts::empty());
    };
    let accounts = live_accounts(connection, proof, environment, now, renewal).await?;
    let active: Option<String> = row.try_get("active_session_id")?;
    Ok(DeviceAccounts {
        initialized: true,
        revision: row.try_get("revision")?,
        maximum: MAXIMUM_SAVED_ACCOUNTS,
        accounts: accounts
            .into_iter()
            .map(|account| DeviceAccount {
                handle: account.handle,
                name: account.session.user.name,
                email: account.session.user.email,
                image: account.session.user.image,
                current: active.as_deref() == Some(account.session.id.as_str()),
            })
            .collect(),
    })
}

/// Holding child read. Device selection mirrors the retained oracle
/// (`deviceSessionSelected(..., false)`): a parent with no device-account
/// row still resolves; a present device row must select this exact parent.
const HOLDING_SESSION_SQL: &str = r#"SELECT child.id session_id,child."userId" user_id,u.name,u.email,u."emailVerified" email_verified,u.image,
              cb.authenticated_at,LEAST(cb.absolute_expires_at,pb.absolute_expires_at,(EXTRACT(EPOCH FROM child."expiresAt"::timestamptz)*1000)::bigint,(EXTRACT(EPOCH FROM parent."expiresAt"::timestamptz)*1000)::bigint) expires_at
              FROM session child JOIN sso_session_bindings cb ON cb.session_id=child.id
              JOIN session parent ON parent.id=cb.parent_session_id AND parent."userId"=child."userId"
              JOIN sso_session_bindings pb ON pb.session_id=parent.id
              LEFT JOIN account_device_accounts a ON a.session_id=parent.id
              LEFT JOIN account_device_browsers device ON device.id=a.browser_id
              JOIN "user" u ON u.id=child."userId" LEFT JOIN principals p ON p.user_id=u.id
              WHERE child.token=$1 AND cb.audience=$2 AND cb.environment=$3 AND pb.environment=$3
              AND pb.audience='account' AND pb.parent_session_id IS NULL AND COALESCE(p.status,'active')='active'
              AND (device.id IS NULL OR (device.active_session_id=parent.id AND (NOT EXISTS(SELECT 1 FROM native_account_device_group_keys k WHERE k.browser_id=device.id) OR EXISTS(SELECT 1 FROM native_account_device_group_keys k WHERE k.browser_id=device.id AND k.revoked_at IS NULL))))
              AND child."expiresAt"::timestamptz>to_timestamp($4::double precision/1000) AND parent."expiresAt"::timestamptz>to_timestamp($4::double precision/1000)
              AND pb.authenticated_at<=$4 AND pb.absolute_expires_at>$4 AND pb.absolute_expires_at<=pb.authenticated_at+43200000
              AND cb.authenticated_at<=$4 AND cb.authenticated_at=pb.authenticated_at AND cb.absolute_expires_at>$4
              AND cb.absolute_expires_at<=cb.authenticated_at+43200000 AND cb.absolute_expires_at<=pb.absolute_expires_at"#;

pub(crate) async fn read_session(
    connection: &mut PgConnection,
    proof: &DeviceProof,
    audience: &RequestAudience,
    environment: &str,
    now: i64,
    holdings: &ConfiguredHoldingRegistry,
) -> Result<Option<AccountSession>, PgTransactionError<BusinessError>> {
    let Some(active) = &proof.active else {
        return Ok(None);
    };
    let binding = if matches!(audience, RequestAudience::Holding { .. }) {
        Some(holdings.read_current(connection, audience).await?)
    } else {
        None
    };
    let result: Result<Option<AccountSession>, PgTransactionError<BusinessError>> = match audience {
        RequestAudience::Account => {
            let Some(browser) = browser_key(connection, proof.browser.as_ref()).await? else {
                return Ok(None);
            };
            let selected: Option<String> = sqlx::query_scalar(
                "SELECT active_session_id FROM account_device_browsers WHERE id=$1",
            )
            .bind(browser.as_str())
            .fetch_optional(&mut *connection)
            .await?
            .flatten();
            Ok(live_accounts(
                connection,
                proof,
                environment,
                now,
                SessionRenewalMode::Renew,
            )
            .await?
            .into_iter()
            .find(|account| {
                account.digest == active.as_str()
                    && selected.as_deref() == Some(account.session.id.as_str())
            })
            .map(|account| account.session))
        }
        RequestAudience::Holding { audience } => {
            let row = sqlx::query(HOLDING_SESSION_SQL)
                .bind(active.as_str())
                .bind(audience)
                .bind(environment)
                .bind(now)
                .fetch_optional(&mut *connection)
                .await?;
            row.as_ref()
                .map(session_row)
                .transpose()
                .map_err(Into::into)
        }
    };
    let result = result?;
    if let Some(binding) = binding {
        binding.require_current(connection).await?;
    }
    Ok(result)
}

/// Session proof only. The caller must still resolve current assignments and original owner policies.
/// This borrowed helper never begins, commits, retries or closes the caller's request lease.
pub async fn verify_session_in_transaction(
    connection: &mut PgConnection,
    proof: &DeviceProof,
    audience: &RequestAudience,
    environment: &str,
    now: i64,
    holdings: &ConfiguredHoldingRegistry,
) -> Result<Option<AccountSession>, PgTransactionError<BusinessError>> {
    if !valid_environment(environment) {
        return Err(BusinessError::invalid(
            "ACCOUNT_ENVIRONMENT_UNAVAILABLE",
            "This Account binding environment is not enabled.",
        )
        .into());
    }
    lock_session_reads(connection).await?;
    read_session(connection, proof, audience, environment, now, holdings).await
}

/// Acknowledging the Platform selector never chooses or stores an assignment.
pub async fn require_platform_destination(
    connection: &mut PgConnection,
    session: &AccountSession,
    now: i64,
) -> Result<(), PgTransactionError<BusinessError>> {
    let revoked: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM iam_revoked_sessions
          WHERE session_id=$1 AND company_id='platform' AND user_id=$2)",
    )
    .bind(&session.id)
    .bind(&session.user.id)
    .fetch_one(&mut *connection)
    .await?;
    if revoked {
        return Err(BusinessError::new(
            FailureKind::Unauthenticated,
            "SESSION_REVOKED",
            "Sign in again to continue.",
        )
        .into());
    }
    let active: bool = sqlx::query_scalar(
        "SELECT EXISTS(
           SELECT 1 FROM platform_assignments a
           JOIN iam_roles r ON r.id=a.role AND r.company_id IN ('*','platform') AND r.status='active'
           JOIN iam_role_revisions v ON v.company_id=r.company_id AND v.role_id=r.id
             AND v.revision=r.published_revision
           WHERE a.user_id=$1 AND a.revoked_at IS NULL AND a.valid_from<=$2 AND a.valid_until>$2
             AND iam_assignment_active(a.id,$2) AND iam_principal_active(a.user_id,'platform',$2)
             AND v.scopes_json ? 'platform'
         )",
    )
    .bind(&session.user.id)
    .bind(now)
    .fetch_one(connection)
    .await?;
    if !active {
        return Err(BusinessError::new(
            FailureKind::Forbidden,
            "FORBIDDEN",
            "Choose an available workspace.",
        )
        .into());
    }
    Ok(())
}

// Session-action successors (auth wave 2) are declared here instead
// of `mod.rs` to stay clear of the wave-1 list/update slice; the
// lead wiring relocates both declarations beside `account_http`.
#[path = "account_session_ops_http.rs"]
pub mod account_session_ops_http;
#[path = "account_session_ops_postgres.rs"]
pub mod account_session_ops_postgres;

#[cfg(test)]
mod tests {
    use super::super::account_holding_bindings::{
        ConfiguredAccountHolding, ConfiguredHoldingRegistry,
    };
    use super::{HOLDING_SESSION_SQL, persistence, read_session, renew_central_session_expiry};
    use crate::application::account_ports::DeviceProof;
    use crate::domain::account_auth::{
        AccountPolicy, AccountSession, HoldingOrigin, RequestAudience, SESSION_LIFETIME_MS,
        SESSION_UPDATE_AGE_MS, SecretDigest, renewed_session_expiry,
    };
    use crate::people_fixture as fixture;
    use erpx_platform_runtime_server::public::postgres::{
        DatabasePool, MigrationTrack, PgTransactionError, load_migrations, migrate_database,
    };
    use erpx_platform_shared_server::public::{BusinessError, FailureKind, HoldingId};
    use sqlx::Acquire as _;

    const NOW: i64 = 1_700_000_000_000;
    const UPDATE_AGE: i64 = 30 * 60 * 1000;

    // DB-free parity: the shared persistence failure is the exact
    // 503 envelope every account-session caller maps store errors to.
    #[test]
    fn persistence_error_is_exact() {
        let error = persistence();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "ACCOUNT_PERSISTENCE_UNAVAILABLE");
        assert_eq!(
            error.message,
            "Account authentication is temporarily unavailable."
        );
    }

    // The SQL in proven_accounts/read_session caps bindings at the
    // literal 43200000 ms (12h) and BA updateAge is 30m; pin the
    // domain constants this file renews against to those literals.
    #[test]
    fn renewal_constants_match_sql_absolute_cap() {
        assert_eq!(SESSION_LIFETIME_MS, 43_200_000);
        assert_eq!(SESSION_UPDATE_AGE_MS, 1_800_000);
        assert_eq!(
            renewed_session_expiry(NOW, NOW + SESSION_LIFETIME_MS),
            Some(NOW + SESSION_LIFETIME_MS)
        );
        assert_eq!(
            renewed_session_expiry(NOW, NOW + SESSION_LIFETIME_MS + 3_600_000),
            Some(NOW + SESSION_LIFETIME_MS)
        );
    }

    // Retained oracle (product-sso-store `session`): the device check is
    // `deviceSessionSelected(parent, false)`, so a parent with no
    // device-account row resolves, while a present device row must select
    // this exact parent. Pin the SQL to that tolerance shape.
    #[test]
    fn holding_session_sql_tolerates_absent_device_row() {
        assert!(
            HOLDING_SESSION_SQL
                .contains("LEFT JOIN account_device_accounts a ON a.session_id=parent.id")
        );
        assert!(
            HOLDING_SESSION_SQL
                .contains("LEFT JOIN account_device_browsers device ON device.id=a.browser_id")
        );
        assert!(
            HOLDING_SESSION_SQL
                .contains("AND (device.id IS NULL OR (device.active_session_id=parent.id AND (NOT EXISTS(SELECT 1 FROM native_account_device_group_keys k WHERE k.browser_id=device.id) OR EXISTS(SELECT 1 FROM native_account_device_group_keys k WHERE k.browser_id=device.id AND k.revoked_at IS NULL))))")
        );
        assert!(!HOLDING_SESSION_SQL.contains("AND device.active_session_id=parent.id"));
    }

    fn holding_entry(id: &str, slug: &str, suffix: &str) -> ConfiguredAccountHolding {
        ConfiguredAccountHolding {
            holding_id: HoldingId::new(id).unwrap(),
            slug: slug.into(),
            write_binding: format!("HOLDING_{suffix}_DB"),
            read_binding: format!("HOLDING_{suffix}_READ_DB"),
            files_binding: format!("HOLDING_{suffix}_FILES"),
        }
    }

    fn holding_registry() -> ConfiguredHoldingRegistry {
        let policy = AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: true,
            holdings: vec![
                HoldingOrigin {
                    origin: "https://acme.example.test".into(),
                    host: "acme.example.test".into(),
                    audience: "holding:development:h001:acme.example.test".into(),
                },
                HoldingOrigin {
                    origin: "https://northstar.example.test".into(),
                    host: "northstar.example.test".into(),
                    audience: "holding:development:h002:northstar.example.test".into(),
                },
            ],
            products: vec![],
        };
        ConfiguredHoldingRegistry::new(
            &policy,
            vec![
                holding_entry("h001", "acme", "H001"),
                holding_entry("h002", "northstar", "H002"),
            ],
        )
        .unwrap()
    }

    fn holding_read_ok(
        result: Result<Option<AccountSession>, PgTransactionError<BusinessError>>,
    ) -> Option<AccountSession> {
        match result {
            Ok(value) => value,
            Err(_) => panic!("holding session read failed"),
        }
    }

    async fn seed_token_session(
        pool: &DatabasePool,
        id: &str,
        token: &str,
        created: i64,
        updated: i64,
        expires: i64,
    ) {
        sqlx::query(
            "INSERT INTO session(id,token,\"userId\",\"createdAt\",\"updatedAt\",\"expiresAt\") \
             VALUES($1,$2,'user-1',to_char(to_timestamp($3::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),to_char(to_timestamp($4::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),to_char(to_timestamp($5::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'))",
        )
        .bind(id)
        .bind(token)
        .bind(created)
        .bind(updated)
        .bind(expires)
        .execute(pool.raw())
        .await
        .unwrap();
    }

    async fn seed_session(pool: &DatabasePool, id: &str, created: i64, updated: i64, expires: i64) {
        sqlx::query(
            "INSERT INTO session(id,token,\"userId\",\"createdAt\",\"updatedAt\",\"expiresAt\") \
             VALUES($1,$2,'user-1',to_char(to_timestamp($3::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),to_char(to_timestamp($4::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'),to_char(to_timestamp($5::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'))",
        )
        .bind(id)
        .bind(format!("tok-{id}"))
        .bind(created)
        .bind(updated)
        .bind(expires)
        .execute(pool.raw())
        .await
        .unwrap();
    }

    async fn expiry(pool: &DatabasePool, id: &str) -> (i64, i64) {
        sqlx::query_as::<_, (i64, i64)>(
            "SELECT (EXTRACT(EPOCH FROM \"expiresAt\"::timestamptz)*1000)::bigint,\
             (EXTRACT(EPOCH FROM \"updatedAt\"::timestamptz)*1000)::bigint FROM session WHERE id=$1",
        )
        .bind(id)
        .fetch_one(pool.raw())
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn sliding_renewal_boundary_cap_and_expired_guard_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let root =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
            let files = load_migrations(root, MigrationTrack::Control).await.unwrap();
            migrate_database(&pool, MigrationTrack::Control, &files).await.unwrap();
            sqlx::raw_sql(
                "INSERT INTO \"user\"(id,name,email,\"createdAt\",\"updatedAt\") VALUES('user-1','Worker','user@example.test',0,0)",
            )
            .execute(pool.raw())
            .await
            .unwrap();

            // Due exactly at 30m: renews, capped at the absolute expiry.
            seed_session(&pool, "sess-due", NOW - UPDATE_AGE, NOW - UPDATE_AGE, NOW + 3_600_000).await;
            // Not yet due (29m59s): untouched.
            seed_session(&pool, "sess-fresh", NOW - UPDATE_AGE, NOW - UPDATE_AGE + 1_000, NOW + 3_600_000).await;
            // Already expired row: never renewed.
            seed_session(&pool, "sess-expired", NOW - UPDATE_AGE, NOW - UPDATE_AGE, NOW - 1_000).await;
            // Due, but a deferred (GET-equivalent) read must not write.
            seed_session(&pool, "sess-deferred", NOW - UPDATE_AGE, NOW - UPDATE_AGE, NOW + 3_600_000).await;

            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();
            let absolute = NOW + 7_200_000;
            assert!(renew_central_session_expiry(&mut tx, "sess-due", NOW - UPDATE_AGE, absolute, NOW, crate::domain::account_auth::SessionRenewalMode::Renew).await.unwrap());
            // Second call at the same instant: fresh updatedAt, no churn.
            assert!(!renew_central_session_expiry(&mut tx, "sess-due", NOW, absolute, NOW, crate::domain::account_auth::SessionRenewalMode::Renew).await.unwrap());
            assert!(!renew_central_session_expiry(&mut tx, "sess-fresh", NOW - UPDATE_AGE + 1_000, absolute, NOW, crate::domain::account_auth::SessionRenewalMode::Renew).await.unwrap());
            assert!(!renew_central_session_expiry(&mut tx, "sess-expired", NOW - UPDATE_AGE, absolute, NOW, crate::domain::account_auth::SessionRenewalMode::Renew).await.unwrap());
            assert!(!renew_central_session_expiry(&mut tx, "sess-deferred", NOW - UPDATE_AGE, absolute, NOW, crate::domain::account_auth::SessionRenewalMode::Defer).await.unwrap());
            tx.commit().await.unwrap();

            assert_eq!(expiry(&pool, "sess-due").await, (absolute, NOW));
            assert_eq!(expiry(&pool, "sess-fresh").await.1, NOW - UPDATE_AGE + 1_000);
            assert_eq!(expiry(&pool, "sess-expired").await, (NOW - 1_000, NOW - UPDATE_AGE));
            assert_eq!(expiry(&pool, "sess-deferred").await, (NOW + 3_600_000, NOW - UPDATE_AGE));
        })
        .await;
    }

    // Oracle parity (product-sso-store `session` +
    // `deviceSessionSelected(parent, false)`): a Holding child whose parent
    // has no device-account row resolves with the exact min-capped expiry;
    // a device row selecting another session rejects to `None`; selecting
    // this parent resolves again.
    #[tokio::test]
    async fn holding_session_read_device_tolerance_over_postgres() {
        if std::env::var("ERPX_TEST_ADMIN_URL").is_err() {
            return;
        }
        fixture::with_database(2, |pool| async move {
            let root =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../migrations/postgres");
            let files = load_migrations(root, MigrationTrack::Control).await.unwrap();
            migrate_database(&pool, MigrationTrack::Control, &files).await.unwrap();
            const AUDIENCE: &str = "holding:development:h001:acme.example.test";
            const AUTHENTICATED: i64 = NOW - 60_000;
            let parent_token = "a".repeat(64);
            let child_token = "b".repeat(64);
            sqlx::raw_sql(
                "INSERT INTO \"user\"(id,name,email,\"emailVerified\",image,\"createdAt\",\"updatedAt\") \
                 VALUES('user-1','Worker','user@example.test',1,'https://example.test/worker.png',0,0)",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            seed_token_session(&pool, "parent-1", &parent_token, AUTHENTICATED, AUTHENTICATED, NOW + 5_000_000).await;
            seed_token_session(&pool, "child-1", &child_token, AUTHENTICATED, AUTHENTICATED, NOW + 7_200_000).await;
            for (session_id, audience, parent, absolute) in [
                ("parent-1", "account", None, NOW + 6_000_000),
                ("child-1", AUDIENCE, Some("parent-1"), NOW + 4_000_000),
            ] {
                sqlx::query(
                    "INSERT INTO sso_session_bindings(session_id,audience,environment,parent_session_id,authenticated_at,absolute_expires_at) VALUES($1,$2,'development',$3,$4,$5)",
                )
                .bind(session_id)
                .bind(audience)
                .bind(parent)
                .bind(AUTHENTICATED)
                .bind(absolute)
                .execute(pool.raw())
                .await
                .unwrap();
            }
            sqlx::raw_sql(
                "INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding,status) \
                 VALUES('h001','acme','Acme','HOLDING_H001_DB','HOLDING_H001_READ_DB','HOLDING_H001_FILES','active')",
            )
            .execute(pool.raw())
            .await
            .unwrap();

            let registry = holding_registry();
            let audience = RequestAudience::Holding {
                audience: AUDIENCE.into(),
            };
            let proof = DeviceProof {
                browser: None,
                active: Some(SecretDigest::new(child_token).unwrap()),
                saved: Vec::new(),
            };
            let mut connection = pool.raw().acquire().await.unwrap();
            let mut tx = connection.begin().await.unwrap();

            // No device-account row for the parent: resolves, exact body.
            // Expiry is the least of child absolute (NOW+4m), parent
            // absolute (NOW+6m), child row (NOW+7.2m) and parent row (NOW+5m).
            let session = holding_read_ok(
                read_session(&mut tx, &proof, &audience, "development", NOW, &registry).await,
            )
            .expect("child without device row must resolve");
            assert_eq!(session.id, "child-1");
            assert_eq!(session.user.id, "user-1");
            assert_eq!(session.user.name, "Worker");
            assert_eq!(session.user.email, "user@example.test");
            assert!(session.user.email_verified);
            assert_eq!(
                session.user.image.as_deref(),
                Some("https://example.test/worker.png")
            );
            assert_eq!(session.authenticated_at, AUTHENTICATED);
            assert_eq!(session.expires_at, NOW + 4_000_000);

            // Device row present but selecting another session: rejected.
            let browser_id = "d".repeat(64);
            sqlx::query(
                "INSERT INTO account_device_browsers(id,active_session_id,revision,updated_at) VALUES($1,'other-session',1,$2)",
            )
            .bind(&browser_id)
            .bind(NOW)
            .execute(pool.raw())
            .await
            .unwrap();
            sqlx::query(
                "INSERT INTO account_device_accounts(session_id,browser_id,handle) VALUES('parent-1',$1,'worker-1')",
            )
            .bind(&browser_id)
            .execute(pool.raw())
            .await
            .unwrap();
            assert_eq!(
                holding_read_ok(
                    read_session(&mut tx, &proof, &audience, "development", NOW, &registry).await
                ),
                None
            );
            sqlx::query(
                "UPDATE account_device_browsers SET active_session_id='parent-1' WHERE id=$1",
            )
            .bind(&browser_id)
            .execute(pool.raw())
            .await
            .unwrap();
            let session = holding_read_ok(
                read_session(&mut tx, &proof, &audience, "development", NOW, &registry).await,
            )
            .expect("child with keyless selecting device row must resolve");
            assert_eq!(session.id, "child-1");
            assert_eq!(session.expires_at, NOW + 4_000_000);
            sqlx::query(
                "INSERT INTO native_account_device_group_keys(cookie_digest,browser_id,created_at) VALUES($1,$2,$3)",
            )
            .bind("c".repeat(64))
            .bind(&browser_id)
            .bind(NOW)
            .execute(pool.raw())
            .await
            .unwrap();
            sqlx::query(
                "UPDATE account_device_browsers SET active_session_id='other-session' WHERE id=$1",
            )
            .bind(&browser_id)
            .execute(pool.raw())
            .await
            .unwrap();
            assert_eq!(
                holding_read_ok(
                    read_session(&mut tx, &proof, &audience, "development", NOW, &registry).await
                ),
                None
            );

            // Device row now selecting this parent: resolves again.
            sqlx::query(
                "UPDATE account_device_browsers SET active_session_id='parent-1' WHERE id=$1",
            )
            .bind(&browser_id)
            .execute(pool.raw())
            .await
            .unwrap();
            let session = holding_read_ok(
                read_session(&mut tx, &proof, &audience, "development", NOW, &registry).await,
            )
            .expect("child with selecting device row must resolve");
            assert_eq!(session.id, "child-1");
            assert_eq!(session.expires_at, NOW + 4_000_000);

            // Every group key for the selecting browser revoked: rejected
            // on the next read, until a successor key is live again.
            sqlx::query(
                "UPDATE native_account_device_group_keys SET revoked_at=$1 WHERE browser_id=$2",
            )
            .bind(NOW)
            .bind(&browser_id)
            .execute(pool.raw())
            .await
            .unwrap();
            assert_eq!(
                holding_read_ok(
                    read_session(&mut tx, &proof, &audience, "development", NOW, &registry).await
                ),
                None
            );
            sqlx::query(
                "INSERT INTO native_account_device_group_keys(cookie_digest,browser_id,created_at) VALUES($1,$2,$3)",
            )
            .bind("e".repeat(64))
            .bind(&browser_id)
            .bind(NOW)
            .execute(pool.raw())
            .await
            .unwrap();
            let session = holding_read_ok(
                read_session(&mut tx, &proof, &audience, "development", NOW, &registry).await,
            )
            .expect("child with successor group key must resolve");
            assert_eq!(session.id, "child-1");
            tx.commit().await.unwrap();
        })
        .await;
    }
}
