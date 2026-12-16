//! Native Finance AI generation/scan background loops.
pub use crate::adapters::finance_ai_loop::{
    AiClaimedProposal, AiExpenseSource, AiGeneration, AiLoopPorts, AiRunOutcome, FinanceAiLoopPort,
    drain_finance_ai, run_finance_ai, scan_finance_ai, validate_ai_generation_result,
};
