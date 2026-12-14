use crate::{
    application::account_ports::{
        AccountRepository, AuthenticationSecrets, CompleteSignIn, DeviceProof, DeviceSelection,
        PasswordHashing, ReserveSignIn,
    },
    domain::account_auth::{
        AccountPolicy, AccountUser, DeviceAccounts, EmailAddress, ListedSession,
        MAX_DEVICE_REVISION, OpaqueSecret, Password, RequestAudience, SecretPurpose,
        UserProfileUpdate, denied, unauthorized,
    },
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use std::sync::Arc;

pub struct PresentedSecrets {
    pub browser: Option<OpaqueSecret>,
    pub active: Option<OpaqueSecret>,
    pub saved: Vec<(String, OpaqueSecret)>,
}
impl PresentedSecrets {
    pub fn proof(&self, secrets: &dyn AuthenticationSecrets) -> DeviceProof {
        DeviceProof {
            browser: self
                .browser
                .as_ref()
                .map(|value| secrets.digest(SecretPurpose::DeviceBrowser, value)),
            active: self
                .active
                .as_ref()
                .map(|value| secrets.digest(SecretPurpose::Session, value)),
            saved: self
                .saved
                .iter()
                .map(|(handle, value)| {
                    (
                        handle.clone(),
                        secrets.digest(SecretPurpose::Session, value),
                    )
                })
                .collect(),
        }
    }
}
pub struct SignedIn {
    pub result: crate::application::account_ports::CompletedSignIn,
    pub browser_secret: Option<OpaqueSecret>,
    pub session_secret: OpaqueSecret,
    pub handle: String,
}
pub struct SelectedAccount {
    pub devices: DeviceAccounts,
    pub session_secret: OpaqueSecret,
}
pub struct InitializedDevice {
    pub devices: DeviceAccounts,
    pub browser_secret: Option<OpaqueSecret>,
}
/// BA `/update-user` result: the re-read user plus the presented active
/// secret, re-emitted as the session cookie exactly as BA
/// `setSessionCookie` refreshes it after `updateUser`.
pub struct UpdatedAccount {
    pub user: AccountUser,
    pub session_secret: OpaqueSecret,
}

pub struct AccountAuthentication {
    pub(crate) policy: AccountPolicy,
    pub(crate) repository: Arc<dyn AccountRepository>,
    pub(crate) passwords: Arc<dyn PasswordHashing>,
    pub(crate) secrets: Arc<dyn AuthenticationSecrets>,
    pub(crate) clock: Arc<dyn Clock + Send + Sync>,
}
impl AccountAuthentication {
    pub fn new(
        policy: AccountPolicy,
        repository: Arc<dyn AccountRepository>,
        passwords: Arc<dyn PasswordHashing>,
        secrets: Arc<dyn AuthenticationSecrets>,
        clock: Arc<dyn Clock + Send + Sync>,
    ) -> Result<Self, BusinessError> {
        policy.validate()?;
        Ok(Self {
            policy,
            repository,
            passwords,
            secrets,
            clock,
        })
    }
    pub async fn sign_in(
        &self,
        email: &str,
        password: String,
        presented: &PresentedSecrets,
        expected_revision: Option<i64>,
    ) -> Result<SignedIn, BusinessError> {
        let email = EmailAddress::new(email)?;
        let password = Password::sign_in(password)?;
        if expected_revision.is_some_and(|revision| !(0..=MAX_DEVICE_REVISION).contains(&revision))
        {
            return Err(BusinessError::invalid(
                "INVALID_DEVICE_REVISION",
                "Review your current saved accounts.",
            ));
        }
        let now = self.clock.now().get();
        let browser = self.secrets.issue()?;
        let nonce = self.secrets.issue()?;
        let proof = presented.proof(self.secrets.as_ref());
        let reservation = self
            .repository
            .reserve_sign_in(ReserveSignIn {
                proof: proof.clone(),
                candidate_browser: self.secrets.digest(SecretPurpose::DeviceBrowser, &browser),
                nonce: self.secrets.digest(SecretPurpose::Reservation, &nonce),
                email,
                expected_revision,
                now,
            })
            .await?;
        let verified = self
            .passwords
            .verify(
                password,
                reservation
                    .credential
                    .as_ref()
                    .map(|credential| credential.password_hash.clone()),
            )
            .await;
        let result = async {
            if !verified? {
                return Err(denied());
            }
            let credential = reservation
                .credential
                .clone()
                .filter(|credential| {
                    credential.can_authenticate(self.policy.require_email_verification)
                })
                .ok_or_else(denied)?;
            let session_secret = self.secrets.issue()?;
            let handle = self.secrets.identifier()?;
            let completed = self
                .repository
                .complete_sign_in(CompleteSignIn {
                    proof,
                    reservation: reservation.clone(),
                    credential,
                    session_id: self.secrets.identifier()?,
                    session_digest: self.secrets.digest(SecretPurpose::Session, &session_secret),
                    handle: handle.clone(),
                    now: self.clock.now().get(),
                })
                .await?;
            Ok(SignedIn {
                result: completed,
                browser_secret: (reservation.created_browser
                    || reservation.recovery_expires_at.is_some())
                .then_some(browser),
                session_secret,
                handle,
            })
        }
        .await;
        if result.is_err() {
            self.repository.release_sign_in(reservation).await?;
        }
        result
    }
    pub async fn initialize(
        &self,
        presented: &PresentedSecrets,
        expected_revision: Option<i64>,
    ) -> Result<InitializedDevice, BusinessError> {
        if expected_revision.is_some_and(|revision| !(0..=MAX_DEVICE_REVISION).contains(&revision))
        {
            return Err(BusinessError::invalid(
                "INVALID_DEVICE_REVISION",
                "Review your current saved accounts.",
            ));
        }
        let browser = self.secrets.issue()?;
        let (devices, created) = self
            .repository
            .initialize_device(
                presented.proof(self.secrets.as_ref()),
                self.secrets.digest(SecretPurpose::DeviceBrowser, &browser),
                expected_revision,
                self.clock.now().get(),
            )
            .await?;
        Ok(InitializedDevice {
            devices,
            browser_secret: created.then_some(browser),
        })
    }
    pub async fn select(
        &self,
        presented: &PresentedSecrets,
        handle: String,
        revision: i64,
    ) -> Result<SelectedAccount, BusinessError> {
        validate_selection(&handle, revision)?;
        if !presented
            .saved
            .iter()
            .any(|(candidate, _)| candidate == &handle)
        {
            return Err(denied());
        }
        let selected = self
            .repository
            .select_device(DeviceSelection {
                proof: presented.proof(self.secrets.as_ref()),
                handle: handle.clone(),
                expected_revision: revision,
                now: self.clock.now().get(),
            })
            .await?;
        let secret = presented
            .saved
            .iter()
            .find(|(candidate, token)| {
                candidate == &handle
                    && self.secrets.digest(SecretPurpose::Session, token) == selected.session_digest
            })
            .map(|(_, token)| token.clone())
            .ok_or_else(|| {
                BusinessError::new(
                    FailureKind::Unauthenticated,
                    "DEVICE_ACCOUNT_EXPIRED",
                    "This saved account expired. Sign in again.",
                )
            })?;
        Ok(SelectedAccount {
            devices: selected.devices,
            session_secret: secret,
        })
    }
    pub async fn devices(
        &self,
        presented: &PresentedSecrets,
    ) -> Result<DeviceAccounts, BusinessError> {
        self.repository
            .devices(
                presented.proof(self.secrets.as_ref()),
                self.clock.now().get(),
            )
            .await
    }
    pub async fn remove(
        &self,
        presented: &PresentedSecrets,
        handle: String,
        revision: i64,
    ) -> Result<DeviceAccounts, BusinessError> {
        validate_selection(&handle, revision)?;
        self.repository
            .remove_device(DeviceSelection {
                proof: presented.proof(self.secrets.as_ref()),
                handle,
                expected_revision: revision,
                now: self.clock.now().get(),
            })
            .await
    }
    pub async fn session(
        &self,
        presented: &PresentedSecrets,
        audience: RequestAudience,
    ) -> Result<Option<crate::domain::account_auth::AccountSession>, BusinessError> {
        self.repository
            .session(
                presented.proof(self.secrets.as_ref()),
                audience,
                self.clock.now().get(),
            )
            .await
    }
    pub async fn sign_out(
        &self,
        presented: &PresentedSecrets,
        audience: RequestAudience,
    ) -> Result<(), BusinessError> {
        self.repository
            .sign_out(
                presented.proof(self.secrets.as_ref()),
                audience,
                self.clock.now().get(),
            )
            .await
    }
    /// BA `/list-sessions` (`freshSessionMiddleware`): the repository
    /// resolves the presented session, refuses stale ones, and lists
    /// the user's unexpired sessions.
    pub async fn list_sessions(
        &self,
        presented: &PresentedSecrets,
        audience: RequestAudience,
    ) -> Result<Vec<ListedSession>, BusinessError> {
        self.repository
            .list_sessions(
                presented.proof(self.secrets.as_ref()),
                audience,
                self.clock.now().get(),
            )
            .await
    }
    /// BA `/update-user` (`sessionMiddleware`): only the active cookie
    /// authenticates, mirroring BA's session-cookie resolution; a
    /// saved-device proof alone never updates the profile here.
    pub async fn update_user(
        &self,
        presented: &PresentedSecrets,
        audience: RequestAudience,
        update: UserProfileUpdate,
    ) -> Result<UpdatedAccount, BusinessError> {
        update.validate()?;
        let session_secret = presented.active.clone().ok_or_else(unauthorized)?;
        let user = self
            .repository
            .update_user(
                presented.proof(self.secrets.as_ref()),
                audience,
                update,
                self.clock.now().get(),
            )
            .await?;
        Ok(UpdatedAccount {
            user,
            session_secret,
        })
    }
}

fn validate_selection(handle: &str, revision: i64) -> Result<(), BusinessError> {
    if !(0..=MAX_DEVICE_REVISION).contains(&revision) || !valid_handle(handle) {
        return Err(BusinessError::invalid(
            "INVALID_DEVICE_SELECTION",
            "Review your current saved accounts.",
        ));
    }
    Ok(())
}

/// Retained TS `handle` validator (`account-auth.ts`): a lowercase
/// UUIDv4 (`8-4-4-4-12` hex groups, version nibble `4`, variant
/// nibble `8`/`9`/`a`/`b`), exactly as `identifier()` mints handles.
fn valid_handle(handle: &str) -> bool {
    let bytes = handle.as_bytes();
    if bytes.len() != 36
        || bytes[8] != b'-'
        || bytes[13] != b'-'
        || bytes[18] != b'-'
        || bytes[23] != b'-'
        || bytes[14] != b'4'
        || !matches!(bytes[19], b'8' | b'9' | b'a' | b'b')
    {
        return false;
    }
    bytes.iter().enumerate().all(|(index, byte)| {
        matches!(index, 8 | 13 | 18 | 23) || matches!(byte, b'0'..=b'9' | b'a'..=b'f')
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        application::account_ports::{
            AccountFuture, CompletedSignIn, SelectedDevice, SignInReservation,
        },
        domain::account_auth::{AccountSession, AccountUser, HoldingOrigin, SecretDigest},
    };
    use erpx_platform_shared_server::public::TimestampMillis;
    use sha2::{Digest, Sha256};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    const HANDLE: &str = "00000000-0000-4000-8000-000000000001";
    const TOKEN: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn policy() -> AccountPolicy {
        AccountPolicy {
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
        }
    }

    struct FixedClock;
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(1_800_000_000_000)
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
            let next = (self.counter.fetch_add(1, Ordering::SeqCst) + 1) as u64;
            Ok(format!(
                "{:08x}-{:04x}-4{:03x}-{:04x}-{:012x}",
                next & 0xffff_ffff,
                (next >> 32) & 0xffff,
                (next >> 16) & 0xfff,
                ((next >> 8) & 0x3fff) | 0x8000,
                next & 0xffff_ffff_ffff
            ))
        }
    }

    struct ProbePasswords;
    impl PasswordHashing for ProbePasswords {
        fn hash(
            &self,
            _: Password,
        ) -> AccountFuture<'_, crate::domain::account_auth::PasswordHash> {
            Box::pin(async { Err(denied()) })
        }
        fn verify(
            &self,
            _: Password,
            _: Option<crate::domain::account_auth::PasswordHash>,
        ) -> AccountFuture<'_, bool> {
            Box::pin(async { Ok(false) })
        }
    }

    #[derive(Default)]
    struct ProbeRepository {
        reservations: AtomicUsize,
        initializes: AtomicUsize,
        selections: AtomicUsize,
        removals: AtomicUsize,
    }
    impl AccountRepository for ProbeRepository {
        fn reserve_sign_in(&self, input: ReserveSignIn) -> AccountFuture<'_, SignInReservation> {
            self.reservations.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                Ok(SignInReservation {
                    cookie: input.candidate_browser.clone(),
                    browser: input.candidate_browser,
                    recovery_expires_at: None,
                    original_revision: 0,
                    created_browser: true,
                    nonce: input.nonce,
                    credential: None,
                })
            })
        }
        fn complete_sign_in(&self, _: CompleteSignIn) -> AccountFuture<'_, CompletedSignIn> {
            Box::pin(async {
                Ok(CompletedSignIn {
                    session: AccountSession {
                        id: "session-1".into(),
                        user: AccountUser {
                            id: "user-1".into(),
                            name: "Synthetic User".into(),
                            email: "synthetic@example.test".into(),
                            email_verified: true,
                            image: None,
                        },
                        authenticated_at: 1_800_000_000_000,
                        expires_at: 1_800_000_000_000,
                    },
                    devices: DeviceAccounts::empty(),
                })
            })
        }
        fn release_sign_in(&self, _: SignInReservation) -> AccountFuture<'_, ()> {
            Box::pin(async { Ok(()) })
        }
        fn session(
            &self,
            _: DeviceProof,
            _: RequestAudience,
            _: i64,
        ) -> AccountFuture<'_, Option<crate::domain::account_auth::AccountSession>> {
            Box::pin(async { Ok(None) })
        }
        fn devices(&self, _: DeviceProof, _: i64) -> AccountFuture<'_, DeviceAccounts> {
            Box::pin(async { Ok(DeviceAccounts::empty()) })
        }
        fn initialize_device(
            &self,
            _: DeviceProof,
            _: SecretDigest,
            expected_revision: Option<i64>,
            _: i64,
        ) -> AccountFuture<'_, (DeviceAccounts, bool)> {
            self.initializes.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                Ok((
                    DeviceAccounts {
                        initialized: true,
                        revision: expected_revision.unwrap_or(0) + 1,
                        maximum: 5,
                        accounts: vec![],
                    },
                    true,
                ))
            })
        }
        fn select_device(&self, input: DeviceSelection) -> AccountFuture<'_, SelectedDevice> {
            self.selections.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                let digest = input
                    .proof
                    .saved
                    .iter()
                    .find(|(handle, _)| handle == &input.handle)
                    .map(|(_, digest)| digest.clone())
                    .expect("test presents the selected handle");
                Ok(SelectedDevice {
                    devices: DeviceAccounts {
                        initialized: true,
                        revision: input.expected_revision + 1,
                        maximum: 5,
                        accounts: vec![],
                    },
                    session_digest: digest,
                })
            })
        }
        fn remove_device(&self, _: DeviceSelection) -> AccountFuture<'_, DeviceAccounts> {
            self.removals.fetch_add(1, Ordering::SeqCst);
            Box::pin(async { Ok(DeviceAccounts::empty()) })
        }
        fn sign_out(&self, _: DeviceProof, _: RequestAudience, _: i64) -> AccountFuture<'_, ()> {
            Box::pin(async { Ok(()) })
        }
        fn list_sessions(
            &self,
            _: DeviceProof,
            _: RequestAudience,
            _: i64,
        ) -> AccountFuture<'_, Vec<ListedSession>> {
            Box::pin(async {
                Ok(vec![ListedSession::new(
                    "session-1".into(),
                    "user-1".into(),
                    1_800_043_200_000,
                    1_800_000_000_000,
                    1_800_000_000_000,
                    None,
                    None,
                )?])
            })
        }
        fn update_user(
            &self,
            _: DeviceProof,
            _: RequestAudience,
            update: UserProfileUpdate,
            _: i64,
        ) -> AccountFuture<'_, AccountUser> {
            self.removals.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                Ok(AccountUser {
                    id: "user-1".into(),
                    name: update.name.unwrap_or_else(|| "Synthetic User".into()),
                    email: "synthetic@example.test".into(),
                    email_verified: true,
                    image: update
                        .image
                        .unwrap_or(Some("https://example.test/a.png".into())),
                })
            })
        }
    }

    fn service(repository: Arc<ProbeRepository>) -> AccountAuthentication {
        AccountAuthentication::new(
            policy(),
            repository,
            Arc::new(ProbePasswords),
            Arc::new(FixedSecrets {
                counter: AtomicUsize::new(0),
            }),
            Arc::new(FixedClock),
        )
        .unwrap()
    }

    fn empty_presented() -> PresentedSecrets {
        PresentedSecrets {
            browser: None,
            active: None,
            saved: vec![],
        }
    }

    fn assert_error<T>(result: Result<T, BusinessError>, code: &str, message: &str) {
        let error = result.err().expect("expected the command to fail");
        assert_eq!(error.code, code);
        assert_eq!(error.message, message);
    }

    #[tokio::test]
    async fn account_auth_initialize_rejects_lossy_revision_before_repository() {
        for revision in [
            Some(-1),
            Some(MAX_DEVICE_REVISION + 1),
            Some(i64::MIN),
            Some(i64::MAX),
        ] {
            let repository = Arc::new(ProbeRepository::default());
            let service = service(repository.clone());
            assert_error(
                service.initialize(&empty_presented(), revision).await,
                "INVALID_DEVICE_REVISION",
                "Review your current saved accounts.",
            );
            assert_eq!(
                repository.initializes.load(Ordering::SeqCst),
                0,
                "{revision:?}"
            );
        }
        for revision in [None, Some(0), Some(MAX_DEVICE_REVISION)] {
            let repository = Arc::new(ProbeRepository::default());
            let service = service(repository.clone());
            let initialized = service
                .initialize(&empty_presented(), revision)
                .await
                .unwrap();
            assert!(initialized.devices.initialized);
            assert!(initialized.browser_secret.is_some());
            assert_eq!(
                repository.initializes.load(Ordering::SeqCst),
                1,
                "{revision:?}"
            );
        }
    }

    #[tokio::test]
    async fn account_auth_sign_in_rejects_lossy_revision_before_repository() {
        let repository = Arc::new(ProbeRepository::default());
        let service = service(repository.clone());
        assert_error(
            service
                .sign_in(
                    "synthetic@example.test",
                    "synthetic-password".into(),
                    &empty_presented(),
                    Some(MAX_DEVICE_REVISION + 1),
                )
                .await,
            "INVALID_DEVICE_REVISION",
            "Review your current saved accounts.",
        );
        assert_eq!(repository.reservations.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn account_auth_selection_rejects_non_ts_handles_before_repository() {
        for handle in [
            "11111111-1111-1111-1111-111111111111",
            "00000000-0000-4000-8000-00000000000A",
            "00000000-0000-4000-c000-000000000001",
            "00000000_0000_4000_8000_000000000001",
            "------------------------------------",
            "00000000-0000-4000-8000-00000000001g",
            "",
            "00000000-0000-4000-8000-0000000000011",
            "00000000-0000-4000-8000-00000000001",
        ] {
            let repository = Arc::new(ProbeRepository::default());
            let service = service(repository.clone());
            assert_error(
                service
                    .select(&empty_presented(), handle.to_string(), 1)
                    .await,
                "INVALID_DEVICE_SELECTION",
                "Review your current saved accounts.",
            );
            assert_error(
                service
                    .remove(&empty_presented(), handle.to_string(), 1)
                    .await,
                "INVALID_DEVICE_SELECTION",
                "Review your current saved accounts.",
            );
            assert_eq!(
                repository.selections.load(Ordering::SeqCst),
                0,
                "{handle:?}"
            );
            assert_eq!(repository.removals.load(Ordering::SeqCst), 0, "{handle:?}");
        }
        for revision in [-1, MAX_DEVICE_REVISION + 1] {
            let repository = Arc::new(ProbeRepository::default());
            let service = service(repository.clone());
            assert_error(
                service
                    .select(&empty_presented(), HANDLE.to_string(), revision)
                    .await,
                "INVALID_DEVICE_SELECTION",
                "Review your current saved accounts.",
            );
            assert_eq!(
                repository.selections.load(Ordering::SeqCst),
                0,
                "{revision}"
            );
        }
    }

    #[tokio::test]
    async fn account_auth_selection_accepts_the_ts_uuidv4_handle() {
        let repository = Arc::new(ProbeRepository::default());
        let service = service(repository.clone());
        let presented = PresentedSecrets {
            browser: None,
            active: None,
            saved: vec![(
                HANDLE.to_string(),
                OpaqueSecret::new(TOKEN.to_string()).unwrap(),
            )],
        };
        let selected = service
            .select(&presented, HANDLE.to_string(), 1)
            .await
            .unwrap();
        assert_eq!(selected.session_secret.expose(), TOKEN);
        assert_eq!(repository.selections.load(Ordering::SeqCst), 1);
        let removed = service
            .remove(&presented, HANDLE.to_string(), 2)
            .await
            .unwrap();
        assert!(!removed.initialized);
        assert_eq!(repository.removals.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn account_auth_list_sessions_delegates_proof_and_audience() {
        let repository = Arc::new(ProbeRepository::default());
        let service = service(repository);
        let listed = service
            .list_sessions(&empty_presented(), RequestAudience::Account)
            .await
            .unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "session-1");
        assert_eq!(listed[0].user_id, "user-1");
    }

    #[tokio::test]
    async fn account_auth_update_user_requires_active_secret_before_repository() {
        let repository = Arc::new(ProbeRepository::default());
        let service = service(repository.clone());
        let update = UserProfileUpdate {
            name: Some("Renamed".into()),
            image: None,
        };
        // No active cookie: BA `sessionMiddleware` refuses before any
        // profile write, and the repository must not be reached.
        assert_error(
            service
                .update_user(&empty_presented(), RequestAudience::Account, update.clone())
                .await,
            "UNAUTHORIZED",
            "Unauthorized",
        );
        assert_eq!(repository.removals.load(Ordering::SeqCst), 0);
        // An empty update is refused by domain validation first.
        let presented = PresentedSecrets {
            browser: None,
            active: Some(OpaqueSecret::new(TOKEN.to_string()).unwrap()),
            saved: vec![],
        };
        assert_error(
            service
                .update_user(
                    &presented,
                    RequestAudience::Account,
                    UserProfileUpdate {
                        name: None,
                        image: None,
                    },
                )
                .await,
            "BAD_REQUEST",
            "No fields to update",
        );
        assert_eq!(repository.removals.load(Ordering::SeqCst), 0);
        // Valid update returns the re-read user and the presented secret
        // for the BA session-cookie refresh.
        let updated = service
            .update_user(&presented, RequestAudience::Account, update)
            .await
            .unwrap();
        assert_eq!(updated.user.name, "Renamed");
        assert_eq!(updated.session_secret.expose(), TOKEN);
        assert_eq!(repository.removals.load(Ordering::SeqCst), 1);
    }
}
