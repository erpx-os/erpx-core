//! Native Customer Portal invitation enrollment policy.
//!
//! The signed token names one immutable invitation. Enrollment reserves a
//! one-hour attempt window, and acceptance binds exactly one verified portal
//! identity to the approved binding while retaining immutable evidence. No
//! database, clock or HTTP effect is reachable from this module.
use crate::domain::portal_invitation_delivery::InvitationClaims;
use erpx_platform_shared_server::public::{BusinessError, FailureKind};
use serde::{Deserialize, Serialize};

pub const ATTEMPT_WINDOW_MILLIS: i64 = 3_600_000;
pub const MAX_ATTEMPTS: i64 = 3;
pub const ACCEPT_REASON: &str = "Verified invited customer accepted this exact binding.";

fn unavailable() -> BusinessError {
    BusinessError::new(
        FailureKind::NotFound,
        "CUSTOMER_PORTAL_INVITATION_UNAVAILABLE",
        "This customer invitation is no longer available.",
    )
}

pub fn invitation_unavailable() -> BusinessError {
    unavailable()
}

pub fn session_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Unauthenticated,
        "CUSTOMER_PORTAL_SESSION_REQUIRED",
        "Sign in again to accept this invitation.",
    )
}

pub fn attempt_invalid() -> BusinessError {
    BusinessError::invalid(
        "CUSTOMER_PORTAL_ENROLLMENT_RESERVATION_INVALID",
        "Provide the exact in-flight enrollment reservation.",
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvitationMatch {
    pub invitation_id: String,
    pub binding_id: String,
    pub holding_slug: String,
    pub email: String,
    pub state: String,
    pub accepted_user_id: Option<String>,
    pub token_hash: String,
}

/// The exact in-flight reservation returned with the invite facts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnrollmentReservation {
    pub holding_slug: String,
    pub binding_id: String,
    pub invitation_id: String,
    pub window_start: i64,
}

impl EnrollmentReservation {
    pub fn validate(&self) -> Result<(), BusinessError> {
        let identifier = |value: &str| {
            !value.is_empty()
                && value.chars().count() <= 200
                && !value
                    .bytes()
                    .any(|byte| byte < 0x20 || byte == 0x7f || byte == b'/' || byte == b'\\')
        };
        if !identifier(&self.holding_slug)
            || !identifier(&self.binding_id)
            || !identifier(&self.invitation_id)
            || self.window_start < 0
        {
            return Err(attempt_invalid());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnrollmentInvite {
    pub email: String,
    pub attempts: i64,
    pub reservation: EnrollmentReservation,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AcceptedInvitation {
    pub binding_id: String,
    pub holding_slug: String,
    pub accepted: bool,
}

/// Claims must be live and self-consistent before any SQL.
pub fn require_live_claims(claims: &InvitationClaims, now: i64) -> Result<(), BusinessError> {
    let shaped = !claims.invitation_id.is_empty()
        && claims.invitation_id.chars().count() <= 200
        && !claims.binding_id.is_empty()
        && claims.binding_id.chars().count() <= 200
        && !claims.holding_slug.is_empty()
        && claims.holding_slug.chars().count() <= 100
        && claims.generation >= 1
        && claims.expires_at >= 1
        && claims.key_version == 1;
    if !shaped || claims.expires_at <= now {
        return Err(unavailable());
    }
    Ok(())
}

/// The exact live invitation for these claims. `actor_email` is required for
/// acceptance and omitted while reserving the attempt window.
pub fn require_accept_match(
    invite: Option<InvitationMatch>,
    claims: &InvitationClaims,
    holding_slug: &str,
    actor_email: Option<&str>,
    token_hash: &str,
) -> Result<InvitationMatch, BusinessError> {
    let Some(invite) = invite else {
        return Err(unavailable());
    };
    if invite.invitation_id != claims.invitation_id
        || invite.binding_id != claims.binding_id
        || invite.holding_slug != holding_slug
        || invite.holding_slug != claims.holding_slug
        || invite.token_hash != token_hash
        || !matches!(invite.state.as_str(), "sent" | "accepted")
        || actor_email
            .is_some_and(|email| invite.email.to_lowercase() != email.trim().to_lowercase())
    {
        return Err(unavailable());
    }
    Ok(invite)
}

/// A replayed acceptance is valid only for the same original identity.
pub fn require_replay_identity(
    invite: &InvitationMatch,
    user_id: &str,
    identity: Option<(&str, &str)>,
) -> Result<(), BusinessError> {
    let same = invite.accepted_user_id.as_deref() == Some(user_id)
        && identity.is_some_and(|(identity_user, identity_email)| {
            identity_user == user_id && identity_email.eq_ignore_ascii_case(&invite.email)
        });
    if !same {
        return Err(unavailable());
    }
    Ok(())
}

pub fn require_bound_identity(
    identity: Option<(&str, &str)>,
    user_id: &str,
    email: &str,
) -> Result<(), BusinessError> {
    if !identity.is_some_and(|(identity_user, identity_email)| {
        identity_user == user_id && identity_email.eq_ignore_ascii_case(email)
    }) {
        return Err(unavailable());
    }
    Ok(())
}

pub fn accepted_event_id(invitation_id: &str) -> String {
    format!("customer-portal-invitation-event-accepted:{invitation_id}")
}

/// Retained TS enroll route signup facts (verbatim codes/messages).
pub const SIGNUP_RETURN_PATH: &str = "/customer-portal/enroll?verified=1";
pub const RATE_LIMIT_CODE: &str = "INVITATION_RATE_LIMIT";
pub const RATE_LIMIT_MESSAGE: &str =
    "Too many attempts. Check the invited email or ask the sender to issue a new link.";
pub const VERIFICATION_DELIVERY_FAILED_CODE: &str = "VERIFICATION_EMAIL_DELIVERY_FAILED";
/// Verification send failed after the account was created (TS `failed` branch).
pub const VERIFICATION_CREATED_MESSAGE: &str = "Your account was created, but its verification email could not be sent. Use Resend verification email for the invited address.";
/// Account confirmed by the auth step but no verification send was attempted
/// (TS `response.ok && verification !== 'sent'`, e.g. better-auth's generic
/// duplicate response when the invited email already has an account).
pub const VERIFICATION_UNCONFIRMED_MESSAGE: &str = "Your account could not be confirmed by email. Request a fresh verification email for the invited address and try again.";

pub fn email_not_configured() -> BusinessError {
    BusinessError::new(
        FailureKind::Unavailable,
        "EMAIL_NOT_CONFIGURED",
        "Invitation account verification is not configured.",
    )
}

/// The TS route releases and rate-limits once attempts pass the cap.
pub fn attempts_exceeded(attempts: i64) -> bool {
    attempts > MAX_ATTEMPTS
}

/// Bounded deterministic UTC rendering of epoch millis (ISO-8601, `Z`).
fn iso_millis(value: i64) -> String {
    let seconds = value.div_euclid(1000);
    let millis = value.rem_euclid(1000);
    let (days, day_seconds) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // 1970-01-01 based civil conversion (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096).div_euclid(365);
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2).div_euclid(153);
    let day = doy - (153 * mp + 2).div_euclid(5) + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let (hour, minute, second) = (
        day_seconds / 3_600,
        (day_seconds % 3_600) / 60,
        day_seconds % 60,
    );
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

/// The better-auth sign-up `user` object for a freshly created portal account.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignupUser {
    pub id: String,
    pub name: String,
    pub email: String,
    pub email_verified: bool,
    pub image: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

impl SignupUser {
    pub fn created(id: String, name: String, email: String, created_at_millis: i64) -> Self {
        let stamp = iso_millis(created_at_millis);
        Self {
            id,
            name,
            email,
            email_verified: false,
            image: None,
            created_at: stamp.clone(),
            updated_at: stamp,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_signup_attempt_cap_matches_retained_ts_boundary() {
        // Retained TS: `attempts > 3` releases and answers 429.
        assert!(!attempts_exceeded(3));
        assert!(attempts_exceeded(4));
        assert_eq!(RATE_LIMIT_CODE, "INVITATION_RATE_LIMIT");
        assert_eq!(
            RATE_LIMIT_MESSAGE,
            "Too many attempts. Check the invited email or ask the sender to issue a new link."
        );
    }

    #[test]
    fn portal_signup_messages_match_retained_ts_route() {
        assert_eq!(
            VERIFICATION_DELIVERY_FAILED_CODE,
            "VERIFICATION_EMAIL_DELIVERY_FAILED"
        );
        assert_eq!(
            VERIFICATION_CREATED_MESSAGE,
            "Your account was created, but its verification email could not be sent. Use Resend verification email for the invited address."
        );
        assert_eq!(
            VERIFICATION_UNCONFIRMED_MESSAGE,
            "Your account could not be confirmed by email. Request a fresh verification email for the invited address and try again."
        );
        let error = email_not_configured();
        assert_eq!(error.kind, FailureKind::Unavailable);
        assert_eq!(error.code, "EMAIL_NOT_CONFIGURED");
        assert_eq!(
            error.message,
            "Invitation account verification is not configured."
        );
        assert_eq!(SIGNUP_RETURN_PATH, "/customer-portal/enroll?verified=1");
    }

    #[test]
    fn portal_signup_user_serializes_better_auth_shape() {
        let user = SignupUser::created(
            "usr_portal_1".into(),
            "Invited Customer".into(),
            "invited@example.test".into(),
            1_800_000_000_123,
        );
        let value = serde_json::to_value(&user).unwrap();
        assert_eq!(
            value,
            serde_json::json!({
                "id": "usr_portal_1",
                "name": "Invited Customer",
                "email": "invited@example.test",
                "emailVerified": false,
                "image": null,
                "createdAt": "2027-01-15T08:00:00.123Z",
                "updatedAt": "2027-01-15T08:00:00.123Z"
            })
        );
        assert_eq!(iso_millis(0), "1970-01-01T00:00:00.000Z");
    }
}
