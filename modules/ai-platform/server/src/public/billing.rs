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
