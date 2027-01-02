//! Production Pg-backed Customer Portal signup backend.
//!
//! Composes the owner signup use case with its three production ports:
//! reservation/release on the Holding pool (the existing enrollment unit of
//! work), the Identity-Access invited-email credential on Control, and the
//! synchronous verification-email delivery over the reviewed portal email
//! port. Composition supplies pools, the signing secret, the credential
//! service and the email sender; no transport or policy fact lives here.
use crate::adapters::portal_enrollment::PgPortalEnrollmentCommand;
use crate::adapters::portal_invitation_email::{PortalEmail, PortalInvitationEmailPort};
use crate::adapters::portal_invitation_token::verify_invitation_token;
use crate::adapters::portal_signup_http::{
    PortalSignupHttpBackend, PortalSignupHttpFuture, PortalSignupHttpRequest,
};
use crate::application::portal_enrollment::{
    EnrollmentFuture, PortalSession, PortalSessionPort, release, reserve,
};
use crate::application::portal_signup::{
    PortalCredentialOutcome, PortalSignupCredentialInput, PortalSignupCredentialPort,
    PortalSignupOutcome, PortalSignupReservationPort, PortalVerificationDeliveryPort,
    PortalVerificationOutcome, signup,
};
use crate::domain::portal_enrollment::{
    SIGNUP_RETURN_PATH, SignupUser, invitation_unavailable, session_required,
};
use crate::domain::portal_invitation_delivery::{InvitationClaims, beta_email_body};
use erpx_commercial_server::public::purchases::PackageEnforcementMode;
use erpx_identity_access_server::public::{
    AccountCredentials, PortalSignupOutcome as IdentityPortalSignupOutcome,
};
use erpx_platform_runtime_server::public::postgres::{
    DatabasePool, PgTransactionError, PgUnitOfWork, TransactionOptions,
};
use erpx_platform_shared_server::public::{BusinessError, Clock, FailureKind};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::Arc;

pub const VERIFICATION_SUBJECT: &str = "Verify your ERPX email";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "CUSTOMER_PORTAL_ENROLLMENT_UNAVAILABLE",
        "The Customer Portal enrollment service is unavailable.",
    )
}

fn business(error: PgTransactionError<BusinessError>) -> BusinessError {
    match error {
        PgTransactionError::Business(error) => error,
        PgTransactionError::Persistence(_) => unavailable(),
    }
}

/// Reserve/release never read a session; this port fails closed if a future
/// owner step asks, instead of inventing an identity.
struct NeverSession;

impl PortalSessionPort for NeverSession {
    fn current<'a>(
        &'a mut self,
        _expected: Option<&'a PortalSession>,
    ) -> EnrollmentFuture<'a, PortalSession, BusinessError> {
        Box::pin(async { Err(session_required()) })
    }
}

/// Holding-pool reservation port over the existing enrollment unit.
pub struct PgPortalSignupReservations {
    holdings: BTreeMap<String, DatabasePool>,
    secret: String,
    clock: Arc<dyn Clock + Send + Sync>,
    mode: PackageEnforcementMode,
    production: bool,
}

impl PgPortalSignupReservations {
    pub fn new(
        holdings: BTreeMap<String, DatabasePool>,
        secret: String,
        clock: Arc<dyn Clock + Send + Sync>,
        mode: PackageEnforcementMode,
        production: bool,
    ) -> Self {
        Self {
            holdings,
            secret,
            clock,
            mode,
            production,
        }
    }

    fn pool(&self, holding_slug: &str) -> Result<DatabasePool, BusinessError> {
        self.holdings
            .get(holding_slug)
            .cloned()
            .ok_or_else(invitation_unavailable)
    }

    fn claims(&self, token: &str) -> Result<InvitationClaims, BusinessError> {
        if self.secret.is_empty() {
            return Err(invitation_unavailable());
        }
        verify_invitation_token(&self.secret, token).ok_or_else(invitation_unavailable)
    }
}

impl PortalSignupReservationPort for PgPortalSignupReservations {
    fn reserve<'a>(
        &'a self,
        token: &'a str,
    ) -> crate::application::portal_signup::PortalSignupFuture<
        'a,
        crate::domain::portal_enrollment::EnrollmentInvite,
    > {
        Box::pin(async move {
            let claims = self.claims(token)?;
            let pool = self.pool(&claims.holding_slug)?;
            let mode = self.mode;
            let production = self.production;
            let now = self.clock.now().get();
            let token = token.to_owned();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let claims = claims.clone();
                    let token = token.clone();
                    Box::pin(async move {
                        let mut session = NeverSession;
                        let mut command = PgPortalEnrollmentCommand::new(
                            connection,
                            &mut session,
                            mode,
                            production,
                        );
                        reserve(&mut command, &claims, &token, now).await
                    })
                })
                .await
                .map_err(business)
        })
    }

    fn release<'a>(
        &'a self,
        reservation: &'a crate::domain::portal_enrollment::EnrollmentReservation,
    ) -> crate::application::portal_signup::PortalSignupFuture<'a, ()> {
        Box::pin(async move {
            let pool = self.pool(&reservation.holding_slug)?;
            let mode = self.mode;
            let production = self.production;
            let reservation = reservation.clone();
            PgUnitOfWork::new(pool)
                .run::<_, BusinessError, _>(TransactionOptions::default(), move |connection| {
                    let reservation = reservation.clone();
                    Box::pin(async move {
                        let mut session = NeverSession;
                        let mut command = PgPortalEnrollmentCommand::new(
                            connection,
                            &mut session,
                            mode,
                            production,
                        );
                        release(&mut command, &reservation).await
                    })
                })
                .await
                .map_err(business)
        })
    }
}

/// Identity-Access invited-email credential port (Control pool inside the
/// supplied credential service).
pub struct IdentityPortalSignupCredentials {
    credentials: Arc<AccountCredentials>,
}

impl IdentityPortalSignupCredentials {
    pub fn new(credentials: Arc<AccountCredentials>) -> Self {
        Self { credentials }
    }
}

impl PortalSignupCredentialPort for IdentityPortalSignupCredentials {
    fn create<'a>(
        &'a self,
        input: PortalSignupCredentialInput,
    ) -> crate::application::portal_signup::PortalSignupFuture<'a, PortalCredentialOutcome> {
        Box::pin(async move {
            let outcome = self
                .credentials
                .sign_up_portal(
                    input.name,
                    &input.email,
                    input.password,
                    &input.portal_token,
                    Some(SIGNUP_RETURN_PATH),
                )
                .await?;
            Ok(match outcome {
                IdentityPortalSignupOutcome::Created {
                    user_id,
                    name,
                    email,
                    created_at,
                    verification_token,
                } => PortalCredentialOutcome::Created {
                    user: SignupUser::created(user_id, name, email.as_str().to_owned(), created_at),
                    verification_token,
                },
                IdentityPortalSignupOutcome::AlreadyExists => {
                    PortalCredentialOutcome::AlreadyExists
                }
                IdentityPortalSignupOutcome::Rejected {
                    status,
                    code,
                    message,
                } => PortalCredentialOutcome::Rejected {
                    status,
                    code,
                    message,
                },
            })
        })
    }
}

/// Exact Account origin or unconfigured; accepts only a bare scheme+host.
fn bare_origin(value: &str) -> Option<String> {
    let origin = value.trim().trim_end_matches('/');
    let host = origin
        .strip_prefix("https://")
        .or_else(|| origin.strip_prefix("http://"))?;
    if host.is_empty()
        || host.chars().count() > 512
        || host.bytes().any(|byte| {
            byte <= 0x20 || byte == 0x7f || matches!(byte, b'/' | b'?' | b'#' | b'@' | b'\\')
        })
    {
        return None;
    }
    Some(origin.to_owned())
}

/// `encodeURIComponent` wire rules, matching the Identity-Access mail owner.
fn component(value: &str) -> String {
    let mut result = String::with_capacity(value.len());
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric()
            || matches!(
                byte,
                b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')'
            )
        {
            result.push(byte as char);
        } else {
            result.push_str(&format!("%{byte:02X}"));
        }
    }
    result
}

fn delivery_key(email: &str, verification_token: &str) -> String {
    let mut digest = Sha256::new();
    digest.update(b"erpx-portal-verification-v1");
    digest.update([0]);
    digest.update(email.as_bytes());
    digest.update([0]);
    digest.update(verification_token.as_bytes());
    let hex: String = digest
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("erpx-portal-verification/{hex}")
}

/// Synchronous verification delivery over the reviewed portal email port.
/// `configured` mirrors the retained TS `RESEND_API_KEY`/`RESEND_FROM` gate:
/// composition derives it from that environment, this port only honors it.
pub struct PortalVerificationEmail {
    sender: Arc<dyn PortalInvitationEmailPort>,
    account_origin: Option<String>,
    configured: bool,
}

impl PortalVerificationEmail {
    pub fn new(
        sender: Arc<dyn PortalInvitationEmailPort>,
        account_origin: String,
        configured: bool,
    ) -> Self {
        Self {
            sender,
            account_origin: bare_origin(&account_origin),
            configured,
        }
    }

    fn url(&self, verification_token: &str, return_path: &str) -> Option<String> {
        let origin = self.account_origin.as_ref()?;
        Some(format!(
            "{origin}/api/auth/verify-email?token={}&callbackURL={}",
            component(verification_token),
            component(return_path)
        ))
    }
}

impl PortalVerificationDeliveryPort for PortalVerificationEmail {
    fn configured(&self) -> bool {
        self.configured && self.account_origin.is_some()
    }

    fn deliver<'a>(
        &'a self,
        email: &'a str,
        verification_token: &'a str,
        return_path: &'a str,
    ) -> crate::application::portal_signup::PortalSignupFuture<'a, PortalVerificationOutcome> {
        Box::pin(async move {
            if !self.configured() {
                return Ok(PortalVerificationOutcome::Failed);
            }
            let Some(url) = self.url(verification_token, return_path) else {
                return Ok(PortalVerificationOutcome::Failed);
            };
            let sent = self
                .sender
                .send(PortalEmail {
                    delivery_key: delivery_key(email, verification_token),
                    recipient: email.to_owned(),
                    subject: VERIFICATION_SUBJECT.to_owned(),
                    text: beta_email_body(VERIFICATION_SUBJECT, &url),
                })
                .await
                .is_ok();
            Ok(if sent {
                PortalVerificationOutcome::Sent
            } else {
                PortalVerificationOutcome::Failed
            })
        })
    }
}

/// The production signup backend: transport facts stay in
/// `portal_signup_http`; orchestration stays in `application::portal_signup`.
pub struct PortalSignupBackend<R, C, D> {
    reservations: R,
    credentials: C,
    delivery: D,
}

impl<R, C, D> PortalSignupBackend<R, C, D> {
    pub fn new(reservations: R, credentials: C, delivery: D) -> Self {
        Self {
            reservations,
            credentials,
            delivery,
        }
    }
}

pub type PgPortalSignupBackend = PortalSignupBackend<
    PgPortalSignupReservations,
    IdentityPortalSignupCredentials,
    PortalVerificationEmail,
>;

impl<R, C, D> PortalSignupHttpBackend for PortalSignupBackend<R, C, D>
where
    R: PortalSignupReservationPort,
    C: PortalSignupCredentialPort,
    D: PortalVerificationDeliveryPort,
{
    fn execute<'a>(
        &'a self,
        request: PortalSignupHttpRequest<'a>,
    ) -> PortalSignupHttpFuture<'a, PortalSignupOutcome> {
        Box::pin(async move {
            signup(
                &self.reservations,
                &self.credentials,
                &self.delivery,
                &request.command.token,
                &request.command.name,
                &request.command.password,
            )
            .await
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::adapters::portal_invitation_email::PortalEmailFuture;
    use crate::adapters::portal_invitation_token::invitation_token;
    use crate::adapters::portal_signup_http::PortalSignupHttpCommand;
    use crate::domain::portal_enrollment::{EnrollmentInvite, EnrollmentReservation};
    use crate::domain::portal_invitation_delivery::InvitationClaims;
    use erpx_identity_access_server::public::{
        AccountCredentialRepository, AccountCredentials, AccountFuture, AccountMailCryptography,
        AccountPolicy, AuthenticationSecrets, ChangeCredential, CreatedPortalCredential,
        CredentialProofKind, CredentialSnapshot, HoldingOrigin, OpaqueSecret, Password,
        PasswordHash, PreparedCredentialMail, ResetCredential, SecretDigest, SecretPurpose,
        SignUpCredential, VerifiedCredential, VerifyCredential,
    };
    use erpx_platform_runtime_server::public::http_support::HeaderMap;
    use erpx_platform_shared_server::public::TimestampMillis;
    use std::sync::Mutex;

    const NOW: i64 = 1_800_000_000_000;
    const SECRET: &str = "test-signing-secret";

    struct FixedClock;
    impl Clock for FixedClock {
        fn now(&self) -> TimestampMillis {
            TimestampMillis::new(NOW)
        }
    }

    #[derive(Default)]
    struct Recorder {
        sent: Arc<Mutex<Vec<PortalEmail>>>,
        fail: bool,
    }

    impl PortalInvitationEmailPort for Recorder {
        fn send<'a>(&'a self, email: PortalEmail) -> PortalEmailFuture<'a, ()> {
            self.sent.lock().unwrap().push(email);
            let fail = self.fail;
            Box::pin(async move { if fail { Err(unavailable()) } else { Ok(()) } })
        }
    }

    fn delivery(recorder: &Recorder, origin: &str, configured: bool) -> PortalVerificationEmail {
        PortalVerificationEmail::new(
            Arc::new(Recorder {
                sent: recorder.sent.clone(),
                fail: recorder.fail,
            }),
            origin.to_owned(),
            configured,
        )
    }

    #[tokio::test]
    async fn verification_email_builds_exact_link_and_key() {
        let recorder = Recorder::default();
        let port = delivery(&recorder, "https://account.example.test/", true);
        assert!(port.configured());
        let outcome = port
            .deliver(
                "invited@example.test",
                "tok+en/x=",
                "/customer-portal/enroll?verified=1",
            )
            .await
            .unwrap();
        assert_eq!(outcome, PortalVerificationOutcome::Sent);
        let sent = recorder.sent.lock().unwrap();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].recipient, "invited@example.test");
        assert_eq!(sent[0].subject, "Verify your ERPX email");
        assert_eq!(
            sent[0].text,
            "Verify your ERPX email\n\nhttps://account.example.test/api/auth/verify-email?token=tok%2Ben%2Fx%3D&callbackURL=%2Fcustomer-portal%2Fenroll%3Fverified%3D1\n\nIf you did not request this, you can ignore this email."
        );
        assert!(
            sent[0]
                .delivery_key
                .starts_with("erpx-portal-verification/")
        );
        assert_eq!(
            sent[0].delivery_key.len(),
            "erpx-portal-verification/".len() + 64
        );
        // Same token+email replays the same provider message; a new token differs.
        assert_eq!(
            delivery_key("invited@example.test", "tok+en/x="),
            sent[0].delivery_key
        );
        assert_ne!(
            delivery_key("invited@example.test", "other-token"),
            sent[0].delivery_key
        );
    }

    #[tokio::test]
    async fn verification_email_gate_and_failure_map_to_failed() {
        let recorder = Recorder {
            fail: true,
            ..Recorder::default()
        };
        let port = delivery(&recorder, "https://account.example.test", true);
        assert_eq!(
            port.deliver(
                "invited@example.test",
                "tok",
                "/customer-portal/enroll?verified=1"
            )
            .await
            .unwrap(),
            PortalVerificationOutcome::Failed
        );
        for (origin, configured) in [
            ("https://account.example.test", false),
            ("", true),
            ("account.example.test", true),
            ("https://account.example.test/path", true),
            ("https://user@account.example.test", true),
        ] {
            let port = delivery(&Recorder::default(), origin, configured);
            assert!(!port.configured(), "{origin} configured={configured}");
            assert_eq!(
                port.deliver("invited@example.test", "tok", "/x")
                    .await
                    .unwrap(),
                PortalVerificationOutcome::Failed
            );
        }
    }

    fn claims() -> InvitationClaims {
        InvitationClaims {
            invitation_id: "invite-1".into(),
            binding_id: "binding-1".into(),
            holding_slug: "acme".into(),
            generation: 1,
            expires_at: NOW + 3_600_000,
            key_version: 1,
        }
    }

    fn reservations() -> PgPortalSignupReservations {
        PgPortalSignupReservations::new(
            BTreeMap::new(),
            SECRET.to_owned(),
            Arc::new(FixedClock),
            PackageEnforcementMode::Disabled,
            false,
        )
    }

    #[tokio::test]
    async fn reservation_claims_and_pool_misses_fail_closed_without_db() {
        let reservations = reservations();
        // Unsigned / malformed tokens never name a Holding.
        let error = reservations
            .reserve("not-a-signed-token")
            .await
            .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_PORTAL_INVITATION_UNAVAILABLE");
        // A valid token for an unconfigured Holding fails the same way.
        let token = invitation_token(SECRET, &claims());
        let error = reservations.reserve(&token).await.unwrap_err();
        assert_eq!(error.code, "CUSTOMER_PORTAL_INVITATION_UNAVAILABLE");
        let error = reservations
            .release(&EnrollmentReservation {
                holding_slug: "acme".into(),
                binding_id: "binding-1".into(),
                invitation_id: "invite-1".into(),
                window_start: NOW,
            })
            .await
            .unwrap_err();
        assert_eq!(error.code, "CUSTOMER_PORTAL_INVITATION_UNAVAILABLE");
        // An empty signing secret verifies nothing.
        let reservations = PgPortalSignupReservations::new(
            BTreeMap::new(),
            String::new(),
            Arc::new(FixedClock),
            PackageEnforcementMode::Disabled,
            false,
        );
        assert_eq!(
            reservations.reserve(&token).await.unwrap_err().code,
            "CUSTOMER_PORTAL_INVITATION_UNAVAILABLE"
        );
    }

    struct FixedSecrets;
    impl AuthenticationSecrets for FixedSecrets {
        fn issue(&self) -> Result<OpaqueSecret, BusinessError> {
            Ok(OpaqueSecret::new("a".repeat(64)).unwrap())
        }
        fn digest(&self, _purpose: SecretPurpose, _secret: &OpaqueSecret) -> SecretDigest {
            SecretDigest::new("c".repeat(64)).unwrap()
        }
        fn identifier(&self) -> Result<String, BusinessError> {
            Ok("fixed-identifier".into())
        }
    }

    struct FakePasswords;
    impl erpx_identity_access_server::public::PasswordHashing for FakePasswords {
        fn hash(&self, _password: Password) -> AccountFuture<'_, PasswordHash> {
            Box::pin(async { Ok(PasswordHash::new("$argon2id$v=19$fake".into()).unwrap()) })
        }
        fn verify(
            &self,
            _password: Password,
            _expected: Option<PasswordHash>,
        ) -> AccountFuture<'_, bool> {
            Box::pin(async { Ok(true) })
        }
    }

    struct FakeMail;
    impl AccountMailCryptography for FakeMail {
        fn seal(
            &self,
            _proof_id: &str,
            _kind: CredentialProofKind,
            _account_origin: &str,
            _return_path: &str,
            _token: &OpaqueSecret,
        ) -> Result<String, BusinessError> {
            Ok("sealed".into())
        }
    }

    #[derive(Default)]
    struct FakeRepo {
        exists: bool,
        calls: Arc<Mutex<Vec<String>>>,
    }

    fn unavail<T>() -> Result<T, BusinessError> {
        Err(unavailable())
    }

    impl AccountCredentialRepository for FakeRepo {
        fn inspect_password_reset(&self, _t: SecretDigest, _n: i64) -> AccountFuture<'_, ()> {
            Box::pin(async { unavail() })
        }
        fn inspect_legacy_password_reset(&self, _t: String, _n: i64) -> AccountFuture<'_, ()> {
            Box::pin(async { unavail() })
        }
        fn request_mail(&self, _i: PreparedCredentialMail) -> AccountFuture<'_, ()> {
            Box::pin(async { unavail() })
        }
        fn reset_password(&self, _i: ResetCredential) -> AccountFuture<'_, ()> {
            Box::pin(async { unavail() })
        }
        fn verify_email(&self, _i: VerifyCredential) -> AccountFuture<'_, VerifiedCredential> {
            Box::pin(async { unavail() })
        }
        fn current_credential(
            &self,
            _p: erpx_identity_access_server::public::DeviceProof,
            _n: i64,
        ) -> AccountFuture<'_, CredentialSnapshot> {
            Box::pin(async { unavail() })
        }
        fn change_password(&self, _i: ChangeCredential) -> AccountFuture<'_, ()> {
            Box::pin(async { unavail() })
        }
        fn sign_up(&self, _i: SignUpCredential) -> AccountFuture<'_, ()> {
            Box::pin(async { unavail() })
        }
        fn sign_up_legal(&self, _i: SignUpCredential) -> AccountFuture<'_, ()> {
            Box::pin(async { unavail() })
        }
        fn sign_up_portal(
            &self,
            _i: SignUpCredential,
        ) -> AccountFuture<'_, Option<CreatedPortalCredential>> {
            self.calls.lock().unwrap().push("sign_up_portal".into());
            let exists = self.exists;
            Box::pin(async move {
                Ok((!exists).then(|| CreatedPortalCredential {
                    user_id: "usr_portal_fixture".into(),
                    created_at: NOW,
                }))
            })
        }
    }

    fn credentials(repo: Arc<FakeRepo>) -> IdentityPortalSignupCredentials {
        let service = AccountCredentials::new(
            AccountPolicy {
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
            },
            repo,
            Arc::new(FakePasswords),
            Arc::new(FixedSecrets),
            Arc::new(FakeMail),
            Arc::new(FixedClock),
        )
        .unwrap();
        IdentityPortalSignupCredentials::new(Arc::new(service))
    }

    fn input(password: &str) -> PortalSignupCredentialInput {
        PortalSignupCredentialInput {
            name: "Invited Customer".into(),
            email: "invited@example.test".into(),
            password: password.to_owned(),
            portal_token: "signed.portal.token".into(),
        }
    }

    #[tokio::test]
    async fn credential_adapter_maps_created_exists_and_rejected() {
        let repo = Arc::new(FakeRepo::default());
        let port = credentials(repo.clone());
        let outcome = port
            .create(input("fictional-password-2026!"))
            .await
            .unwrap();
        assert_eq!(
            outcome,
            PortalCredentialOutcome::Created {
                user: SignupUser::created(
                    "usr_portal_fixture".into(),
                    "Invited Customer".into(),
                    "invited@example.test".into(),
                    NOW,
                ),
                verification_token: "a".repeat(64),
            }
        );
        assert_eq!(repo.calls.lock().unwrap().as_slice(), ["sign_up_portal"]);

        let repo = Arc::new(FakeRepo {
            exists: true,
            ..FakeRepo::default()
        });
        let port = credentials(repo);
        assert_eq!(
            port.create(input("fictional-password-2026!"))
                .await
                .unwrap(),
            PortalCredentialOutcome::AlreadyExists
        );

        let repo = Arc::new(FakeRepo::default());
        let port = credentials(repo.clone());
        assert_eq!(
            port.create(input(&"a".repeat(129))).await.unwrap(),
            PortalCredentialOutcome::Rejected {
                status: 400,
                code: "PASSWORD_TOO_LONG".into(),
                message: "Password too long".into(),
            }
        );
        assert!(repo.calls.lock().unwrap().is_empty());
    }

    #[derive(Default)]
    struct FakeReservations {
        reserves: Arc<Mutex<usize>>,
    }

    impl PortalSignupReservationPort for FakeReservations {
        fn reserve<'a>(
            &'a self,
            _token: &'a str,
        ) -> crate::application::portal_signup::PortalSignupFuture<'a, EnrollmentInvite> {
            *self.reserves.lock().unwrap() += 1;
            Box::pin(async {
                Ok(EnrollmentInvite {
                    email: "invited@example.test".into(),
                    attempts: 1,
                    reservation: EnrollmentReservation {
                        holding_slug: "acme".into(),
                        binding_id: "binding-1".into(),
                        invitation_id: "invite-1".into(),
                        window_start: NOW,
                    },
                })
            })
        }
        fn release<'a>(
            &'a self,
            _reservation: &'a EnrollmentReservation,
        ) -> crate::application::portal_signup::PortalSignupFuture<'a, ()> {
            Box::pin(async { Ok(()) })
        }
    }

    struct FakeCredentials;
    impl PortalSignupCredentialPort for FakeCredentials {
        fn create<'a>(
            &'a self,
            _input: PortalSignupCredentialInput,
        ) -> crate::application::portal_signup::PortalSignupFuture<'a, PortalCredentialOutcome>
        {
            Box::pin(async {
                Ok(PortalCredentialOutcome::Created {
                    user: SignupUser::created(
                        "usr_portal_1".into(),
                        "Invited Customer".into(),
                        "invited@example.test".into(),
                        NOW,
                    ),
                    verification_token: "proof-token".into(),
                })
            })
        }
    }

    fn request(headers: &HeaderMap) -> PortalSignupHttpRequest<'_> {
        PortalSignupHttpRequest {
            host: "account.example.test",
            headers,
            command: PortalSignupHttpCommand {
                token: "signed.token".into(),
                name: "Invited Customer".into(),
                password: "fictional-password-2026!".into(),
            },
        }
    }

    #[tokio::test]
    async fn backend_executes_signup_and_unconfigured_mail_never_reserves() {
        let headers = HeaderMap::new();
        let recorder = Recorder::default();
        let reservations = FakeReservations::default();
        let backend = PortalSignupBackend::new(
            FakeReservations {
                reserves: reservations.reserves.clone(),
            },
            FakeCredentials,
            delivery(&recorder, "https://account.example.test", true),
        );
        let outcome = backend.execute(request(&headers)).await.unwrap();
        assert!(matches!(outcome, PortalSignupOutcome::Created { .. }));
        assert_eq!(*reservations.reserves.lock().unwrap(), 1);
        assert_eq!(recorder.sent.lock().unwrap().len(), 1);

        let reservations = FakeReservations::default();
        let backend = PortalSignupBackend::new(
            FakeReservations {
                reserves: reservations.reserves.clone(),
            },
            FakeCredentials,
            delivery(&Recorder::default(), "https://account.example.test", false),
        );
        let failure = backend.execute(request(&headers)).await.unwrap_err();
        assert!(matches!(
            failure,
            crate::application::portal_signup::PortalSignupFailure::Business(ref error)
                if error.code == "EMAIL_NOT_CONFIGURED"
        ));
        assert_eq!(*reservations.reserves.lock().unwrap(), 0);
    }
}
