use erpx_identity_access_server::public::effective_authority::HoldingWorkAuthorizer;
use crate::field_service_reservation_read_http::FieldServiceReadScopeHeaders;
use erpx_inventory_server::public::native_transit_reads::{TransitAuthority, TransitTarget};
use erpx_platform_runtime_server::public::postgres::DatabasePool;
use erpx_platform_shared_server::public::{Clock, CompanyId, HoldingId};
use std::sync::Arc;
use super::{ConfigurationDocument, DevelopmentApiConfiguration, InventoryReadAuthority, Profile};

impl DevelopmentApiConfiguration {

    pub(crate) fn synthetic_inventory_fixture(&self) -> bool {
        #[cfg(feature = "existing-business")]
        let graph_publication_empty = self.graph_publication_companies.is_empty();
        #[cfg(not(feature = "existing-business"))]
        let graph_publication_empty = true;
        #[cfg(feature = "existing-business")]
        let workspace_empty = self.workspace_query_bindings.is_empty()
            && self.workspace_submission_targets.is_empty();
        #[cfg(not(feature = "existing-business"))]
        let workspace_empty = true;
        self.synthetic_tls_fixture
            && self.finance_journal_reads.is_empty()
            && self.field_service_reads.is_empty()
            && self.pos_companies.is_empty()
            && self.pos_command_companies.is_empty()
            && self.crm_companies.is_empty()
            && self.operations_companies.is_empty()
            && self.files_companies.is_empty()
            && self.legal_companies.is_empty()
            && self.commerce_companies.is_empty()
            && self.assets_companies.is_empty()
            && self.platform_administration_companies.is_empty()
            && self.maintenance_companies.is_empty()
            && graph_publication_empty
            && self.field_files_companies.is_empty()
            && self.support_ticket_writes.is_empty()
            && self.support_incident_writes.is_empty()
            && self.support_session_writes.is_empty()
            && self.support_sla_writes.is_empty()
            && self.support_evidence_writes.is_empty()
            && self.supplementary_menu_extension_fields.is_empty()
            && workspace_empty
            && self.inventory_availability_reads.len() == 1
            && self.inventory_availability_reads.iter().next().is_some_and(
                |(holding, companies)| {
                    holding.as_str() == "h001"
                        && companies.len() == 1
                        && companies
                            .iter()
                            .next()
                            .is_some_and(|company| company.as_str() == "company")
                },
            )
    }

    #[cfg(all(feature = "business-http", feature = "private-field-api"))]
    pub fn parse_development_synthetic_tls_fixture(json: &str) -> Result<Self, &'static str> {
        let browser_run = std::env::var("ERPX_BROWSER_SIMULATION_RUN_ID").ok();
        Self::parse_profile_with_browser_run_inner(
            json,
            Profile::Development,
            browser_run.as_deref(),
            true,
        )
    }

}

pub(super) fn check_synthetic(
    profile: Profile,
    doc: &ConfigurationDocument,
    synthetic: bool,
) -> Result<(), &'static str> {

        if synthetic
            && (profile != Profile::Development
                || doc.account_host != "account.erpxbrowser.test:3102"
                || doc.listen != "127.0.0.1:3102"
                || !doc.product_origins.is_empty()
                || doc.holdings.len() != 3
                || ![
                    ("h001", "acme", "acme.erpxbrowser.test:3102"),
                    ("h002", "northstar", "northstar.erpxbrowser.test:3102"),
                    ("h003", "erpx", "admin.erpxbrowser.test:3102"),
                ]
                .iter()
                .all(|(holding_id, slug, host)| {
                    doc.holdings.iter().any(|holding| {
                        holding.holding_id == *holding_id
                            && holding.slug == *slug
                            && holding.host == *host
                    })
                }))
        {
            return Err("SYNTHETIC_TLS_FIXTURE_CONFIGURATION_INVALID");
        }
    Ok(())
}

pub(super) fn inventory_holding(
    config: &DevelopmentApiConfiguration,
    pools: &[DatabasePool],
    clock: &Arc<dyn Clock + Send + Sync>,
    holding_id: &HoldingId,
    transit_company: Option<CompanyId>,
) -> Result<
    (
        usize,
        Arc<HoldingWorkAuthorizer>,
        (TransitTarget, DatabasePool, Arc<dyn TransitAuthority>),
    ),
    &'static str,
> {

    let index = config
        .holdings
        .iter()
        .position(|h| &h.registration.holding_id == holding_id)
        .ok_or("PRIVATE_API_INVENTORY_AVAILABILITY_CONFIGURATION_INVALID")?;
    let holding = &config.holdings[index];
    let authorizer = Arc::new(
        HoldingWorkAuthorizer::new(
            pools[0].clone(),
            pools[index + 1].clone(),
            holding_id.clone(),
            (*config.policy).clone(),
            clock.clone(),
            config.holdings_registry.clone(),
        )
        .map_err(|_| "PRIVATE_API_INVENTORY_AVAILABILITY_CONFIGURATION_INVALID")?,
    );
    let mut authority = InventoryReadAuthority::new(
        config.policy.clone(),
        authorizer.clone(),
        holding_id.clone(),
        Arc::new(FieldServiceReadScopeHeaders),
        "inventory/transit",
        "INVENTORY_TRANSIT_SCOPE_REQUIRED",
        "INVENTORY_TRANSIT_READ_UNAVAILABLE",
        "The native Inventory transit reader is unavailable.",
    );
    authority.transit_company = transit_company;
    let transit_target = (
        TransitTarget {
            host: holding.host.clone(),
            holding_slug: holding.registration.slug.clone(),
        },
        pools[index + 1].clone(),
        Arc::new(authority) as Arc<dyn TransitAuthority>,
    );
    Ok::<_, &'static str>((index, authorizer, transit_target))
}

#[cfg(test)]
mod synthetic_tests {
    use super::super::{DevelopmentApiConfiguration, LocalApiConfiguration};
    use erpx_platform_shared_server::public::{CompanyId, HoldingId};
    use std::collections::{BTreeMap, BTreeSet};


    fn local_document() -> serde_json::Value {
        serde_json::json!({
            "version": 1,
            "mode": "local",
            "transport": "direct-loopback",
            "listen": "127.0.0.1:3320",
            "dataHome": "/Users/tester/Library/Application Support/ERPX Local",
            "database": {"url": "postgres://erpx_local_main_app:synthetic@127.0.0.1:5432/erpx_local_main"},
            "holdingDatabase": {"url": "postgres://erpx_local_holding_app:synthetic@127.0.0.1:5432/erpx_local_holding"}
        })
    }

    fn development_document() -> serde_json::Value {
        let database = |name: &str| {
            serde_json::json!({"url":format!("postgres://{name}_app:synthetic@127.0.0.1:5432/{name}"),"direct":true})
        };
        serde_json::json!({"version":1,"mode":"development","transport":"direct-loopback","listen":"127.0.0.1:43117","accountHost":"account.example.test","requireEmailVerification":true,"passwordWorkers":1,"maximumRequests":8,"requestTimeoutMs":5000,"control":database("erpx_dev_control"),"holdings":[{"holdingId":"h001","slug":"acme","host":"acme.example.test","writeBinding":"HOLDING_H001_DB","readBinding":"HOLDING_H001_READ_DB","filesBinding":"HOLDING_H001_FILES","database":database("erpx_dev_h001_write")},{"holdingId":"h002","slug":"northstar","host":"northstar.example.test","writeBinding":"HOLDING_H002_DB","readBinding":"HOLDING_H002_READ_DB","filesBinding":"HOLDING_H002_FILES","database":database("erpx_dev_h002_write")}]})
    }

    fn synthetic_tls_document() -> serde_json::Value {
        let database = |name: &str| {
            serde_json::json!({"url":format!("postgres://{name}_app:synthetic@127.0.0.1:5432/{name}"),"direct":true})
        };
        serde_json::json!({"version":1,"mode":"development","transport":"direct-loopback","listen":"127.0.0.1:3102","accountHost":"account.erpxbrowser.test:3102","requireEmailVerification":true,"passwordWorkers":1,"maximumRequests":8,"requestTimeoutMs":5000,"control":database("erpx_dev_control"),"holdings":[{"holdingId":"h001","slug":"acme","host":"acme.erpxbrowser.test:3102","writeBinding":"HOLDING_H001_DB","readBinding":"HOLDING_H001_READ_DB","filesBinding":"HOLDING_H001_FILES","database":database("erpx_dev_h001_write")},{"holdingId":"h002","slug":"northstar","host":"northstar.erpxbrowser.test:3102","writeBinding":"HOLDING_H002_DB","readBinding":"HOLDING_H002_READ_DB","filesBinding":"HOLDING_H002_FILES","database":database("erpx_dev_h002_write")},{"holdingId":"h003","slug":"erpx","host":"admin.erpxbrowser.test:3102","writeBinding":"HOLDING_H003_DB","readBinding":"HOLDING_H003_READ_DB","filesBinding":"HOLDING_H003_FILES","database":database("erpx_dev_h003_write")}]})
    }

    #[test]
    fn plain_development_parse_keeps_http_for_synthetic_loopback() {
        let mut document = synthetic_tls_document();
        document["accountHost"] = "account.erpxbrowser.test:3102".into();
        document["holdings"][0]["host"] = "acme.erpxbrowser.test:3102".into();
        document["holdings"][1]["host"] = "northstar.erpxbrowser.test:3102".into();
        document["holdings"][2]["host"] = "admin.erpxbrowser.test:3102".into();
        let configuration =
            DevelopmentApiConfiguration::parse(&document.to_string()).unwrap();
        assert_eq!(
            configuration.policy.account_origin,
            "http://account.erpxbrowser.test:3102"
        );
        assert!(configuration
            .policy
            .holdings
            .iter()
            .all(|holding| holding.origin.starts_with("http://")));
    }

    #[cfg(all(feature = "business-http", feature = "private-field-api"))]
    #[test]
    fn synthetic_tls_fixture_derives_https_origins() {
        let mut document = synthetic_tls_document();
        document["accountBootstrap"] = true.into();
        document["inventoryAvailabilityReads"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        let configuration = DevelopmentApiConfiguration::parse_development_synthetic_tls_fixture(
            &document.to_string(),
        )
        .unwrap();
        assert_eq!(
            configuration.inventory_availability_reads,
            BTreeMap::from([(
                HoldingId::new("h001").unwrap(),
                BTreeSet::from([CompanyId::new("company").unwrap()]),
            )])
        );
        assert_eq!(
            configuration.listen_address(),
            "127.0.0.1:3102".parse().unwrap()
        );
        assert_eq!(
            configuration.policy.account_origin,
            "https://account.erpxbrowser.test:3102"
        );
        assert_eq!(
            configuration
                .policy
                .holdings
                .iter()
                .map(|holding| holding.origin.as_str())
                .collect::<Vec<_>>(),
            vec![
                "https://acme.erpxbrowser.test:3102",
                "https://northstar.erpxbrowser.test:3102",
                "https://admin.erpxbrowser.test:3102",
            ]
        );
        assert!(configuration.policy.products.is_empty());
    }

    #[cfg(all(feature = "business-http", feature = "private-field-api"))]
    #[test]
    fn synthetic_inventory_fixture_requires_flag_and_exact_inventory_read() {
        let mut document = synthetic_tls_document();
        document["accountBootstrap"] = true.into();
        document["inventoryAvailabilityReads"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        let mut configuration =
            DevelopmentApiConfiguration::parse_development_synthetic_tls_fixture(
                &document.to_string(),
            )
            .unwrap();
        assert!(configuration.synthetic_inventory_fixture());
        configuration.synthetic_tls_fixture = false;
        assert!(!configuration.synthetic_inventory_fixture());
        configuration.synthetic_tls_fixture = true;
        configuration.inventory_availability_reads = BTreeMap::from([(
            HoldingId::new("h001").unwrap(),
            BTreeSet::from([CompanyId::new("other").unwrap()]),
        )]);
        assert!(!configuration.synthetic_inventory_fixture());
        configuration.inventory_availability_reads = BTreeMap::from([(
            HoldingId::new("h002").unwrap(),
            BTreeSet::from([CompanyId::new("company").unwrap()]),
        )]);
        assert!(!configuration.synthetic_inventory_fixture());
        configuration.inventory_availability_reads = BTreeMap::from([(
            HoldingId::new("h001").unwrap(),
            BTreeSet::from([
                CompanyId::new("company").unwrap(),
                CompanyId::new("other").unwrap(),
            ]),
        )]);
        assert!(!configuration.synthetic_inventory_fixture());
        configuration.inventory_availability_reads = BTreeMap::from([
            (
                HoldingId::new("h001").unwrap(),
                BTreeSet::from([CompanyId::new("company").unwrap()]),
            ),
            (
                HoldingId::new("h002").unwrap(),
                BTreeSet::from([CompanyId::new("company").unwrap()]),
            ),
        ]);
        assert!(!configuration.synthetic_inventory_fixture());
        configuration.inventory_availability_reads.clear();
        assert!(!configuration.synthetic_inventory_fixture());
        let exact_reads = BTreeMap::from([(
            HoldingId::new("h001").unwrap(),
            BTreeSet::from([CompanyId::new("company").unwrap()]),
        )]);
        configuration.inventory_availability_reads = exact_reads.clone();
        assert!(configuration.synthetic_inventory_fixture());
        macro_rules! reject_map {
            ($field:ident) => {{
                configuration.$field = exact_reads.clone();
                assert!(!configuration.synthetic_inventory_fixture());
                configuration.$field.clear();
            }};
        }
        macro_rules! reject_vec {
            ($field:ident) => {{
                configuration.$field.push((
                    HoldingId::new("h001").unwrap(),
                    CompanyId::new("company").unwrap(),
                ));
                assert!(!configuration.synthetic_inventory_fixture());
                configuration.$field.clear();
            }};
        }
        reject_map!(finance_journal_reads);
        reject_map!(field_service_reads);
        reject_map!(pos_companies);
        reject_map!(pos_command_companies);
        reject_map!(crm_companies);
        reject_map!(operations_companies);
        reject_map!(files_companies);
        reject_map!(legal_companies);
        reject_map!(commerce_companies);
        reject_map!(assets_companies);
        reject_map!(platform_administration_companies);
        reject_map!(maintenance_companies);
        reject_map!(field_files_companies);
        #[cfg(feature = "existing-business")]
        {
            configuration.graph_publication_companies = exact_reads.clone();
            assert!(!configuration.synthetic_inventory_fixture());
            configuration.graph_publication_companies.clear();
        }
        reject_vec!(support_ticket_writes);
        reject_vec!(support_incident_writes);
        reject_vec!(support_session_writes);
        reject_vec!(support_sla_writes);
        reject_vec!(support_evidence_writes);
        let _ = configuration
            .supplementary_menu_extension_fields
            .insert(
                (
                    HoldingId::new("h001").unwrap(),
                    CompanyId::new("company").unwrap(),
                ),
                BTreeSet::from(["field".to_owned()]),
            );
        assert!(!configuration.synthetic_inventory_fixture());
        configuration.supplementary_menu_extension_fields.clear();
        #[cfg(feature = "existing-business")]
        let _ = configuration.workspace_query_bindings.insert(
            (
                HoldingId::new("h001").unwrap(),
                CompanyId::new("company").unwrap(),
            ),
            BTreeMap::new(),
        );
        #[cfg(feature = "existing-business")]
        assert!(!configuration.synthetic_inventory_fixture());
        #[cfg(feature = "existing-business")]
        configuration.workspace_query_bindings.clear();
        #[cfg(feature = "existing-business")]
        let _ = configuration.workspace_submission_targets.insert((
            HoldingId::new("h001").unwrap(),
            CompanyId::new("company").unwrap(),
        ));
        #[cfg(feature = "existing-business")]
        assert!(!configuration.synthetic_inventory_fixture());
        #[cfg(feature = "existing-business")]
        configuration.workspace_submission_targets.clear();
        assert!(configuration.synthetic_inventory_fixture());
    }

    #[cfg(all(feature = "business-http", feature = "private-field-api"))]
    #[test]
    fn synthetic_inventory_fixture_rejects_non_inventory_entrypoints() {
        let exact_reads = BTreeMap::from([(
            HoldingId::new("h001").unwrap(),
            BTreeSet::from([CompanyId::new("company").unwrap()]),
        )]);
        let mut plain_explicit = synthetic_tls_document();
        plain_explicit["inventoryAvailabilityReads"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        let plain_explicit =
            DevelopmentApiConfiguration::parse(&plain_explicit.to_string()).unwrap();
        assert_eq!(plain_explicit.inventory_availability_reads, exact_reads);
        assert!(!plain_explicit.synthetic_inventory_fixture());
        let mut plain_seeded = synthetic_tls_document();
        plain_seeded["financeJournalReads"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        let plain_seeded =
            DevelopmentApiConfiguration::parse(&plain_seeded.to_string()).unwrap();
        assert_eq!(plain_seeded.inventory_availability_reads, exact_reads);
        assert!(!plain_seeded.synthetic_inventory_fixture());
        let mut synthetic_finance = synthetic_tls_document();
        synthetic_finance["accountBootstrap"] = true.into();
        synthetic_finance["inventoryAvailabilityReads"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        synthetic_finance["financeJournalReads"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        let synthetic_finance =
            DevelopmentApiConfiguration::parse_development_synthetic_tls_fixture(
                &synthetic_finance.to_string(),
            )
            .unwrap();
        assert_eq!(synthetic_finance.inventory_availability_reads, exact_reads);
        assert!(!synthetic_finance.finance_journal_reads.is_empty());
        assert!(!synthetic_finance.synthetic_inventory_fixture());
        let mut synthetic_seeded = synthetic_tls_document();
        synthetic_seeded["accountBootstrap"] = true.into();
        synthetic_seeded["financeJournalReads"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        let synthetic_seeded =
            DevelopmentApiConfiguration::parse_development_synthetic_tls_fixture(
                &synthetic_seeded.to_string(),
            )
            .unwrap();
        assert_eq!(synthetic_seeded.inventory_availability_reads, exact_reads);
        assert!(!synthetic_seeded.synthetic_inventory_fixture());
        let mut synthetic_pos = synthetic_tls_document();
        synthetic_pos["accountBootstrap"] = true.into();
        synthetic_pos["inventoryAvailabilityReads"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        synthetic_pos["posCompanies"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
        let synthetic_pos =
            DevelopmentApiConfiguration::parse_development_synthetic_tls_fixture(
                &synthetic_pos.to_string(),
            )
            .unwrap();
        assert_eq!(synthetic_pos.inventory_availability_reads, exact_reads);
        assert_eq!(synthetic_pos.pos_companies, exact_reads);
        assert!(!synthetic_pos.synthetic_inventory_fixture());
        let local = LocalApiConfiguration::parse(&local_document().to_string())
            .unwrap()
            .into_development_configuration()
            .unwrap();
        assert!(!local.synthetic_inventory_fixture());
    }

    #[cfg(all(feature = "business-http", feature = "private-field-api"))]
    #[test]
    fn synthetic_tls_fixture_rejects_every_other_configuration() {
        let mut account_portless = synthetic_tls_document();
        account_portless["accountHost"] = "account.erpxbrowser.test".into();
        let mut holding_portless = synthetic_tls_document();
        holding_portless["holdings"][0]["host"] = "acme.erpxbrowser.test".into();
        let mut account_3103 = synthetic_tls_document();
        account_3103["accountHost"] = "account.erpxbrowser.test:3103".into();
        let mut account_other = synthetic_tls_document();
        account_other["accountHost"] = "evil.erpxbrowser.test:3102".into();
        let mut account_contributor = synthetic_tls_document();
        account_contributor["accountHost"] = "account.erpx.localhost:3443".into();
        let mut listen_other = synthetic_tls_document();
        listen_other["listen"] = "127.0.0.1:43117".into();
        let mut listen_3103 = synthetic_tls_document();
        listen_3103["listen"] = "127.0.0.1:3103".into();
        let mut two_holdings = synthetic_tls_document();
        two_holdings["holdings"].as_array_mut().unwrap().pop();
        let mut holding_host_3103 = synthetic_tls_document();
        holding_host_3103["holdings"][0]["host"] = "acme.erpxbrowser.test:3103".into();
        let mut holding_slug_other = synthetic_tls_document();
        holding_slug_other["holdings"][2]["slug"] = "admin".into();
        let mut with_products = synthetic_tls_document();
        with_products["productOrigins"] = serde_json::json!(
            [{"host": "pms.erpxbrowser.test:3102", "key": "pms", "holdingId": "h001"}]
        );
        for document in [
            account_portless,
            holding_portless,
            account_3103,
            account_other,
            account_contributor,
            listen_other,
            listen_3103,
            two_holdings,
            holding_host_3103,
            holding_slug_other,
            with_products,
            development_document(),
        ] {
            assert_eq!(
                DevelopmentApiConfiguration::parse_development_synthetic_tls_fixture(
                    &document.to_string()
                )
                .err(),
                Some("SYNTHETIC_TLS_FIXTURE_CONFIGURATION_INVALID")
            );
        }
        let mut empty_inventory = synthetic_tls_document();
        empty_inventory["accountBootstrap"] = true.into();
        empty_inventory["inventoryAvailabilityReads"] = serde_json::json!([]);
        let mut absent_inventory = synthetic_tls_document();
        absent_inventory["accountBootstrap"] = true.into();
        let mut other_company = synthetic_tls_document();
        other_company["accountBootstrap"] = true.into();
        other_company["inventoryAvailabilityReads"] =
            serde_json::json!([{"holdingId": "h001", "companyId": "other"}]);
        let mut other_holding = synthetic_tls_document();
        other_holding["accountBootstrap"] = true.into();
        other_holding["inventoryAvailabilityReads"] =
            serde_json::json!([{"holdingId": "h002", "companyId": "company"}]);
        for document in [
            empty_inventory,
            absent_inventory,
            other_company,
            other_holding,
        ] {
            assert_eq!(
                DevelopmentApiConfiguration::parse_development_synthetic_tls_fixture(
                    &document.to_string()
                )
                .err(),
                Some("PRIVATE_API_FINANCE_CONFIGURATION_INVALID")
            );
        }
    }
}
