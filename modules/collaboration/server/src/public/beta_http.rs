//! Native beta read ingress (`home`/`task`/`task-source`/`ai-drafts`).
//! Composition mounts [`beta_router`] with [`PgBetaBackend`] targets; the
//! `ai-drafts` execution stays fail-closed until composition binds a
//! [`BetaAiDraftPort`] (see [`PgBetaBackend::with_ai_port`]).
pub const CONTRACT_VERSION: &str = "collaboration.beta.http.v1";

pub use crate::adapters::beta_http::{
    BetaActor, BetaAiDraftRequest, BetaBackend, BetaFuture, BetaHomeRequest, BetaHttpState,
    BetaHttpTarget, BetaTaskRequest, BetaTaskSourceRequest, beta_router,
};
pub use crate::adapters::beta_pg::{
    BetaAiDraftContext, BetaAiDraftPort, BetaAiDraftRun, BetaAiStaffPerson, BetaTaskCreator,
    BetaTaskCreatorFuture, PgBetaBackend,
};
pub use crate::domain::beta_reads::{
    AiDraftKind, AiDraftRequest, BetaHomeFilter, BetaHomeQuery, ReadScope, ScopeModes,
    assemble_snapshot, existing_task_response, normalize_comment_ids, parse_ai_request,
    parse_home_query, parse_task_source_query, read_scope, resolve_scope_mode,
    serialize_sources,
};
pub use crate::adapters::beta_ai_draft_adapter::AgentBetaAiDraftPort;
