use crate::{
    application::{
        account_auth::{PresentedSecrets, SignedIn},
        account_ports::*,
    },
    domain::{account_auth::*, account_credentials::*},
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use std::sync::Arc;

pub trait AccountMailCryptography: Send + Sync {
    fn seal(
        &self,
        proof_id: &str,
        kind: CredentialProofKind,
        account_origin: &str,
        return_path: &str,
        token: &OpaqueSecret,
    ) -> Result<String, BusinessError>;
}
#[derive(Clone)]
pub struct PreparedCredentialMail {
    pub proof_id: String,
    pub outbox_id: String,
    pub event_id: String,
    pub kind: CredentialProofKind,
    pub email: EmailAddress,
    pub token_digest: SecretDigest,
    pub ciphertext: String,
    pub now: i64,
}
#[derive(Clone)]
pub struct ResetCredential {
    pub token_digest: SecretDigest,
    pub password_hash: PasswordHash,
    pub event_id: String,
    pub now: i64,
}
#[derive(Clone)]
pub struct ChangeCredential {
    pub proof: DeviceProof,
    pub previous: PasswordHash,
    pub password_hash: PasswordHash,
    pub event_id: String,
    pub now: i64,
}
#[derive(Clone)]
pub struct VerifyCredential {
    pub token_digest: SecretDigest,
    pub proof: DeviceProof,
    pub candidate_browser: SecretDigest,
    pub session_digest: SecretDigest,
    pub session_id: String,
    pub handle: String,
    pub expected_revision: Option<i64>,
    pub event_id: String,
    pub now: i64,
}
pub struct VerifiedCredential {
    pub completed: CompletedSignIn,
    pub created_browser: bool,
}
#[derive(Clone)]
pub struct SignUpCredential {
    pub invitation_digest: SecretDigest,
    pub name: String,
    pub email: EmailAddress,
    pub password_hash: PasswordHash,
    pub credential_id: String,
    pub principal_id: String,
    pub mail: PreparedCredentialMail,
}
/// Repository fact for a committed portal credential (proof token stays in
/// the application layer, which owns the sealed mail).
#[derive(Clone)]
pub struct CreatedPortalCredential {
    pub user_id: String,
    pub created_at: i64,
}
/// Outcome of `AccountCredentials::sign_up_portal`. `Rejected` mirrors the
/// retained better-auth sign-up `BAD_REQUEST` replies (HTTP 400 validation);
/// `AlreadyExists` mirrors its generic duplicate response.
#[derive(Clone, PartialEq, Eq)]
pub enum PortalSignupOutcome {
    Created {
        user_id: String,
        name: String,
        email: EmailAddress,
        created_at: i64,
        verification_token: String,
    },
    AlreadyExists,
    Rejected {
        status: u16,
        code: String,
        message: String,
    },
}
impl std::fmt::Debug for PortalSignupOutcome {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Created {
                user_id,
                name,
                created_at,
                ..
            } => write!(
                formatter,
                "Created {{ user_id: {user_id:?}, name: {name:?}, created_at: {created_at} }}"
            ),
            Self::AlreadyExists => formatter.write_str("AlreadyExists"),
            Self::Rejected {
                status,
                code,
                message,
            } => write!(
                formatter,
                "Rejected {{ status: {status}, code: {code:?}, message: {message:?} }}"
            ),
        }
    }
}
fn portal_rejected(error: BusinessError) -> PortalSignupOutcome {
    // Retained better-auth messages for the same codes (native validation
    // messages stay on the staff sign-up paths).
    let message = match error.code {
        "INVALID_EMAIL" => "Invalid email",
        "PASSWORD_TOO_SHORT" => "Password too short",
        "PASSWORD_TOO_LONG" => "Password too long",
        _ => error.message,
    };
    PortalSignupOutcome::Rejected {
        status: 400,
        code: error.code.to_owned(),
        message: message.to_owned(),
    }
}

pub trait AccountCredentialRepository: Send + Sync {
    fn inspect_password_reset(&self, token: SecretDigest, now: i64) -> AccountFuture<'_, ()>;
    /// Installed legacy recovery links live in Better Auth's `verification`
    /// table. Opening one is a read-only proof check; the row is retained.
    fn inspect_legacy_password_reset(&self, token: String, now: i64) -> AccountFuture<'_, ()>;
    fn request_mail(&self, input: PreparedCredentialMail) -> AccountFuture<'_, ()>;
    fn reset_password(&self, input: ResetCredential) -> AccountFuture<'_, ()>;
    fn verify_email(&self, input: VerifyCredential) -> AccountFuture<'_, VerifiedCredential>;
    fn current_credential(
        &self,
        proof: DeviceProof,
        now: i64,
    ) -> AccountFuture<'_, CredentialSnapshot>;
    fn change_password(&self, input: ChangeCredential) -> AccountFuture<'_, ()>;
    fn sign_up(&self, input: SignUpCredential) -> AccountFuture<'_, ()>;
    fn sign_up_legal(&self, input: SignUpCredential) -> AccountFuture<'_, ()>;
    /// `Ok(None)` when the email already has an account.
    fn sign_up_portal(
        &self,
        input: SignUpCredential,
    ) -> AccountFuture<'_, Option<CreatedPortalCredential>>;
}

/// A trusted Holding adapter must retain current IAM/People source locks until the Control commit.
pub trait InvitationCredentialLease: Send {
    fn facts(&self) -> &InvitationCredentialFacts;
    fn recheck(&mut self, now: i64) -> AccountFuture<'_, ()>;
}
#[derive(Clone)]
pub struct InvitationCredentialQuery {
    pub invitation_id: String,
    pub holding_id: String,
    pub company_id: String,
    pub person_id: String,
    pub name: String,
    pub role_payload: String,
    pub scope_kind: String,
    pub branch_id: Option<String>,
    pub department_id: Option<String>,
    pub created_by: String,
    /// Direct People access invitations activate an existing relationship
    /// instead of linking a Person and creating an assignment.
    pub direct: bool,
    pub target_user_id: String,
    pub assignment_id: String,
    pub expires_at: i64,
    pub created_at: i64,
    pub authorizer_control_active: bool,
    pub holding_binding_active: bool,
    pub email: EmailAddress,
    pub now: i64,
}
pub trait InvitationCredentialAuthority: Send + Sync {
    fn inspect<'a>(
        &'a self,
        request: &'a InvitationCredentialQuery,
    ) -> AccountFuture<'a, Box<dyn InvitationCredentialLease>>;
}
pub struct UnavailableInvitationCredentialAuthority;
impl InvitationCredentialAuthority for UnavailableInvitationCredentialAuthority {
    fn inspect<'a>(
        &'a self,
        _: &'a InvitationCredentialQuery,
    ) -> AccountFuture<'a, Box<dyn InvitationCredentialLease>> {
        Box::pin(async { Err(signup_unavailable()) })
    }
}

pub struct AccountCredentials {
    pub(crate) policy: AccountPolicy,
    repository: Arc<dyn AccountCredentialRepository>,
    passwords: Arc<dyn PasswordHashing>,
    secrets: Arc<dyn AuthenticationSecrets>,
    mail: Arc<dyn AccountMailCryptography>,
    clock: Arc<dyn Clock + Send + Sync>,
}
impl AccountCredentials {
    pub fn new(
        policy: AccountPolicy,
        repository: Arc<dyn AccountCredentialRepository>,
        passwords: Arc<dyn PasswordHashing>,
        secrets: Arc<dyn AuthenticationSecrets>,
        mail: Arc<dyn AccountMailCryptography>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Result<Self, BusinessError> {
        policy.validate()?;
        Ok(Self {
            policy,
            repository,
            passwords,
            secrets,
            mail,
            clock,
        })
    }
    fn prepared_mail_with_token(
        &self,
        kind: CredentialProofKind,
        email: EmailAddress,
        return_path: Option<&str>,
    ) -> Result<(PreparedCredentialMail, OpaqueSecret), BusinessError> {
        let path = account_return_path(return_path.or(
            if kind == CredentialProofKind::PasswordReset {
                Some("/reset-password")
            } else {
                None
            },
        ))?;
        let token = self.secrets.issue()?;
        let proof_id = self.secrets.identifier()?;
        let ciphertext =
            self.mail
                .seal(&proof_id, kind, &self.policy.account_origin, &path, &token)?;
        Ok((
            PreparedCredentialMail {
                proof_id,
                outbox_id: self.secrets.identifier()?,
                event_id: self.secrets.identifier()?,
                kind,
                email,
                token_digest: self.secrets.digest(kind.purpose(), &token),
                ciphertext,
                now: self.clock.now().get(),
            },
            token,
        ))
    }
    fn prepared_mail(
        &self,
        kind: CredentialProofKind,
        email: EmailAddress,
        return_path: Option<&str>,
    ) -> Result<PreparedCredentialMail, BusinessError> {
        Ok(self.prepared_mail_with_token(kind, email, return_path)?.0)
    }
    pub async fn request(
        &self,
        kind: CredentialProofKind,
        email: &str,
        return_path: Option<&str>,
    ) -> Result<(), BusinessError> {
        self.repository
            .request_mail(self.prepared_mail(kind, EmailAddress::new(email)?, return_path)?)
            .await
    }
    pub async fn reset_password(
        &self,
        token: String,
        new_password: String,
    ) -> Result<(), BusinessError> {
        let token = OpaqueSecret::new(token).map_err(|_| invalid_proof())?;
        let password_hash = self
            .passwords
            .hash(Password::new_credential(new_password)?)
            .await?;
        self.repository
            .reset_password(ResetCredential {
                token_digest: self.secrets.digest(SecretPurpose::PasswordReset, &token),
                password_hash,
                event_id: self.secrets.identifier()?,
                now: self.clock.now().get(),
            })
            .await
    }
    pub async fn inspect_password_reset(&self, token: String) -> Result<(), BusinessError> {
        if token.chars().count() <= 512
            && token.chars().count() == 64
            && token
                .bytes()
                .all(|value| value.is_ascii_digit() || (b'a'..=b'f').contains(&value))
        {
            let opaque = OpaqueSecret::new(token.clone()).map_err(|_| invalid_proof())?;
            match self
                .repository
                .inspect_password_reset(
                    self.secrets.digest(SecretPurpose::PasswordReset, &opaque),
                    self.clock.now().get(),
                )
                .await
            {
                Ok(()) => return Ok(()),
                Err(error) if error.kind == FailureKind::Unavailable => return Err(error),
                Err(_) => {}
            }
        }
        if token.is_empty() || token.chars().count() > 512 {
            return Err(invalid_proof());
        }
        self.repository
            .inspect_legacy_password_reset(token, self.clock.now().get())
            .await
    }
    pub async fn verify_email(
        &self,
        token: String,
        presented: &PresentedSecrets,
        revision: Option<i64>,
    ) -> Result<SignedIn, BusinessError> {
        if revision.is_some_and(|revision| !(0..=MAX_DEVICE_REVISION).contains(&revision)) {
            return Err(stale_device());
        }
        let token = OpaqueSecret::new(token).map_err(|_| invalid_proof())?;
        let browser = self.secrets.issue()?;
        let session = self.secrets.issue()?;
        let handle = self.secrets.identifier()?;
        let result = self
            .repository
            .verify_email(VerifyCredential {
                token_digest: self
                    .secrets
                    .digest(SecretPurpose::EmailVerification, &token),
                proof: presented.proof(self.secrets.as_ref()),
                candidate_browser: self.secrets.digest(SecretPurpose::DeviceBrowser, &browser),
                session_digest: self.secrets.digest(SecretPurpose::Session, &session),
                session_id: self.secrets.identifier()?,
                handle: handle.clone(),
                expected_revision: revision,
                event_id: self.secrets.identifier()?,
                now: self.clock.now().get(),
            })
            .await?;
        Ok(SignedIn {
            result: result.completed,
            browser_secret: result.created_browser.then_some(browser),
            session_secret: session,
            handle,
        })
    }
    pub async fn change_password(
        &self,
        presented: &PresentedSecrets,
        current_password: String,
        new_password: String,
    ) -> Result<(), BusinessError> {
        let proof = presented.proof(self.secrets.as_ref());
        let snapshot = self
            .repository
            .current_credential(proof.clone(), self.clock.now().get())
            .await?;
        if !self
            .passwords
            .verify(
                Password::sign_in(current_password)?,
                Some(snapshot.password_hash.clone()),
            )
            .await?
        {
            return Err(denied());
        }
        let password_hash = self
            .passwords
            .hash(Password::new_credential(new_password)?)
            .await?;
        self.repository
            .change_password(ChangeCredential {
                proof,
                previous: snapshot.password_hash,
                password_hash,
                event_id: self.secrets.identifier()?,
                now: self.clock.now().get(),
            })
            .await
    }
    pub async fn sign_up(
        &self,
        name: String,
        email: &str,
        password: String,
        invitation_token: Option<String>,
        return_path: Option<&str>,
    ) -> Result<(), BusinessError> {
        let token = OpaqueSecret::new(invitation_token.ok_or_else(signup_unavailable)?)
            .map_err(|_| signup_unavailable())?;
        let name = name.trim().to_owned();
        if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
            return Err(BusinessError::invalid(
                "INVALID_ACCOUNT_NAME",
                "Enter a name of at most 100 characters.",
            ));
        }
        let email = EmailAddress::new(email)?;
        let password_hash = self
            .passwords
            .hash(Password::new_credential(password)?)
            .await?;
        let mail = self.prepared_mail(
            CredentialProofKind::EmailVerification,
            email.clone(),
            return_path,
        )?;
        self.repository
            .sign_up(SignUpCredential {
                invitation_digest: self.secrets.digest(SecretPurpose::Invitation, &token),
                name,
                email,
                password_hash,
                credential_id: self.secrets.identifier()?,
                principal_id: self.secrets.identifier()?,
                mail,
            })
            .await
    }
    /// Legal portal enrollment creates a native credential without an Account
    /// staff invitation. The caller has already validated the exact Legal share
    /// token; the token digest is retained only as the idempotency/audit source.
    /// The raw verification proof token is returned so the existing Legal email
    /// adapter can deliver the verification link without a second outbox.
    pub async fn sign_up_legal(
        &self,
        name: String,
        email: &str,
        password: String,
        legal_token: String,
        return_path: Option<&str>,
    ) -> Result<String, BusinessError> {
        use sha2::{Digest, Sha256};
        let token = OpaqueSecret::new(hex::encode(Sha256::digest(legal_token.as_bytes())))
            .map_err(|_| signup_unavailable())?;
        let name = name.trim().to_owned();
        if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
            return Err(BusinessError::invalid(
                "INVALID_ACCOUNT_NAME",
                "Enter a name of at most 100 characters.",
            ));
        }
        let email = EmailAddress::new(email)?;
        let password_hash = self
            .passwords
            .hash(Password::new_credential(password)?)
            .await?;
        let (mail, verification_token) = self.prepared_mail_with_token(
            CredentialProofKind::EmailVerification,
            email.clone(),
            return_path,
        )?;
        self.repository
            .sign_up_legal(SignUpCredential {
                invitation_digest: self.secrets.digest(SecretPurpose::Invitation, &token),
                name,
                email,
                password_hash,
                credential_id: self.secrets.identifier()?,
                principal_id: self.secrets.identifier()?,
                mail,
            })
            .await?;
        Ok(verification_token.expose().to_owned())
    }
    /// Customer Portal invitation signup: create a native credential for the
    /// exact invited email without an Account staff invitation (the portal
    /// token lives in its own namespace and is never resolved against
    /// `account_invitations`). The caller has already reserved the portal
    /// invitation; the raw verification proof token is returned in `Created`
    /// so the trusted caller delivers the verification link itself. Mirrors
    /// retained better-auth sign-up: validation answers are 400 `Rejected`,
    /// an existing account answers `AlreadyExists` with no proof created.
    pub async fn sign_up_portal(
        &self,
        name: String,
        email: &str,
        password: String,
        portal_token: &str,
        return_path: Option<&str>,
    ) -> Result<PortalSignupOutcome, BusinessError> {
        use sha2::{Digest, Sha256};
        let name = name.trim().to_owned();
        if name.is_empty() || name.chars().count() > 100 || name.chars().any(char::is_control) {
            return Ok(portal_rejected(BusinessError::invalid(
                "INVALID_ACCOUNT_NAME",
                "Enter a name of at most 100 characters.",
            )));
        }
        let email = match EmailAddress::new(email) {
            Ok(email) => email,
            Err(error) => return Ok(portal_rejected(error)),
        };
        let password = match Password::new_credential(password) {
            Ok(password) => password,
            Err(error) => return Ok(portal_rejected(error)),
        };
        let password_hash = self.passwords.hash(password).await?;
        let token = OpaqueSecret::new(hex::encode(Sha256::digest(portal_token.as_bytes())))
            .map_err(|_| signup_unavailable())?;
        let (mail, verification_token) = self.prepared_mail_with_token(
            CredentialProofKind::EmailVerification,
            email.clone(),
            return_path,
        )?;
        let created = self
            .repository
            .sign_up_portal(SignUpCredential {
                invitation_digest: self.secrets.digest(SecretPurpose::Invitation, &token),
                name: name.clone(),
                email: email.clone(),
                password_hash,
                credential_id: self.secrets.identifier()?,
                principal_id: self.secrets.identifier()?,
                mail,
            })
            .await?;
        Ok(match created {
            Some(created) => PortalSignupOutcome::Created {
                user_id: created.user_id,
                name,
                email,
                created_at: created.created_at,
                verification_token: verification_token.expose().to_owned(),
            },
            None => PortalSignupOutcome::AlreadyExists,
        })
    }
}
