//! Native Finance statutory tax-identity commands.
pub use crate::adapters::finance_tax_identity_command::{
    DecideTaxIdentity, PreparedTaxIdentity, PreparedTaxIdentityDecision, TaxIdentityCommandActor,
    TaxIdentityCommandFacts, TaxIdentityDecisionInput, TaxIdentityDecisionResult, TaxIdentityInput,
    TaxIdentityPrepareResult, TaxSignatureMetadata, TaxSignaturePort, decide_tax_identity,
    lock_finance_tax_identity_command_sources, prepare_tax_identity,
    validate_tax_identity_decision, validate_tax_identity_input,
};
