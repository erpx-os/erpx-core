//! Stable public surface for the native guided-intake owner contract.
//!
//! Composition supplies the real reqwest AI transport through `GuidedIntakeAi`;
//! the owner keeps the wire shapes, validation and draft rules.

pub use crate::application::guided_intake::{
    ai_config_missing, ai_transport_failed, clean_draft, guided_intake_options, intake_fields,
    intake_missing, parse_model_content, parse_model_output, prepare_guided_intake,
    validate_proposal, CompleteGuidedIntake, GuidedIntakeAction, GuidedIntakeAi,
    GuidedIntakeAiFuture, GuidedIntakeAiRequest, GuidedIntakeAiResponse, GuidedIntakeOptions,
    GuidedIntakeRequest,
    GuidedIntakeResult,
    GuidedIntakeRuntime, IntakeGovernance, IntakeIntent, IntakeProvider, IntakeSource,
    InvocationOutcome, ModelOutput, PreviousIntake, PrepareInput, ValidatedProposal,
    MAX_CONTEXT_PATH_LENGTH, MAX_MESSAGE_LENGTH, MIN_MESSAGE_LENGTH,
};
pub use crate::adapters::guided_intake_http::{
    ai_http_client, fail_turn, read_previous, read_sources, ready_turn, request_quota_lock,
    reserve_turn, router, router_with_backends, sha256_hex, stage_guard,
    stage_statement, transport_available, GuidedIntakeBackend, GuidedIntakeHttpRequest,
    GuidedIntakeHttpTarget, GuidedIntakeTarget,
};
