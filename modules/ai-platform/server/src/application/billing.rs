use crate::domain::billing::{
    BillingAttribution, BillingError, EvalRecord, StatementRecord, UsageRecord,
    attribute_reconciled, attribute_usage, validate_tenant_id,
};

pub trait BillingStore {
    fn record_usage(
        &mut self,
        tenant_id: &str,
        records: &[UsageRecord],
    ) -> Result<(), BillingError>;
    fn record_evals(
        &mut self,
        tenant_id: &str,
        records: &[EvalRecord],
    ) -> Result<(), BillingError>;
    fn record_statements(
        &mut self,
        tenant_id: &str,
        records: &[StatementRecord],
    ) -> Result<(), BillingError>;
    fn load(
        &self,
        tenant_id: &str,
    ) -> Result<(Vec<UsageRecord>, Vec<EvalRecord>, Vec<StatementRecord>), BillingError>;
}

pub struct BillingService;

impl BillingService {
    pub fn attribute(
        usage: &[UsageRecord],
        evals: &[EvalRecord],
    ) -> Result<BillingAttribution, BillingError> {
        attribute_usage(usage, evals)
    }

    pub fn record_usage<S: BillingStore>(
        store: &mut S,
        tenant_id: &str,
        records: &[UsageRecord],
    ) -> Result<(), BillingError> {
        validate_tenant_id(tenant_id)?;
        for record in records {
            record.validate()?;
        }
        store.record_usage(tenant_id, records)
    }

    pub fn record_evals<S: BillingStore>(
        store: &mut S,
        tenant_id: &str,
        records: &[EvalRecord],
    ) -> Result<(), BillingError> {
        validate_tenant_id(tenant_id)?;
        for record in records {
            record.validate()?;
        }
        store.record_evals(tenant_id, records)
    }

    pub fn record_statements<S: BillingStore>(
        store: &mut S,
        tenant_id: &str,
        records: &[StatementRecord],
    ) -> Result<(), BillingError> {
        validate_tenant_id(tenant_id)?;
        for record in records {
            record.validate()?;
        }
        store.record_statements(tenant_id, records)
    }

    pub fn attribute_tenant<S: BillingStore>(
        store: &S,
        tenant_id: &str,
    ) -> Result<BillingAttribution, BillingError> {
        validate_tenant_id(tenant_id)?;
        let (usage, evals, _) = store.load(tenant_id)?;
        attribute_usage(&usage, &evals)
    }

    pub fn attribute_tenant_reconciled<S: BillingStore>(
        store: &S,
        tenant_id: &str,
    ) -> Result<BillingAttribution, BillingError> {
        validate_tenant_id(tenant_id)?;
        let (usage, evals, statements) = store.load(tenant_id)?;
        attribute_reconciled(&usage, &evals, &statements)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::billing::{
        BillingError, ProviderClass, StatementRecord, Totals, UsageRecord,
        validate_tenant_id,
    };

    #[derive(Default)]
    struct TestStore {
        tenants:
            BTreeMap<String, (Vec<UsageRecord>, Vec<EvalRecord>, Vec<StatementRecord>)>,
    }

    impl TestStore {
        fn new() -> Self {
            Self::default()
        }
    }

    impl BillingStore for TestStore {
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
                .0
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
                .1
                .extend(records.iter().cloned());
            Ok(())
        }

        fn record_statements(
            &mut self,
            tenant_id: &str,
            records: &[StatementRecord],
        ) -> Result<(), BillingError> {
            validate_tenant_id(tenant_id)?;
            for record in records {
                record.validate()?;
            }
            self.tenants
                .entry(tenant_id.into())
                .or_default()
                .2
                .extend(records.iter().cloned());
            Ok(())
        }

        fn load(
            &self,
            tenant_id: &str,
        ) -> Result<(Vec<UsageRecord>, Vec<EvalRecord>, Vec<StatementRecord>), BillingError> {
            validate_tenant_id(tenant_id)?;
            Ok(self.tenants.get(tenant_id).cloned().unwrap_or_default())
        }
    }
    use std::collections::BTreeMap;

    fn usage(tenant_tokens: i64, cost: i64) -> UsageRecord {
        UsageRecord {
            extension_id: "ext-a".into(),
            provider: "prov-erpx".into(),
            provider_class: ProviderClass::ErpxAi,
            feature: "menu-generation".into(),
            succeeded: true,
            input_tokens: tenant_tokens,
            output_tokens: 10,
            units: BTreeMap::new(),
            verified_cost_satang: cost,
            rated_charge_satang: cost,
            reconciled: true,
        }
    }

    fn eval(requests: i64, passed: i64) -> EvalRecord {
        EvalRecord {
            extension_id: "ext-a".into(),
            provider: "prov-erpx".into(),
            provider_class: ProviderClass::ErpxAi,
            requests,
            passed,
        }
    }

    #[test]
    fn store_round_trip_matches_direct_attribution() {
        let records = vec![usage(100, 1_000), usage(10, 400)];
        let evals = vec![eval(10, 8)];
        let mut store = TestStore::new();
        BillingService::record_usage(&mut store, "tenant-a", &records).unwrap();
        BillingService::record_evals(&mut store, "tenant-a", &evals).unwrap();
        let stored = BillingService::attribute_tenant(&store, "tenant-a").unwrap();
        let direct = BillingService::attribute(&records, &evals).unwrap();
        assert_eq!(stored, direct);
        assert_eq!(stored.total.verified_cost_satang, 1_400);
        assert_eq!(stored.total.eval_requests, 10);
    }

    #[test]
    fn tenants_are_isolated() {
        let mut store = TestStore::new();
        BillingService::record_usage(&mut store, "tenant-a", &[usage(100, 1_000)]).unwrap();
        BillingService::record_usage(&mut store, "tenant-b", &[usage(7, 2_000)]).unwrap();
        BillingService::record_evals(&mut store, "tenant-a", &[eval(10, 8)]).unwrap();
        let a = BillingService::attribute_tenant(&store, "tenant-a").unwrap();
        let b = BillingService::attribute_tenant(&store, "tenant-b").unwrap();
        assert_eq!(a.total.requests, 1);
        assert_eq!(a.total.input_tokens, 100);
        assert_eq!(a.total.verified_cost_satang, 1_000);
        assert_eq!(a.total.eval_requests, 10);
        assert_eq!(b.total.requests, 1);
        assert_eq!(b.total.input_tokens, 7);
        assert_eq!(b.total.verified_cost_satang, 2_000);
        assert_eq!(b.total.eval_requests, 0);
        assert_eq!(b.total.eval_passed, 0);
    }

    #[test]
    fn invalid_tenant_rejected_on_command_and_query() {
        let mut store = TestStore::new();
        for bad in ["", "  ", "a\nb"] {
            assert_eq!(
                BillingService::record_usage(&mut store, bad, &[usage(1, 1)]).unwrap_err(),
                BillingError::InvalidInput
            );
            assert_eq!(
                BillingService::record_evals(&mut store, bad, &[eval(1, 1)]).unwrap_err(),
                BillingError::InvalidInput
            );
            assert_eq!(
                BillingService::attribute_tenant(&store, bad).unwrap_err(),
                BillingError::InvalidInput
            );
            assert_eq!(
                store.record_usage(bad, &[usage(1, 1)]),
                Err(BillingError::InvalidInput)
            );
        }
        assert_eq!(
            BillingService::attribute_tenant(&store, &"t".repeat(121)).unwrap_err(),
            BillingError::InvalidInput
        );
    }

    #[test]
    fn invalid_record_batch_stores_nothing() {
        let mut store = TestStore::new();
        let mut bad = usage(1, 1);
        bad.input_tokens = -1;
        assert_eq!(
            BillingService::record_usage(&mut store, "tenant-a", &[usage(1, 1), bad])
                .unwrap_err(),
            BillingError::InvalidInput
        );
        let out = BillingService::attribute_tenant(&store, "tenant-a").unwrap();
        assert_eq!(out.total, Totals::default());
        assert!(out.by_extension_provider.is_empty());
    }

    #[test]
    fn unknown_tenant_yields_zero_attribution() {
        let store = TestStore::new();
        let out = BillingService::attribute_tenant(&store, "tenant-unknown").unwrap();
        assert_eq!(out.total, Totals::default());
        assert!(out.by_extension.is_empty());
        assert!(out.by_provider_class.is_empty());
    }

    fn stmt(total: i64) -> StatementRecord {
        StatementRecord {
            provider: "prov-erpx".into(),
            provider_class: ProviderClass::ErpxAi,
            reference: "stmt-2026-11".into(),
            total_cost_satang: total,
        }
    }

    #[test]
    fn reconciled_query_requires_complete_statement_in_store() {
        let records = vec![usage(100, 1_000), usage(10, 400)];
        let mut store = TestStore::new();
        BillingService::record_usage(&mut store, "tenant-a", &records).unwrap();
        let before = BillingService::attribute_tenant_reconciled(&store, "tenant-a").unwrap();
        assert_eq!(before.total.verified_cost_satang, 0);
        assert_eq!(before.total.rated_charge_satang, 0);
        assert_eq!(before.total.unverified_erpx_cost_satang, 1_400);
        BillingService::record_statements(&mut store, "tenant-a", &[stmt(1_400)]).unwrap();
        let after = BillingService::attribute_tenant_reconciled(&store, "tenant-a").unwrap();
        let direct = crate::domain::billing::attribute_reconciled(&records, &[], &[stmt(1_400)])
            .unwrap();
        assert_eq!(after, direct);
        assert_eq!(after.total.verified_cost_satang, 1_400);
        assert_eq!(after.total.unverified_erpx_cost_satang, 0);
    }

    #[test]
    fn statements_are_isolated_per_tenant() {
        let mut store = TestStore::new();
        BillingService::record_usage(&mut store, "tenant-a", &[usage(100, 1_000)]).unwrap();
        BillingService::record_usage(&mut store, "tenant-b", &[usage(7, 1_000)]).unwrap();
        BillingService::record_statements(&mut store, "tenant-a", &[stmt(1_000)]).unwrap();
        let a = BillingService::attribute_tenant_reconciled(&store, "tenant-a").unwrap();
        let b = BillingService::attribute_tenant_reconciled(&store, "tenant-b").unwrap();
        assert_eq!(a.total.verified_cost_satang, 1_000);
        assert_eq!(b.total.verified_cost_satang, 0);
        assert_eq!(b.total.unverified_erpx_cost_satang, 1_000);
    }

    #[test]
    fn invalid_tenant_rejected_for_statement_command_and_query() {
        let mut store = TestStore::new();
        for bad in ["", "  ", "a\nb"] {
            assert_eq!(
                BillingService::record_statements(&mut store, bad, &[stmt(1)]).unwrap_err(),
                BillingError::InvalidInput
            );
            assert_eq!(
                BillingService::attribute_tenant_reconciled(&store, bad).unwrap_err(),
                BillingError::InvalidInput
            );
        }
    }

    #[test]
    fn invalid_statement_batch_stores_nothing() {
        let mut store = TestStore::new();
        BillingService::record_usage(&mut store, "tenant-a", &[usage(100, 1_000)]).unwrap();
        assert_eq!(
            BillingService::record_statements(&mut store, "tenant-a", &[stmt(1_000), stmt(-1)])
                .unwrap_err(),
            BillingError::InvalidInput
        );
        let out = BillingService::attribute_tenant_reconciled(&store, "tenant-a").unwrap();
        assert_eq!(out.total.verified_cost_satang, 0);
        assert_eq!(out.total.unverified_erpx_cost_satang, 1_000);
    }
}
