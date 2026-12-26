use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_platform_runtime_server::public::{
    EmbeddedMigrationInventory, MigrationInventory, MigrationInventoryReader, foundation_router,
    foundation_router_with_inventory, inspect_migration, validate_foundation_address,
};
use tower::ServiceExt;

#[tokio::test]
async fn liveness_never_promotes_the_foundation_to_business_readiness() {
    let response = foundation_router()
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    // Public /api/health mirrors the retained TypeScript readiness route:
    // with no database-backed probe source wired, the foundation router
    // degrades closed (503) instead of answering a static ok.
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()["cache-control"], "no-store");
    let body: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap();
    assert_eq!(body["status"], "degraded");
    assert_eq!(
        body["attachments"]["migration"],
        serde_json::json!({"ready": false, "pendingHoldings": -1})
    );

    let response = foundation_router()
        .oneshot(
            Request::builder()
                .uri("/api/ready")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    let body: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), 65536).await.unwrap()).unwrap();
    assert_eq!(body["error"]["code"], "RUST_MIGRATION_INCOMPLETE");
    assert_eq!(body["pendingOwners"].as_array().unwrap().len(), 41);
}

#[tokio::test]
async fn missing_business_routes_return_generic_404_without_claiming_an_alias() {
    let response = foundation_router()
        .oneshot(
            Request::builder()
                .uri("/api/v1/holdings/acme/finance?token=not-reflected")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert!(response.headers().get("location").is_none());
    assert!(response.headers().get("set-cookie").is_none());
    assert_eq!(
        &to_bytes(response.into_body(), 65536).await.unwrap()[..],
        b"Not Found"
    );
}

#[test]
fn inventory_covers_the_owner_registry_and_does_not_claim_migration() {
    let (inventory, readiness) = inspect_migration(&EmbeddedMigrationInventory).unwrap();
    let owners: serde_json::Value = serde_json::from_str(include_str!(
        "../../../platform/contracts/src/ownership.json"
    ))
    .unwrap();
    let mut expected: Vec<_> = owners["owners"]
        .as_array()
        .unwrap()
        .iter()
        .map(|owner| owner["id"].as_str().unwrap())
        .collect();
    let mut actual: Vec<_> = inventory
        .owners
        .iter()
        .map(|owner| owner.id.as_str())
        .collect();
    expected.sort_unstable();
    actual.sort_unstable();
    assert_eq!(actual, expected);
    assert!(!readiness.ready);
    assert!(!readiness.source_acceptance);
    assert!(readiness.registered_business_owners.is_empty());
    let mut pending: Vec<_> = readiness
        .pending_owners
        .iter()
        .map(String::as_str)
        .collect();
    pending.sort_unstable();
    assert_eq!(pending, expected);
}

#[derive(Clone)]
struct Metadata(MigrationInventory);
impl MigrationInventoryReader for Metadata {
    fn inventory(&self) -> Result<MigrationInventory, String> {
        Ok(self.0.clone())
    }
}

#[tokio::test]
async fn active_metadata_cannot_substitute_for_source_registered_business_owners() {
    for claim_business_complete in [false, true] {
        let mut metadata: serde_json::Value = serde_json::from_str(include_str!(
            "../../../docs/status/rust-backend-migration.json"
        ))
        .unwrap();
        metadata["backendMigrated"] = serde_json::json!(claim_business_complete);
        for owner in metadata["owners"].as_array_mut().unwrap() {
            owner["phase"] = serde_json::json!("active");
            owner["businessMigrationComplete"] = serde_json::json!(claim_business_complete);
            for phase in owner["surfaces"].as_object_mut().unwrap().values_mut() {
                *phase = serde_json::json!("active");
            }
        }
        let reader = Metadata(serde_json::from_value(metadata).unwrap());
        let (_, readiness) = inspect_migration(&reader).unwrap();
        assert!(!readiness.ready);
        assert_eq!(readiness.pending_owners.len(), 41);
        assert!(readiness.registered_business_owners.is_empty());
        let response = foundation_router_with_inventory(reader)
            .oneshot(
                Request::builder()
                    .uri("/api/ready")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }
}

#[test]
fn unknown_duplicate_or_missing_inventory_owners_fail_closed() {
    let inventory = EmbeddedMigrationInventory.inventory().unwrap();
    let mut unknown = inventory.clone();
    unknown.owners[0].id = "not-a-real-owner".to_owned();
    let (_, readiness) = inspect_migration(&Metadata(unknown)).unwrap();
    assert!(!readiness.ready);
    assert_eq!(readiness.unknown_owners, vec!["not-a-real-owner"]);
    let mut duplicate = inventory.clone();
    duplicate.owners.push(duplicate.owners[0].clone());
    let (_, readiness) = inspect_migration(&Metadata(duplicate)).unwrap();
    assert!(!readiness.ready);
    assert_eq!(readiness.duplicate_owners, vec!["brand"]);
    let mut missing = inventory;
    missing.owners.pop();
    assert!(!inspect_migration(&Metadata(missing)).unwrap().1.ready);
}

#[test]
fn foundation_refuses_reserved_installed_or_public_listeners() {
    for port in [
        0, 3000, 3001, 3100, 3101, 3103, 3200, 3299, 5432, 5433, 5435, 8080,
    ] {
        assert!(
            validate_foundation_address(&format!("127.0.0.1:{port}")).is_err(),
            "accepted {port}"
        );
    }
    for address in [
        "0.0.0.0:3110",
        "[::]:3110",
        "localhost:3110",
        "not-an-address",
    ] {
        assert!(validate_foundation_address(address).is_err());
    }
    assert_eq!(
        validate_foundation_address("127.0.0.1:3110")
            .unwrap()
            .port(),
        3110
    );
}

#[test]
fn native_engineering_roster_matches_actual_typescript_on_json_values() {
    use erpx_platform_runtime_server::public::native_engineering_roster::validate_native_engineering_roster;
    use std::io::Write;
    let bindings = [
        "CONTROL_DB",
        "CONTROL_READ_DB",
        "H001_DB",
        "H001_READ_DB",
        "H002_DB",
        "H002_READ_DB",
        "H003_DB",
        "H003_READ_DB",
    ];
    let mut valid = serde_json::json!({"version":1,"run":"0123456789ab","sourceFingerprint":"source","fileManifestSha256":"manifest","postmasterStartedMs":1700000000000_i64,"entries":[]});
    valid["entries"] = serde_json::Value::Array(
        bindings
            .iter()
            .enumerate()
            .map(|(i, b)| serde_json::json!({"binding":b,"token":format!("{:032x}",i+1),"oid":i+1}))
            .collect(),
    );
    let mut cases = vec![valid.clone()];
    for (key, value) in [
        ("version", serde_json::json!("1")),
        ("run", serde_json::json!("other")),
        ("postmasterStartedMs", serde_json::json!(0)),
        ("postmasterStartedMs", serde_json::json!(1.5)),
        (
            "postmasterStartedMs",
            serde_json::json!(9007199254740992_u64),
        ),
        ("entries", serde_json::json!([])),
    ] {
        let mut v = valid.clone();
        v[key] = value;
        cases.push(v);
    }
    for (key, value) in [
        ("binding", serde_json::json!("H001_DB")),
        (
            "token",
            serde_json::json!("AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"),
        ),
        ("token", serde_json::json!(null)),
        ("oid", serde_json::json!(0)),
        ("oid", serde_json::json!(4294967296_u64)),
        ("oid", serde_json::json!(1.5)),
    ] {
        let mut v = valid.clone();
        v["entries"][0][key] = value;
        cases.push(v);
    }
    let mut dup_token = valid.clone();
    dup_token["entries"][1]["token"] = dup_token["entries"][0]["token"].clone();
    cases.push(dup_token);
    let mut dup_oid = valid.clone();
    dup_oid["entries"][1]["oid"] = dup_oid["entries"][0]["oid"].clone();
    cases.push(dup_oid);
    let mut array_token = valid.clone();
    array_token["entries"][0]["token"] = serde_json::json!(["00000000000000000000000000000001"]);
    cases.push(array_token.clone());
    array_token["entries"][1]["token"] = serde_json::json!(["00000000000000000000000000000001"]);
    cases.push(array_token);
    let mut extras = valid.clone();
    extras["extra"] = serde_json::json!(true);
    extras["entries"][0]["extra"] = serde_json::json!("allowed");
    cases.push(extras);
    cases.extend([
        serde_json::Value::Null,
        serde_json::json!([]),
        serde_json::json!({}),
    ]);
    let node = std::env::var("ERPX_NODE_BIN").unwrap_or_else(|_| "node".into());
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/domain/native-engineering-roster.ts");
    let script = r#"if(process.version!=='v26.11.1')throw Error('PINNED_NODE_REQUIRED');const m=await import(process.argv[1]);let data='';for await(const chunk of process.stdin)data+=chunk;const cases=JSON.parse(data);process.stdout.write(JSON.stringify(cases.map(v=>m.validateNativeEngineeringRoster(v,'0123456789ab','source','manifest'))));"#;
    let mut child = std::process::Command::new(node)
        .arg("--input-type=module")
        .arg("-e")
        .arg(script)
        .arg(path)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&serde_json::to_vec(&cases).unwrap())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "actual TS roster oracle: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let expected: Vec<bool> = serde_json::from_slice(&output.stdout).unwrap();
    let actual: Vec<bool> = cases
        .iter()
        .map(|v| {
            validate_native_engineering_roster(v, "0123456789ab", "source", "manifest").is_some()
        })
        .collect();
    assert_eq!(actual, expected);
}

// Gateway native templates (migrate.runtime.gateway-native-templates):
// the Rust constants must stay 1:1 with the lead-owned pin file slice.
#[test]
fn gateway_native_templates_match_pin_slice_exactly() {
    use erpx_platform_runtime_server::public::gateway_native_templates::*;
    fn fam(path: &str) -> Option<GwFamily> {
        if path.starts_with("iam/") {
            Some(GwFamily::Iam)
        } else if path.starts_with("leave") {
            Some(GwFamily::Leave)
        } else if path.starts_with("executive") {
            Some(GwFamily::Executive)
        } else if path.starts_with("commerce/") && path != "commerce/fulfillments/{id}/invoice" {
            Some(GwFamily::Commerce)
        } else if path.starts_with("expenses") {
            Some(GwFamily::Expenses)
        } else if path.contains("invoice") {
            Some(GwFamily::Invoicing)
        } else if path.starts_with("calendar") {
            Some(GwFamily::Calendar)
        } else {
            None
        }
    }
    let pin: serde_json::Value =
        serde_json::from_str(include_str!("../../../scripts/local/native-api-paths.json")).unwrap();
    let expected: Vec<(GwFamily, &str, &str)> = pin["holdingPaths"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| {
            let p = r["path"].as_str().unwrap();
            fam(p).map(|f| (f, r["method"].as_str().unwrap(), p))
        })
        .collect();
    let actual: Vec<(GwFamily, &str, &str)> = GW_TEMPLATES
        .iter()
        .map(|x| (x.family, x.method, x.path))
        .collect();
    assert_eq!(actual.len(), 158);
    assert_eq!(actual, expected);
    for (family, want) in [
        (GwFamily::Iam, 27),
        (GwFamily::Leave, 11),
        (GwFamily::Executive, 24),
        (GwFamily::Commerce, 52),
        (GwFamily::Expenses, 20),
        (GwFamily::Invoicing, 14),
        (GwFamily::Calendar, 10),
    ] {
        assert_eq!(gw_count(family), want, "family {}", family.as_str());
    }
    let prefixes: Vec<&str> = pin["holdingPrefixes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_str().unwrap())
        .filter(|p| fam(p) == Some(GwFamily::Calendar))
        .collect();
    let actual_prefixes: Vec<&str> = GW_PREFIXES.iter().map(|(_, p)| *p).collect();
    assert_eq!(actual_prefixes, prefixes);
    let platform: Vec<(String, String, String)> = pin["platform"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["path"].as_str().unwrap().contains("executive"))
        .map(|r| {
            (
                r["host"].as_str().unwrap().to_owned(),
                r["method"].as_str().unwrap().to_owned(),
                r["path"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    assert_eq!(GW_PLATFORM.len(), platform.len());
    for (i, (h, m, p)) in platform.iter().enumerate() {
        assert_eq!(GW_PLATFORM[i], (h.as_str(), m.as_str(), p.as_str()));
    }
}

#[test]
fn gateway_native_template_matching_mirrors_gateway_semantics() {
    use erpx_platform_runtime_server::public::gateway_native_templates::*;
    assert!(gw_is_native("POST", "leave-requests/abc/approve"));
    assert!(gw_is_native("PATCH", "leave-requests/abc"));
    assert!(gw_is_native("GET", "commerce/orders/x1"));
    assert!(gw_is_native("POST", "commerce/fulfillments/f1/invoice"));
    assert!(gw_is_native("POST", "expenses/e1/payments/p1/confirm"));
    assert!(gw_is_native("DELETE", "calendar/anything/deep"));
    assert!(gw_is_native("GET", "calendar"));
    assert!(!gw_is_native("GET", "leave-requests/abc/approve"));
    assert!(!gw_is_native("POST", "leave-requests/%2e%2e/approve"));
    assert!(!gw_is_native("POST", "leave-requests/%2F/approve"));
    assert!(!gw_is_native("POST", "leave-requests/%zz/approve"));
    assert!(!gw_is_native("DELETE", "leave-requests"));
    assert!(!gw_is_native("GET", "iam/unknown"));
    assert!(gw_is_native("GET", "iam/directory-operations"));
    assert!(gw_is_native("GET", "iam/people-access"));
    assert!(!gw_is_native("POST", "iam/directory-operations"));
    assert!(!gw_is_native("POST", "iam/people-access"));
    assert!(!gw_is_native("GET", "iam/people-access/preview"));
    assert!(!gw_is_native("GET", "iam/directory-operations/extra"));
    assert!(!gw_is_native("GET", "iam/people-access-extra"));
    assert!(gw_template_matches("a/{id}/b", "a/x%20y/b"));
    assert!(!gw_template_matches("a/{id}/b", "a/%2e/b"));
    assert!(!gw_template_matches("a/{1bad}/b", "a/x/b"));
    let expanded = gw_expand("acme.jesadakorn.com", "acme");
    assert_eq!(expanded.len(), 1 + 158 + 14);
    assert_eq!(
        expanded[0],
        "acme.jesadakorn.com|/api/v1/holdings/acme/calendar"
    );
    assert_eq!(
        expanded[1],
        "acme.jesadakorn.com|GET|/api/v1/holdings/acme/executive/connections"
    );
    assert_eq!(
        expanded[134],
        "acme.jesadakorn.com|GET|/api/v1/holdings/acme/iam/directory-operations"
    );
    assert_eq!(
        expanded[135],
        "acme.jesadakorn.com|GET|/api/v1/holdings/acme/iam/people-access"
    );
    assert_eq!(
        expanded[expanded.len() - 1],
        "ezze-dev.jesadakorn.com|DELETE|/api/mcp/executive"
    );
}

// R3 templates (integration.r3.next-api-native-reads): the pinned subset
// must stay 1:1 with the pin file in pin order; direct/transport subsets
// must stay absent from it.
#[test]
fn r3_templates_match_pin_subset_exactly() {
    use erpx_platform_runtime_server::public::r3_templates::*;
    let pin: serde_json::Value =
        serde_json::from_str(include_str!("../../../scripts/local/native-api-paths.json")).unwrap();
    let rows: Vec<(&str, &str)> = pin["holdingPaths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (r["method"].as_str().unwrap(), r["path"].as_str().unwrap()))
        .collect();
    let expected: Vec<(&str, &str)> = rows
        .iter()
        .copied()
        .filter(|x| R3_PIN.iter().any(|t| (t.method, t.path) == *x))
        .collect();
    let actual: Vec<(&str, &str)> = R3_PIN.iter().map(|x| (x.method, x.path)).collect();
    assert_eq!(actual.len(), 11);
    assert_eq!(actual, expected);
    for x in R3_DIRECT.iter().chain(R3_TRANSPORT.iter()) {
        assert!(
            !rows.contains(&(x.method, x.path)),
            "pin must not hold {}",
            x.path
        );
    }
    assert_eq!(R3_DIRECT.len(), 2);
    assert_eq!(R3_TRANSPORT.len(), 3);
}

#[test]
fn r3_template_matching_splits_pin_direct_transport() {
    use erpx_platform_runtime_server::public::r3_templates::*;
    assert!(r3_pin_is_native("POST", "people/payroll/runs/r1/approve"));
    assert!(r3_pin_is_native("GET", "assistant"));
    assert!(r3_pin_is_native("POST", "agent/workspace-read"));
    assert!(!r3_pin_is_native("GET", "agents"));
    assert!(!r3_pin_is_native("GET", "people/payroll/runs-page"));
    assert!(!r3_pin_is_native(
        "POST",
        "people/payroll/runs/%2e%2e/approve"
    ));
    assert!(!r3_pin_is_native("GET", "people/payroll/runs/r1/approve"));
    assert!(r3_direct_is_native("GET", "agents"));
    assert!(r3_direct_is_native("POST", "agents"));
    assert!(!r3_direct_is_native("DELETE", "agents"));
    assert!(!r3_direct_is_native("POST", "agent/workspace-read"));
    assert!(r3_transport_is_native("GET", "people/payroll/runs-page"));
    assert!(r3_transport_is_native("GET", "people/payroll/work-rows"));
    assert!(r3_transport_is_native(
        "POST",
        "people/payroll/groups/g1/schedule"
    ));
    assert!(!r3_transport_is_native(
        "POST",
        "people/payroll/runs/r1/calculate"
    ));
    let expanded = r3_pin_expand("acme.jesadakorn.com", "acme");
    assert_eq!(expanded.len(), 11);
    assert_eq!(
        expanded[0],
        "acme.jesadakorn.com|GET|/api/v1/holdings/acme/people/payroll/summary"
    );
    assert_eq!(
        expanded[10],
        "acme.jesadakorn.com|POST|/api/v1/holdings/acme/agent/workspace-read"
    );
}
