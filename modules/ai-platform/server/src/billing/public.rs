pub use crate::billing::adapters::{FileStore, MemoryStore};
pub use crate::billing::application::BillingStore;
pub use crate::billing::domain::{
    BillingAttribution, BillingError, EvalRecord, ExtensionAttribution,
    ExtensionProviderAttribution, ProviderAttribution, ProviderClass, ProviderClassAttribution,
    StatementRecord, Totals, UsageRecord,
};

pub fn attribute_usage(
    usage: &[UsageRecord],
    evals: &[EvalRecord],
) -> Result<BillingAttribution, BillingError> {
    crate::billing::application::BillingService::attribute(usage, evals)
}

pub fn attribute_reconciled(
    usage: &[UsageRecord],
    evals: &[EvalRecord],
    statements: &[StatementRecord],
) -> Result<BillingAttribution, BillingError> {
    crate::billing::domain::attribute_reconciled(usage, evals, statements)
}

pub fn record_usage<S: BillingStore>(
    store: &mut S,
    tenant_id: &str,
    records: &[UsageRecord],
) -> Result<(), BillingError> {
    crate::billing::application::BillingService::record_usage(store, tenant_id, records)
}

pub fn record_evals<S: BillingStore>(
    store: &mut S,
    tenant_id: &str,
    records: &[EvalRecord],
) -> Result<(), BillingError> {
    crate::billing::application::BillingService::record_evals(store, tenant_id, records)
}

pub fn record_statements<S: BillingStore>(
    store: &mut S,
    tenant_id: &str,
    records: &[StatementRecord],
) -> Result<(), BillingError> {
    crate::billing::application::BillingService::record_statements(store, tenant_id, records)
}

pub fn attribute_tenant<S: BillingStore>(
    store: &S,
    tenant_id: &str,
) -> Result<BillingAttribution, BillingError> {
    crate::billing::application::BillingService::attribute_tenant(store, tenant_id)
}

pub fn attribute_tenant_reconciled<S: BillingStore>(
    store: &S,
    tenant_id: &str,
) -> Result<BillingAttribution, BillingError> {
    crate::billing::application::BillingService::attribute_tenant_reconciled(store, tenant_id)
}
