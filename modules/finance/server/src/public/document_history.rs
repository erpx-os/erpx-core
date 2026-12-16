//! Owner-local PG implementation of the Finance document-history
//! capability gate (`requireFinanceDocumentHistory`).
//!
//! Composition calls `require_finance_document_history` on its
//! caller-held connection with an actor projection and a
//! `FinanceDocumentHistoryPorts` binding for the cross-owner gates
//! (enforcement mode, purchased accesses, capability checks,
//! current authority). The trait defaults fail loud, so an unbound
//! gate can never pass or fabricate an outcome. All owner-plan
//! reads execute the registered `finance_rd_document_history_*`
//! (and initial-stock marker/guard) plans verbatim.
pub use crate::adapters::document_history::{
    CommerceProof, FINANCE_DOCUMENT_FOUNDATIONS, FinanceCapabilityPurpose,
    FinanceDocumentHistoryActor, FinanceDocumentHistoryOutcome, FinanceDocumentHistoryPorts,
    FinanceDocumentKind, FinanceEnforcementMode, FinancePurchaseCodes, FinancePurchasedAccess,
    commerce_proofs, document_history_kind, require_finance_document_history,
};
