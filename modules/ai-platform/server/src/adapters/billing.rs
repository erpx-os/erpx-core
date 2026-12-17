use crate::application::billing::BillingStore;
use crate::domain::billing::{BillingError, EvalRecord, UsageRecord, validate_tenant_id};
use std::collections::BTreeMap;

#[derive(Default)]
struct TenantData {
    usage: Vec<UsageRecord>,
    evals: Vec<EvalRecord>,
}

#[derive(Default)]
pub struct MemoryStore {
    tenants: BTreeMap<String, TenantData>,
}

impl MemoryStore {
    pub fn new() -> Self {
        Self::default()
    }
}

impl BillingStore for MemoryStore {
    fn record_usage(
        &mut self,
        tenant_id: &str,
        records: &[UsageRecord],
    ) -> Result<(), BillingError> {
        validate_tenant_id(tenant_id)?;
        for record in records {
            record.validate()?;
        }
        self.tenants
            .entry(tenant_id.into())
            .or_default()
            .usage
            .extend(records.iter().cloned());
        Ok(())
    }

    fn record_evals(
        &mut self,
        tenant_id: &str,
        records: &[EvalRecord],
    ) -> Result<(), BillingError> {
        validate_tenant_id(tenant_id)?;
        for record in records {
            record.validate()?;
        }
        self.tenants
            .entry(tenant_id.into())
            .or_default()
            .evals
            .extend(records.iter().cloned());
        Ok(())
    }

    fn load(
        &self,
        tenant_id: &str,
    ) -> Result<(Vec<UsageRecord>, Vec<EvalRecord>), BillingError> {
        validate_tenant_id(tenant_id)?;
        Ok(match self.tenants.get(tenant_id) {
            Some(data) => (data.usage.clone(), data.evals.clone()),
            None => (Vec::new(), Vec::new()),
        })
    }
}
