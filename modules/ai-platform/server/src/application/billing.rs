use crate::domain::billing::{
    BillingAttribution, BillingError, EvalRecord, UsageRecord, attribute_usage,
};

pub struct BillingService;

impl BillingService {
    pub fn attribute(
        usage: &[UsageRecord],
        evals: &[EvalRecord],
    ) -> Result<BillingAttribution, BillingError> {
        attribute_usage(usage, evals)
    }
}
