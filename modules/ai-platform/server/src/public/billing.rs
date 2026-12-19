pub use crate::adapters::billing::{FileStore, MemoryStore};
pub use crate::application::billing::BillingStore;
pub use crate::domain::billing::{
    BillingAttribution, BillingError, EvalRecord, ExtensionAttribution,
    ExtensionProviderAttribution, ProviderAttribution, ProviderClass, ProviderClassAttribution,
    StatementRecord, Totals, UsageRecord,
};

pub fn attribute_usage(
    usage: &[UsageRecord],
    evals: &[EvalRecord],
) -> Result<BillingAttribution, BillingError> {
    crate::application::billing::BillingService::attribute(usage, evals)
}

pub fn attribute_reconciled(
    usage: &[UsageRecord],
    evals: &[EvalRecord],
    statements: &[StatementRecord],
) -> Result<BillingAttribution, BillingError> {
    crate::domain::billing::attribute_reconciled(usage, evals, statements)
}

pub fn record_usage<S: BillingStore>(
    store: &mut S,
    tenant_id: &str,
    records: &[UsageRecord],
) -> Result<(), BillingError> {
    crate::application::billing::BillingService::record_usage(store, tenant_id, records)
}

pub fn record_evals<S: BillingStore>(
    store: &mut S,
    tenant_id: &str,
    records: &[EvalRecord],
) -> Result<(), BillingError> {
    crate::application::billing::BillingService::record_evals(store, tenant_id, records)
}

pub fn record_statements<S: BillingStore>(
    store: &mut S,
    tenant_id: &str,
    records: &[StatementRecord],
) -> Result<(), BillingError> {
    crate::application::billing::BillingService::record_statements(store, tenant_id, records)
}

pub fn attribute_tenant<S: BillingStore>(
    store: &S,
    tenant_id: &str,
) -> Result<BillingAttribution, BillingError> {
    crate::application::billing::BillingService::attribute_tenant(store, tenant_id)
}

pub fn attribute_tenant_reconciled<S: BillingStore>(
    store: &S,
    tenant_id: &str,
) -> Result<BillingAttribution, BillingError> {
    crate::application::billing::BillingService::attribute_tenant_reconciled(store, tenant_id)
}
