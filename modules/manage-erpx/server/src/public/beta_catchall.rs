//! Public owner-local beta catch-all routes (`GET beta/settings`,
//! `POST beta/feedback`) for composition binding.
pub use crate::adapters::beta_catchall::{
    BetaBillingPort, BetaBillingPortFuture, BetaCatchallBackend, BetaCatchallFuture,
    BetaCatchallTarget, BetaFilesPort, BetaFilesPortFuture, BetaReportsPort,
    BetaReportsPortFuture, PgBetaCatchallBackend, beta_catchall_router,
};
