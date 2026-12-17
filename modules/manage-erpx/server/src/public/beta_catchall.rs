//! Public owner-local beta catch-all routes (`GET beta/settings`,
//! `POST beta/feedback`, `POST beta/branches`, `POST beta/invitations`,
//! `POST beta/revoke`, `POST beta/billing`, plus the `/beta` GET/POST
//! dispatch fallthrough 404s) for composition binding.
pub use crate::adapters::beta_catchall::{
    BetaBillingLinkPort, BetaBillingPort, BetaBillingPortFuture, BetaCatchallBackend,
    BetaCatchallFuture, BetaCatchallTarget, BetaFilesPort, BetaFilesPortFuture,
    BetaInvitationIamPort, BetaInvitationMailPort, BetaInvitationMaterial, BetaInvitationRequest,
    BetaReportsPort, BetaReportsPortFuture, PgBetaBillingStatus, PgBetaCatchallBackend,
    PgBetaReports, PgBetaStorage, beta_catchall_router,
};
