//! Public owner port for the account-host enrollment continuation.
//!
//! Composition verifies the central account (`ContinuationAuthority`),
//! assembles the existing `PgPortalEnrollmentRecheck` read, supplies
//! the legal-portal handoff and mounts `legal_enrollment_continue_request`
//! on the account-host `GET /legal-portal/continue` page route; this
//! owner never resolves a session or a product origin itself.

pub use crate::adapters::legal_enrollment_continuation::{
    LaunchPathHandoff, PortalContinuationAuthority, ProductOriginHandoff,
};
pub use crate::adapters::legal_enrollment_continuation_http::{
    ContinuationPageConfig, continuation_page_router,
};
pub use crate::application::legal_enrollment_continuation::{
    ContinuationAuthority, ContinuationHandoff, ContinuationOutcome, ContinuationRequest,
    ContinuationVerified, legal_enrollment_continue_request,
};
pub use crate::domain::legal_enrollment_continuation::{
    CONTINUATION_PATH, ContinuationReturn, LAUNCH_PATH, LOGIN_PATH, bare_origin, launch_path,
    login_url, parse_return, safe_path,
};
