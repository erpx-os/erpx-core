use super::account_group_recovery::{
    BrowserDiscovery, browser_discovery, browser_key, create_key, recoverable_browser,
    recovery_snapshot, rotate_key,
};
use super::account_holding_bindings::ConfiguredHoldingRegistry;
use super::account_revocation_postgres::invalidate_children;
use crate::application::account_revocation::AccountWorkContextInvalidation;
use crate::domain::environment::valid_environment;
use crate::{
    adapters::account_sessions::{
        device_snapshot, live_accounts, lock_session_reads, lock_session_writes, persistence,
        read_session,
    },
    application::account_ports::*,
    domain::account_auth::{
        AccountUser, CredentialSnapshot, DeviceAccounts, EmailAddress, ListedSession,
        MAX_DEVICE_REVISION, MAXIMUM_SAVED_ACCOUNTS, PasswordHash, RequestAudience,
        SESSION_LIFETIME_MS, SIGN_IN_RESERVATION_MS, SecretDigest, SessionRenewalMode,
        UserProfileUpdate, denied, session_is_fresh, session_not_fresh, stale_device, unauthorized,
    },
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, SessionLock, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use std::sync::Arc;

pub(crate) type TxResult<T> = Result<T, PgTransactionError<BusinessError>>;

/// Retained TS `saved()`/`liveDeviceParent` live-binding predicates
/// (`device-account-store.ts`): account audience, parentless, authenticated
/// at or before now, absolute expiry after now and capped at
/// authenticated+43200000, session row unexpired. Shared by the reserve and
/// issue capacity counts so neither can drift from the proven read path.
const SQL_SAVED_ACCOUNT_USER_IDS: &str = "SELECT s.\"userId\" FROM account_device_accounts a JOIN session s ON s.id=a.session_id JOIN sso_session_bindings b ON b.session_id=s.id WHERE a.browser_id=$1 AND b.audience='account' AND b.environment=$2 AND b.parent_session_id IS NULL AND b.authenticated_at<=$3 AND b.absolute_expires_at>$3 AND b.absolute_expires_at<=b.authenticated_at+43200000 AND s.\"expiresAt\"::timestamptz>to_timestamp($3::double precision/1000)";
const SQL_BROWSER: &str = "SELECT revision,active_session_id,pending_nonce,pending_until FROM account_device_browsers WHERE id=$1";
const SQL_CREDENTIAL: &str = r#"SELECT u.id,u.name,u.email,u.image,u."emailVerified" verified,a.password,COALESCE(p.status,'active') status FROM "user" u JOIN account a ON a."userId"=u.id AND a."providerId"='credential' AND a."accountId"=u.id AND a.issuer='local:credential' LEFT JOIN principals p ON p.user_id=u.id WHERE lower(u.email)=$1 LIMIT 2"#;
const SQL_THROTTLE_SIGN_IN: &str = r#"INSERT INTO "rateLimit"(id,key,count,"lastRequest") VALUES($1,$1,1,$2) ON CONFLICT(key) DO UPDATE SET count=CASE WHEN "rateLimit"."lastRequest"<=$2-60000 THEN 1 ELSE "rateLimit".count+1 END,"lastRequest"=$2 RETURNING count"#;
const SQL_RELEASE_SIGN_IN_PENDING: &str = "UPDATE account_device_browsers SET pending_nonce=NULL,pending_until=NULL WHERE id=$1 AND pending_nonce=$2";
const SQL_ISSUE_ACCOUNT_SESSION: &str = r#"INSERT INTO session(id,"expiresAt",token,"createdAt","updatedAt","userId") VALUES($1,to_char(to_timestamp($2::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),$3,to_char(to_timestamp($4::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),to_char(to_timestamp($4::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),$5)"#;
const SQL_ISSUE_ACCOUNT_BINDING: &str = "INSERT INTO sso_session_bindings(session_id,audience,environment,authenticated_at,absolute_expires_at) VALUES($1,'account',$2,$3,$4)";
const SQL_SIGN_OUT_PARENT: &str =
    "SELECT parent_session_id FROM sso_session_bindings WHERE session_id=$1 AND environment=$2";
const SQL_SIGN_OUT_BROWSER: &str =
    "SELECT browser_id FROM account_device_accounts WHERE session_id=$1";
/// BA `listSessions(userId, { onlyActiveSessions: true })` database path:
/// every `session` row for the user with `expiresAt > now`, newest first.
/// `token` is deliberately not selected (native rows store the labelled
/// session digest there). The 512 cap bounds one reply; BA sets no limit.
const SQL_LIST_USER_SESSIONS: &str = r#"SELECT id,"userId",(EXTRACT(EPOCH FROM "expiresAt"::timestamptz)*1000)::bigint expires_at,(EXTRACT(EPOCH FROM "createdAt"::timestamptz)*1000)::bigint created_at,(EXTRACT(EPOCH FROM "updatedAt"::timestamptz)*1000)::bigint updated_at,"ipAddress" ip_address,"userAgent" user_agent FROM session WHERE "userId"=$1 AND "expiresAt"::timestamptz>to_timestamp($2::double precision/1000) ORDER BY "createdAt"::timestamptz DESC LIMIT 512"#;
/// BA `/update-user` write: only the presented fields move; `updatedAt`
/// is the epoch-ms column codec value for `now`.
const SQL_UPDATE_USER_PROFILE: &str = r#"UPDATE "user" SET name=CASE WHEN $2 THEN $3 ELSE name END,image=CASE WHEN $4 THEN $5 ELSE image END,"updatedAt"=$6 WHERE id=$1"#;
const SQL_USER_PROFILE: &str =
    r#"SELECT id,name,email,"emailVerified",image FROM "user" WHERE id=$1"#;

/// Account persistence. Child retirement retains a non-retrying Control writer
/// through monotonic Holding fences; a later Control failure never undoes them.
pub struct PostgresAccountRepository {
    unit: PgUnitOfWork,
    holdings: Arc<ConfiguredHoldingRegistry>,
    environment: String,
    require_verification: bool,
    invalidation: Arc<dyn AccountWorkContextInvalidation>,
    clock: Arc<dyn Clock + Send + Sync>,
}
impl PostgresAccountRepository {
    pub fn from_control_database(
        pool: DatabasePool,
        environment: String,
        require_verification: bool,
        invalidation: Arc<dyn AccountWorkContextInvalidation>,
        clock: Arc<dyn Clock + Send + Sync>,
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
            require_verification,
            invalidation,
            clock,
        })
    }
}

pub(crate) fn options() -> TransactionOptions {
    TransactionOptions {
        session_lock: Some(SessionLock {
            namespace: "erpx-account-authority-v1".into(),
            key: "control".into(),
        }),
        ..Default::default()
    }
}
pub(crate) fn finish<T>(result: TxResult<T>) -> Result<T, BusinessError> {
    result.map_err(|error| match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => persistence(),
    })
}
pub(crate) struct Browser {
    revision: i64,
    active: Option<String>,
    pending: Option<String>,
    until: Option<i64>,
}
pub(crate) async fn browser(
    connection: &mut PgConnection,
    id: &SecretDigest,
) -> TxResult<Option<Browser>> {
    let row = sqlx::query(SQL_BROWSER)
        .bind(id.as_str())
        .fetch_optional(connection)
        .await?;
    row.map(|row| {
        Ok(Browser {
            revision: row.try_get("revision")?,
            active: row.try_get("active_session_id")?,
            pending: row.try_get("pending_nonce")?,
            until: row.try_get("pending_until")?,
        })
    })
    .transpose()
}
pub(crate) struct PreparedBrowser {
    pub id: SecretDigest,
    pub cookie: SecretDigest,
    pub created: bool,
    pub recovery_expires_at: Option<i64>,
}
/// Chosen by the trusted operation, never deserialized from browser intent.
/// A fresh candidate grants nothing until credential/proof completion succeeds.
#[derive(Clone, Copy)]
pub(crate) enum BrowserEnrollment {
    RecoverExisting,
    FreshAuthenticated,
}
pub(crate) async fn ensure_browser(
    connection: &mut PgConnection,
    proof: &DeviceProof,
    candidate: &SecretDigest,
    environment: &str,
    expected_revision: Option<i64>,
    now: i64,
    enrollment: BrowserEnrollment,
) -> TxResult<PreparedBrowser> {
    if let Some(id) = browser_key(connection, proof.browser.as_ref()).await? {
        return Ok(PreparedBrowser {
            id,
            cookie: proof.browser.clone().ok_or_else(denied)?,
            created: false,
            recovery_expires_at: None,
        });
    }
    let discovered = browser_discovery(connection, proof, environment, now).await?;
    let group = match discovered {
        BrowserDiscovery::Recoverable(group) => Some(group),
        BrowserDiscovery::None => None,
        BrowserDiscovery::Ambiguous => match enrollment {
            BrowserEnrollment::RecoverExisting => return Err(stale_device().into()),
            // Credential-only isolation cannot adopt, select or retire an old group.
            BrowserEnrollment::FreshAuthenticated => None,
        },
    };
    if let Some(group) = group {
        let row = browser(connection, &group.id)
            .await?
            .ok_or_else(stale_device)?;
        let expected = expected_revision.ok_or_else(stale_device)?;
        revision(&row, Some(expected), now)?;
        return Ok(PreparedBrowser {
            id: group.id,
            cookie: candidate.clone(),
            created: false,
            recovery_expires_at: Some(group.proof_expires_at),
        });
    }
    if expected_revision.is_some_and(|value| value != 0) {
        return Err(stale_device().into());
    }
    sqlx::query("INSERT INTO account_device_browsers(id,revision,updated_at) VALUES($1,0,$2)")
        .bind(candidate.as_str())
        .bind(now)
        .execute(&mut *connection)
        .await?;
    create_key(connection, candidate, candidate, now).await?;
    Ok(PreparedBrowser {
        id: candidate.clone(),
        cookie: candidate.clone(),
        created: true,
        recovery_expires_at: None,
    })
}
pub(crate) fn revision(row: &Browser, expected: Option<i64>, now: i64) -> TxResult<()> {
    if !(0..MAX_DEVICE_REVISION).contains(&row.revision)
        || expected.is_some_and(|value| value != row.revision)
    {
        return Err(stale_device().into());
    }
    if row.pending.is_some() && row.until.is_some_and(|until| until > now) {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "ACCOUNT_SIGN_IN_PENDING",
            "Finish the current sign-in before changing saved accounts.",
        )
        .into());
    }
    Ok(())
}
pub(crate) async fn credential(
    connection: &mut PgConnection,
    email: &EmailAddress,
) -> TxResult<Option<CredentialSnapshot>> {
    let rows = sqlx::query(SQL_CREDENTIAL)
        .bind(email.as_str())
        .fetch_all(connection)
        .await?;
    if rows.len() != 1 {
        return Ok(None);
    }
    let row = &rows[0];
    let Some(hash) = row.try_get::<Option<String>, _>("password")? else {
        return Ok(None);
    };
    let Ok(password_hash) = PasswordHash::new(hash) else {
        return Ok(None);
    };
    Ok(Some(CredentialSnapshot {
        user_id: row.try_get("id")?,
        name: row.try_get("name")?,
        email: row.try_get("email")?,
        image: row.try_get("image")?,
        email_verified: row.try_get::<i64, _>("verified")? == 1,
        active: row.try_get::<String, _>("status")? == "active",
        password_hash,
    }))
}
async fn throttle(connection: &mut PgConnection, email: &EmailAddress, now: i64) -> TxResult<()> {
    let key = format!(
        "rust-account-sign-in:{}",
        hex::encode(Sha256::digest(email.as_str().as_bytes()))
    );
    let count: i64 = sqlx::query_scalar(SQL_THROTTLE_SIGN_IN)
        .bind(key)
        .bind(now)
        .fetch_one(connection)
        .await?;
    if count > 10 {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "TOO_MANY_SIGN_IN_ATTEMPTS",
            "Wait before trying to sign in again.",
        )
        .into());
    }
    Ok(())
}
pub(crate) async fn revoke_children(
    connection: &mut PgConnection,
    browser_id: &SecretDigest,
    environment: &str,
    holdings: &ConfiguredHoldingRegistry,
    invalidation: &dyn AccountWorkContextInvalidation,
) -> TxResult<()> {
    let parents = sqlx::query_scalar::<_, String>(
        "SELECT session_id FROM account_device_accounts WHERE browser_id=$1",
    )
    .bind(browser_id.as_str())
    .fetch_all(&mut *connection)
    .await?;
    invalidate_children(connection, &parents, environment, holdings, invalidation).await?;
    sqlx::query("DELETE FROM session WHERE id IN (SELECT b.session_id FROM sso_session_bindings b JOIN account_device_accounts a ON a.session_id=b.parent_session_id WHERE a.browser_id=$1)").bind(browser_id.as_str()).execute(connection).await?;
    Ok(())
}
pub(crate) async fn select_browser(
    connection: &mut PgConnection,
    id: &SecretDigest,
    active: Option<&str>,
    now: i64,
    environment: &str,
    holdings: &ConfiguredHoldingRegistry,
    invalidation: &dyn AccountWorkContextInvalidation,
) -> TxResult<()> {
    revoke_children(connection, id, environment, holdings, invalidation).await?;
    let count = sqlx::query("UPDATE account_device_browsers SET active_session_id=$2,revision=revision+1,pending_nonce=NULL,pending_until=NULL,updated_at=$3 WHERE id=$1 AND revision<$4").bind(id.as_str()).bind(active).bind(now).bind(MAX_DEVICE_REVISION).execute(connection).await?.rows_affected();
    if count != 1 {
        return Err(stale_device().into());
    }
    Ok(())
}
pub(crate) async fn expire_family(
    connection: &mut PgConnection,
    session_id: &str,
    environment: &str,
    holdings: &ConfiguredHoldingRegistry,
    invalidation: &dyn AccountWorkContextInvalidation,
) -> TxResult<()> {
    invalidate_children(
        connection,
        &[session_id.to_owned()],
        environment,
        holdings,
        invalidation,
    )
    .await?;
    sqlx::query("DELETE FROM session WHERE id IN (SELECT session_id FROM sso_session_bindings WHERE parent_session_id=$1) OR id=$1").bind(session_id).execute(&mut *connection).await?;
    sqlx::query("DELETE FROM account_device_accounts WHERE session_id=$1")
        .bind(session_id)
        .execute(&mut *connection)
        .await?;
    sqlx::query("DELETE FROM sso_session_bindings WHERE parent_session_id=$1 OR session_id=$1")
        .bind(session_id)
        .execute(connection)
        .await?;
    Ok(())
}

impl AccountRepository for PostgresAccountRepository {
    fn reserve_sign_in(&self, input: ReserveSignIn) -> AccountFuture<'_, SignInReservation> {
        Box::pin(async move {
            finish(self.unit.run(options(), |connection| { let input=input.clone(); let environment=self.environment.clone(); Box::pin(async move {
            lock_session_writes(connection).await?;
            throttle(connection, &input.email, input.now).await?;
            let prepared = ensure_browser(connection, &input.proof, &input.candidate_browser, &environment, input.expected_revision, input.now, BrowserEnrollment::FreshAuthenticated).await?;
            let id=prepared.id;
            let row = browser(connection, &id).await?.ok_or_else(denied)?;
            revision(&row, input.expected_revision, input.now)?;
            let credential = credential(connection, &input.email).await?;
            // Capacity is a browser invariant, including sessions whose saved proof was not supplied.
            let accounts=sqlx::query_scalar::<_,String>(SQL_SAVED_ACCOUNT_USER_IDS).bind(id.as_str()).bind(&environment).bind(input.now).fetch_all(&mut *connection).await?;
            if accounts.len() >= MAXIMUM_SAVED_ACCOUNTS && !credential.as_ref().is_some_and(|credential| accounts.contains(&credential.user_id)) { return Err(BusinessError::new(FailureKind::Conflict,"DEVICE_ACCOUNT_LIMIT","Remove a saved account before adding another.").into()); }
            let until = input.now.checked_add(SIGN_IN_RESERVATION_MS).ok_or_else(denied)?.min(prepared.recovery_expires_at.unwrap_or(i64::MAX));
            sqlx::query("UPDATE account_device_browsers SET pending_nonce=$2,pending_until=$3,updated_at=$4 WHERE id=$1").bind(id.as_str()).bind(input.nonce.as_str()).bind(until).bind(input.now).execute(connection).await?;
            Ok(SignInReservation { browser:id,cookie:prepared.cookie,created_browser:prepared.created,recovery_expires_at:prepared.recovery_expires_at,original_revision:row.revision,nonce:input.nonce,credential })
        }) }).await)
        })
    }
    fn complete_sign_in(&self, input: CompleteSignIn) -> AccountFuture<'_, CompletedSignIn> {
        Box::pin(async move {
            finish(
                self.unit
                    .run_once(options(), |connection| {
                        let input = input.clone();
                        let environment = self.environment.clone();
                        let require_verification = self.require_verification;
                        let invalidation = self.invalidation.clone();
                        let clock = self.clock.clone();
                        let holdings = self.holdings.clone();
                        Box::pin(async move {
                            lock_session_writes(connection).await?;
                            let now = clock.now().get();
                            let row = browser(connection, &input.reservation.browser)
                                .await?
                                .ok_or_else(denied)?;
                            if row.revision != input.reservation.original_revision
                                || row.pending.as_deref() != Some(input.reservation.nonce.as_str())
                                || !row.until.is_some_and(|until| until > now)
                            {
                                return Err(stale_device().into());
                            }
                            let email = EmailAddress::new(&input.credential.email)?;
                            let current = credential(connection, &email)
                                .await?
                                .filter(|value| {
                                    value.user_id == input.credential.user_id
                                        && value.password_hash == input.credential.password_hash
                                        && value.can_authenticate(require_verification)
                                })
                                .ok_or_else(denied)?;
                            if input.reservation.recovery_expires_at.is_some() {
                                let group = recoverable_browser(
                                    connection,
                                    &input.proof,
                                    &environment,
                                    now,
                                )
                                .await?
                                .ok_or_else(stale_device)?;
                                if group.id != input.reservation.browser {
                                    return Err(stale_device().into());
                                }
                                rotate_key(
                                    connection,
                                    &input.reservation.browser,
                                    &input.reservation.cookie,
                                    now,
                                )
                                .await?;
                            }
                            let completed = issue_account_session(
                                connection,
                                IssuedAccountSession {
                                    proof: input.proof,
                                    browser: input.reservation.browser,
                                    cookie_digest: input.reservation.cookie,
                                    session_id: input.session_id,
                                    session_digest: input.session_digest,
                                    handle: input.handle,
                                    user_id: current.user_id,
                                    now,
                                },
                                &environment,
                                invalidation.as_ref(),
                                clock.as_ref(),
                                &holdings,
                            )
                            .await?;
                            if input
                                .reservation
                                .recovery_expires_at
                                .is_some_and(|expiry| expiry <= clock.now().get())
                                || !row.until.is_some_and(|until| until > clock.now().get())
                                || completed.session.expires_at <= clock.now().get()
                            {
                                return Err(stale_device().into());
                            }
                            Ok(completed)
                        })
                    })
                    .await,
            )
        })
    }
    fn release_sign_in(&self, reservation: SignInReservation) -> AccountFuture<'_, ()> {
        Box::pin(async move {
            finish(self.unit.run(options(), |connection| { let value=reservation.clone(); Box::pin(async move {
            lock_session_writes(connection).await?;
            sqlx::query(SQL_RELEASE_SIGN_IN_PENDING).bind(value.browser.as_str()).bind(value.nonce.as_str()).execute(&mut *connection).await?;
            if value.created_browser { sqlx::query("DELETE FROM account_device_browsers d WHERE id=$1 AND pending_nonce IS NULL AND active_session_id IS NULL AND NOT EXISTS(SELECT 1 FROM account_device_accounts a WHERE a.browser_id=d.id)").bind(value.browser.as_str()).execute(connection).await?; }
            Ok(())
        }) }).await)
        })
    }
    fn session(
        &self,
        proof: DeviceProof,
        audience: RequestAudience,
        now: i64,
    ) -> AccountFuture<'_, Option<crate::domain::account_auth::AccountSession>> {
        Box::pin(async move {
            finish(
                self.unit
                    .run(options(), |connection| {
                        let proof = proof.clone();
                        let audience = audience.clone();
                        let holdings = self.holdings.clone();
                        let environment = self.environment.clone();
                        Box::pin(async move {
                            lock_session_reads(connection).await?;
                            read_session(
                                connection,
                                &proof,
                                &audience,
                                &environment,
                                now,
                                &holdings,
                            )
                            .await
                        })
                    })
                    .await,
            )
        })
    }
    fn devices(&self, proof: DeviceProof, now: i64) -> AccountFuture<'_, DeviceAccounts> {
        Box::pin(async move {
            finish(
                self.unit
                    .run(options(), |connection| {
                        let proof = proof.clone();
                        let environment = self.environment.clone();
                        Box::pin(async move {
                            lock_session_reads(connection).await?;
                            recovery_snapshot(connection, &proof, &environment, now).await
                        })
                    })
                    .await,
            )
        })
    }
    fn initialize_device(
        &self,
        proof: DeviceProof,
        candidate: SecretDigest,
        expected_revision: Option<i64>,
        _now: i64,
    ) -> AccountFuture<'_, (DeviceAccounts, bool)> {
        Box::pin(async move {
            finish(self.unit.run_once(options(), |connection| {
                let mut proof=proof.clone(); let candidate=candidate.clone();
                let environment=self.environment.clone();let invalidation=self.invalidation.clone();let clock=self.clock.clone();let holdings=self.holdings.clone();
                Box::pin(async move {
                    lock_session_writes(connection).await?;
                    let now=clock.now().get();
                    let prepared=ensure_browser(connection,&proof,&candidate,&environment,expected_revision,now,BrowserEnrollment::RecoverExisting).await?;
                    let row=browser(connection,&prepared.id).await?.ok_or_else(stale_device)?;
                    revision(&row,expected_revision,now)?;
                    if let Some(expiry)=prepared.recovery_expires_at {
                        revoke_children(connection,&prepared.id,&environment,&holdings,invalidation.as_ref()).await?;
                        if expiry<=clock.now().get(){return Err(stale_device().into());}
                        let changed=sqlx::query("UPDATE account_device_browsers SET revision=revision+1,pending_nonce=NULL,pending_until=NULL,updated_at=$3 WHERE id=$1 AND revision=$2 AND revision<$4").bind(prepared.id.as_str()).bind(row.revision).bind(clock.now().get()).bind(MAX_DEVICE_REVISION).execute(&mut *connection).await?.rows_affected();
                        if changed!=1{return Err(stale_device().into());}
                        rotate_key(connection,&prepared.id,&prepared.cookie,clock.now().get()).await?;
                        sqlx::query("SET CONSTRAINTS ALL IMMEDIATE").execute(&mut *connection).await?;
                        // Resample after every Holding wait and the final Control constraint boundary.
                        let current=recoverable_browser(connection,&proof,&environment,clock.now().get()).await?.ok_or_else(stale_device)?;
                        if current.id!=prepared.id || expiry<=clock.now().get(){return Err(stale_device().into());}
                    }
                    proof.browser=Some(prepared.cookie);
                    Ok((device_snapshot(connection,&proof,&environment,clock.now().get(),SessionRenewalMode::Renew).await?,prepared.created||prepared.recovery_expires_at.is_some()))
                })
            }).await)
        })
    }
    fn select_device(&self, input: DeviceSelection) -> AccountFuture<'_, SelectedDevice> {
        Box::pin(async move {
            finish(
                self.unit
                    .run_once(options(), |connection| {
                        let input = input.clone();
                        let environment = self.environment.clone();
                        let invalidation = self.invalidation.clone();
                        let clock = self.clock.clone();
                        let holdings = self.holdings.clone();
                        Box::pin(async move {
                            lock_session_writes(connection).await?;
                            let now = clock.now().get();
                            let id = browser_key(connection, input.proof.browser.as_ref())
                                .await?
                                .ok_or_else(denied)?;
                            let row = browser(connection, &id).await?.ok_or_else(denied)?;
                            revision(&row, Some(input.expected_revision), now)?;
                            let selected = live_accounts(
                                connection,
                                &input.proof,
                                &environment,
                                now,
                                SessionRenewalMode::Renew,
                            )
                            .await?
                            .into_iter()
                            .find(|account| account.handle == input.handle)
                            .ok_or_else(denied)?;
                            if row.active.as_deref() == Some(selected.session.id.as_str()) {
                                return Ok(SelectedDevice {
                                    devices: device_snapshot(
                                        connection,
                                        &input.proof,
                                        &environment,
                                        now,
                                        SessionRenewalMode::Renew,
                                    )
                                    .await?,
                                    session_digest: SecretDigest::new(selected.digest)?,
                                });
                            }
                            select_browser(
                                connection,
                                &id,
                                Some(&selected.session.id),
                                now,
                                &environment,
                                &holdings,
                                invalidation.as_ref(),
                            )
                            .await?;
                            sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                                .execute(&mut *connection)
                                .await?;
                            let state = browser(connection, &id).await?.ok_or_else(stale_device)?;
                            if state.active.as_deref() != Some(selected.session.id.as_str())
                                || state.revision != row.revision + 1
                                || state.pending.is_some()
                            {
                                return Err(stale_device().into());
                            }
                            let now = clock.now().get();
                            if !live_accounts(
                                connection,
                                &input.proof,
                                &environment,
                                now,
                                SessionRenewalMode::Renew,
                            )
                            .await?
                            .iter()
                            .any(|account| account.session.id == selected.session.id)
                            {
                                return Err(stale_device().into());
                            }
                            Ok(SelectedDevice {
                                devices: device_snapshot(
                                    connection,
                                    &input.proof,
                                    &environment,
                                    now,
                                    SessionRenewalMode::Renew,
                                )
                                .await?,
                                session_digest: SecretDigest::new(selected.digest)?,
                            })
                        })
                    })
                    .await,
            )
        })
    }
    fn remove_device(&self, input: DeviceSelection) -> AccountFuture<'_, DeviceAccounts> {
        Box::pin(async move {
            finish(
                self.unit
                    .run_once(options(), |connection| {
                        let input = input.clone();
                        let environment = self.environment.clone();
                        let invalidation=self.invalidation.clone();
                        let clock=self.clock.clone();
                        let holdings=self.holdings.clone();
                        Box::pin(async move {
                            lock_session_writes(connection).await?;
                            let now=clock.now().get();
                            let id = browser_key(connection,input.proof.browser.as_ref()).await?.ok_or_else(denied)?;
                            let row = browser(connection, &id).await?.ok_or_else(denied)?;
                            revision(&row, Some(input.expected_revision), now)?;
                            let target =
                                live_accounts(connection, &input.proof, &environment, now, SessionRenewalMode::Renew)
                                    .await?
                                    .into_iter()
                                    .find(|account| account.handle == input.handle)
                                    .ok_or_else(denied)?;
                            expire_family(connection, &target.session.id, &environment, &holdings, invalidation.as_ref()).await?;
                            if row.active.as_deref() == Some(target.session.id.as_str()) {
                                select_browser(connection, &id, None, now, &environment, &holdings, invalidation.as_ref()).await?;
                            } else {
                                // Removing an inactive family does not select another account.
                                // Retain the current parent's children and advance only the CAS revision.
                                let changed=sqlx::query("UPDATE account_device_browsers SET revision=revision+1,updated_at=$2 WHERE id=$1 AND revision=$3 AND revision<$4").bind(id.as_str()).bind(now).bind(input.expected_revision).bind(MAX_DEVICE_REVISION).execute(&mut *connection).await?.rows_affected();
                                if changed != 1 {return Err(stale_device().into());}
                            }
                            Ok(
                                device_snapshot(connection, &input.proof, &environment, clock.now().get(), SessionRenewalMode::Renew)
                                    .await?,
                            )
                        })
                    })
                    .await,
            )
        })
    }
    fn sign_out(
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
                        let holdings = self.holdings.clone();
                        let environment = self.environment.clone();
                        let invalidation = self.invalidation.clone();
                        let clock = self.clock.clone();
                        Box::pin(async move {
                            lock_session_writes(connection).await?;
                            let now = clock.now().get().max(now);
                            if let Some(session) = read_session(
                                connection,
                                &proof,
                                &audience,
                                &environment,
                                now,
                                &holdings,
                            )
                            .await?
                            {
                                match audience {
                                    RequestAudience::Account => {
                                        let id = browser_key(connection, proof.browser.as_ref())
                                            .await?
                                            .ok_or_else(denied)?;
                                        expire_family(
                                            connection,
                                            &session.id,
                                            &environment,
                                            &holdings,
                                            invalidation.as_ref(),
                                        )
                                        .await?;
                                        select_browser(
                                            connection,
                                            &id,
                                            None,
                                            now,
                                            &environment,
                                            &holdings,
                                            invalidation.as_ref(),
                                        )
                                        .await?;
                                    }
                                    RequestAudience::Holding { .. } => {
                                        let parent: String =
                                            sqlx::query_scalar(SQL_SIGN_OUT_PARENT)
                                                .bind(&session.id)
                                                .bind(&environment)
                                                .fetch_one(&mut *connection)
                                                .await?;
                                        let browser: String =
                                            sqlx::query_scalar(SQL_SIGN_OUT_BROWSER)
                                                .bind(&parent)
                                                .fetch_one(&mut *connection)
                                                .await?;
                                        expire_family(
                                            connection,
                                            &parent,
                                            &environment,
                                            &holdings,
                                            invalidation.as_ref(),
                                        )
                                        .await?;
                                        select_browser(
                                            connection,
                                            &SecretDigest::new(browser)?,
                                            None,
                                            now,
                                            &environment,
                                            &holdings,
                                            invalidation.as_ref(),
                                        )
                                        .await?;
                                    }
                                }
                            }
                            Ok(())
                        })
                    })
                    .await,
            )
        })
    }
    fn list_sessions(
        &self,
        proof: DeviceProof,
        audience: RequestAudience,
        now: i64,
    ) -> AccountFuture<'_, Vec<ListedSession>> {
        Box::pin(async move {
            finish(
                self.unit
                    .run(options(), |connection| {
                        let proof = proof.clone();
                        let audience = audience.clone();
                        let holdings = self.holdings.clone();
                        let environment = self.environment.clone();
                        Box::pin(async move {
                            lock_session_reads(connection).await?;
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
                            // BA `freshSessionMiddleware`: the presenting
                            // session must be inside the 24h fresh window.
                            // Binding `authenticated_at` is the native
                            // twin of the BA row `createdAt`.
                            if !session_is_fresh(session.authenticated_at, now) {
                                return Err(session_not_fresh().into());
                            }
                            let rows = sqlx::query(SQL_LIST_USER_SESSIONS)
                                .bind(&session.user.id)
                                .bind(now)
                                .fetch_all(&mut *connection)
                                .await?;
                            let mut listed = Vec::with_capacity(rows.len());
                            for row in rows {
                                listed.push(ListedSession::new(
                                    row.try_get("id")?,
                                    row.try_get("userId")?,
                                    row.try_get("expires_at")?,
                                    row.try_get("created_at")?,
                                    row.try_get("updated_at")?,
                                    row.try_get("ip_address")?,
                                    row.try_get("user_agent")?,
                                )?);
                            }
                            Ok(listed)
                        })
                    })
                    .await,
            )
        })
    }
    fn update_user(
        &self,
        proof: DeviceProof,
        audience: RequestAudience,
        update: UserProfileUpdate,
        now: i64,
    ) -> AccountFuture<'_, AccountUser> {
        Box::pin(async move {
            finish(
                self.unit
                    .run_once(options(), |connection| {
                        let proof = proof.clone();
                        let audience = audience.clone();
                        let environment = self.environment.clone();
                        let holdings = self.holdings.clone();
                        let update = update.clone();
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
                            let changed = sqlx::query(SQL_UPDATE_USER_PROFILE)
                                .bind(&session.user.id)
                                .bind(update.name.is_some())
                                .bind(&update.name)
                                .bind(update.image.is_some())
                                .bind(&update.image.clone().flatten())
                                .bind(now)
                                .execute(&mut *connection)
                                .await?
                                .rows_affected();
                            if changed != 1 {
                                return Err(unauthorized().into());
                            }
                            let row = sqlx::query(SQL_USER_PROFILE)
                                .bind(&session.user.id)
                                .fetch_one(&mut *connection)
                                .await?;
                            Ok(AccountUser {
                                id: row.try_get("id")?,
                                name: row.try_get("name")?,
                                email: row.try_get("email")?,
                                email_verified: row.try_get::<i64, _>("emailVerified")? != 0,
                                image: row.try_get("image")?,
                            })
                        })
                    })
                    .await,
            )
        })
    }
}

pub(crate) struct IssuedAccountSession {
    pub proof: DeviceProof,
    pub browser: SecretDigest,
    pub cookie_digest: SecretDigest,
    pub session_id: String,
    pub session_digest: SecretDigest,
    pub handle: String,
    pub user_id: String,
    pub now: i64,
}
pub(crate) async fn issue_account_session(
    connection: &mut PgConnection,
    input: IssuedAccountSession,
    environment: &str,
    invalidation: &dyn AccountWorkContextInvalidation,
    clock: &(dyn Clock + Send + Sync),
    holdings: &ConfiguredHoldingRegistry,
) -> TxResult<CompletedSignIn> {
    let accounts = sqlx::query_scalar::<_, String>(SQL_SAVED_ACCOUNT_USER_IDS)
        .bind(input.browser.as_str())
        .bind(environment)
        .bind(input.now)
        .fetch_all(&mut *connection)
        .await?;
    if accounts.len() >= MAXIMUM_SAVED_ACCOUNTS && !accounts.contains(&input.user_id) {
        return Err(BusinessError::new(
            FailureKind::Conflict,
            "DEVICE_ACCOUNT_LIMIT",
            "Remove a saved account before adding another.",
        )
        .into());
    }
    let old=sqlx::query_scalar::<_,String>("SELECT a.session_id FROM account_device_accounts a JOIN session s ON s.id=a.session_id WHERE a.browser_id=$1 AND s.\"userId\"=$2").bind(input.browser.as_str()).bind(&input.user_id).fetch_all(&mut *connection).await?;
    for id in old {
        expire_family(connection, &id, environment, holdings, invalidation).await?;
    }
    let expires = input
        .now
        .checked_add(SESSION_LIFETIME_MS)
        .ok_or_else(denied)?;
    sqlx::query(SQL_ISSUE_ACCOUNT_SESSION)
        .bind(&input.session_id)
        .bind(expires)
        .bind(input.session_digest.as_str())
        .bind(input.now)
        .bind(&input.user_id)
        .execute(&mut *connection)
        .await?;
    sqlx::query(SQL_ISSUE_ACCOUNT_BINDING)
        .bind(&input.session_id)
        .bind(environment)
        .bind(input.now)
        .bind(expires)
        .execute(&mut *connection)
        .await?;
    sqlx::query(
        "INSERT INTO account_device_accounts(session_id,browser_id,handle) VALUES($1,$2,$3)",
    )
    .bind(&input.session_id)
    .bind(input.browser.as_str())
    .bind(&input.handle)
    .execute(&mut *connection)
    .await?;
    select_browser(
        connection,
        &input.browser,
        Some(&input.session_id),
        input.now,
        environment,
        holdings,
        invalidation,
    )
    .await?;
    sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
        .execute(&mut *connection)
        .await?;
    let now = clock.now().get();
    let mut proof = input.proof;
    proof.browser = Some(input.cookie_digest);
    proof.active = Some(input.session_digest.clone());
    proof.saved.push((input.handle, input.session_digest));
    let devices = device_snapshot(
        connection,
        &proof,
        environment,
        now,
        SessionRenewalMode::Renew,
    )
    .await?;
    let session = read_session(
        connection,
        &proof,
        &RequestAudience::Account,
        environment,
        now,
        holdings,
    )
    .await?
    .ok_or_else(denied)?;
    Ok(CompletedSignIn { session, devices })
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_runtime_server::public::postgres::PersistenceError;

    fn browser_row(revision: i64, pending: Option<&str>, until: Option<i64>) -> Browser {
        Browser {
            revision,
            active: None,
            pending: pending.map(str::to_owned),
            until,
        }
    }

    fn business(result: TxResult<()>) -> BusinessError {
        match result.unwrap_err() {
            PgTransactionError::Business(error) => error,
            PgTransactionError::Persistence(error) => {
                panic!("expected business error, got persistence {error:?}")
            }
        }
    }

    // DB-free parity: `finish` is the exact error envelope every account
    // caller maps a transaction outcome to. A business error passes
    // through untouched; any persistence failure collapses to the one
    // retained 503 body, never leaking SQL or driver detail.
    #[test]
    fn finish_preserves_business_errors_and_collapses_persistence_errors() {
        assert_eq!(finish(Ok(7_u32)).unwrap(), 7);

        let denied = finish::<()>(Err(denied().into())).unwrap_err();
        assert_eq!(denied.kind, FailureKind::Unauthenticated);
        assert_eq!(denied.code, "INVALID_EMAIL_OR_PASSWORD");
        assert_eq!(
            denied.message,
            "Check your email, password or approved Directory sign-in."
        );

        let unavailable = finish::<()>(Err(PgTransactionError::Persistence(
            PersistenceError::new("ACCOUNT_TEST_SQLSTATE"),
        )))
        .unwrap_err();
        assert_eq!(unavailable.kind, FailureKind::Unavailable);
        assert_eq!(unavailable.code, "ACCOUNT_PERSISTENCE_UNAVAILABLE");
        assert_eq!(
            unavailable.message,
            "Account authentication is temporarily unavailable."
        );
    }

    #[test]
    fn authority_lock_options_are_the_single_account_lock() {
        let options = options();
        let lock = options.session_lock.expect("account authority lock");
        assert_eq!(lock.namespace, "erpx-account-authority-v1");
        assert_eq!(lock.key, "control");
        assert!(!options.prefer_indexed_reads);
    }

    // TS `check(browser, revision)`: a mismatched revision is the exact
    // 409 DEVICE_ACCOUNTS_CHANGED body. The Rust range guard additionally
    // rejects revisions at/above MAX_DEVICE_REVISION before the CAS
    // updates (`revision<$4`) could overflow the JS-safe bound.
    #[test]
    fn revision_rejects_mismatch_and_out_of_range_revisions() {
        assert!(revision(&browser_row(3, None, None), Some(3), 100).is_ok());
        assert!(revision(&browser_row(0, None, None), None, 100).is_ok());

        for (row_revision, expected) in [
            (3_i64, Some(2_i64)),
            (MAX_DEVICE_REVISION, Some(MAX_DEVICE_REVISION)),
            (-1, Some(-1)),
            (-1, None),
        ] {
            let error = business(revision(
                &browser_row(row_revision, None, None),
                expected,
                100,
            ));
            assert_eq!(error.kind, FailureKind::Conflict);
            assert_eq!(error.code, "DEVICE_ACCOUNTS_CHANGED");
            assert_eq!(
                error.message,
                "Your saved accounts changed. Review the current accounts and try again."
            );
        }
    }

    // TS `check` pending fence: block only while a pending nonce is
    // unexpired (`pending_until > now`, strict). At the exact expiry
    // instant, with no expiry, or with no nonce, the fence is open.
    #[test]
    fn revision_blocks_only_an_unexpired_pending_sign_in() {
        let error = business(revision(
            &browser_row(1, Some("nonce"), Some(101)),
            Some(1),
            100,
        ));
        assert_eq!(error.kind, FailureKind::Conflict);
        assert_eq!(error.code, "ACCOUNT_SIGN_IN_PENDING");
        assert_eq!(
            error.message,
            "Finish the current sign-in before changing saved accounts."
        );

        assert!(revision(&browser_row(1, Some("nonce"), Some(100)), Some(1), 100).is_ok());
        assert!(revision(&browser_row(1, Some("nonce"), None), Some(1), 100).is_ok());
        assert!(revision(&browser_row(1, None, Some(101)), Some(1), 100).is_ok());
    }

    // The capacity count is the retained TS `saved()` live set without
    // the presenting proof: account audience, configured environment,
    // parentless binding authenticated at or before now, absolute expiry
    // after now and within authenticated+43200000, session unexpired.
    // Future-authenticated or over-cap bindings never counted in TS, so
    // they must not consume one of the five slots here either.
    #[test]
    fn saved_account_capacity_sql_matches_retained_ts_live_predicates() {
        assert_eq!(
            SQL_SAVED_ACCOUNT_USER_IDS,
            "SELECT s.\"userId\" FROM account_device_accounts a JOIN session s ON s.id=a.session_id JOIN sso_session_bindings b ON b.session_id=s.id WHERE a.browser_id=$1 AND b.audience='account' AND b.environment=$2 AND b.parent_session_id IS NULL AND b.authenticated_at<=$3 AND b.absolute_expires_at>$3 AND b.absolute_expires_at<=b.authenticated_at+43200000 AND s.\"expiresAt\"::timestamptz>to_timestamp($3::double precision/1000)"
        );
        assert_eq!(SESSION_LIFETIME_MS, 43_200_000);
    }

    #[test]
    fn credential_and_browser_read_sql_keep_exact_bindings() {
        assert_eq!(
            SQL_BROWSER,
            "SELECT revision,active_session_id,pending_nonce,pending_until FROM account_device_browsers WHERE id=$1"
        );
        assert_eq!(
            SQL_CREDENTIAL,
            r#"SELECT u.id,u.name,u.email,u.image,u."emailVerified" verified,a.password,COALESCE(p.status,'active') status FROM "user" u JOIN account a ON a."userId"=u.id AND a."providerId"='credential' AND a."accountId"=u.id AND a.issuer='local:credential' LEFT JOIN principals p ON p.user_id=u.id WHERE lower(u.email)=$1 LIMIT 2"#
        );
    }

    // TS `release` clears the pending fence only on the exact nonce CAS;
    // the throttle upsert keeps the retained 60s window reset.
    #[test]
    fn throttle_and_release_sql_keep_exact_window_and_nonce_cas() {
        assert_eq!(
            SQL_THROTTLE_SIGN_IN,
            r#"INSERT INTO "rateLimit"(id,key,count,"lastRequest") VALUES($1,$1,1,$2) ON CONFLICT(key) DO UPDATE SET count=CASE WHEN "rateLimit"."lastRequest"<=$2-60000 THEN 1 ELSE "rateLimit".count+1 END,"lastRequest"=$2 RETURNING count"#
        );
        assert_eq!(
            SQL_RELEASE_SIGN_IN_PENDING,
            "UPDATE account_device_browsers SET pending_nonce=NULL,pending_until=NULL WHERE id=$1 AND pending_nonce=$2"
        );
    }

    // Issued central sessions register the retained account-audience
    // binding (parentless: no parent column, so NULL) for the configured
    // environment, authenticated_at=now and absolute expiry=now+12h; the
    // session row carries the same expiry instant. Holding sign-out
    // resolves child -> parent -> browser under the exact environment.
    #[test]
    fn issued_session_and_sign_out_sql_keep_exact_audience_bindings() {
        assert_eq!(
            SQL_ISSUE_ACCOUNT_BINDING,
            "INSERT INTO sso_session_bindings(session_id,audience,environment,authenticated_at,absolute_expires_at) VALUES($1,'account',$2,$3,$4)"
        );
        assert_eq!(
            SQL_ISSUE_ACCOUNT_SESSION,
            r#"INSERT INTO session(id,"expiresAt",token,"createdAt","updatedAt","userId") VALUES($1,to_char(to_timestamp($2::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),$3,to_char(to_timestamp($4::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),to_char(to_timestamp($4::double precision/1000) AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.MS"Z"'),$5)"#
        );
        assert_eq!(
            SQL_SIGN_OUT_PARENT,
            "SELECT parent_session_id FROM sso_session_bindings WHERE session_id=$1 AND environment=$2"
        );
        assert_eq!(
            SQL_SIGN_OUT_BROWSER,
            "SELECT browser_id FROM account_device_accounts WHERE session_id=$1"
        );
    }

    // Retained TS device constants: five saved accounts, a 2-minute
    // sign-in reservation (`now + 120000`), and the JS-safe revision cap.
    #[test]
    fn device_limits_match_retained_ts_constants() {
        assert_eq!(MAXIMUM_SAVED_ACCOUNTS, 5);
        assert_eq!(SIGN_IN_RESERVATION_MS, 120_000);
        assert_eq!(MAX_DEVICE_REVISION, 9_007_199_254_740_991);
    }

    // BA `/list-sessions` + `/update-user` native successors: the list
    // keeps the BA user+expiry predicate newest-first and never selects
    // the stored token; the update touches only presented fields.
    #[test]
    fn self_service_sql_keeps_ba_predicates_without_token() {
        assert_eq!(
            SQL_LIST_USER_SESSIONS,
            r#"SELECT id,"userId",(EXTRACT(EPOCH FROM "expiresAt"::timestamptz)*1000)::bigint expires_at,(EXTRACT(EPOCH FROM "createdAt"::timestamptz)*1000)::bigint created_at,(EXTRACT(EPOCH FROM "updatedAt"::timestamptz)*1000)::bigint updated_at,"ipAddress" ip_address,"userAgent" user_agent FROM session WHERE "userId"=$1 AND "expiresAt"::timestamptz>to_timestamp($2::double precision/1000) ORDER BY "createdAt"::timestamptz DESC LIMIT 512"#
        );
        assert!(!SQL_LIST_USER_SESSIONS.contains("token"));
        assert_eq!(
            SQL_UPDATE_USER_PROFILE,
            r#"UPDATE "user" SET name=CASE WHEN $2 THEN $3 ELSE name END,image=CASE WHEN $4 THEN $5 ELSE image END,"updatedAt"=$6 WHERE id=$1"#
        );
        assert_eq!(
            SQL_USER_PROFILE,
            r#"SELECT id,name,email,"emailVerified",image FROM "user" WHERE id=$1"#
        );
    }
}
