//! BA session-action successors behind `sensitiveSessionMiddleware`
//! (authoritative session required, no 24h freshness gate):
//! `POST /revoke-session`, `/revoke-sessions`,
//! `/revoke-other-sessions`, `/verify-password`. Assembled by the
//! composition crate beside `AccountAuthentication`, whose policy,
//! secrets, password hashing and clock this service reuses.

use crate::{
    application::{
        account_auth::{AccountAuthentication, PresentedSecrets},
        account_ports::{AccountFuture, DeviceProof},
    },
    domain::account_auth::{
        OpaqueSecret, Password, PasswordHash, RequestAudience, SecretDigest, SecretPurpose,
    },
};
use erpx_platform_shared_server::public::BusinessError;
use std::sync::Arc;

/// Database effects for the session actions. Every method resolves
/// the presented session inside its transaction first (the native
/// twin of `sensitiveSessionMiddleware`); no method may act for a
/// user other than the presenting session's owner.
pub trait SessionOpsRepository: Send + Sync {
    fn revoke_session(
        &self,
        proof: DeviceProof,
        audience: RequestAudience,
        target: Option<SecretDigest>,
        now: i64,
    ) -> AccountFuture<'_, ()>;
    fn revoke_sessions(
        &self,
        proof: DeviceProof,
        audience: RequestAudience,
        now: i64,
    ) -> AccountFuture<'_, ()>;
    fn revoke_other_sessions(
        &self,
        proof: DeviceProof,
        audience: RequestAudience,
        now: i64,
    ) -> AccountFuture<'_, ()>;
    fn credential_password(
        &self,
        proof: DeviceProof,
        audience: RequestAudience,
        now: i64,
    ) -> AccountFuture<'_, Option<PasswordHash>>;
}

pub struct SessionOps {
    auth: Arc<AccountAuthentication>,
    repo: Arc<dyn SessionOpsRepository>,
}

impl SessionOps {
    pub fn new(auth: Arc<AccountAuthentication>, repo: Arc<dyn SessionOpsRepository>) -> Self {
        Self { auth, repo }
    }
    pub fn authentication(&self) -> &AccountAuthentication {
        &self.auth
    }
    fn now(&self) -> i64 {
        self.auth.clock.now().get()
    }
    fn proof(&self, presented: &PresentedSecrets) -> DeviceProof {
        presented.proof(self.auth.secrets.as_ref())
    }
    /// BA `/revoke-session`: the presented token's session is deleted
    /// only when it belongs to the current user. Unknown, malformed
    /// or foreign tokens are a silent no-op; the caller still success-
    /// replies, exactly as BA `findSession(...)?.session.userId === user`.
    pub async fn revoke_session(
        &self,
        presented: &PresentedSecrets,
        audience: RequestAudience,
        token: &str,
    ) -> Result<(), BusinessError> {
        let target = OpaqueSecret::presented_session(token.to_owned())
            .ok()
            .map(|secret| self.auth.secrets.digest(SecretPurpose::Session, &secret));
        self.repo
            .revoke_session(self.proof(presented), audience, target, self.now())
            .await
    }
    /// BA `/revoke-sessions`: every session of the current user goes,
    /// the presenting one included.
    pub async fn revoke_sessions(
        &self,
        presented: &PresentedSecrets,
        audience: RequestAudience,
    ) -> Result<(), BusinessError> {
        self.repo
            .revoke_sessions(self.proof(presented), audience, self.now())
            .await
    }
    /// BA `/revoke-other-sessions`: every unexpired session of the
    /// current user except the presenting one goes.
    pub async fn revoke_other_sessions(
        &self,
        presented: &PresentedSecrets,
        audience: RequestAudience,
    ) -> Result<(), BusinessError> {
        self.repo
            .revoke_other_sessions(self.proof(presented), audience, self.now())
            .await
    }
    /// BA `/verify-password`: 400 `INVALID_PASSWORD` unless the
    /// presented password matches the stored credential hash. A user
    /// without a credential account verifies as false, not an error.
    pub async fn verify_password(
        &self,
        presented: &PresentedSecrets,
        audience: RequestAudience,
        password: String,
    ) -> Result<(), BusinessError> {
        let password = Password::sign_in(password)?;
        let hash = self
            .repo
            .credential_password(self.proof(presented), audience, self.now())
            .await?;
        if !self.auth.passwords.verify(password, hash).await? {
            return Err(BusinessError::invalid(
                "INVALID_PASSWORD",
                "Invalid password",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        application::account_ports::{
            AccountRepository, AuthenticationSecrets, CompleteSignIn, CompletedSignIn,
            DeviceSelection, PasswordHashing, ReserveSignIn, SelectedDevice, SignInReservation,
        },
        domain::account_auth::{
            AccountPolicy, AccountSession, AccountUser, DeviceAccounts, HoldingOrigin,
            SecretPurpose, denied, unauthorized,
        },
    };
    use erpx_platform_shared_server::public::{Clock, TimestampMillis};
    use sha2::{Digest, Sha256};
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    const NOW: i64 = 1_800_000_000_000;
    const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    struct FixedClock;
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(NOW)
        }
    }

    struct FixedSecrets {
        counter: AtomicUsize,
    }
    impl AuthenticationSecrets for FixedSecrets {
        fn issue(&self) -> Result<OpaqueSecret, BusinessError> {
            let next = self.counter.fetch_add(1, Ordering::SeqCst) + 1;
            OpaqueSecret::new(format!("{next:064x}"))
        }
        fn digest(&self, purpose: SecretPurpose, secret: &OpaqueSecret) -> SecretDigest {
            let label = match purpose {
                SecretPurpose::Session => "session",
                SecretPurpose::DeviceBrowser => "device",
                SecretPurpose::Reservation => "reservation",
                SecretPurpose::EmailVerification => "email-verification",
                SecretPurpose::PasswordReset => "password-reset",
                SecretPurpose::Invitation => "invitation",
            };
            let mut hash = Sha256::new();
            hash.update(label.as_bytes());
            hash.update(secret.expose().as_bytes());
            SecretDigest::new(hex::encode(hash.finalize())).unwrap()
        }
        fn identifier(&self) -> Result<String, BusinessError> {
            Ok("00000000-0000-4000-8000-000000000001".into())
        }
    }

    struct StubPasswords;
    impl PasswordHashing for StubPasswords {
        fn hash(&self, _: Password) -> AccountFuture<'_, PasswordHash> {
            Box::pin(async { Err(denied()) })
        }
        fn verify(
            &self,
            password: Password,
            expected: Option<PasswordHash>,
        ) -> AccountFuture<'_, bool> {
            Box::pin(
                async move { Ok(expected.is_some() && password.as_bytes() == b"correct-password") },
            )
        }
    }

    struct StubRepo;
    impl AccountRepository for StubRepo {
        fn reserve_sign_in(&self, _: ReserveSignIn) -> AccountFuture<'_, SignInReservation> {
            Box::pin(async { Err(denied()) })
        }
        fn complete_sign_in(&self, _: CompleteSignIn) -> AccountFuture<'_, CompletedSignIn> {
            Box::pin(async { Err(denied()) })
        }
        fn release_sign_in(&self, _: SignInReservation) -> AccountFuture<'_, ()> {
            Box::pin(async { Ok(()) })
        }
        fn session(
            &self,
            _: DeviceProof,
            _: RequestAudience,
            _: i64,
        ) -> AccountFuture<'_, Option<AccountSession>> {
            Box::pin(async { Ok(None) })
        }
        fn devices(&self, _: DeviceProof, _: i64) -> AccountFuture<'_, DeviceAccounts> {
            Box::pin(async { Ok(DeviceAccounts::empty()) })
        }
        fn initialize_device(
            &self,
            _: DeviceProof,
            _: SecretDigest,
            _: Option<i64>,
            _: i64,
        ) -> AccountFuture<'_, (DeviceAccounts, bool)> {
            Box::pin(async { Err(denied()) })
        }
        fn select_device(&self, _: DeviceSelection) -> AccountFuture<'_, SelectedDevice> {
            Box::pin(async { Err(denied()) })
        }
        fn remove_device(&self, _: DeviceSelection) -> AccountFuture<'_, DeviceAccounts> {
            Box::pin(async { Err(denied()) })
        }
        fn sign_out(&self, _: DeviceProof, _: RequestAudience, _: i64) -> AccountFuture<'_, ()> {
            Box::pin(async { Ok(()) })
        }
        fn list_sessions(
            &self,
            _: DeviceProof,
            _: RequestAudience,
            _: i64,
        ) -> AccountFuture<'_, Vec<crate::domain::account_auth::ListedSession>> {
            Box::pin(async { Ok(Vec::new()) })
        }
        fn update_user(
            &self,
            _: DeviceProof,
            _: RequestAudience,
            _: crate::domain::account_auth::UserProfileUpdate,
            _: i64,
        ) -> AccountFuture<'_, AccountUser> {
            Box::pin(async { Err(denied()) })
        }
    }

    #[derive(Default)]
    struct FakeOps {
        calls: Mutex<Vec<String>>,
        target: Mutex<Option<String>>,
        authed: bool,
        hash: Option<PasswordHash>,
    }
    impl FakeOps {
        fn check(&self, proof: &DeviceProof) -> Result<(), BusinessError> {
            if !self.authed || proof.active.is_none() {
                return Err(unauthorized());
            }
            Ok(())
        }
    }
    impl SessionOpsRepository for FakeOps {
        fn revoke_session(
            &self,
            proof: DeviceProof,
            _: RequestAudience,
            target: Option<SecretDigest>,
            _: i64,
        ) -> AccountFuture<'_, ()> {
            Box::pin(async move {
                self.check(&proof)?;
                self.calls.lock().unwrap().push("revoke".into());
                *self.target.lock().unwrap() = target.map(|value| value.as_str().to_owned());
                Ok(())
            })
        }
        fn revoke_sessions(
            &self,
            proof: DeviceProof,
            _: RequestAudience,
            _: i64,
        ) -> AccountFuture<'_, ()> {
            Box::pin(async move {
                self.check(&proof)?;
                self.calls.lock().unwrap().push("all".into());
                Ok(())
            })
        }
        fn revoke_other_sessions(
            &self,
            proof: DeviceProof,
            _: RequestAudience,
            _: i64,
        ) -> AccountFuture<'_, ()> {
            Box::pin(async move {
                self.check(&proof)?;
                self.calls.lock().unwrap().push("others".into());
                Ok(())
            })
        }
        fn credential_password(
            &self,
            proof: DeviceProof,
            _: RequestAudience,
            _: i64,
        ) -> AccountFuture<'_, Option<PasswordHash>> {
            Box::pin(async move {
                self.check(&proof)?;
                self.calls.lock().unwrap().push("credential".into());
                Ok(self.hash.clone())
            })
        }
    }

    fn service(fake: Arc<FakeOps>) -> SessionOps {
        let policy = AccountPolicy {
            account_origin: "https://account.example.test".into(),
            account_host: "account.example.test".into(),
            environment: "development".into(),
            require_email_verification: true,
            holdings: vec![HoldingOrigin {
                origin: "https://acme.example.test".into(),
                host: "acme.example.test".into(),
                audience: "holding:development:h001:acme.example.test".into(),
            }],
            products: vec![],
        };
        let auth = AccountAuthentication::new(
            policy,
            Arc::new(StubRepo),
            Arc::new(StubPasswords),
            Arc::new(FixedSecrets {
                counter: AtomicUsize::new(0),
            }),
            Arc::new(FixedClock),
        )
        .unwrap();
        SessionOps::new(Arc::new(auth), fake)
    }

    fn presented() -> PresentedSecrets {
        PresentedSecrets {
            browser: None,
            active: Some(OpaqueSecret::new(TOKEN.into()).unwrap()),
            saved: Vec::new(),
        }
    }

    fn hash() -> Option<PasswordHash> {
        PasswordHash::new(format!("$argon2id$v=19$m=19456,t=2,p=1${}", "a".repeat(64))).ok()
    }

    #[tokio::test]
    async fn revoke_session_digests_a_native_token() {
        let fake = Arc::new(FakeOps {
            authed: true,
            ..Default::default()
        });
        service(fake.clone())
            .revoke_session(&presented(), RequestAudience::Account, TOKEN)
            .await
            .unwrap();
        let mut hash = Sha256::new();
        hash.update(b"session");
        hash.update(TOKEN.as_bytes());
        let expected = hex::encode(hash.finalize());
        assert_eq!(*fake.target.lock().unwrap(), Some(expected));
    }

    #[tokio::test]
    async fn revoke_session_malformed_token_is_a_noop_target() {
        let fake = Arc::new(FakeOps {
            authed: true,
            ..Default::default()
        });
        service(fake.clone())
            .revoke_session(&presented(), RequestAudience::Account, "not a token")
            .await
            .unwrap();
        assert_eq!(*fake.target.lock().unwrap(), None);
        assert_eq!(*fake.calls.lock().unwrap(), vec!["revoke".to_owned()]);
    }

    #[tokio::test]
    async fn revoke_session_without_a_session_is_unauthorized() {
        let fake = Arc::new(FakeOps::default());
        let error = service(fake)
            .revoke_session(&presented(), RequestAudience::Account, TOKEN)
            .await
            .unwrap_err();
        assert_eq!(error.code, "UNAUTHORIZED");
    }

    #[tokio::test]
    async fn verify_password_accepts_only_the_matching_password() {
        let fake = Arc::new(FakeOps {
            authed: true,
            hash: hash(),
            ..Default::default()
        });
        let ops = service(fake);
        ops.verify_password(
            &presented(),
            RequestAudience::Account,
            "correct-password".into(),
        )
        .await
        .unwrap();
        let error = ops
            .verify_password(
                &presented(),
                RequestAudience::Account,
                "wrong-password".into(),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "INVALID_PASSWORD");
    }

    #[tokio::test]
    async fn verify_password_without_a_credential_is_invalid() {
        let fake = Arc::new(FakeOps {
            authed: true,
            ..Default::default()
        });
        let error = service(fake)
            .verify_password(
                &presented(),
                RequestAudience::Account,
                "correct-password".into(),
            )
            .await
            .unwrap_err();
        assert_eq!(error.code, "INVALID_PASSWORD");
    }

    #[tokio::test]
    async fn verify_password_empty_never_reaches_the_repository() {
        let fake = Arc::new(FakeOps {
            authed: true,
            hash: hash(),
            ..Default::default()
        });
        let error = service(fake.clone())
            .verify_password(&presented(), RequestAudience::Account, String::new())
            .await
            .unwrap_err();
        assert_eq!(error.code, "INVALID_PASSWORD");
        assert!(fake.calls.lock().unwrap().is_empty());
    }
}
