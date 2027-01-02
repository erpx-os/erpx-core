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
    use erpx_platform_runtime_server::public::engineering_roster::validate_native_engineering_roster;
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
    use erpx_platform_runtime_server::public::gateway_route_templates::*;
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
    assert_eq!(actual.len(), 159);
    assert_eq!(actual, expected);
    for (family, want) in [
        (GwFamily::Iam, 27),
        (GwFamily::Leave, 11),
        (GwFamily::Executive, 24),
        (GwFamily::Commerce, 53),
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
    use erpx_platform_runtime_server::public::gateway_route_templates::*;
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
    assert_eq!(expanded.len(), 1 + 159 + 14);
    assert_eq!(
        expanded[0],
        "acme.jesadakorn.com|/api/v1/holdings/acme/calendar"
    );
    assert_eq!(
        expanded[1],
        "acme.jesadakorn.com|GET|/api/v1/holdings/acme/executive/connections"
    );
    assert_eq!(
        expanded[135],
        "acme.jesadakorn.com|GET|/api/v1/holdings/acme/iam/directory-operations"
    );
    assert_eq!(
        expanded[136],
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
    use erpx_platform_runtime_server::public::read_route_templates::*;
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
    use erpx_platform_runtime_server::public::read_route_templates::*;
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

#[cfg(unix)]
mod clamscan {
    use erpx_platform_runtime_server::public::malware_scan::{
        ClamScan, MalwareScanPort, ScanOutcome, use_clamd_from_env,
    };
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        path::{Path, PathBuf},
        time::{Duration, Instant, UNIX_EPOCH},
    };

    const EPOCH_S: i64 = 1_798_611_904;
    const NOW_MS: i64 = 1_798_611_904_000 + 3_600_000;
    const VERSION: &str = "ClamAV 1.5.5/28226/Wed Dec 30 13:25:04 2026";

    async fn bounded<T>(future: impl std::future::Future<Output = T>) -> T {
        tokio::time::timeout(Duration::from_secs(3), future)
            .await
            .expect("synthetic deadline exceeded")
    }

    fn stub_raw(root: &Path, script: &str) -> PathBuf {
        let bin = root.join("clamscan-stub");
        fs::write(&bin, script).unwrap();
        fs::set_permissions(&bin, fs::Permissions::from_mode(0o755)).unwrap();
        bin
    }

    fn stub(root: &Path, version: &str, scan_body: &str) -> PathBuf {
        let version = version.replace('\'', "");
        stub_raw(
            root,
            &format!(
                "#!/bin/sh\nfor a in \"$@\"; do\n  if [ \"$a\" = \"--version\" ]; then printf '{version}\\n'; exit 0; fi\ndone\n/bin/cat >/dev/null\n{scan_body}\n"
            ),
        )
    }

    fn database(root: &Path, name: &str, content: &str, mtime_ms: Option<i64>) -> PathBuf {
        let db = root.join("db");
        fs::create_dir_all(&db).unwrap();
        if !name.is_empty() {
            let path = db.join(name);
            fs::write(&path, content).unwrap();
            if let Some(ms) = mtime_ms {
                let at = UNIX_EPOCH + Duration::from_millis(ms as u64);
                fs::File::options()
                    .write(true)
                    .open(&path)
                    .unwrap()
                    .set_times(fs::FileTimes::new().set_modified(at))
                    .unwrap();
            }
        }
        db
    }

    fn header(epoch_s: i64, version: &str) -> String {
        format!(
            "ClamAV-VDB:30 Dec 2026 06-25 +0000:{version}:355841:90:X:X:svc.clamav-publisher:{epoch_s}\nsynthetic-padding\n"
        )
    }

    fn scanner_with(bin: PathBuf, db: PathBuf, command_ms: u64, scan_ms: u64) -> ClamScan {
        ClamScan::new(
            bin,
            db,
            Duration::from_secs(86_400),
            Duration::from_millis(command_ms),
            Duration::from_millis(scan_ms),
        )
        .unwrap()
    }

    fn scanner(bin: PathBuf, db: PathBuf, scan_ms: u64) -> ClamScan {
        scanner_with(bin, db, 2_000, scan_ms)
    }

    fn ready_fixture(root: &Path, body: &str) -> (PathBuf, PathBuf) {
        let db = database(root, "daily.cld", &header(EPOCH_S, "28226"), None);
        let bin = stub(root, VERSION, body);
        (bin, db)
    }

    #[tokio::test]
    async fn clamscan_strict_clean_and_identity() {
        let dir = tempfile::tempdir().unwrap();
        let (bin, db) = ready_fixture(dir.path(), "printf 'stdin: OK\\n'; exit 0");
        let scan = scanner(bin, db, 5_000);
        assert!(format!("{scan:?}").contains("ClamScan"));
        let clone = scan.clone();
        fn assert_send<T: Send>(_: &T) {}
        assert_send(&scan.readiness(NOW_MS));
        let ready = bounded(scan.readiness(NOW_MS)).await.unwrap();
        assert_eq!(ready.engine, VERSION);
        assert_eq!(ready.definition_updated_at_ms, EPOCH_S * 1000);
        assert_send(&scan.scan(b"synthetic benign", NOW_MS));
        let (identity, outcome) = bounded(clone.scan(b"synthetic benign", NOW_MS))
            .await
            .unwrap();
        assert_eq!(identity, ready);
        assert_eq!(outcome, ScanOutcome::Clean);
    }

    #[tokio::test]
    async fn clamscan_identity_change_during_scan_fails_closed() {
        let dir = tempfile::tempdir().unwrap();
        let db = database(dir.path(), "daily.cld", &header(EPOCH_S, "28226"), None);
        let counter = dir.path().join("version-count").display().to_string();
        let bin = stub_raw(
            dir.path(),
            &format!(
                r#"#!/bin/sh
for a in "$@"; do
  if [ "$a" = "--version" ]; then
    n=0; if [ -f '{0}' ]; then n=$(/bin/cat '{0}'); fi; n=$((n+1)); printf '%s' "$n" > '{0}'
    if [ "$n" -le 1 ]; then printf '{1}\n'; else printf 'ClamAV 1.5.5/28226/Wed Dec 30 13:25:05 2026\n'; fi
    exit 0
  fi
done
/bin/cat >/dev/null
printf 'stdin: OK\n'; exit 0
"#,
                counter, VERSION
            ),
        );
        assert_eq!(
            bounded(scanner(bin, db, 5_000).scan(b"synthetic", NOW_MS))
                .await
                .unwrap_err(),
            "CLAMSCAN_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn clamscan_infected_signature_only_on_exact_pair() {
        let dir = tempfile::tempdir().unwrap();
        let (bin, db) = ready_fixture(
            dir.path(),
            "printf 'stdin: Eicar-Test-Signature FOUND\\n'; exit 1",
        );
        let (_identity, outcome) = bounded(scanner(bin, db, 5_000).scan(b"synthetic", NOW_MS))
            .await
            .unwrap();
        assert_eq!(
            outcome,
            ScanOutcome::Infected("Eicar-Test-Signature".to_owned())
        );
    }

    #[tokio::test]
    async fn clamscan_missing_final_newline_fails_closed() {
        let dir = tempfile::tempdir().unwrap();
        let (bin, db) = ready_fixture(dir.path(), "printf 'stdin: OK'; exit 0");
        assert_eq!(
            bounded(scanner(bin, db, 5_000).scan(b"synthetic", NOW_MS))
                .await
                .unwrap_err(),
            "CLAMSCAN_SCAN_RESPONSE"
        );
        let dir = tempfile::tempdir().unwrap();
        let (bin, db) = ready_fixture(dir.path(), "printf 'stdin: Synthetic.Sig FOUND'; exit 1");
        assert_eq!(
            bounded(scanner(bin, db, 5_000).scan(b"synthetic", NOW_MS))
                .await
                .unwrap_err(),
            "CLAMSCAN_SCAN_RESPONSE"
        );
    }

    #[tokio::test]
    async fn clamscan_forged_incomplete_and_limit_responses_fail_closed() {
        let cases = [
            "printf 'stdin: OK\\nextra\\n'; exit 0",
            "printf 'stdin: OK\\n' >&2; printf 'stdin: OK\\n'; exit 0",
            "printf 'leaked-secret-path\\n' >&2; printf 'stdin: OK\\n'; exit 0",
            "printf 'stdin: OK\\n'; exit 1",
            "printf 'stdin: Synthetic.Sig FOUND\\n'; exit 0",
            "printf 'stdin: OK\\n'; exit 2",
            "printf 'stdin: Heuristics.Limits.Exceeded.MaxFiles FOUND\\n'; exit 1",
            "printf 'stdin: Synthetic.Sig FOUND\\r\\n'; exit 1",
            "printf 'stdin:  FOUND\\n'; exit 1",
            "printf 'stdin:  Foo FOUND\\n'; exit 1",
            "printf 'stdin: Foo Bar FOUND\\n'; exit 1",
            "printf 'stdin: Foo\\tBar FOUND\\n'; exit 1",
            "printf 'stdin: OK FOUND\\n'; exit 1",
            "exit 0",
            "i=0; while [ $i -lt 5000 ]; do printf x; i=$((i+1)); done; exit 0",
            "printf 'skipped and assumed clean\\n'; exit 0",
        ];
        for body in cases {
            let dir = tempfile::tempdir().unwrap();
            let (bin, db) = ready_fixture(dir.path(), body);
            let error = bounded(scanner(bin, db, 5_000).scan(b"synthetic", NOW_MS))
                .await
                .unwrap_err();
            assert_eq!(error, "CLAMSCAN_SCAN_RESPONSE", "case {body}");
            assert!(!error.contains("stdin") && !error.contains('/'));
        }
    }

    #[tokio::test]
    async fn clamscan_timeout_is_bounded_and_releases_scan_slot() {
        let dir = tempfile::tempdir().unwrap();
        let db = database(dir.path(), "daily.cld", &header(EPOCH_S, "28226"), None);
        let marker = dir.path().join("seen").display().to_string();
        let bin = stub_raw(
            dir.path(),
            &format!(
                r#"#!/bin/sh
for a in "$@"; do
  if [ "$a" = "--version" ]; then printf '{0}\n'; exit 0; fi
done
/bin/cat >/dev/null
if [ ! -e '{1}' ]; then : > '{1}'; exec /bin/sleep 5; fi
printf 'stdin: OK\n'; exit 0
"#,
                VERSION, marker
            ),
        );
        let scan = scanner(bin, db, 500);
        let started = Instant::now();
        let error = bounded(scan.scan(b"synthetic", NOW_MS)).await.unwrap_err();
        assert_eq!(error, "CLAMSCAN_SCAN_TIMEOUT");
        assert!(started.elapsed() < Duration::from_secs(2));
        let (_, outcome) = bounded(scan.scan(b"synthetic", NOW_MS)).await.unwrap();
        assert_eq!(outcome, ScanOutcome::Clean);
    }

    #[tokio::test]
    async fn clamscan_timeout_kills_non_reading_flooding_child() {
        let dir = tempfile::tempdir().unwrap();
        let db = database(dir.path(), "daily.cld", &header(EPOCH_S, "28226"), None);
        let marker = dir.path().join("seen").display().to_string();
        let bin = stub_raw(
            dir.path(),
            &format!(
                r#"#!/bin/sh
for a in "$@"; do
  if [ "$a" = "--version" ]; then printf '{0}\n'; exit 0; fi
done
if [ ! -e '{1}' ]; then : > '{1}'; i=0; while [ $i -lt 5000 ]; do printf x; i=$((i+1)); done; exec /bin/sleep 5; fi
/bin/cat >/dev/null
printf 'stdin: OK\n'; exit 0
"#,
                VERSION, marker
            ),
        );
        let scan = scanner(bin, db, 1_000);
        let payload = vec![0u8; 256 * 1024];
        let started = Instant::now();
        let error = bounded(scan.scan(&payload, NOW_MS)).await.unwrap_err();
        assert_eq!(error, "CLAMSCAN_SCAN_TIMEOUT");
        assert!(started.elapsed() < Duration::from_secs(2));
        let (_, outcome) = bounded(scan.scan(b"synthetic", NOW_MS)).await.unwrap();
        assert_eq!(outcome, ScanOutcome::Clean);
    }

    #[tokio::test]
    async fn clamscan_refuses_empty_and_oversize_before_spawn() {
        let dir = tempfile::tempdir().unwrap();
        let (bin, db) = ready_fixture(dir.path(), "exec /bin/sleep 5");
        let scan = scanner(bin, db, 5_000);
        let started = Instant::now();
        assert_eq!(
            bounded(scan.scan(b"", NOW_MS)).await.unwrap_err(),
            "CLAMSCAN_STREAM_LIMIT"
        );
        let big = vec![0u8; 10 * 1024 * 1024 + 1];
        assert_eq!(
            bounded(scan.scan(&big, NOW_MS)).await.unwrap_err(),
            "CLAMSCAN_STREAM_LIMIT"
        );
        assert!(started.elapsed() < Duration::from_secs(2));
        let dir = tempfile::tempdir().unwrap();
        let (bin, db) = ready_fixture(dir.path(), "printf 'stdin: OK\\n'; exit 0");
        let exact = vec![0u8; 10 * 1024 * 1024];
        let (_, outcome) = bounded(scanner(bin, db, 5_000).scan(&exact, NOW_MS))
            .await
            .unwrap();
        assert_eq!(outcome, ScanOutcome::Clean);
    }

    #[tokio::test]
    async fn clamscan_padded_daily_header_with_binary_tail() {
        let dir = tempfile::tempdir().unwrap();
        let db = database(dir.path(), "", "", None);
        let mut bytes = header(EPOCH_S, "28226").into_bytes();
        bytes.extend_from_slice(&[0xFF; 8]);
        while bytes.len() < 512 {
            bytes.push(b'x');
        }
        bytes.extend_from_slice(&[0xFF; 256]);
        fs::write(db.join("daily.cld"), &bytes).unwrap();
        let bin = stub(dir.path(), VERSION, "printf 'stdin: OK\\n'; exit 0");
        let ready = bounded(scanner(bin, db, 5_000).readiness(NOW_MS))
            .await
            .unwrap();
        assert_eq!(ready.definition_updated_at_ms, EPOCH_S * 1000);
        let dir = tempfile::tempdir().unwrap();
        let db = database(dir.path(), "", "", None);
        let line = header(EPOCH_S, "28226");
        let line = line.split('\n').next().unwrap();
        let mut bytes = line.as_bytes().to_owned();
        bytes.extend_from_slice(&[0xFF; 600]);
        fs::write(db.join("daily.cld"), &bytes).unwrap();
        let bin = stub(dir.path(), VERSION, "printf 'stdin: OK\\n'; exit 0");
        assert_eq!(
            bounded(scanner(bin, db, 5_000).readiness(NOW_MS))
                .await
                .unwrap_err(),
            "CLAMAV_DEFINITIONS_INVALID"
        );
    }

    #[tokio::test]
    async fn clamscan_freshness_uses_daily_header_epoch_not_mtime() {
        let dir = tempfile::tempdir().unwrap();
        let stale_db = database(
            dir.path(),
            "daily.cld",
            &header(EPOCH_S - 90_000, "28226"),
            Some(NOW_MS),
        );
        let bin = stub(dir.path(), VERSION, "printf 'stdin: OK\\n'; exit 0");
        assert_eq!(
            bounded(scanner(bin.clone(), stale_db.clone(), 5_000).readiness(NOW_MS))
                .await
                .unwrap_err(),
            "CLAMAV_DEFINITIONS_STALE"
        );
        assert_eq!(
            bounded(scanner(bin.clone(), stale_db, 5_000).scan(b"synthetic", NOW_MS))
                .await
                .unwrap_err(),
            "CLAMAV_DEFINITIONS_STALE"
        );
        let future_dir = tempfile::tempdir().unwrap();
        let future_db = database(
            future_dir.path(),
            "daily.cvd",
            &header(EPOCH_S + 90_000, "28226"),
            Some(NOW_MS),
        );
        let future_bin = stub(future_dir.path(), VERSION, "printf 'stdin: OK\\n'; exit 0");
        assert_eq!(
            bounded(scanner(future_bin, future_db, 5_000).readiness(NOW_MS))
                .await
                .unwrap_err(),
            "CLAMAV_DEFINITIONS_INVALID"
        );
        let boundary_dir = tempfile::tempdir().unwrap();
        let boundary_db = database(
            boundary_dir.path(),
            "daily.cld",
            &header(EPOCH_S - 82_800, "28226"),
            None,
        );
        let boundary_bin = stub(
            boundary_dir.path(),
            VERSION,
            "printf 'stdin: OK\\n'; exit 0",
        );
        let ready = bounded(scanner(boundary_bin, boundary_db, 5_000).readiness(NOW_MS))
            .await
            .unwrap();
        assert_eq!(ready.definition_updated_at_ms, (EPOCH_S - 82_800) * 1000);
        let older_dir = tempfile::tempdir().unwrap();
        let older_db = database(
            older_dir.path(),
            "daily.cld",
            &header(EPOCH_S - 82_801, "28226"),
            None,
        );
        let older_bin = stub(older_dir.path(), VERSION, "printf 'stdin: OK\\n'; exit 0");
        assert_eq!(
            bounded(scanner(older_bin, older_db, 5_000).readiness(NOW_MS))
                .await
                .unwrap_err(),
            "CLAMAV_DEFINITIONS_STALE"
        );
        let mixed_dir = tempfile::tempdir().unwrap();
        let mixed_db = database(
            mixed_dir.path(),
            "daily.cld",
            &header(EPOCH_S, "28226"),
            None,
        );
        fs::write(mixed_db.join("daily.cvd"), "garbage\n").unwrap();
        let mixed_bin = stub(mixed_dir.path(), VERSION, "printf 'stdin: OK\\n'; exit 0");
        assert_eq!(
            bounded(scanner(mixed_bin, mixed_db, 5_000).readiness(NOW_MS))
                .await
                .unwrap_err(),
            "CLAMAV_DEFINITIONS_INVALID"
        );
        let eol_dir = tempfile::tempdir().unwrap();
        let line = header(EPOCH_S, "28226");
        let line = line.split('\n').next().unwrap().to_owned();
        let eol_db = database(eol_dir.path(), "daily.cld", &line, None);
        let eol_bin = stub(eol_dir.path(), VERSION, "printf 'stdin: OK\\n'; exit 0");
        let ready = bounded(scanner(eol_bin, eol_db, 5_000).readiness(NOW_MS))
            .await
            .unwrap();
        assert_eq!(ready.definition_updated_at_ms, EPOCH_S * 1000);
    }

    #[tokio::test]
    async fn clamscan_missing_garbage_and_version_mismatch_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        let empty_db = database(dir.path(), "", "", None);
        let bin = stub(dir.path(), VERSION, "printf 'stdin: OK\\n'; exit 0");
        assert_eq!(
            bounded(scanner(bin, empty_db, 5_000).readiness(NOW_MS))
                .await
                .unwrap_err(),
            "CLAMAV_DEFINITIONS_MISSING"
        );
        let garbage_dir = tempfile::tempdir().unwrap();
        let garbage_db = database(garbage_dir.path(), "daily.cld", "not a header\n", None);
        let garbage_bin = stub(garbage_dir.path(), VERSION, "printf 'stdin: OK\\n'; exit 0");
        assert_eq!(
            bounded(scanner(garbage_bin, garbage_db, 5_000).readiness(NOW_MS))
                .await
                .unwrap_err(),
            "CLAMAV_DEFINITIONS_INVALID"
        );
        let mismatch_dir = tempfile::tempdir().unwrap();
        let mismatch_db = database(
            mismatch_dir.path(),
            "daily.cld",
            &header(EPOCH_S, "28226"),
            None,
        );
        let mismatch_bin = stub(
            mismatch_dir.path(),
            "ClamAV 1.5.5/99999/Wed Dec 30 13:25:04 2026",
            "printf 'stdin: OK\\n'; exit 0",
        );
        let error = bounded(scanner(mismatch_bin, mismatch_db, 5_000).readiness(NOW_MS))
            .await
            .unwrap_err();
        assert_eq!(error, "CLAMSCAN_UNAVAILABLE");
        assert!(!error.contains("99999"));
    }

    #[tokio::test]
    async fn clamscan_version_output_edges_are_strict() {
        let dir = tempfile::tempdir().unwrap();
        let db = database(dir.path(), "daily.cld", &header(EPOCH_S, "28226"), None);
        let bin = stub(dir.path(), "ClamAV 1.5.5", "printf 'stdin: OK\\n'; exit 0");
        assert_eq!(
            bounded(scanner(bin, db, 5_000).readiness(NOW_MS))
                .await
                .unwrap_err(),
            "CLAMSCAN_SCAN_RESPONSE"
        );
        let dir = tempfile::tempdir().unwrap();
        let db = database(dir.path(), "daily.cld", &header(EPOCH_S, "28226"), None);
        let bin = stub(
            dir.path(),
            "ClamAV 1.5.5/28226/",
            "printf 'stdin: OK\\n'; exit 0",
        );
        assert_eq!(
            bounded(scanner(bin, db, 5_000).readiness(NOW_MS))
                .await
                .unwrap_err(),
            "CLAMSCAN_UNAVAILABLE"
        );
        let dir = tempfile::tempdir().unwrap();
        let db = database(dir.path(), "daily.cld", &header(EPOCH_S, "28226"), None);
        let bin = stub_raw(
            dir.path(),
            &format!(
                r#"#!/bin/sh
for a in "$@"; do
  if [ "$a" = "--version" ]; then printf '{}'; exit 0; fi
done
/bin/cat >/dev/null
printf 'stdin: OK\n'; exit 0
"#,
                VERSION
            ),
        );
        assert_eq!(
            bounded(scanner(bin, db, 5_000).readiness(NOW_MS))
                .await
                .unwrap_err(),
            "CLAMSCAN_SCAN_RESPONSE"
        );
        let dir = tempfile::tempdir().unwrap();
        let db = database(dir.path(), "daily.cld", &header(EPOCH_S, "28226"), None);
        let bin = stub_raw(
            dir.path(),
            &format!(
                r#"#!/bin/sh
for a in "$@"; do
  if [ "$a" = "--version" ]; then printf '{}\nextra\n'; exit 0; fi
done
/bin/cat >/dev/null
printf 'stdin: OK\n'; exit 0
"#,
                VERSION
            ),
        );
        assert_eq!(
            bounded(scanner(bin, db, 5_000).readiness(NOW_MS))
                .await
                .unwrap_err(),
            "CLAMSCAN_SCAN_RESPONSE"
        );
        let dir = tempfile::tempdir().unwrap();
        let db = database(dir.path(), "daily.cld", &header(EPOCH_S, "28226"), None);
        let bin = stub_raw(
            dir.path(),
            &format!(
                r#"#!/bin/sh
for a in "$@"; do
  if [ "$a" = "--version" ]; then printf '{}\n'; exit 3; fi
done
/bin/cat >/dev/null
printf 'stdin: OK\n'; exit 0
"#,
                VERSION
            ),
        );
        assert_eq!(
            bounded(scanner(bin, db, 5_000).readiness(NOW_MS))
                .await
                .unwrap_err(),
            "CLAMSCAN_UNAVAILABLE"
        );
    }

    #[tokio::test]
    async fn clamscan_scan_argv_sets_hard_max_scantime() {
        let dir = tempfile::tempdir().unwrap();
        let db = database(dir.path(), "daily.cld", &header(EPOCH_S, "28226"), None);
        let bin = stub_raw(
            dir.path(),
            r#"#!/bin/sh
for a in "$@"; do
  if [ "$a" = "--version" ]; then printf 'ClamAV 1.5.5/28226/Wed Dec 30 13:25:04 2026\n'; exit 0; fi
done
a=0; b=0; c=0; d=0; e=0
for x in "$@"; do
  case "$x" in
    --max-scantime=60000) a=1 ;;
    --fail-if-cvd-older-than=1) b=1 ;;
    --max-scansize=10485760) c=1 ;;
    --max-filesize=10485760) d=1 ;;
    -) e=1 ;;
  esac
done
if [ $a -eq 1 ] && [ $b -eq 1 ] && [ $c -eq 1 ] && [ $d -eq 1 ] && [ $e -eq 1 ]; then
  /bin/cat >/dev/null
  printf 'stdin: OK\n'; exit 0
fi
exit 99
"#,
        );
        let (_, outcome) = bounded(scanner(bin, db, 5_000).scan(b"synthetic", NOW_MS))
            .await
            .unwrap();
        assert_eq!(outcome, ScanOutcome::Clean);
    }

    #[tokio::test]
    async fn clamscan_readiness_and_scan_deadlines_are_bounded() {
        let dir = tempfile::tempdir().unwrap();
        let db = database(dir.path(), "daily.cld", &header(EPOCH_S, "28226"), None);
        let bin = stub_raw(
            dir.path(),
            r#"#!/bin/sh
for a in "$@"; do
  if [ "$a" = "--version" ]; then exec /bin/sleep 5; fi
done
exec /bin/sleep 5
"#,
        );
        let started = Instant::now();
        let error = bounded(scanner_with(bin.clone(), db.clone(), 200, 5_000).readiness(NOW_MS))
            .await
            .unwrap_err();
        assert_eq!(error, "CLAMSCAN_COMMAND_TIMEOUT");
        assert!(started.elapsed() < Duration::from_secs(2));
        let started = Instant::now();
        let error = bounded(scanner_with(bin, db, 2_000, 200).scan(b"synthetic", NOW_MS))
            .await
            .unwrap_err();
        assert_eq!(error, "CLAMSCAN_SCAN_TIMEOUT");
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn clamscan_rejects_relative_paths_and_out_of_range_durations() {
        let dir = tempfile::tempdir().unwrap();
        let db = database(dir.path(), "daily.cld", &header(EPOCH_S, "28226"), None);
        let good = stub(dir.path(), VERSION, "exit 0");
        for binary in [
            PathBuf::from("clamscan"),
            PathBuf::from("relative/clamscan"),
        ] {
            assert_eq!(
                ClamScan::new(
                    binary,
                    db.clone(),
                    Duration::from_secs(86_400),
                    Duration::from_millis(2_000),
                    Duration::from_millis(5_000),
                )
                .unwrap_err(),
                "CLAMSCAN_CONFIGURATION"
            );
        }
        assert_eq!(
            ClamScan::new(
                good.clone(),
                PathBuf::from("relative-db"),
                Duration::from_secs(86_400),
                Duration::from_millis(2_000),
                Duration::from_millis(5_000),
            )
            .unwrap_err(),
            "CLAMSCAN_CONFIGURATION"
        );
        for (max_age, command, scan) in [
            (
                Duration::from_secs(59),
                Duration::from_millis(2_000),
                Duration::from_millis(5_000),
            ),
            (
                Duration::from_secs(86_400),
                Duration::from_millis(24),
                Duration::from_millis(5_000),
            ),
            (
                Duration::from_secs(86_400),
                Duration::from_millis(5_001),
                Duration::from_millis(5_000),
            ),
            (
                Duration::from_secs(86_400),
                Duration::from_millis(2_000),
                Duration::from_millis(30_001),
            ),
            (
                Duration::from_secs(86_400),
                Duration::from_millis(2_000),
                Duration::from_millis(24),
            ),
        ] {
            assert!(ClamScan::new(good.clone(), db.clone(), max_age, command, scan).is_err());
        }
        for (max_age, command, scan) in [
            (
                Duration::from_secs(60),
                Duration::from_millis(25),
                Duration::from_millis(25),
            ),
            (
                Duration::from_secs(86_400),
                Duration::from_millis(5_000),
                Duration::from_millis(30_000),
            ),
        ] {
            assert!(ClamScan::new(good.clone(), db.clone(), max_age, command, scan).is_ok());
        }
    }

    #[tokio::test]
    async fn clamscan_missing_binary_fails_closed_at_spawn() {
        let dir = tempfile::tempdir().unwrap();
        let db = database(dir.path(), "daily.cld", &header(EPOCH_S, "28226"), None);
        let missing = dir.path().join("missing-clamscan");
        assert_eq!(
            bounded(scanner(missing, db, 5_000).readiness(NOW_MS))
                .await
                .unwrap_err(),
            "CLAMSCAN_UNAVAILABLE"
        );
    }

    #[test]
    fn clamscan_env_reads_without_mutating_global_state() {
        match use_clamd_from_env() {
            Ok(true) => assert!(ClamScan::from_env().is_err()),
            Ok(false) => match ClamScan::from_env() {
                Ok(_) => {}
                Err(code) => assert_eq!(code, "CLAMSCAN_CONFIGURATION"),
            },
            Err(code) => {
                assert_eq!(code, "CLAMSCAN_CONFIGURATION");
                assert_eq!(ClamScan::from_env().unwrap_err(), "CLAMSCAN_CONFIGURATION");
            }
        }
    }

    #[tokio::test]
    async fn clamscan_scan_deadline_bounds_post_scan_readiness() {
        let dir = tempfile::tempdir().unwrap();
        let db = database(dir.path(), "daily.cld", &header(EPOCH_S, "28226"), None);
        let counter = dir.path().join("version-count").display().to_string();
        let bin = stub_raw(
            dir.path(),
            &format!(
                r#"#!/bin/sh
for a in "$@"; do
  if [ "$a" = "--version" ]; then
    n=0; if [ -f '{0}' ]; then n=$(/bin/cat '{0}'); fi; n=$((n+1)); printf '%s' "$n" > '{0}'
    if [ "$n" -le 1 ]; then printf '{1}\n'; exit 0; fi
    exec /bin/sleep 5
  fi
done
/bin/cat >/dev/null
printf 'stdin: OK\n'; exit 0
"#,
                counter, VERSION
            ),
        );
        let started = Instant::now();
        let error = bounded(scanner_with(bin, db, 5_000, 700).scan(b"synthetic", NOW_MS))
            .await
            .unwrap_err();
        assert_eq!(error, "CLAMSCAN_SCAN_TIMEOUT");
        assert!(started.elapsed() < Duration::from_secs(2));
    }
}
