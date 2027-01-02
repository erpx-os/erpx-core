use erpx_platform_composition::private_development_api::DevelopmentApiConfiguration;
fn document() -> serde_json::Value {
    let control = serde_json::json!({"url":"postgres://erpx_test_admin:synthetic@127.0.0.1:5432/erpx_dev_rust_00000000000000000000000000000000","leaseToken":"00000000000000000000000000000000"});
    let direct = |holding: &str| serde_json::json!({"url":format!("postgres://erpx_dev_{holding}_write_app:synthetic@127.0.0.1:5432/erpx_dev_{holding}_write"),"direct":true});
    serde_json::json!({"version":1,"mode":"development","transport":"direct-loopback","listen":"127.0.0.1:43117","accountHost":"account.example.test","requireEmailVerification":true,"passwordWorkers":1,"maximumRequests":8,"requestTimeoutMs":5000,"control":control,"holdings":[{"holdingId":"h001","slug":"acme","host":"acme.example.test","writeBinding":"HOLDING_H001_DB","readBinding":"HOLDING_H001_READ_DB","filesBinding":"HOLDING_H001_FILES","database":direct("h001")},{"holdingId":"h002","slug":"northstar","host":"northstar.example.test","writeBinding":"HOLDING_H002_DB","readBinding":"HOLDING_H002_READ_DB","filesBinding":"HOLDING_H002_FILES","database":direct("h002")}]})
}
fn leased(token: &str) -> serde_json::Value {
    serde_json::json!({"url":format!("postgres://erpx_test_admin:synthetic@127.0.0.1:5432/erpx_dev_rust_{token}"),"leaseToken":token})
}
fn multi_leased() -> serde_json::Value {
    let mut d = document();
    d["holdings"][0]["database"] = leased("11111111111111111111111111111111");
    d["holdings"][1]["database"] = leased("22222222222222222222222222222222");
    d
}
fn parses(value: &serde_json::Value) -> bool {
    DevelopmentApiConfiguration::parse(&value.to_string()).is_ok()
}
fn parses_production(value: &serde_json::Value) -> bool {
    let result = DevelopmentApiConfiguration::parse_production(&value.to_string());
    if let Err(error) = &result {
        eprintln!("PRODUCTION_PARSE_ERROR {error}");
    }
    result.is_ok()
}
fn production_document() -> serde_json::Value {
    let mut document = document();
    document["mode"] = "production".into();
    document["environment"] = "production".into();
    document["listen"] = "127.0.0.1:3101".into();
    document["accountSecurityKeys"] = serde_json::json!({
        "current": "fixture",
        "keys": [{"id": "fixture", "keyHex": "07".repeat(32)}],
    });
    document["fieldServiceReads"] =
        serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
    document["fieldServiceSourceRecordReads"] =
        serde_json::json!([{"holdingId": "h001", "mode": "enforced"}]);
    document["servicePackageLifecycle"] = serde_json::json!({
        "providerHoldingId": "h001",
        "holdingIds": ["h001"],
        "reviewSecret": "fixture-only-secret-32-characters-minimum",
    });
    document["control"]
        .as_object_mut()
        .unwrap()
        .remove("leaseToken");
    for holding in document["holdings"].as_array_mut().unwrap() {
        let database = holding["database"].as_object_mut().unwrap();
        database.remove("leaseToken");
        database.remove("direct");
    }
    document
}
#[test]
fn configuration_is_explicit_private_development_and_never_selects_installed_or_reserved_resources()
{
    assert!(parses(&document()));
    for (field, value) in [
        ("mode", "production"),
        ("mode", "staging"),
        ("transport", "proxy"),
        ("listen", "0.0.0.0:43117"),
        ("listen", "127.0.0.1:0"),
        ("listen", "127.0.0.1:3000"),
        ("listen", "127.0.0.1:3001"),
        ("listen", "127.0.0.1:3100"),
        ("listen", "127.0.0.1:3101"),
        ("listen", "127.0.0.1:3103"),
        ("listen", "127.0.0.1:3204"),
        ("listen", "127.0.0.1:5432"),
        ("listen", "127.0.0.1:5433"),
        ("listen", "127.0.0.1:5435"),
        ("listen", "127.0.0.1:8080"),
    ] {
        let mut d = document();
        d[field] = value.into();
        assert!(!parses(&d), "{field}/{value}");
    }
    for url in [
        "postgres://erpx_test_admin:synthetic@127.0.0.1:5432/erpx_production",
        "postgres://erpx_test_admin:synthetic@127.0.0.1:5432/erpx_stage_control",
        "postgres://erpx_test_admin:synthetic@database.example.test:5432/erpx_dev_rust_00000000000000000000000000000000",
        "postgres://postgres:synthetic@127.0.0.1:5432/erpx_dev_rust_00000000000000000000000000000000",
        "postgres://erpx_test_admin:synthetic@127.0.0.1:5433/erpx_dev_rust_00000000000000000000000000000000",
    ] {
        let mut d = document();
        d["control"]["url"] = url.into();
        assert!(!parses(&d));
    }
}
#[test]
fn all_three_resources_and_both_registrations_are_distinct_and_bounded_with_no_unknown_escape_flags()
 {
    for field in ["control", "holdings", "accountHost", "requestTimeoutMs"] {
        let mut d = document();
        d.as_object_mut().unwrap().remove(field);
        assert!(!parses(&d));
    }
    let mut d = document();
    d["holdings"][1]["database"] = d["holdings"][0]["database"].clone();
    assert!(!parses(&d));
    let mut d = document();
    d["holdings"][0]["database"] = d["control"].clone();
    assert!(!parses(&d));
    for field in [
        "holdingId",
        "host",
        "slug",
        "writeBinding",
        "readBinding",
        "filesBinding",
    ] {
        let mut d = document();
        d["holdings"][1][field] = d["holdings"][0][field].clone();
        assert!(!parses(&d), "duplicate {field}");
    }
    let mut d = document();
    d["holdings"][1]["holdingId"] = "h003".into();
    assert!(!parses(&d));
    for field in [
        "allowIncomplete",
        "autoMigrate",
        "environment",
        "productionOverride",
    ] {
        let mut d = document();
        d[field] = false.into();
        assert!(!parses(&d));
    }
    let mut d = document();
    d["holdings"][0]["database"]["options"] = "protected".into();
    assert!(!parses(&d));
    let mut d = document();
    d["passwordWorkers"] = 0.into();
    assert!(!parses(&d));
    let mut d = document();
    d["maximumRequests"] = 65.into();
    assert!(!parses(&d));
    assert!(DevelopmentApiConfiguration::parse(&" ".repeat(32 * 1024 + 1)).is_err());
    let config = DevelopmentApiConfiguration::parse(&document().to_string()).unwrap();
    assert_eq!(
        format!("{config:?}"),
        "DevelopmentApiConfiguration([REDACTED])"
    );
}
#[test]
fn configuration_file_is_an_explicit_absolute_private_regular_file_without_leaf_symlink_following()
{
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("api.json");
    std::fs::write(&path, document().to_string()).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert!(DevelopmentApiConfiguration::from_file(&path).is_err());
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(DevelopmentApiConfiguration::from_file(&path).is_ok());
        let link = root.path().join("link.json");
        symlink(&path, &link).unwrap();
        assert!(DevelopmentApiConfiguration::from_file(&link).is_err());
    }
    assert!(DevelopmentApiConfiguration::from_file(std::path::Path::new("api.json")).is_err());
    std::fs::write(&path, b"\xff").unwrap();
    assert!(DevelopmentApiConfiguration::from_file(&path).is_err());
}

#[test]
fn finance_read_requires_distinct_registered_holdings_and_valid_companies() {
    let mut d = document();
    d["financeJournalReads"] = serde_json::json!([{ "holdingId": "h001", "companyId": "company" }]);
    assert!(parses(&d));
    d["accountBootstrap"] = true.into();
    assert!(parses(&d));
    d["financeFieldServiceInvoiceReads"] = serde_json::json!(["h001"]);
    assert!(parses(&d));
    d["financeFieldServiceInvoiceReads"] = serde_json::json!(["h002"]);
    assert!(!parses(&d));
    d["financeFieldServiceInvoiceReads"] = serde_json::json!(["h001", "h001"]);
    assert!(!parses(&d));
    d["financeFieldServiceInvoiceReads"] = serde_json::json!([]);
    d["financeJournalPosts"] = serde_json::json!(["h001"]);
    assert!(parses(&d));
    d["financeJournalPosts"] = serde_json::json!(["h002"]);
    assert!(!parses(&d));
    d["financeJournalPosts"] = serde_json::json!(["h001", "h001"]);
    assert!(!parses(&d));
    d["financeJournalPosts"] = serde_json::json!([]);
    d["financeJournalCreates"] = serde_json::json!(["h001"]);
    assert!(parses(&d));
    d["financeJournalCreates"] = serde_json::json!(["h002"]);
    assert!(!parses(&d));
    d["financeJournalCreates"] = serde_json::json!(["h001", "h001"]);
    assert!(!parses(&d));
    d["financeJournalCreates"] = serde_json::json!([]);
    d["financeJournalEdits"] = serde_json::json!(["h001"]);
    assert!(parses(&d));
    d["financeJournalEdits"] = serde_json::json!(["h002"]);
    assert!(!parses(&d));
    d["financeJournalEdits"] = serde_json::json!(["h001", "h001"]);
    assert!(!parses(&d));
    d["financeJournalEdits"] = serde_json::json!([]);
    d["financeJournalReversals"] = serde_json::json!(["h001"]);
    assert!(parses(&d));
    d["financeJournalReversals"] = serde_json::json!(["h002"]);
    assert!(!parses(&d));
    d["financeJournalReversals"] = serde_json::json!(["h001", "h001"]);
    assert!(!parses(&d));
    d["financeJournalReversals"] = serde_json::json!([]);
    d["fieldServiceReads"] = serde_json::json!([{ "holdingId": "h001", "companyId": "company" }]);
    d["fieldAttachmentLinks"] = serde_json::json!([{ "holdingId": "h001", "mode": "enabled" }]);
    assert!(parses(&d));
    d["fieldAttachmentLinks"] = serde_json::json!([{ "holdingId": "h001", "mode": "read-only" }]);
    assert!(parses(&d));
    d["fieldAttachmentLinks"] = serde_json::json!([{ "holdingId": "h001", "mode": "invalid" }]);
    assert!(!parses(&d));
    d["fieldAttachmentLinks"] = serde_json::json!([{ "holdingId": "h002", "mode": "enabled" }]);
    assert!(!parses(&d));
    d["fieldAttachmentLinks"] = serde_json::json!([{ "holdingId": "h001", "mode": "enabled" },{ "holdingId": "h001", "mode": "enabled" }]);
    assert!(!parses(&d));
    d["fieldAttachmentLinks"] = serde_json::json!([]);
    d["fieldAttachmentBinds"] = serde_json::json!([{ "holdingId": "h001", "mode": "enabled" }]);
    assert!(parses(&d));
    d["fieldAttachmentBinds"] = serde_json::json!([{ "holdingId": "h001", "mode": "read-only" }]);
    assert!(parses(&d));
    d["fieldAttachmentBinds"] = serde_json::json!([{ "holdingId": "h001", "mode": "invalid" }]);
    assert!(!parses(&d));
    d["fieldAttachmentBinds"] = serde_json::json!([{ "holdingId": "h002", "mode": "enabled" }]);
    assert!(!parses(&d));
    d["fieldAttachmentBinds"] = serde_json::json!([{ "holdingId": "h001", "mode": "enabled" },{ "holdingId": "h001", "mode": "enabled" }]);
    assert!(!parses(&d));
    d["fieldAttachmentBinds"] = serde_json::json!([]);
    for mode in ["disabled", "shadow", "enforced"] {
        d["fieldServiceSourceRecordReads"] =
            serde_json::json!([{ "holdingId":"h001", "mode":mode }]);
        assert!(parses(&d));
    }
    d["fieldServiceSourceRecordReads"] =
        serde_json::json!([{ "holdingId":"h001", "mode":"invalid" }]);
    assert!(!parses(&d));
    d["fieldServiceSourceRecordReads"] =
        serde_json::json!([{ "holdingId":"h002", "mode":"enforced" }]);
    assert!(!parses(&d));
    d["fieldServiceSourceRecordReads"] = serde_json::json!([{ "holdingId":"h001", "mode":"enforced" }, { "holdingId":"h001", "mode":"disabled" }]);
    assert!(!parses(&d));
    d["fieldServiceSourceRecordReads"] = serde_json::json!([]);
    d["fieldServiceWorkspaceReads"] = serde_json::json!(["h001"]);
    assert!(parses(&d));
    d["fieldServiceWorkspaceReads"] = serde_json::json!(["h002"]);
    assert!(!parses(&d));
    d["fieldServiceWorkspaceReads"] = serde_json::json!(["h001", "h001"]);
    assert!(!parses(&d));
    d["fieldServiceWorkspaceReads"] = serde_json::json!([]);
    d["fieldServicePartsPostingSetups"] = serde_json::json!(["h001"]);
    assert!(parses(&d));
    d["fieldServicePartsPostingSetups"] = serde_json::json!(["h002"]);
    assert!(!parses(&d));
    d["fieldServicePartsPostingSetups"] = serde_json::json!(["h001", "h001"]);
    assert!(!parses(&d));
    d["fieldServicePartsPostingSetups"] = serde_json::json!([]);
    d["fieldServicePartsPrerequisites"] = serde_json::json!(["h001"]);
    assert!(parses(&d));
    d["fieldServicePartsPrerequisites"] = serde_json::json!(["h002"]);
    assert!(!parses(&d));
    d["fieldServicePartsPrerequisites"] = serde_json::json!(["h001", "h001"]);
    assert!(!parses(&d));
    d["fieldServicePartsPrerequisites"] = serde_json::json!([]);
    d["fieldServiceStockSetups"] = serde_json::json!(["h001"]);
    assert!(parses(&d));
    d["fieldServiceStockSetups"] = serde_json::json!(["h002"]);
    assert!(!parses(&d));
    d["fieldServiceStockSetups"] = serde_json::json!(["h001", "h001"]);
    assert!(!parses(&d));
    d["fieldServiceStockSetups"] = serde_json::json!([]);
    d["fieldServiceWorkReads"] = serde_json::json!(["h001"]);
    assert!(parses(&d));
    d["fieldServiceWorkReads"] = serde_json::json!(["h002"]);
    assert!(!parses(&d));
    d["fieldServiceWorkReads"] = serde_json::json!(["h001", "h001"]);
    assert!(!parses(&d));
    d["fieldServiceWorkReads"] = serde_json::json!([]);
    d["fieldServiceDetailReads"] = serde_json::json!(["h001"]);
    assert!(parses(&d));
    d["fieldServiceDetailReads"] = serde_json::json!(["h002"]);
    assert!(!parses(&d));
    d["fieldServiceDetailReads"] = serde_json::json!(["h001", "h001"]);
    assert!(!parses(&d));
    d["fieldServiceDetailReads"] = serde_json::json!([]);
    d["fieldServiceRequests"] = serde_json::json!(["h001"]);
    assert!(parses(&d));
    d["fieldServiceRequests"] = serde_json::json!(["h001", "h001"]);
    assert!(!parses(&d));
    d["fieldServiceRequests"] = serde_json::json!(["h002"]);
    assert!(!parses(&d));
    d["fieldServiceRequests"] = serde_json::json!([]);
    d["fieldServiceOrderCreates"] = serde_json::json!(["h001"]);
    assert!(parses(&d));
    d["fieldServiceOrderCreates"] = serde_json::json!(["h001", "h001"]);
    assert!(!parses(&d));
    d["fieldServiceOrderCreates"] = serde_json::json!(["h002"]);
    assert!(!parses(&d));
    d["fieldServiceOrderCreates"] = serde_json::json!([]);
    d["fieldServiceVisits"] = serde_json::json!(["h001"]);
    assert!(DevelopmentApiConfiguration::parse(&d.to_string()).is_ok());
    d["fieldServiceVisits"] = serde_json::json!(["h001", "h001"]);
    assert!(DevelopmentApiConfiguration::parse(&d.to_string()).is_err());
    d["fieldServiceVisits"] = serde_json::json!(["h002"]);
    assert!(DevelopmentApiConfiguration::parse(&d.to_string()).is_err());
    d["fieldServiceVisits"] = serde_json::json!([]);
    d["fieldServiceVisitCompletions"] = serde_json::json!(["h001"]);
    assert!(DevelopmentApiConfiguration::parse(&d.to_string()).is_ok());
    d["fieldServiceVisitCompletions"] = serde_json::json!(["h001", "h001"]);
    assert!(DevelopmentApiConfiguration::parse(&d.to_string()).is_err());
    d["fieldServiceVisitCompletions"] = serde_json::json!(["h002"]);
    assert!(DevelopmentApiConfiguration::parse(&d.to_string()).is_err());
    d["fieldServiceVisitCompletions"] = serde_json::json!([]);
    d["fieldServiceVisitRecoveries"] = serde_json::json!(["h001"]);
    assert!(DevelopmentApiConfiguration::parse(&d.to_string()).is_ok());
    d["fieldServiceVisitRecoveries"] = serde_json::json!(["h001", "h001"]);
    assert!(DevelopmentApiConfiguration::parse(&d.to_string()).is_err());
    d["fieldServiceVisitRecoveries"] = serde_json::json!(["h002"]);
    assert!(DevelopmentApiConfiguration::parse(&d.to_string()).is_err());
    d["fieldServiceVisitRecoveries"] = serde_json::json!([]);
    d["fieldServiceOrderCancellations"] = serde_json::json!(["h001"]);
    assert!(DevelopmentApiConfiguration::parse(&d.to_string()).is_ok());
    d["fieldServiceOrderCancellations"] = serde_json::json!(["h001", "h001"]);
    assert!(DevelopmentApiConfiguration::parse(&d.to_string()).is_err());
    d["fieldServiceOrderCancellations"] = serde_json::json!(["h002"]);
    assert!(DevelopmentApiConfiguration::parse(&d.to_string()).is_err());
    d["fieldServiceOrderCancellations"] = serde_json::json!([]);
    d["fieldServiceAgreementReviews"] = serde_json::json!(["h001"]);
    assert!(DevelopmentApiConfiguration::parse(&d.to_string()).is_ok());
    d["fieldServiceAgreementReviews"] = serde_json::json!(["h001", "h001"]);
    assert!(DevelopmentApiConfiguration::parse(&d.to_string()).is_err());
    d["fieldServiceAgreementReviews"] = serde_json::json!(["h002"]);
    assert!(DevelopmentApiConfiguration::parse(&d.to_string()).is_err());
    d["fieldServiceAgreementReviews"] = serde_json::json!([]);
    d["fieldServiceAgreementCreates"] = serde_json::json!(["h001"]);
    assert!(DevelopmentApiConfiguration::parse(&d.to_string()).is_ok());
    d["fieldServiceAgreementCreates"] = serde_json::json!(["h001", "h001"]);
    assert!(DevelopmentApiConfiguration::parse(&d.to_string()).is_err());
    d["fieldServiceAgreementCreates"] = serde_json::json!(["h002"]);
    assert!(DevelopmentApiConfiguration::parse(&d.to_string()).is_err());
    d["fieldServiceAgreementCreates"] = serde_json::json!([]);
    d["fieldServiceReservations"] = serde_json::json!(["h001"]);
    assert!(parses(&d));
    d["fieldServiceReservations"] = serde_json::json!(["h002"]);
    assert!(!parses(&d));
    d["fieldServiceReservations"] = serde_json::json!(["h001", "h001"]);
    assert!(!parses(&d));
    d["fieldServiceReservations"] = serde_json::json!(["h001"]);
    d["fieldServiceIssues"] = serde_json::json!(["h001"]);
    assert!(parses(&d));
    d["fieldServiceIssues"] = serde_json::json!(["h001", "h001"]);
    assert!(!parses(&d));
    d["fieldServiceIssues"] = serde_json::json!(["h002"]);
    assert!(!parses(&d));
    d["fieldServiceIssues"] = serde_json::json!(["h001"]);
    d["fieldServiceReservations"] = serde_json::json!([]);
    assert!(!parses(&d));
    d["fieldServiceReservations"] = serde_json::json!(["h001"]);
    d["fieldServiceReads"] = serde_json::json!([{ "holdingId": "h001", "companyId": "different" }]);
    assert!(!parses(&d));
    d["fieldServiceReads"] = serde_json::json!([{ "holdingId": "h001", "companyId": "company" }]);
    d["financeJournalPosts"] = serde_json::json!(["h001"]);
    d["financeFieldServiceJournalPosts"] = serde_json::json!(["h001"]);
    assert!(parses(&d));
    d["financeFieldServiceJournalPosts"] = serde_json::json!(["h001", "h001"]);
    assert!(!parses(&d));
    d["financeFieldServiceJournalPosts"] = serde_json::json!(["h002"]);
    assert!(!parses(&d));
    d["financeFieldServiceJournalPosts"] = serde_json::json!(["h001"]);
    d["financeJournalPosts"] = serde_json::json!([]);
    assert!(!parses(&d));
    d["financeJournalPosts"] = serde_json::json!(["h001"]);
    d["fieldServiceIssues"] = serde_json::json!([]);
    assert!(!parses(&d));
    d["financeFieldServiceJournalPosts"] = serde_json::json!([]);
    let mut no_finance = document();
    no_finance["accountBootstrap"] = true.into();
    assert!(!parses(&no_finance));
    for entries in [
        serde_json::json!([{ "holdingId": "h003", "companyId": "company" }]),
        serde_json::json!([{ "holdingId": "h001", "companyId": "" }]),
        serde_json::json!([{ "holdingId": "h001", "companyId": "company" }, { "holdingId": "h001", "companyId": "company" }]),
        serde_json::json!([{ "holdingId": "h001", "companyId": "company", "host": "other" }]),
    ] {
        d["financeJournalReads"] = entries;
        assert!(!parses(&d));
    }
    // One registered Holding may host several Companies; only an exact
    // duplicate pair is invalid.
    d["financeJournalReads"] = serde_json::json!([{ "holdingId": "h001", "companyId": "company" }, { "holdingId": "h001", "companyId": "other" }]);
    assert!(parses(&d));
}

#[test]
fn production_configuration_requires_durable_loopback_databases_and_real_authority() {
    let production = production_document();
    assert!(parses_production(&production));
    // The development parser still refuses a production label.
    assert!(!parses(&production));

    let mut invalid = production.clone();
    invalid["environment"] = "development".into();
    assert!(!parses_production(&invalid));

    let mut invalid = production.clone();
    invalid["control"]["leaseToken"] = "00000000000000000000000000000000".into();
    assert!(!parses_production(&invalid));

    let mut invalid = production.clone();
    invalid["accountBootstrap"] = true.into();
    assert!(!parses_production(&invalid));

    let mut invalid = production.clone();
    invalid["requireEmailVerification"] = false.into();
    assert!(!parses_production(&invalid));

    let mut invalid = production.clone();
    invalid
        .as_object_mut()
        .unwrap()
        .remove("accountSecurityKeys");
    assert!(!parses_production(&invalid));

    let mut invalid = production.clone();
    invalid
        .as_object_mut()
        .unwrap()
        .remove("servicePackageLifecycle");
    assert!(!parses_production(&invalid));

    let mut invalid = production.clone();
    invalid["control"]["url"] =
        "postgres://erpx:synthetic@db.example.test:5432/erpx_control".into();
    assert!(!parses_production(&invalid));

    let mut invalid = production.clone();
    let control_url = invalid["control"]["url"].clone();
    invalid["holdings"][0]["database"]["url"] = control_url;
    assert!(!parses_production(&invalid));

    let mut invalid = production.clone();
    invalid["listen"] = "0.0.0.0:3101".into();
    assert!(!parses_production(&invalid));

    let mut invalid = production.clone();
    invalid["listen"] = "127.0.0.1:3100".into();
    assert!(!parses_production(&invalid));

    let mut invalid = production.clone();
    invalid["mode"] = "development".into();
    assert!(!parses_production(&invalid));
}

#[test]
fn production_configuration_mounts_finance_gated() {
    let mut production = production_document();
    production["financeJournalReads"] =
        serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
    assert!(parses_production(&production));
    let mut production = production_document();
    production["financeJournalReads"] =
        serde_json::json!([{"holdingId": "h001", "companyId": "company"}]);
    production["financeFieldServiceInvoiceReads"] = serde_json::json!(["h001"]);
    production["financeFieldServiceInvoicePosts"] = serde_json::json!(["h001"]);
    production["financeFieldServiceReceiptWrites"] = serde_json::json!(["h001"]);
    assert!(parses_production(&production));
}

#[tokio::test]
async fn production_assembly_rejects_a_development_configuration() {
    use erpx_identity_access_server::public::{SystemAccountClock, SystemAuthenticationSecrets};
    use std::sync::Arc;
    let configuration = DevelopmentApiConfiguration::parse(&document().to_string()).unwrap();
    let result = erpx_platform_composition::private_development_api::assemble_production_api(
        configuration,
        Arc::new(SystemAccountClock),
        Arc::new(SystemAuthenticationSecrets),
    )
    .await;
    assert!(matches!(
        result.err(),
        Some("EXPLICIT_PRIVATE_PRODUCTION_API_REQUIRED")
    ));
}

#[test]
fn manual_create_configuration_admits_production_gated() {
    use erpx_commercial_server::public::purchases::current_package_catalogue;
    use erpx_platform_composition::{
        finance_journal_create::FinanceJournalCreateConfiguration,
        finance_journal_review::FinanceJournalEnvironment,
    };
    use erpx_platform_shared_server::public::{CompanyId, HoldingId};
    assert!(
        FinanceJournalCreateConfiguration::new(
            FinanceJournalEnvironment::Production,
            HoldingId::new("h001").unwrap(),
            CompanyId::new("company").unwrap(),
            std::sync::Arc::new(current_package_catalogue().unwrap())
        )
        .is_ok()
    );
}

#[test]
fn service_reservation_read_never_admits_production() {
    use erpx_commercial_server::public::purchases::current_package_catalogue;
    use erpx_platform_composition::{
        field_service_parts::FieldServicePartsEnvironment,
        field_service_reservation_read::FieldServiceReservationReadConfiguration,
    };
    use erpx_platform_shared_server::public::{CompanyId, HoldingId};
    assert!(
        FieldServiceReservationReadConfiguration::new(
            FieldServicePartsEnvironment::Production,
            HoldingId::new("h001").unwrap(),
            CompanyId::new("company").unwrap(),
            std::sync::Arc::new(current_package_catalogue().unwrap())
        )
        .is_err()
    );
}

#[test]
fn initial_count_requires_registered_company_and_explicit_trusted_file_policy() {
    let target = serde_json::json!({"holdingId":"h001","filesEnabled":true,"filesReadOnly":false,"uploadsFrozen":false});
    let mut d = document();
    d["fieldServiceInitialCounts"] = serde_json::json!([target.clone()]);
    assert!(
        !parses(&d),
        "Count cannot introduce an unbound Field Company"
    );
    d["fieldServiceReads"] = serde_json::json!([{"holdingId":"h001","companyId":"company"}]);
    assert!(parses(&d));
    for field in ["filesEnabled", "filesReadOnly", "uploadsFrozen"] {
        let mut missing = d.clone();
        missing["fieldServiceInitialCounts"][0]
            .as_object_mut()
            .unwrap()
            .remove(field);
        assert!(!parses(&missing), "Explicit file policy required: {field}");
        let mut wrong = d.clone();
        wrong["fieldServiceInitialCounts"][0][field] = "true".into();
        assert!(!parses(&wrong));
    }
    d["fieldServiceInitialCounts"] = serde_json::json!([target.clone(), target.clone()]);
    assert!(!parses(&d));
    d["fieldServiceInitialCounts"] = serde_json::json!([target]);
    d["fieldServiceInitialCounts"][0]["holdingId"] = "h002".into();
    assert!(!parses(&d));
    d["fieldServiceInitialCounts"][0]["holdingId"] = "h001".into();
    d["fieldServiceInitialCounts"][0]["mode"] = "production".into();
    assert!(!parses(&d));
}

#[test]
fn contributor_profile_requires_three_exact_origins_and_canonical_holding_slugs() {
    let mut d = document();
    d["accountHost"] = "account.erpx.localhost:3443".into();
    d["holdings"][0]["host"] = "acme.erpx.localhost:3443".into();
    d["holdings"][1]["host"] = "northstar.erpx.localhost:3443".into();
    let mut third = d["holdings"][1].clone();
    third["holdingId"] = "h003".into();
    third["slug"] = "erpx".into();
    third["host"] = "erpx-internal.erpx.localhost:3443".into();
    third["writeBinding"] = "HOLDING_H003_DB".into();
    third["readBinding"] = "HOLDING_H003_READ_DB".into();
    third["filesBinding"] = "HOLDING_H003_FILES".into();
    third["database"] = serde_json::json!({"url":"postgres://erpx_dev_h003_write_app:synthetic@127.0.0.1:5432/erpx_dev_h003_write","direct":true});
    d["holdings"].as_array_mut().unwrap().push(third);
    assert!(parses(&d));
    for (field, value) in [("host", "acme.erpx.localhost:3444"), ("slug", "other")] {
        let mut wrong = d.clone();
        wrong["holdings"][0][field] = value.into();
        assert!(!parses(&wrong));
    }
    let mut partial = d.clone();
    partial["holdings"].as_array_mut().unwrap().pop();
    assert!(!parses(&partial));
    let mut public = d.clone();
    public["accountHost"] = "account.example.test".into();
    assert!(!parses(&public));
}

#[test]
fn direct_development_databases_are_exact_and_never_mix_with_leases() {
    fn direct(document: &mut serde_json::Value) {
        document["control"] = serde_json::json!({
            "url": "postgres://erpx_dev_control_app:synthetic@127.0.0.1:5432/erpx_dev_control",
            "direct": true
        });
        document["holdings"][0]["database"] = serde_json::json!({
            "url": "postgres://erpx_dev_h001_write_app:synthetic@127.0.0.1:5432/erpx_dev_h001_write",
            "direct": true
        });
        document["holdings"][1]["database"] = serde_json::json!({
            "url": "postgres://erpx_dev_h002_write_app:synthetic@127.0.0.1:5432/erpx_dev_h002_write",
            "direct": true
        });
    }
    let mut valid = document();
    direct(&mut valid);
    assert!(parses(&valid), "exact direct development databases parse");
    for url in [
        "postgres://erpx_dev_control_app:synthetic@127.0.0.1:5432/erpx_production",
        "postgres://postgres:synthetic@127.0.0.1:5432/erpx_dev_control",
        "postgres://erpx_dev_control_app:synthetic@127.0.0.1:5433/erpx_dev_control",
        "postgres://erpx_dev_control_app:synthetic@database.example.test:5432/erpx_dev_control",
    ] {
        let mut invalid = valid.clone();
        invalid["control"]["url"] = url.into();
        assert!(!parses(&invalid), "{url}");
    }
    let mut conflict = valid.clone();
    conflict["control"]["leaseToken"] = "00000000000000000000000000000000".into();
    assert!(!parses(&conflict), "direct and lease selections cannot mix");
}

#[test]
fn leased_slots_parse_single_and_multi() {
    assert!(parses(&document()), "single leased control slot");
    assert!(parses(&multi_leased()), "three leased slots parse scoped");
    let mut mixed = document();
    mixed["holdings"][0]["database"] = leased("11111111111111111111111111111111");
    assert!(parses(&mixed), "two leased slots plus direct holding parse");
    let mut full = multi_leased();
    full["controlRead"] = leased("33333333333333333333333333333333");
    full["holdings"][0]["readDatabase"] = leased("44444444444444444444444444444444");
    assert!(parses(&full), "control read and holding read leased slots parse");
    fn direct_control(value: &mut serde_json::Value) {
        value["control"] = serde_json::json!({
            "url": "postgres://erpx_dev_control_app:synthetic@127.0.0.1:5432/erpx_dev_control",
            "direct": true
        });
    }
    let mut sole_holding = document();
    direct_control(&mut sole_holding);
    sole_holding["holdings"][1]["database"] = leased("22222222222222222222222222222222");
    assert!(parses(&sole_holding), "sole leased second holding slot");
    let mut sole_control_read = document();
    direct_control(&mut sole_control_read);
    sole_control_read["controlRead"] = leased("33333333333333333333333333333333");
    assert!(parses(&sole_control_read), "sole leased control read slot");
    let mut sole_read = document();
    direct_control(&mut sole_read);
    sole_read["holdings"][0]["readDatabase"] = leased("44444444444444444444444444444444");
    assert!(parses(&sole_read), "sole leased holding read slot");
    let mut sole_projection = document();
    direct_control(&mut sole_projection);
    sole_projection["holdings"][0]["projectionDatabase"] =
        leased("55555555555555555555555555555555");
    assert!(parses(&sole_projection), "sole leased projection slot");
    let mut wrong_direct = document();
    wrong_direct["holdings"][0]["database"]["url"] =
        "postgres://erpx_dev_h002_write_app:synthetic@127.0.0.1:5432/erpx_dev_h002_write".into();
    assert!(!parses(&wrong_direct), "wrong direct holding url");
}

#[test]
fn leased_swapped_metadata_is_rejected() {
    let mut url_swap = multi_leased();
    url_swap["holdings"][0]["database"]["url"] =
        url_swap["holdings"][1]["database"]["url"].clone();
    assert!(!parses(&url_swap), "holding url-only swap");
    let mut token_swap = multi_leased();
    token_swap["holdings"][0]["database"]["leaseToken"] =
        token_swap["holdings"][1]["database"]["leaseToken"].clone();
    assert!(!parses(&token_swap), "holding token-only swap");
    let mut control_url = multi_leased();
    control_url["holdings"][0]["database"]["url"] = control_url["control"]["url"].clone();
    assert!(!parses(&control_url), "control url in holding slot");
    let mut control_token = multi_leased();
    control_token["holdings"][0]["database"]["leaseToken"] =
        control_token["control"]["leaseToken"].clone();
    assert!(!parses(&control_token), "control token in holding slot");
    let mut duplicate = multi_leased();
    duplicate["holdings"][1]["database"] = duplicate["holdings"][0]["database"].clone();
    assert!(!parses(&duplicate), "duplicate leased holding database");
    let mut control_clone = multi_leased();
    control_clone["holdings"][0]["database"] = control_clone["control"].clone();
    assert!(!parses(&control_clone), "control cloned into holding slot");
    let mut full_swap = multi_leased();
    let first = full_swap["holdings"][0]["database"].clone();
    full_swap["holdings"][0]["database"] = full_swap["holdings"][1]["database"].clone();
    full_swap["holdings"][1]["database"] = first;
    assert!(parses(&full_swap), "full swap binds by slot position");
}

#[cfg(feature = "existing-business")]
#[allow(dead_code)]
#[path = "../../../platform/composition/src/private_development_api/portal_evidence.rs"]
mod portal_evidence;

#[cfg(feature = "existing-business")]
#[tokio::test]
async fn portal_evidence_wrap_selects_preview_original_and_rejects_invalid_before_handler() {
    use axum::{
        Router,
        extract::{Path, State},
        http::{HeaderMap, Method, Request, StatusCode, header},
        response::{IntoResponse, Response},
        routing::get,
    };
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use tower::ServiceExt;
    const CONTENT: &str =
        "/api/customer-portal/{holding_slug}/attachments/attachment-links/{link_id}/content";
    const PATH: &str = "/api/customer-portal/acme/attachments/attachment-links/link-1/content";
    async fn preview_hit(
        Path((slug, link_id)): Path<(String, String)>,
        State(hits): State<Arc<AtomicUsize>>,
    ) -> Response {
        hits.fetch_add(1, Ordering::SeqCst);
        assert_eq!(slug, "acme");
        assert_eq!(link_id, "link-1");
        "preview-marker".into_response()
    }
    async fn unrelated_hit() -> &'static str {
        "unrelated-marker"
    }
    async fn evidence_hit(
        Path((slug, link_id)): Path<(String, String)>,
        State(hits): State<Arc<AtomicUsize>>,
        headers: HeaderMap,
    ) -> Response {
        hits.fetch_add(1, Ordering::SeqCst);
        assert_eq!(slug, "acme");
        assert_eq!(link_id, "link-1");
        if headers.contains_key("x-fixture-auth") {
            "evidence-marker".into_response()
        } else {
            (StatusCode::UNAUTHORIZED, "evidence-denied").into_response()
        }
    }
    async fn text(response: Response) -> String {
        String::from_utf8(
            axum::body::to_bytes(response.into_body(), 4096)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap()
    }
    async fn send(app: &Router, method: Method, uri: &str, auth: bool) -> Response {
        let mut builder = Request::builder().method(method).uri(uri);
        if auth {
            builder = builder.header("x-fixture-auth", "fixture");
        }
        app.clone()
            .oneshot(builder.body(axum::body::Body::empty()).unwrap())
            .await
            .unwrap()
    }
    let preview_hits = Arc::new(AtomicUsize::new(0));
    let evidence_hits = Arc::new(AtomicUsize::new(0));
    let preview = Router::new()
        .route(CONTENT, get(preview_hit))
        .route("/unrelated", get(unrelated_hit))
        .with_state(preview_hits.clone());
    let evidence = get(evidence_hit).with_state(evidence_hits.clone());
    let app = portal_evidence::wrap(preview, evidence);
    for uri in [
        PATH.to_owned(),
        format!("{PATH}?"),
        format!("{PATH}?variant=preview"),
    ] {
        let response = send(&app, Method::GET, &uri, false).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        assert_eq!(text(response).await, "preview-marker", "{uri}");
    }
    assert_eq!(preview_hits.load(Ordering::SeqCst), 3);
    assert_eq!(evidence_hits.load(Ordering::SeqCst), 0);
    let response = send(&app, Method::GET, &format!("{PATH}?variant=original"), true).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(text(response).await, "evidence-marker");
    let response = send(&app, Method::GET, &format!("{PATH}?variant=original"), false).await;
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert_eq!(text(response).await, "evidence-denied");
    assert_eq!(
        preview_hits.load(Ordering::SeqCst),
        3,
        "auth denial must not fall back to preview"
    );
    assert_eq!(evidence_hits.load(Ordering::SeqCst), 2);
    for uri in [
        format!("{PATH}?variant=original&variant=preview"),
        format!("{PATH}?variant=original&extra=1"),
        format!("{PATH}?variant=bogus"),
        format!("{PATH}?extra=1"),
    ] {
        let response = send(&app, Method::GET, &uri, true).await;
        assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY, "{uri}");
        assert_eq!(
            response.headers()[header::CACHE_CONTROL].to_str().unwrap(),
            "private, no-store",
            "{uri}"
        );
        assert!(text(response).await.contains("VALIDATION_FAILED"), "{uri}");
    }
    assert_eq!(
        preview_hits.load(Ordering::SeqCst),
        3,
        "invalid selector rejected before handler"
    );
    assert_eq!(
        evidence_hits.load(Ordering::SeqCst),
        2,
        "invalid selector rejected before handler"
    );
    for uri in ["/unrelated".to_owned(), "/unrelated?variant=bogus".to_owned()] {
        let response = send(&app, Method::GET, &uri, false).await;
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        assert_eq!(text(response).await, "unrelated-marker", "{uri}");
    }
    let response = send(&app, Method::HEAD, PATH, false).await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = send(&app, Method::HEAD, &format!("{PATH}?variant=original"), true).await;
    assert_eq!(response.status(), StatusCode::OK);
    let response = send(&app, Method::HEAD, &format!("{PATH}?variant=bogus"), false).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(preview_hits.load(Ordering::SeqCst), 4);
    assert_eq!(evidence_hits.load(Ordering::SeqCst), 3);
}
