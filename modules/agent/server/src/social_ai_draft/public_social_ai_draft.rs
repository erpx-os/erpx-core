//! Production Social AI draft port for the collaboration
//! `POST /posts/{id}/ai-drafts` execution. Composition adapts
//! `PgSocialAiDraftPort` to the collaboration `BetaAiDraftPort`
//! contract and binds the generator (composition AI transport) and
//! cross-owner phase port; see the adapter module docs.
pub use crate::social_ai_draft::adapters_social_ai_draft::{
    AI_DRAFT_CAPTURE_ACTOR, AI_DRAFT_CAPTURE_PROVIDER, AI_DRAFT_FAIL, AI_DRAFT_FINISH,
    AI_DRAFT_PREPARE, AI_USAGE_FAIL, AI_USAGE_FINISH, AI_USAGE_RESERVE, PgSocialAiDraftPort,
    SocialAiDraftActor, SocialAiDraftContext, SocialAiDraftFuture, SocialAiDraftGenerator,
    SocialAiDraftKind, SocialAiDraftOwnerPort, SocialAiDraftPhase, SocialAiDraftRun,
    SocialAiDraftStatement, SocialAiStaffPerson,
    classify_resolve, draft_reply, env_endpoint, prepare_values, provider_failure,
    quota_guard_statement, reserve_failure, social_gateway_scope, social_output_messages,
    with_social_gateway_scope,
};
