pub use crate::adapters::billing::{FileStore, MemoryStore};
pub use crate::application::billing::BillingStore;
pub use crate::domain::billing::{
    BillingAttribution, BillingError, EvalRecord, ExtensionAttribution,
    ExtensionProviderAttribution, ProviderAttribution, ProviderClass, ProviderClassAttribution,
    Totals, UsageRecord,
};

pub fn attribute_usage(
    usage: &[UsageRecord],
    evals: &[EvalRecord],
) -> Result<BillingAttribution, BillingError> {
    crate::application::billing::BillingService::attribute(usage, evals)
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

pub fn attribute_tenant<S: BillingStore>(
    store: &S,
    tenant_id: &str,
) -> Result<BillingAttribution, BillingError> {
    crate::application::billing::BillingService::attribute_tenant(store, tenant_id)
}
