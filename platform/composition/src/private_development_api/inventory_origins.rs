use super::{DevelopmentApiConfiguration, Profile, preregistered};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::CompanyId;
use std::collections::BTreeMap;

pub(super) fn preregister_test_inventory_origins(
    config: &DevelopmentApiConfiguration,
    pools: &mut BTreeMap<String, DatabasePool>,
    origins: &mut BTreeMap<String, String>,
) {
    if matches!(config.profile, Profile::Test) {
        let holding = config.holdings.first().filter(|holding| {
            config.holdings.len() == 1
                && holding.registration.holding_id.as_str() == "h001"
                && config.operations_companies.len() == 1
        });
        let pool = holding
            .and_then(|holding| {
                config
                    .operations_companies
                    .get(&holding.registration.holding_id)
                    .filter(|companies| companies.len() == 1)
                    .and_then(|companies| companies.iter().next())
                    .and_then(|company| pools.get(company.as_str()))
            })
            .cloned();
        let origin = holding.map(|holding| format!("https://{}", holding.host));
        if let (Some(pool), Some(origin), Ok(raw)) = (
            pool,
            origin,
            std::env::var("ERPX_TEST_PREREGISTERED_INVENTORY_COMPANIES"),
        ) {
            for company in preregistered(&raw) {
                if CompanyId::new(&company).is_ok() {
                    if !pools.contains_key(&company) {
                        origins.insert(company.clone(), origin.clone());
                    }
                    pools.entry(company).or_insert_with(|| pool.clone());
                }
            }
        }
    }
}

pub(super) fn inventory_origins(
    companies: &[String],
    origins: &BTreeMap<String, String>,
) -> Vec<(String, String)> {
    companies
        .iter()
        .filter_map(|company| {
            origins
                .get(company)
                .map(|origin| (company.clone(), origin.clone()))
        })
        .collect()
}
