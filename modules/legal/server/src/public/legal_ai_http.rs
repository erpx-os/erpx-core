//! Native Legal AI HTTP contract (`ai.generate`, `ai.apply`).
//!
//! Composition mounts the router (or supplies the service to the catch-all
//! dispatcher), resolves the normal Account session to
//! `LegalAuxiliaryActor`, and calls `execute_ai` on the serializable
//! Holding transaction unit.
pub use crate::adapters::legal_http_ai::{
    AI_BODY_LIMIT, LegalAiActorFuture, LegalAiCommandReply, LegalAiHttpBackend,
    LegalAiHttpCommandRequest, LegalAiHttpFuture, LegalAiHttpService, LegalAiHttpSessionRequest,
    LegalAiHttpTarget, legal_ai_router,
};
pub use crate::adapters::postgres_legal_ai::{
    PgLegalAi, execute_ai, legal_ai, legal_ai_business_error,
};
pub use crate::application::legal_ai::{
    AI_APPLY_OPERATION, AI_QUEUE_OPERATION, LegalAiCommand, LegalAiPorts, ProposedAi,
    execute_ai_apply_command, execute_ai_queue_command, parse_ai_command,
};
