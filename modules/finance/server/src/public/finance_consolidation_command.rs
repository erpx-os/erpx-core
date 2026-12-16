//! Native Finance group-consolidation commands.
pub use crate::adapters::finance_consolidation_command::{
    ConsolidationCommandActor, ConsolidationCommandFacts, ConsolidationDecisionInput,
    ConsolidationEliminationDecisionRequest, ConsolidationEliminationDecisionResult,
    ConsolidationEliminationInput, ConsolidationEliminationResult, ConsolidationRateInput,
    ConsolidationRunDecisionRequest, ConsolidationRunDecisionResult, ConsolidationRunInput,
    ConsolidationRunResult, PreparedConsolidationDecision,
    PreparedConsolidationRun, PreparedElimination, create_consolidation_elimination,
    create_consolidation_run, decide_consolidation_elimination, decide_consolidation_run,
    lock_finance_consolidation_command_sources, validate_consolidation_decision,
    validate_elimination_input, validate_run_input,
};
