//! Native Agent ports consumed by the Operations guided-intake orchestration.
//! SQL and owner writes stay here; the caller owns the serializable connection.
pub use crate::guided_intake::adapters_guided_intake_ports::{
    AiProviderEnv, AiProviderFunding, AiProviderKind, AiProviderSnapshot, AiUsageStatement,
    AiUsageStatus,
    AssistantInvocationOutcome,
    AssistantInvocationTurn, GuidedIntakeActor, GuidedIntakeError, GuidedIntakeOwnerFuture,
    GuidedIntakeOwnerPorts, GuidedIntakeStatement, GuidedIntakeStatementKind,
    PgGuidedIntakeOwner, ResolvedAiEndpoint, THAI_HOTEL_AI_MOCK_MODEL,
    THAI_HOTEL_SIMULATION_SLUG, ai_snapshot_guard, ai_snapshot_guard_plan, ai_snapshot_holds,
    ai_usage_matches, ai_usage_statement, assistant_governance_context,
    assistant_governance_guards, assistant_governance_guards_plan, assistant_quota_guard,
    assistant_quota_guard_plan, assistant_quota_predicate_sql, assistant_rate_allows,
    assistant_rate_guard, assistant_rate_guard_plan, executive_generation_budget_available,
    lock_ai_provider_snapshot_sources, lock_ai_request_budget, record_assistant_invocation,
    resolve_ai_endpoint, resolve_ai_provider, validate_assistant_governance,
};
