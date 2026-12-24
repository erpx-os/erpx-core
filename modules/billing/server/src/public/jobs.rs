pub use crate::adapters::jobs_postgres::{PgBillingJobEvidence, PgBillingJobRepository};
pub use crate::application::BillingFuture;
pub use crate::application::jobs::{
    ATTENTION_ATTEMPTS, AddProviderLine, BillingJobEvidencePort, BillingJobFacts,
    BillingJobProcessor, BillingJobProviderPort, BillingJobRepository, ConcreteBillingJobProcessor,
    CreateProviderInvoice, CurrentCardFacts, DrainOutcome, JobAccountFacts, JobInvoiceFacts,
    JobInvoiceLine, JobProgress, MaskedCard, MirrorInvoiceFacts, ProviderFault,
    ProviderInvoiceSnapshot, SetupIntentSnapshot, drain_billing_jobs,
};

#[cfg(test)]
mod tests {
    use super::{BillingJobEvidencePort, PgBillingJobEvidence};

    fn assert_evidence<E: BillingJobEvidencePort>() {}

    #[test]
    fn public_evidence_export_implements_port() {
        assert_evidence::<PgBillingJobEvidence>();
    }
}
