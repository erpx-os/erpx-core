use super::account_group_recovery::rotate_key;
use super::account_holding_bindings::ConfiguredHoldingRegistry;
use super::account_revocation_postgres::invalidate_children;
use crate::application::account_revocation::AccountWorkContextInvalidation;
use crate::domain::environment::valid_environment;
use crate::{
    adapters::{
        account_postgres::{
            BrowserEnrollment, IssuedAccountSession, TxResult, browser, credential, ensure_browser,
            expire_family, finish, issue_account_session, options, revision,
        },
        account_sessions::{lock_session_reads, lock_session_writes, read_session},
    },
    application::{account_credentials::*, account_ports::*},
    domain::{account_auth::*, account_credentials::*},
};
use erpx_platform_runtime_server::public::postgres::{DatabasePool, PgUnitOfWork};
use erpx_platform_shared_server::public::{BusinessError, Clock};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, Row};
use std::sync::Arc;

pub struct PostgresAccountCredentials {
    unit: PgUnitOfWork,
    holdings: Arc<ConfiguredHoldingRegistry>,
    invalidation: Arc<dyn AccountWorkContextInvalidation>,
    environment: String,
    invitations: Arc<dyn InvitationCredentialAuthority>,
    clock: Arc<dyn Clock + Send + Sync>,
}
impl PostgresAccountCredentials {
    pub fn from_control_database(
        pool: DatabasePool,
        environment: String,
        invitations: Arc<dyn InvitationCredentialAuthority>,
        invalidation: Arc<dyn AccountWorkContextInvalidation>,
        clock: Arc<dyn Clock + Send + Sync>,
        holdings: Arc<ConfiguredHoldingRegistry>,
    ) -> Result<Self, BusinessError> {
        if !valid_environment(&environment) {
            return Err(environment_unavailable());
        }
        Ok(Self {
            unit: PgUnitOfWork::new(pool),
            holdings,
            environment,
            invitations,
            invalidation,
            clock,
        })
    }
}
fn environment_unavailable() -> BusinessError {
    BusinessError::invalid(
        "ACCOUNT_ENVIRONMENT_UNAVAILABLE",
        "The Account environment has not been enabled.",
    )
}
async fn locks(connection: &mut PgConnection) -> TxResult<()> {
    lock_session_writes(connection).await?;
    sqlx::query("LOCK TABLE account,native_account_proofs,native_account_mail_outbox,native_account_credential_events,account_invitations,account_invitation_claims,holding_bindings IN SHARE ROW EXCLUSIVE MODE").execute(connection).await?;
    Ok(())
}
fn fingerprint(hash: &PasswordHash) -> String {
    hex::encode(Sha256::digest(hash.as_str().as_bytes()))
}
async fn audit(
    connection: &mut PgConnection,
    event_id: &str,
    user_id: &str,
    action: &str,
    proof_id: Option<&str>,
    now: i64,
) -> TxResult<()> {
    sqlx::query("INSERT INTO native_account_credential_events(id,user_id,action,proof_id,created_at) VALUES($1,$2,$3,$4,$5)").bind(event_id).bind(user_id).bind(action).bind(proof_id).bind(now).execute(connection).await?;
    Ok(())
}
async fn cancel_proofs(
    connection: &mut PgConnection,
    user_id: &str,
    kind: Option<&str>,
    now: i64,
) -> TxResult<()> {
    sqlx::query("UPDATE native_account_mail_outbox o SET state='cancelled',lease_token=NULL,lease_until=NULL,updated_at=$3 FROM native_account_proofs p WHERE p.id=o.proof_id AND p.user_id=$1 AND ($2::text IS NULL OR p.kind=$2) AND o.state IN ('queued','running','failed')").bind(user_id).bind(kind).bind(now).execute(&mut *connection).await?;
    sqlx::query("UPDATE native_account_proofs SET consumed_at=$3 WHERE user_id=$1 AND ($2::text IS NULL OR kind=$2) AND consumed_at IS NULL").bind(user_id).bind(kind).bind(now).execute(connection).await?;
    Ok(())
}
async fn queue(
    connection: &mut PgConnection,
    input: PreparedCredentialMail,
    queue_outbox: bool,
) -> TxResult<()> {
    let Some(current) = credential(connection, &input.email)
        .await?
        .filter(|value| value.can_authenticate(false))
    else {
        return Ok(());
    };
    if input.kind == CredentialProofKind::EmailVerification && current.email_verified {
        return Ok(());
    }
    let recent:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM native_account_proofs WHERE user_id=$1 AND kind=$2 AND created_at>$3)").bind(&current.user_id).bind(input.kind.as_str()).bind(input.now-60_000).fetch_one(&mut *connection).await?;
    if recent {
        return Ok(());
    }
    cancel_proofs(
        connection,
        &current.user_id,
        Some(input.kind.as_str()),
        input.now,
    )
    .await?;
    let expires = input
        .now
        .checked_add(CREDENTIAL_PROOF_LIFETIME_MS)
        .ok_or_else(invalid_proof)?;
    sqlx::query("INSERT INTO native_account_proofs(id,user_id,kind,token_digest,email,credential_fingerprint,created_at,expires_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8)").bind(&input.proof_id).bind(&current.user_id).bind(input.kind.as_str()).bind(input.token_digest.as_str()).bind(&current.email).bind(fingerprint(&current.password_hash)).bind(input.now).bind(expires).execute(&mut *connection).await?;
    if queue_outbox {
        sqlx::query("INSERT INTO native_account_mail_outbox(id,proof_id,user_id,kind,payload_ciphertext,next_attempt_at,expires_at,created_at,updated_at) VALUES($1,$2,$3,$4,$5,$6,$7,$6,$6)").bind(input.outbox_id).bind(&input.proof_id).bind(&current.user_id).bind(input.kind.as_str()).bind(input.ciphertext).bind(input.now).bind(expires).execute(&mut *connection).await?;
    }
    audit(
        connection,
        &input.event_id,
        &current.user_id,
        match input.kind {
            CredentialProofKind::EmailVerification => "verification_requested",
            CredentialProofKind::PasswordReset => "reset_requested",
        },
        Some(&input.proof_id),
        input.now,
    )
    .await
}
async fn proof(
    connection: &mut PgConnection,
    kind: CredentialProofKind,
    digest: &SecretDigest,
    now: i64,
) -> TxResult<(String, CredentialSnapshot, i64)> {
    let row=sqlx::query("SELECT id,user_id,email,credential_fingerprint,expires_at FROM native_account_proofs WHERE token_digest=$1 AND kind=$2 AND consumed_at IS NULL AND created_at<=$3 AND expires_at>$3").bind(digest.as_str()).bind(kind.as_str()).bind(now).fetch_optional(&mut *connection).await?.ok_or_else(invalid_proof)?;
    let email = EmailAddress::new(&row.try_get::<String, _>("email")?)?;
    let current = credential(connection, &email)
        .await?
        .filter(|value| value.can_authenticate(false))
        .ok_or_else(invalid_proof)?;
    if current.user_id != row.try_get::<String, _>("user_id")?
        || fingerprint(&current.password_hash)
            != row.try_get::<String, _>("credential_fingerprint")?
    {
        return Err(invalid_proof().into());
    }
    Ok((row.try_get("id")?, current, row.try_get("expires_at")?))
}
async fn revoke_all(
    connection: &mut PgConnection,
    user_id: &str,
    now: i64,
    environment: &str,
    holdings: &ConfiguredHoldingRegistry,
    invalidation: &dyn AccountWorkContextInvalidation,
) -> TxResult<()> {
    let sessions = sqlx::query_scalar::<_, String>("SELECT id FROM session WHERE \"userId\"=$1")
        .bind(user_id)
        .fetch_all(&mut *connection)
        .await?;
    invalidate_children(connection, &sessions, environment, holdings, invalidation).await?;
    let browsers: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM account_device_browsers WHERE active_session_id=ANY($1::text[])",
    )
    .bind(&sessions)
    .fetch_all(&mut *connection)
    .await?;
    for browser in browsers {
        let changed=sqlx::query("UPDATE account_device_browsers SET active_session_id=NULL,revision=revision+1,pending_nonce=NULL,pending_until=NULL,updated_at=$2 WHERE id=$1 AND revision<$3").bind(browser).bind(now).bind(MAX_DEVICE_REVISION).execute(&mut *connection).await?.rows_affected();
        if changed != 1 {
            return Err(stale_device().into());
        }
    }
    for session in sessions {
        expire_family(connection, &session, environment, holdings, invalidation).await?;
    }
    Ok(())
}
async fn replace_password(
    connection: &mut PgConnection,
    current: &CredentialSnapshot,
    new: &PasswordHash,
    now: i64,
    environment: &str,
    holdings: &ConfiguredHoldingRegistry,
    invalidation: &dyn AccountWorkContextInvalidation,
) -> TxResult<()> {
    let changed=sqlx::query("UPDATE account SET password=$3,\"updatedAt\"=$4 WHERE \"userId\"=$1 AND \"accountId\"=$1 AND \"providerId\"='credential' AND issuer='local:credential' AND password=$2").bind(&current.user_id).bind(current.password_hash.as_str()).bind(new.as_str()).bind(now).execute(&mut *connection).await?.rows_affected();
    if changed != 1 {
        return Err(invalid_proof().into());
    }
    revoke_all(
        connection,
        &current.user_id,
        now,
        environment,
        holdings,
        invalidation,
    )
    .await?;
    cancel_proofs(connection, &current.user_id, None, now).await
}
async fn authenticated_credential(
    connection: &mut PgConnection,
    proof: &DeviceProof,
    environment: &str,
    now: i64,
    holdings: &ConfiguredHoldingRegistry,
) -> TxResult<CredentialSnapshot> {
    let session = read_session(
        connection,
        proof,
        &RequestAudience::Account,
        environment,
        now,
        holdings,
    )
    .await?
    .ok_or_else(denied)?;
    let email = EmailAddress::new(&session.user.email)?;
    // The presented Account session already gates authentication. Email
    // verification is a sign-in policy (`require_email_verification`, as in
    // retained TS `authPolicy`), not a session-holder gate, so an unverified
    // local user who signed in must still reach current/change credential.
    credential(connection, &email)
        .await?
        .filter(|value| value.user_id == session.user.id && value.can_authenticate(false))
        .ok_or_else(|| denied().into())
}

impl AccountCredentialRepository for PostgresAccountCredentials {
    fn inspect_password_reset(&self, token: SecretDigest, _now: i64) -> AccountFuture<'_, ()> {
        Box::pin(async move {
            finish(
                self.unit
                    .run(options(), |connection| {
                        let token = token.clone();
                        let clock = self.clock.clone();
                        Box::pin(async move {
                            lock_session_reads(connection).await?;
                            sqlx::query("LOCK TABLE account,native_account_proofs IN SHARE MODE")
                                .execute(&mut *connection)
                                .await?;
                            proof(
                                connection,
                                CredentialProofKind::PasswordReset,
                                &token,
                                clock.now().get(),
                            )
                            .await?;
                            Ok(())
                        })
                    })
                    .await,
            )
        })
    }
    fn inspect_legacy_password_reset(&self, token: String, _now: i64) -> AccountFuture<'_, ()> {
        Box::pin(async move {
            finish(
                self.unit
                    .run(options(), |connection| {
                        let token = token.clone();
                        let clock = self.clock.clone();
                        Box::pin(async move {
                            let now = clock.now().get();
                            let identifier = format!("reset-password:{token}");
                            let retained = sqlx::query_scalar::<_, String>(
                                "SELECT value FROM verification WHERE identifier=$1 AND \"expiresAt\">$2 \
                                 ORDER BY \"createdAt\" DESC LIMIT 1",
                            )
                            .bind(&identifier)
                            .bind(now)
                            .fetch_optional(&mut *connection)
                            .await?;
                            if retained.is_none() {
                                return Err(invalid_proof().into());
                            }
                            Ok(())
                        })
                    })
                    .await,
            )
        })
    }
    fn request_mail(&self, input: PreparedCredentialMail) -> AccountFuture<'_, ()> {
        Box::pin(async move {
            finish(
                self.unit
                    .run(options(), |connection| {
                        let mut input = input.clone();
                        let clock = self.clock.clone();
                        Box::pin(async move {
                            locks(connection).await?;
                            input.now = clock.now().get();
                            queue(connection, input, true).await
                        })
                    })
                    .await,
            )
        })
    }
    fn reset_password(&self, input: ResetCredential) -> AccountFuture<'_, ()> {
        Box::pin(async move {
            finish(
                self.unit
                    .run_once(options(), |connection| {
                        let input = input.clone();
                        let environment = self.environment.clone();
                        let clock = self.clock.clone();
                        let invalidation = self.invalidation.clone();
                        let holdings = self.holdings.clone();
                        Box::pin(async move {
                            locks(connection).await?;
                            let now = clock.now().get();
                            let (id, current, expires) = proof(
                                connection,
                                CredentialProofKind::PasswordReset,
                                &input.token_digest,
                                now,
                            )
                            .await?;
                            replace_password(
                                connection,
                                &current,
                                &input.password_hash,
                                now,
                                &environment,
                                &holdings,
                                invalidation.as_ref(),
                            )
                            .await?;
                            audit(
                                connection,
                                &input.event_id,
                                &current.user_id,
                                "password_reset",
                                Some(&id),
                                now,
                            )
                            .await?;
                            sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                                .execute(&mut *connection)
                                .await?;
                            if clock.now().get() >= expires {
                                return Err(invalid_proof().into());
                            }
                            Ok(())
                        })
                    })
                    .await,
            )
        })
    }
    fn verify_email(&self, input: VerifyCredential) -> AccountFuture<'_, VerifiedCredential> {
        Box::pin(async move {
            finish(self.unit.run_once(options(),|connection|{let input=input.clone();let environment=self.environment.clone();let clock=self.clock.clone();let invalidation=self.invalidation.clone();let holdings=self.holdings.clone();Box::pin(async move{
  locks(connection).await?;
                            let now=clock.now().get();let(id,current,expires)=proof(connection,CredentialProofKind::EmailVerification,&input.token_digest,now).await?;
  let prepared=ensure_browser(connection,&input.proof,&input.candidate_browser,&environment,input.expected_revision,now,BrowserEnrollment::FreshAuthenticated).await?;let state=browser(connection,&prepared.id).await?.ok_or_else(invalid_proof)?;revision(&state,input.expected_revision,now)?;let created_browser=prepared.created||prepared.recovery_expires_at.is_some();if prepared.recovery_expires_at.is_some(){rotate_key(connection,&prepared.id,&prepared.cookie,now).await?;}
  sqlx::query("UPDATE \"user\" SET \"emailVerified\"=1,\"updatedAt\"=$2 WHERE id=$1").bind(&current.user_id).bind(now).execute(&mut *connection).await?;cancel_proofs(connection,&current.user_id,Some(CredentialProofKind::EmailVerification.as_str()),now).await?;
  let completed=issue_account_session(connection,IssuedAccountSession{proof:input.proof,browser:prepared.id,cookie_digest:prepared.cookie,session_id:input.session_id,session_digest:input.session_digest,handle:input.handle,user_id:current.user_id.clone(),now},&environment,invalidation.as_ref(),clock.as_ref(),&holdings).await?;
  audit(connection,&input.event_id,&current.user_id,"email_verified",Some(&id),now).await?;sqlx::query("SET CONSTRAINTS ALL IMMEDIATE").execute(&mut *connection).await?;if clock.now().get()>=expires||prepared.recovery_expires_at.is_some_and(|expiry|expiry<=clock.now().get()){return Err(invalid_proof().into());}Ok(VerifiedCredential{completed,created_browser})
 })}).await)
        })
    }
    fn current_credential(
        &self,
        proof: DeviceProof,
        _now: i64,
    ) -> AccountFuture<'_, CredentialSnapshot> {
        Box::pin(async move {
            finish(
                self.unit
                    .run(options(), |connection| {
                        let proof = proof.clone();
                        let clock = self.clock.clone();
                        let environment = self.environment.clone();
                        let holdings = self.holdings.clone();
                        Box::pin(async move {
                            lock_session_reads(connection).await?;
                            sqlx::query("LOCK TABLE account IN SHARE MODE")
                                .execute(&mut *connection)
                                .await?;
                            authenticated_credential(
                                connection,
                                &proof,
                                &environment,
                                clock.now().get(),
                                &holdings,
                            )
                            .await
                        })
                    })
                    .await,
            )
        })
    }
    fn change_password(&self, input: ChangeCredential) -> AccountFuture<'_, ()> {
        Box::pin(async move {
            finish(
                self.unit
                    .run_once(options(), |connection| {
                        let input = input.clone();
                        let clock = self.clock.clone();
                        let invalidation = self.invalidation.clone();
                        let environment = self.environment.clone();
                        let holdings = self.holdings.clone();
                        Box::pin(async move {
                            locks(connection).await?;
                            let now = clock.now().get();
                            let original = read_session(
                                connection,
                                &input.proof,
                                &RequestAudience::Account,
                                &environment,
                                now,
                                &holdings,
                            )
                            .await?
                            .ok_or_else(denied)?;
                            let current = authenticated_credential(
                                connection,
                                &input.proof,
                                &environment,
                                now,
                                &holdings,
                            )
                            .await?;
                            if current.password_hash != input.previous {
                                return Err(denied().into());
                            }
                            replace_password(
                                connection,
                                &current,
                                &input.password_hash,
                                now,
                                &environment,
                                &holdings,
                                invalidation.as_ref(),
                            )
                            .await?;
                            audit(
                                connection,
                                &input.event_id,
                                &current.user_id,
                                "password_changed",
                                None,
                                now,
                            )
                            .await?;
                            sqlx::query("SET CONSTRAINTS ALL IMMEDIATE")
                                .execute(&mut *connection)
                                .await?;
                            if clock.now().get() >= original.expires_at {
                                return Err(denied().into());
                            }
                            Ok(())
                        })
                    })
                    .await,
            )
        })
    }
    fn sign_up(&self, input: SignUpCredential) -> AccountFuture<'_, ()> {
        Box::pin(async move {
            let result=self.unit.run(options(),|connection|{let mut input=input.clone();let invitations=self.invitations.clone();let clock=self.clock.clone();Box::pin(async move{
   locks(connection).await?;input.mail.now=clock.now().get();
   let row=sqlx::query("SELECT id,holding_id,company_id,person_id,email,name,role,scope_kind,branch_id,department_id,created_by,assignment_id,expires_at,created_at FROM account_invitations WHERE token_hash=$1 AND status='pending' AND expires_at>$2").bind(input.invitation_digest.as_str()).bind(input.mail.now).fetch_optional(&mut *connection).await?.ok_or_else(signup_unavailable)?;
   let id:String=row.try_get("id")?;let email=EmailAddress::new(&row.try_get::<String,_>("email")?)?;if email!=input.email{return Err(signup_unavailable().into());}
   let holding_id:String=row.try_get("holding_id")?;let company_id:String=row.try_get("company_id")?;
   let person_id:String=row.try_get("person_id")?;let name:String=row.try_get("name")?;
   let created_by:String=row.try_get("created_by")?;
   let authorizer_control_active:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM \"user\" u LEFT JOIN principals p ON p.user_id=u.id WHERE u.id=$1 AND COALESCE(p.status,'active')='active')").bind(&created_by).fetch_one(&mut *connection).await?;
   let holding_binding_active:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM holding_bindings WHERE holding_id=$1 AND status='active')").bind(&holding_id).fetch_one(&mut *connection).await?;
   if !authorizer_control_active||!holding_binding_active{return Err(signup_unavailable().into());}
   let role_payload:String=row.try_get("role")?;let grant=crate::domain::invitation_authority::InvitationGrant::parse(&role_payload)?;let target_user_id=grant.target_user(&id);let direct=grant.direct().is_some();
   let query=InvitationCredentialQuery{invitation_id:id.clone(),holding_id,company_id,person_id,name:name.clone(),role_payload,scope_kind:row.try_get("scope_kind")?,branch_id:row.try_get("branch_id")?,department_id:row.try_get("department_id")?,created_by,authorizer_control_active,holding_binding_active,direct,target_user_id,assignment_id:row.try_get("assignment_id")?,expires_at:row.try_get("expires_at")?,created_at:row.try_get("created_at")?,email:email.clone(),now:input.mail.now};
   let mut lease=invitations.inspect(&query).await?;let facts=lease.facts();validate_invitation_credential(facts)?;if facts.invitation_id!=id||facts.holding_id!=query.holding_id||facts.company_id!=query.company_id||facts.person_id!=query.person_id||facts.email!=email||facts.now<input.mail.now{return Err(signup_unavailable().into());}input.mail.now=facts.now;
   let exists:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM \"user\" WHERE lower(email)=$1)").bind(email.as_str()).fetch_one(&mut *connection).await?;if exists{return Err(signup_unavailable().into());}
   let user_id=format!("usr_invite_{id}");
   sqlx::query("INSERT INTO account_invitation_claims(invitation_id,eligible,claimed_at) VALUES($1,1,$2)").bind(&id).bind(input.mail.now).execute(&mut *connection).await?;
   sqlx::query("INSERT INTO \"user\"(id,name,email,\"emailVerified\",\"createdAt\",\"updatedAt\") VALUES($1,$2,$3,0,$4,$4)").bind(&user_id).bind(&name).bind(email.as_str()).bind(input.mail.now).execute(&mut *connection).await?;
   sqlx::query("INSERT INTO account(id,\"accountId\",\"providerId\",issuer,\"userId\",password,\"createdAt\",\"updatedAt\") VALUES($1,$2,'credential','local:credential',$2,$3,$4,$4)").bind(input.credential_id).bind(&user_id).bind(input.password_hash.as_str()).bind(input.mail.now).execute(&mut *connection).await?;
   sqlx::query("INSERT INTO principals(id,user_id,display_name,status,created_at) VALUES($1,$2,$3,'active',$4)").bind(input.principal_id).bind(&user_id).bind(name).bind(input.mail.now).execute(&mut *connection).await?;
   sqlx::query("UPDATE account_invitations SET status='accepted',accepted_user_id=$2 WHERE id=$1 AND status='pending'").bind(&id).bind(&user_id).execute(&mut *connection).await?;
   queue(connection,input.mail.clone(),true).await?;audit(connection,&format!("signup-{}",input.mail.event_id),&user_id,"invitation_credential_created",Some(&input.mail.proof_id),input.mail.now).await?;
   lease.recheck(clock.now().get()).await?;
   Ok(((),lease))
  })}).await;
            // The owner lease remains alive through the successful Control commit, including retries.
            finish(result).map(|(output, _lease)| output)
        })
    }
    fn sign_up_legal(&self, input: SignUpCredential) -> AccountFuture<'_, ()> {
        Box::pin(async move {
            let result = self.unit.run(options(), |connection| {
                let mut input = input.clone();
                let clock = self.clock.clone();
                Box::pin(async move {
                    locks(connection).await?;
                    input.mail.now = clock.now().get();
                    let exists: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM \"user\" WHERE lower(email)=$1)",
                    )
                    .bind(input.email.as_str())
                    .fetch_one(&mut *connection)
                    .await?;
                    if exists {
                        return Err(signup_unavailable().into());
                    }
                    let user_id = format!("usr_legal_{}", input.credential_id);
                    sqlx::query("INSERT INTO \"user\"(id,name,email,\"emailVerified\",\"createdAt\",\"updatedAt\") VALUES($1,$2,$3,0,$4,$4)")
                        .bind(&user_id)
                        .bind(&input.name)
                        .bind(input.email.as_str())
                        .bind(input.mail.now)
                        .execute(&mut *connection)
                        .await?;
                    sqlx::query("INSERT INTO account(id,\"accountId\",\"providerId\",issuer,\"userId\",password,\"createdAt\",\"updatedAt\") VALUES($1,$2,'credential','local:credential',$2,$3,$4,$4)")
                        .bind(&input.credential_id)
                        .bind(&user_id)
                        .bind(input.password_hash.as_str())
                        .bind(input.mail.now)
                        .execute(&mut *connection)
                        .await?;
                    sqlx::query("INSERT INTO principals(id,user_id,display_name,status,created_at) VALUES($1,$2,$3,'active',$4)")
                        .bind(&input.principal_id)
                        .bind(&user_id)
                        .bind(&input.name)
                        .bind(input.mail.now)
                        .execute(&mut *connection)
                        .await?;
                    queue(connection, input.mail.clone(), false).await?;
                    audit(
                        connection,
                        &format!("legal-signup-{}", input.mail.event_id),
                        &user_id,
                        "invitation_credential_created",
                        Some(&input.mail.proof_id),
                        input.mail.now,
                    )
                    .await?;
                    Ok(())
                })
            })
            .await;
            finish(result)
        })
    }
    fn sign_up_portal(
        &self,
        input: SignUpCredential,
    ) -> AccountFuture<'_, Option<CreatedPortalCredential>> {
        Box::pin(async move {
            let result = self.unit.run(options(), |connection| {
                let mut input = input.clone();
                let clock = self.clock.clone();
                Box::pin(async move {
                    locks(connection).await?;
                    input.mail.now = clock.now().get();
                    // Portal invitations live in their own token namespace;
                    // no `account_invitations` row is consulted. An existing
                    // account answers `None` (better-auth generic duplicate),
                    // creating no proof.
                    let exists: bool = sqlx::query_scalar(
                        "SELECT EXISTS(SELECT 1 FROM \"user\" WHERE lower(email)=$1)",
                    )
                    .bind(input.email.as_str())
                    .fetch_one(&mut *connection)
                    .await?;
                    if exists {
                        return Ok(None);
                    }
                    let user_id = format!("usr_portal_{}", input.credential_id);
                    let created_at = input.mail.now;
                    sqlx::query("INSERT INTO \"user\"(id,name,email,\"emailVerified\",\"createdAt\",\"updatedAt\") VALUES($1,$2,$3,0,$4,$4)")
                        .bind(&user_id)
                        .bind(&input.name)
                        .bind(input.email.as_str())
                        .bind(created_at)
                        .execute(&mut *connection)
                        .await?;
                    sqlx::query("INSERT INTO account(id,\"accountId\",\"providerId\",issuer,\"userId\",password,\"createdAt\",\"updatedAt\") VALUES($1,$2,'credential','local:credential',$2,$3,$4,$4)")
                        .bind(&input.credential_id)
                        .bind(&user_id)
                        .bind(input.password_hash.as_str())
                        .bind(created_at)
                        .execute(&mut *connection)
                        .await?;
                    sqlx::query("INSERT INTO principals(id,user_id,display_name,status,created_at) VALUES($1,$2,$3,'active',$4)")
                        .bind(&input.principal_id)
                        .bind(&user_id)
                        .bind(&input.name)
                        .bind(created_at)
                        .execute(&mut *connection)
                        .await?;
                    queue(connection, input.mail.clone(), false).await?;
                    audit(
                        connection,
                        &format!("portal-signup-{}", input.mail.event_id),
                        &user_id,
                        "portal_credential_created",
                        Some(&input.mail.proof_id),
                        created_at,
                    )
                    .await?;
                    Ok(Some(CreatedPortalCredential {
                        user_id,
                        created_at,
                    }))
                })
            })
            .await;
            finish(result)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use erpx_platform_shared_server::public::FailureKind;

    fn snapshot(user_id: &str, email_verified: bool, active: bool) -> CredentialSnapshot {
        CredentialSnapshot {
            user_id: user_id.to_owned(),
            name: "Case".to_owned(),
            email: "case@example.com".to_owned(),
            image: None,
            email_verified,
            active,
            password_hash: PasswordHash::new(
                "$argon2id$v=19$m=19456,t=2,p=1$c2FsdA$aGFzaA".to_owned(),
            )
            .expect("test password hash"),
        }
    }

    #[test]
    fn session_holder_gate_matches_ts_auth_policy_parity() {
        // Retained TS (`auth.ts` + `domain/auth.ts`): email verification is a
        // sign-in policy (`requireEmailVerification: !local || beta ||
        // invitationEmail`), not a gate on an existing Account session.
        // `authenticated_credential` therefore uses `can_authenticate(false)`.
        let unverified = snapshot("usr_1", false, true);
        assert!(unverified.can_authenticate(false));
        assert!(!unverified.can_authenticate(true));
        let verified = snapshot("usr_1", true, true);
        assert!(verified.can_authenticate(false));
        assert!(verified.can_authenticate(true));
        // Directory-only and inactive principals stay denied either way.
        let directory = snapshot("dir_1", true, true);
        assert!(!directory.can_authenticate(false));
        assert!(!directory.can_authenticate(true));
        let inactive = snapshot("usr_1", true, false);
        assert!(!inactive.can_authenticate(false));
        assert!(!inactive.can_authenticate(true));
    }

    #[test]
    fn credential_errors_keep_exact_codes_kinds_and_messages() {
        let environment = environment_unavailable();
        assert_eq!(environment.kind, FailureKind::InvalidInput);
        assert_eq!(environment.code, "ACCOUNT_ENVIRONMENT_UNAVAILABLE");
        assert_eq!(
            environment.message,
            "The Account environment has not been enabled."
        );
        let proof = invalid_proof();
        assert_eq!(proof.kind, FailureKind::Unauthenticated);
        assert_eq!(proof.code, "ACCOUNT_PROOF_UNAVAILABLE");
        assert_eq!(
            proof.message,
            "This link expired, was replaced or was already used. Request a new link."
        );
        let denied = denied();
        assert_eq!(denied.kind, FailureKind::Unauthenticated);
        assert_eq!(denied.code, "INVALID_EMAIL_OR_PASSWORD");
        assert_eq!(
            denied.message,
            "Check your email, password or approved Directory sign-in."
        );
        let signup = signup_unavailable();
        assert_eq!(signup.kind, FailureKind::Forbidden);
        assert_eq!(signup.code, "INVITATION_REQUIRED");
        assert_eq!(
            signup.message,
            "Use a current approved invitation to create an Account."
        );
        let stale = stale_device();
        assert_eq!(stale.kind, FailureKind::Conflict);
        assert_eq!(stale.code, "DEVICE_ACCOUNTS_CHANGED");
        assert_eq!(
            stale.message,
            "Your saved accounts changed. Review the current accounts and try again."
        );
    }

    #[test]
    fn proof_kinds_keep_exact_sql_strings_and_lifetime() {
        // These strings are bound into native_account_proofs SQL below.
        assert_eq!(
            CredentialProofKind::EmailVerification.as_str(),
            "email_verification"
        );
        assert_eq!(
            CredentialProofKind::PasswordReset.as_str(),
            "password_reset"
        );
        // TS `auth.ts` sets `resetPasswordTokenExpiresIn: 3600` seconds.
        assert_eq!(CREDENTIAL_PROOF_LIFETIME_MS, 3_600_000);
    }

    #[test]
    fn fingerprint_is_plain_sha256_hex_of_the_stored_hash() {
        let hash = PasswordHash::new(
            "$argon2id$v=19$m=19456,t=2,p=1$c2FsdHNhbHRzb2FsdHNhbHQ$aGFzaGhhY2VhY2VhY2VhY2VhY2VhY2U"
                .to_owned(),
        )
        .expect("test password hash");
        assert_eq!(
            fingerprint(&hash),
            "ca7137830da584741970880f2f13e111fffca9bcea14fdb8618917a72d4c4176"
        );
    }
}
