use erpx_platform_shared_server::public::{BusinessError, FailureKind};

use super::packages::CommercialCatalogue;

pub const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

pub const OWNER_SOURCE_PACKAGES: [&str; 36] = [
    "work",
    "work-social",
    "work-messages",
    "work-routines",
    "support",
    "support-portal",
    "pos",
    "pos-restaurant",
    "pos-hotel-charge",
    "pms",
    "pms-minibar-linen",
    "finance",
    "finance-advanced",
    "manufacturing",
    "manufacturing-mrp",
    "recruit",
    "legal",
    "learn",
    "assets",
    "assets-preventive",
    "assets-parts-costs",
    "projects",
    "projects-costs",
    "people",
    "people-workforce",
    "people-payroll",
    "people-expenses",
    "people-performance",
    "sales-marketing",
    "people-benefits",
    "sales",
    "supply",
    "supply-quality",
    "supply-advanced",
    "sales-ecommerce",
    "sales-portal",
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SettlementInput {
    pub company_id: String,
    pub package_id: String,
    pub package_version: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageObligationInput {
    pub company_id: String,
    pub package_id: String,
    pub package_version: i64,
    pub now: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PackageObligationObservation {
    pub company_id: String,
    pub package_id: String,
    pub module_id: String,
    pub revision: String,
    pub observed_at: i64,
    pub outstanding: i64,
}

fn owners(product_id: &str) -> Option<&'static [&'static str]> {
    match product_id {
        "apps" => Some(&["operations", "collaboration"]),
        "pos" => Some(&["pos", "finance", "inventory"]),
        "pms" => Some(&["pms", "pos", "finance", "inventory"]),
        "finance" => Some(&["finance"]),
        "people" => Some(&["people_payroll", "benefits", "finance"]),
        "sales" => Some(&["sales", "crm", "inventory", "finance"]),
        "supply" => Some(&["procurement", "inventory", "quality", "finance"]),
        "assets" => Some(&["assets", "maintenance", "finance"]),
        "projects" => Some(&["projects", "people_payroll", "finance"]),
        "recruit" => Some(&["talent", "people_payroll"]),
        "learn" => Some(&["learning", "people_payroll"]),
        "support" => Some(&["support"]),
        "service" => Some(&["field_service", "support", "inventory", "assets", "finance"]),
        "legal" => Some(&["legal"]),
        "manufacturing" => Some(&["manufacturing", "planning", "quality", "inventory", "finance"]),
        _ => None,
    }
}

pub fn package_obligation_modules(
    catalogue: &CommercialCatalogue,
    package_id: &str,
    package_version: i64,
) -> Result<Vec<&'static str>, BusinessError> {
    let definition = catalogue
        .definition(package_id, package_version)
        .ok_or_else(|| unknown_package_version())?;
    if package_version == 1 {
        match package_id {
            "pos-restaurant" => return Ok(vec!["pos", "finance", "inventory"]),
            "pos-hotel-charge" => return Ok(vec!["pos", "pms", "finance", "inventory"]),
            "pms-minibar-linen" => return Ok(vec!["pms", "finance", "inventory"]),
            "people-payroll" | "people-expenses" => {
                return Ok(vec!["people_payroll", "finance"]);
            }
            "people-performance" => return Ok(vec!["people_payroll"]),
            "work-messages" => return Ok(vec!["collaboration"]),
            "supply-quality" => return Ok(vec!["inventory", "quality", "finance"]),
            "supply-advanced" => return Ok(vec!["inventory", "finance"]),
            "sales-marketing" => return Ok(vec!["marketing", "crm", "finance"]),
            "sales-ecommerce" => {
                return Ok(vec!["ecommerce", "sales", "inventory", "finance"]);
            }
            "sales-portal" => return Ok(vec!["customer_authority", "customer_360"]),
            _ => {}
        }
    }
    owners(&definition.product_id)
        .map(|modules| modules.to_vec())
        .ok_or_else(|| unknown_package_version())
}

pub fn has_owner_package_obligation_sources(package_id: &str, package_version: i64) -> bool {
    package_version == 1 && OWNER_SOURCE_PACKAGES.contains(&package_id)
}

pub fn validate_settlement_inputs(inputs: &[SettlementInput]) -> Result<(), BusinessError> {
    if inputs.is_empty()
        || inputs.iter().any(|input| {
            input.company_id.is_empty()
                || input.company_id != inputs[0].company_id
                || !has_owner_package_obligation_sources(
                    &input.package_id,
                    input.package_version,
                )
        })
    {
        return Err(sources_required());
    }
    let mut seen = std::collections::BTreeSet::new();
    if inputs.iter().any(|input| !seen.insert(input.package_id.as_str())) {
        return Err(sources_required());
    }
    Ok(())
}

pub fn validate_observation(
    input: &PackageObligationInput,
    module_id: &str,
    observation: &PackageObligationObservation,
) -> Result<(), BusinessError> {
    if observation.company_id != input.company_id
        || observation.package_id != input.package_id
        || observation.module_id != module_id
        || observation.revision.is_empty()
        || observation.observed_at != input.now
        || !(0..=MAX_SAFE_INTEGER).contains(&observation.outstanding)
    {
        return Err(suffixed(
            "INVALID_PACKAGE_OBLIGATION_EVIDENCE",
            module_id,
            FailureKind::Conflict,
        ));
    }
    Ok(())
}

pub fn sources_required() -> BusinessError {
    BusinessError::new(
        FailureKind::Conflict,
        "PACKAGE_OBLIGATION_SOURCES_REQUIRED",
        "PACKAGE_OBLIGATION_SOURCES_REQUIRED",
    )
}

pub fn unknown_package_version() -> BusinessError {
    BusinessError::invalid(
        "UNKNOWN_PACKAGE_VERSION",
        "UNKNOWN_PACKAGE_VERSION",
    )
}

pub fn suffixed(prefix: &'static str, module_id: &str, kind: FailureKind) -> BusinessError {
    let code: &'static str = Box::leak(format!("{prefix}:{module_id}").into_boxed_str());
    BusinessError::new(kind, code, code)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn catalogue() -> CommercialCatalogue {
        CommercialCatalogue::parse_json(include_str!("../../resources/packages.v1.json"))
            .expect("checked-in catalogue parses")
    }

    fn input(package_id: &str, package_version: i64) -> PackageObligationInput {
        PackageObligationInput {
            company_id: "company-a".into(),
            package_id: package_id.into(),
            package_version,
            now: 123,
        }
    }

    fn observation(input: &PackageObligationInput, module_id: &str) -> PackageObligationObservation {
        PackageObligationObservation {
            company_id: input.company_id.clone(),
            package_id: input.package_id.clone(),
            module_id: module_id.into(),
            revision: "revision-1".into(),
            observed_at: input.now,
            outstanding: 0,
        }
    }

    #[test]
    fn allowlist_is_exactly_the_36_ts_ids_at_v1() {
        assert_eq!(OWNER_SOURCE_PACKAGES.len(), 36);
        for package_id in OWNER_SOURCE_PACKAGES {
            assert!(
                has_owner_package_obligation_sources(package_id, 1),
                "{package_id}"
            );
            assert!(!has_owner_package_obligation_sources(package_id, 2));
            assert!(!has_owner_package_obligation_sources(package_id, 0));
        }
        assert!(!has_owner_package_obligation_sources("service", 1));
        assert!(!has_owner_package_obligation_sources("service-parts-assets", 1));
        assert!(!has_owner_package_obligation_sources("nope", 1));
    }

    #[test]
    fn specials_match_ts_in_order() {
        let catalogue = catalogue();
        let cases: [(&str, &[&str]); 12] = [
            ("pos-restaurant", &["pos", "finance", "inventory"]),
            ("pos-hotel-charge", &["pos", "pms", "finance", "inventory"]),
            ("pms-minibar-linen", &["pms", "finance", "inventory"]),
            ("people-payroll", &["people_payroll", "finance"]),
            ("people-expenses", &["people_payroll", "finance"]),
            ("people-performance", &["people_payroll"]),
            ("work-messages", &["collaboration"]),
            ("supply-quality", &["inventory", "quality", "finance"]),
            ("supply-advanced", &["inventory", "finance"]),
            ("sales-marketing", &["marketing", "crm", "finance"]),
            (
                "sales-ecommerce",
                &["ecommerce", "sales", "inventory", "finance"],
            ),
            ("sales-portal", &["customer_authority", "customer_360"]),
        ];
        for (package_id, modules) in cases {
            assert_eq!(
                package_obligation_modules(&catalogue, package_id, 1).unwrap(),
                modules,
                "{package_id}"
            );
        }
    }

    #[test]
    fn product_defaults_match_ts_table() {
        let catalogue = catalogue();
        let cases: [(&str, &[&str]); 15] = [
            ("work", &["operations", "collaboration"]),
            ("pos", &["pos", "finance", "inventory"]),
            ("pms", &["pms", "pos", "finance", "inventory"]),
            ("finance", &["finance"]),
            ("people", &["people_payroll", "benefits", "finance"]),
            ("sales", &["sales", "crm", "inventory", "finance"]),
            ("supply", &["procurement", "inventory", "quality", "finance"]),
            ("assets", &["assets", "maintenance", "finance"]),
            ("projects", &["projects", "people_payroll", "finance"]),
            ("recruit", &["talent", "people_payroll"]),
            ("learn", &["learning", "people_payroll"]),
            ("support", &["support"]),
            (
                "service",
                &["field_service", "support", "inventory", "assets", "finance"],
            ),
            ("legal", &["legal"]),
            (
                "manufacturing",
                &["manufacturing", "planning", "quality", "inventory", "finance"],
            ),
        ];
        for (package_id, modules) in cases {
            assert_eq!(
                package_obligation_modules(&catalogue, package_id, 1).unwrap(),
                modules,
                "{package_id}"
            );
        }
        assert_eq!(
            package_obligation_modules(&catalogue, "finance-advanced", 1).unwrap(),
            ["finance"]
        );
        assert_eq!(
            package_obligation_modules(&catalogue, "work-social", 1).unwrap(),
            ["operations", "collaboration"]
        );
    }

    #[test]
    fn unknown_package_or_version_is_rejected() {
        let catalogue = catalogue();
        for (package_id, version) in [("nope", 1), ("legal", 2), ("legal", 0)] {
            let error = package_obligation_modules(&catalogue, package_id, version).unwrap_err();
            assert_eq!(error.code, "UNKNOWN_PACKAGE_VERSION");
        }
    }

    #[test]
    fn settlement_inputs_reject_empty_duplicate_mixed_and_unlisted() {
        let one = |company: &str, package: &str, version: i64| SettlementInput {
            company_id: company.into(),
            package_id: package.into(),
            package_version: version,
        };
        assert!(validate_settlement_inputs(&[one("c1", "legal", 1)]).is_ok());
        assert!(validate_settlement_inputs(&[
            one("c1", "legal", 1),
            one("c1", "finance", 1)
        ])
        .is_ok());
        for inputs in [
            vec![],
            vec![one("", "legal", 1)],
            vec![one("c1", "legal", 2)],
            vec![one("c1", "service", 1)],
            vec![one("c1", "legal", 1), one("c2", "finance", 1)],
            vec![one("c1", "legal", 1), one("c1", "legal", 1)],
        ] {
            let error = validate_settlement_inputs(&inputs).unwrap_err();
            assert_eq!(error.code, "PACKAGE_OBLIGATION_SOURCES_REQUIRED");
            assert_eq!(error.kind, FailureKind::Conflict);
        }
    }

    #[test]
    fn evidence_validation_matrix() {
        let request = input("legal", 1);
        assert!(validate_observation(&request, "legal", &observation(&request, "legal")).is_ok());
        let mut bad = observation(&request, "legal");
        bad.company_id = "other".into();
        assert_eq!(
            validate_observation(&request, "legal", &bad).unwrap_err().code,
            "INVALID_PACKAGE_OBLIGATION_EVIDENCE:legal"
        );
        let mut bad = observation(&request, "legal");
        bad.package_id = "finance".into();
        assert!(validate_observation(&request, "legal", &bad).is_err());
        let mut bad = observation(&request, "legal");
        bad.module_id = "finance".into();
        assert!(validate_observation(&request, "legal", &bad).is_err());
        let mut bad = observation(&request, "legal");
        bad.revision = String::new();
        assert!(validate_observation(&request, "legal", &bad).is_err());
        let mut bad = observation(&request, "legal");
        bad.observed_at = 124;
        assert!(validate_observation(&request, "legal", &bad).is_err());
        let mut bad = observation(&request, "legal");
        bad.outstanding = -1;
        assert!(validate_observation(&request, "legal", &bad).is_err());
        let mut bad = observation(&request, "legal");
        bad.outstanding = MAX_SAFE_INTEGER + 1;
        assert!(validate_observation(&request, "legal", &bad).is_err());
    }
}
