//! Native Customer Portal invitation signup use case.
//!
//! Orders the retained TS enroll-route orchestration exactly: native
//! reserve, the attempt cap, identity credential creation for the invited
//! email, verification-delivery outcome, and release on the same failure
//! branches. Each port step is its own transaction at composition (reserve
//! and release on the Holding pool, credential on Control), mirroring the
//! TS route's separate native reserve/release calls around `createAuth`.
use crate::domain::portal_enrollment::{
    EnrollmentInvite, EnrollmentReservation, SignupUser, attempts_exceeded, email_not_configured,
};
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use std::future::Future;
use std::pin::Pin;

pub type PortalSignupFuture<'a, T> =
    Pin<Box<dyn Future<Output = Result<T, BusinessError>> + Send + 'a>>;

/// The signed token's reserve/release steps (composition runs each on the
/// Holding pool through the existing enrollment use cases).
pub trait PortalSignupReservationPort: Send + Sync {
    fn reserve<'a>(&'a self, token: &'a str) -> PortalSignupFuture<'a, EnrollmentInvite>;
    fn release<'a>(&'a self, reservation: &'a EnrollmentReservation) -> PortalSignupFuture<'a, ()>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortalSignupCredentialInput {
    pub name: String,
    pub email: String,
    pub password: String,
    /// Exact portal invitation token; identity-access digests it only as the
    /// audit/idempotency source (never the staff `account_invitations` lookup).
    pub portal_token: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortalCredentialOutcome {
    /// Credential committed; deliver the raw verification proof token.
    Created {
        user: SignupUser,
        verification_token: String,
    },
    /// The invited email already has an account. Better-auth answers its
    /// generic duplicate 200 without attempting a send, which the TS route
    /// maps through the `response.ok && verification !== 'sent'` branch.
    AlreadyExists,
    /// Better-auth `BAD_REQUEST` parity (400 validation); no release.
    Rejected {
        status: u16,
        code: String,
        message: String,
    },
}

/// Identity-Access credential creation for the invited email only.
pub trait PortalSignupCredentialPort: Send + Sync {
    fn create<'a>(
        &'a self,
        input: PortalSignupCredentialInput,
    ) -> PortalSignupFuture<'a, PortalCredentialOutcome>;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PortalVerificationOutcome {
    Sent,
    Failed,
}

/// Verification-email delivery for the invited address (subject
/// `Verify your ERPX email`, link on the Account origin back to
/// [`crate::domain::portal_enrollment::SIGNUP_RETURN_PATH`]).
pub trait PortalVerificationDeliveryPort: Send + Sync {
    /// Mirrors the TS route's pre-reserve `RESEND_API_KEY`/`RESEND_FROM` gate.
    fn configured(&self) -> bool;
    fn deliver<'a>(
        &'a self,
        email: &'a str,
        verification_token: &'a str,
        return_path: &'a str,
    ) -> PortalSignupFuture<'a, PortalVerificationOutcome>;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortalSignupOutcome {
    /// Better-auth sign-up reply: HTTP 200 `{token: null, user}`.
    Created { user: SignupUser },
    /// 429 `INVITATION_RATE_LIMIT` (reservation already released).
    RateLimited,
    /// 503 `VERIFICATION_EMAIL_DELIVERY_FAILED` (reservation released).
    /// `created: true` is the TS `failed` branch (account exists, send
    /// failed); `false` is `response.ok && verification !== 'sent'`.
    VerificationDeliveryFailed { created: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PortalSignupFailure {
    /// Propagated owner error. `Unavailable` failures have already released
    /// the reservation (TS 5xx passthrough / catch branches); other kinds
    /// propagate without a release.
    Business(Box<BusinessError>),
    /// Better-auth rejected reply passthrough; reservation NOT released.
    Rejected {
        status: u16,
        code: String,
        message: String,
    },
}

impl From<BusinessError> for PortalSignupFailure {
    fn from(error: BusinessError) -> Self {
        Self::Business(Box::new(error))
    }
}

/// Signup: reserve, cap, create the invited credential, deliver verification,
/// and release on exactly the retained TS failure branches.
pub async fn signup<R, C, D>(
    reservations: &R,
    credentials: &C,
    delivery: &D,
    token: &str,
    name: &str,
    password: &str,
) -> Result<PortalSignupOutcome, PortalSignupFailure>
where
    R: PortalSignupReservationPort,
    C: PortalSignupCredentialPort,
    D: PortalVerificationDeliveryPort,
{
    // TS route checks mail configuration before reserving (no attempt spent).
    if !delivery.configured() {
        return Err(email_not_configured().into());
    }
    let invite = reservations.reserve(token).await?;
    let mut released = false;
    macro_rules! release {
        () => {
            if !released {
                reservations.release(&invite.reservation).await?;
                released = true;
            }
        };
    }
    if attempts_exceeded(invite.attempts) {
        release!();
        return Ok(PortalSignupOutcome::RateLimited);
    }
    let created = match credentials
        .create(PortalSignupCredentialInput {
            name: name.to_owned(),
            email: invite.email.clone(),
            password: password.to_owned(),
            portal_token: token.to_owned(),
        })
        .await
    {
        Ok(outcome) => outcome,
        Err(error) => {
            // TS catch / 5xx passthrough: release, then propagate.
            if error.kind == FailureKind::Unavailable {
                release!();
            }
            return Err(error.into());
        }
    };
    match created {
        PortalCredentialOutcome::Rejected {
            status,
            code,
            message,
        } => Err(PortalSignupFailure::Rejected {
            status,
            code,
            message,
        }),
        PortalCredentialOutcome::AlreadyExists => {
            release!();
            Ok(PortalSignupOutcome::VerificationDeliveryFailed { created: false })
        }
        PortalCredentialOutcome::Created {
            user,
            verification_token,
        } => {
            // The TS tracker records a rejected send as `failed`, never as a
            // thrown route error, so a port error is the `Failed` outcome.
            let sent = matches!(
                delivery
                    .deliver(
                        &invite.email,
                        &verification_token,
                        crate::domain::portal_enrollment::SIGNUP_RETURN_PATH,
                    )
                    .await,
                Ok(PortalVerificationOutcome::Sent)
            );
            if !sent {
                release!();
                return Ok(PortalSignupOutcome::VerificationDeliveryFailed { created: true });
            }
            Ok(PortalSignupOutcome::Created { user })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::portal_enrollment::EnrollmentReservation;
    use std::sync::{Arc, Mutex};

    const NOW: i64 = 1_800_000_000_000;

    fn invite(attempts: i64) -> EnrollmentInvite {
        EnrollmentInvite {
            email: "invited@example.test".into(),
            attempts,
            reservation: EnrollmentReservation {
                holding_slug: "acme".into(),
                binding_id: "binding-1".into(),
                invitation_id: "invite-1".into(),
                window_start: NOW,
            },
        }
    }

    fn user() -> SignupUser {
        SignupUser::created(
            "usr_portal_1".into(),
            "Invited Customer".into(),
            "invited@example.test".into(),
            NOW,
        )
    }

    #[derive(Default)]
    struct Recorder {
        releases: Arc<Mutex<Vec<EnrollmentReservation>>>,
        creates: Arc<Mutex<Vec<PortalSignupCredentialInput>>>,
        delivers: Arc<Mutex<Vec<(String, String, String)>>>,
    }

    struct FakeReservations {
        attempts: i64,
        recorder: Recorder,
    }
    impl PortalSignupReservationPort for FakeReservations {
        fn reserve<'a>(&'a self, _token: &'a str) -> PortalSignupFuture<'a, EnrollmentInvite> {
            Box::pin(async move { Ok(invite(self.attempts)) })
        }
        fn release<'a>(
            &'a self,
            reservation: &'a EnrollmentReservation,
        ) -> PortalSignupFuture<'a, ()> {
            let recorder = self.recorder.clone();
            Box::pin(async move {
                recorder.releases.lock().unwrap().push(reservation.clone());
                Ok(())
            })
        }
    }
    impl Clone for Recorder {
        fn clone(&self) -> Self {
            Self {
                releases: Arc::clone(&self.releases),
                creates: Arc::clone(&self.creates),
                delivers: Arc::clone(&self.delivers),
            }
        }
    }

    struct FakeCredentials {
        outcome: Result<PortalCredentialOutcome, BusinessError>,
        recorder: Recorder,
    }
    impl PortalSignupCredentialPort for FakeCredentials {
        fn create<'a>(
            &'a self,
            input: PortalSignupCredentialInput,
        ) -> PortalSignupFuture<'a, PortalCredentialOutcome> {
            self.recorder.creates.lock().unwrap().push(input);
            let outcome = self.outcome.clone();
            Box::pin(async move { outcome })
        }
    }

    struct FakeDelivery {
        configured: bool,
        outcome: Result<PortalVerificationOutcome, BusinessError>,
        recorder: Recorder,
    }
    impl PortalVerificationDeliveryPort for FakeDelivery {
        fn configured(&self) -> bool {
            self.configured
        }
        fn deliver<'a>(
            &'a self,
            email: &'a str,
            verification_token: &'a str,
            return_path: &'a str,
        ) -> PortalSignupFuture<'a, PortalVerificationOutcome> {
            self.recorder.delivers.lock().unwrap().push((
                email.to_owned(),
                verification_token.to_owned(),
                return_path.to_owned(),
            ));
            let outcome = self.outcome.clone();
            Box::pin(async move { outcome })
        }
    }

    fn parts(
        attempts: i64,
        credential: Result<PortalCredentialOutcome, BusinessError>,
        delivery: Result<PortalVerificationOutcome, BusinessError>,
    ) -> (Recorder, FakeReservations, FakeCredentials, FakeDelivery) {
        let recorder = Recorder::default();
        (
            recorder.clone(),
            FakeReservations {
                attempts,
                recorder: recorder.clone(),
            },
            FakeCredentials {
                outcome: credential,
                recorder: recorder.clone(),
            },
            FakeDelivery {
                configured: true,
                outcome: delivery,
                recorder,
            },
        )
    }

    fn created() -> Result<PortalCredentialOutcome, BusinessError> {
        Ok(PortalCredentialOutcome::Created {
            user: user(),
            verification_token: "proof-token".into(),
        })
    }

    #[tokio::test]
    async fn portal_signup_happy_path_creates_and_sends_without_release() {
        let (recorder, reservations, credentials, delivery) =
            parts(1, created(), Ok(PortalVerificationOutcome::Sent));
        let outcome = signup(
            &reservations,
            &credentials,
            &delivery,
            "signed.token",
            "Invited Customer",
            "fictional-password-2026!",
        )
        .await
        .unwrap();
        assert_eq!(outcome, PortalSignupOutcome::Created { user: user() });
        assert!(recorder.releases.lock().unwrap().is_empty());
        let creates = recorder.creates.lock().unwrap();
        assert_eq!(creates.len(), 1);
        assert_eq!(creates[0].email, "invited@example.test");
        assert_eq!(creates[0].portal_token, "signed.token");
        assert_eq!(
            recorder.delivers.lock().unwrap().as_slice(),
            [(
                "invited@example.test".to_owned(),
                "proof-token".to_owned(),
                "/customer-portal/enroll?verified=1".to_owned()
            )]
        );
    }

    #[tokio::test]
    async fn portal_signup_past_attempt_cap_releases_and_rate_limits_before_auth() {
        let (recorder, reservations, credentials, delivery) =
            parts(4, created(), Ok(PortalVerificationOutcome::Sent));
        let outcome = signup(
            &reservations,
            &credentials,
            &delivery,
            "signed.token",
            "Invited Customer",
            "fictional-password-2026!",
        )
        .await
        .unwrap();
        assert_eq!(outcome, PortalSignupOutcome::RateLimited);
        assert_eq!(recorder.releases.lock().unwrap().len(), 1);
        assert!(recorder.creates.lock().unwrap().is_empty());
        assert!(recorder.delivers.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn portal_signup_delivery_failure_releases_with_created_branch() {
        let (recorder, reservations, credentials, delivery) = parts(
            1,
            created(),
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "EMAIL_DELIVERY_FAILED",
                "provider down",
            )),
        );
        let outcome = signup(
            &reservations,
            &credentials,
            &delivery,
            "signed.token",
            "Invited Customer",
            "fictional-password-2026!",
        )
        .await
        .unwrap();
        assert_eq!(
            outcome,
            PortalSignupOutcome::VerificationDeliveryFailed { created: true }
        );
        assert_eq!(recorder.releases.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn portal_signup_already_exists_releases_with_unconfirmed_branch() {
        let (recorder, reservations, credentials, delivery) = parts(
            2,
            Ok(PortalCredentialOutcome::AlreadyExists),
            Ok(PortalVerificationOutcome::Sent),
        );
        let outcome = signup(
            &reservations,
            &credentials,
            &delivery,
            "signed.token",
            "Invited Customer",
            "fictional-password-2026!",
        )
        .await
        .unwrap();
        assert_eq!(
            outcome,
            PortalSignupOutcome::VerificationDeliveryFailed { created: false }
        );
        assert_eq!(recorder.releases.lock().unwrap().len(), 1);
        assert!(recorder.delivers.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn portal_signup_rejected_keeps_reservation_and_attempt() {
        let (recorder, reservations, credentials, delivery) = parts(
            3,
            Ok(PortalCredentialOutcome::Rejected {
                status: 400,
                code: "PASSWORD_TOO_LONG".into(),
                message: "Password too long".into(),
            }),
            Ok(PortalVerificationOutcome::Sent),
        );
        let failure = signup(
            &reservations,
            &credentials,
            &delivery,
            "signed.token",
            "Invited Customer",
            "fictional-password-2026!",
        )
        .await
        .unwrap_err();
        assert_eq!(
            failure,
            PortalSignupFailure::Rejected {
                status: 400,
                code: "PASSWORD_TOO_LONG".into(),
                message: "Password too long".into()
            }
        );
        assert!(recorder.releases.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn portal_signup_unavailable_credential_releases_and_propagates() {
        let (recorder, reservations, credentials, delivery) = parts(
            1,
            Err(BusinessError::new(
                FailureKind::Unavailable,
                "CUSTOMER_PORTAL_ENROLLMENT_UNAVAILABLE",
                "down",
            )),
            Ok(PortalVerificationOutcome::Sent),
        );
        let failure = signup(
            &reservations,
            &credentials,
            &delivery,
            "signed.token",
            "Invited Customer",
            "fictional-password-2026!",
        )
        .await
        .unwrap_err();
        assert!(matches!(
            failure,
            PortalSignupFailure::Business(ref error) if error.kind == FailureKind::Unavailable
        ));
        assert_eq!(recorder.releases.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn portal_signup_without_mail_config_never_reserves() {
        let (recorder, reservations, credentials, mut delivery) =
            parts(1, created(), Ok(PortalVerificationOutcome::Sent));
        delivery.configured = false;
        let failure = signup(
            &reservations,
            &credentials,
            &delivery,
            "signed.token",
            "Invited Customer",
            "fictional-password-2026!",
        )
        .await
        .unwrap_err();
        assert!(matches!(
            failure,
            PortalSignupFailure::Business(ref error) if error.code == "EMAIL_NOT_CONFIGURED"
        ));
        assert!(recorder.releases.lock().unwrap().is_empty());
        assert!(recorder.creates.lock().unwrap().is_empty());
    }
}
