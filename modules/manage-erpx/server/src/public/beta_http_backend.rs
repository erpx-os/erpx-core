//! Public production backend for the beta HTTP router
//! (`PgBetaHttpBackend`) and its composition sub-ports. Composition
//! binds the cross-owner ports from their owner crates or from the
//! owner-local `PgBeta*` implementations in `beta_http_owners`.
pub use crate::beta_feed::beta_http_backend::{
    BetaAgentReplyRetryPort, BetaAudiencePort, BetaBranchesPort, BetaHomePort, BetaHttpActor,
    BetaHttpPortFuture, BetaPostDraftsPort, BetaStaffPeoplePort, BetaSuggestionsPort,
    BetaTaskListPort, PgBetaBranches, PgBetaHttpBackend, beta_http_actor, workspace_base,
};
pub use crate::beta_feed::beta_http_owners::{
    BetaRecordSearchPort, PgBetaAgentRetry, PgBetaAudience, PgBetaPostDrafts, PgBetaStaffPeople,
    PgBetaSuggestions, PgBetaTaskList,
};
