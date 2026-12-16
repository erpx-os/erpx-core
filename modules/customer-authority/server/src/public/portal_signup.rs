//! Native Customer Portal invitation signup interface.
//!
//! Composition supplies the reserve/release steps on the Holding pool, the
//! Identity-Access credential creation on Control, and the verification
//! delivery sender; this owner orders them exactly as the retained TS enroll
//! route did (reserve, attempt cap, invited-email credential, delivery
//! outcome, release-on-failure branches).
pub use crate::adapters::portal_signup::{
    IdentityPortalSignupCredentials, PgPortalSignupBackend, PgPortalSignupReservations,
    PortalSignupBackend, PortalVerificationEmail, VERIFICATION_SUBJECT,
};
pub use crate::adapters::portal_signup_http::{
    PortalSignupHttpBackend, PortalSignupHttpCommand, PortalSignupHttpFuture,
    PortalSignupHttpRequest, PortalSignupHttpTarget, portal_signup_http_router,
};
pub use crate::application::portal_signup::{
    PortalCredentialOutcome, PortalSignupCredentialInput, PortalSignupCredentialPort,
    PortalSignupFailure, PortalSignupFuture, PortalSignupOutcome, PortalSignupReservationPort,
    PortalVerificationDeliveryPort, PortalVerificationOutcome, signup,
};
pub use crate::domain::portal_enrollment::{
    RATE_LIMIT_CODE, RATE_LIMIT_MESSAGE, SIGNUP_RETURN_PATH, SignupUser,
    VERIFICATION_CREATED_MESSAGE, VERIFICATION_DELIVERY_FAILED_CODE,
    VERIFICATION_UNCONFIRMED_MESSAGE,
};
