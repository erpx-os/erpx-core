use erpx_commercial_server::public::package_obligations::*;
use erpx_commercial_server::public::purchases::current_package_catalogue;
use erpx_platform_runtime_server::public::postgres::PgTransactionError;
use erpx_platform_shared_server::public::{
    AssignmentId, BusinessError, CompanyId, HoldingId, UserId,
};

fn code(error: PgTransactionError<BusinessError>) -> &'static str {
    match error {
        PgTransactionError::Business(error) => error.code,
        PgTransactionError::Persistence(_) => panic!("persistence error"),
    }
}

fn settlement(company: &str, package: &str, version: i64) -> SettlementInput {
    SettlementInput {
        company_id: company.into(),
        package_id: package.into(),
        package_version: version,
    }
}

fn request(package: &str) -> PackageObligationInput {
    PackageObligationInput {
        company_id: "company-a".into(),
        package_id: package.into(),
        package_version: 1,
        now: 456,
    }
}

fn observation(
    request: &PackageObligationInput,
    module_id: &str,
    outstanding: i64,
) -> PackageObligationObservation {
    PackageObligationObservation {
        company_id: request.company_id.clone(),
        package_id: request.package_id.clone(),
        module_id: module_id.into(),
        revision: "revision-1".into(),
        observed_at: request.now,
        outstanding,
    }
}

#[test]
fn allowlist_and_domain_table_match_ts() {
    let catalogue = current_package_catalogue().unwrap();
    assert_eq!(OWNER_SOURCE_PACKAGES.len(), 36);
    for package_id in OWNER_SOURCE_PACKAGES {
        assert!(has_owner_package_obligation_sources(package_id, 1));
        assert!(!has_owner_package_obligation_sources(package_id, 2));
    }
    assert_eq!(
        package_obligation_modules(&catalogue, "sales-ecommerce", 1).unwrap(),
        ["ecommerce", "sales", "inventory", "finance"]
    );
    assert_eq!(
        package_obligation_modules(&catalogue, "people-performance", 1).unwrap(),
        ["people_payroll"]
    );
    assert_eq!(
        package_obligation_modules(&catalogue, "manufacturing", 1).unwrap(),
        ["manufacturing", "planning", "quality", "inventory", "finance"]
    );
    assert_eq!(
        package_obligation_modules(&catalogue, "legal", 2).unwrap_err().code,
        "UNKNOWN_PACKAGE_VERSION"
    );
}

#[test]
fn settlement_input_rejects_are_fail_closed() {
    assert!(validate_settlement_inputs(&[settlement("c1", "legal", 1)]).is_ok());
    for inputs in [
        vec![],
        vec![settlement("c1", "legal", 1), settlement("c1", "legal", 1)],
        vec![settlement("c1", "legal", 1), settlement("c2", "finance", 1)],
        vec![settlement("", "legal", 1)],
        vec![settlement("c1", "sales", 1), settlement("c1", "sales", 1)],
    ] {
        assert_eq!(
            validate_settlement_inputs(&inputs).unwrap_err().code,
            "PACKAGE_OBLIGATION_SOURCES_REQUIRED"
        );
    }
}

#[test]
fn actor_company_reject_happens_before_any_lock() {
    let actor = PackageSettlementActor {
        company_id: CompanyId::new("company-b").unwrap(),
        holding_id: HoldingId::new("holding").unwrap(),
        user_id: UserId::new("user-1").unwrap(),
        assignment_id: AssignmentId::new("assignment-1").unwrap(),
    };
    assert_eq!(
        code(validate_settlement_request("company-a", 1, Some(&actor)).unwrap_err()),
        "PACKAGE_SETTLEMENT_ACTOR_COMPANY_REQUIRED"
    );
    assert!(validate_settlement_request(
        "company-b",
        1,
        Some(&actor)
    )
    .is_ok());
    assert_eq!(
        code(validate_settlement_request("company-a", 0, None).unwrap_err()),
        "PACKAGE_SETTLEMENT_SOURCES_REQUIRED"
    );
    assert_eq!(
        code(validate_settlement_request("", 1, None).unwrap_err()),
        "PACKAGE_SETTLEMENT_SOURCES_REQUIRED"
    );
}

#[test]
fn missing_reader_evidence_and_unsafe_total_codes_are_exact() {
    let request = request("legal");
    assert_eq!(
        code(total_from_observations(&request, &["legal"], &[]).unwrap_err()),
        "PACKAGE_OBLIGATION_READER_REQUIRED:legal"
    );
    let mut stale = observation(&request, "legal", 0);
    stale.observed_at = 457;
    assert_eq!(
        code(total_from_observations(&request, &["legal"], &[stale]).unwrap_err()),
        "INVALID_PACKAGE_OBLIGATION_EVIDENCE:legal"
    );
    let mut unsafe_count = observation(&request, "legal", MAX_SAFE_INTEGER);
    unsafe_count.outstanding = MAX_SAFE_INTEGER;
    let second = PackageObligationObservation {
        module_id: "finance".into(),
        ..observation(&request, "finance", 1)
    };
    assert_eq!(
        code(
            total_from_observations(
                &request,
                &["legal", "finance"],
                &[unsafe_count, second]
            )
            .unwrap_err()
        ),
        "INVALID_PACKAGE_OBLIGATION_TOTAL"
    );
    assert_eq!(
        total_from_observations(
            &request,
            &["legal"],
            &[observation(&request, "legal", 3)]
        )
        .unwrap(),
        3
    );
}
