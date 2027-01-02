#[allow(dead_code)]
#[path = "../../support/finance/review-composition.rs"]
mod finance_facts;
#[allow(dead_code)]
#[path = "../../support/runtime/private-session-config.rs"]
mod fixture;
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use erpx_identity_access_server::public::SystemAuthenticationSecrets;
use erpx_platform_composition::private_development_api::*;
use finance_facts::account;
use fixture::cookie;
async fn document(system: &account::System) -> serde_json::Value {
    fixture::document(&system.control, &system.holdings).await
}
use std::sync::Arc;
use tower::ServiceExt;

#[cfg(feature = "existing-business")]
pub const FINANCE_WORKFLOW_MANIFEST_ENV: &str = "ERPX_FINANCE_WORKFLOW_MANIFEST";
#[cfg(feature = "existing-business")]
#[allow(dead_code)]
pub fn finance_workflow_manifest() -> String {
    anchor().0.clone()
}
#[cfg(feature = "existing-business")]
#[allow(dead_code)]
pub fn finance_workflow_trust() -> String {
    anchor().1.clone()
}
#[cfg(feature = "existing-business")]
#[allow(dead_code)]
pub const FINANCE_REEXEC_ENV: &str = "ERPX_PRIVATE_SESSION_FINANCE_REEXEC";
#[cfg(feature = "existing-business")]
#[allow(dead_code)]
pub fn ensure_finance_reexec(test: &str) -> bool {
    let trust_env = erpx_platform_composition::catalog_verify::TRUST_ENV;
    let trust = std::env::var(trust_env).unwrap_or_default();
    let manifest = std::env::var(FINANCE_WORKFLOW_MANIFEST_ENV).unwrap_or_default();
    if std::env::var(FINANCE_REEXEC_ENV).as_deref() == Ok(test) {
        assert!(
            !trust.is_empty() && !manifest.is_empty(),
            "finance re-exec child missing verified trust pair"
        );
        assert_eq!(finance_workflow_manifest(), manifest);
        assert_eq!(finance_workflow_trust(), trust);
        return false;
    }
    if !trust.is_empty() || !manifest.is_empty() {
        assert_eq!(finance_workflow_manifest(), manifest);
        assert_eq!(finance_workflow_trust(), trust);
        return false;
    }
    let manifest = finance_workflow_manifest();
    let trust = finance_workflow_trust();
    assert!(
        !manifest.is_empty() && !trust.is_empty(),
        "finance re-exec verified trust pair unavailable"
    );
    let mut child = std::process::Command::new(
        std::env::current_exe().expect("finance re-exec test binary path"),
    );
    child.env_clear();
    for name in ["PATH", "HOME", "TMPDIR", "ERPX_TEST_ADMIN_URL", "ERPX_TEST_PG_BIN"] {
        if let Some(value) = std::env::var_os(name) {
            child.env(name, value);
        }
    }
    let output = child
        .env(trust_env, &trust)
        .env(FINANCE_WORKFLOW_MANIFEST_ENV, &manifest)
        .env(FINANCE_REEXEC_ENV, test)
        .args([test, "--exact"])
        .output()
        .expect("finance re-exec child run");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "finance re-exec child {test} failed ({}):\n{stdout}\n{stderr}",
        output.status
    );
    assert!(
        stdout.contains(&format!("test {test} ... ok")),
        "finance re-exec child {test} did not execute:\n{stdout}\n{stderr}"
    );
    assert!(
        stdout.contains("1 passed"),
        "finance re-exec child {test} did not execute:\n{stdout}\n{stderr}"
    );
    true
}
#[cfg(feature = "existing-business")]
fn anchor() -> &'static (String, String) {
    use std::sync::OnceLock;
    static ANCHOR: OnceLock<(String, String)> = OnceLock::new();
    ANCHOR.get_or_init(|| {
    use erpx_catalog::{
        Ed25519Trust, Manifest, Migration, ProductId, RingSeal, SealPort, Surface, TrustSnapshot,
        TrustedEntry, Version, WorkflowRef, sign,
    };
    use erpx_platform_composition::workflow_install::{
        MandatoryWorkflowAdmission, SignedManifestTrust, load_trust,
    };
    use erpx_platform_shared_server::public::CompanyId;
    let company = CompanyId::new("company").unwrap();
    let trust_env = erpx_platform_composition::catalog_verify::TRUST_ENV;
    let trust_path = std::env::var(trust_env).unwrap_or_default();
    let manifest_env = std::env::var(FINANCE_WORKFLOW_MANIFEST_ENV).unwrap_or_default();
    if trust_path.is_empty() != manifest_env.is_empty() {
        panic!(
            "ARCH-05 canonical signer absent: ERPX_CATALOG_TRUST_CONFIG and ERPX_FINANCE_WORKFLOW_MANIFEST must be set together or both unset; partial trust configuration refused"
        );
    }
    if !trust_path.is_empty() {
        let trust = load_trust(std::path::Path::new(&trust_path)).unwrap_or_else(|error| {
            panic!(
                "ARCH-05 canonical signer absent: ERPX_CATALOG_TRUST_CONFIG snapshot rejected: {}",
                error.code
            )
        });
        let raw = std::fs::read_to_string(&manifest_env).unwrap_or_else(|_| {
            panic!("ARCH-05 canonical signer absent: signed finance manifest unreadable at ERPX_FINANCE_WORKFLOW_MANIFEST")
        });
        let manifest = Manifest::from_json(&raw).unwrap_or_else(|_| {
            panic!("ARCH-05 canonical signer absent: signed finance manifest invalid at ERPX_FINANCE_WORKFLOW_MANIFEST")
        });
        MandatoryWorkflowAdmission::from_verified_manifest(&trust, &manifest, &company)
            .unwrap_or_else(|error| {
                panic!(
                    "ARCH-05 canonical signer absent: signed finance manifest rejected for company company: {}",
                    error.code
                )
            });
        return (manifest_env, trust_path);
    }
    let key = RingSeal.generate().unwrap();
    let mut manifest = Manifest {
        schema: 1,
        product_id: ProductId::new("finance").unwrap(),
        owner: "finance-team".into(),
        publisher: "ERPX".into(),
        version: Version::new(1, 0, 0),
        digest: "a".repeat(64),
        signature: None,
        provides_api_major: 3,
        requires_api_major_min: 2,
        surfaces: vec![Surface::Standalone],
        permissions: Vec::new(),
        routes: vec!["/finance".into()],
        entrypoint: "/finance".into(),
        depends_on: Vec::new(),
        companies: vec![company.as_str().to_owned()],
        migration: Migration {
            id: "m1".into(),
            reversible: true,
        },
        default_workflow: Some(WorkflowRef::new("approve", 3).unwrap()),
    };
    manifest.signature = Some(sign(key.pkcs8(), &manifest).unwrap());
    let entry = TrustedEntry::new(
        manifest.publisher.clone(),
        manifest.owner.clone(),
        manifest.product_id.clone(),
        &hex::encode(key.public_key()),
    )
    .unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let snapshot = TrustSnapshot::new(vec![entry], now, 86_400);
    let trust =
        SignedManifestTrust::new(Ed25519Trust::from_snapshot(snapshot.clone(), now).unwrap());
    MandatoryWorkflowAdmission::from_verified_manifest(&trust, &manifest, &company).unwrap_or_else(
        |error| {
            panic!(
                "ARCH-05 signed finance workflow admission rejected for company company: {}",
                error.code
            )
        },
    );
    let dir = anchor_dir();
    let manifest_file = dir.join("finance-workflow-manifest.json");
    let trust_file = dir.join("finance-workflow-trust.json");
    write_anchor_file(
        &manifest_file,
        &serde_json::to_string(&manifest).unwrap(),
        "ARCH-05 signed finance workflow manifest unwritable",
    );
    let trust_json = serde_json::json!({
        "issued_at_unix": snapshot.issued_at_unix,
        "max_age_secs": snapshot.max_age_secs,
        "entries": snapshot.entries.iter().map(|entry| serde_json::json!({
            "publisher": entry.publisher,
            "owner": entry.owner,
            "product_id": entry.product_id.as_str(),
            "public_key_hex": hex::encode(entry.public_key),
        })).collect::<Vec<_>>(),
    });
    write_anchor_file(
        &trust_file,
        &serde_json::to_string(&trust_json).unwrap(),
        "ARCH-05 signed finance workflow trust unwritable",
    );
    let file_trust = load_trust(&trust_file).unwrap_or_else(|error| {
        panic!(
            "ARCH-05 signed finance workflow trust unwritable: {}",
            error.code
        )
    });
    let raw = std::fs::read_to_string(&manifest_file)
        .unwrap_or_else(|_| panic!("ARCH-05 signed finance workflow manifest unwritable"));
    let verified = Manifest::from_json(&raw)
        .unwrap_or_else(|_| panic!("ARCH-05 signed finance workflow manifest unwritable"));
    MandatoryWorkflowAdmission::from_verified_manifest(&file_trust, &verified, &company)
        .unwrap_or_else(|error| {
            panic!(
                "ARCH-05 signed finance workflow admission rejected for company company: {}",
                error.code
            )
        });
    (
        manifest_file.display().to_string(),
        trust_file.display().to_string(),
    )
    })
}
#[cfg(feature = "existing-business")]
fn anchor_token() -> String {
    use std::io::Read as _;
    let mut bytes = [0u8; 16];
    if let Ok(mut file) = std::fs::File::open("/dev/urandom") {
        if file.read_exact(&mut bytes).is_ok() {
            return hex::encode(bytes);
        }
    }
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos() as u64)
        .unwrap_or(0);
    let mixed = now
        ^ (u64::from(std::process::id()) << 32)
        ^ COUNTER
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_mul(0x9e37_79b9_7f4a_7c15);
    hex::encode(mixed.to_be_bytes())
}
#[cfg(feature = "existing-business")]
fn anchor_dir() -> std::path::PathBuf {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    for _ in 0..64 {
        let candidate =
            std::env::temp_dir().join(format!("erpx-finance-workflow-anchor-{}", anchor_token()));
        match std::fs::DirBuilder::new().mode(0o700).create(&candidate) {
            Ok(()) => {
                let meta = std::fs::symlink_metadata(&candidate).unwrap_or_else(|_| {
                    panic!("ARCH-05 signed finance workflow anchor directory unavailable")
                });
                assert!(
                    meta.is_dir()
                        && !meta.file_type().is_symlink()
                        && meta.permissions().mode() & 0o077 == 0,
                    "ARCH-05 signed finance workflow anchor directory unavailable"
                );
                return candidate.canonicalize().unwrap_or_else(|_| {
                    panic!("ARCH-05 signed finance workflow anchor directory unavailable")
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => panic!("ARCH-05 signed finance workflow anchor directory unavailable"),
        }
    }
    panic!("ARCH-05 signed finance workflow anchor directory unavailable")
}
#[cfg(feature = "existing-business")]
fn write_anchor_file(path: &std::path::Path, contents: &str, message: &'static str) {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .unwrap_or_else(|_| panic!("{}", message));
    file.write_all(contents.as_bytes())
        .unwrap_or_else(|_| panic!("{}", message));
}
#[cfg(feature = "existing-business")]
pub const ADMISSION_CASE_ENV: &str = "ERPX_PRIVATE_SESSION_ADMISSION_CASE";
#[cfg(feature = "existing-business")]
pub const ADMISSION_MANIFEST_ENV: &str = "ERPX_PRIVATE_SESSION_ADMISSION_MANIFEST";
#[cfg(feature = "existing-business")]
fn admission_files() -> (String, String, String, String, String) {
    use erpx_catalog::{
        Manifest, Migration, ProductId, RingSeal, SealPort, Surface, TrustSnapshot, TrustedEntry,
        Version, WorkflowRef, sign,
    };
    use erpx_platform_composition::workflow_install::{MandatoryWorkflowAdmission, load_trust};
    use erpx_platform_shared_server::public::CompanyId;
    let key = RingSeal.generate().unwrap();
    let signed = |companies: Vec<String>| {
        let mut manifest = Manifest {
            schema: 1,
            product_id: ProductId::new("finance").unwrap(),
            owner: "finance-team".into(),
            publisher: "ERPX".into(),
            version: Version::new(1, 0, 0),
            digest: "a".repeat(64),
            signature: None,
            provides_api_major: 3,
            requires_api_major_min: 2,
            surfaces: vec![Surface::Standalone],
            permissions: Vec::new(),
            routes: vec!["/finance".into()],
            entrypoint: "/finance".into(),
            depends_on: Vec::new(),
            companies,
            migration: Migration {
                id: "m1".into(),
                reversible: true,
            },
            default_workflow: Some(WorkflowRef::new("approve", 3).unwrap()),
        };
        manifest.signature = Some(sign(key.pkcs8(), &manifest).unwrap());
        manifest
    };
    let valid = signed(vec!["company".into()]);
    let foreign = signed(vec!["foreign-company".into()]);
    let entry = TrustedEntry::new(
        valid.publisher.clone(),
        valid.owner.clone(),
        valid.product_id.clone(),
        &hex::encode(key.public_key()),
    )
    .unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let snapshot = TrustSnapshot::new(vec![entry], now, 86_400);
    let dir = anchor_dir();
    let valid_file = dir.join("admission-manifest.json");
    let foreign_file = dir.join("admission-foreign-manifest.json");
    let bogus_file = dir.join("admission-bogus-manifest.json");
    let trust_file = dir.join("admission-trust.json");
    write_anchor_file(
        &valid_file,
        &serde_json::to_string(&valid).unwrap(),
        "site-a admission manifest unwritable",
    );
    write_anchor_file(
        &foreign_file,
        &serde_json::to_string(&foreign).unwrap(),
        "site-a admission manifest unwritable",
    );
    write_anchor_file(
        &bogus_file,
        "not-json",
        "site-a admission manifest unwritable",
    );
    let trust_json = serde_json::json!({
        "issued_at_unix": snapshot.issued_at_unix,
        "max_age_secs": snapshot.max_age_secs,
        "entries": snapshot.entries.iter().map(|entry| serde_json::json!({
            "publisher": entry.publisher,
            "owner": entry.owner,
            "product_id": entry.product_id.as_str(),
            "public_key_hex": hex::encode(entry.public_key),
        })).collect::<Vec<_>>(),
    });
    write_anchor_file(
        &trust_file,
        &serde_json::to_string(&trust_json).unwrap(),
        "site-a admission trust unwritable",
    );
    let file_trust = load_trust(&trust_file).unwrap_or_else(|error| {
        panic!("site-a admission trust unwritable: {}", error.code)
    });
    let raw = std::fs::read_to_string(&valid_file)
        .unwrap_or_else(|_| panic!("site-a admission manifest unwritable"));
    let verified = Manifest::from_json(&raw)
        .unwrap_or_else(|_| panic!("site-a admission manifest unwritable"));
    MandatoryWorkflowAdmission::from_verified_manifest(
        &file_trust,
        &verified,
        &CompanyId::new("company").unwrap(),
    )
    .unwrap_or_else(|error| {
        panic!(
            "site-a admission ephemeral pair rejected for company company: {}",
            error.code
        )
    });
    (
        dir.display().to_string(),
        valid_file.display().to_string(),
        foreign_file.display().to_string(),
        bogus_file.display().to_string(),
        trust_file.display().to_string(),
    )
}
#[cfg(feature = "existing-business")]
fn ensure_admission_case(test: &str) -> bool {
    if std::env::var(ADMISSION_CASE_ENV).is_ok() {
        assert!(
            std::env::var("ERPX_TEST_ADMIN_URL").is_ok_and(|value| !value.is_empty()),
            "site-a admission child requires ERPX_TEST_ADMIN_URL"
        );
        return false;
    }
    let (dir, valid, foreign, bogus, trust) = admission_files();
    let absent_manifest = format!("{dir}/absent-manifest.json");
    let absent_trust = format!("{dir}/absent-trust.json");
    let trust_env = erpx_platform_composition::catalog_verify::TRUST_ENV;
    for (case, manifest, case_trust) in [
        ("trust-absent", valid.as_str(), None),
        ("trust-empty", valid.as_str(), Some("")),
        ("trust-invalid", valid.as_str(), Some(absent_trust.as_str())),
        ("manifest-absent", absent_manifest.as_str(), Some(trust.as_str())),
        ("manifest-invalid", bogus.as_str(), Some(trust.as_str())),
        ("admission-invalid", foreign.as_str(), Some(trust.as_str())),
        ("positive", valid.as_str(), Some(trust.as_str())),
    ] {
        let mut child = std::process::Command::new(
            std::env::current_exe().expect("site-a admission test binary path"),
        );
        child.env_clear();
        for name in ["PATH", "HOME", "TMPDIR", "ERPX_TEST_ADMIN_URL", "ERPX_TEST_PG_BIN"] {
            if let Some(value) = std::env::var_os(name) {
                child.env(name, value);
            }
        }
        child
            .env(ADMISSION_CASE_ENV, case)
            .env(ADMISSION_MANIFEST_ENV, manifest);
        if let Some(value) = case_trust {
            child.env(trust_env, value);
        }
        let output = child
            .args([test, "--exact"])
            .output()
            .expect("site-a admission child run");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success(),
            "site-a admission child {case} failed ({}):\n{stdout}\n{stderr}",
            output.status
        );
        assert!(
            stdout.contains(&format!("test {test} ... ok")),
            "site-a admission child {case} did not execute:\n{stdout}\n{stderr}"
        );
        assert!(
            stdout.contains("1 passed"),
            "site-a admission child {case} did not execute:\n{stdout}\n{stderr}"
        );
    }
    true
}

async fn check_and_close(runtime: DevelopmentApiRuntime, checks: impl Future<Output = ()>) {
    let result = {
        let mut checks = std::pin::pin!(checks);
        std::future::poll_fn(|context| {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                checks.as_mut().poll(context)
            })) {
                Ok(poll) => poll.map(Ok),
                Err(panic) => std::task::Poll::Ready(Err(panic)),
            }
        })
        .await
    };
    runtime.close().await;
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

async fn call(
    router: &Router,
    host: &str,
    cookie: Option<&str>,
) -> (StatusCode, serde_json::Value) {
    let mut request = Request::builder()
        .uri("/api/auth/get-session")
        .header("host", host);
    if let Some(cookie) = cookie {
        request = request.header("cookie", cookie)
    }
    let response = router
        .clone()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    assert!(response.headers().get("set-cookie").is_none());
    assert!(
        response
            .headers()
            .get("access-control-allow-origin")
            .is_none()
    );
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 32768).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or_else(|_| {
            serde_json::Value::String(String::from_utf8(bytes.to_vec()).unwrap())
        }),
    )
}
#[tokio::test]
async fn assembled_router_uses_real_account_and_both_sso_children_and_current_holding_bindings_without_listener()
 {
    account::with_system(|system| async move {
        let central = account::login(&system, "a@example.test", None).await;
        let first = account::child(&system, &central, account::ACME).await;
        let second = account::child(&system, &central, account::NORTHSTAR).await;
        let config =
            DevelopmentApiConfiguration::parse(&document(&system).await.to_string()).unwrap();
        let runtime = assemble_development_api(
            config,
            system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let router = runtime.router();
        let (status, body) = call(&router, "account.example.test", Some(&cookie(&central))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["user"]["id"], "fixture-a");
        assert!(body.get("actor").is_none());
        assert!(body["session"].get("permissions").is_none());
        for (host, issued) in [
            ("acme.example.test", &first),
            ("northstar.example.test", &second),
        ] {
            let (status, body) = call(
                &router,
                host,
                Some(&format!("__Host-erpx-product={}", issued.token.expose())),
            )
            .await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(body["session"]["id"], issued.result.session_id);
        }
        sqlx::query("UPDATE holding_bindings SET status='suspended'WHERE holding_id='h001'")
            .execute(system.control.raw())
            .await
            .unwrap();
        assert_eq!(
            call(
                &router,
                "acme.example.test",
                Some(&format!("__Host-erpx-product={}", first.token.expose()))
            )
            .await
            .0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            call(&router, "account.example.test", Some(&cookie(&central)))
                .await
                .0,
            StatusCode::OK
        );
        assert_eq!(
            call(
                &router,
                "northstar.example.test",
                Some(&format!("__Host-erpx-product={}", second.token.expose()))
            )
            .await
            .0,
            StatusCode::OK
        );
        runtime.close().await;
    })
    .await;
}
#[tokio::test]
async fn signed_account_and_holding_time_preference_uses_one_control_row_and_receipt() {
    account::with_system(|system| async move {
        let central = account::login(&system, "a@example.test", None).await;
        let issued = account::child(&system, &central, account::ACME).await;
        let router = erpx_platform_composition::account_time_preference_http::browser_time_preference_router(
            system.control.clone(),
            Arc::new(account::fixture::account::policy()),
            account::fixture::account::holding_registry(),
            system.scenario.clock.clone(),
        );
        let holding_cookie = format!("__Host-erpx-product={}", issued.token.expose());
        let time_request = |method: &str, host: &str, session: &str, origin: &str, body: serde_json::Value| {
            let request = Request::builder()
                .uri("/api/v1/account/time-preference")
                .method(method)
                .header("host", host)
                .header("origin", origin)
                .header("cookie", session)
                .header("x-erpx-context-user", "fixture-b")
                .body(Body::from(body.to_string()))
                .unwrap();
            let app = router.clone();
            async move {
                let response = app.oneshot(request).await.unwrap();
                let status = response.status();
                let bytes = to_bytes(response.into_body(), 32_768).await.unwrap();
                (status, serde_json::from_slice::<serde_json::Value>(&bytes).unwrap())
            }
        };
        let default = serde_json::json!({"data":{"mode":"system","timeZone":null,"hourCycle":"h23","version":0}});
        let patch = serde_json::json!({"mode":"manual","timeZone":"Asia/Bangkok","hourCycle":"h12","version":0});
        let origin = "https://acme.example.test";
        assert_eq!(time_request("GET", "acme.example.test", &holding_cookie, origin, serde_json::Value::Null).await,
            (StatusCode::OK, default.clone()));
        assert_eq!(time_request("PATCH", "acme.example.test", &holding_cookie, "https://outside.example.test", patch.clone()).await.0,
            StatusCode::FORBIDDEN);
        let saved = time_request("PATCH", "acme.example.test", &holding_cookie, origin, patch.clone()).await;
        assert_eq!(saved.0, StatusCode::OK, "{}", saved.1);
        assert_eq!(saved.1["data"], serde_json::json!({"mode":"manual","timeZone":"Asia/Bangkok","hourCycle":"h12","version":1}));
        assert_eq!(time_request("PATCH", "acme.example.test", &holding_cookie, origin, patch.clone()).await, saved);
        let mut stale = patch;
        stale["timeZone"] = serde_json::json!("UTC");
        assert_eq!(time_request("PATCH", "acme.example.test", &holding_cookie, origin, stale).await.0, StatusCode::CONFLICT);
        assert_eq!(time_request("GET", "account.example.test", &cookie(&central), "https://account.example.test", serde_json::Value::Null).await, saved);
        assert_eq!(time_request("GET", "northstar.example.test", &holding_cookie, "https://northstar.example.test", serde_json::Value::Null).await.0,
            StatusCode::UNAUTHORIZED);
        let other = account::login(&system, "b@example.test", None).await;
        assert_eq!(time_request("GET", "account.example.test", &cookie(&other), "https://account.example.test", serde_json::Value::Null).await,
            (StatusCode::OK, default));
        let writes: i64 = sqlx::query_scalar("SELECT count(*) FROM iam_receipts WHERE actor_id='fixture-a' AND id LIKE 'time-preference-%'")
            .fetch_one(system.control.raw()).await.unwrap();
        assert_eq!(writes, 1);
        let other_cookie = cookie(&other);
        let account_origin = "https://account.example.test";
        let initial = |zone: &str| serde_json::json!({"mode":"manual","timeZone":zone,"hourCycle":"h12","version":0});
        let (a, b) = tokio::join!(
            time_request("PATCH", "account.example.test", &other_cookie, account_origin, initial("Asia/Bangkok")),
            time_request("PATCH", "account.example.test", &other_cookie, account_origin, initial("UTC")),
        );
        let (success, conflict) = if a.0 == StatusCode::OK { (a,b) } else { (b,a) };
        assert_eq!(success.0, StatusCode::OK, "{}", success.1);
        assert_eq!(success.1["data"]["version"], 1);
        assert_eq!(conflict.0, StatusCode::CONFLICT, "{}", conflict.1);
        assert_eq!(conflict.1["error"]["code"], "TIME_PREFERENCE_CHANGED");
        let system_mode = serde_json::json!({"mode":"system","timeZone":null,"hourCycle":"h23","version":1});
        let saved = time_request("PATCH", "account.example.test", &other_cookie, account_origin, system_mode).await;
        assert_eq!(saved, (StatusCode::OK, serde_json::json!({"data":{"mode":"system","timeZone":null,"hourCycle":"h23","version":2}})));
    })
    .await;
}
#[tokio::test]
async fn session_only_router_keeps_anonymous_null_and_closed_host_proxy_method_cookie_and_readiness_boundaries()
 {
    account::with_system(|system| async move {
        use erpx_platform_runtime_server::public::native_r3_ready::OPERATOR_READINESS_PATH;
        let doc = document(&system).await;
        let loopback = doc["listen"].as_str().unwrap();
        let config = DevelopmentApiConfiguration::parse(&doc.to_string()).unwrap();
        let runtime = assemble_development_api(
            config,
            system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let router = runtime.router();
        assert_eq!(
            call(&router, "account.example.test", None).await,
            (StatusCode::OK, serde_json::Value::Null)
        );
        assert_eq!(
            call(&router, "acme.example.test", None).await,
            (StatusCode::OK, serde_json::Value::Null)
        );
        assert_eq!(
            call(&router, "retired.example.test", None).await.0,
            StatusCode::NOT_FOUND
        );
        for (method, path, status) in [
            ("POST", "/api/auth/sign-in/email", StatusCode::NOT_FOUND),
            ("POST", "/api/auth/sign-out", StatusCode::NOT_FOUND),
            ("POST", "/api/auth/get-session", StatusCode::NOT_FOUND),
            (
                "GET",
                "/api/v1/account/device-accounts",
                StatusCode::NOT_FOUND,
            ),
            ("GET", "/api/health", StatusCode::OK),
            ("GET", "/api/ready", StatusCode::SERVICE_UNAVAILABLE),
            ("GET", OPERATOR_READINESS_PATH, StatusCode::NOT_FOUND),
        ] {
            let request = Request::builder()
                .method(method)
                .uri(path)
                .header("host", "account.example.test")
                .body(Body::empty())
                .unwrap();
            let response = router.clone().oneshot(request).await.unwrap();
            assert_eq!(response.status(), status, "{method}/{path}");
            if path == "/api/ready" {
                let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
                let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                if std::env::var_os("ERPX_DATA_DIR")
                    .map(std::path::PathBuf::from)
                    .is_some_and(|data_dir| data_dir.is_absolute())
                {
                    // Native operator readiness owns public /api/ready when an
                    // operator data dir is configured (no jobs heartbeat row in
                    // this fixture yet, so unavailable).
                    assert_eq!(body, serde_json::json!({"status": "unavailable"}));
                } else {
                    assert_eq!(body["acceptance"], false);
                    assert_eq!(body["error"]["code"], "RUST_MIGRATION_INCOMPLETE");
                }
            }
        }
        if std::env::var_os("ERPX_TEST_OPERATOR_READINESS").is_some() {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
            for (heartbeat, status, body) in [
                (now - 60_000, StatusCode::SERVICE_UNAVAILABLE, br#"{"status":"unavailable"}"#.as_slice()),
                (now, StatusCode::OK, br#"{"status":"ready"}"#.as_slice()),
            ] {
                sqlx::query("INSERT INTO runtime_health(service, heartbeat_at) VALUES ('jobs', $1) ON CONFLICT (service) DO UPDATE SET heartbeat_at = EXCLUDED.heartbeat_at")
                    .bind(heartbeat)
                    .execute(system.control.raw())
                    .await.unwrap();
                let request = Request::get(OPERATOR_READINESS_PATH)
                    .header("host", loopback)
                    .body(Body::empty()).unwrap();
                let response = router.clone().oneshot(request).await.unwrap();
                assert_eq!(response.status(), status);
                assert_eq!(response.headers()["cache-control"], "private, no-store");
                assert_eq!(to_bytes(response.into_body(), 4096).await.unwrap().as_ref(), body);
                let public_request = Request::get("/api/ready")
                    .header("host", loopback)
                    .body(Body::empty()).unwrap();
                let public_response = router.clone().oneshot(public_request).await.unwrap();
                assert_eq!(public_response.status(), status);
                assert_eq!(public_response.headers()["cache-control"], "private, no-store");
                assert_eq!(to_bytes(public_response.into_body(), 4096).await.unwrap().as_ref(), body);
            }
        }
        for key in [
            "forwarded",
            "x-forwarded-host",
            "x-forwarded-proto",
            "x-forwarded-port",
            "x-original-host",
        ] {
            let request = Request::builder()
                .uri("/api/auth/get-session")
                .header("host", "account.example.test")
                .header(key, "untrusted")
                .body(Body::empty())
                .unwrap();
            assert_eq!(
                router.clone().oneshot(request).await.unwrap().status(),
                StatusCode::FORBIDDEN
            );
        }
        let request = Request::builder()
            .uri("/api/auth/get-session")
            .header("host", "account.example.test")
            .header("host", "account.example.test")
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            router.clone().oneshot(request).await.unwrap().status(),
            StatusCode::BAD_REQUEST
        );
        assert_eq!(
            call(
                &router,
                "account.example.test",
                Some("unrelated=a; unrelated=b")
            )
            .await
            .0,
            StatusCode::BAD_REQUEST
        );
        runtime.close().await;
    })
    .await;
}
#[tokio::test]
async fn assembly_refuses_wrong_tracks_missing_changed_extra_receipts_and_stale_registry_without_auto_repair()
 {
    account::with_system(|system|async move{
  async fn admin_connection(pool:&erpx_platform_runtime_server::public::postgres::DatabasePool,slot:&str)->sqlx::postgres::PgConnection{
   use sqlx::{Connection,postgres::PgConnectOptions};
   use std::str::FromStr;
   let leased=fixture::scoped(pool,slot).await;
   sqlx::postgres::PgConnection::connect_with(&PgConnectOptions::from_str(leased["url"].as_str().unwrap()).unwrap()).await.unwrap()
  }
  async fn replace_receipts(connection:&mut sqlx::postgres::PgConnection,receipts:&[(String,String)]){
   use sqlx::Connection;
   let mut tx=connection.begin().await.unwrap();
   sqlx::query("DELETE FROM erpx_migrations").execute(&mut *tx).await.unwrap();
   for (name,checksum) in receipts{sqlx::query("INSERT INTO erpx_migrations(name,checksum)VALUES($1,$2)").bind(name).bind(checksum).execute(&mut *tx).await.unwrap();}
   tx.commit().await.unwrap();
  }
  let mut original=document(&system).await;original["financeJournalReads"]=serde_json::json!([{"holdingId":"h001","companyId":"company"}]);
  let mut swapped=original.clone();swapped["control"]=original["holdings"][0]["database"].clone();swapped["holdings"][0]["database"]=original["control"].clone();
  let config=DevelopmentApiConfiguration::parse(&swapped.to_string()).unwrap();assert!(matches!(assemble_development_api(config,system.scenario.clock.clone(),Arc::new(SystemAuthenticationSecrets)).await,Err("PRIVATE_API_DATABASE_UNAVAILABLE")));
  let mut control_admin=admin_connection(&system.control,"control_db").await;
  let mut holding_admin=admin_connection(&system.holdings[0],"h001_db").await;
  let control_receipts:Vec<(String,String)>=sqlx::query_as("SELECT name,checksum FROM erpx_migrations ORDER BY name").fetch_all(&mut control_admin).await.unwrap();
  let holding_receipts:Vec<(String,String)>=sqlx::query_as("SELECT name,checksum FROM erpx_migrations ORDER BY name").fetch_all(&mut holding_admin).await.unwrap();
  replace_receipts(&mut control_admin,&holding_receipts).await;
  replace_receipts(&mut holding_admin,&control_receipts).await;
  let config=DevelopmentApiConfiguration::parse(&original.to_string()).unwrap();assert!(matches!(assemble_development_api(config,system.scenario.clock.clone(),Arc::new(SystemAuthenticationSecrets)).await,Err("PRIVATE_API_SCHEMA_MISMATCH")));
  replace_receipts(&mut control_admin,&control_receipts).await;
  replace_receipts(&mut holding_admin,&holding_receipts).await;
  let (name,checksum):(String,String)=sqlx::query_as("SELECT name,checksum FROM erpx_migration_receipts() ORDER BY name LIMIT 1").fetch_one(&mut control_admin).await.unwrap();
  for mode in ["missing","checksum","extra"]{
   match mode{"missing"=>{sqlx::query("DELETE FROM erpx_migrations WHERE name=$1").bind(&name).execute(&mut control_admin).await.unwrap();},"checksum"=>{sqlx::query("UPDATE erpx_migrations SET checksum=repeat('a',64)WHERE name=$1").bind(&name).execute(&mut control_admin).await.unwrap();},_=>{sqlx::query("INSERT INTO erpx_migrations(name,checksum)VALUES('unknown-test.sql',repeat('b',64))").execute(&mut control_admin).await.unwrap();}}
   let config=DevelopmentApiConfiguration::parse(&original.to_string()).unwrap();assert!(matches!(assemble_development_api(config,system.scenario.clock.clone(),Arc::new(SystemAuthenticationSecrets)).await,Err("PRIVATE_API_SCHEMA_MISMATCH")),"{mode}");
   match mode{"missing"=>{assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*)FROM erpx_migrations WHERE name=$1").bind(&name).fetch_one(&mut control_admin).await.unwrap(),0);sqlx::query("INSERT INTO erpx_migrations(name,checksum)VALUES($1,$2)").bind(&name).bind(&checksum).execute(&mut control_admin).await.unwrap();},"checksum"=>{assert_eq!(sqlx::query_scalar::<_,String>("SELECT checksum FROM erpx_migrations WHERE name=$1").bind(&name).fetch_one(&mut control_admin).await.unwrap(),"a".repeat(64));sqlx::query("UPDATE erpx_migrations SET checksum=$1 WHERE name=$2").bind(&checksum).bind(&name).execute(&mut control_admin).await.unwrap();},_=>{assert_eq!(sqlx::query_scalar::<_,i64>("SELECT count(*)FROM erpx_migrations WHERE name='unknown-test.sql'").fetch_one(&mut control_admin).await.unwrap(),1);sqlx::query("DELETE FROM erpx_migrations WHERE name='unknown-test.sql'").execute(&mut control_admin).await.unwrap();}}
  }
  sqlx::query("UPDATE holding_bindings SET write_binding='MOVED_H001_DB'WHERE holding_id='h001'").execute(system.control.raw()).await.unwrap();let config=DevelopmentApiConfiguration::parse(&original.to_string()).unwrap();assert!(matches!(assemble_development_api(config,system.scenario.clock.clone(),Arc::new(SystemAuthenticationSecrets)).await,Err("PRIVATE_API_BINDINGS_MISMATCH")));
 }).await;
}

#[tokio::test]
async fn optional_finance_workspace_uses_real_account_and_holding_authority() {
    finance_facts::account::with_system(|system| async move {
        let prepared = finance_facts::setup(system).await;
        prepared.create("private-workspace", false).await.unwrap();
        let system = &prepared.system;
        let mut doc = serde_json::json!({
            "version":1,"mode":"development","transport":"direct-loopback","listen":"127.0.0.1:43117",
            "accountHost":"account.example.test","requireEmailVerification":true,"passwordWorkers":1,
            "maximumRequests":8,"requestTimeoutMs":5000,
            "control":fixture::scoped(&system.control,"control_db").await,
            "holdings":[
                {"holdingId":"h001","slug":"acme","host":"acme.example.test","writeBinding":"HOLDING_H001_DB","readBinding":"HOLDING_H001_READ_DB","filesBinding":"HOLDING_H001_FILES","database":fixture::scoped(&system.holdings[0],"h001_db").await},
                {"holdingId":"h002","slug":"northstar","host":"northstar.example.test","writeBinding":"HOLDING_H002_DB","readBinding":"HOLDING_H002_READ_DB","filesBinding":"HOLDING_H002_FILES","database":fixture::scoped(&system.holdings[1],"h002_db").await}
            ]
        });
        let config = DevelopmentApiConfiguration::parse(&doc.to_string()).unwrap();
        let runtime = assemble_development_api(config, system.scenario.clock.clone(), Arc::new(SystemAuthenticationSecrets)).await.unwrap();
        let path = "/api/v1/holdings/acme/finance/journals/journal-private-workspace/workspace";
        let request = || Request::builder().uri(path).header("host", "acme.example.test").header("cookie", format!("__Host-erpx-product={}", prepared.reviewer_token.expose())).body(Body::empty()).unwrap();
        assert_eq!(runtime.router().oneshot(request()).await.unwrap().status(), StatusCode::NOT_FOUND);
        runtime.close().await;
        doc["financeJournalReads"] = serde_json::json!([{ "holdingId":"h001", "companyId":"company" }]);
        let config = DevelopmentApiConfiguration::parse(&doc.to_string()).unwrap();
        let runtime = assemble_development_api(config, system.scenario.clock.clone(), Arc::new(SystemAuthenticationSecrets)).await.unwrap();
        let response = runtime.router().oneshot(request()).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let body: serde_json::Value = serde_json::from_slice(&to_bytes(response.into_body(), 2 * 1024 * 1024).await.unwrap()).unwrap();
        assert_eq!(body["context"]["holdingId"], "h001");
        assert_eq!(body["context"]["companyId"], "company");
        let anonymous = Request::builder().uri(path).header("host", "acme.example.test").body(Body::empty()).unwrap();
        assert_ne!(runtime.router().oneshot(anonymous).await.unwrap().status(), StatusCode::OK);
        let other_host = Request::builder().uri(path).header("host", "northstar.example.test").body(Body::empty()).unwrap();
        assert_eq!(runtime.router().oneshot(other_host).await.unwrap().status(), StatusCode::NOT_FOUND);
        let detail = Request::builder().uri("/api/v1/holdings/acme/finance/journals/journal-private-workspace").header("host", "acme.example.test").body(Body::empty()).unwrap();
        assert_eq!(runtime.router().oneshot(detail).await.unwrap().status(), StatusCode::NOT_FOUND);
        runtime.close().await;
    }).await;
}

#[tokio::test]
async fn opt_in_account_bootstrap_performs_real_http_sign_in_and_sso_with_closed_boundaries() {
    account::with_system(|system| async move {
        let mut doc = document(&system).await;
        doc["financeJournalReads"] = serde_json::json!([{ "holdingId":"h001", "companyId":"company" }]);
        doc["accountBootstrap"] = true.into();
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&doc.to_string()).unwrap(),
            system.scenario.clock.clone(), Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        let sign_in = || Request::builder().method("POST").uri("/api/auth/sign-in/email")
            .header("host", "account.example.test").header("origin", "https://account.example.test")
            .header("content-type", "application/json")
            .body(Body::from(serde_json::json!({"email":"a@example.test", "password":account::fixture::PASSWORD}).to_string())).unwrap();
        let response = router.clone().oneshot(sign_in()).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let account_cookies = response.headers().get_all("set-cookie").iter()
            .map(|v| v.to_str().unwrap().split(';').next().unwrap()).collect::<Vec<_>>().join("; ");
        let start = router.clone().oneshot(Request::builder().uri("/sso/start?next=%2Ffinance")
            .header("host", "acme.example.test").body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(start.status(), StatusCode::SEE_OTHER);
        let browser = start.headers()["set-cookie"].to_str().unwrap().split(';').next().unwrap().to_owned();
        let location = start.headers()["location"].to_str().unwrap().strip_prefix("https://account.example.test").unwrap();
        let authorized = router.clone().oneshot(Request::builder().uri(location).header("host", "account.example.test")
            .header("cookie", &account_cookies).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(authorized.status(), StatusCode::SEE_OTHER);
        let callback = authorized.headers()["location"].to_str().unwrap().strip_prefix("https://acme.example.test").unwrap();
        let issued = router.clone().oneshot(Request::builder().uri(callback).header("host", "acme.example.test")
            .header("cookie", browser).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(issued.status(), StatusCode::SEE_OTHER);
        let child_cookie = issued.headers().get_all("set-cookie").iter().map(|v| v.to_str().unwrap().split(';').next().unwrap())
            .find(|v| v.starts_with("__Host-erpx-product=")).unwrap();
        assert_eq!(call(&router, "acme.example.test", Some(child_cookie)).await.0, StatusCode::OK);
        let northstar = Request::builder()
            .uri("/sso/start")
            .header("host", "northstar.example.test")
            .body(Body::empty())
            .unwrap();
        let northstar = router.clone().oneshot(northstar).await.unwrap();
        assert_eq!(northstar.status(), StatusCode::SEE_OTHER);
        let authorize = url::Url::parse(northstar.headers()["location"].to_str().unwrap()).unwrap();
        assert_eq!(authorize.origin().ascii_serialization(), "https://account.example.test");
        assert_eq!(authorize.path(), "/sso/authorize");
        assert!(northstar.headers().contains_key("set-cookie"));
        for (method, host, path) in [
            ("POST", "acme.example.test", "/api/auth/sign-in/email"),
            ("GET", "retired.example.test", "/sso/start"),
            ("GET", "acme.example.test", "/sso/authorize"),
            ("HEAD", "acme.example.test", "/sso/start"),
        ] {
            let request = Request::builder().method(method).uri(path).header("host",host).body(Body::empty()).unwrap();
            assert_eq!(router.clone().oneshot(request).await.unwrap().status(), StatusCode::NOT_FOUND, "{method} {host} {path}");
        }
        let wrong_origin = Request::builder()
            .method("POST")
            .uri("/api/auth/sign-out")
            .header("host", "account.example.test")
            .header("origin", "https://acme.example.test")
            .header("cookie", &account_cookies)
            .body(Body::empty())
            .unwrap();
        let response = router.clone().oneshot(wrong_origin).await.unwrap();
        assert_eq!(response.status(), StatusCode::FORBIDDEN);
        assert!(response.headers().get("set-cookie").is_none());
        let missing_origin = Request::builder().method("POST").uri("/api/auth/sign-in/email").header("host","account.example.test")
            .header("content-type","application/json").body(Body::from("{}" )).unwrap();
        assert_eq!(router.oneshot(missing_origin).await.unwrap().status(),StatusCode::FORBIDDEN);
        runtime.close().await;
    }).await;
}

#[tokio::test]
async fn opt_in_journal_post_enforces_current_workflow_and_replays_once() {
    if ensure_finance_reexec("opt_in_journal_post_enforces_current_workflow_and_replays_once") { return; }
    finance_facts::account::with_system(|system| async move {
        let wall = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        system.scenario.clock.0.store(wall, std::sync::atomic::Ordering::SeqCst);
        let prepared = finance_facts::setup(system).await;
        prepared.create("private-post", false).await.unwrap();
        let system = &prepared.system;
        let db = &system.holdings[0];
        let now = erpx_platform_shared_server::public::Clock::now(system.scenario.clock.as_ref()).get();
        sqlx::raw_sql("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','journal_flow_reviewer','Journal workflow reviewer',false,1,'active');INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','journal_flow_reviewer',1,'[\"finance.read\",\"finance.write\",\"finance.approve\",\"module.finance.read\",\"workflow.finance_approver\"]','[]','[\"holding\"]','fixture',0);UPDATE assignments SET role='journal_flow_reviewer' WHERE id='finance-fixture-b';INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)VALUES('person-reviewer','fixture-b','company','Reviewer','TH','active','fixture',0,0);INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at)VALUES('reviewer-engagement','person-reviewer','company','employee','salaried','active','2020-01-01','Reviewer','THB','fixture',0,0)").execute(db.raw()).await.unwrap();
        let mut doc=fixture::document(&system.control,&system.holdings).await;
        doc["financeJournalReads"]=serde_json::json!([{ "holdingId":"h001", "companyId":"company" }]);
        doc["financeJournalPosts"]=serde_json::json!(["h001"]);
        doc["financeWorkflowManifest"]=finance_workflow_manifest().into();
        let runtime=assemble_development_api(DevelopmentApiConfiguration::parse(&doc.to_string()).unwrap(), system.scenario.clock.clone(),Arc::new(SystemAuthenticationSecrets)).await.unwrap();
        let path="/api/v1/holdings/acme/finance/journals/journal-private-post/post";
        for (host, path) in [("northstar.example.test",path),("acme.example.test","/api/v1/holdings/acme/finance/journals/journal-private-post/reverse")] {
            let closed=Request::builder().method("POST").uri(path).header("host",host).body(Body::empty()).unwrap();
            assert_eq!(runtime.router().oneshot(closed).await.unwrap().status(),StatusCode::NOT_FOUND);
        }

        let request=|key: &str, version: i64, revision: i64| Request::builder().method("POST").uri(path).header("host","acme.example.test").header("origin","https://acme.example.test")
            .header("cookie",format!("__Host-erpx-product={}",prepared.reviewer_token.expose()))
            .header("x-erpx-context-company","company").header("x-erpx-context-assignment","finance-fixture-b").header("x-erpx-context-revision",revision.to_string()).header("x-erpx-context-assignment-version","3").header("idempotency-key",key)
            .body(Body::from(serde_json::json!({"expectedVersion":version}).to_string())).unwrap();
        sqlx::raw_sql("INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status)VALUES('company','fixture-a','principal-maker','same-person','active'),('company','fixture-b','principal-reviewer','same-person','active')").execute(db.raw()).await.unwrap();
        assert_eq!(runtime.router().oneshot(request("same-person",1,7)).await.unwrap().status(),StatusCode::FORBIDDEN);
        let self_review:i64=sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id='same-person'").fetch_one(db.raw()).await.unwrap();assert_eq!(self_review,0);
        sqlx::query("DELETE FROM iam_members WHERE company_id='company' AND user_id IN ('fixture-a','fixture-b')").execute(db.raw()).await.unwrap();
        sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)VALUES('reviewer-c-assignment','fixture-c','journal_flow_reviewer','[\"finance\"]','company',$1,$2,1,'holding')").bind(now-1000).bind(now+3_600_000).execute(db.raw()).await.unwrap();
        sqlx::raw_sql("INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)VALUES('person-reviewer-c','fixture-c','company','Other Reviewer','TH','active','fixture',0,0);INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at)VALUES('reviewer-c-engagement','person-reviewer-c','company','employee','salaried','active','2020-01-01','Reviewer','THB','fixture',0,0);INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status)VALUES('company','fixture-a','principal-maker','creator-person','active'),('company','fixture-c','principal-alias','creator-person','active')").execute(db.raw()).await.unwrap();
        assert_eq!(runtime.router().oneshot(request("alias-pool",1,7)).await.unwrap().status(),StatusCode::CONFLICT);
        let alias_receipts:i64=sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id='alias-pool'").fetch_one(db.raw()).await.unwrap();assert_eq!(alias_receipts,0);
        sqlx::raw_sql("DELETE FROM iam_members WHERE company_id='company' AND user_id IN ('fixture-a','fixture-c');UPDATE hr_engagements SET status='ended' WHERE id='reviewer-c-engagement';INSERT INTO flow_routes(company_id,kind,record_id,defaults_revision,steps_json,created_at)VALUES('company','journal','journal-private-post',0,'{\"draft\":{\"primaryUserId\":42}}',0)").execute(db.raw()).await.unwrap();
        assert_eq!(runtime.router().oneshot(request("malformed-primary",1,7)).await.unwrap().status(),StatusCode::CONFLICT);
        let malformed:i64=sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id='malformed-primary'").fetch_one(db.raw()).await.unwrap();assert_eq!(malformed,0);
        sqlx::query("UPDATE flow_routes SET steps_json='null' WHERE company_id='company' AND kind='journal' AND record_id='journal-private-post'").execute(db.raw()).await.unwrap();
        assert_eq!(runtime.router().oneshot(request("null-route",1,7)).await.unwrap().status(),StatusCode::INTERNAL_SERVER_ERROR);
        sqlx::raw_sql("DELETE FROM flow_routes WHERE company_id='company' AND kind='journal' AND record_id='journal-private-post';UPDATE hr_engagements SET status='active' WHERE id='reviewer-c-engagement';INSERT INTO flow_routes(company_id,kind,record_id,defaults_revision,steps_json,created_at)VALUES('company','journal','journal-private-post',0,'{\"draft\":{\"primaryUserId\":\"fixture-c\",\"teamName\":\"Company\",\"defaultRevision\":0}}',0)").execute(db.raw()).await.unwrap();
        assert_eq!(runtime.router().oneshot(request("not-primary",1,7)).await.unwrap().status(),StatusCode::FORBIDDEN);
        let denied:i64=sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id='not-primary'").fetch_one(db.raw()).await.unwrap();assert_eq!(denied,0);
        sqlx::raw_sql("DELETE FROM flow_routes WHERE company_id='company' AND kind='journal' AND record_id='journal-private-post';UPDATE hr_engagements SET status='ended' WHERE id='reviewer-c-engagement'").execute(db.raw()).await.unwrap();
        assert_eq!(runtime.router().oneshot(request("stale-role",1,8)).await.unwrap().status(),StatusCode::CONFLICT);
        assert_eq!(runtime.router().oneshot(request("stale-version",2,7)).await.unwrap().status(),StatusCode::CONFLICT);
        sqlx::query("ALTER TABLE flow_events ADD CONSTRAINT fixture_reject_flow CHECK (command_id <> 'rollback-flow')").execute(db.raw()).await.unwrap();
        assert_eq!(runtime.router().oneshot(request("rollback-flow",1,7)).await.unwrap().status(),StatusCode::INTERNAL_SERVER_ERROR);
        let rollback:(i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM flow_events WHERE command_id='rollback-flow'),(SELECT count(*) FROM flow_routes WHERE record_id='journal-private-post'),(SELECT count(*) FROM command_receipts WHERE command_id='rollback-flow'),(SELECT count(*) FROM money_transaction_snapshots WHERE source_id='journal-private-post')").fetch_one(db.raw()).await.unwrap();
        assert_eq!(rollback,(0,0,0,0));
        sqlx::query("ALTER TABLE flow_events DROP CONSTRAINT fixture_reject_flow").execute(db.raw()).await.unwrap();
        sqlx::query("ALTER TABLE audit_events ADD CONSTRAINT fixture_reject_audit CHECK (command_id <> 'rollback-audit')").execute(db.raw()).await.unwrap();
        assert_eq!(runtime.router().oneshot(request("rollback-audit",1,7)).await.unwrap().status(),StatusCode::INTERNAL_SERVER_ERROR);
        let late:(String,i64,i64,i64,i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT status FROM finance_journals WHERE id='journal-private-post'),(SELECT version FROM finance_journals WHERE id='journal-private-post'),(SELECT count(*) FROM flow_events WHERE command_id='rollback-audit'),(SELECT count(*) FROM flow_routes WHERE record_id='journal-private-post'),(SELECT count(*) FROM command_receipts WHERE command_id='rollback-audit'),(SELECT count(*) FROM money_transaction_snapshots WHERE source_id='journal-private-post'),(SELECT count(*) FROM audit_events WHERE command_id='rollback-audit'),(SELECT count(*) FROM outbox_events WHERE command_id='rollback-audit')").fetch_one(db.raw()).await.unwrap();
        assert_eq!(late,("draft".into(),1,0,0,0,0,0,0));
        sqlx::query("ALTER TABLE audit_events DROP CONSTRAINT fixture_reject_audit").execute(db.raw()).await.unwrap();
        let response=runtime.router().oneshot(request("private-post-review",1,7)).await.unwrap();
        let status=response.status(); let bytes=to_bytes(response.into_body(),65536).await.unwrap();
        assert_eq!(status,StatusCode::OK,"{}",String::from_utf8_lossy(&bytes));
        let response:serde_json::Value=serde_json::from_slice(&bytes).unwrap();assert_eq!(response["data"]["status"],"posted");assert_eq!(response["data"]["version"],2);
        sqlx::query("UPDATE flow_routes SET steps_json='{\"draft\":{\"primaryUserId\":\"fixture-c\"}}',version=version+1 WHERE company_id='company' AND kind='journal' AND record_id='journal-private-post'").execute(db.raw()).await.unwrap();
        assert_eq!(runtime.router().oneshot(request("private-post-review",1,7)).await.unwrap().status(),StatusCode::OK);
        let read=runtime.router().oneshot(Request::builder().uri("/api/v1/holdings/acme/finance/journals/journal-private-post/workspace").header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={}",prepared.reviewer_token.expose())).body(Body::empty()).unwrap()).await.unwrap();
        assert_eq!(read.status(),StatusCode::OK);
        let read:serde_json::Value=serde_json::from_slice(&to_bytes(read.into_body(),2*1024*1024).await.unwrap()).unwrap();
        assert_eq!(read["data"]["journal"]["status"],"posted");assert_eq!(read["data"]["journal"]["version"],2);
        let totals:(i64,i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM flow_events WHERE command_id='private-post-review'),(SELECT count(*) FROM command_receipts WHERE command_id='private-post-review'),(SELECT count(*) FROM money_transaction_snapshots WHERE source_id='journal-private-post'),(SELECT count(*) FROM audit_events WHERE command_id='private-post-review'),(SELECT count(*) FROM outbox_events WHERE command_id='private-post-review')").fetch_one(db.raw()).await.unwrap();
        assert_eq!(totals,(1,1,1,1,1));
        let event:(String,String,i64,Option<String>,Option<String>)=sqlx::query_as("SELECT step_key,action,record_version,next_step_key,next_user_id FROM flow_events WHERE command_id='private-post-review'").fetch_one(db.raw()).await.unwrap();
        assert_eq!(event,("draft".into(),"post".into(),2,Some("posted".into()),None));
        assert!(now>0);
        runtime.close().await;
    }).await;
}

#[tokio::test]
async fn manual_root_reversal_is_explicit_current_and_replays_without_flow_effects() {
    if ensure_finance_reexec("manual_root_reversal_is_explicit_current_and_replays_without_flow_effects") { return; }
    finance_facts::account::with_system(|system| async move {
        let p = finance_facts::setup(system).await;
        p.create("reverse-private", false).await.unwrap();
        p.review("journal-reverse-private", "initial-post", finance_facts::post()).await.unwrap();
        let system = &p.system;
        let db = &system.holdings[0];
        let maker = finance_facts::account::login(system, "a@example.test", None).await;
        let maker = finance_facts::account::child(system, &maker, finance_facts::account::ACME).await;
        let now = erpx_platform_shared_server::public::Clock::now(system.scenario.clock.as_ref()).get();
        sqlx::query("INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at)VALUES($1,'fixture-a','company','finance-fixture-a',3,7,$2,$3)")
            .bind(&maker.result.session_id).bind(now+3_600_000).bind(now).execute(db.raw()).await.unwrap();
        let mut doc = fixture::document(&system.control, &system.holdings).await;
        doc["financeJournalReads"] = serde_json::json!([{ "holdingId":"h001", "companyId":"company" }]);
        doc["financeWorkflowManifest"] = finance_workflow_manifest().into();
        let reverse_path = "/api/v1/holdings/acme/finance/journals/journal-reverse-private/reverse";
        let build = |key: &str, revision: &str, date: &str| Request::builder().method("POST").uri(reverse_path).header("host","acme.example.test").header("origin","https://acme.example.test")
            .header("cookie",format!("__Host-erpx-product={}",maker.token.expose()))
            .header("x-erpx-context-company","company").header("x-erpx-context-assignment","finance-fixture-a").header("x-erpx-context-revision",revision).header("x-erpx-context-assignment-version","3").header("idempotency-key",key)
            .body(Body::from(serde_json::json!({"periodId":"period","entryDate":date,"memo":"Correction"}).to_string())).unwrap();
        let config = DevelopmentApiConfiguration::parse(&doc.to_string()).unwrap();
        let runtime = assemble_development_api(config, system.scenario.clock.clone(), Arc::new(SystemAuthenticationSecrets)).await.unwrap();
        let disabled = runtime.router().oneshot(build("reverse-off","7","2026-01-02")).await.unwrap().status();
        runtime.close().await;
        assert_eq!(disabled,StatusCode::NOT_FOUND);
        doc["financeJournalReversals"] = serde_json::json!(["h001"]);
        let config = DevelopmentApiConfiguration::parse(&doc.to_string()).unwrap();
        let runtime = assemble_development_api(config, system.scenario.clock.clone(), Arc::new(SystemAuthenticationSecrets)).await.unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let post = Request::builder().method("POST").uri("/api/v1/holdings/acme/finance/journals/journal-reverse-private/post").header("host","acme.example.test").body(Body::empty()).unwrap();
            assert_eq!(router.clone().oneshot(post).await.unwrap().status(),StatusCode::NOT_FOUND);
            let anonymous = Request::builder().method("POST").uri(reverse_path).header("host","acme.example.test").body(Body::empty()).unwrap();
            assert_eq!(router.clone().oneshot(anonymous).await.unwrap().status(),StatusCode::UNAUTHORIZED);
            assert_eq!(router.clone().oneshot(build("stale-reverse","8","2026-01-02")).await.unwrap().status(),StatusCode::CONFLICT);
            assert_eq!(router.clone().oneshot(build("bad-period","7","2026-02-02")).await.unwrap().status(),StatusCode::CONFLICT);
            sqlx::query("ALTER TABLE audit_events ADD CONSTRAINT fixture_reject_reverse_audit CHECK (command_id <> 'failed-reverse')").execute(db.raw()).await.unwrap();
            assert_eq!(router.clone().oneshot(build("failed-reverse","7","2026-01-02")).await.unwrap().status(),StatusCode::INTERNAL_SERVER_ERROR);
            let rolled:(String,i64,i64,i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT status FROM finance_journals WHERE id='journal-reverse-private'),(SELECT version FROM finance_journals WHERE id='journal-reverse-private'),(SELECT count(*) FROM finance_journals WHERE id='reversal-failed-reverse'),(SELECT count(*) FROM command_receipts WHERE command_id='failed-reverse'),(SELECT count(*) FROM audit_events WHERE command_id='failed-reverse'),(SELECT count(*) FROM outbox_events WHERE command_id='failed-reverse'),(SELECT count(*) FROM money_transaction_snapshots WHERE source_id='reversal-failed-reverse')").fetch_one(db.raw()).await.unwrap();
            assert_eq!(rolled,("posted".into(),2,0,0,0,0,0));
            sqlx::query("ALTER TABLE audit_events DROP CONSTRAINT fixture_reject_reverse_audit").execute(db.raw()).await.unwrap();
            let response = router.clone().oneshot(build("native-reverse","7","2026-01-02")).await.unwrap();
            let status=response.status(); let body=to_bytes(response.into_body(),65536).await.unwrap();
            assert_eq!(status,StatusCode::CREATED,"{}",String::from_utf8_lossy(&body));
            let body:serde_json::Value=serde_json::from_slice(&body).unwrap();
            assert_eq!(body["data"]["reversedJournalId"],"journal-reverse-private");assert_eq!(body["data"]["reversalJournalId"],"reversal-native-reverse");
            assert_eq!(router.clone().oneshot(build("native-reverse","7","2026-01-02")).await.unwrap().status(),StatusCode::CREATED);
            assert_eq!(router.clone().oneshot(build("native-reverse","7","2026-01-03")).await.unwrap().status(),StatusCode::CONFLICT);
            let counts:(i64,i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM command_receipts WHERE command_id='native-reverse'),(SELECT count(*) FROM audit_events WHERE command_id='native-reverse'),(SELECT count(*) FROM outbox_events WHERE command_id='native-reverse'),(SELECT count(*) FROM money_transaction_snapshots WHERE source_id='reversal-native-reverse'),(SELECT count(*) FROM flow_events WHERE command_id='native-reverse')").fetch_one(db.raw()).await.unwrap();
            assert_eq!(counts,(1,1,1,1,0));
            for (id,status,version) in [("journal-reverse-private","reversed",3),("reversal-native-reverse","posted",1)] {
                let request=Request::builder().uri(format!("/api/v1/holdings/acme/finance/journals/{id}/workspace")).header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={}",maker.token.expose())).body(Body::empty()).unwrap();
                let response=router.clone().oneshot(request).await.unwrap();assert_eq!(response.status(),StatusCode::OK);
                let body:serde_json::Value=serde_json::from_slice(&to_bytes(response.into_body(),2*1024*1024).await.unwrap()).unwrap();assert_eq!(body["data"]["journal"]["status"],status);assert_eq!(body["data"]["journal"]["version"],version);
            }
            p.create("reverse-opening",true).await.unwrap();
            p.review("journal-reverse-opening","opening-post",finance_facts::post()).await.unwrap();
            let opening=Request::builder().method("POST").uri("/api/v1/holdings/acme/finance/journals/journal-reverse-opening/reverse").header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={}",maker.token.expose())).header("x-erpx-context-company","company").header("x-erpx-context-assignment","finance-fixture-a").header("x-erpx-context-revision","7").header("x-erpx-context-assignment-version","3").header("idempotency-key","unsupported-opening").body(Body::from(r#"{"periodId":"period","entryDate":"2026-01-02"}"#)).unwrap();
            assert_eq!(router.clone().oneshot(opening).await.unwrap().status(),StatusCode::SERVICE_UNAVAILABLE);
        }).await;
        p.create("reverse-combined",false).await.unwrap();
        p.review("journal-reverse-combined","combined-post",finance_facts::post()).await.unwrap();
        doc["financeJournalPosts"]=serde_json::json!(["h001"]);
        let config=DevelopmentApiConfiguration::parse(&doc.to_string()).unwrap();
        let runtime=assemble_development_api(config,system.scenario.clock.clone(),Arc::new(SystemAuthenticationSecrets)).await.unwrap();
        let combined=Request::builder().method("POST").uri("/api/v1/holdings/acme/finance/journals/journal-reverse-combined/reverse").header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={}",maker.token.expose())).header("x-erpx-context-company","company").header("x-erpx-context-assignment","finance-fixture-a").header("x-erpx-context-revision","7").header("x-erpx-context-assignment-version","3").header("idempotency-key","combined-reverse").body(Body::from(r#"{"periodId":"period","entryDate":"2026-01-02"}"#)).unwrap();
        let response=runtime.router().oneshot(combined).await.unwrap();let status=response.status();let bytes=to_bytes(response.into_body(),65536).await.unwrap();assert_eq!(status,StatusCode::CREATED,"{}",String::from_utf8_lossy(&bytes));
        let flow:i64=sqlx::query_scalar("SELECT count(*) FROM flow_events WHERE command_id='combined-reverse'").fetch_one(db.raw()).await.unwrap();assert_eq!(flow,0);
        runtime.close().await;
    }).await;
}

#[tokio::test]
async fn manual_journal_create_is_opt_in_retained_and_postable() {
    if ensure_finance_reexec("manual_journal_create_is_opt_in_retained_and_postable") { return; }
    finance_facts::account::with_system(|system| async move {
        let wall=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        system.scenario.clock.0.store(wall,std::sync::atomic::Ordering::SeqCst);
        let p=finance_facts::setup(system).await;let system=&p.system;let db=&system.holdings[0];
        sqlx::raw_sql("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','journal_create_reviewer','Journal workflow reviewer',false,1,'active');INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','journal_create_reviewer',1,'[\"finance.read\",\"finance.write\",\"finance.approve\",\"module.finance.read\",\"workflow.finance_approver\"]','[]','[\"holding\"]','fixture',0);UPDATE assignments SET role='journal_create_reviewer' WHERE id='finance-fixture-b';INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)VALUES('create-reviewer','fixture-b','company','Reviewer','TH','active','fixture',0,0);INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at)VALUES('create-engagement','create-reviewer','company','employee','salaried','active','2020-01-01','Reviewer','THB','fixture',0,0)").execute(db.raw()).await.unwrap();
        let maker=finance_facts::account::login(system,"a@example.test",None).await;let maker=finance_facts::account::child(system,&maker,finance_facts::account::ACME).await;
        sqlx::query("INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at)VALUES($1,'fixture-a','company','finance-fixture-a',3,7,$2,$3)").bind(&maker.result.session_id).bind(wall+3_600_000).bind(wall).execute(db.raw()).await.unwrap();
        let mut doc=fixture::document(&system.control,&system.holdings).await;doc["financeJournalReads"]=serde_json::json!([{ "holdingId":"h001", "companyId":"company" }]);doc["financeJournalCreates"]=serde_json::json!([]);
        let path="/api/v1/holdings/acme/finance/journals";
        let payload=serde_json::json!({"chartId":"chart","periodId":"period","entryDate":"2026-01-05","currency":"thb","memo":"Actual create","sourceType":"other","sourceId":"ignored","isOpening":true,"lines":[{"accountId":"cash","debit":"100.00","credit":"0","dimensions":{"z":"one","a":"two"}},{"accountId":"sales","debit":"0","credit":"100.00"}]}).to_string();
        let request=|key:&str,body:&str,revision:&str|Request::builder().method("POST").uri(path).header("host","acme.example.test").header("origin","https://acme.example.test").header("cookie",format!("__Host-erpx-product={}",maker.token.expose())).header("x-erpx-context-company","company").header("x-erpx-context-assignment","finance-fixture-a").header("x-erpx-context-revision",revision).header("x-erpx-context-assignment-version","3").header("idempotency-key",key).body(Body::from(body.to_owned())).unwrap();
        let config=DevelopmentApiConfiguration::parse(&doc.to_string()).unwrap();let runtime=assemble_development_api(config,system.scenario.clock.clone(),Arc::new(SystemAuthenticationSecrets)).await.unwrap();
        let create_off=runtime.router().oneshot(request("create-off",&payload,"7")).await.unwrap().status();assert_eq!(create_off,StatusCode::NOT_FOUND,"create-off status={create_off}");
        let edit_off=Request::builder().method("POST").uri("/api/v1/holdings/acme/finance/journals/journal-native-create/edit").header("host","acme.example.test").body(Body::empty()).unwrap();let edit_off_status=runtime.router().oneshot(edit_off).await.unwrap().status();assert_eq!(edit_off_status,StatusCode::NOT_FOUND,"edit-off status={edit_off_status}");runtime.close().await;
        doc["financeJournalCreates"]=serde_json::json!(["h001"]);
        let config=DevelopmentApiConfiguration::parse(&doc.to_string()).unwrap();let runtime=assemble_development_api(config,system.scenario.clock.clone(),Arc::new(SystemAuthenticationSecrets)).await.unwrap();
        let absent=runtime.router().oneshot(request("absent-create",&payload,"7")).await.unwrap();assert_eq!(absent.status(),StatusCode::SERVICE_UNAVAILABLE);let absent_body=to_bytes(absent.into_body(),65536).await.unwrap();assert!(String::from_utf8_lossy(&absent_body).contains("DEFAULT_WORKFLOW_ABSENT"),"{}",String::from_utf8_lossy(&absent_body));
        let absent_counts:(i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM finance_journals WHERE id='journal-absent-create'),(SELECT count(*) FROM command_receipts WHERE command_id='absent-create'),(SELECT count(*) FROM audit_events WHERE command_id='absent-create')").fetch_one(db.raw()).await.unwrap();assert_eq!(absent_counts,(0,0,0));runtime.close().await;
        doc["financeWorkflowManifest"]=finance_workflow_manifest().into();
        doc["financeJournalCreates"]=serde_json::json!(["h001"]);doc["financeJournalPosts"]=serde_json::json!(["h001"]);doc["financeJournalEdits"]=serde_json::json!(["h001"]);doc["financeJournalReversals"]=serde_json::json!(["h001"]);
        let config=DevelopmentApiConfiguration::parse(&doc.to_string()).unwrap();let runtime=assemble_development_api(config,system.scenario.clock.clone(),Arc::new(SystemAuthenticationSecrets)).await.unwrap();
        let anon=Request::builder().method("POST").uri(path).header("host","acme.example.test").body(Body::empty()).unwrap();assert_eq!(runtime.router().oneshot(anon).await.unwrap().status(),StatusCode::UNAUTHORIZED);
        assert_eq!(runtime.router().oneshot(request("stale-create",&payload,"8")).await.unwrap().status(),StatusCode::CONFLICT);
        let bad_period=payload.replace("2026-01-05","2026-02-05");assert_ne!(runtime.router().oneshot(request("period-create",&bad_period,"7")).await.unwrap().status(),StatusCode::CREATED);
        let mut unbalanced:serde_json::Value=serde_json::from_str(&payload).unwrap();unbalanced["lines"][0]["debit"]="101.00".into();let unbalanced=unbalanced.to_string();
        assert_ne!(runtime.router().oneshot(request("money-create",&unbalanced,"7")).await.unwrap().status(),StatusCode::CREATED);
        sqlx::query("ALTER TABLE audit_events ADD CONSTRAINT fixture_create_audit CHECK (command_id <> 'failed-create')").execute(db.raw()).await.unwrap();
        assert_eq!(runtime.router().oneshot(request("failed-create",&payload,"7")).await.unwrap().status(),StatusCode::INTERNAL_SERVER_ERROR);
        let rollback:(i64,i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM finance_journals WHERE id='journal-failed-create'),(SELECT count(*) FROM finance_journal_lines WHERE journal_id='journal-failed-create'),(SELECT count(*) FROM command_receipts WHERE command_id='failed-create'),(SELECT count(*) FROM audit_events WHERE command_id='failed-create'),(SELECT count(*) FROM outbox_events WHERE command_id='failed-create')").fetch_one(db.raw()).await.unwrap();assert_eq!(rollback,(0,0,0,0,0));
        sqlx::query("ALTER TABLE audit_events DROP CONSTRAINT fixture_create_audit").execute(db.raw()).await.unwrap();
        sqlx::raw_sql("CREATE FUNCTION fixture_drift_create_source() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF NEW.command_id='source-drift-create' THEN UPDATE finance_charts SET name='Changed after prepare' WHERE id='chart'; END IF; RETURN NEW; END $$; CREATE TRIGGER fixture_drift_create_source AFTER INSERT ON audit_events FOR EACH ROW EXECUTE FUNCTION fixture_drift_create_source()").execute(db.raw()).await.unwrap();
        assert_eq!(runtime.router().oneshot(request("source-drift-create",&payload,"7")).await.unwrap().status(),StatusCode::CONFLICT);
        let source_rollback:(String,i64,i64,i64)=sqlx::query_as("SELECT (SELECT name FROM finance_charts WHERE id='chart'),(SELECT count(*) FROM finance_journals WHERE id='journal-source-drift-create'),(SELECT count(*) FROM command_receipts WHERE command_id='source-drift-create'),(SELECT count(*) FROM audit_events WHERE command_id='source-drift-create')").fetch_one(db.raw()).await.unwrap();assert_eq!(source_rollback,("Primary".into(),0,0,0));
        sqlx::raw_sql("DROP TRIGGER fixture_drift_create_source ON audit_events;DROP FUNCTION fixture_drift_create_source()").execute(db.raw()).await.unwrap();
        let response=runtime.router().oneshot(request("native-create",&payload,"7")).await.unwrap();let status=response.status();let bytes=to_bytes(response.into_body(),65536).await.unwrap();assert_eq!(status,StatusCode::CREATED,"{}",String::from_utf8_lossy(&bytes));
        let result:serde_json::Value=serde_json::from_slice(&bytes).unwrap();assert_eq!(result["data"]["id"],"journal-native-create");assert_eq!(result["data"]["status"],"draft");assert_eq!(result["data"]["version"],1);
        assert_eq!(runtime.router().oneshot(request("native-create",&payload,"7")).await.unwrap().status(),StatusCode::CREATED);
        let changed=payload.replace("Actual create","Different memo");assert_eq!(runtime.router().oneshot(request("native-create",&changed,"7")).await.unwrap().status(),StatusCode::CONFLICT);
        let original:(String,Option<String>,i64)=sqlx::query_as("SELECT source_type,source_id,is_opening FROM finance_journals WHERE id='journal-native-create'").fetch_one(db.raw()).await.unwrap();assert_eq!(original,("manual".into(),None,0));
        let counts:(i64,i64,i64,i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM command_receipts WHERE command_id='native-create'),(SELECT count(*) FROM audit_events WHERE command_id='native-create'),(SELECT count(*) FROM outbox_events WHERE command_id='native-create'),(SELECT count(*) FROM money_transaction_snapshots WHERE source_id='journal-native-create'),(SELECT count(*) FROM flow_events WHERE command_id='native-create')").fetch_one(db.raw()).await.unwrap();assert_eq!(counts,(1,1,1,0,0));
        let read=Request::builder().uri("/api/v1/holdings/acme/finance/journals/journal-native-create/workspace").header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={}",maker.token.expose())).body(Body::empty()).unwrap();let response=runtime.router().oneshot(read).await.unwrap();assert_eq!(response.status(),StatusCode::OK);
        let edit_body=|version|serde_json::json!({"chartId":"chart","periodId":"period","entryDate":"2026-01-05","currency":"THB","memo":"Edited journal","lines":[{"accountId":"cash","debit":"100.00","credit":"0"},{"accountId":"sales","debit":"0","credit":"100.00"}],"expectedVersion":version,"reason":"Correct this draft"}).to_string();
        let edit_request=|key:&str,version,token:&str,assignment:&str|Request::builder().method("POST").uri("/api/v1/holdings/acme/finance/journals/journal-native-create/edit").header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={token}")).header("x-erpx-context-company","company").header("x-erpx-context-assignment",assignment).header("x-erpx-context-revision","7").header("x-erpx-context-assignment-version","3").header("idempotency-key",key).body(Body::from(edit_body(version))).unwrap();
        sqlx::query("UPDATE finance_journals SET memo=repeat('x',300000) WHERE id='journal-native-create'").execute(db.raw()).await.unwrap();
        assert_eq!(runtime.router().oneshot(edit_request("large-header-edit",1,p.reviewer_token.expose(),"finance-fixture-b")).await.unwrap().status(),StatusCode::SERVICE_UNAVAILABLE);
        sqlx::query("UPDATE finance_journals SET memo='Actual create' WHERE id='journal-native-create'").execute(db.raw()).await.unwrap();
        sqlx::query("UPDATE finance_journal_lines SET description=repeat('x',300000) WHERE id='journal-native-create-0'").execute(db.raw()).await.unwrap();
        assert_eq!(runtime.router().oneshot(edit_request("large-line-edit",1,p.reviewer_token.expose(),"finance-fixture-b")).await.unwrap().status(),StatusCode::SERVICE_UNAVAILABLE);
        sqlx::query("UPDATE finance_journal_lines SET description='' WHERE id='journal-native-create-0'").execute(db.raw()).await.unwrap();
        sqlx::query("UPDATE finance_journals SET posted_at=42 WHERE id='journal-native-create'").execute(db.raw()).await.unwrap();
        assert_ne!(runtime.router().oneshot(edit_request("invalid-draft-terminal",1,p.reviewer_token.expose(),"finance-fixture-b")).await.unwrap().status(),StatusCode::OK);
        sqlx::query("UPDATE finance_journals SET posted_at=NULL WHERE id='journal-native-create'").execute(db.raw()).await.unwrap();
        let mut invalid:serde_json::Value=serde_json::from_str(&edit_body(1)).unwrap();invalid["reason"]="short".into();
        let invalid_request=Request::builder().method("POST").uri("/api/v1/holdings/acme/finance/journals/journal-native-create/edit").header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={}",p.reviewer_token.expose())).header("x-erpx-context-company","company").header("x-erpx-context-assignment","finance-fixture-b").header("x-erpx-context-revision","7").header("x-erpx-context-assignment-version","3").header("idempotency-key","edit-by-b").body(Body::from(invalid.to_string())).unwrap();
        let rejected=runtime.router().oneshot(invalid_request).await.unwrap();assert_eq!(rejected.status(),StatusCode::UNPROCESSABLE_ENTITY);let body=to_bytes(rejected.into_body(),65536).await.unwrap();assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap()["error"]["code"],"VALIDATION_FAILED");let count:i64=sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id='edit-by-b'").fetch_one(db.raw()).await.unwrap();assert_eq!(count,0);
        let response=runtime.router().oneshot(edit_request("edit-by-b",1,p.reviewer_token.expose(),"finance-fixture-b")).await.unwrap();let status=response.status();let bytes=to_bytes(response.into_body(),65536).await.unwrap();assert_eq!(status,StatusCode::OK,"{}",String::from_utf8_lossy(&bytes));
        assert_eq!(runtime.router().oneshot(request("native-create",&payload,"7")).await.unwrap().status(),StatusCode::CREATED);
        let self_post=Request::builder().method("POST").uri("/api/v1/holdings/acme/finance/journals/journal-native-create/post").header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={}",p.reviewer_token.expose())).header("x-erpx-context-company","company").header("x-erpx-context-assignment","finance-fixture-b").header("x-erpx-context-revision","7").header("x-erpx-context-assignment-version","3").header("idempotency-key","self-post-edit").body(Body::from(r#"{"expectedVersion":2}"#)).unwrap();let denied=runtime.router().oneshot(self_post).await.unwrap();assert_eq!(denied.status(),StatusCode::FORBIDDEN);let body=to_bytes(denied.into_body(),65536).await.unwrap();assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap()["error"]["code"],"INDEPENDENT_APPROVER_REQUIRED");
        let response=runtime.router().oneshot(edit_request("edit-by-a",2,maker.token.expose(),"finance-fixture-a")).await.unwrap();let status=response.status();let bytes=to_bytes(response.into_body(),65536).await.unwrap();assert_eq!(status,StatusCode::OK,"{}",String::from_utf8_lossy(&bytes));
        assert_eq!(runtime.router().oneshot(edit_request("edit-by-b",1,p.reviewer_token.expose(),"finance-fixture-b")).await.unwrap().status(),StatusCode::OK);
        let history:(i64,i64)=sqlx::query_as("SELECT (SELECT count(*) FROM finance_manual_draft_editions WHERE journal_id='journal-native-create'),(SELECT count(*) FROM finance_manual_draft_receipt_links WHERE journal_id='journal-native-create')").fetch_one(db.raw()).await.unwrap();assert_eq!(history,(3,3));
        let post=Request::builder().method("POST").uri("/api/v1/holdings/acme/finance/journals/journal-native-create/post").header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={}",p.reviewer_token.expose())).header("x-erpx-context-company","company").header("x-erpx-context-assignment","finance-fixture-b").header("x-erpx-context-revision","7").header("x-erpx-context-assignment-version","3").header("idempotency-key","post-new-create").body(Body::from(r#"{"expectedVersion":3}"#)).unwrap();
        let response=runtime.router().oneshot(post).await.unwrap();let status=response.status();let bytes=to_bytes(response.into_body(),65536).await.unwrap();assert_eq!(status,StatusCode::OK,"{}",String::from_utf8_lossy(&bytes));
        assert_eq!(runtime.router().oneshot(edit_request("edit-by-b",1,p.reviewer_token.expose(),"finance-fixture-b")).await.unwrap().status(),StatusCode::OK);
        assert_eq!(runtime.router().oneshot(request("native-create",&payload,"7")).await.unwrap().status(),StatusCode::CREATED);
        let read_edited=||Request::builder().uri("/api/v1/holdings/acme/finance/journals/journal-native-create/workspace").header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={}",maker.token.expose())).body(Body::empty()).unwrap();
        assert_eq!(runtime.router().oneshot(read_edited()).await.unwrap().status(),StatusCode::OK);
        let original_posted:(String,i64,i64)=sqlx::query_as("SELECT posted_by,posted_at,updated_at FROM finance_journals WHERE id='journal-native-create'").fetch_one(db.raw()).await.unwrap();
        for corruption in ["UPDATE finance_journals SET posted_by=NULL WHERE id='journal-native-create'", "UPDATE finance_journals SET posted_at=NULL WHERE id='journal-native-create'", "UPDATE finance_journals SET updated_at=updated_at+1 WHERE id='journal-native-create'"] {
            sqlx::query(corruption).execute(db.raw()).await.unwrap();
            assert_ne!(runtime.router().oneshot(read_edited()).await.unwrap().status(),StatusCode::OK, "accepted {corruption}");
            sqlx::query("UPDATE finance_journals SET posted_by=$1,posted_at=$2,updated_at=$3 WHERE id='journal-native-create'").bind(&original_posted.0).bind(original_posted.1).bind(original_posted.2).execute(db.raw()).await.unwrap();
        }
        let reverse=Request::builder().method("POST").uri("/api/v1/holdings/acme/finance/journals/journal-native-create/reverse").header("host","acme.example.test").header("cookie",format!("__Host-erpx-product={}",p.reviewer_token.expose())).header("x-erpx-context-company","company").header("x-erpx-context-assignment","finance-fixture-b").header("x-erpx-context-revision","7").header("x-erpx-context-assignment-version","3").header("idempotency-key","reverse-edited").body(Body::from(r#"{"periodId":"period","entryDate":"2026-01-10"}"#)).unwrap();
        let response=runtime.router().oneshot(reverse).await.unwrap();let status=response.status();let body=to_bytes(response.into_body(),65536).await.unwrap();assert_eq!(status,StatusCode::CREATED,"{}",String::from_utf8_lossy(&body));
        assert_eq!(runtime.router().oneshot(read_edited()).await.unwrap().status(),StatusCode::OK);
        let reversal:(String,i64,i64)=sqlx::query_as("SELECT reversed_by,reversed_at,updated_at FROM finance_journals WHERE id='journal-native-create'").fetch_one(db.raw()).await.unwrap();
        for corruption in ["UPDATE finance_journals SET reversed_by=NULL WHERE id='journal-native-create'", "UPDATE finance_journals SET reversed_at=NULL WHERE id='journal-native-create'", "UPDATE finance_journals SET updated_at=updated_at+1 WHERE id='journal-native-create'"] {
            sqlx::query(corruption).execute(db.raw()).await.unwrap();assert_ne!(runtime.router().oneshot(read_edited()).await.unwrap().status(),StatusCode::OK,"accepted {corruption}");
            sqlx::query("UPDATE finance_journals SET reversed_by=$1,reversed_at=$2,updated_at=$3 WHERE id='journal-native-create'").bind(&reversal.0).bind(reversal.1).bind(reversal.2).execute(db.raw()).await.unwrap();
        }
        // Disposable fixture corruption models a broken source chain; production
        // application roles cannot disable the immutable trigger.
        sqlx::raw_sql("CREATE TABLE fixture_saved_links AS SELECT * FROM finance_manual_draft_receipt_links WHERE journal_id='journal-native-create'; ALTER TABLE finance_manual_draft_receipt_links DISABLE TRIGGER finance_manual_draft_receipt_links_immutable").execute(db.raw()).await.unwrap();
        for corruption in ["UPDATE finance_manual_draft_receipt_links SET company_id='foreign' WHERE journal_id='journal-native-create' AND journal_version=2", "UPDATE finance_manual_draft_receipt_links SET receipt_sha256='bad' WHERE journal_id='journal-native-create' AND journal_version=2", "UPDATE finance_manual_draft_receipt_links SET snapshot_sha256='bad' WHERE journal_id='journal-native-create' AND journal_version=2", "UPDATE finance_manual_draft_receipt_links SET previous_sha256='bad' WHERE journal_id='journal-native-create' AND journal_version=3", "DELETE FROM finance_manual_draft_receipt_links WHERE journal_id='journal-native-create' AND journal_version=2"] {
            sqlx::query(corruption).execute(db.raw()).await.unwrap();
            let response=runtime.router().oneshot(read_edited()).await.unwrap();assert_ne!(response.status(),StatusCode::OK,"accepted {corruption}");
            sqlx::raw_sql("DELETE FROM finance_manual_draft_receipt_links WHERE journal_id='journal-native-create';INSERT INTO finance_manual_draft_receipt_links SELECT * FROM fixture_saved_links").execute(db.raw()).await.unwrap();
        }
        sqlx::raw_sql("ALTER TABLE finance_manual_draft_receipt_links ENABLE TRIGGER finance_manual_draft_receipt_links_immutable; DROP TABLE fixture_saved_links").execute(db.raw()).await.unwrap();
        assert_eq!(runtime.router().oneshot(read_edited()).await.unwrap().status(),StatusCode::OK);
        let authority:String=sqlx::query_scalar("SELECT authority_json FROM command_receipts WHERE command_id='native-create'").fetch_one(db.raw()).await.unwrap();
        sqlx::query("UPDATE command_receipts SET authority_json=(authority_json::jsonb || jsonb_build_object('padding',repeat('x',2096000)))::text WHERE command_id='native-create'").execute(db.raw()).await.unwrap();
        let oversized=runtime.router().oneshot(read_edited()).await.unwrap();assert_eq!(oversized.status(),StatusCode::SERVICE_UNAVAILABLE);let body=to_bytes(oversized.into_body(),65536).await.unwrap();assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap()["error"]["code"],"COMMAND_RECEIPT_TOO_LARGE");
        sqlx::query("UPDATE command_receipts SET authority_json=$1 WHERE command_id='native-create'").bind(authority).execute(db.raw()).await.unwrap();
        assert_eq!(runtime.router().oneshot(read_edited()).await.unwrap().status(),StatusCode::OK);
        let mut tx=db.raw().begin().await.unwrap();
        let before:serde_json::Value=sqlx::query_scalar("SELECT jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence) FROM company_package_grants WHERE company_id='company' AND package_id='finance'").fetch_one(&mut *tx).await.unwrap();
        sqlx::query("UPDATE company_package_grants SET state='inactive',version=version+1 WHERE company_id='company' AND package_id='finance'").execute(&mut *tx).await.unwrap();
        sqlx::query("INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) SELECT 'create-withdrawal','company','finance','fixture-a','fixture-withdrawal',$1,jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$2 FROM company_package_grants WHERE company_id='company' AND package_id='finance'").bind(before).bind(wall).execute(&mut *tx).await.unwrap();tx.commit().await.unwrap();
        let current_wall=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        system.scenario.clock.0.store(current_wall+1000,std::sync::atomic::Ordering::SeqCst);
        let replay=runtime.router().oneshot(request("native-create",&payload,"7")).await.unwrap();let replay_status=replay.status();let replay_body=to_bytes(replay.into_body(),65536).await.unwrap();assert_eq!(replay_status,StatusCode::CREATED,"{}",String::from_utf8_lossy(&replay_body));
        assert_eq!(runtime.router().oneshot(request("new-after-withdrawal",&payload,"7")).await.unwrap().status(),StatusCode::FORBIDDEN);
        runtime.close().await;
    }).await;
}

#[tokio::test]
async fn finance_admission_assembly_refuses_bad_trust_manifest_and_company() {
    if ensure_admission_case("finance_admission_assembly_refuses_bad_trust_manifest_and_company") { return; }
    let case = std::env::var(ADMISSION_CASE_ENV).expect("site-a admission case env");
    let manifest = std::env::var(ADMISSION_MANIFEST_ENV).expect("site-a admission manifest env");
    assert!(
        std::path::Path::new(&manifest).is_absolute(),
        "site-a admission manifest path must be absolute: {manifest}"
    );
    let trust_env = erpx_platform_composition::catalog_verify::TRUST_ENV;
    if case != "trust-absent" && case != "trust-empty" {
        assert!(
            std::env::var(trust_env).is_ok_and(|value| !value.is_empty()),
            "site-a admission child {case} requires trust env path"
        );
    }
    let expected: Option<&'static str> = match case.as_str() {
        "trust-absent" => {
            assert!(
                std::env::var(trust_env).is_err(),
                "trust-absent child must not carry trust env"
            );
            Some("PRIVATE_API_FINANCE_WORKFLOW_TRUST_REQUIRED")
        }
        "trust-empty" => {
            assert_eq!(std::env::var(trust_env).as_deref(), Ok(""));
            Some("PRIVATE_API_FINANCE_WORKFLOW_TRUST_REQUIRED")
        }
        "trust-invalid" => Some("PRIVATE_API_FINANCE_WORKFLOW_TRUST_INVALID"),
        "manifest-absent" | "manifest-invalid" => {
            Some("PRIVATE_API_FINANCE_WORKFLOW_MANIFEST_INVALID")
        }
        "admission-invalid" => Some("PRIVATE_API_FINANCE_WORKFLOW_ADMISSION_INVALID"),
        "positive" => None,
        other => panic!("unknown site-a admission case {other}"),
    };
    account::with_system(move |system| async move {
        let mut doc = fixture::document(&system.control, &system.holdings).await;
        doc["financeJournalReads"] = serde_json::json!([{ "holdingId": "h001", "companyId": "company" }]);
        doc["financeJournalPosts"] = serde_json::json!(["h001"]);
        doc["financeJournalCreates"] = serde_json::json!(["h001"]);
        doc["financeJournalEdits"] = serde_json::json!(["h001"]);
        doc["financeJournalReversals"] = serde_json::json!(["h001"]);
        doc["financeWorkflowManifest"] = manifest.into();
        let config = DevelopmentApiConfiguration::parse(&doc.to_string()).unwrap();
        let assembled = assemble_development_api(
            config,
            system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await;
        match expected {
            Some(code) => assert_eq!(assembled.map(|_| ()), Err(code), "site-a admission case {case}"),
            None => {
                let runtime = assembled
                    .unwrap_or_else(|code| panic!("site-a positive admission assembly refused: {code}"));
                runtime.close().await;
            }
        }
    })
    .await;
}

#[tokio::test]
async fn signed_holding_company_selection_persists_only_authorized_company() {
    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let system = &prepared.system;
        let mut config_doc = document(system).await;
        config_doc["operationsCompanies"] = serde_json::json!([
            {"holdingId":"h001","companyId":"company"},
            {"holdingId":"h002","companyId":"northstar-company"},
        ]);
        let config = DevelopmentApiConfiguration::parse(&config_doc.to_string()).unwrap();
        let runtime = assemble_development_api(
            config,
            system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let router = runtime.router();
        let credential = format!("__Host-erpx-product={}", prepared.maker_token.expose());
        let request = |path, origin, company| {
            Request::builder()
                .method("POST")
                .uri(path)
                .header("host", "acme.example.test")
                .header("origin", origin)
                .header("cookie", credential.as_str())
                .header("content-type", "application/json")
                .body(Body::from(serde_json::json!({"companyId": company}).to_string()))
                .unwrap()
        };
        let path = "/api/v1/holdings/acme/companies/active";
        let origin = "https://acme.example.test";
        let response = router.clone().oneshot(request(path, origin, "company")).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.headers()["cache-control"], "private, no-store");
        assert_eq!(
            response.headers()["set-cookie"],
            "erpx_company_h001=company; Path=/; Max-Age=31536000; HttpOnly; Secure; SameSite=Lax; Priority=High",
        );
        let bytes = to_bytes(response.into_body(), 32768).await.unwrap();
        let payload: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(payload, serde_json::json!({"data":{"companyId":"company"}}));

        for (path, origin, company) in [
            (path, "https://northstar.example.test", "company"),
            (path, origin, "foreign-company"),
            ("/api/v1/holdings/northstar/companies/active", origin, "company"),
        ] {
            let response = router.clone().oneshot(request(path, origin, company)).await.unwrap();
            assert!(response.status().is_client_error(), "{path} {origin} {company}: {}", response.status());
            assert!(response.headers().get("set-cookie").is_none());
        }
        let selected: String = sqlx::query_scalar(
            "SELECT company_id FROM account_company_preferences WHERE user_id='fixture-a' AND holding_id='h001'",
        )
        .fetch_one(system.control.raw())
        .await
        .unwrap();
        assert_eq!(selected, "company");

        let path = "/api/v1/holdings/acme/assignments/active";
        let get = || Request::builder()
            .uri(path)
            .header("host", "acme.example.test")
            .header("cookie", credential.as_str())
            .body(Body::empty())
            .unwrap();
        let response = router.clone().oneshot(get()).await.unwrap();
        let status = response.status();
        let payload: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 32768).await.unwrap()).unwrap();
        assert_eq!(status, StatusCode::OK, "{payload}");
        let data = &payload["data"];
        assert_eq!(data["companyId"], "company");
        assert_eq!(data["valid"], true);
        let id = data["assignmentId"].as_str().unwrap();
        let revision = data["revision"].as_i64().unwrap();
        let option = data["options"].as_array().unwrap().iter()
            .find(|option| option["id"] == id).unwrap();
        assert_eq!(option["href"], "/holdings/acme/home");

        let select = |revision| {
            Request::builder()
                .method("POST")
                .uri(path)
                .header("host", "acme.example.test")
                .header("origin", origin)
                .header("cookie", credential.as_str())
                .header("content-type", "application/json")
                .body(Body::from(serde_json::json!({"assignmentId": id, "revision": revision}).to_string()))
                .unwrap()
        };
        let stale = router.clone().oneshot(select(revision - 1)).await.unwrap();
        assert_eq!(stale.status(), StatusCode::CONFLICT);
        assert_eq!(stale.headers().get_all("set-cookie").iter().count(), 0);
        let response = router.clone().oneshot(select(revision)).await.unwrap();
        let status = response.status();
        let cookies = response.headers().get_all("set-cookie").iter()
            .map(|cookie| cookie.to_str().unwrap().to_owned()).collect::<Vec<_>>();
        let payload: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), 32768).await.unwrap()).unwrap();
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(payload["data"]["assignmentId"], id);
        assert_eq!(payload["data"]["href"], "/holdings/acme/home");
        assert_eq!(payload["data"]["appliesToWorkspace"], true);
        assert_eq!(cookies.len(), 2);
        for prefix in ["erpx_assignment_h001=;", "erpx_role_preference_h001=;"] {
            assert!(cookies.iter().any(|cookie| cookie.starts_with(prefix) && cookie.contains("Max-Age=0")));
        }

        let holding = system.holdings[0].raw();
        sqlx::query(
            "INSERT INTO work_role_preferences(user_id,company_id,assignment_id,assignment_version,updated_at)
             VALUES('fixture-a','company',$1,$2,0) ON CONFLICT (user_id,company_id) DO NOTHING",
        )
        .bind(id)
        .bind(option["version"].as_i64().unwrap())
        .execute(holding)
        .await
        .unwrap();
        sqlx::query("DELETE FROM active_work_contexts WHERE user_id='fixture-a' AND company_id='company'")
            .execute(holding)
            .await
            .unwrap();
        let restored = router.clone().oneshot(get()).await.unwrap();
        let status = restored.status();
        let data: serde_json::Value =
            serde_json::from_slice(&to_bytes(restored.into_body(), 32768).await.unwrap()).unwrap();
        assert_eq!(status, StatusCode::OK, "{data}");
        assert_eq!(data["data"]["valid"], true);
        assert_eq!(data["data"]["assignmentId"], id);
        drop(router);
        runtime.close().await;
    })
    .await;
}

#[tokio::test]
async fn mounted_guided_intake_preserves_signed_public_options_and_denials() {
    use erpx_identity_access_server::public::SystemAccountClock;
    use erpx_platform_shared_server::public::Clock;
    use serde_json::{Value, json};
    use std::sync::atomic::Ordering;

    account::with_system(|system| async move {
        // Guided Intake's assembled authority uses the real clock. Keep the
        // fixture's issued sessions and Work selection on that same time base.
        system
            .scenario
            .clock
            .0
            .store(SystemAccountClock.now().get(), Ordering::SeqCst);
        let p = finance_facts::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];

        let mut config = document(&p.system).await;
        config["operationsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            p.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let count_turns = || async {
                sqlx::query_scalar::<_, i64>("SELECT count(*) FROM ai_workspace_turns")
                    .fetch_one(pool.raw())
                    .await
                    .unwrap()
            };
            let before = count_turns().await;
            let send = |method: &str,
                        origin: &str,
                        revision: &str,
                        token: Option<&str>,
                        body: &'static str| {
                let mut request = Request::builder()
                    .method(method)
                    .uri("/api/v1/holdings/acme/assistant/intake?legacy=ignored")
                    .header("host", "acme.example.test")
                    .header("origin", origin)
                    .header("x-erpx-api-transport", "public")
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", "finance-fixture-a")
                    .header("x-erpx-context-revision", revision)
                    .header("x-erpx-context-assignment-version", "3")
                    .header("idempotency-key", "guided-public-fixture");
                if let Some(token) = token {
                    request = request.header("cookie", format!("__Host-erpx-product={token}"));
                }
                let router = router.clone();
                let request = request.body(Body::from(body)).unwrap();
                async move {
                    let response = router.oneshot(request).await.unwrap();
                    let (parts, body) = response.into_parts();
                    let bytes = to_bytes(body, 64 * 1024).await.unwrap();
                    (parts, serde_json::from_slice::<Value>(&bytes).unwrap())
                }
            };
            let origin = "https://acme.example.test";
            let token = Some(p.maker_token.expose());
            let (parts, value) = send("GET", origin, "7", token, "").await;
            assert_eq!(parts.status, StatusCode::OK, "{value}");
            assert_eq!(parts.headers["cache-control"], "private, no-store");
            assert!(parts.headers.get("set-cookie").is_none());
            let data = value["data"].as_object().unwrap();
            assert_eq!(value.as_object().unwrap().len(), 1);
            assert_eq!(data.len(), 2);
            assert!(data["actions"].is_array());
            assert!(data["unavailable"].is_null() || data["unavailable"].is_string());

            let (parts, denial) = send("GET", origin, "7", None, "").await;
            assert_eq!(parts.status, StatusCode::UNAUTHORIZED, "{denial}");
            let (parts, denial) = send(
                "POST",
                origin,
                "6",
                token,
                r#"{"message":"  Prepare a follow-up  ","privateActor":"ignored"}"#,
            )
            .await;
            assert_eq!(parts.status, StatusCode::CONFLICT, "{denial}");
            let (parts, denial) =
                send("POST", "https://northstar.example.test", "7", token, "{}").await;
            assert_eq!(parts.status, StatusCode::FORBIDDEN, "{denial}");
            assert_eq!(denial["error"]["code"], "ORIGIN_FORBIDDEN");
            let (parts, denial) = send("POST", origin, "7", token, r#"{"message":" "}"#).await;
            assert_eq!(parts.status, StatusCode::UNPROCESSABLE_ENTITY, "{denial}");
            assert_eq!(denial["error"]["code"], "VALIDATION_FAILED");
            assert_eq!(count_turns().await, before);
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn mounted_member_profile_patch_preserves_native_and_historical_replays() {
    use serde_json::{Value, json};

    account::with_system(|system| async move {
        let p = finance_facts::setup_without_finance_references(system).await;
        let pool = &p.system.holdings[0];
        sqlx::raw_sql(r#"
            INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
            VALUES('*','custom_finance_review',2,'["finance.read","records.read","module.finance.read"]','[]','["holding"]','fixture',0);
            UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review';
        "#).execute(pool.raw()).await.unwrap();
        let session: String = sqlx::query_scalar("SELECT session_id FROM active_work_contexts WHERE user_id='fixture-a'")
            .fetch_one(pool.raw()).await.unwrap();
        // The retired Workflow writer hashed the JSON.stringify representation
        // in this exact insertion order. Build that oracle independently of the
        // Rust Workflow fingerprint helper used by the new public route.
        let historical_input = r#"{"bio":"Historical bio","links":[{"label":"Example","url":"https://example.test/profile"}],"version":0}"#;
        let historical_identity = format!(
            r#"{{"actor":"fixture-a","assignment":"finance-fixture-a","role":"custom_finance_review","authority":{{"sessionId":{},"revision":7,"assignmentVersion":3}},"company":"company","branch":null,"department":null,"operation":"member.profile.update","recordId":"fixture-a","input":{historical_input}}}"#,
            serde_json::to_string(&session).unwrap(),
        );
        let historical_result = json!({"bio":"Historical bio","links":[{"label":"Example","url":"https://example.test/profile"}],"version":1});
        sqlx::query("INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at) VALUES('historic-profile-command','member.profile.update','fixture-a',encode(sha256(convert_to($1,'UTF8')),'hex'),'fixture-a',$2,0)")
            .bind(historical_identity).bind(historical_result.to_string()).execute(pool.raw()).await.unwrap();
        sqlx::query("INSERT INTO member_profiles(user_id,bio,links_json,version,updated_at) VALUES('fixture-a','Historical bio',$1,1,0),('fixture-b','Peer profile','[]'::jsonb,1,0)")
            .bind(historical_result["links"].clone()).execute(pool.raw()).await.unwrap();
        let mut config = document(&p.system).await;
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            p.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let send = |method: &str, path: &str, revision: &str, token: Option<&str>, key: &str, body: &str, origin: Option<&str>| {
                let mut request = Request::builder()
                    .method(method)
                    .uri(path)
                    .header("host", "acme.example.test")
                    .header("x-erpx-api-transport", "public")
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", "finance-fixture-a")
                    .header("x-erpx-context-revision", revision)
                    .header("x-erpx-context-assignment-version", "3")
                    .header("idempotency-key", key);
                if let Some(token) = token {
                    request = request.header("cookie", format!("__Host-erpx-product={token}"));
                }
                if let Some(origin) = origin {
                    request = request.header("origin", origin);
                }
                let request = request.body(Body::from(body.to_owned())).unwrap();
                let router = router.clone();
                async move {
                    let response = router.oneshot(request).await.unwrap();
                    let (parts, body) = response.into_parts();
                    let bytes = to_bytes(body, 64 * 1024).await.unwrap();
                    (parts, serde_json::from_slice::<Value>(&bytes).unwrap())
                }
            };
            let public = "/api/v1/holdings/acme/profiles/me";
            let private = "/api/v1/holdings/acme/people/profiles/me";
            let token = Some(p.maker_token.expose());
            let fresh = r#"{"bio":"Native bio","links":[],"version":1}"#;
            let noisy = r#"{"version":1.0,"links":[],"bio":" Native bio "}"#;
            let (parts, body) = send("PATCH", public, "7", None, "no-session-profile", fresh, None).await;
            assert_eq!(parts.status, StatusCode::UNAUTHORIZED, "{body}");
            let (parts, body) = send("PATCH", public, "6", token, "old-context-profile", fresh, None).await;
            assert_eq!(parts.status, StatusCode::CONFLICT, "{body}");
            let (parts, body) = send("PATCH", public, "7", token, "foreign-origin-profile", fresh, Some("https://northstar.example.test")).await;
            assert_eq!(parts.status, StatusCode::FORBIDDEN, "{body}");
            assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");

            let historical = r#"{"version":0.0,"links":[{"url":"https://example.test/profile","label":" Example "}],"bio":" Historical bio "}"#;
            let (parts, body) = send("PATCH", public, "7", token, "historic-profile-command", historical, None).await;
            assert_eq!(parts.status, StatusCode::OK, "{body}");
            assert_eq!(body, json!({"data": historical_result}));
            let (parts, body) = send("PATCH", public, "7", token, "historic-profile-command", fresh, None).await;
            assert_eq!(parts.status, StatusCode::CONFLICT, "{body}");

            let (parts, body) = send("PATCH", public, "7", token, "native-profile-command", noisy, None).await;
            assert_eq!(parts.status, StatusCode::OK, "{body}");
            assert_eq!(parts.headers["cache-control"], "private, no-store");
            let expected = json!({"data": {"bio":"Native bio","links":[],"version":2}});
            assert_eq!(body, expected);
            let (parts, replay) = send("PATCH", public, "7", token, "native-profile-command", fresh, None).await;
            assert_eq!(parts.status, StatusCode::OK, "{replay}");
            assert_eq!(replay, expected);
            let (parts, internal) = send("POST", private, "4", token, "native-profile-command", fresh, Some("https://acme.example.test")).await;
            assert_eq!(parts.status, StatusCode::OK, "{internal}");
            assert_eq!(internal["data"], expected["data"]);
            assert_eq!(internal["context"]["userId"], "fixture-a");
            let (parts, denial) = send("PATCH", public, "7", token, "stale-version-profile", fresh, None).await;
            assert_eq!(parts.status, StatusCode::CONFLICT, "{denial}");
            assert_eq!(denial["error"]["code"], "PROFILE_VERSION_CHANGED");

            sqlx::raw_sql(r#"
                INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
                VALUES('*','custom_finance_review',3,'["finance.read","module.finance.read"]','[]','["holding"]','fixture',0);
                UPDATE iam_roles SET published_revision=3 WHERE company_id='*' AND id='custom_finance_review';
            "#).execute(pool.raw()).await.unwrap();
            let (parts, body) = send("PATCH", public, "7", token, "historic-profile-command", historical, None).await;
            assert_eq!(parts.status, StatusCode::OK, "{body}");
            assert_eq!(body, json!({"data": historical_result}));
            let (parts, denial) = send("PATCH", public, "7", token, "role-denied-profile", r#"{"bio":"Must stay unchanged","links":[],"version":2}"#, None).await;
            assert_eq!(parts.status, StatusCode::FORBIDDEN, "{denial}");
            assert_eq!(denial["error"]["code"], "PERMISSION_REQUIRED");
            sqlx::query("UPDATE assignments SET revoked_at=1 WHERE id='finance-fixture-a'")
                .execute(pool.raw()).await.unwrap();
            let (parts, denial) = send("PATCH", public, "7", token, "historic-profile-command", historical, None).await;
            assert!(matches!(parts.status, StatusCode::FORBIDDEN | StatusCode::CONFLICT), "{denial}");
            assert!(denial.get("data").is_none());
            let profiles: Vec<(String, String, i32)> = sqlx::query_as("SELECT user_id,bio,version FROM member_profiles ORDER BY user_id")
                .fetch_all(pool.raw()).await.unwrap();
            assert_eq!(profiles, vec![("fixture-a".into(), "Native bio".into(), 2), ("fixture-b".into(), "Peer profile".into(), 1)]);
            let receipts: i64 = sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE operation='member.profile.update'")
                .fetch_one(pool.raw()).await.unwrap();
            assert_eq!(receipts, 2);
        }).await;
    }).await;
}

#[tokio::test]
async fn composed_leave_calendar_reads_with_the_signed_selected_role_and_workforce_history() {
    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let system = &prepared.system;
        let db = &system.holdings[0];
        sqlx::raw_sql("INSERT INTO hr_people(id,company_id,user_id,legal_name,country_code,status,created_by,created_at,updated_at)
            VALUES('calendar-person','company','fixture-a','Example employee','TH','active','fixture-a',0,0);
          INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at)
            VALUES('calendar-engagement','calendar-person','company','branch','department','employee','salaried','active','2000-01-01','Engineer','THB','fixture-a',0,0);
          INSERT INTO employees(id,user_id,company_id,branch_id,display_name,person_id,created_at)
            VALUES('calendar-employee','fixture-a','company','branch','Example employee','calendar-person',0);
          UPDATE assignments SET valid_from=0 WHERE id IN ('finance-fixture-a','finance-fixture-b');
          INSERT INTO leave_requests(id,number,employee_id,company_id,branch_id,start_date,days,state,version,created_by,created_at,updated_at,person_id,engagement_id)
            VALUES('calendar-request','CAL-1','calendar-employee','company','branch','2026-11-16',1,'approved',2,'fixture-a',0,0,'calendar-person','calendar-engagement'),
              ('calendar-foreign','CAL-2','calendar-employee','company','branch','2026-11-16',1,'approved',1,'fixture-b',0,0,'calendar-person','calendar-engagement')")
            .execute(db.raw()).await.unwrap();
        let config = DevelopmentApiConfiguration::parse(&document(system).await.to_string()).unwrap();
        let runtime = assemble_development_api(config, system.scenario.clock.clone(), Arc::new(SystemAuthenticationSecrets))
            .await.unwrap();
        let router = runtime.router();
        let signed = format!("__Host-erpx-product={}", prepared.maker_token.expose());
        let credential = format!("__Host-erpx-product={}; erpx_company_h001=company", prepared.maker_token.expose());
        let request = |query: &str, cookie: Option<&str>, version: Option<&str>| {
            let mut request = Request::builder()
                .uri(format!("/api/v1/holdings/acme/leave/calendar{query}"))
                .header("host", "acme.example.test");
            if let Some(value) = cookie {
                request = request.header("cookie", value);
            }
            if let Some(version) = version {
                request = request.header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", "finance-fixture-a")
                    .header("x-erpx-context-revision", "7")
                    .header("x-erpx-context-assignment-version", version)
                    .header("x-erpx-context-user", "fixture-a");
            }
            request.body(Body::empty()).unwrap()
        };
        check_and_close(runtime, async {
            let unsigned_missing = router.clone().oneshot(request("", None, None)).await.unwrap();
            assert_eq!(unsigned_missing.status(), StatusCode::UNPROCESSABLE_ENTITY);
            assert_eq!(unsigned_missing.headers()["cache-control"], "private, no-store");
            for query in ["?month=2026-11", "?month=bad"] {
                let unsigned = router.clone().oneshot(request(query, None, None)).await.unwrap();
                assert_eq!(unsigned.status(), StatusCode::UNAUTHORIZED);
                let body = to_bytes(unsigned.into_body(), 32768).await.unwrap();
                assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap()["error"]["code"], "UNAUTHENTICATED");
            }
            if std::env::var("ERPX_PEOPLE_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced") {
                let no_purchase = router.clone().oneshot(request("?month=2026-11", Some(&credential), None)).await.unwrap();
                assert_eq!(no_purchase.status(), StatusCode::FORBIDDEN);
                let bytes = to_bytes(no_purchase.into_body(), 32768).await.unwrap();
                assert_eq!(serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["error"]["code"], "PACKAGE_REQUIRED");
                let mut purchase = db.raw().begin().await.unwrap();
                sqlx::raw_sql("INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,version,reason,evidence,updated_at)
                    VALUES('company','people',1,'active',0,1,'Synthetic purchase','Fixture calendar',0),
                    ('company','people-workforce',1,'active',0,1,'Synthetic purchase','Fixture calendar',0);
                    INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                    SELECT 'calendar-grant-'||package_id,company_id,package_id,'fixture-a','calendar-purchase',NULL,
                        jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                            'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),updated_at
                    FROM company_package_grants WHERE company_id='company' AND package_id IN ('people','people-workforce')")
                    .execute(&mut *purchase).await.unwrap();
                purchase.commit().await.unwrap();
            }
            for version in [None, Some("3")] {
                let response = router.clone().oneshot(request("?month=2026%2D11&month=2026-12", Some(&credential), version)).await.unwrap();
                let status = response.status();
                let body = to_bytes(response.into_body(), 32768).await.unwrap();
                assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
                let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(value["data"]["month"], "2026-11");
                assert_eq!(value["data"]["requests"].as_array().unwrap().len(), 1);
                assert_eq!(value["data"]["requests"][0]["id"], "calendar-request");
                assert_eq!(value["data"]["holidays"], serde_json::json!([]));
            }
            let mut nominated = request("?month=2026-11", Some(&signed), None);
            nominated.headers_mut().insert("x-erpx-requested-company", "company".parse().unwrap());
            assert_eq!(router.clone().oneshot(nominated).await.unwrap().status(), StatusCode::OK);
            let mut company_hint = request("?month=2026-11", Some(&signed), None);
            company_hint.headers_mut().insert("x-erpx-context-company", "company".parse().unwrap());
            assert_eq!(router.clone().oneshot(company_hint).await.unwrap().status(), StatusCode::OK);
            let unique_company = router.clone().oneshot(request("?month=2026-11", Some(&signed), None)).await.unwrap();
            assert_eq!(unique_company.status(), StatusCode::OK);
            sqlx::query("INSERT INTO account_company_preferences(user_id,holding_id,company_id,updated_at) VALUES('fixture-a','h001','company',0)")
                .execute(system.control.raw()).await.unwrap();
            let remembered = router.clone().oneshot(request("?month=2026-11", Some(&signed), None)).await.unwrap();
            assert_eq!(remembered.status(), StatusCode::OK);
            let stale = router.clone().oneshot(request("?month=2026-11", Some(&credential), Some("2"))).await.unwrap();
            assert_eq!(stale.status(), StatusCode::CONFLICT);
            let bytes = to_bytes(stale.into_body(), 32768).await.unwrap();
            assert_eq!(serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["error"]["code"], "WORK_CONTEXT_CHANGED");
            sqlx::query("UPDATE assignments SET version=4 WHERE id='finance-fixture-a'").execute(db.raw()).await.unwrap();
            let outdated = router.oneshot(request("?month=2026-11", Some(&credential), None)).await.unwrap();
            assert!(outdated.status().is_client_error(), "{}", outdated.status());
        }).await;
    }).await;
}

#[tokio::test]
async fn composed_public_directory_reads_only_current_holding_work_contacts() {
    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let system = &prepared.system;
        let db = &system.holdings[0];
        sqlx::raw_sql(
            "UPDATE assignments SET valid_from=0 WHERE id='finance-fixture-a';
             INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,status)
               VALUES('dir-other','company','dir-other','Another Company','dir-other','active');
             INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
               VALUES('dir-branch','branch','dir-branch','Directory Branch','company','company','dir-branch','active'),
                 ('dir-department','department','dir-department','Directory Department','dir-branch','company','dir-branch','active');
             INSERT INTO staff_levels(id,company_id,code,name,rank,level_number,created_at,updated_at)
               VALUES('dir-level','company','L1','Level One',1,1,0,0);
             INSERT INTO organization_positions(id,company_id,branch_id,department_id,title,level_id,created_by,created_at,updated_at)
               VALUES('dir-position','company','dir-branch','dir-department','Service coordinator','dir-level','fixture-a',0,0);
             INSERT INTO hr_people(id,company_id,user_id,legal_name,email,work_email,work_phone,country_code,status,created_by,created_at,updated_at)
               VALUES('dir-visible','company','fixture-a','Visible employee','private@example.test',' work@example.test ',' 123 ','TH','active','fixture-a',0,0),
                 ('dir-other-person','dir-other',NULL,'Other Company employee','other-private@example.test',NULL,' ','TH','active','fixture-a',0,0),
                 ('dir-inactive','company',NULL,'Former employee','former-private@example.test',NULL,NULL,'TH','active','fixture-a',0,0),
                 ('dir-archived','company',NULL,'Archived employee',NULL,NULL,NULL,'TH','archived','fixture-a',0,0),
                 ('dir-no-engagement','company',NULL,'Account without engagement',NULL,NULL,NULL,'TH','active','fixture-a',0,0);
             INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,created_by,created_at,updated_at)
               VALUES('dir-visible-job','dir-visible','company','employee','salaried','active','2000-01-01',NULL,'Engineer','THB','fixture-a',0,0),
                 ('dir-other-job','dir-other-person','dir-other','employee','salaried','suspended','2000-01-01',NULL,'Other role','THB','fixture-a',0,0),
                 ('dir-inactive-job','dir-inactive','company','employee','salaried','ended','2000-01-01','2001-01-01','Former role','THB','fixture-a',0,0),
                 ('dir-archived-job','dir-archived','company','employee','salaried','active','2000-01-01',NULL,'Archived role','THB','fixture-a',0,0),
                 ('dir-contractor-job','dir-visible','company','contractor','contractor','active','2000-01-01',NULL,'Contractor role','THB','fixture-a',0,0);
             UPDATE hr_engagements SET position_id='dir-position',branch_id='dir-branch',department_id='dir-department' WHERE id='dir-visible-job'",
        )
        .execute(db.raw())
        .await
        .unwrap();
        let config = DevelopmentApiConfiguration::parse(&document(system).await.to_string()).unwrap();
        let runtime = assemble_development_api(config, system.scenario.clock.clone(), Arc::new(SystemAuthenticationSecrets))
            .await.unwrap();
        let router = runtime.router();
        let credential = format!("__Host-erpx-product={}; erpx_company_h001=company", prepared.maker_token.expose());
        let request = |host, slug, signed, assignment_version: Option<&str>| {
            let mut request = Request::builder()
                .uri(format!("/api/v1/holdings/{slug}/people-public-directory?ignored=1"))
                .header("host", host);
            if signed {
                request = request.header("cookie", &credential);
            }
            if let Some(version) = assignment_version {
                request = request.header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", "finance-fixture-a")
                    .header("x-erpx-context-revision", "7")
                    .header("x-erpx-context-assignment-version", version)
                    .header("x-erpx-context-user", "fixture-a");
            }
            request.body(Body::empty()).unwrap()
        };
        check_and_close(runtime, async {
            for version in [None, Some("3")] {
                let response = router.clone().oneshot(request("acme.example.test", "acme", true, version)).await.unwrap();
                let status = response.status();
                let cache = response.headers().get("cache-control").cloned();
                let body = to_bytes(response.into_body(), 65536).await.unwrap();
                assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
                assert_eq!(cache.unwrap(), "private, no-store");
                let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
                let data = &value["data"];
                assert!(data["companies"].as_array().unwrap().iter().any(|row| row["id"] == "dir-other"));
                assert!(data["nodes"].as_array().unwrap().iter().any(|row| row["id"] == "dir-branch"));
                assert_eq!(data["levels"], serde_json::json!([
                    {"id":"dir-level","companyId":"company","code":"L1","name":"Level One","number":1}
                ]));
                assert_eq!(data["positions"], serde_json::json!([
                    {"id":"dir-position","companyId":"company","branchId":"dir-branch","departmentId":"dir-department",
                     "title":"Service coordinator","levelId":"dir-level","reportsToPositionId":null,"isCeo":false}
                ]));
                let people = data["people"].as_array().unwrap();
                assert_eq!(people.len(), 2);
                assert_eq!(people[0]["id"], "dir-other-job");
                assert_eq!(people[0]["workPhone"], serde_json::Value::Null);
                assert_eq!(people[1], serde_json::json!({
                    "id":"dir-visible-job","personId":"dir-visible","userId":"fixture-a",
                    "engagementId":"dir-visible-job","companyId":"company","branchId":"dir-branch",
                    "departmentId":"dir-department","positionId":"dir-position","legalName":"Visible employee",
                    "jobTitle":"Service coordinator","workEmail":"work@example.test","workPhone":"123"
                }));
                assert!(!String::from_utf8_lossy(&body).contains("private@example.test"));
            }
            let mut scoped = request("acme.example.test", "acme", true, Some("3"));
            scoped.headers_mut().insert("x-erpx-workspace-branch", "dir-branch".parse().unwrap());
            scoped.headers_mut().insert("x-erpx-workspace-department", "dir-department".parse().unwrap());
            let department = router.clone().oneshot(scoped).await.unwrap();
            assert_eq!(department.status(), StatusCode::OK);
            let mut head = request("acme.example.test", "acme", true, Some("3"));
            *head.method_mut() = axum::http::Method::HEAD;
            let response = router.clone().oneshot(head).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            assert!(to_bytes(response.into_body(), 65536).await.unwrap().is_empty());
            let unsigned = router.clone().oneshot(request("acme.example.test", "acme", false, Some("3"))).await.unwrap();
            assert_eq!(unsigned.status(), StatusCode::UNAUTHORIZED);
            let wrong_holding = router.clone().oneshot(request("acme.example.test", "northstar", true, None)).await.unwrap();
            assert_eq!(wrong_holding.status(), StatusCode::NOT_FOUND);
            let wrong_session = router.clone().oneshot(request("northstar.example.test", "northstar", true, None)).await.unwrap();
            assert_eq!(wrong_session.status(), StatusCode::UNAUTHORIZED);
            let stale = router.clone().oneshot(request("acme.example.test", "acme", true, Some("2"))).await.unwrap();
            assert_eq!(stale.status(), StatusCode::CONFLICT);
            sqlx::query("UPDATE assignments SET revoked_at=1 WHERE id='finance-fixture-a'")
                .execute(db.raw()).await.unwrap();
            let revoked = router.oneshot(request("acme.example.test", "acme", true, None)).await.unwrap();
            assert!(revoked.status().is_client_error(), "{}", revoked.status());
        }).await;
    }).await;
}

#[tokio::test]
async fn mounted_sales_review_counts_use_the_signed_selected_company() {
    use serde_json::json;

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let system = &prepared.system;
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,status)
               VALUES('sales-secondary','company','sales-secondary','Sales Secondary','sales-secondary','active');
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
               VALUES('sales-secondary','review-counts-reader','Review Counts Reader',false,1,'active');
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,
                 scopes_json,created_by,created_at)
               VALUES('sales-secondary','review-counts-reader',1,'[\"commerce.read\"]','[]','[\"holding\"]','fixture-a',0);
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)
               SELECT 'sales-count-reader',user_id,'review-counts-reader','[\"customer_authority\"]',
                 'sales-secondary',valid_from,valid_until,version,scope_kind
               FROM assignments WHERE id='finance-fixture-a';
             UPDATE active_work_contexts SET company_id='sales-secondary',assignment_id='sales-count-reader'
               WHERE user_id='fixture-a';
             INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at)
               VALUES('sales-count-customer','sales-secondary','customer','SALES','Sales Customer','THB',0,0);
             INSERT INTO customer_identity_changes(id,company_id,customer_id,expected_customer_version,
                 previous_json,proposed_json,evidence,created_by,created_at,updated_at)
               VALUES('sales-count-pending','sales-secondary','sales-count-customer',1,'{}','{}',
                 'Synthetic review','fixture-a',0,0)",
        )
        .execute(system.holdings[0].raw()).await.unwrap();
        let mut config = document(system).await;
        config["operationsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        let credential = format!(
            "__Host-erpx-product={}; erpx_company_h001=sales-secondary",
            prepared.maker_token.expose(),
        );
        let request = |host, slug, signed, version: &str| {
            let mut request = Request::builder()
                .uri(format!("/api/v1/holdings/{slug}/customer-reviews/counts"))
                .header("host", host);
            if signed {
                request = request.header("cookie", &credential)
                    .header("x-erpx-context-company", "sales-secondary")
                    .header("x-erpx-context-assignment", "sales-count-reader")
                    .header("x-erpx-context-revision", "7")
                    .header("x-erpx-context-assignment-version", version);
            }
            request.body(Body::empty()).unwrap()
        };
        check_and_close(runtime, async {
            let response = router.clone().oneshot(request("acme.example.test", "acme", true, "3")).await.unwrap();
            let status = response.status();
            let cache = response.headers().get("cache-control").cloned();
            let body = to_bytes(response.into_body(), 8192).await.unwrap();
            assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
            assert_eq!(cache.unwrap(), "private, no-store");
            assert_eq!(serde_json::from_slice::<serde_json::Value>(&body).unwrap(), json!({"data":{"reviews":[
                {"kind":"identity","count":1},{"kind":"duplicates","count":0},{"kind":"access","count":0}
            ]}}));
            for (host, slug, signed, version, expected) in [
                ("acme.example.test", "acme", false, "3", StatusCode::UNAUTHORIZED),
                ("acme.example.test", "northstar", true, "3", StatusCode::NOT_FOUND),
                ("acme.example.test", "acme", true, "2", StatusCode::CONFLICT),
            ] {
                let response = router.clone().oneshot(request(host, slug, signed, version)).await.unwrap();
                let status = response.status();
                let body = to_bytes(response.into_body(), 8192).await.unwrap();
                assert_eq!(status, expected, "{}", String::from_utf8_lossy(&body));
            }
        }).await;
    }).await;
}

#[tokio::test]
async fn mounted_finance_root_preserves_signed_http_read_contract() {
    finance_facts::account::with_system(|system| async move {
        let prepared = finance_facts::setup_with_finance(system, true).await;
        let system = &prepared.system;
        sqlx::query("UPDATE finance_charts SET name='Operations ledger' WHERE id='chart'")
            .execute(system.holdings[0].raw())
            .await
            .unwrap();
        prepared.create("private-root", false).await.unwrap();

        let mut config = document(system).await;
        config["financeJournalReads"] =
            serde_json::json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let router = runtime.router();
        let request = |method, host, path, signed, revision| {
            let mut request = Request::builder()
                .method(method)
                .uri(path)
                .header("host", host)
                .header("origin", format!("https://{host}"))
                .header("x-erpx-api-transport", "public")
                .header("x-erpx-context-company", "company")
                .header("x-erpx-context-assignment", "finance-fixture-a")
                .header("x-erpx-context-revision", revision)
                .header("x-erpx-context-assignment-version", "3");
            if signed {
                request = request.header(
                    "cookie",
                    format!("__Host-erpx-product={}", prepared.maker_token.expose()),
                );
            }
            request.body(Body::empty()).unwrap()
        };
        const ROOT: &str = "/api/v1/holdings/acme/finance";
        const HOST: &str = "acme.example.test";
        check_and_close(runtime, async {
            let send = |method, host, path, signed, revision| {
                router
                    .clone()
                    .oneshot(request(method, host, path, signed, revision))
            };
            for path in [
                ROOT,
                "/api/v1/holdings/acme/finance?chartId=book-chart&chartId=missing",
            ] {
                let response = send("GET", HOST, path, true, "7").await.unwrap();
                let status = response.status();
                assert_eq!(response.headers()["cache-control"], "private, no-store");
                let body = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
                assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
                let data: serde_json::Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(data["data"]["charts"].as_array().unwrap().len(), 2);
                assert!(
                    data["data"]["journals"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|row| row["id"] == "journal-private-root")
                );
                assert!(data["data"]["invoices"].is_array());
                assert!(data["data"]["payments"].is_array());
                assert!(data["data"]["report"].is_object());
            }
            let head = send("HEAD", HOST, ROOT, true, "7").await.unwrap();
            assert_eq!(head.status(), StatusCode::OK);
            assert!(to_bytes(head.into_body(), 1024).await.unwrap().is_empty());

            let empty = send(
                "GET",
                HOST,
                "/api/v1/holdings/acme/finance?chartId=",
                true,
                "7",
            )
            .await
            .unwrap();
            assert_eq!(empty.status(), StatusCode::UNPROCESSABLE_ENTITY);
            let body = to_bytes(empty.into_body(), 8192).await.unwrap();
            let error: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(error["error"]["code"], "CHART_REQUIRED");

            for (method, host, path, signed, revision, expected) in [
                ("GET", HOST, ROOT, false, "7", StatusCode::UNAUTHORIZED),
                ("GET", HOST, ROOT, true, "8", StatusCode::CONFLICT),
                (
                    "GET",
                    "northstar.example.test",
                    ROOT,
                    true,
                    "7",
                    StatusCode::NOT_FOUND,
                ),
                (
                    "GET",
                    HOST,
                    "/api/v1/holdings/northstar/finance",
                    true,
                    "7",
                    StatusCode::NOT_FOUND,
                ),
                (
                    "POST",
                    HOST,
                    ROOT,
                    true,
                    "7",
                    StatusCode::METHOD_NOT_ALLOWED,
                ),
            ] {
                let response = send(method, host, path, signed, revision).await.unwrap();
                assert_eq!(response.status(), expected, "{method} {host} {path}");
            }
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn mounted_finance_sales_receipt_preserves_selected_read_authority() {
    use erpx_finance_server::public::FinanceActor;
    use erpx_finance_server::public::payment_correction::{PaymentReversalInput, reverse_payment};
    use erpx_platform_shared_server::public::{AssignmentId, Clock, CompanyId, HoldingId, UserId};
    use sha2::{Digest, Sha256};

    const RECEIPTS: &str = "/api/v1/holdings/acme/finance/sales/receipts";
    const HTML: &str = "<!doctype html>\n<p>Original issued copy – ใบรับเงิน</p>\n";
    const SNAPSHOT: &str = r#"{"schema":"finance.customer-receipt.v1","paymentId":"mounted-ordinary-payment","allocations":[]}"#;

    finance_facts::account::with_system(|system| async move {
        let prepared = finance_facts::setup_with_finance(system, false).await;
        let system = &prepared.system;
        let db = &system.holdings[0];
        let sha = format!("{:x}", Sha256::digest(HTML.as_bytes()));
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,status)
               VALUES('receipt-other','company','receipt-other','Other Company','receipt-other','active');
             INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
               VALUES('receipt-branch','branch','receipt-branch','Receipt Branch','company','company','receipt-branch','active'),
                     ('receipt-department','department','receipt-department','Receipt Department',
                         'receipt-branch','company','receipt-branch','active');
             INSERT INTO finance_payments(id,company_id,kind,payment_number,payment_date,currency,
                 amount_minor,outstanding_minor,status,created_by,created_at,updated_at)
               VALUES('mounted-ordinary-payment','company','receipt','RCT-MOUNTED','2026-01-02',
                         'THB',10000,0,'settled','fixture-a',0,0),
                     ('mounted-foreign-payment','receipt-other','receipt','RCT-OTHER','2026-01-02',
                         'THB',10000,0,'settled','fixture-a',0,0),
                     ('mounted-field-payment','company','receipt','RCT-FIELD','2026-01-02',
                         'THB',10000,0,'settled','fixture-a',0,0);",
        )
        .execute(db.raw())
        .await
        .unwrap();
        sqlx::query(
            "INSERT INTO finance_customer_receipts(id,company_id,payment_id,document_number,receipt_date,
                 currency,amount_minor,snapshot_json,export_html,export_sha256,issued_by,issued_at)
               VALUES('mounted-ordinary','company','mounted-ordinary-payment','RC-MOUNTED','2026-01-02',
                         'THB',10000,$1,$2,$3,'fixture-a',0),
                     ('mounted-foreign','receipt-other','mounted-foreign-payment','RC-OTHER','2026-01-02',
                         'THB',10000,'{}',$2,$3,'fixture-a',0),
                     ('mounted-field','company','mounted-field-payment','RC-FIELD','2026-01-02',
                         'THB',10000,'{}',$2,$3,'fixture-a',0)",
        )
        .bind(SNAPSHOT)
        .bind(HTML)
        .bind(&sha)
        .execute(db.raw())
        .await
        .unwrap();

        // The deferred Finance journal event captures the actual lines below. Only this
        // receipt has all of the original Treasury and Commerce relationship witnesses.
        sqlx::raw_sql(
            r#"INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,
                 is_control,control_kind,status,version,created_at,updated_at)
               VALUES('mounted-sales-ar','company','chart','1100','Trade receivables','asset',
                         'THB',1,'receivable','active',1,0,0);
               INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at)
               VALUES('mounted-sales-customer','company','customer','RCPT-C','Receipt customer','THB','active',1,0,0);
               INSERT INTO commerce_orders(id,company_id,kind,number,party_id,currency,order_date,
                 due_date,subtotal_minor,tax_minor,state,version,created_by,created_at,updated_at)
               VALUES('mounted-sales-order','company','sales','MOUNTED-SO','mounted-sales-customer',
                         'THB','2026-01-02','2026-01-31',10000,0,'fulfilled',1,'fixture-a',0,0);
               INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at,
                 version,completion_kind,completion_note)
               VALUES('mounted-sales-delivery','mounted-sales-order','MOUNTED-DN','2026-01-02',
                         'fixture-a',0,1,'service','Customer accepted the service');
               INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,
                 currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,
                 credit_account_id,source_type,source_id,source_version,status,version,created_by,created_at,
                 updated_at,base_total_minor,base_outstanding_minor)
               VALUES('mounted-sales-invoice','company','mounted-sales-customer','receivable','MOUNTED-SI',
                         '2026-01-02','2026-01-31','THB',10000,0,10000,0,'mounted-sales-ar','sales',
                         'commerce_fulfillment','mounted-sales-delivery',1,'posted',1,'fixture-a',0,0,10000,0);
               UPDATE commerce_fulfillments SET invoice_id='mounted-sales-invoice',version=version+1
                 WHERE id='mounted-sales-delivery';
               INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,
                 currency,source_type,source_id,memo,status,version,created_by,posted_by,posted_at,created_at,updated_at)
               VALUES('mounted-sales-journal','company','chart','period','MOUNTED-SJ','2026-01-02',
                         'THB','commerce_payment','mounted-sales-payment','Sales receipt','posted',
                         1,'fixture-a','fixture-b',0,0,0);
               INSERT INTO finance_journal_lines(id,journal_id,account_id,debit_minor,credit_minor,
                 base_debit_minor,base_credit_minor,ordinal)
               VALUES('mounted-sales-debit','mounted-sales-journal','cash',10000,0,10000,0,0),
                     ('mounted-sales-credit','mounted-sales-journal','mounted-sales-ar',0,10000,0,10000,1);
               INSERT INTO finance_payments(id,company_id,party_id,kind,payment_number,payment_date,currency,
                 amount_minor,outstanding_minor,status,journal_id,version,created_by,created_at,updated_at)
               VALUES('mounted-sales-payment','company','mounted-sales-customer','receipt','MOUNTED-SP',
                         '2026-01-02','THB',10000,0,'settled','mounted-sales-journal',1,'fixture-a',0,0);
               INSERT INTO finance_allocations(id,company_id,payment_id,invoice_id,amount_minor,
                 base_invoice_minor,base_payment_minor,realized_fx_minor,created_by,created_at)
               VALUES('mounted-sales-allocation','company','mounted-sales-payment','mounted-sales-invoice',
                         10000,10000,10000,0,'fixture-a',0);
               INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,
                 transaction_date,currency,currency_scale,amount_units,usd_units,captured_at)
               VALUES('company','finance_payment','mounted-sales-payment','settled','2026-01-02',
                         'THB',2,10000,10000,0);
               INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,
                 authority_json,created_at)
               VALUES('mounted-sales-settlement','commerce.invoice.settle','fixture-a','synthetic',
                         'mounted-sales-invoice','{"paymentId":"mounted-sales-payment"}','{"companyId":"company"}',0);"#,
        )
        .execute(db.raw())
        .await
        .unwrap();
        sqlx::query(
            r#"INSERT INTO finance_customer_receipts(id,company_id,payment_id,document_number,receipt_date,
                 currency,amount_minor,snapshot_json,export_html,export_sha256,issued_by,issued_at)
               VALUES('mounted-sales-original','company','mounted-sales-payment','RC-SALES','2026-01-02',
                         'THB',10000,
                         '{"schema":"finance.customer-receipt.v1","paymentId":"mounted-sales-payment","journalId":"mounted-sales-journal","allocations":[{"invoiceId":"mounted-sales-invoice","amountMinor":"10000"}]}',
                         $1,$2,'fixture-a',0)"#,
        )
        .bind(HTML)
        .bind(&sha)
        .execute(db.raw())
        .await
        .unwrap();

        // Attach the exact persisted owner marker after the synthetic payment and receipt
        // are present. The real Field writer and its authorization are exercised separately.
        sqlx::raw_sql(
            r#"INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,due_date,
                 currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,
                 credit_account_id,source_type,source_id,created_by,created_at,updated_at)
               VALUES('mounted-field-invoice','company','mounted-sales-customer','receivable','MOUNTED-FI',
                         '2026-01-02','2026-01-31','THB',10000,0,10000,10000,'cash','sales',
                         'field_service','mounted-field-visit','fixture-a',0,0);
               INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at)
               VALUES('mounted-field-payment-origin','finance.payment.create','fixture-a','synthetic',
                         'mounted-field-payment','{"settlementInvoiceId":"mounted-field-invoice"}',0),
                     ('mounted-foreign-field-origin','finance.payment.create','fixture-a','synthetic',
                         'mounted-foreign-payment','{"settlementInvoiceId":"mounted-field-invoice"}',0);"#,
        )
        .execute(db.raw())
        .await
        .unwrap();

        let mut config = document(system).await;
        config["financeJournalReads"] =
            serde_json::json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let router = runtime.router();
        let central = account::login(system, "b@example.test", None).await;
        let candidate = account::child(system, &central, account::ACME).await;
        let candidate_cookie = format!("__Host-erpx-product={}", candidate.token.expose());
        let entry = |id: &str, assignment: &str, version: i64, signed: bool, scoped: bool| {
            let mut request = Request::builder()
                .uri(format!("{RECEIPTS}/{id}/source-entry?companyId=company&assignmentId={assignment}&assignmentVersion={version}"))
                .header("host", "acme.example.test");
            if signed {
                request = request.header("cookie", &candidate_cookie);
            }
            if scoped {
                request = request.header("x-erpx-workspace-branch", "receipt-branch")
                    .header("x-erpx-workspace-department", "receipt-department");
            }
            router.clone().oneshot(request.body(Body::empty()).unwrap())
        };
        let eligible = |response: axum::response::Response, expected| async move {
            let status = response.status();
            let cache = response.headers().get("cache-control").cloned();
            let bytes = to_bytes(response.into_body(), 8192).await.unwrap();
            assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
            assert_eq!(cache.unwrap(), "private, no-store");
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
                serde_json::json!({"data":{"eligible":expected}}),
            );
        };
        let request = |method: &str, id: &str, export: bool, signed: bool, revision: &str| {
            let suffix = if export { "/export" } else { "" };
            let mut request = Request::builder()
                .method(method)
                .uri(format!("{RECEIPTS}/{id}{suffix}"))
                .header("host", "acme.example.test")
                .header("origin", "https://acme.example.test")
                .header("x-erpx-context-company", "company")
                .header("x-erpx-context-assignment", "finance-fixture-a")
                .header("x-erpx-context-revision", revision)
                .header("x-erpx-context-assignment-version", "3");
            if signed {
                request = request.header(
                    "cookie",
                    format!("__Host-erpx-product={}", prepared.maker_token.expose()),
                );
            }
            request.body(Body::empty()).unwrap()
        };
        let send = |method, id, export, signed, revision| {
            router.clone().oneshot(request(method, id, export, signed, revision))
        };
        let error = |response: axum::response::Response, status, code: &'static str| async move {
            let actual = response.status();
            let body = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
            assert_eq!(actual, status, "{}", String::from_utf8_lossy(&body));
            let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(value["error"]["code"], code, "{value}");
        };
        check_and_close(runtime, async {
            let enforced = std::env::var("ERPX_FINANCE_PACKAGE_ENFORCEMENT").as_deref()
                == Ok("enforced");
            let original = "mounted-sales-original";
            let candidate_role = "finance-fixture-b";
            assert_eq!(
                entry(original, candidate_role, 3, false, false).await.unwrap().status(),
                StatusCode::UNAUTHORIZED,
            );
            eligible(entry(original, candidate_role, 3, true, false).await.unwrap(), false).await;
            for export in [false, true] {
                for id in ["missing", "mounted-foreign"] {
                    error(
                        send("GET", id, export, true, "7").await.unwrap(),
                        StatusCode::NOT_FOUND,
                        "RECEIPT_NOT_FOUND",
                    )
                    .await;
                }
                let field = send("GET", "mounted-field", export, true, "7").await.unwrap();
                let status = field.status();
                assert_eq!(field.headers()["cache-control"], "private, no-store");
                let bytes = to_bytes(field.into_body(), 64 * 1024).await.unwrap();
                assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{}", String::from_utf8_lossy(&bytes));
                assert_eq!(
                    serde_json::from_slice::<serde_json::Value>(&bytes).unwrap(),
                    serde_json::json!({"error":{
                        "code":"NATIVE_FINANCE_RECEIPT_REQUIRED",
                        "message":"Use the native Field receipt interface. Native confirmation retains its issued copy."
                    }}),
                );
                for id in [original, "mounted-field"] {
                    let mut scoped = request("GET", id, export, true, "7");
                    scoped.headers_mut().insert(
                        "x-erpx-workspace-branch",
                        axum::http::HeaderValue::from_static("receipt-branch"),
                    );
                    scoped.headers_mut().insert(
                        "x-erpx-workspace-department",
                        axum::http::HeaderValue::from_static("receipt-department"),
                    );
                    error(
                        router.clone().oneshot(scoped).await.unwrap(),
                        StatusCode::NOT_FOUND,
                        "RECEIPT_NOT_FOUND",
                    )
                    .await;
                }
                if enforced {
                    error(
                        send("GET", "mounted-ordinary", export, true, "7").await.unwrap(),
                        StatusCode::FORBIDDEN,
                        "PACKAGE_REQUIRED",
                    )
                    .await;
                }
            }
            assert_eq!(
                send("GET", "mounted-ordinary", false, false, "7").await.unwrap().status(),
                StatusCode::UNAUTHORIZED,
            );
            assert_eq!(
                send("GET", "mounted-ordinary", false, true, "8").await.unwrap().status(),
                StatusCode::CONFLICT,
            );

            if enforced {
                sqlx::raw_sql(
                    r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,
                         starts_at,version,reason,evidence,updated_at)
                       VALUES('company','sales',1,'active',0,1,'Receipt fixture','Synthetic evidence',0);
                       INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,
                         before_json,after_json,created_at)
                       SELECT 'mounted-receipt-sales-grant',company_id,package_id,'fixture-a','synthetic',NULL,
                         jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                           'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                       FROM company_package_grants WHERE company_id='company' AND package_id='sales';"#,
                )
                .execute(db.raw())
                .await
                .unwrap();
                eligible(entry(original, candidate_role, 3, true, false).await.unwrap(), true).await;
                for denied in ["missing", "mounted-ordinary", "mounted-foreign"] {
                    eligible(entry(denied, candidate_role, 3, true, false).await.unwrap(), false).await;
                }
                eligible(entry(original, candidate_role, 2, true, false).await.unwrap(), false).await;
                eligible(entry(original, "finance-fixture-a", 3, true, false).await.unwrap(), false).await;
                eligible(entry(original, candidate_role, 3, true, true).await.unwrap(), false).await;
                for export in [false, true] {
                    error(
                        send("GET", "mounted-ordinary", export, true, "7").await.unwrap(),
                        StatusCode::FORBIDDEN,
                        "PACKAGE_REQUIRED",
                    )
                    .await;
                    let original = send("GET", "mounted-sales-original", export, true, "7").await.unwrap();
                    let status = original.status();
                    let exported_sha = original.headers().get("x-document-sha256").cloned();
                    let bytes = to_bytes(original.into_body(), 64 * 1024).await.unwrap();
                    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
                    if export {
                        assert_eq!(exported_sha.as_ref().and_then(|h| h.to_str().ok()), Some(sha.as_str()));
                        assert_eq!(bytes.as_ref(), HTML.as_bytes());
                    } else {
                        let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                        assert_eq!(body["data"]["receipt"]["id"], "mounted-sales-original", "{body}");
                        assert_eq!(body["data"]["snapshot"]["allocations"][0]["invoiceId"], "mounted-sales-invoice", "{body}");
                    }
                }
                let key = "mounted-sales-receipt-reversal";
                let reviewer = FinanceActor {
                    user_id: UserId::new("fixture-b").unwrap(),
                    assignment_id: AssignmentId::new("finance-fixture-b").unwrap(),
                    company_id: CompanyId::new("company").unwrap(),
                    holding_id: HoldingId::new("h001").unwrap(),
                };
                let mut reversal = db.raw().begin().await.unwrap();
                sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
                    .execute(&mut *reversal)
                    .await
                    .unwrap();
                let outcome = reverse_payment(
                    &mut reversal,
                    &reviewer,
                    "mounted-sales-payment",
                    &PaymentReversalInput {
                        expected_version: 1,
                        period_id: "period".into(),
                        entry_date: "2026-01-03".into(),
                        reason: "Independent correction of the original Treasury receipt".into(),
                    },
                    key,
                    system.scenario.clock.now().get(),
                )
                .await
                .unwrap();
                assert_eq!(outcome["status"], "voided");
                reversal.commit().await.unwrap();

                // The Finance primitive writes the reversal and deferred journal evidence.
                // This fixture supplies the command receipt the outer command would persist;
                // without it, the original Sales history right cannot recover this copy.
                for export in [false, true] {
                    error(
                        send("GET", "mounted-sales-original", export, true, "7").await.unwrap(),
                        StatusCode::FORBIDDEN,
                        "PACKAGE_REQUIRED",
                    )
                    .await;
                }
                sqlx::query(
                    r#"INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,
                         result_json,authority_json,created_at)
                       VALUES($1,'finance.payment.reverse','fixture-b','synthetic','mounted-sales-payment',
                         $2,'{"companyId":"company"}',$3)"#,
                )
                .bind(key)
                .bind(outcome.to_string())
                .bind(system.scenario.clock.now().get())
                .execute(db.raw())
                .await
                .unwrap();
                eligible(entry(original, candidate_role, 3, true, false).await.unwrap(), true).await;
                let cancelled = send("GET", "mounted-sales-original", false, true, "7").await.unwrap();
                let status = cancelled.status();
                let bytes = to_bytes(cancelled.into_body(), 64 * 1024).await.unwrap();
                assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
                let cancelled: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(cancelled["data"]["status"], "cancelled", "{cancelled}");
                assert_eq!(cancelled["data"]["sha256"], sha, "{cancelled}");
                let retained = send("GET", "mounted-sales-original", true, true, "7").await.unwrap();
                let status = retained.status();
                let digest = retained.headers().get("x-document-sha256").cloned();
                let bytes = to_bytes(retained.into_body(), 64 * 1024).await.unwrap();
                assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
                assert_eq!(digest.as_ref().and_then(|h| h.to_str().ok()), Some(sha.as_str()));
                assert_eq!(bytes.as_ref(), HTML.as_bytes());

                sqlx::query("UPDATE assignments SET revoked_at=$1 WHERE id='finance-fixture-b'")
                    .bind(system.scenario.clock.now().get())
                    .execute(db.raw()).await.unwrap();
                eligible(entry(original, candidate_role, 3, true, false).await.unwrap(), false).await;
                finance_facts::grant(db, system.scenario.clock.now().get()).await;
            }
            let selection_rows: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM active_work_contexts WHERE session_id=$1",
            ).bind(&candidate.result.session_id).fetch_one(db.raw()).await.unwrap();
            assert_eq!(selection_rows, 0);
            let detail = send("GET", "mounted-ordinary", false, true, "7").await.unwrap();
            let status = detail.status();
            let body = to_bytes(detail.into_body(), 64 * 1024).await.unwrap();
            assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
            let detail: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(detail["data"]["sha256"], sha);
            assert_eq!(detail["data"]["receipt"]["id"], "mounted-ordinary");
            assert_eq!(detail["data"]["snapshot"], serde_json::from_str::<serde_json::Value>(SNAPSHOT).unwrap());
            assert_eq!(detail["data"]["status"], "issued");
            assert!(detail["context"].is_object(), "{detail}");
            assert!(detail["data"]["receipt"].get("export_html").is_none(), "{detail}");

            let export = send("GET", "mounted-ordinary", true, true, "7").await.unwrap();
            assert_eq!(export.status(), StatusCode::OK);
            assert_eq!(export.headers()["content-type"], "text/html; charset=utf-8");
            assert_eq!(export.headers()["content-security-policy"], "default-src 'none'; style-src 'unsafe-inline'");
            assert_eq!(export.headers()["cache-control"], "private, no-store");
            assert_eq!(export.headers()["referrer-policy"], "no-referrer");
            assert_eq!(export.headers()["x-content-type-options"], "nosniff");
            assert_eq!(export.headers()["x-document-sha256"], sha.as_str());
            assert_eq!(to_bytes(export.into_body(), 64 * 1024).await.unwrap().as_ref(), HTML.as_bytes());
            let head = send("HEAD", "mounted-ordinary", true, true, "7").await.unwrap();
            assert_eq!(head.status(), StatusCode::OK);
            assert!(to_bytes(head.into_body(), 64 * 1024).await.unwrap().is_empty());
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn mounted_agents_root_preserves_signed_workspace_and_command_contract() {
    use serde_json::{Value, json};

    finance_facts::account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let system = &prepared.system;
        let db = &system.holdings[0];
        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,status)
                 VALUES('agent-secondary','company','agent-secondary','Agent Secondary','agent-secondary','active');
             INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
                 VALUES('agent-secondary','agent-fixture-manager','Agent fixture manager',false,1,'active');
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,
                 scopes_json,created_by,created_at)
                 VALUES('agent-secondary','agent-fixture-manager',1,'[\"records.read\",\"ai.manage\"]','[]',
                        '[\"holding\"]','fixture-a',0);
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)
                 SELECT 'agent-fixture-a',user_id,'agent-fixture-manager','[\"agent\"]','agent-secondary',valid_from,
                        valid_until,version,scope_kind FROM assignments WHERE id='finance-fixture-a';
             UPDATE active_work_contexts SET company_id='agent-secondary',assignment_id='agent-fixture-a' WHERE user_id='fixture-a'",
        )
        .execute(db.raw()).await.unwrap();

        let mut config = document(system).await;
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["operationsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        const ROOT: &str = "/api/v1/holdings/acme/agents";
        let send = |method: &str, path: &str, signed: bool, revision: &str, body: Option<Value>| {
            let mut request = Request::builder()
                .method(method).uri(path).header("host","acme.example.test")
                .header("x-erpx-api-transport","public")
                .header("x-erpx-context-company","agent-secondary")
                .header("x-erpx-context-assignment","agent-fixture-a")
                .header("x-erpx-context-revision",revision)
                .header("x-erpx-context-assignment-version","3");
            if signed {
                request = request.header("cookie",format!("__Host-erpx-product={}; erpx_company_h001=agent-secondary",prepared.maker_token.expose()));
            }
            let body = match body {
                Some(value) => {
                    request = request.header("origin","https://acme.example.test")
                        .header("content-type","application/json").header("idempotency-key","agent-root-command");
                    Body::from(value.to_string())
                }
                None => Body::empty(),
            };
            router.clone().oneshot(request.body(body).unwrap())
        };
        check_and_close(runtime, async {
            let response = send("GET",ROOT,true,"7",None).await.unwrap();
            let status = response.status();
            let cache = response.headers().get("cache-control").cloned();
            let bytes = to_bytes(response.into_body(),65536).await.unwrap();
            assert_eq!(status,StatusCode::OK,"{}",String::from_utf8_lossy(&bytes));
            assert_eq!(cache.unwrap(),"private, no-store");
            let workspace: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(workspace["data"]["invocations"],json!([]));
            assert_eq!(workspace["data"]["sessions"],json!([]));
            assert!(workspace["data"]["agents"].is_array());
            for (method,path,signed,revision,status) in [
                ("GET","/api/v1/holdings/acme/agents?view=evidence",true,"7",StatusCode::SERVICE_UNAVAILABLE),
                ("GET",ROOT,false,"7",StatusCode::UNAUTHORIZED),
                ("GET",ROOT,true,"8",StatusCode::CONFLICT),
                ("GET","/api/v1/holdings/northstar/agents",true,"7",StatusCode::NOT_FOUND),
                ("HEAD",ROOT,true,"7",StatusCode::OK),
            ] {
                let response = send(method,path,signed,revision,None).await.unwrap();
                let actual = response.status();
                let bytes = to_bytes(response.into_body(),65536).await.unwrap();
                assert_eq!(actual,status,"{method} {path}: {}",String::from_utf8_lossy(&bytes));
            }
            let response = send("POST",ROOT,true,"7",Some(json!({"entity":"unknown"}))).await.unwrap();
            assert_eq!(response.status(),StatusCode::UNPROCESSABLE_ENTITY);
            let bytes = to_bytes(response.into_body(),65536).await.unwrap();
            let error: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(error["error"]["code"],"AGENT_ENTITY_REQUIRED");
            let body = json!({"entity":"agent","name":"Retirement proof agent","purpose":"Signed governance fixture"});
            let mut receipts = Vec::new();
            for _ in 0..2 {
                let response = send("POST",ROOT,true,"7",Some(body.clone())).await.unwrap();
                let status = response.status();
                let bytes = to_bytes(response.into_body(),65536).await.unwrap();
                assert_eq!(status,StatusCode::OK,"{}",String::from_utf8_lossy(&bytes));
                receipts.push(serde_json::from_slice::<Value>(&bytes).unwrap());
            }
            assert_eq!(receipts[0],receipts[1]);
            let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM agent_catalog WHERE company_id='agent-secondary' AND name='Retirement proof agent'")
                .fetch_one(db.raw()).await.unwrap();
            assert_eq!(rows,1);
        }).await;
    }).await;
}

#[tokio::test]
async fn files_withdraw_lineage_keeps_exact_owner_and_current_scope() {
    use erpx_platform_composition::field_attachment_link_routing::{
        WithdrawLinkRoute, inspect_withdraw_link_routing, lock_withdraw_link_routing_sources,
    };
    use erpx_platform_runtime_server::public::postgres::PgTransactionError;
    use erpx_platform_shared_server::public::{CompanyId, FailureKind};

    finance_facts::account::with_system(|system| async move {
        let prepared = finance_facts::setup(system).await;
        let mut tx = prepared.system.holdings[0].raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx)
            .await
            .unwrap();
        sqlx::query("SET LOCAL search_path TO pg_catalog, public, pg_temp")
            .execute(&mut *tx)
            .await
            .unwrap();
        lock_withdraw_link_routing_sources(&mut tx).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO public.finance_journals(
                 id,company_id,chart_id,period_id,journal_number,entry_date,currency,
                 source_type,source_id,created_by,created_at,updated_at
             ) VALUES('withdraw-journal','company','chart','period','WJ','2026-01-01','THB',
                      'field_service_parts','visit','fixture',0,0);
             INSERT INTO public.finance_parties(
                 id,company_id,kind,code,name,currency,created_at,updated_at
             ) VALUES('withdraw-party','company','customer','WP','Withdrawal fixture','THB',0,0);
             INSERT INTO public.finance_invoices(
                 id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,
                 subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,
                 source_type,source_id,created_by,created_at,updated_at
             ) VALUES('withdraw-invoice','company','withdraw-party','receivable','WI','2026-01-01',
                      '2026-01-02','THB',1,0,1,1,'cash','sales','field_service','visit','fixture',0,0);
             INSERT INTO public.command_receipts(
                 command_id,operation,actor_id,request_hash,record_id,result_json,created_at
             ) VALUES('withdraw-payment-origin','finance.payment.create','fixture','fixture',
                      'withdraw-payment','{\"settlementInvoiceId\":\"withdraw-invoice\"}',0);",
        )
        .execute(&mut *tx)
        .await
        .unwrap();

        for (link, owner_type, owner_id) in [
            ("generic", "expense_claim", "expense"),
            ("field", "field_service_visit", "visit"),
            ("journal", "finance_journal", "withdraw-journal"),
            ("payment", "finance_payment", "withdraw-payment"),
            ("mixed", "finance_journal", "withdraw-journal"),
            ("late", "finance_payment", "late-payment"),
        ] {
            let set = format!("withdraw-set-{link}");
            sqlx::query(
                "INSERT INTO public.attachment_sets(
                    id,company_id,target_type,target_id,component_kind,component_ref,purpose_key,expected_target_version,
                    policy_version,classification,audience_json,state,created_by,created_at,updated_at
                 ) VALUES($1,'company',$2,$3,'record',$4,'receipt',1,1,'confidential','{}','draft','fixture',0,0)",
            )
            .bind(&set)
            .bind(owner_type)
            .bind(owner_id)
            .bind(link)
            .execute(&mut *tx)
            .await
            .unwrap();
            let upload = if link == "mixed" {
                sqlx::query(
                    "INSERT INTO public.upload_intents(
                        id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,
                        status,created_by,expires_at,created_at,updated_at,company_id,attachment_set_id
                     ) VALUES('withdraw-mixed-upload','finance_payment','withdraw-payment','receipt','x.txt',
                              'text/plain',1,'withdraw/x.txt','uploaded','fixture',1,0,0,'company',$1)",
                )
                .bind(&set)
                .execute(&mut *tx)
                .await
                .unwrap();
                Some("withdraw-mixed-upload")
            } else {
                None
            };
            sqlx::query(
                "INSERT INTO public.attachment_links(
                    id,set_id,upload_intent_id,state,created_by,created_at,expires_at
                 ) VALUES($1,$2,$3,'draft','fixture',0,1)",
            )
            .bind(format!("withdraw-link-{link}"))
            .bind(&set)
            .bind(upload)
            .execute(&mut *tx)
            .await
            .unwrap();
        }
        let company = CompanyId::new("company").unwrap();
        for (id, owner) in [
            ("withdraw-link-generic", WithdrawLinkRoute::Generic),
            ("withdraw-link-field", WithdrawLinkRoute::Field),
            ("withdraw-link-journal", WithdrawLinkRoute::FinanceJournal),
            ("withdraw-link-payment", WithdrawLinkRoute::FinancePayment),
            ("withdraw-link-mixed", WithdrawLinkRoute::FinanceJournal),
        ] {
            let observed = inspect_withdraw_link_routing(&mut tx, &company, id)
                .await
                .unwrap();
            assert_eq!(observed.route(), owner, "{id}");
            observed.require_current(&mut tx).await.unwrap();
        }

        let foreign = CompanyId::new("foreign").unwrap();
        for id in [
            "withdraw-link-field",
            "withdraw-link-journal",
            "withdraw-link-payment",
            "withdraw-link-mixed",
        ] {
            assert!(matches!(
                inspect_withdraw_link_routing(&mut tx, &foreign, id).await,
                Err(PgTransactionError::Business(error))
                    if error.kind == FailureKind::NotFound && error.code == "ATTACHMENT_NOT_FOUND"
            ));
        }

        let observed = inspect_withdraw_link_routing(&mut tx, &company, "withdraw-link-late")
            .await
            .unwrap();
        assert_eq!(observed.route(), WithdrawLinkRoute::Generic);
        sqlx::query(
            "INSERT INTO public.command_receipts(
                command_id,operation,actor_id,request_hash,record_id,result_json,created_at
             ) VALUES('late-withdraw-origin','finance.payment.create','fixture','fixture',
                      'late-payment','{\"settlementInvoiceId\":\"withdraw-invoice\"}',0)",
        )
        .execute(&mut *tx)
        .await
        .unwrap();
        assert!(matches!(
            observed.require_current(&mut tx).await,
            Err(PgTransactionError::Business(error))
                if error.kind == FailureKind::Conflict && error.code == "FIELD_LINK_ROUTE_CHANGED"
        ));
        assert_eq!(
            inspect_withdraw_link_routing(&mut tx, &company, "withdraw-link-late")
                .await
                .unwrap()
                .route(),
            WithdrawLinkRoute::FinancePayment
        );
        tx.rollback().await.unwrap();
    })
    .await;
}

#[allow(dead_code, unused_imports)]
#[path = "../../support/field_service/parts.rs"]
mod files_field_facts;

#[tokio::test]
async fn mounted_files_withdraw_dispatches_signed_generic_and_protects_specialized_links() {
    exercise_mounted_files_withdraw(false).await;
}

#[cfg(feature = "files-scan-worker")]
#[tokio::test]
async fn mounted_files_withdraw_dispatches_finance_journal_with_real_provider() {
    exercise_mounted_files_withdraw(true).await;
}

#[tokio::test]
async fn mounted_customer_access_browser_ingress_preserves_source_and_command_contracts() {
    use serde_json::{Value, json};

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let db = &prepared.system.holdings[0];
        sqlx::raw_sql(
            r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
                 VALUES('company','customer-browser-staff','Customer authority staff',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
                 VALUES('company','customer-browser-staff',1,'["commerce.read","commerce.sales","commerce.approve"]','[]','["holding"]','fixture-a',0);
               UPDATE assignments SET role='customer-browser-staff',modules_json='["customer_authority","sales"]',
                    valid_from=0,valid_until=4102444800000 WHERE id IN ('finance-fixture-a','finance-fixture-b');
               INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
                 VALUES('customer-browser-branch','branch','customer-browser-branch','Sales branch','company','company','customer-browser-branch','active'),
                       ('customer-browser-foreign','company','customer-browser-foreign','Other company',NULL,'customer-browser-foreign',NULL,'active');
               INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at)
                 VALUES('customer-browser-maker','fixture-a','company','Sales Maker','TH','fixture-a',0,0),
                       ('customer-browser-reviewer','fixture-b','company','Sales Reviewer','TH','fixture-a',0,0);
               INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at)
                 VALUES('customer-browser-maker-engagement','customer-browser-maker','company','employee','salaried','active','2020-01-01','Sales manager','THB','fixture-a',0,0),
                       ('customer-browser-reviewer-engagement','customer-browser-reviewer','company','employee','salaried','active','2020-01-01','Sales manager','THB','fixture-a',0,0);
               INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy)
                 VALUES('company','fixture-a','local:fixture-a','customer-browser-maker','active','local'),
                       ('company','fixture-b','local:fixture-b','customer-browser-reviewer','active','local');
               INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at)
                 VALUES('customer-browser-party','company','customer','LOCAL','Local Customer','THB','active',1,0,0),
                       ('customer-browser-foreign-party','customer-browser-foreign','customer','FOREIGN','Foreign Customer','THB','active',1,0,0);
               INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,currency,order_date,due_date,note,state,subtotal_minor,tax_minor,version,created_by,created_at,updated_at)
                 VALUES('customer-browser-order','company','customer-browser-branch','quote','QT-APPROVED','customer-browser-party','THB','2026-01-01','2026-01-01','','confirmed',100,0,3,'fixture-a',0,0),
                       ('customer-browser-draft','company','customer-browser-branch','quote','QT-DRAFT','customer-browser-party','THB','2026-01-01','2026-01-01','','draft',100,0,1,'fixture-a',0,0),
                       ('customer-browser-foreign-order','customer-browser-foreign','customer-browser-foreign','quote','QT-FOREIGN','customer-browser-foreign-party','THB','2026-01-01','2026-01-01','','confirmed',100,0,1,'fixture-a',0,0);"#,
        )
        .execute(db.raw())
        .await
        .unwrap();

        let mut config = document(&prepared.system).await;
        config["operationsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            prepared.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            const PATH: &str = "/api/v1/holdings/acme/customer-access/browser-ingress/root";
            const ORIGIN: &str = "https://acme.example.test";

            let outgoing = |method: &str, path: &str, reviewer: Option<bool>, public: bool| {
                let mut req = Request::builder()
                    .method(method)
                    .uri(path)
                    .header("host", "acme.example.test");
                if let Some(reviewer) = reviewer {
                    let (token, assignment) = if reviewer {
                        (&prepared.reviewer_token, "finance-fixture-b")
                    } else {
                        (&prepared.maker_token, "finance-fixture-a")
                    };
                    req = req.header("cookie", format!("__Host-erpx-product={}", token.expose()))
                        .header("x-erpx-context-company", "company")
                        .header("x-erpx-context-assignment", assignment)
                        .header("x-erpx-context-revision", "7")
                        .header("x-erpx-context-assignment-version", "3");
                }
                if public {
                    req = req.header("x-erpx-api-transport", "public");
                }
                req
            };
            let get = |method, path, reviewer, public| {
                router.clone().oneshot(outgoing(method, path, reviewer, public).body(Body::empty()).unwrap())
            };
            let post = |origin: Option<&str>, reviewer, key: &str, input: &Value| {
                let mut req = outgoing("POST", PATH, reviewer, true)
                    .header("content-type", "application/json")
                    .header("idempotency-key", key);
                if let Some(origin) = origin {
                    req = req.header("origin", origin);
                }
                router.clone().oneshot(req.body(Body::from(input.to_string())).unwrap())
            };
            async fn wire(response: axum::response::Response) -> (StatusCode, Value) {
                let status = response.status();
                let bytes = to_bytes(response.into_body(), 32768).await.unwrap();
                (status, serde_json::from_slice(&bytes).unwrap())
            }

            let response = get("GET", PATH, Some(false), true).await.unwrap();
            assert_eq!(response.headers()["cache-control"], "private, no-store");
            let (status, body) = wire(response).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body, json!({"data":{"rows":[],"sources":[
                {"id":"customer-browser-order","number":"QT-APPROVED","name":"Local Customer","version":3}
            ]}}));
            let head = get("HEAD", PATH, Some(false), true).await.unwrap();
            assert_eq!(head.status(), StatusCode::OK);
            assert!(to_bytes(head.into_body(), 32768).await.unwrap().is_empty());
            for (path, actor, public, status) in [
                (PATH, Some(false), false, StatusCode::NOT_FOUND),
                (PATH, None, true, StatusCode::UNAUTHORIZED),
                ("/api/v1/holdings/acme/customer-access/browser-ingress/root?id=customer-browser-order",
                    Some(false), true, StatusCode::UNPROCESSABLE_ENTITY),
            ] {
                let (actual, body) = wire(get("GET", path, actor, public).await.unwrap()).await;
                assert_eq!(actual, status, "{body}");
                assert!(body.get("data").is_none());
            }

            let create = json!({
                "orderId":"customer-browser-order","sourceVersion":3,"email":"buyer@example.test",
                "expiresAt":1_800_086_400_000_i64,"reason":"Approve access to the confirmed source"
            });
            let key = "customer-browser-valid-request";
            for origin in [None, Some("https://northstar.example.test")] {
                let (status, body) = wire(post(origin, None, key, &create).await.unwrap()).await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
                assert_eq!(body["error"]["code"], "ORIGIN_FORBIDDEN");
            }

            let enforced = std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced");
            if enforced {
                let (status, body) = wire(post(Some(ORIGIN), Some(false), key, &create).await.unwrap()).await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
                assert_eq!(body["error"]["code"], "PACKAGE_REQUIRED");
            }
            sqlx::raw_sql(
                r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,version,reason,evidence,updated_at)
                     VALUES('company','sales',1,'active',0,1,'Browser fixture','synthetic evidence',0),
                           ('company','sales-portal',1,'active',0,1,'Browser fixture','synthetic evidence',0);
                   INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                     SELECT 'customer-browser-grant-'||package_id,company_id,package_id,'fixture-a','fixture',NULL,
                       jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                         'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                     FROM company_package_grants WHERE company_id='company' AND package_id IN ('sales','sales-portal');"#,
            )
            .execute(db.raw())
            .await
            .unwrap();

            let requested = json!({"data":{
                "id":"customer-access-customer-browser-valid-request","status":"pending","version":1
            }});
            let response = post(Some(ORIGIN), Some(false), key, &create).await.unwrap();
            assert_eq!(response.headers()["cache-control"], "private, no-store");
            assert_eq!(wire(response).await, (StatusCode::OK, requested.clone()));
            assert_eq!(wire(post(Some(ORIGIN), Some(false), key, &create).await.unwrap()).await,
                (StatusCode::OK, requested.clone()));

            let mut wrong_source = create.clone();
            wrong_source["orderId"] = json!("customer-browser-foreign-order");
            let (status, body) = wire(post(Some(ORIGIN), Some(false), "customer-browser-foreign-command", &wrong_source)
                .await.unwrap()).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
            let mut stale_source = create.clone();
            stale_source["sourceVersion"] = json!(2);
            let (status, body) = wire(post(Some(ORIGIN), Some(false), "customer-browser-stale-command", &stale_source)
                .await.unwrap()).await;
            assert_eq!(status, StatusCode::CONFLICT, "{body}");

            let binding = requested["data"]["id"].as_str().unwrap();
            let approve = json!({"id":binding,"action":"approve","expectedVersion":1,"reason":"Independent approval"});
            let approval_key = "customer-browser-review-approve";
            let (status, body) = wire(post(Some(ORIGIN), Some(false), approval_key, &approve).await.unwrap()).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
            assert_eq!(body["error"]["code"], "INDEPENDENT_APPROVER_REQUIRED");
            let approved = json!({"data":{"id":binding,"status":"approved","version":2}});
            for _ in 0..2 {
                assert_eq!(wire(post(Some(ORIGIN), Some(true), approval_key, &approve).await.unwrap()).await,
                    (StatusCode::OK, approved.clone()));
            }

            let rebinding_key = "customer-browser-reject-create";
            let mut second = create;
            second["email"] = json!("second-buyer@example.test");
            let (_, second_read) = wire(post(Some(ORIGIN), Some(false), rebinding_key, &second).await.unwrap()).await;
            let second_id = second_read["data"]["id"].as_str().unwrap();
            let reject = json!({"id":second_id,"action":"reject","expectedVersion":1,"reason":"Independent rejection"});
            let rejection_key = "customer-browser-review-reject";
            let rejected = json!({"data":{"id":second_id,"status":"rejected","version":2}});
            for _ in 0..2 {
                assert_eq!(wire(post(Some(ORIGIN), Some(true), rejection_key, &reject).await.unwrap()).await,
                    (StatusCode::OK, rejected.clone()));
            }

            if std::env::var_os("BETTER_AUTH_SECRET").is_some() {
                for (action, generation) in [("invite", 1), ("resend", 2)] {
                    let invitation = json!({
                        "id":binding,"action":action,"expectedVersion":2,"reason":"Reviewed portal invitation"
                    });
                    let key = format!("browser-portal-{action}");
                    let response = post(Some(ORIGIN), Some(true), &key, &invitation).await.unwrap();
                    let (status, receipt) = wire(response).await;
                    assert_eq!(status, StatusCode::OK, "{receipt}");
                    assert_eq!(receipt.as_object().unwrap().len(), 1);
                    assert_eq!(receipt["data"]["bindingId"], binding);
                    assert_eq!(receipt["data"]["state"], "queued");
                    assert_eq!(receipt["data"]["generation"], generation);
                    assert_eq!(wire(post(Some(ORIGIN), Some(true), &key, &invitation).await.unwrap()).await,
                        (StatusCode::OK, receipt));
                }
            }

            if enforced {
                sqlx::raw_sql(
                    r#"UPDATE company_package_grants SET state='draining',version=2
                         WHERE company_id='company' AND package_id='sales-portal';
                       INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                         SELECT 'customer-browser-grant-draining',company_id,package_id,'fixture-a','fixture',
                           (SELECT after_json FROM company_package_grant_events WHERE id='customer-browser-grant-sales-portal'),
                           jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                             'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                         FROM company_package_grants WHERE company_id='company' AND package_id='sales-portal';"#,
                )
                .execute(db.raw())
                .await.unwrap();
                let (status, body) = wire(
                    post(Some(ORIGIN), Some(false), "customer-browser-new-during-drain", &second).await.unwrap(),
                ).await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
                assert_eq!(body["error"]["code"], "CUSTOMER_ACCESS_PURCHASE_REQUIRED");
            }

            let revoke = json!({"id":binding,"action":"revoke","expectedVersion":2,"reason":"Withdraw access approval"});
            let revocation_key = "customer-browser-review-revoke";
            let revoked = json!({"data":{"id":binding,"status":"revoked","version":3}});
            for _ in 0..2 {
                assert_eq!(wire(post(Some(ORIGIN), Some(true), revocation_key, &revoke).await.unwrap()).await,
                    (StatusCode::OK, revoked.clone()));
            }
            let counts: (i64, i64, i64, i64, i64) = sqlx::query_as(
                "SELECT
                    (SELECT count(*) FROM customer_access_bindings WHERE id LIKE 'customer-access-customer-browser-%'),
                    (SELECT count(*) FROM customer_access_events WHERE binding_id LIKE 'customer-access-customer-browser-%'),
                    (SELECT count(*) FROM command_receipts WHERE command_id LIKE 'customer-browser-%'),
                    (SELECT count(*) FROM audit_events WHERE command_id LIKE 'customer-browser-%'),
                    (SELECT count(*) FROM outbox_events WHERE command_id LIKE 'customer-browser-%')",
            )
            .fetch_one(db.raw()).await.unwrap();
            assert_eq!(counts, (2, 5, 5, 5, 5));

            if std::env::var_os("BETTER_AUTH_SECRET").is_some() {
                let generations: Vec<(i32, String)> = sqlx::query_as(
                    "SELECT generation,state FROM customer_portal_invitations
                     WHERE binding_id=$1 ORDER BY generation",
                )
                .bind(binding)
                .fetch_all(db.raw()).await.unwrap();
                assert_eq!(generations, vec![(1, "superseded".into()), (2, "revoked".into())]);
            }

            // The source creator, responding staff, and closing staff are
            // distinct. Both browser actions use the original support owner.
            sqlx::raw_sql(
                r#"INSERT INTO customer_access_bindings(id,company_id,order_id,customer_id,email,expires_at,status,reason,created_by,approved_by,reviewed_at,version,created_at,updated_at)
                     VALUES('support-browser-binding','company','customer-browser-order','customer-browser-party','support-buyer@example.test',1800086400000,'approved','Support fixture','third-source-creator','fixture-b',2,2,1,2);
                   INSERT INTO customer_access_identities(binding_id,user_id,email,bound_at)
                     VALUES('support-browser-binding','support-buyer','support-buyer@example.test',3);
                   INSERT INTO customer_portal_actions(id,company_id,binding_id,order_id,customer_id,user_id,action,note,source_version,request_key,request_hash,status,created_at)
                     VALUES('support-browser-request','company','support-browser-binding','customer-browser-order','customer-browser-party','support-buyer','request_support','Original customer request',3,'support-browser-request-key','0','recorded',4);"#,
            )
            .execute(db.raw()).await.unwrap();
            let support_response = json!({
                "action":"respond-support","requestId":"support-browser-request",
                "expectedBindingVersion":2,"expectedResponseVersion":0,
                "message":"Independent customer response","reason":"Review customer request"
            });
            let respond_key = "support-browser-staff-response";
            let (status, published) =
                wire(post(Some(ORIGIN), Some(false), respond_key, &support_response).await.unwrap()).await;
            assert_eq!(status, StatusCode::OK, "{published}");
            assert_eq!(published.as_object().unwrap().len(), 1);
            assert_eq!(published["data"]["status"], "published");
            assert_eq!(published["data"]["version"], 1);
            assert_eq!(wire(post(Some(ORIGIN), Some(false), respond_key, &support_response).await.unwrap()).await,
                (StatusCode::OK, published));

            let revoke_support = json!({
                "id":"support-browser-binding","action":"revoke","expectedVersion":2,
                "reason":"Withdraw approved support source"
            });
            let (status, body) = wire(post(Some(ORIGIN), Some(true), "support-browser-staff-revoke",
                &revoke_support).await.unwrap()).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body["data"]["version"], 3);

            let close_support = json!({
                "action":"close-support","requestId":"support-browser-request",
                "expectedBindingVersion":3,"expectedResponseVersion":1,
                "reason":"Independent closure without acknowledgement"
            });
            let close_key = "support-browser-staff-close";
            let (status, body) = wire(post(Some(ORIGIN), Some(false), close_key, &close_support).await.unwrap()).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
            assert_eq!(body["error"]["code"], "INDEPENDENT_PORTAL_CLOSER_REQUIRED");
            let (status, closed) =
                wire(post(Some(ORIGIN), Some(true), close_key, &close_support).await.unwrap()).await;
            assert_eq!(status, StatusCode::OK, "{closed}");
            assert_eq!(closed.as_object().unwrap().len(), 1);
            assert_eq!(closed["data"]["status"], "closed_without_customer_acknowledgement");
            assert_eq!(closed["data"]["version"], 2);
            assert_eq!(wire(post(Some(ORIGIN), Some(true), close_key, &close_support).await.unwrap()).await,
                (StatusCode::OK, closed));
            let support_receipts: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM command_receipts WHERE command_id LIKE 'support-browser-staff-%'",
            )
            .fetch_one(db.raw()).await.unwrap();
            assert_eq!(support_receipts, 3);
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn customer_access_public_detail_owns_history_and_purchase_in_one_unit() {
    use serde_json::{Value, json};

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let db = &prepared.system.holdings[0];
        sqlx::raw_sql(
            r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
                 VALUES('company','customer-detail-writer','Customer authority seller',false,1,'active'),
                       ('company','customer-detail-reader','Customer authority reader',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
                 VALUES('company','customer-detail-writer',1,'["commerce.read","commerce.sales"]','[]','["holding"]','fixture-a',0),
                       ('company','customer-detail-reader',1,'["commerce.read"]','[]','["holding"]','fixture-a',0);
               UPDATE assignments SET role='customer-detail-writer',modules_json='["customer_authority"]'
                 WHERE id='finance-fixture-a';
               UPDATE assignments SET role='customer-detail-reader',modules_json='["customer_authority"]'
                 WHERE id='finance-fixture-b';
               INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
                 VALUES('customer-detail-branch','branch','customer-detail-branch','Customer-facing branch','company','company','customer-detail-branch','active'),
                       ('customer-detail-foreign','company','customer-detail-foreign','Foreign company',NULL,'customer-detail-foreign',NULL,'active');
               INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,version,created_at,updated_at)
                 VALUES('customer-detail-party','company','customer','LOCAL','Local customer','THB','active',1,0,0),
                       ('customer-detail-other-party','company','customer','OTHER','Other local customer','THB','active',1,0,0),
                       ('customer-detail-foreign-party','customer-detail-foreign','customer','FOREIGN','Foreign customer','THB','active',1,0,0);
               INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,currency,order_date,due_date,note,state,subtotal_minor,tax_minor,version,created_by,created_at,updated_at)
                 VALUES('customer-detail-order','company','customer-detail-branch','quote','QT-LOCAL','customer-detail-party','THB','2026-01-01','2026-01-01','','confirmed',100,0,3,'fixture-a',0,0),
                       ('customer-detail-foreign-order','customer-detail-foreign','customer-detail-foreign','quote','QT-FOREIGN','customer-detail-foreign-party','THB','2026-01-01','2026-01-01','','confirmed',100,0,3,'fixture-a',0,0);
               INSERT INTO customer_access_bindings(id,company_id,order_id,customer_id,email,expires_at,status,reason,created_by,approved_by,reviewed_at,version,created_at,updated_at)
                 VALUES('customer-detail-binding','company','customer-detail-order','customer-detail-party','local@example.test',4102444800000,'approved','Local evidence','fixture-a','fixture-b',2,2,1,2),
                       ('customer-detail-mismatched-party','company','customer-detail-order','customer-detail-other-party','other@example.test',4102444800000,'approved','Mismatched party','fixture-a','fixture-b',2,2,1,2),
                       ('customer-detail-foreign-binding','customer-detail-foreign','customer-detail-foreign-order','customer-detail-foreign-party','foreign@example.test',4102444800000,'approved','Foreign evidence','fixture-a','fixture-b',2,2,1,2);
               INSERT INTO customer_access_events(id,binding_id,version,action,actor_id,reason,created_at)
                 VALUES('customer-detail-request','customer-detail-binding',1,'request','fixture-a','Local request',1),
                       ('customer-detail-approve','customer-detail-binding',2,'approve','fixture-b','Local approval',2);
               INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at)
                 VALUES('customer-detail-invite-receipt','customer.portal.invite','fixture-a','synthetic','customer-detail-binding','{}',3),
                       ('customer-detail-foreign-invite-receipt','customer.portal.invite','fixture-a','synthetic','customer-detail-foreign-binding','{}',3);
               INSERT INTO customer_portal_invitations(id,binding_id,holding_slug,generation,email,token_hash,token_expires_at,state,next_attempt_at,created_by,created_at,command_id)
                 VALUES('customer-detail-invitation','customer-detail-binding','acme',1,'local@example.test',repeat('a',64),4102444800000,'queued',3,'fixture-a',3,'customer-detail-invite-receipt'),
                       ('customer-detail-foreign-invitation','customer-detail-foreign-binding','acme',1,'foreign@example.test',repeat('b',64),4102444800000,'queued',3,'fixture-a',3,'customer-detail-foreign-invite-receipt');
               INSERT INTO customer_portal_invitation_events(id,invitation_id,action,actor_id,reason,created_at)
                 VALUES('customer-detail-invite-event','customer-detail-invitation','issued','fixture-a','Local invitation issued',3),
                       ('customer-detail-foreign-invite-event','customer-detail-foreign-invitation','issued','fixture-a','Foreign invitation issued',3);"#,
        )
        .execute(db.raw())
        .await
        .unwrap();

        let mut config = document(&prepared.system).await;
        config["operationsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            prepared.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let send = |holding: &str, id: &str, actor: Option<bool>, revision: Option<&str>, public: bool| {
                let mut request = Request::builder()
                    .uri(format!("/api/v1/holdings/{holding}/customer-access/{id}/detail-history"))
                    .header("host", "acme.example.test");
                if let Some(seller) = actor {
                    let token = if seller { &prepared.maker_token } else { &prepared.reviewer_token };
                    request = request.header("cookie", format!("__Host-erpx-product={}", token.expose()));
                }
                if let Some(revision) = revision {
                    let assignment = if actor == Some(false) { "finance-fixture-b" } else { "finance-fixture-a" };
                    request = request
                        .header("x-erpx-context-company", "company")
                        .header("x-erpx-context-assignment", assignment)
                        .header("x-erpx-context-revision", revision)
                        .header("x-erpx-context-assignment-version", "3");
                }
                if public {
                    request = request.header("x-erpx-api-transport", "public");
                }
                router.clone().oneshot(request.body(Body::empty()).unwrap())
            };
            let read = |id, seller| send("acme", id, Some(seller), Some("7"), false);
            async fn wire(response: axum::response::Response) -> (StatusCode, Value) {
                let status = response.status();
                let bytes = to_bytes(response.into_body(), 32768).await.unwrap();
                (status, serde_json::from_slice(&bytes).unwrap())
            }

            for (holding, actor, revision, public, expected, code) in [
                ("acme", None, Some("7"), false, StatusCode::UNAUTHORIZED, "UNAUTHENTICATED"),
                ("acme", Some(true), None, false, StatusCode::CONFLICT, "WORK_CONTEXT_CHANGED"),
                ("acme", Some(true), Some("6"), false, StatusCode::CONFLICT, "WORK_CONTEXT_CHANGED"),
                ("acme", Some(true), Some("7"), true, StatusCode::NOT_FOUND, "NOT_FOUND"),
                ("northstar", Some(true), Some("7"), false, StatusCode::NOT_FOUND, "NOT_FOUND"),
            ] {
                let (status, body) = wire(
                    send(holding, "customer-detail-binding", actor, revision, public).await.unwrap(),
                ).await;
                assert_eq!(status, expected, "{body}");
                assert_eq!(body["error"]["code"], code, "{body}");
                assert!(body.get("data").is_none());
            }

            let enforced = std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced");
            if enforced && std::env::var("NODE_ENV").as_deref() == Ok("production") {
                let (status, body) = wire(read("customer-detail-binding", true).await.unwrap()).await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
                assert_eq!(body["error"]["code"], "FEATURE_COMING_SOON");
                assert!(body.get("data").is_none());
                return;
            }
            if enforced {
                let (status, body) = wire(read("customer-detail-binding", true).await.unwrap()).await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
                assert_eq!(body["error"]["code"], "PACKAGE_REQUIRED");
            }

            sqlx::raw_sql(
                r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,version,reason,evidence,updated_at)
                     VALUES('company','sales',1,'active',0,1,'Customer detail fixture','synthetic evidence',0),
                           ('company','sales-portal',1,'active',0,1,'Customer detail fixture','synthetic evidence',0);
                   INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                     SELECT 'customer-detail-package-'||package_id,company_id,package_id,'fixture-a','fixture',NULL,
                        jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                          'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                     FROM company_package_grants WHERE company_id='company' AND package_id IN ('sales','sales-portal');"#,
            )
            .execute(db.raw())
            .await
            .unwrap();

            let allowed = read("customer-detail-binding", true).await.unwrap();
            assert_eq!(allowed.headers()["cache-control"], "private, no-store");
            let (status, body) = wire(allowed).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body.as_object().unwrap().len(), 2);
            assert_eq!(body["context"]["assignmentId"], "finance-fixture-a");
            let data = &body["data"];
            assert_eq!(data["binding"]["id"], "customer-detail-binding");
            assert_eq!(data["events"].as_array().unwrap().len(), 2);
            assert_eq!(data["reads"], json!([]));
            assert_eq!(data["invitations"].as_array().unwrap().len(), 1);
            assert_eq!(data["invitations"][0]["id"], "customer-detail-invitation");
            assert_eq!(data["invitationEvents"].as_array().unwrap().len(), 1);
            assert_eq!(data["invitationEvents"][0]["action"], "issued");
            let rendered = data.to_string();
            assert!(!rendered.contains("token_hash"));
            assert!(!rendered.contains("tokenHash"));
            assert!(!rendered.contains("foreign"));

            if enforced {
                assert_eq!(data["purchase"]["newWork"], true);
                assert_eq!(data["purchase"]["settleExisting"], true);
                assert_eq!(data["purchase"]["history"], true);
                assert_eq!(data["purchase"]["revision"].as_str().unwrap().len(), 64);
                let (status, body) = wire(read("customer-detail-mismatched-party", true).await.unwrap()).await;
                assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
                assert_eq!(body["error"]["code"], "CUSTOMER_ACCESS_NOT_FOUND");
            } else if std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT").as_deref() != Ok("shadow") {
                assert!(data.get("purchase").is_none());
            }

            for id in ["customer-detail-foreign-binding", "customer-detail-missing"] {
                let (status, body) = wire(read(id, true).await.unwrap()).await;
                assert_eq!(status, StatusCode::NOT_FOUND, "{id}: {body}");
                assert_eq!(body["error"]["code"], "CUSTOMER_ACCESS_NOT_FOUND");
            }
            let (status, body) = wire(read("customer-detail-binding", false).await.unwrap()).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
            assert_eq!(body["error"]["code"], "CUSTOMER_ACCESS_PERMISSION_REQUIRED");
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn mounted_maintenance_owned_reads_compose_purchase_and_owner_options() {
    use serde_json::{Value, json};

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let db = &prepared.system.holdings[0];
        sqlx::raw_sql(
            r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
                 VALUES('*','maintenance-read-role','Maintenance work role',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
                 VALUES('*','maintenance-read-role',1,'["records.read","records.write","module.maintenance.read"]','[]','["holding"]','fixture-a',0);
               UPDATE assignments SET role='maintenance-read-role',modules_json='["maintenance"]',
                    valid_from=0,valid_until=4102444800000 WHERE id='finance-fixture-a';
               INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
                 VALUES('read-branch','branch','read-branch','Maintenance branch','company','company','read-branch','active'),
                       ('foreign-company','company','foreign-company','Foreign company',NULL,'foreign-company',NULL,'active');
               INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)
                 VALUES('foreign-work-assignment','foreign-worker','maintenance-read-role','["maintenance"]','foreign-company',0,4102444800000,1,'holding');
               INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at)
                 VALUES('read-worker','fixture-a','company','Maintenance worker','TH','fixture-a',0,0),
                       ('foreign-person','foreign-worker','foreign-company','Foreign worker','TH','fixture-a',0,0);
               INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at)
                 VALUES('read-engagement','read-worker','company','employee','salaried','active','2026-01-01','Technician','THB','fixture-a',0,0);
               INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy)
                 VALUES('company','fixture-a','local:fixture-a','read-worker','active','local');
               INSERT INTO operational_assets(id,company_id,branch_id,code,name,category,currency,created_by,created_at,updated_at)
                 VALUES('read-asset','company','read-branch','READ-ASSET','Read asset','equipment','THB','fixture-a',0,0),
                       ('public-create-asset','company','read-branch','CREATE-ASSET','Create asset','equipment','THB','fixture-a',0,0);
               INSERT INTO maintenance_work_orders(id,company_id,branch_id,asset_id,title,priority,status,owner_id,created_by,created_at,updated_at)
                 VALUES('read-work','company','read-branch','read-asset','Read work','normal','in_progress','fixture-a','fixture-a',0,0);
               INSERT INTO maintenance_work_events(id,work_order_id,version,action,actor_id,reason,status,owner_id,created_at)
                 VALUES('read-work-event','read-work',1,'create','fixture-a','Synthetic work opened','in_progress','fixture-a',0);
               INSERT INTO maintenance_preventive_plans(id,company_id,branch_id,asset_id,title,priority,owner_id,interval_days,time_zone,first_due_local,next_due_local,next_due_at,lead_days,created_by,edited_by,created_at,updated_at)
                 VALUES('read-plan','company','read-branch','read-asset','Read plan','normal','fixture-a',1,'Asia/Bangkok','2026-12-07T09:00','2026-12-07T09:00',1796608800000,1,'fixture-a','fixture-a',0,0);
               INSERT INTO maintenance_preventive_events(id,plan_id,version,action,actor_id,reason,snapshot_json,created_at)
                 SELECT 'read-plan-event',id,version,'create','fixture-a','Synthetic plan created',to_jsonb(p),0
                 FROM maintenance_preventive_plans p WHERE id='read-plan';"#,
        )
        .execute(db.raw())
        .await
        .unwrap();

        let mut config = document(&prepared.system).await;
        config["maintenanceCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            prepared.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let request = |method: &str, suffix: &str, owned: bool, public: bool| {
                let mut request = Request::builder()
                    .method(method)
                    .uri(format!("/api/v1/holdings/acme/maintenance{suffix}"))
                    .header("host", "acme.example.test")
                    .header("cookie", format!("__Host-erpx-product={}", prepared.maker_token.expose()))
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", "finance-fixture-a")
                    .header("x-erpx-context-revision", "7")
                    .header("x-erpx-context-assignment-version", "3");
                if owned {
                    request = request.header("x-erpx-maintenance-presentation", "owned");
                }
                if public {
                    request = request.header("x-erpx-api-transport", "public");
                }
                request
            };
            let call = |method, suffix, owned, public| {
                router.clone().oneshot(request(method, suffix, owned, public).body(Body::empty()).unwrap())
            };
            let send = |suffix, owned| call("GET", suffix, owned, false);
            let send_public = |suffix| call("GET", suffix, false, true);
            async fn wire(response: axum::response::Response) -> (StatusCode, Value) {
                let status = response.status();
                let body = serde_json::from_slice(&to_bytes(response.into_body(), 32768).await.unwrap())
                    .unwrap();
                (status, body)
            }

            let mode = std::env::var("ERPX_ASSETS_PACKAGE_ENFORCEMENT").unwrap_or_default();
            let enforced = mode == "enforced";
            if enforced {
                for suffix in ["", "?id=read-work", "/plans", "/plans?id=read-plan"] {
                    let (status, body) = wire(send(suffix, true).await.unwrap()).await;
                    assert_eq!(status, StatusCode::FORBIDDEN, "{suffix}: {body}");
                    assert_eq!(body["error"]["code"], "PACKAGE_REQUIRED");
                    let (status, body) = wire(send_public(suffix).await.unwrap()).await;
                    assert_eq!(status, StatusCode::FORBIDDEN, "public {suffix}: {body}");
                    assert_eq!(body["error"]["code"], "PACKAGE_REQUIRED");
                }
                let (status, body) = wire(send("", false).await.unwrap()).await;
                assert_eq!(status, StatusCode::OK, "{body}");
                assert!(body["data"].get("purchases").is_none());
            } else if mode == "shadow" {
                let (status, body) = wire(send("", true).await.unwrap()).await;
                assert_eq!(status, StatusCode::OK, "{body}");
                let controls = body["data"]["purchases"].as_object().unwrap();
                assert_eq!(controls.len(), 6);
                for control in controls.values() {
                    for purpose in ["newWork", "settleExisting", "history"] {
                        assert_eq!(control[purpose], true);
                    }
                    assert_eq!(control["revision"].as_str().unwrap().len(), 64);
                }
                let (status, body) = wire(send("/plans", true).await.unwrap()).await;
                assert_eq!(status, StatusCode::OK, "{body}");
                assert_eq!(body["data"][0]["id"], "read-plan");
            } else {
                let (status, body) = wire(send("", true).await.unwrap()).await;
                assert_eq!(status, StatusCode::OK, "{body}");
                assert!(body["data"].get("purchases").is_none());
            }

            let grant = |package: &'static str| async move {
                let mut tx = db.raw().begin().await.unwrap();
                sqlx::query(
                    "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,version,reason,evidence,updated_at)
                     VALUES('company',$1,1,'active',0,1,'Maintenance read fixture','synthetic evidence',0)",
                )
                .bind(package)
                .execute(&mut *tx)
                .await
                .unwrap();
                sqlx::query(
                    "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                     SELECT 'maintenance-read-grant-'||package_id,company_id,package_id,'fixture-a','fixture',NULL,
                       jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                         'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                     FROM company_package_grants WHERE company_id='company' AND package_id=$1",
                )
                .bind(package)
                .execute(&mut *tx)
                .await
                .unwrap();
                tx.commit().await.unwrap();
            };
            grant("assets").await;
            if enforced {
                let (status, body) = wire(send("/plans", true).await.unwrap()).await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
                assert_eq!(body["error"]["code"], "PACKAGE_REQUIRED");
            }
            grant("assets-preventive").await;

            let mut active_revision = String::new();
            for suffix in ["", "?id=read-work", "/plans", "/plans?id=read-plan"] {
                let response = send(suffix, true).await.unwrap();
                assert_eq!(response.headers()["cache-control"], "private, no-store");
                let (status, body) = wire(response).await;
                assert_eq!(status, StatusCode::OK, "{suffix}: {body}");
                assert_eq!(body["context"]["assignmentId"], "finance-fixture-a");
                let data = &body["data"];
                let public = send_public(suffix).await.unwrap();
                assert_eq!(public.headers()["cache-control"], "private, no-store");
                let (public_status, public_body) = wire(public).await;
                assert_eq!(public_status, StatusCode::OK, "{suffix}: {public_body}");
                assert_eq!(public_body, json!({"data": data}), "{suffix}");
                let head = call("HEAD", suffix, false, true).await.unwrap();
                assert_eq!(head.status(), StatusCode::OK, "{suffix}");
                assert_eq!(head.headers()["cache-control"], "private, no-store");
                assert!(to_bytes(head.into_body(), 32768).await.unwrap().is_empty());
                match suffix {
                    "" => assert_eq!(data["items"][0]["id"], "read-work"),
                    "?id=read-work" => assert_eq!(data["work"]["id"], "read-work"),
                    "/plans" => {
                        assert_eq!(data[0]["id"], "read-plan");
                        continue;
                    }
                    "/plans?id=read-plan" => assert_eq!(data["plan"]["id"], "read-plan"),
                    _ => unreachable!(),
                }
                assert_eq!(data["people"], json!([{"id":"fixture-a","name":"Maintenance worker"}]));
                if enforced {
                    let purchase = &data["purchases"]["assets.maintenance"];
                    assert_eq!(purchase["newWork"], true);
                    assert_eq!(purchase["settleExisting"], true);
                    assert_eq!(purchase["history"], true);
                    active_revision = purchase["revision"].as_str().unwrap().to_owned();
                    assert_eq!(active_revision.len(), 64);
                    assert_eq!(data["purchases"].as_object().unwrap().len(), 6);
                } else if mode != "shadow" {
                    assert!(data.get("purchases").is_none());
                }
            }

            for suffix in ["?id=missing", "/plans?id=missing"] {
                let (status, body) = wire(send_public(suffix).await.unwrap()).await;
                assert_eq!(status, StatusCode::NOT_FOUND, "{suffix}: {body}");
                assert_eq!(body["error"]["code"], "NOT_FOUND");
            }

            let create = || {
                router.clone().oneshot(
                    request("POST", "", false, true)
                        .header("origin", "https://acme.example.test")
                        .header("content-type", "application/json")
                        .header("idempotency-key", "public-maintenance-root-create")
                        .body(Body::from(r#"{"assetId":"public-create-asset","assetVersion":1,"title":"Public Maintenance create","priority":"normal","ownerId":"fixture-a","reason":"Signed Maintenance replay fixture"}"#))
                        .unwrap(),
                )
            };
            let created = create().await.unwrap();
            assert_eq!(created.headers()["cache-control"], "private, no-store");
            let expected = json!({
                "data": {"id":"maintenance-public-maintenance-root-create","version":1,"status":"open"}
            });
            assert_eq!(wire(created).await, (StatusCode::OK, expected.clone()));
            assert_eq!(wire(create().await.unwrap()).await, (StatusCode::OK, expected));
            let rows: (i64, i64) = sqlx::query_as(
                "SELECT
                    (SELECT count(*) FROM maintenance_work_orders WHERE asset_id='public-create-asset'),
                    (SELECT count(*) FROM command_receipts WHERE command_id='public-maintenance-root-create')",
            )
            .fetch_one(db.raw())
            .await
            .unwrap();
            assert_eq!(rows, (1, 1));

            if enforced {
                sqlx::raw_sql(
                    r#"UPDATE company_package_grants SET state='draining',version=2
                         WHERE company_id='company' AND package_id='assets';
                       INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                         SELECT 'maintenance-read-draining',company_id,package_id,'fixture-a','fixture',
                           (SELECT after_json FROM company_package_grant_events WHERE id='maintenance-read-grant-assets'),
                           jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                             'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                         FROM company_package_grants WHERE company_id='company' AND package_id='assets';"#,
                )
                .execute(db.raw())
                .await
                .unwrap();
                let (status, body) = wire(send("", true).await.unwrap()).await;
                assert_eq!(status, StatusCode::OK, "{body}");
                let purchase = &body["data"]["purchases"]["assets.maintenance"];
                assert_eq!(purchase["newWork"], false);
                assert_eq!(purchase["settleExisting"], true);
                assert_eq!(purchase["history"], true);
                let revision = purchase["revision"].as_str().unwrap();
                assert_eq!(revision.len(), 64);
                assert_ne!(revision, active_revision);
            }
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn mounted_public_maintenance_plan_post_preserves_envelope_and_replay() {
    use serde_json::{Value, json};

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let db = &prepared.system.holdings[0];
        sqlx::raw_sql(
            r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
                 VALUES('company','plan-post-writer','Maintenance plan writer',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
                 VALUES('company','plan-post-writer',1,'["records.read","records.write","module.maintenance.read"]','[]','["holding"]','fixture-a',0);
               UPDATE assignments SET role='plan-post-writer',modules_json='["maintenance"]'
                 WHERE id='finance-fixture-a';
               INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
                 VALUES('plan-branch','branch','plan-branch','Maintenance branch','company','company','plan-branch','active');
               INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,created_by,created_at,updated_at)
                 VALUES('plan-worker','fixture-a','company','Plan worker','TH','fixture-a',0,0);
               INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at)
                 VALUES('plan-engagement','plan-worker','company','employee','salaried','active','2026-01-01','Technician','THB','fixture-a',0,0);
               INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy)
                 VALUES('company','fixture-a','local:fixture-a','plan-worker','active','local');
               INSERT INTO operational_assets(id,company_id,branch_id,code,name,category,currency,created_by,created_at,updated_at)
                 VALUES('plan-asset','company','plan-branch','PLAN-ASSET','Scheduled asset','equipment','THB','fixture-a',0,0);"#,
        )
        .execute(db.raw())
        .await
        .unwrap();

        let mut config = document(&prepared.system).await;
        config["maintenanceCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            prepared.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let create_body = json!({
                "assetId":"plan-asset","assetVersion":1,
                "title":"Daily safety inspection","priority":"normal",
                "ownerId":"fixture-a","intervalDays":1,"firstDueAt":1_798_000_000_000_i64,
                "timeZone":"Asia/Bangkok","leadDays":0,
                "reason":"Recurring preventive safety inspection"
            }).to_string();
            let send_body = |key: Option<&str>,
                             origin: &str,
                             revision: &str,
                             signed: bool,
                             public: bool,
                             body: &str| {
                let mut request = Request::builder()
                    .method("POST")
                    .uri("/api/v1/holdings/acme/maintenance/plans")
                    .header("host", "acme.example.test")
                    .header("origin", origin)
                    .header("content-type", "application/json")
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", "finance-fixture-a")
                    .header("x-erpx-context-revision", revision)
                    .header("x-erpx-context-assignment-version", "3");
                if let Some(key) = key {
                    request = request.header("idempotency-key", key);
                }
                if public {
                    request = request.header("x-erpx-api-transport", "public");
                }
                if signed {
                    request = request.header(
                        "cookie",
                        format!("__Host-erpx-product={}", prepared.maker_token.expose()),
                    );
                }
                router.clone().oneshot(request.body(Body::from(body.to_owned())).unwrap())
            };
            let send = |key, revision, signed, public| {
                send_body(Some(key), "https://acme.example.test", revision, signed, public, &create_body)
            };
            async fn wire(response: axum::response::Response) -> (StatusCode, Value) {
                let status = response.status();
                let body =
                    serde_json::from_slice(&to_bytes(response.into_body(), 32768).await.unwrap())
                        .unwrap();
                (status, body)
            }

            for (public, payload, expected_status, code) in [
                (true, "[]", StatusCode::UNPROCESSABLE_ENTITY, "PLAN_INPUT_INVALID"),
                (true, "{", StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR"),
                (false, "{", StatusCode::UNPROCESSABLE_ENTITY, "PLAN_INPUT_INVALID"),
            ] {
                let (status, body) = wire(
                    send_body(
                        Some("plan-post-invalid-json"), "https://acme.example.test",
                        "7", true, public, payload,
                    ).await.unwrap(),
                ).await;
                assert_eq!(status, expected_status, "{body}");
                assert_eq!(body["error"]["code"], code);
            }

            for (key, origin, expected_status, code) in [
                (Some("tiny"), "https://acme.example.test", StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR"),
                (None, "https://acme.example.test", StatusCode::UNPROCESSABLE_ENTITY, "COMMAND_KEY_REQUIRED"),
                (Some("plan-post-empty-origin"), "", StatusCode::INTERNAL_SERVER_ERROR, "INTERNAL_ERROR"),
            ] {
                let (status, body) = wire(
                    send_body(key, origin, "7", true, true, &create_body).await.unwrap(),
                ).await;
                assert_eq!(status, expected_status, "{body}");
                assert_eq!(body["error"]["code"], code);
            }

            let (status, body) = wire(send("public-plan-unsigned", "7", false, false).await.unwrap()).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
            assert_eq!(body["error"]["code"], "UNAUTHENTICATED");
            let (status, body) =
                wire(send("private-plan-without-purchase", "7", true, false).await.unwrap()).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
            assert_eq!(body["error"]["code"], "PACKAGE_REQUIRED");
            let (status, body) =
                wire(send("public-plan-without-purchase", "7", true, true).await.unwrap()).await;
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
            assert_eq!(body["error"]["code"], "INTERNAL_ERROR");

            sqlx::raw_sql(
                r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,version,reason,evidence,updated_at)
                     VALUES('company','assets',1,'active',0,1,'Maintenance purchase fixture','synthetic evidence',0);
                   INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                     SELECT 'plan-post-grant','company','assets','fixture-a','fixture',NULL,
                       jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                         'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                     FROM company_package_grants WHERE company_id='company' AND package_id='assets';"#,
            )
            .execute(db.raw())
            .await
            .unwrap();

            let (status, body) = wire(send("public-plan-stale", "6", true, false).await.unwrap()).await;
            assert_eq!(status, StatusCode::CONFLICT, "{body}");
            assert_eq!(body["error"]["code"], "WORK_CONTEXT_CHANGED");
            let created = send("public-plan-registration", "7", true, true).await.unwrap();
            assert_eq!(created.headers()["cache-control"], "private, no-store");
            let expected = json!({
                "data":{"id":"maintenance-plan-public-plan-registration","status":"draft","version":1}
            });
            assert_eq!(wire(created).await, (StatusCode::OK, expected.clone()));
            let replay = send("public-plan-registration", "7", true, true).await.unwrap();
            assert_eq!(wire(replay).await, (StatusCode::OK, expected));

            let rows: (i64, i64, i64) = sqlx::query_as(
                "SELECT
                    (SELECT count(*) FROM maintenance_preventive_plans WHERE company_id='company'),
                    (SELECT count(*) FROM command_receipts WHERE record_id LIKE 'maintenance-plan-public-plan-%'),
                    (SELECT count(*) FROM outbox_events WHERE command_id='public-plan-registration')",
            )
            .fetch_one(db.raw())
            .await
            .unwrap();
            assert_eq!(rows, (1, 1, 1));
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn mounted_public_assets_post_enforces_purchase_and_replays_once() {
    use serde_json::{Value, json};

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let db = &prepared.system.holdings[0];
        sqlx::raw_sql(
            r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
                 VALUES('company','asset-post-writer','Asset POST writer',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
                 VALUES('company','asset-post-writer',1,'["records.read","records.write","module.assets.read"]','[]','["holding"]','fixture-a',0);
               UPDATE assignments SET role='asset-post-writer',modules_json='["assets"]'
                 WHERE id='finance-fixture-a';
               INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
                 VALUES('asset-post-branch','branch','asset-post-branch','Asset branch','company','company','asset-post-branch','active');"#,
        )
        .execute(db.raw())
        .await
        .unwrap();

        let mut config = document(&prepared.system).await;
        config["assetsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            prepared.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let send = |key: &str, revision: &str, code: &str| {
                router.clone().oneshot(
                    Request::builder()
                        .method("POST")
                        .uri("/api/v1/holdings/acme/assets")
                        .header("host", "acme.example.test")
                        .header("origin", "https://acme.example.test")
                        .header("content-type", "application/json")
                        .header("cookie", format!("__Host-erpx-product={}", prepared.maker_token.expose()))
                        .header("idempotency-key", key)
                        .header("x-erpx-api-transport", "public")
                        .header("x-erpx-context-company", "company")
                        .header("x-erpx-context-assignment", "finance-fixture-a")
                        .header("x-erpx-context-revision", revision)
                        .header("x-erpx-context-assignment-version", "3")
                        .body(Body::from(json!({
                            "branchId":"asset-post-branch", "code":code, "name":"Signed Asset",
                            "category":"equipment", "currency":"USD", "costMinor":0,
                            "acquiredDate":"2026-01-01"
                        }).to_string()))
                        .unwrap(),
                )
            };
            async fn wire(response: axum::response::Response) -> (StatusCode, Value) {
                let status = response.status();
                let body = serde_json::from_slice(&to_bytes(response.into_body(), 32768).await.unwrap())
                    .unwrap();
                (status, body)
            }

            let enforced = std::env::var("ERPX_ASSETS_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced");
            if enforced {
                let (status, body) = wire(send("asset-post-without-purchase", "7", "NO-GRANT").await.unwrap()).await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
                assert_eq!(body["error"]["code"], "PACKAGE_REQUIRED");
            }

            sqlx::raw_sql(
                r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,version,reason,evidence,updated_at)
                     VALUES('company','assets',1,'active',0,1,'Asset purchase fixture','synthetic evidence',0);
                   INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                     SELECT 'asset-post-grant-active','company','assets','fixture-a','fixture',NULL,
                       jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                         'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                     FROM company_package_grants WHERE company_id='company' AND package_id='assets';"#,
            )
            .execute(db.raw())
            .await
            .unwrap();

            let (status, body) = wire(send("asset-post-stale-assignment", "6", "STALE").await.unwrap()).await;
            assert_eq!(status, StatusCode::CONFLICT, "{body}");
            assert_eq!(body["error"]["code"], "WORK_CONTEXT_CHANGED");

            let created = send("asset-post-registration", "7", "REGISTERED").await.unwrap();
            assert_eq!(created.headers()["cache-control"], "private, no-store");
            let (status, body) = wire(created).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body, json!({"data":{"id":"asset-asset-post-registration","version":1}}));

            sqlx::raw_sql(
                r#"UPDATE company_package_grants SET state='draining',version=2
                     WHERE company_id='company' AND package_id='assets';
                   INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                     SELECT 'asset-post-grant-draining','company','assets','fixture-a','fixture',
                       (SELECT after_json FROM company_package_grant_events WHERE id='asset-post-grant-active'),
                       jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                         'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                     FROM company_package_grants WHERE company_id='company' AND package_id='assets';"#,
            )
            .execute(db.raw())
            .await
            .unwrap();

            let replay = wire(send("asset-post-registration", "7", "REGISTERED").await.unwrap()).await;
            assert_eq!(replay, (StatusCode::OK, body));
            if enforced {
                let (status, body) = wire(send("asset-post-during-drain", "7", "DRAINING").await.unwrap()).await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
                assert_eq!(body["error"]["code"], "PACKAGE_DRAINING");
            }
            let rows: (i64, i64, i64) = sqlx::query_as(
                "SELECT
                    (SELECT count(*) FROM operational_assets WHERE company_id='company'),
                    (SELECT count(*) FROM command_receipts WHERE operation='asset.create'),
                    (SELECT count(*) FROM outbox_events WHERE command_id='asset-post-registration')"
            )
            .fetch_one(db.raw())
            .await
            .unwrap();
            assert_eq!(rows, (1, 1, 1));
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn mounted_finance_project_cost_sources_alias_preserves_authority_and_data() {
    use serde_json::{Value, json};

    account::with_system(|system| async move {
        let p = finance_facts::setup(system).await;
        let db = &p.system.holdings[0];
        sqlx::raw_sql(
            r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
                 VALUES('company','project-cost-reader','Project cost reader',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
                 VALUES('company','project-cost-reader',1,'["finance.read","module.finance.read","records.read","module.projects.read"]','[]','["holding"]','fixture-a',0);
               UPDATE assignments SET role='project-cost-reader',modules_json='["finance","projects"]'
                 WHERE id='finance-fixture-a';
               INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)
                 VALUES('project-cost-person','fixture-a','company','Fixture owner','TH','active','fixture-a',0,0);
               INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,updated_at,created_at)
                 VALUES('project-cost-engagement','project-cost-person','company','employee','salaried','active','2020-01-01','Project owner','THB','fixture-a',0,0);
               INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,version,reason,evidence,updated_at)
                 VALUES('company','projects',1,'active',0,1,'Projects fixture','synthetic evidence',0),
                       ('company','projects-costs',1,'active',0,1,'Project Costs fixture','synthetic evidence',0);
               INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                 SELECT 'project-cost-fixture-'||package_id,company_id,package_id,'fixture-a','fixture',NULL,
                   jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                     'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                 FROM company_package_grants WHERE company_id='company' AND package_id IN ('projects','projects-costs');
               INSERT INTO staff_projects(id,company_id,title,description,owner_user_id,version,created_at,updated_at,lifecycle_status)
                 VALUES('cost-source-project','company','Project','Fixture project','fixture-a',3,0,0,'active'),
                       ('cost-source-foreign','foreign','Foreign project','Fixture project','fixture-a',3,0,0,'active');
               INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,created_at,updated_at)
                 VALUES('project-cost-expense','company','chart','5290','Project expense','expense',0,0);
               INSERT INTO finance_journals(id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,memo,status,version,created_by,posted_by,posted_at,created_at,updated_at)
                 VALUES('project-cost-journal','company','chart','period','PROJECT-COST-1','2026-01-02','THB','manual','Project expense','draft',1,'fixture-a','fixture-b',0,0,0);
               INSERT INTO finance_journal_lines(id,journal_id,account_id,description,debit_minor,credit_minor,base_debit_minor,base_credit_minor,dimension_json,ordinal)
                 VALUES('project-cost-debit','project-cost-journal','project-cost-expense','Project expense',12345,0,12345,0,'{}',1),
                       ('project-cost-credit','project-cost-journal','cash','Project expense',0,12345,0,12345,'{}',2);
               UPDATE finance_journals SET status='posted' WHERE id='project-cost-journal';"#,
        ).execute(db.raw()).await.unwrap();

        let mut config = document(&p.system).await;
        config["operationsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            p.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let request = |path: &str, public: bool, signed: bool, revision: &str| {
                let mut request = Request::builder().uri(path)
                    .header("host", "acme.example.test")
                    .header("origin", "https://acme.example.test")
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", "finance-fixture-a")
                    .header("x-erpx-context-revision", revision)
                    .header("x-erpx-context-assignment-version", "3");
                if public {
                    request = request.header("x-erpx-api-transport", "public");
                }
                if signed {
                    request = request.header(
                        "cookie",
                        format!("__Host-erpx-product={}; erpx_company_h001=company", p.maker_token.expose()),
                    );
                }
                request.body(Body::empty()).unwrap()
            };
            let invoke = |request: Request<Body>| {
                let router = router.clone();
                async move {
                    let response = router.oneshot(request).await.unwrap();
                    let status = response.status();
                    let bytes = to_bytes(response.into_body(), 131072).await.unwrap();
                    (status, serde_json::from_slice::<Value>(&bytes).unwrap())
                }
            };
            const ALIAS: &str = "/api/v1/holdings/acme/finance/project-cost-sources/browser-ingress";
            const NATIVE: &str = "/api/v1/holdings/acme/projects/cost-source-project/cost-sources";
            let alias = format!("{ALIAS}?projectId=cost-source-project&projectId=cost-source-foreign");
            let (status, native) = invoke(request(NATIVE, false, true, "7")).await;
            assert_eq!(status, StatusCode::OK, "{native}");
            let (status, public) = invoke(request(&alias, true, true, "7")).await;
            assert_eq!(status, StatusCode::OK, "{public}");
            assert_eq!(public, json!({"data":native["data"]}));
            assert_eq!(public["data"].as_array().unwrap().len(), 1);
            assert_eq!(public["data"][0]["source_line_id"], "project-cost-debit");
            assert_eq!(public["data"][0]["debit"], "123.45");
            assert_eq!(public["data"][0]["remaining"], "123.45");

            let (status, missing) = invoke(request(ALIAS, true, true, "7")).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{missing}");
            assert_eq!(missing["error"]["code"], "PROJECT_ID_REQUIRED");
            let (status, anonymous) = invoke(request(ALIAS, true, false, "7")).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{anonymous}");
            let (status, stale) = invoke(request(&alias, true, true, "6")).await;
            assert_eq!(status, StatusCode::CONFLICT, "{stale}");
            assert_eq!(stale["error"]["code"], "WORK_CONTEXT_CHANGED");
            let foreign = format!("{ALIAS}?projectId=cost-source-foreign");
            let (status, hidden) = invoke(request(&foreign, true, true, "7")).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{hidden}");
            assert!(hidden.get("data").is_none());

            sqlx::raw_sql(
                r#"INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status)
                   VALUES('project-branch-a','branch','project-branch-a','Project branch','company','company','active'),
                         ('project-branch-b','branch','project-branch-b','Other branch','company','company','active');
                   UPDATE staff_projects SET branch_id='project-branch-a' WHERE id='cost-source-project';
                   UPDATE assignments SET role='project-cost-reader',modules_json='["finance","projects"]'
                     WHERE id='finance-fixture-b';
                   INSERT INTO staff_project_members(project_id,user_id,added_by,created_at)
                   VALUES('cost-source-project','fixture-b','fixture-a',0);
                   INSERT INTO staff_project_work_logs(id,company_id,project_id,user_id,work_date,minutes,state,created_at,updated_at)
                   VALUES('actual-owner-log','company','cost-source-project','fixture-a','2026-01-01',30,'submitted',0,0),
                         ('actual-member-log','company','cost-source-project','fixture-b','2026-01-02',40,'submitted',0,0);
                   INSERT INTO staff_project_cost_allocations(id,company_id,project_id,journal_line_id,amount_minor,state,created_by,created_at,updated_at)
                   VALUES('actual-cost','company','cost-source-project','project-cost-debit',12345,'draft','fixture-a',0,0);"#,
            ).execute(db.raw()).await.unwrap();

            const WORK: &str = "/api/v1/holdings/acme/projects/cost-source-project/work-logs";
            const COST: &str = "/api/v1/holdings/acme/projects/cost-source-project/cost-allocations";
            let member = |path, branch: Option<&'static str>| {
                let mut result = request(path, false, true, "7");
                result.headers_mut().insert("x-erpx-context-assignment", "finance-fixture-b".parse().unwrap());
                result.headers_mut().insert(
                    "cookie",
                    format!("__Host-erpx-product={}", p.reviewer_token.expose()).parse().unwrap(),
                );
                if let Some(branch) = branch {
                    result.headers_mut().insert("x-erpx-workspace-branch", branch.parse().unwrap());
                }
                result
            };

            let (status, owner_logs) = invoke(request(WORK, false, true, "7")).await;
            assert_eq!(status, StatusCode::OK, "{owner_logs}");
            let rows = owner_logs["data"].as_array().unwrap();
            assert_eq!(rows.len(), 2, "{owner_logs}");
            assert_eq!(rows[0]["id"], "actual-member-log");
            assert_eq!(rows[0]["is_actor"], false);
            assert_eq!(rows[0]["can_review"], true);
            assert_eq!(rows[1]["id"], "actual-owner-log");
            assert_eq!(rows[1]["is_actor"], true);
            assert_eq!(rows[1]["can_review"], false);
            let (status, member_logs) = invoke(member(WORK, Some("project-branch-b"))).await;
            assert_eq!(status, StatusCode::OK, "{member_logs}");
            let rows = member_logs["data"].as_array().unwrap();
            assert_eq!(rows.len(), 1, "{member_logs}");
            assert_eq!(rows[0]["id"], "actual-member-log");
            assert_eq!(rows[0]["is_actor"], true);
            assert_eq!(rows[0]["can_review"], false);

            let (status, owner_costs) = invoke(request(COST, false, true, "7")).await;
            assert_eq!(status, StatusCode::OK, "{owner_costs}");
            let (status, member_costs) = invoke(member(COST, None)).await;
            assert_eq!(status, StatusCode::OK, "{member_costs}");
            for costs in [&owner_costs, &member_costs] {
                let row = &costs["data"][0];
                assert_eq!(row["amount"], "123.45");
                assert_eq!(row["amount_minor"], "12345");
                assert_eq!(row["journal_id"], "project-cost-journal");
                assert_eq!(row["journal_status"], "posted");
            }
            assert_eq!(owner_costs["data"][0]["is_creator"], true);
            assert_eq!(owner_costs["data"][0]["can_review"], false);
            assert_eq!(member_costs["data"][0]["is_creator"], false);
            assert_eq!(member_costs["data"][0]["can_review"], true);
            let (status, outside) = invoke(member(COST, Some("project-branch-b"))).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{outside}");
            assert_eq!(outside["error"]["code"], "PROJECT_NOT_FOUND");
            for path in [WORK, COST] {
                let (status, stale) = invoke(request(path, false, true, "6")).await;
                assert_eq!(status, StatusCode::CONFLICT, "{stale}");
                let (status, anonymous) = invoke(request(path, false, false, "7")).await;
                assert_eq!(status, StatusCode::UNAUTHORIZED, "{anonymous}");
            }
            sqlx::query("DELETE FROM staff_project_members WHERE user_id='fixture-b' AND project_id='cost-source-project'")
                .execute(db.raw()).await.unwrap();
            let (status, outsider) = invoke(member(WORK, None)).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{outsider}");
            assert_eq!(outsider["error"]["code"], "PROJECT_NOT_FOUND");
        }).await;
    }).await;
}

#[tokio::test]
async fn mounted_shared_files_bind_applies_project_and_replays_once() {
    use serde_json::{Value, json};

    account::with_system(|system| async move {
        let p = finance_facts::setup_without_finance_references(system).await;
        let db = &p.system.holdings[0];
        sqlx::raw_sql(
            r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
                 VALUES('company','project-bind-writer','Project bind writer',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
                 VALUES('company','project-bind-writer',1,'["records.read","records.write","module.projects.read"]','[]','["holding"]','fixture-a',0);
               UPDATE assignments SET role='project-bind-writer',modules_json='["projects"]'
                 WHERE id IN ('finance-fixture-a','finance-fixture-b');
               INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)
                 VALUES('project-bind-person','fixture-a','company','Fixture owner','TH','active','fixture-a',0,0);
               INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at)
                 VALUES('project-bind-engagement','project-bind-person','company','employee','salaried','active','2020-01-01','Project owner','THB','fixture-a',0,0);
               INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,version,reason,evidence,updated_at)
                 VALUES('company','projects',1,'active',0,1,'Project purchase fixture','synthetic evidence',0);
               INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                 SELECT 'project-bind-grant','company','projects','fixture-a','fixture',NULL,
                   jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                     'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                 FROM company_package_grants WHERE company_id='company' AND package_id='projects';
               INSERT INTO staff_projects(id,company_id,title,description,owner_user_id,version,created_at,updated_at,lifecycle_status)
                 VALUES('shared-project','company','Project','Project','fixture-a',3,0,0,'active');
               INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at)
                 VALUES('project-upload','project','shared-project','project_document','plan.pdf','application/pdf',10,'project-staging','ready','fixture-a',4102444800000,0,0);
               INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at)
                 VALUES('project-source','project-upload','project','shared-project','project_document','project-object',1,'plan.pdf','application/pdf',10,repeat('a',64),'fixture-a',0,'company','application/pdf','available',1,1);
               INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at)
                 VALUES('project-set','company','project','shared-project','record','project_document',3,1,'internal','[]',0,50,'draft','fixture-a',0,0);
               INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at)
                 VALUES('project-link','project-set','project-source','draft','fixture-a',0,4102444800000);"#,
        )
        .execute(db.raw())
        .await
        .unwrap();

        let mut config = document(&p.system).await;
        config["operationsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            p.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let send = |precondition: Option<&str>| {
                let mut request = Request::builder()
                    .method("POST")
                    .uri("/api/v1/holdings/acme/attachment-sets/project-set/shared-bind")
                    .header("host", "acme.example.test")
                    .header("origin", "https://acme.example.test")
                    .header("content-type", "application/json")
                    .header("cookie", format!("__Host-erpx-product={}", p.maker_token.expose()))
                    .header("idempotency-key", "project-bind-fixture")
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", "finance-fixture-a")
                    .header("x-erpx-context-revision", "7")
                    .header("x-erpx-context-assignment-version", "3");
                if let Some(value) = precondition {
                    request = request.header("x-erpx-legacy-bind-precondition", value);
                }
                router.clone().oneshot(
                    request
                        .body(Body::from(r#"{"expectedTargetVersion":3}"#))
                        .unwrap(),
                )
            };
            for (precondition, expected_status, code) in [
                ("context", StatusCode::CONFLICT, "WORK_CONTEXT_CHANGED"),
                ("origin", StatusCode::SERVICE_UNAVAILABLE, "NATIVE_PROJECTS_UNAVAILABLE"),
            ] {
                let response = send(Some(precondition)).await.unwrap();
                let status = response.status();
                let body: Value = serde_json::from_slice(
                    &to_bytes(response.into_body(), 32768).await.unwrap(),
                )
                .unwrap();
                assert_eq!(status, expected_status, "{body}");
                assert_eq!(body["error"]["code"], code);
            }
            for _ in 0..2 {
                let response = send(None).await.unwrap();
                let status = response.status();
                let body: Value = serde_json::from_slice(
                    &to_bytes(response.into_body(), 32768).await.unwrap(),
                )
                .unwrap();
                assert_eq!(status, StatusCode::OK, "{body}");
                assert_eq!(
                    body["data"],
                    json!({"kind":"applied","result":{
                        "setId":"project-set","version":4,"manifest":[{
                            "linkId":"project-link","sourceId":"project-source",
                            "purposeKey":"project_document","checksumSha256":"a".repeat(64),
                            "mediaType":"application/pdf","bytes":10
                        }]
                    }})
                );
            }
            let version: i64 =
                sqlx::query_scalar("SELECT version FROM staff_projects WHERE id='shared-project'")
                    .fetch_one(db.raw()).await.unwrap();
            let receipts: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM command_receipts WHERE command_id='project-bind-fixture' AND operation='project.attachment.bind'",
            )
            .fetch_one(db.raw()).await.unwrap();
            assert_eq!((version, receipts), (4, 1));

            let project_read = |path: &str, token: &str, assignment: &str| {
                router.clone().oneshot(
                    Request::builder()
                        .uri(format!("/api/v1/holdings/acme/project-attachments/{path}"))
                        .header("host", "acme.example.test")
                        .header("cookie", format!("__Host-erpx-product={token}"))
                        .header("x-erpx-context-company", "company")
                        .header("x-erpx-context-assignment", assignment)
                        .header("x-erpx-context-revision", "7")
                        .header("x-erpx-context-assignment-version", "3")
                        .body(Body::empty())
                        .unwrap(),
                )
            };
            let links_path = "sets/project-set/links";
            let response = project_read(links_path, p.maker_token.expose(), "finance-fixture-a")
                .await.unwrap();
            assert_eq!(response.headers()["cache-control"], "private, no-store");
            let status = response.status();
            let body: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), 32768).await.unwrap()).unwrap();
            assert_eq!(status, StatusCode::OK, "{body}");
            let list = body["data"].as_array().unwrap();
            assert_eq!(list.len(), 1);
            assert_eq!(list[0]["id"], "project-link");
            assert_eq!(list[0]["sourceId"], "project-source");
            assert_eq!(list[0]["linkState"], "bound");
            assert_eq!(body["context"]["assignmentId"], "finance-fixture-a");

            // A missing Project link stays hidden even when the native byte
            // store is unavailable. A real link still fails closed.
            for (link, expected_status, code) in [
                ("missing", StatusCode::NOT_FOUND, "ATTACHMENT_LINK_NOT_FOUND"),
                ("project-link", StatusCode::SERVICE_UNAVAILABLE, "PROJECTS_UNAVAILABLE"),
            ] {
                let path = format!("links/{link}/content?variant=original");
                let response = project_read(&path, p.maker_token.expose(), "finance-fixture-a")
                    .await.unwrap();
                let status = response.status();
                let body: Value =
                    serde_json::from_slice(&to_bytes(response.into_body(), 32768).await.unwrap()).unwrap();
                assert_eq!(status, expected_status, "{link}: {body}");
                assert_eq!(body["error"]["code"], code);
            }

            sqlx::query("UPDATE hr_engagements SET status='suspended' WHERE id='project-bind-engagement'")
                .execute(db.raw())
                .await
                .unwrap();
            for (token, assignment) in [
                (p.maker_token.expose(), "finance-fixture-a"),
                (p.reviewer_token.expose(), "finance-fixture-b"),
            ] {
                for path in [links_path, "links/project-link/content?variant=original"] {
                    let response = project_read(path, token, assignment).await.unwrap();
                    let status = response.status();
                    let body: Value = serde_json::from_slice(
                        &to_bytes(response.into_body(), 32768).await.unwrap(),
                    )
                    .unwrap();
                    assert_eq!(status, StatusCode::CONFLICT, "{assignment}/{path}: {body}");
                    assert_eq!(body["error"]["code"], "STAFF_LINK_REQUIRED");
                    assert!(body.get("data").is_none());
                }
            }
        })
        .await;
    })
    .await;
}

#[cfg(feature = "existing-business")]
#[tokio::test]
async fn support_ticket_attachment_witness_tracks_scoped_order_customer_and_asset() {
    use erpx_platform_composition::support_ticket_attachment_sources::{
        lock_support_ticket_attachment_company_grants, lock_support_ticket_attachment_sources,
        read_support_ticket_attachment_sources,
    };
    use erpx_platform_shared_server::public::{CompanyId, RecordId};
    use sqlx::{AssertSqlSafe, Connection};

    account::with_system(|system| async move {
        let db = system.holdings[0].raw();
        let company = CompanyId::new("company").unwrap();
        let foreign = CompanyId::new("foreign").unwrap();
        let sales = RecordId::new("ticket-witness-sales").unwrap();
        let asset = RecordId::new("ticket-witness-asset").unwrap();
        let foreign_asset = RecordId::new("ticket-witness-foreign-asset").unwrap();
        let mut connection = db.acquire().await.unwrap();
        let mut tx = connection.begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx).await.unwrap();
        lock_support_ticket_attachment_sources(&mut tx, false).await.unwrap();
        lock_support_ticket_attachment_company_grants(&mut tx, &company).await.unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO finance_parties(id,company_id,kind,code,name,currency,status,created_at,updated_at)
                 VALUES('ticket-witness-customer','company','customer','TICKET-C','Synthetic customer','THB','blocked',0,0),
                       ('ticket-witness-unrelated','company','customer','TICKET-U','Unrelated customer','THB','active',0,0);
               INSERT INTO commerce_orders(id,company_id,kind,number,party_id,currency,order_date,
                 due_date,subtotal_minor,tax_minor,state,created_by,created_at,updated_at)
                 VALUES('ticket-witness-order','company','sales','TICKET-SO','ticket-witness-customer','THB',
                   '2026-01-02','2026-01-09',100,0,'confirmed','fixture-a',0,0);
               INSERT INTO operational_assets(id,company_id,branch_id,code,name,category,currency,created_by,created_at,updated_at)
                 VALUES('ticket-witness-asset-source','company','branch-1','TICKET-ASSET','Local Asset','equipment','THB','fixture-a',0,0),
                       ('ticket-witness-foreign-source','foreign','branch-9','TICKET-FOREIGN','Foreign Asset','equipment','THB','fixture-a',0,0);
               INSERT INTO support_tickets(id,company_id,branch_id,order_id,customer_id,title,issue,owner_id,
                 due_date,status,created_by,created_at,updated_at,source_kind,source_record_json)
                 VALUES('ticket-witness-sales','company','branch-1','ticket-witness-order','ticket-witness-customer',
                   'Linked order','Synthetic issue','fixture-a','2026-01-10','open','fixture-a',0,0,'sales_order',NULL),
                   ('ticket-witness-asset','company','branch-1',NULL,NULL,'Linked asset','Synthetic issue','fixture-a',
                   '2026-01-10','open','fixture-a',0,0,'asset','{"kind":"asset","id":"ticket-witness-asset-source","version":1}'),
                   ('ticket-witness-foreign-asset','company','branch-1',NULL,NULL,'Foreign reference','Synthetic issue','fixture-a',
                   '2026-01-10','open','fixture-a',0,0,'asset','{"kind":"asset","id":"ticket-witness-foreign-source","version":1}');"#,
        ).execute(&mut *tx).await.unwrap();

        let mut sales_before = read_support_ticket_attachment_sources(&mut tx, &company, &sales)
            .await.unwrap().expect("local sales ticket");
        let asset_before = read_support_ticket_attachment_sources(&mut tx, &company, &asset)
            .await.unwrap().expect("local Asset ticket");
        let foreign_asset_before =
            read_support_ticket_attachment_sources(&mut tx, &company, &foreign_asset)
                .await.unwrap().expect("local ticket with a foreign source selector");
        assert!(read_support_ticket_attachment_sources(&mut tx, &foreign, &sales)
            .await.unwrap().is_none());
        for mutation in [
            "UPDATE commerce_orders SET due_date='2026-01-20' WHERE id='ticket-witness-order'",
            "UPDATE finance_parties SET name='Changed blocked customer' WHERE id='ticket-witness-customer'",
            "UPDATE support_tickets SET title='Changed sales ticket' WHERE id='ticket-witness-sales'",
        ] {
            sqlx::query(AssertSqlSafe(mutation)).execute(&mut *tx).await.unwrap();
            let after = read_support_ticket_attachment_sources(&mut tx, &company, &sales)
                .await.unwrap().expect("sales ticket after mutation");
            assert!(after != sales_before, "source did not observe {mutation}");
            sales_before = after;
        }
        sqlx::raw_sql(
            "UPDATE finance_parties SET name='Changed unrelated customer' WHERE id='ticket-witness-unrelated';
             UPDATE operational_assets SET name='Changed foreign Asset' WHERE id='ticket-witness-foreign-source';"
        ).execute(&mut *tx).await.unwrap();
        assert!(read_support_ticket_attachment_sources(&mut tx, &company, &sales)
            .await.unwrap().is_some_and(|after| after == sales_before));
        assert!(read_support_ticket_attachment_sources(&mut tx, &company, &foreign_asset)
            .await.unwrap().is_some_and(|after| after == foreign_asset_before),
            "a typed foreign Asset selector must not witness the foreign Asset");
        sqlx::query("UPDATE operational_assets SET name='Changed local Asset' WHERE id='ticket-witness-asset-source'")
            .execute(&mut *tx).await.unwrap();
        assert!(read_support_ticket_attachment_sources(&mut tx, &company, &asset)
            .await.unwrap().is_some_and(|after| after != asset_before),
            "a typed local Asset selector must witness the full Asset row");
        tx.rollback().await.unwrap();
    }).await;
}

#[cfg(feature = "files-scan-worker")]
#[tokio::test]
async fn mounted_shared_ticket_content_enforces_support_policy_and_audience() {
    use erpx_files_server::public::malware_scanner::{ClamAvConfig, ClamAvScanner, MalwareVerdict};
    use erpx_platform_shared_server::public::Clock;
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use std::{os::unix::fs::DirBuilderExt, path::PathBuf, time::Duration};

    const ORIGINAL: &[u8] = include_bytes!("../../../fixtures/files/preview/png-alpha.input");
    const PREVIEW: &[u8] = include_bytes!("../../../fixtures/files/preview/png-alpha.webp");
    const VERSION: &str = "00000000-0000-0000-0000-000000000001";
    const ORIGINAL_KEY: &str = "mounted-ticket-original";
    const PREVIEW_KEY: &str = "mounted-ticket-preview";

    account::with_system(|system| async move {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        system.scenario.clock.0.store(now, std::sync::atomic::Ordering::SeqCst);
        let prepared = finance_facts::setup_with_finance(system, false).await;
        let db = prepared.system.holdings[0].raw();
        let clock = &prepared.system.scenario.clock;
        let root = tempfile::tempdir().unwrap();
        let objects = root.path().join("objects");
        let compute = root.path().join("compute");
        std::fs::DirBuilder::new().mode(0o700).create(&objects).unwrap();
        std::fs::DirBuilder::new().mode(0o700).create(&compute).unwrap();
        let required = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} required"));
        let socket = required("ERPX_CLAMD_SOCKET");
        let definitions = required("ERPX_CLAMAV_DATABASE_DIR");
        let scanner = ClamAvScanner::new(ClamAvConfig {
            socket: PathBuf::from(&socket),
            database_directory: PathBuf::from(&definitions),
            maximum_definition_age: Duration::from_secs(7 * 86400),
            command_timeout: Duration::from_secs(5),
            scan_timeout: Duration::from_secs(30),
            concurrent_scans: 1,
        }).unwrap();
        let put = |key: &str, bytes: &[u8]| {
            let directory = objects.join(hex::encode(Sha256::digest(key.as_bytes())));
            std::fs::DirBuilder::new().mode(0o700).create(&directory).unwrap();
            let path = directory.join(VERSION);
            std::fs::write(&path, bytes).unwrap();
            std::fs::write(
                directory.join("current.json"),
                serde_json::to_vec(&json!({
                    "key":key, "version":VERSION, "size":bytes.len(),
                    "etag":hex::encode(Sha256::digest(bytes)),
                })).unwrap(),
            ).unwrap();
            path
        };
        let original_scan = scanner.scan(ORIGINAL, clock.as_ref()).await.unwrap();
        let preview_scan = scanner.scan(PREVIEW, clock.as_ref()).await.unwrap();
        assert_eq!(original_scan.verdict, MalwareVerdict::Clean);
        assert_eq!(preview_scan.verdict, MalwareVerdict::Clean);
        put(ORIGINAL_KEY, ORIGINAL);
        put(PREVIEW_KEY, PREVIEW);

        sqlx::raw_sql(
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','ticket_support_agent','Synthetic Support agent',false,1,'active'),('*','ticket_support_manager','Synthetic Support manager',false,1,'active') ON CONFLICT DO NOTHING;\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','ticket_support_agent',1,'[\"records.read\",\"records.write\",\"support.read\",\"support.create\",\"support.work\",\"commerce.read\",\"pos.read\",\"pms.read\",\"pms.frontdesk\",\"module.support.read\",\"module.assets.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING;\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','ticket_support_manager',1,'[\"records.read\",\"records.write\",\"support.read\",\"support.create\",\"support.work\",\"support.manage\",\"commerce.read\",\"module.support.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING;\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at)VALUES('person-a','fixture-a','company','Synthetic Agent','TH','active',1,'synthetic-fixture',0,0),('person-b','fixture-b','company','Synthetic Manager','TH','active',1,'synthetic-fixture',0,0) ON CONFLICT DO NOTHING;\
             INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at)VALUES('engagement-a','person-a','company','employee','salaried','active','2026-01-01',NULL,'Support','THB',1,'synthetic-fixture',0,0),('engagement-b','person-b','company','employee','salaried','active','2026-01-01',NULL,'Support','THB',1,'synthetic-fixture',0,0) ON CONFLICT DO NOTHING;\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version)VALUES('company','fixture-a','local:fixture-a','person-a','active','local',1),('company','fixture-b','local:fixture-b','person-b','active','local',1) ON CONFLICT DO NOTHING;",
        )
        .execute(db)
        .await
        .unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
                 VALUES('*','ticket_reporter','Ticket reporter',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,
                 grantable_json,scopes_json,created_by,created_at)
                 VALUES('*','ticket_reporter',1,'["records.read"]','[]','["holding"]','fixture-a',0);
               INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)
                 VALUES('ticket-policy-a','fixture-a','ticket_support_agent','["support","assets"]','company',0,9007199254740991,3,'holding'),
                       ('ticket-policy-b','fixture-b','ticket_support_manager','["support"]','company',0,9007199254740991,3,'holding'),
                       ('ticket-policy-reporter','fixture-b','ticket_reporter','[]','company',0,9007199254740991,3,'holding');
               UPDATE active_work_contexts SET assignment_id='ticket-policy-a',assignment_version=3
                 WHERE user_id='fixture-a';
               UPDATE active_work_contexts SET assignment_id='ticket-policy-b',assignment_version=3
                 WHERE user_id='fixture-b';
               INSERT INTO support_tickets(id,company_id,branch_id,title,issue,owner_id,due_date,
                 status,created_by,created_at,updated_at,source_kind)
                 VALUES('ticket-policy','company','branch-1','Original ticket','Synthetic issue','fixture-a',
                   '2026-01-10','open','fixture-b',0,0,'general'),
                   ('ticket-policy-unrelated','company','branch-1','Unrelated ticket','Synthetic issue',
                   'fixture-a','2026-01-10','open','fixture-a',0,0,'general');
               INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at)
                 VALUES('ticket-policy-customer','company','customer','TICKET-POLICY-C','Synthetic customer','THB',0,0);
               INSERT INTO commerce_orders(id,company_id,kind,number,party_id,currency,order_date,
                 due_date,subtotal_minor,tax_minor,state,created_by,created_at,updated_at)
                 VALUES('ticket-policy-order','company','sales','TICKET-POLICY-SO','ticket-policy-customer','THB',
                   '2026-01-02','2026-01-09',100,0,'confirmed','fixture-a',0,0);
               INSERT INTO support_tickets(id,company_id,branch_id,order_id,customer_id,title,issue,owner_id,
                 due_date,status,created_by,created_at,updated_at,source_kind)
                 VALUES('ticket-policy-sales','company','branch-1','ticket-policy-order','ticket-policy-customer',
                   'Linked order','Synthetic issue','fixture-a','2026-01-10','open','fixture-b',0,0,'sales_order');
               INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,component_ref,
                 purpose_key,expected_target_version,policy_version,classification,audience_json,state,
                 created_by,created_at,updated_at)
                 VALUES('ticket-set-internal','company','support_ticket','ticket-policy','action','internal',
                   'internal_evidence',1,1,'restricted','{}','draft','fixture-a',0,0),
                   ('ticket-set-shared','company','support_ticket','ticket-policy','action','shareable',
                   'customer_shareable',1,1,'confidential','{}','draft','fixture-a',0,0),
                   ('ticket-set-unrelated','company','support_ticket','ticket-policy-unrelated','action','general',
                   'support_evidence',1,1,'confidential','{}','draft','fixture-a',0,0),
                   ('ticket-set-sales','company','support_ticket','ticket-policy-sales','action','sales',
                   'support_evidence',1,1,'confidential','{}','draft','fixture-a',0,0);"#,
        ).execute(db).await.unwrap();
        sqlx::query(
            "INSERT INTO upload_intents(id,company_id,owner_type,owner_id,purpose,original_name,media_type,
              declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at,owner_version)
             VALUES('ticket-policy-upload','company','support_ticket','ticket-policy','internal_evidence',
               'ticket proof.png','image/png',$1,'ticket-policy-staging','ready','fixture-a',4102444800000,0,0,1)",
        ).bind(ORIGINAL.len() as i64).execute(db).await.unwrap();
        sqlx::query(
            "INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,
              original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,
              source_state,scanned_at,scanner_definition_at,preview_object_key,preview_bytes,preview_checksum_sha256,preview_media_type)
             VALUES('ticket-policy-source','ticket-policy-upload','support_ticket','ticket-policy','internal_evidence',
               $1,1,'ticket proof.png','image/png',$2,$3,'fixture-a',0,'company','image/png',
               'available',$4,$5,$6,$7,$8,'image/webp')",
        )
        .bind(ORIGINAL_KEY).bind(ORIGINAL.len() as i64).bind(hex::encode(Sha256::digest(ORIGINAL)))
        .bind(clock.now().get()).bind(original_scan.readiness.definition_updated_at.get())
        .bind(PREVIEW_KEY).bind(PREVIEW.len() as i64).bind(hex::encode(Sha256::digest(PREVIEW)))
        .execute(db).await.unwrap();
        sqlx::raw_sql(
            "INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at,bound_at,binding_type,binding_id)
             VALUES('ticket-link-internal','ticket-set-internal','ticket-policy-source','bound','fixture-a',
                   0,4102444800000,1,'support_action','ticket-policy'),
                   ('ticket-link-shared','ticket-set-shared','ticket-policy-source','bound','fixture-a',
                   0,4102444800000,1,'support_action','ticket-policy'),
                   ('ticket-link-unrelated','ticket-set-unrelated','ticket-policy-source','bound','fixture-a',
                   0,4102444800000,1,'support_action','ticket-policy-unrelated'),
                   ('ticket-link-sales','ticket-set-sales','ticket-policy-source','bound','fixture-a',
                   0,4102444800000,1,'support_action','ticket-policy-sales');"
        ).execute(db).await.unwrap();

        let mut config = document(&prepared.system).await;
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldServiceReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldAttachmentLinks"] = json!([{"holdingId":"h001","mode":"enabled"}]);
        config["fieldAttachmentBinds"] = json!([{"holdingId":"h001","mode":"enabled"}]);
        config["fieldFilesPolicy"] = json!({"mode":"enabled","uploadsFrozen":false});
        config["fieldFilesProviders"] = json!({"targets":[{
            "holdingId":"h001", "companyId":"company", "filesBinding":"HOLDING_H001_FILES",
            "filesRoot":objects, "temporaryRoot":compute, "previewBinary":required("ERPX_FILES_PREVIEW_BIN"),
            "heifConvert":required("ERPX_HEIF_CONVERT"), "pdftoppm":required("ERPX_PDFTOPPM_BIN"),
            "clamavSocket":socket, "clamavDatabaseDirectory":definitions,
            "maximumDefinitionAgeMs":604800000, "commandTimeoutMs":5000, "scanTimeoutMs":30000,
            "concurrentScans":1
        }]});
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let request = |link: &str, variant: &str, assignment: &str| {
                let token = if assignment == "ticket-policy-a" {
                    &prepared.maker_token
                } else {
                    &prepared.reviewer_token
                };
                Request::builder()
                    .uri(format!("/api/v1/holdings/acme/attachment-links/{link}/shared-ticket-content?variant={variant}"))
                    .header("host", "acme.example.test")
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", assignment)
                    .header("x-erpx-context-revision", "7")
                    .header("x-erpx-context-assignment-version", "3")
                    .header("cookie", format!("__Host-erpx-product={}", token.expose()))
                    .body(Body::empty()).unwrap()
            };
            const OWNER_HEADER: &str = "x-erpx-link-content-owner";
            let shared_request = |link, variant, assignment| {
                let mut request = request(link, variant, assignment);
                *request.uri_mut() = format!(
                    "/api/v1/holdings/acme/attachment-links/{link}/shared-link-content?variant={variant}"
                ).parse().unwrap();
                request
            };
            let check_error = |response: axum::response::Response, expected, code: &'static str| async move {
                let actual = response.status();
                let body = to_bytes(response.into_body(), 65536).await.unwrap();
                assert_eq!(actual, expected, "{}", String::from_utf8_lossy(&body));
                let body: Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(body["error"]["code"], code, "{body}");
            };
            let check_bytes = |response: axum::response::Response, expected: &'static [u8]| async move {
                let status = response.status();
                let headers = response.headers().clone();
                let body = to_bytes(response.into_body(), 65536).await.unwrap();
                assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
                assert_eq!(body.as_ref(), expected);
                assert_eq!(headers["cache-control"], "private, no-store");
            };

            if std::env::var("ERPX_SUPPORT_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced") {
                check_error(router.clone().oneshot(request("ticket-link-internal", "original", "ticket-policy-a"))
                    .await.unwrap(), StatusCode::FORBIDDEN, "PACKAGE_REQUIRED").await;
            }
            sqlx::raw_sql(
                r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,
                     starts_at,version,reason,evidence,updated_at)
                   VALUES('company','support',1,'active',0,1,'Support-only fixture','Synthetic evidence',0);
                   INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,
                     before_json,after_json,created_at)
                   SELECT 'ticket-policy-grant',company_id,package_id,'fixture-a','fixture',NULL,
                     jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                      'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                   FROM company_package_grants WHERE company_id='company' AND package_id='support';"#,
            ).execute(db).await.unwrap();
            let grants: Vec<String> = sqlx::query_scalar(
                "SELECT package_id FROM company_package_grants WHERE company_id='company' ORDER BY package_id"
            ).fetch_all(db).await.unwrap();
            assert_eq!(grants, ["support"]);

            let mut wrong_attachment = request("ticket-link-internal", "original", "ticket-policy-a");
            wrong_attachment.headers_mut().insert("x-erpx-ticket-attachment-id",
                axum::http::HeaderValue::from_static("wrong-source"));
            check_error(router.clone().oneshot(wrong_attachment).await.unwrap(),
                StatusCode::CONFLICT, "SUPPORT_FILE_READ_CHANGED").await;
            for (link, variant, assignment, bytes) in [
                ("ticket-link-internal", "original", "ticket-policy-a", ORIGINAL),
                ("ticket-link-internal", "preview", "ticket-policy-b", PREVIEW),
                ("ticket-link-shared", "original", "ticket-policy-b", ORIGINAL),
                ("ticket-link-sales", "original", "ticket-policy-a", ORIGINAL),
            ] {
                check_bytes(router.clone().oneshot(request(link, variant, assignment)).await.unwrap(), bytes).await;
            }

            sqlx::query("UPDATE active_work_contexts SET assignment_id='ticket-policy-reporter' WHERE user_id='fixture-b'")
                .execute(db).await.unwrap();
            check_bytes(router.clone().oneshot(request("ticket-link-shared", "original", "ticket-policy-reporter"))
                .await.unwrap(), ORIGINAL).await;
            check_error(router.clone().oneshot(request("ticket-link-internal", "original", "ticket-policy-reporter"))
                .await.unwrap(), StatusCode::FORBIDDEN, "ATTACHMENT_FORBIDDEN").await;
            check_error(router.clone().oneshot(request("ticket-link-unrelated", "original", "ticket-policy-reporter"))
                .await.unwrap(), StatusCode::FORBIDDEN, "SUPPORT_TICKET_NOT_FOUND").await;

            check_error(router.clone().oneshot(request("ticket-link-sales", "original", "ticket-policy-reporter"))
                .await.unwrap(), StatusCode::FORBIDDEN, "SUPPORT_TICKET_NOT_FOUND").await;

            sqlx::query("UPDATE active_work_contexts SET assignment_id='finance-fixture-b' WHERE user_id='fixture-b'")
                .execute(db).await.unwrap();
            check_error(router.clone().oneshot(request("ticket-link-shared", "original", "finance-fixture-b"))
                .await.unwrap(), StatusCode::FORBIDDEN, "PERMISSION_REQUIRED").await;
            // The Ticket and file stay in the Company even when the typed POS origin does not.
            sqlx::raw_sql(
                r#"INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
                     VALUES('ticket-pos-branch','branch','ticket-pos','POS branch','company','company',NULL,'active'),
                           ('ticket-pos-foreign','company','ticket-pos-foreign','Foreign Company',NULL,'ticket-pos-foreign',NULL,'active'),
                           ('ticket-pos-foreign-branch','branch','ticket-pos-foreign-branch','Foreign branch','ticket-pos-foreign','ticket-pos-foreign',NULL,'active');
                   INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version)
                     VALUES('ticket-pos-warehouse','company','ticket-pos-branch','TICKET-POS','Warehouse','active',1),
                           ('ticket-pos-foreign-warehouse','ticket-pos-foreign','ticket-pos-foreign-branch','TICKET-POS','Foreign warehouse','active',1);
                   INSERT INTO pos_registers(id,company_id,branch_id,warehouse_id,name,mode,active,version)
                     VALUES('ticket-pos-register','company','ticket-pos-branch','ticket-pos-warehouse','Register','restaurant',true,1),
                           ('ticket-pos-foreign-register','ticket-pos-foreign','ticket-pos-foreign-branch','ticket-pos-foreign-warehouse','Foreign register','restaurant',true,1);
                   INSERT INTO pos_shifts(id,register_id,company_id,branch_id,opened_by,opened_at,opening_minor,state,version)
                     VALUES('ticket-pos-shift','ticket-pos-register','company','ticket-pos-branch','fixture-a',1,0,'open',1),
                           ('ticket-pos-foreign-shift','ticket-pos-foreign-register','ticket-pos-foreign','ticket-pos-foreign-branch','fixture-b',1,0,'open',1);
                   INSERT INTO pos_sales(id,company_id,branch_id,register_id,shift_id,number,currency,business_date,
                     created_by,created_at,updated_at,version,accounts_json,service_mode,state,total_minor)
                     VALUES('ticket-pos-sale','company','ticket-pos-branch','ticket-pos-register','ticket-pos-shift',
                       'TICKET-POS-1','THB','2026-01-02','fixture-a',1,1,1,'{}','dine_in','completed',100),
                       ('ticket-pos-foreign-sale','ticket-pos-foreign','ticket-pos-foreign-branch','ticket-pos-foreign-register','ticket-pos-foreign-shift',
                       'TICKET-POS-F','THB','2026-01-02','fixture-b',1,1,1,'{}','dine_in','completed',100);
                   INSERT INTO support_tickets(id,company_id,branch_id,title,issue,owner_id,due_date,status,
                     created_by,created_at,updated_at,source_kind,source_record_json)
                     VALUES('ticket-policy-pos','company','ticket-pos-branch','POS origin','Synthetic issue','fixture-a',
                       '2026-01-10','open','fixture-b',0,0,'pos_sale','{"kind":"pos_sale","id":"ticket-pos-sale","version":1}'),
                       ('ticket-policy-pos-foreign','company','ticket-pos-branch','Foreign POS origin','Synthetic issue','fixture-a',
                       '2026-01-10','open','fixture-b',0,0,'pos_sale','{"kind":"pos_sale","id":"ticket-pos-foreign-sale","version":1}');
                   INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,component_ref,
                     purpose_key,expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at)
                     VALUES('ticket-set-pos','company','support_ticket','ticket-policy-pos','action','pos',
                       'support_evidence',1,1,'confidential','{}','draft','fixture-a',0,0),
                       ('ticket-set-pos-foreign','company','support_ticket','ticket-policy-pos-foreign','action','pos',
                       'support_evidence',1,1,'confidential','{}','draft','fixture-a',0,0);
                   INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at,bound_at,binding_type,binding_id)
                     VALUES('ticket-link-pos','ticket-set-pos','ticket-policy-source','bound','fixture-a',
                       0,4102444800000,1,'support_action','ticket-policy-pos'),
                       ('ticket-link-pos-foreign','ticket-set-pos-foreign','ticket-policy-source','bound','fixture-a',
                       0,4102444800000,1,'support_action','ticket-policy-pos-foreign');"#,
            ).execute(db).await.unwrap();
            if std::env::var("ERPX_POS_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced") {
                check_error(router.clone().oneshot(request("ticket-link-pos", "original", "ticket-policy-a"))
                    .await.unwrap(), StatusCode::NOT_FOUND, "SUPPORT_TICKET_NOT_FOUND").await;
            }
            sqlx::raw_sql(
                r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,
                     starts_at,version,reason,evidence,updated_at)
                   VALUES('company','pos',1,'active',0,1,'POS origin fixture','Synthetic evidence',0);
                   INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,
                     before_json,after_json,created_at)
                   SELECT 'ticket-policy-pos-grant',company_id,package_id,'fixture-a','fixture',NULL,
                     jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                      'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                   FROM company_package_grants WHERE company_id='company' AND package_id='pos';"#,
            ).execute(db).await.unwrap();
            check_bytes(router.clone().oneshot(request("ticket-link-pos", "original", "ticket-policy-a"))
                .await.unwrap(), ORIGINAL).await;
            check_error(router.clone().oneshot(request("ticket-link-pos-foreign", "original", "ticket-policy-a"))
                .await.unwrap(), StatusCode::NOT_FOUND, "SUPPORT_TICKET_NOT_FOUND").await;
            sqlx::query("UPDATE active_work_contexts SET assignment_id='ticket-policy-b' WHERE user_id='fixture-b'")
                .execute(db).await.unwrap();
            check_error(router.clone().oneshot(request("ticket-link-pos", "original", "ticket-policy-b"))
                .await.unwrap(), StatusCode::NOT_FOUND, "SUPPORT_TICKET_NOT_FOUND").await;

            sqlx::raw_sql(
                r#"INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,created_by,updated_at)
                     VALUES('ticket-pms-property','company','ticket-pos-branch','Synthetic Hotel',
                       '2026-01-02','open','{"currency":"THB"}','fixture-a',0),
                       ('ticket-pms-foreign-property','ticket-pos-foreign','ticket-pos-foreign-branch','Foreign Hotel',
                       '2026-01-02','open','{"currency":"THB"}','fixture-b',0);
                   INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at)
                     VALUES('ticket-pms-stay','ticket-pms-property','stay','{"number":"STAY-1","status":"checked_in"}',1,0),
                       ('ticket-pms-room','ticket-pms-property','room','{"number":"101","status":"ready"}',1,0),
                       ('ticket-pms-foreign-stay','ticket-pms-foreign-property','stay','{"number":"FOREIGN","status":"checked_in"}',1,0);
                   INSERT INTO support_tickets(id,company_id,branch_id,title,issue,owner_id,due_date,status,
                     created_by,created_at,updated_at,source_kind,source_record_json)
                   SELECT 'ticket-policy-'||record.id,'company','ticket-pos-branch','PMS origin','Synthetic issue',
                     'fixture-a','2026-01-10','open','fixture-b',0,0,'pms_record',
                     jsonb_build_object('kind','pms_record','id',record.id,'version',record.version)::text
                   FROM pms_records record
                   WHERE record.id IN ('ticket-pms-stay','ticket-pms-room','ticket-pms-foreign-stay');
                   INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,component_ref,
                     purpose_key,expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at)
                   SELECT 'ticket-set-'||record.id,'company','support_ticket','ticket-policy-'||record.id,'action','pms',
                     'support_evidence',1,1,'confidential','{}','draft','fixture-a',0,0
                   FROM pms_records record
                   WHERE record.id IN ('ticket-pms-stay','ticket-pms-room','ticket-pms-foreign-stay');
                   INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at,bound_at,binding_type,binding_id)
                   SELECT 'ticket-link-'||record.id,'ticket-set-'||record.id,'ticket-policy-source','bound','fixture-a',
                     0,4102444800000,1,'support_action','ticket-policy-'||record.id
                   FROM pms_records record
                   WHERE record.id IN ('ticket-pms-stay','ticket-pms-room','ticket-pms-foreign-stay');"#,
            ).execute(db).await.unwrap();
            if std::env::var("ERPX_PMS_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced") {
                check_error(router.clone().oneshot(request("ticket-link-ticket-pms-stay", "original", "ticket-policy-a"))
                    .await.unwrap(), StatusCode::NOT_FOUND, "SUPPORT_TICKET_NOT_FOUND").await;
            }
            sqlx::raw_sql(
                r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,
                     starts_at,version,reason,evidence,updated_at)
                   VALUES('company','pms',1,'active',0,1,'PMS origin fixture','Synthetic evidence',0);
                   INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,
                     before_json,after_json,created_at)
                   SELECT 'ticket-policy-pms-grant',company_id,package_id,'fixture-a','fixture',NULL,
                     jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                      'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                   FROM company_package_grants WHERE company_id='company' AND package_id='pms';"#,
            ).execute(db).await.unwrap();
            check_bytes(router.clone().oneshot(request("ticket-link-ticket-pms-stay", "original", "ticket-policy-a"))
                .await.unwrap(), ORIGINAL).await;
            for (link, assignment) in [
                ("ticket-link-ticket-pms-stay", "ticket-policy-b"),
                ("ticket-link-ticket-pms-room", "ticket-policy-a"),
                ("ticket-link-ticket-pms-foreign-stay", "ticket-policy-a"),
            ] {
                check_error(router.clone().oneshot(request(link, "original", assignment))
                    .await.unwrap(), StatusCode::NOT_FOUND, "SUPPORT_TICKET_NOT_FOUND").await;
            }

            let invalid_source = sqlx::query(
                r#"INSERT INTO support_tickets(id,company_id,branch_id,title,issue,owner_id,due_date,status,
                     created_by,created_at,updated_at,source_kind,source_record_json)
                   VALUES('ticket-invalid-staff-task','company','ticket-pos-branch','Task origin','Synthetic issue',
                     'fixture-a','2026-01-10','open','fixture-b',0,0,'staff_task',
                     '{"kind":"staff_task","id":"a-staff-task","version":1}')"#,
            ).execute(db).await.unwrap_err();
            let constraint = invalid_source.as_database_error().expect("PostgreSQL rejects unsupported origin");
            assert_eq!(constraint.code().as_deref(), Some("23514"));
            assert_eq!(constraint.constraint(), Some("support_ticket_source_kind"));

            sqlx::raw_sql(
                r#"INSERT INTO operational_assets(id,company_id,branch_id,code,name,category,currency,created_by,created_at,updated_at)
                     VALUES('ticket-policy-asset','company','ticket-pos-branch','TICKET-POLICY-ASSET',
                       'Synthetic Asset','equipment','THB','fixture-a',0,0);
                   INSERT INTO support_tickets(id,company_id,branch_id,title,issue,owner_id,due_date,status,
                     created_by,created_at,updated_at,source_kind,source_record_json)
                     VALUES('ticket-policy-asset-origin','company','ticket-pos-branch','Asset origin','Synthetic issue',
                       'fixture-a','2026-01-10','open','fixture-b',0,0,'asset',
                       '{"kind":"asset","id":"ticket-policy-asset","version":1}');
                   INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,component_ref,
                     purpose_key,expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at)
                     VALUES('ticket-set-asset-origin','company','support_ticket','ticket-policy-asset-origin','action','asset',
                       'support_evidence',1,1,'confidential','{}','draft','fixture-a',0,0);
                   INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at,bound_at,binding_type,binding_id)
                     VALUES('ticket-link-asset-origin','ticket-set-asset-origin','ticket-policy-source','bound','fixture-a',
                       0,4102444800000,1,'support_action','ticket-policy-asset-origin');"#,
            ).execute(db).await.unwrap();

            let response = router.clone().oneshot(shared_request("ticket-link-asset-origin", "original", "ticket-policy-b"))
                .await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "support-ticket");
            check_error(response, StatusCode::NOT_FOUND, "SUPPORT_TICKET_NOT_FOUND").await;
            let response = router.clone().oneshot(shared_request("ticket-link-asset-origin", "original", "ticket-policy-a"))
                .await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "support-ticket");
            check_error(response, StatusCode::SERVICE_UNAVAILABLE, "ASSET_RECORD_SOURCE_NATIVE_UNIT_REQUIRED").await;

            let asset_denials: Vec<(String, String)> = sqlx::query_as(
                "SELECT actor_id,reason FROM attachment_access_events WHERE link_id='ticket-link-asset-origin'
                 AND outcome='denied' ORDER BY actor_id"
            ).fetch_all(db).await.unwrap();
            assert_eq!(asset_denials, [
                ("fixture-a".into(), "ASSET_RECORD_SOURCE_NATIVE_UNIT_REQUIRED".into()),
                ("fixture-b".into(), "SUPPORT_TICKET_NOT_FOUND".into()),
            ]);

            // A Support Ticket link can retain Field provenance from the original upload.
            sqlx::raw_sql(
                r#"INSERT INTO upload_intents(id,company_id,owner_type,owner_id,purpose,original_name,media_type,
                     declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at)
                   SELECT 'ticket-policy-field-upload','company','field_service_visit','ticket-policy-field-visit',
                     'technician_report',original_name,media_type,declared_bytes,'ticket-policy-field-staging',
                     'ready','fixture-a',4102444800000,0,0 FROM upload_intents WHERE id='ticket-policy-upload';
                   INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,
                     original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,
                     detected_media_type,source_state,scanned_at,scanner_definition_at)
                   SELECT 'ticket-policy-field-source','ticket-policy-field-upload','field_service_visit',
                     'ticket-policy-field-visit','technician_report','ticket-policy-field-original',1,
                     original_name,media_type,bytes,checksum_sha256,'fixture-a',0,'company',detected_media_type,
                     'available',scanned_at,scanner_definition_at FROM attachments WHERE id='ticket-policy-source';
                   INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at,bound_at,binding_type,binding_id)
                     VALUES('ticket-link-field-provenance','ticket-set-shared','ticket-policy-field-source','bound',
                       'fixture-a',0,4102444800000,1,'support_action','ticket-policy');"#,
            ).execute(db).await.unwrap();
            let mut field = shared_request("ticket-link-field-provenance", "original", "ticket-policy-a");
            field.headers_mut().insert("x-erpx-project-context-missing", axum::http::HeaderValue::from_static("1"));
            let response = router.clone().oneshot(field).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "field");
            check_error(response, StatusCode::CONFLICT, "WORK_CONTEXT_CHANGED").await;
            let mut field = request("ticket-link-field-provenance", "original", "ticket-policy-a");
            field.headers_mut().insert("x-erpx-ticket-attachment-id",
                axum::http::HeaderValue::from_static("ticket-policy-field-source"));
            check_error(router.clone().oneshot(field).await.unwrap(), StatusCode::SERVICE_UNAVAILABLE,
                "FIELD_FILES_NATIVE_REQUIRED").await;

            let mut disabled = shared_request("ticket-link-shared", "original", "ticket-policy-a");
            disabled.headers_mut().insert("x-erpx-ticket-link-disabled", axum::http::HeaderValue::from_static("1"));
            let response = router.clone().oneshot(disabled).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "support-ticket");
            check_error(response, StatusCode::NOT_FOUND, "ATTACHMENTS_DISABLED").await;
            let mut shared = shared_request("ticket-link-shared", "original", "ticket-policy-a");
            shared.headers_mut().insert("x-erpx-ticket-attachment-id", axum::http::HeaderValue::from_static("wrong-source"));
            let response = router.clone().oneshot(shared).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "support-ticket");
            check_bytes(response, ORIGINAL).await;

            let audit_count = || sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM attachment_access_events WHERE link_id='ticket-link-sales'"
            ).fetch_one(db);
            let before = audit_count().await.unwrap();
            sqlx::raw_sql(
                "CREATE FUNCTION mutate_ticket_policy_customer() RETURNS trigger LANGUAGE plpgsql AS $$
                 BEGIN UPDATE finance_parties SET name='Changed customer' WHERE id='ticket-policy-customer';
                 RETURN NEW; END $$;
                 CREATE CONSTRAINT TRIGGER mutate_ticket_policy_customer
                 AFTER INSERT ON attachment_access_events DEFERRABLE INITIALLY DEFERRED
                 FOR EACH ROW WHEN (NEW.link_id='ticket-link-sales' AND NEW.outcome='allowed')
                 EXECUTE FUNCTION mutate_ticket_policy_customer();"
            ).execute(db).await.unwrap();
            let response = router.clone().oneshot(shared_request("ticket-link-sales", "original", "ticket-policy-a"))
                .await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "support-ticket");
            check_error(response, StatusCode::CONFLICT, "SUPPORT_FILE_READ_CHANGED").await;
            assert_eq!(audit_count().await.unwrap(), before);
            let customer: String = sqlx::query_scalar("SELECT name FROM finance_parties WHERE id='ticket-policy-customer'")
                .fetch_one(db).await.unwrap();
            assert_eq!(customer, "Synthetic customer");
            sqlx::raw_sql(
                "DROP TRIGGER mutate_ticket_policy_customer ON attachment_access_events;
                 DROP FUNCTION mutate_ticket_policy_customer();"
            ).execute(db).await.unwrap();
            check_bytes(router.clone().oneshot(shared_request("ticket-link-sales", "original", "ticket-policy-a"))
                .await.unwrap(), ORIGINAL).await;
            assert_eq!(audit_count().await.unwrap(), before + 1);
            sqlx::raw_sql(
                "CREATE FUNCTION revoke_ticket_policy_assignment() RETURNS trigger LANGUAGE plpgsql AS $$
                 BEGIN UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='ticket-policy-a';
                 RETURN NEW; END $$;
                 CREATE CONSTRAINT TRIGGER revoke_ticket_policy_assignment
                 AFTER INSERT ON attachment_access_events DEFERRABLE INITIALLY DEFERRED
                 FOR EACH ROW WHEN (NEW.link_id='ticket-link-sales' AND NEW.outcome='allowed')
                 EXECUTE FUNCTION revoke_ticket_policy_assignment();"
            ).execute(db).await.unwrap();
            let response = router.clone().oneshot(shared_request("ticket-link-sales", "original", "ticket-policy-a"))
                .await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "support-ticket");
            check_error(response, StatusCode::CONFLICT, "ATTACHMENT_FILE_READ_CHANGED").await;
            assert_eq!(audit_count().await.unwrap(), before + 1);
            let assignment: (Option<i64>, i64) = sqlx::query_as(
                "SELECT revoked_at,version FROM assignments WHERE id='ticket-policy-a'"
            ).fetch_one(db).await.unwrap();
            assert_eq!(assignment, (None, 3));


            let allowed: Vec<(String, String)> = sqlx::query_as(
                "SELECT actor_id,variant FROM attachment_access_events WHERE link_id='ticket-link-internal'
                 AND outcome='allowed' ORDER BY actor_id"
            ).fetch_all(db).await.unwrap();
            assert_eq!(allowed, [("fixture-a".into(), "original".into()), ("fixture-b".into(), "preview".into())]);
        }).await;
    }).await;
}

#[cfg(feature = "files-scan-worker")]
#[tokio::test]
async fn mounted_shared_brand_content_reads_verified_bytes_and_audits() {
    use erpx_files_server::public::malware_scanner::{ClamAvConfig, ClamAvScanner, MalwareVerdict};
    use erpx_platform_shared_server::public::Clock;
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use std::{os::unix::fs::DirBuilderExt, path::PathBuf, time::Duration};

    const ORIGINAL: &[u8] = include_bytes!("../../../fixtures/files/preview/png-alpha.input");
    const PREVIEW: &[u8] = include_bytes!("../../../fixtures/files/preview/png-alpha.webp");
    const VERSION: &str = "00000000-0000-0000-0000-000000000001";
    const ORIGINAL_KEY: &str = "mounted-brand-original";
    const PREVIEW_KEY: &str = "mounted-brand-preview";

    account::with_system(|system| async move {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        system.scenario.clock.0.store(now, std::sync::atomic::Ordering::SeqCst);
        let prepared = finance_facts::setup_with_finance(system, false).await;
        let db = prepared.system.holdings[0].raw();
        let clock = &prepared.system.scenario.clock;
        let root = tempfile::tempdir().unwrap();
        let objects = root.path().join("objects");
        let compute = root.path().join("compute");
        std::fs::DirBuilder::new().mode(0o700).create(&objects).unwrap();
        std::fs::DirBuilder::new().mode(0o700).create(&compute).unwrap();
        let required = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} required"));
        let socket = required("ERPX_CLAMD_SOCKET");
        let definitions = required("ERPX_CLAMAV_DATABASE_DIR");
        let scanner = ClamAvScanner::new(ClamAvConfig {
            socket: PathBuf::from(&socket),
            database_directory: PathBuf::from(&definitions),
            maximum_definition_age: Duration::from_secs(7 * 86400),
            command_timeout: Duration::from_secs(5),
            scan_timeout: Duration::from_secs(30),
            concurrent_scans: 1,
        }).unwrap();
        let put = |key: &str, bytes: &[u8]| {
            let directory = objects.join(hex::encode(Sha256::digest(key.as_bytes())));
            std::fs::DirBuilder::new().mode(0o700).create(&directory).unwrap();
            let path = directory.join(VERSION);
            std::fs::write(&path, bytes).unwrap();
            std::fs::write(
                directory.join("current.json"),
                serde_json::to_vec(&json!({
                    "key":key, "version":VERSION, "size":bytes.len(),
                    "etag":hex::encode(Sha256::digest(bytes)),
                })).unwrap(),
            ).unwrap();
            path
        };
        let original_scan = scanner.scan(ORIGINAL, clock.as_ref()).await.unwrap();
        let preview_scan = scanner.scan(PREVIEW, clock.as_ref()).await.unwrap();
        assert_eq!(original_scan.verdict, MalwareVerdict::Clean);
        assert_eq!(preview_scan.verdict, MalwareVerdict::Clean);
        let original_path = put(ORIGINAL_KEY, ORIGINAL);
        put(PREVIEW_KEY, PREVIEW);

        // The separate reader has a current Company workspace without Brand management or purchases.
        sqlx::raw_sql(
            r#"INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status)
                 VALUES('mounted-brand-branch','branch','mounted-brand-branch','Brand branch','company','company','active'),
                       ('mounted-brand-inactive','branch','mounted-brand-inactive','Inactive branch','company','company','suspended');
               INSERT INTO organization_brand_profiles(scope_kind,scope_id,company_id,document_mode,updated_by,updated_at)
                 VALUES('holding','h001',NULL,'holding','fixture-a',1),
                       ('branch','mounted-brand-branch','company','branch','fixture-a',1);
               INSERT INTO storefront_app_brands(company_id,short_name,updated_by,updated_at)
                 VALUES('company','Original Storefront','fixture-a',1);"#,
        ).execute(db).await.unwrap();
        for (suffix, target, id, purpose, company) in [
            ("holding", "holding_brand", "h001", "primary", "company"),
            ("branch", "branch_brand", "mounted-brand-branch", "inverse", "company"),
            ("storefront", "company_storefront_brand", "company", "logo", "company"),
            ("wrong-holding", "holding_brand", "other-holding", "primary", "company"),
            ("inactive", "branch_brand", "mounted-brand-inactive", "primary", "company"),
            ("foreign", "holding_brand", "h001", "primary", "foreign"),
        ] {
            let upload = format!("mounted-brand-upload-{suffix}");
            let source = format!("mounted-brand-source-{suffix}");
            let set = format!("mounted-brand-set-{suffix}");
            let link = format!("mounted-brand-link-{suffix}");
            sqlx::query(
                "INSERT INTO upload_intents(id,company_id,owner_type,owner_id,purpose,original_name,media_type,
                  declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at)
                 VALUES($1,$2,$3,$4,$5,'brand proof.png','image/png',$6,$1,'ready','fixture-a',4102444800000,0,0)",
            ).bind(&upload).bind(company).bind(target).bind(id).bind(purpose)
                .bind(ORIGINAL.len() as i64).execute(db).await.unwrap();
            let (original, preview) = if suffix == "holding" {
                (ORIGINAL_KEY.to_owned(), PREVIEW_KEY.to_owned())
            } else {
                let original = format!("{ORIGINAL_KEY}-{suffix}");
                let preview = format!("{PREVIEW_KEY}-{suffix}");
                put(&original, ORIGINAL);
                put(&preview, PREVIEW);
                (original, preview)
            };
            sqlx::query(
                "INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,
                  original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,
                  source_state,scanned_at,scanner_definition_at,preview_object_key,preview_bytes,preview_checksum_sha256,preview_media_type)
                 VALUES($1,$2,$3,$4,$5,$6,1,'brand proof.png','image/png',$7,$8,'fixture-a',0,$9,'image/png',
                   'available',$10,$11,$12,$13,$14,'image/webp')",
            ).bind(&source).bind(&upload).bind(target).bind(id).bind(purpose).bind(original)
                .bind(ORIGINAL.len() as i64).bind(hex::encode(Sha256::digest(ORIGINAL))).bind(company)
                .bind(clock.now().get()).bind(original_scan.readiness.definition_updated_at.get())
                .bind(preview).bind(PREVIEW.len() as i64).bind(hex::encode(Sha256::digest(PREVIEW)))
                .execute(db).await.unwrap();
            sqlx::query(
                "INSERT INTO attachment_sets(id,company_id,branch_id,target_type,target_id,component_kind,purpose_key,
                  expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at)
                 VALUES($1,$2,$3,$4,$5,'publication',$6,1,1,'internal','{}','draft','fixture-a',0,0)",
            ).bind(&set).bind(company).bind((target == "branch_brand").then_some(id))
                .bind(target).bind(id).bind(purpose).execute(db).await.unwrap();
            sqlx::query(
                "INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at,bound_at,binding_type,binding_id)
                 VALUES($1,$2,$3,'bound','fixture-a',0,4102444800000,1,'publication',$1)",
            ).bind(link).bind(set).bind(source).execute(db).await.unwrap();
        }

        let mut config = document(&prepared.system).await;
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldServiceReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldAttachmentLinks"] = json!([{"holdingId":"h001","mode":"enabled"}]);
        config["fieldAttachmentBinds"] = json!([{"holdingId":"h001","mode":"enabled"}]);
        config["fieldFilesPolicy"] = json!({"mode":"enabled","uploadsFrozen":false});
        config["fieldFilesProviders"] = json!({"targets":[{
            "holdingId":"h001", "companyId":"company", "filesBinding":"HOLDING_H001_FILES",
            "filesRoot":objects, "temporaryRoot":compute, "previewBinary":required("ERPX_FILES_PREVIEW_BIN"),
            "heifConvert":required("ERPX_HEIF_CONVERT"), "pdftoppm":required("ERPX_PDFTOPPM_BIN"),
            "clamavSocket":socket, "clamavDatabaseDirectory":definitions,
            "maximumDefinitionAgeMs":604800000, "commandTimeoutMs":5000, "scanTimeoutMs":30000,
            "concurrentScans":1
        }]});
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            const DIRECT: &str = "shared-brand-content";
            const SHARED: &str = "shared-link-content";
            const OWNER_HEADER: &str = "x-erpx-link-content-owner";
            let request = |route: &str, link: &str, variant: &str, signed: bool, public: bool| {
                let mut request = Request::builder()
                    .uri(format!("/api/v1/holdings/acme/attachment-links/mounted-brand-link-{link}/{route}?variant={variant}"))
                    .header("host", "acme.example.test")
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", "finance-fixture-b")
                    .header("x-erpx-context-revision", "7")
                    .header("x-erpx-context-assignment-version", "3");
                if signed {
                    request = request.header("cookie", format!("__Host-erpx-product={}", prepared.reviewer_token.expose()));
                }
                if public {
                    request = request.header("x-erpx-api-transport", "public");
                }
                request.body(Body::empty()).unwrap()
            };
            let read = |route, link, variant| request(route, link, variant, true, false);
            let check_error = |response: axum::response::Response, expected, code: &'static str| async move {
                let actual = response.status();
                let body = to_bytes(response.into_body(), 65536).await.unwrap();
                assert_eq!(actual, expected, "{}", String::from_utf8_lossy(&body));
                let body: Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(body["error"]["code"], code, "{body}");
            };
            for route in [DIRECT, SHARED] {
                for link in ["foreign", "missing"] {
                    let response = router.clone().oneshot(read(route, link, "original")).await.unwrap();
                    assert_eq!(response.status(), StatusCode::NO_CONTENT);
                    assert!(response.headers().get(OWNER_HEADER).is_none());
                }
                for (signed, public, expected) in [
                    (false, false, StatusCode::UNAUTHORIZED),
                    (true, true, StatusCode::NOT_FOUND),
                ] {
                    let response = router.clone().oneshot(request(route, "holding", "original", signed, public)).await.unwrap();
                    assert_eq!(response.status(), expected);
                    assert!(response.headers().get(OWNER_HEADER).is_none());
                }
            }
            let mut disabled = read(SHARED, "holding", "original");
            disabled.headers_mut().insert("x-erpx-brand-link-disabled",
                axum::http::HeaderValue::from_static("1"));
            let response = router.clone().oneshot(disabled).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "brand");
            check_error(response, StatusCode::NOT_FOUND, "ATTACHMENTS_DISABLED").await;

            let mut drift = read(DIRECT, "holding", "original");
            drift.headers_mut().insert("x-erpx-brand-attachment-id",
                axum::http::HeaderValue::from_static("different-source"));
            check_error(router.clone().oneshot(drift).await.unwrap(),
                StatusCode::CONFLICT, "BRAND_FILE_READ_CHANGED").await;

            for link in ["holding", "branch", "storefront"] {
                for (variant, media, disposition, expected) in [
                    ("original", "image/png", "attachment; filename*=UTF-8''brand%20proof.png", ORIGINAL),
                    ("preview", "image/webp", "inline; filename*=UTF-8''preview-brand%20proof.png", PREVIEW),
                ] {
                    for route in [DIRECT, SHARED] {
                        let mut request = read(route, link, variant);
                        let attachment = if route == DIRECT { format!("mounted-brand-source-{link}") }
                            else { "forged-source".to_owned() };
                        request.headers_mut().insert("x-erpx-brand-attachment-id", attachment.parse().unwrap());
                        let response = router.clone().oneshot(request).await.unwrap();
                        let status = response.status();
                        let headers = response.headers().clone();
                        let body = to_bytes(response.into_body(), 65536).await.unwrap();
                        assert_eq!(status, StatusCode::OK, "{route}/{link}/{variant}: {}", String::from_utf8_lossy(&body));
                        assert_eq!(headers.get(OWNER_HEADER).map(|value| value.to_str().unwrap()),
                            (route == SHARED).then_some("brand"));
                        assert_eq!(body.as_ref(), expected);
                        assert_eq!(headers["content-type"], media);
                        assert_eq!(headers["content-disposition"], disposition);
                        assert_eq!(headers["cache-control"], "private, no-store");
                        assert_eq!(headers["x-content-type-options"], "nosniff");
                        assert_eq!(headers["accept-ranges"], "none");
                        assert_eq!(headers.contains_key("content-security-policy"), variant == "preview");
                    }
                }
            }
            let grants: i64 = sqlx::query_scalar("SELECT count(*) FROM company_package_grants WHERE company_id='company'")
                .fetch_one(db).await.unwrap();
            assert_eq!(grants, 0);
            for link in ["inactive", "wrong-holding"] {
                let response = router.clone().oneshot(read(SHARED, link, "original")).await.unwrap();
                assert_eq!(response.headers()[OWNER_HEADER], "brand");
                check_error(response, StatusCode::NOT_FOUND, "ATTACHMENT_TARGET_NOT_FOUND").await;
            }
            let audit_count = || sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM attachment_access_events WHERE link_id='mounted-brand-link-holding' AND actor_id='fixture-b'"
            ).fetch_one(db);
            assert_eq!(audit_count().await.unwrap(), 4);
            std::fs::remove_file(&original_path).unwrap();
            let response = router.clone().oneshot(read(SHARED, "holding", "original")).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "brand");
            check_error(response, StatusCode::SERVICE_UNAVAILABLE, "FILE_UNAVAILABLE").await;
            let reason: String = sqlx::query_scalar(
                "SELECT reason FROM attachment_access_events WHERE link_id='mounted-brand-link-holding'
                 AND actor_id='fixture-b' AND outcome='denied'"
            ).fetch_one(db).await.unwrap();
            assert_eq!(reason, "FILE_UNAVAILABLE");
            std::fs::write(&original_path, ORIGINAL).unwrap();
            for effect in [
                "UPDATE organization_brand_profiles SET updated_at=2 WHERE scope_kind='holding' AND scope_id='h001'",
                "UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='finance-fixture-b'",
            ] {
                let install = format!(
                    "CREATE FUNCTION mutate_mounted_brand_source() RETURNS trigger LANGUAGE plpgsql AS $$
                     BEGIN {effect}; RETURN NEW; END $$;
                     CREATE CONSTRAINT TRIGGER mutate_mounted_brand_source
                     AFTER INSERT ON attachment_access_events DEFERRABLE INITIALLY DEFERRED
                     FOR EACH ROW WHEN (NEW.link_id='mounted-brand-link-holding')
                     EXECUTE FUNCTION mutate_mounted_brand_source();"
                );
                sqlx::raw_sql(sqlx::AssertSqlSafe(install)).execute(db).await.unwrap();
                let response = router.clone().oneshot(read(SHARED, "holding", "original")).await.unwrap();
                assert_eq!(response.headers()[OWNER_HEADER], "brand");
                check_error(response, StatusCode::CONFLICT, "BRAND_FILE_READ_CHANGED").await;
                assert_eq!(audit_count().await.unwrap(), 5);
                let brand: i64 = sqlx::query_scalar(
                    "SELECT updated_at FROM organization_brand_profiles WHERE scope_kind='holding' AND scope_id='h001'"
                ).fetch_one(db).await.unwrap();
                assert_eq!(brand, 1);
                let assignment: (Option<i64>, i64) = sqlx::query_as(
                    "SELECT revoked_at,version FROM assignments WHERE id='finance-fixture-b'"
                ).fetch_one(db).await.unwrap();
                assert_eq!(assignment, (None, 3));
                sqlx::raw_sql(
                    "DROP TRIGGER mutate_mounted_brand_source ON attachment_access_events;
                     DROP FUNCTION mutate_mounted_brand_source();"
                ).execute(db).await.unwrap();
            }
        }).await;
    }).await;
}

#[cfg(feature = "files-scan-worker")]
#[tokio::test]
async fn mounted_shared_inventory_content_reads_verified_bytes_and_audits() {
    use erpx_files_server::public::malware_scanner::{ClamAvConfig, ClamAvScanner, MalwareVerdict};
    use erpx_platform_shared_server::public::Clock;
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use std::{os::unix::fs::DirBuilderExt, path::PathBuf, time::Duration};

    const ORIGINAL: &[u8] = include_bytes!("../../../fixtures/files/preview/png-alpha.input");
    const PREVIEW: &[u8] = include_bytes!("../../../fixtures/files/preview/png-alpha.webp");
    const VERSION: &str = "00000000-0000-0000-0000-000000000001";
    const ORIGINAL_KEY: &str = "mounted-inv-original";
    const PREVIEW_KEY: &str = "mounted-inv-preview";

    account::with_system(|system| async move {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        system.scenario.clock.0.store(now, std::sync::atomic::Ordering::SeqCst);
        let prepared = finance_facts::setup_with_finance(system, false).await;
        let db = prepared.system.holdings[0].raw();
        let clock = &prepared.system.scenario.clock;
        let root = tempfile::tempdir().unwrap();
        let objects = root.path().join("objects");
        let compute = root.path().join("compute");
        std::fs::DirBuilder::new().mode(0o700).create(&objects).unwrap();
        std::fs::DirBuilder::new().mode(0o700).create(&compute).unwrap();
        let required = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} required"));
        let socket = required("ERPX_CLAMD_SOCKET");
        let definitions = required("ERPX_CLAMAV_DATABASE_DIR");
        let scanner = ClamAvScanner::new(ClamAvConfig {
            socket: PathBuf::from(&socket),
            database_directory: PathBuf::from(&definitions),
            maximum_definition_age: Duration::from_secs(7 * 86400),
            command_timeout: Duration::from_secs(5),
            scan_timeout: Duration::from_secs(30),
            concurrent_scans: 1,
        }).unwrap();
        let put = |key: &str, bytes: &[u8]| {
            let directory = objects.join(hex::encode(Sha256::digest(key.as_bytes())));
            std::fs::DirBuilder::new().mode(0o700).create(&directory).unwrap();
            let path = directory.join(VERSION);
            std::fs::write(&path, bytes).unwrap();
            std::fs::write(
                directory.join("current.json"),
                serde_json::to_vec(&json!({
                    "key":key, "version":VERSION, "size":bytes.len(),
                    "etag":hex::encode(Sha256::digest(bytes)),
                })).unwrap(),
            ).unwrap();
            path
        };
        let original_scan = scanner.scan(ORIGINAL, clock.as_ref()).await.unwrap();
        let preview_scan = scanner.scan(PREVIEW, clock.as_ref()).await.unwrap();
        assert_eq!(original_scan.verdict, MalwareVerdict::Clean);
        assert_eq!(preview_scan.verdict, MalwareVerdict::Clean);
        put(ORIGINAL_KEY, ORIGINAL);
        put(PREVIEW_KEY, PREVIEW);

        sqlx::raw_sql(
            "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status) \
                 VALUES('mounted-inv-branch','branch','mounted-inv-branch','Inventory branch','company','company','active'), \
                       ('mounted-inv-other-branch','branch','mounted-inv-other-branch','Other branch','company','company','active'); \
               INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) \
                 VALUES('*','mounted_inventory_reviewer','Inventory reviewer',false,1,'active'); \
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) \
                 VALUES('*','mounted_inventory_reviewer',1,'[\"finance.read\",\"finance.write\",\"finance.approve\",\"module.finance.read\",\"inventory.read\",\"module.inventory.read\"]','[]','[\"holding\"]','fixture',0); \
               UPDATE assignments SET role='mounted_inventory_reviewer' WHERE id='finance-fixture-b'; \
               INSERT INTO finance_charts(id,company_id,name,base_currency,created_by,created_at,updated_at) \
                 VALUES('mounted-inv-chart','company','Mounted Inventory Chart','THB','fixture-a',0,0); \
               INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,created_at,updated_at) \
                 VALUES('mounted-inv-cash','company','mounted-inv-chart','100','Cash','asset','THB',0,0); \
               INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at) \
                 VALUES('mounted-inv-supplier','company','supplier','SUP-INV','Supplier','THB',0,0); \
               INSERT INTO commerce_products(id,company_id,sku,name,unit,price_minor,tax_bps,status,version) \
                 VALUES('mounted-inv-widget','company','SKU-INV','Widget','unit',1000,0,'active',1) ON CONFLICT DO NOTHING; \
               INSERT INTO commerce_warehouses(id,company_id,branch_id,code,name,status,version) VALUES \
                 ('mounted-inv-wh1','company','mounted-inv-branch','WH-INV-1','Inventory Warehouse 1','active',1), \
                 ('mounted-inv-wh2','company','mounted-inv-branch','WH-INV-2','Inventory Warehouse 2','active',1) ON CONFLICT DO NOTHING; \
               INSERT INTO inventory_lots(id,company_id,product_id,tracking_mode,lot_code,expiry_date,status,created_by,created_at) \
                 VALUES('mounted-inv-lot-1','company','mounted-inv-widget','lot','BATCH-LOT','2100-01-01','active','fixture-a',0); \
               INSERT INTO inventory_lot_balances(lot_id,warehouse_id,quantity_milli,value_minor,version) \
                 VALUES('mounted-inv-lot-1','mounted-inv-wh1',100000,50000,1); \
               INSERT INTO commerce_stock(warehouse_id,product_id,quantity_milli,value_minor,version) \
                 VALUES('mounted-inv-wh1','mounted-inv-widget',100000,50000,1); \
               INSERT INTO inventory_counts(id,company_id,branch_id,warehouse_id,number,count_date,reason,status,version,net_value_minor,created_by,prepared_by,created_at,updated_at) VALUES \
                 ('mounted-inv-count-1','company','mounted-inv-branch','mounted-inv-wh1','C-INV-1','2026-01-01','Inventory count proof','draft',1,0,'fixture-a','fixture-a',0,0), \
                 ('mounted-inv-count-2','company','mounted-inv-branch','mounted-inv-wh1','C-INV-2','2026-01-01','Inventory count proof','draft',1,0,'fixture-a','fixture-a',0,0); \
               INSERT INTO inventory_count_lines(id,count_id,product_id,product_version,description,unit,snapshot_quantity_milli,snapshot_value_minor,snapshot_version,counted_quantity_milli,counted_value_minor,unit_cost_minor,ordinal) VALUES \
                 ('mounted-inv-count-line-1','mounted-inv-count-1','mounted-inv-widget',1,'Widget','unit',10000,5000,1,10000,5000,500,1), \
                 ('mounted-inv-count-line-2','mounted-inv-count-2','mounted-inv-widget',1,'Widget','unit',10000,5000,1,10000,5000,500,1); \
               INSERT INTO inventory_count_lot_lines(id,count_line_id,source_lot_id,result_lot_id,tracking_mode,lot_code,snapshot_quantity_milli,snapshot_value_minor,snapshot_version,counted_quantity_milli,counted_value_minor,unit_cost_minor) VALUES \
                 ('mounted-inv-count-lot-1','mounted-inv-count-line-1','mounted-inv-lot-1','mounted-inv-lot-1','lot','BATCH-LOT',10000,5000,1,10000,5000,500), \
                 ('mounted-inv-count-lot-2','mounted-inv-count-line-2','mounted-inv-lot-1','mounted-inv-lot-1','lot','BATCH-LOT',10000,5000,1,10000,5000,500); \
               UPDATE inventory_counts SET status='submitted' WHERE id IN ('mounted-inv-count-1','mounted-inv-count-2'); \
               INSERT INTO inventory_transfers(id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,source_warehouse_version,target_warehouse_version,number,transfer_date,reason,status,version,total_value_minor,created_by,prepared_by,approved_by,delivery_mode,arrival_due_date,created_at,updated_at) \
                 VALUES('mounted-inv-transfer-1','company','mounted-inv-wh1','mounted-inv-wh2','mounted-inv-branch','mounted-inv-branch',1,1,'TR-INV-1','2026-01-01','Inventory transfer proof','submitted',1,5000,'fixture-a','fixture-a','fixture-a','transit','2026-01-02',0,0); \
               INSERT INTO inventory_transfer_lines(id,transfer_id,product_id,product_version,description,unit,quantity_milli,value_minor,source_quantity_milli,source_value_minor,source_version,ordinal) \
                 VALUES('mounted-inv-transfer-line-1','mounted-inv-transfer-1','mounted-inv-widget',1,'Widget','unit',10000,5000,10000,5000,1,1); \
               INSERT INTO inventory_transit(id,transfer_id,company_id,source_warehouse_id,target_warehouse_id,source_branch_id,target_branch_id,status,due_date,currency,chart_id,inventory_account_id,created_by,approved_by,dispatched_by,version,created_at,updated_at) \
                 VALUES('mounted-inv-transfer-1','mounted-inv-transfer-1','company','mounted-inv-wh1','mounted-inv-wh2','mounted-inv-branch','mounted-inv-branch','in_transit','2026-01-02','THB','mounted-inv-chart','mounted-inv-cash','fixture-a','fixture-a','fixture-a',1,0,0); \
               INSERT INTO inventory_transit_lines(id,transit_id,source_line_id,product_id,quantity_milli,value_minor,received_milli,lost_milli,settled_value_minor) \
                 VALUES('mounted-inv-transit-line-1','mounted-inv-transfer-1','mounted-inv-transfer-line-1','mounted-inv-widget',10000,5000,0,0,0); \
               INSERT INTO commerce_orders(id,company_id,branch_id,kind,number,party_id,warehouse_id,currency,order_date,due_date,state,subtotal_minor,tax_minor,version,created_by,created_at,updated_at) \
                 VALUES('mounted-inv-order-1','company','mounted-inv-branch','purchase','PO-INV-1','mounted-inv-supplier','mounted-inv-wh1','THB','2026-01-01','2026-01-10','fulfilled',2000,0,1,'fixture-a',0,0); \
               INSERT INTO commerce_order_lines(id,order_id,product_id,description,quantity_milli,fulfilled_milli,price_minor,tax_bps,subtotal_minor,tax_minor,ordinal) \
                 VALUES('mounted-inv-order-line-1','mounted-inv-order-1','mounted-inv-widget','Widget',2000,2000,1000,0,2000,0,1); \
               INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,created_at) \
                 VALUES('mounted-inv-receipt-1','mounted-inv-order-1','FUL-INV-1','2026-01-05','fixture-a',0); \
               INSERT INTO commerce_fulfillment_lines(id,fulfillment_id,order_line_id,quantity_milli,value_minor,subtotal_minor,tax_minor) \
                 VALUES('mounted-inv-receipt-line-1','mounted-inv-receipt-1','mounted-inv-order-line-1',2000,2000,2000,0); \
               INSERT INTO inventory_landed_costs(id,company_id,branch_id,fulfillment_id,number,cost_date,description,allocation_method,amount_minor,currency,credit_account_id,status,version,created_by,created_at,updated_at) \
                 VALUES('mounted-inv-cost-1','company','mounted-inv-branch','mounted-inv-receipt-1','LC-INV-1','2026-01-06','Freight','quantity',2000,'THB','mounted-inv-cash','submitted',1,'fixture-a',0,0); \
               INSERT INTO inventory_landed_cost_lines(id,landed_cost_id,fulfillment_line_id,product_id,quantity_milli,receipt_value_minor,allocated_minor,stock_quantity_milli,stock_value_minor,stock_version,ordinal) \
                 VALUES('mounted-inv-cost-line-1','mounted-inv-cost-1','mounted-inv-receipt-line-1','mounted-inv-widget',2000,2000,2000,100000,50000,1,1);",
        ).execute(db).await.unwrap();
        for (suffix, target, id, purpose, kind, reference, company) in [
            ("stock-count", "stock_count", "mounted-inv-count-1", "evidence", "count_evidence", "count-lines", "company"),
            ("inventory-stock-count", "inventory_stock_count", "mounted-inv-count-2", "evidence", "count_evidence", "count-lines", "company"),
            ("stock-transfer", "stock_transfer", "mounted-inv-transfer-1", "evidence", "transfer_evidence", "transfer-lines", "company"),
            ("inventory-transfer", "inventory_transfer", "mounted-inv-transfer-1", "evidence", "transfer_evidence", "transfer-lines", "company"),
            ("inventory-transit", "inventory_transit", "mounted-inv-transfer-1", "evidence", "transfer_evidence", "transfer-lines", "company"),
            ("landed-cost", "landed_cost", "mounted-inv-cost-1", "evidence", "landed_cost_evidence", "landed-cost-lines", "company"),
            ("inventory-lot", "inventory_lot", "mounted-inv-lot-1", "evidence", "lot_evidence", "lot", "company"),
            ("foreign", "inventory_transit", "mounted-inv-transfer-1", "evidence", "transfer_evidence", "transfer-lines", "foreign"),
        ] {
            let upload = format!("mounted-inv-upload-{suffix}");
            let source = format!("mounted-inv-source-{suffix}");
            let set = format!("mounted-inv-set-{suffix}");
            let link = format!("mounted-inv-link-{suffix}");
            let original = format!("{ORIGINAL_KEY}-{suffix}");
            let preview = format!("{PREVIEW_KEY}-{suffix}");
            put(&original, ORIGINAL);
            put(&preview, PREVIEW);
            sqlx::query(
                "INSERT INTO upload_intents(id,company_id,owner_type,owner_id,purpose,original_name,media_type, \
                  declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at) \
                 VALUES($1,$2,$3,$4,$5,'inventory proof.png','image/png',$6,$1,'ready','fixture-a',4102444800000,0,0)",
            ).bind(&upload).bind(company).bind(target).bind(id).bind(purpose)
                .bind(ORIGINAL.len() as i64).execute(db).await.unwrap();
            sqlx::query(
                "INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision, \
                  original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type, \
                  source_state,scanned_at,scanner_definition_at,preview_object_key,preview_bytes,preview_checksum_sha256,preview_media_type) \
                 VALUES($1,$2,$3,$4,$5,$6,1,'inventory proof.png','image/png',$7,$8,'fixture-a',0,$9,'image/png', \
                   'available',$10,$11,$12,$13,$14,'image/webp')",
            ).bind(&source).bind(&upload).bind(target).bind(id).bind(purpose).bind(original)
                .bind(ORIGINAL.len() as i64).bind(hex::encode(Sha256::digest(ORIGINAL))).bind(company)
                .bind(clock.now().get()).bind(original_scan.readiness.definition_updated_at.get())
                .bind(preview).bind(PREVIEW.len() as i64).bind(hex::encode(Sha256::digest(PREVIEW)))
                .execute(db).await.unwrap();
            sqlx::query(
                "INSERT INTO attachment_sets(id,company_id,branch_id,target_type,target_id,component_kind,component_ref,purpose_key, \
                  expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at) \
                 VALUES($1,$2,$3,$4,$5,$6,$7,$8,1,1,'internal','{}','draft','fixture-a',0,0)",
            ).bind(&set).bind(company)
                .bind((company == "company").then_some("mounted-inv-branch"))
                .bind(target).bind(id)
                .bind(match kind { "lot_evidence" => "record", _ => "action" })
                .bind(match reference {
                    "count-lines" => Some("count"),
                    "transfer-lines" => Some("dispatch"),
                    "landed-cost-lines" => Some("landed-cost"),
                    _ => None,
                })
                .bind(purpose)
                .execute(db).await.unwrap();
            sqlx::query(
                "INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at,bound_at,binding_type,binding_id) \
                 VALUES($1,$2,$3,'bound','fixture-a',0,4102444800000,1,'publication',$1)",
            ).bind(link).bind(set).bind(source).execute(db).await.unwrap();
        }

        let mut config = document(&prepared.system).await;
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldServiceReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldAttachmentLinks"] = json!([{"holdingId":"h001","mode":"enabled"}]);
        config["fieldAttachmentBinds"] = json!([{"holdingId":"h001","mode":"enabled"}]);
        config["fieldFilesPolicy"] = json!({"mode":"enabled","uploadsFrozen":false});
        config["fieldFilesProviders"] = json!({"targets":[{
            "holdingId":"h001", "companyId":"company", "filesBinding":"HOLDING_H001_FILES",
            "filesRoot":objects, "temporaryRoot":compute, "previewBinary":required("ERPX_FILES_PREVIEW_BIN"),
            "heifConvert":required("ERPX_HEIF_CONVERT"), "pdftoppm":required("ERPX_PDFTOPPM_BIN"),
            "clamavSocket":socket, "clamavDatabaseDirectory":definitions,
            "maximumDefinitionAgeMs":604800000, "commandTimeoutMs":5000, "scanTimeoutMs":30000,
            "concurrentScans":1
        }]});
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            const DIRECT: &str = "shared-inventory-content";
            const SHARED: &str = "shared-link-content";
            const OWNER_HEADER: &str = "x-erpx-link-content-owner";
            let request = |route: &str, link: &str, variant: &str, signed: bool, public: bool| {
                let mut request = Request::builder()
                    .uri(format!("/api/v1/holdings/acme/attachment-links/mounted-inv-link-{link}/{route}?variant={variant}"))
                    .header("host", "acme.example.test")
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", "finance-fixture-b")
                    .header("x-erpx-context-revision", "7")
                    .header("x-erpx-context-assignment-version", "3");
                if signed {
                    request = request.header("cookie", format!("__Host-erpx-product={}", prepared.reviewer_token.expose()));
                }
                if public {
                    request = request.header("x-erpx-api-transport", "public");
                }
                request.body(Body::empty()).unwrap()
            };
            let read = |route, link, variant| request(route, link, variant, true, false);
            let check_error = |response: axum::response::Response, expected, code: &'static str| async move {
                let actual = response.status();
                let body = to_bytes(response.into_body(), 65536).await.unwrap();
                assert_eq!(actual, expected, "{}", String::from_utf8_lossy(&body));
                let body: Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(body["error"]["code"], code, "{body}");
            };
            let enforced = std::env::var("ERPX_COMMERCE_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced");
            if enforced {
                let denied = router.clone().oneshot(read(DIRECT, "stock-count", "original")).await.unwrap();
                check_error(denied, StatusCode::FORBIDDEN, "PACKAGE_REQUIRED").await;
                let allowed: i64 = sqlx::query_scalar("SELECT count(*) FROM attachment_access_events WHERE link_id='mounted-inv-link-stock-count' AND outcome='allowed'")
                    .fetch_one(db).await.unwrap();
                assert_eq!(allowed, 0);
                let denied_count: i64 = sqlx::query_scalar("SELECT count(*) FROM attachment_access_events WHERE link_id='mounted-inv-link-stock-count' AND outcome='denied'")
                    .fetch_one(db).await.unwrap();
                assert_eq!(denied_count, 1);
            }
            let mut tx = db.begin().await.unwrap();
            sqlx::query(
                "INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,ends_at,version,reason,evidence,updated_at) \
                 VALUES('company','supply',1,'active',0,NULL,1,'Mounted inventory fixture','Synthetic evidence',$1), \
                        ('company','supply-advanced',1,'active',0,NULL,1,'Mounted inventory fixture','Synthetic evidence',$1)",
            ).bind(now).execute(&mut *tx).await.unwrap();
            sqlx::query(
                "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
                 SELECT 'mounted-inv-grant-event-'||package_id,company_id,package_id,'fixture-a','fixture',NULL, \
                   jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version, \
                     'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),$1 \
                 FROM company_package_grants WHERE company_id='company' AND package_id IN ('supply','supply-advanced')",
            ).bind(now).execute(&mut *tx).await.unwrap();
            tx.commit().await.unwrap();
            for suffix in ["stock-count", "inventory-stock-count", "stock-transfer", "inventory-transfer", "inventory-transit", "landed-cost", "inventory-lot"] {
                let link_id = format!("mounted-inv-link-{suffix}");
                for door in ["direct", "shared", "canonical"] {
                    let variant = "original";
                    let uri = if door == "canonical" {
                        format!("/api/v1/holdings/acme/attachments/mounted-inv-source-{suffix}/content?variant={variant}")
                    } else {
                        let route = if door == "direct" { DIRECT } else { SHARED };
                        format!("/api/v1/holdings/acme/attachment-links/{link_id}/{route}?variant={variant}")
                    };
                    let request = Request::builder()
                        .uri(uri)
                        .header("host", "acme.example.test")
                        .header("x-erpx-context-company", "company")
                        .header("x-erpx-context-assignment", "finance-fixture-b")
                        .header("x-erpx-context-revision", "7")
                        .header("x-erpx-context-assignment-version", "3")
                        .header("cookie", format!("__Host-erpx-product={}", prepared.reviewer_token.expose()))
                        .body(Body::empty()).unwrap();
                    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM attachment_access_events WHERE link_id=$1 AND outcome='allowed'")
                        .bind(&link_id).fetch_one(db).await.unwrap();
                    let response = router.clone().oneshot(request).await.unwrap();
                    assert_eq!(response.status(), StatusCode::OK, "{door} {suffix}");
                    assert_eq!(response.headers()["content-type"], "image/png");
                    if door == "shared" {
                        assert_eq!(response.headers()[OWNER_HEADER], "inventory");
                    }
                    let body = to_bytes(response.into_body(), 1048576).await.unwrap();
                    assert_eq!(&body[..], ORIGINAL, "{door} {suffix}");
                    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM attachment_access_events WHERE link_id=$1 AND outcome='allowed'")
                        .bind(&link_id).fetch_one(db).await.unwrap();
                    assert_eq!(after, before + 1, "{door} {suffix}");
                }
            }
            for route in [DIRECT, SHARED] {
                let response = router.clone().oneshot(read(route, "inventory-transit", "preview")).await.unwrap();
                assert_eq!(response.status(), StatusCode::OK, "{route}");
                assert_eq!(response.headers()["content-type"], "image/webp");
                let body = to_bytes(response.into_body(), 1048576).await.unwrap();
                assert_eq!(&body[..], PREVIEW, "{route}");
            }
            let mut tx = db.begin().await.unwrap();
            sqlx::query(
                "UPDATE company_package_grants SET state='draining', version=version+1, updated_at=$1 \
                 WHERE company_id='company' AND package_id IN ('supply','supply-advanced')",
            ).bind(now).execute(&mut *tx).await.unwrap();
            sqlx::query(
                "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at) \
                 SELECT 'mounted-inv-grant-draining-'||g.package_id,g.company_id,g.package_id,'fixture-a','fixture', \
                   (SELECT e.after_json FROM company_package_grant_events e \
                    WHERE e.company_id=g.company_id AND e.package_id=g.package_id \
                    ORDER BY e.created_at DESC,e.id DESC LIMIT 1), \
                   jsonb_build_object('companyId',g.company_id,'packageId',g.package_id,'packageVersion',g.package_version, \
                     'state',g.state,'startsAt',g.starts_at,'endsAt',g.ends_at,'version',g.version,'reason',g.reason,'evidence',g.evidence),$1 \
                 FROM company_package_grants g WHERE g.company_id='company' AND g.package_id IN ('supply','supply-advanced')",
            ).bind(now).execute(&mut *tx).await.unwrap();
            tx.commit().await.unwrap();
            let response = router.clone().oneshot(read(DIRECT, "inventory-transit", "original")).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let body = to_bytes(response.into_body(), 1048576).await.unwrap();
            assert_eq!(&body[..], ORIGINAL);
            for route in [DIRECT, SHARED] {
                for link in ["foreign", "missing"] {
                    let response = router.clone().oneshot(read(route, link, "original")).await.unwrap();
                    assert_eq!(response.status(), StatusCode::NO_CONTENT);
                    assert!(response.headers().get(OWNER_HEADER).is_none());
                }
                for (signed, public, expected) in [
                    (false, false, StatusCode::UNAUTHORIZED),
                    (true, true, StatusCode::NOT_FOUND),
                ] {
                    let response = router.clone().oneshot(request(route, "inventory-transit", "original", signed, public)).await.unwrap();
                    assert_eq!(response.status(), expected);
                    assert!(response.headers().get(OWNER_HEADER).is_none());
                }
            }
            let mut disabled = read(SHARED, "inventory-transit", "original");
            disabled.headers_mut().insert("x-erpx-inventory-link-disabled",
                axum::http::HeaderValue::from_static("1"));
            let response = router.clone().oneshot(disabled).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "inventory");
            check_error(response, StatusCode::NOT_FOUND, "ATTACHMENTS_DISABLED").await;
            let mut drift = read(DIRECT, "inventory-transit", "original");
            drift.headers_mut().insert("x-erpx-inventory-attachment-id",
                axum::http::HeaderValue::from_static("different-source"));
            let before: i64 = sqlx::query_scalar("SELECT count(*) FROM attachment_access_events WHERE link_id='mounted-inv-link-inventory-transit'")
                .fetch_one(db).await.unwrap();
            check_error(router.clone().oneshot(drift).await.unwrap(),
                StatusCode::CONFLICT, "INVENTORY_FILE_READ_CHANGED").await;
            let after: i64 = sqlx::query_scalar("SELECT count(*) FROM attachment_access_events WHERE link_id='mounted-inv-link-inventory-transit'")
                .fetch_one(db).await.unwrap();
            assert_eq!(after, before);
            if enforced {
            let mut scoped = read(DIRECT, "stock-count", "original");
            scoped.headers_mut().insert("x-erpx-workspace-branch",
                axum::http::HeaderValue::from_static("mounted-inv-other-branch"));
            let denied_before: i64 = sqlx::query_scalar("SELECT count(*) FROM attachment_access_events WHERE link_id='mounted-inv-link-stock-count' AND outcome='denied'")
                .fetch_one(db).await.unwrap();
            check_error(router.clone().oneshot(scoped).await.unwrap(),
                StatusCode::NOT_FOUND, "COUNT_NOT_FOUND").await;
            let denied_after: i64 = sqlx::query_scalar("SELECT count(*) FROM attachment_access_events WHERE link_id='mounted-inv-link-stock-count' AND outcome='denied'")
                .fetch_one(db).await.unwrap();
            assert_eq!(denied_after, denied_before + 1);
            }
            sqlx::raw_sql(
                "CREATE OR REPLACE FUNCTION mounted_inv_drift() RETURNS trigger AS $$ \
                   BEGIN UPDATE commerce_warehouses SET name='mutated' WHERE id='mounted-inv-wh1'; RETURN NEW; END; \
                 $$ LANGUAGE plpgsql; \
                 CREATE CONSTRAINT TRIGGER mounted_inv_drift_trigger AFTER INSERT ON attachment_access_events \
                   DEFERRABLE INITIALLY DEFERRED FOR EACH ROW \
                   WHEN (NEW.outcome='allowed' AND NEW.link_id='mounted-inv-link-inventory-transit') \
                   EXECUTE FUNCTION mounted_inv_drift();",
            ).execute(db).await.unwrap();
            let before: i64 = sqlx::query_scalar("SELECT count(*) FROM attachment_access_events WHERE link_id='mounted-inv-link-inventory-transit' AND outcome='allowed'")
                .fetch_one(db).await.unwrap();
            check_error(router.clone().oneshot(read(DIRECT, "inventory-transit", "original")).await.unwrap(),
                StatusCode::CONFLICT, "INVENTORY_FILE_READ_CHANGED").await;
            let warehouse_name: String = sqlx::query_scalar("SELECT name FROM commerce_warehouses WHERE id='mounted-inv-wh1'")
                .fetch_one(db).await.unwrap();
            assert_eq!(warehouse_name, "Inventory Warehouse 1");
            let after: i64 = sqlx::query_scalar("SELECT count(*) FROM attachment_access_events WHERE link_id='mounted-inv-link-inventory-transit' AND outcome='allowed'")
                .fetch_one(db).await.unwrap();
            assert_eq!(after, before);
            sqlx::raw_sql(
                "DROP TRIGGER mounted_inv_drift_trigger ON attachment_access_events; DROP FUNCTION mounted_inv_drift();",
            ).execute(db).await.unwrap();
            let generic = Request::builder()
                .uri("/api/v1/holdings/acme/attachment-links/mounted-inv-link-inventory-transit/content?variant=original")
                .header("host", "acme.example.test")
                .header("x-erpx-context-company", "company")
                .header("x-erpx-context-assignment", "finance-fixture-b")
                .header("x-erpx-context-revision", "7")
                .header("x-erpx-context-assignment-version", "3")
                .header("cookie", format!("__Host-erpx-product={}", prepared.reviewer_token.expose()))
                .body(Body::empty()).unwrap();
            check_error(router.clone().oneshot(generic).await.unwrap(),
                StatusCode::NOT_FOUND, "ATTACHMENT_LINK_NOT_FOUND").await;
        }).await;
    }).await;
}

#[cfg(feature = "files-scan-worker")]
#[tokio::test]
async fn mounted_shared_incident_content_reads_verified_bytes_and_audits() {
    use erpx_files_server::public::malware_scanner::{ClamAvConfig, ClamAvScanner, MalwareVerdict};
    use erpx_platform_shared_server::public::Clock;
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use std::{os::unix::fs::DirBuilderExt, path::PathBuf, time::Duration};

    const ORIGINAL: &[u8] = include_bytes!("../../../fixtures/files/preview/png-alpha.input");
    const PREVIEW: &[u8] = include_bytes!("../../../fixtures/files/preview/png-alpha.webp");
    const VERSION: &str = "00000000-0000-0000-0000-000000000001";
    const ORIGINAL_KEY: &str = "mounted-incident-original";
    const PREVIEW_KEY: &str = "mounted-incident-preview";

    account::with_system(|system| async move {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        system.scenario.clock.0.store(now, std::sync::atomic::Ordering::SeqCst);
        let prepared = finance_facts::setup_with_finance(system, false).await;
        let db = prepared.system.holdings[0].raw();
        let clock = &prepared.system.scenario.clock;
        let root = tempfile::tempdir().unwrap();
        let objects = root.path().join("objects");
        let compute = root.path().join("compute");
        std::fs::DirBuilder::new().mode(0o700).create(&objects).unwrap();
        std::fs::DirBuilder::new().mode(0o700).create(&compute).unwrap();
        let required = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} required"));
        let socket = required("ERPX_CLAMD_SOCKET");
        let definitions = required("ERPX_CLAMAV_DATABASE_DIR");
        let scanner = ClamAvScanner::new(ClamAvConfig {
            socket: PathBuf::from(&socket),
            database_directory: PathBuf::from(&definitions),
            maximum_definition_age: Duration::from_secs(7 * 86400),
            command_timeout: Duration::from_secs(5),
            scan_timeout: Duration::from_secs(30),
            concurrent_scans: 1,
        }).unwrap();
        let put = |key: &str, bytes: &[u8]| {
            let directory = objects.join(hex::encode(Sha256::digest(key.as_bytes())));
            std::fs::DirBuilder::new().mode(0o700).create(&directory).unwrap();
            let path = directory.join(VERSION);
            std::fs::write(&path, bytes).unwrap();
            std::fs::write(
                directory.join("current.json"),
                serde_json::to_vec(&json!({
                    "key":key, "version":VERSION, "size":bytes.len(),
                    "etag":hex::encode(Sha256::digest(bytes)),
                })).unwrap(),
            ).unwrap();
            path
        };
        let original_scan = scanner.scan(ORIGINAL, clock.as_ref()).await.unwrap();
        let preview_scan = scanner.scan(PREVIEW, clock.as_ref()).await.unwrap();
        assert_eq!(original_scan.verdict, MalwareVerdict::Clean);
        assert_eq!(preview_scan.verdict, MalwareVerdict::Clean);
        let original_path = put(ORIGINAL_KEY, ORIGINAL);
        put(PREVIEW_KEY, PREVIEW);

        sqlx::raw_sql(
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)VALUES('*','custom_support_agent','Synthetic Support agent',false,1,'active'),('*','custom_support_manager','Synthetic Support manager',false,1,'active') ON CONFLICT DO NOTHING;\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','custom_support_agent',1,'[\"records.read\",\"records.write\",\"support.read\",\"support.create\",\"support.work\",\"commerce.read\",\"module.support.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING;\
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','custom_support_manager',1,'[\"records.read\",\"records.write\",\"support.read\",\"support.create\",\"support.work\",\"support.manage\",\"commerce.read\",\"module.support.read\"]','[]','[\"holding\",\"branch\",\"department\"]','synthetic-fixture',0) ON CONFLICT DO NOTHING;\
             INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,version,created_by,created_at,updated_at)VALUES('person-a','fixture-a','company','Synthetic Agent','TH','active',1,'synthetic-fixture',0,0),('person-b','fixture-b','company','Synthetic Manager','TH','active',1,'synthetic-fixture',0,0) ON CONFLICT DO NOTHING;\
             INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,version,created_by,created_at,updated_at)VALUES('engagement-a','person-a','company','employee','salaried','active','2026-01-01',NULL,'Support','THB',1,'synthetic-fixture',0,0),('engagement-b','person-b','company','employee','salaried','active','2026-01-01',NULL,'Support','THB',1,'synthetic-fixture',0,0) ON CONFLICT DO NOTHING;\
             INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version)VALUES('company','fixture-a','local:fixture-a','person-a','active','local',1),('company','fixture-b','local:fixture-b','person-b','active','local',1) ON CONFLICT DO NOTHING;",
        )
        .execute(db)
        .await
        .unwrap();
        sqlx::raw_sql(
            r#"INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)
                 VALUES('support-fixture-a','fixture-a','custom_support_agent','["support"]','company',0,9007199254740991,3,'holding'),
                       ('support-fixture-b','fixture-b','custom_support_manager','["support"]','company',0,9007199254740991,3,'holding');
               UPDATE active_work_contexts SET assignment_id='support-fixture-a',assignment_version=3,revision=7
                 WHERE user_id='fixture-a';
               UPDATE active_work_contexts SET assignment_id='support-fixture-b',assignment_version=3,revision=7
                 WHERE user_id='fixture-b';
               INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at)
                 VALUES('mounted-incident-customer','company','customer','INC-C','Synthetic customer','THB',0,0);
               INSERT INTO commerce_orders(id,company_id,kind,number,party_id,currency,order_date,
                 due_date,subtotal_minor,tax_minor,state,created_by,created_at,updated_at)
                 VALUES('mounted-incident-order','company','sales','INC-SO','mounted-incident-customer','THB',
                   '2026-01-02','2026-01-09',100,0,'confirmed','fixture-a',0,0);
               INSERT INTO support_tickets(id,company_id,branch_id,order_id,customer_id,title,issue,owner_id,
                 due_date,status,created_by,created_at,updated_at,source_kind)
                 VALUES('mounted-incident-ticket','company','branch-1','mounted-incident-order',
                   'mounted-incident-customer','Linked order','Synthetic issue','fixture-a',
                   '2026-01-10','open','fixture-a',0,0,'sales_order');
               INSERT INTO support_incidents(id,company_id,branch_id,title,impact,severity,owner_id,
                 due_date,created_by,created_at,updated_at)
                 VALUES('mounted-incident','company','branch-1','Original incident','Synthetic impact',
                   'high','fixture-a','2026-01-10','fixture-a',0,0);
               INSERT INTO support_incident_tickets(incident_id,ticket_id,linked_version,linked_by,linked_at)
                 VALUES('mounted-incident','mounted-incident-ticket',1,'fixture-a',0);
               INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,component_ref,purpose_key,
                 expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at)
                 VALUES('mounted-incident-set','company','support_incident','mounted-incident','action','review','incident_evidence',
                   1,1,'restricted','{}','draft','fixture-a',0,0),
                   ('mounted-foreign-incident-set','foreign','support_incident','mounted-incident','action','review',
                   'incident_evidence',1,1,'restricted','{}','draft','fixture-a',0,0);
               INSERT INTO attachment_links(id,set_id,state,created_by,created_at,expires_at)
                 VALUES('mounted-foreign-incident-link','mounted-foreign-incident-set','draft','fixture-a',0,4102444800000);"#,
        ).execute(db).await.unwrap();
        sqlx::query(
            "INSERT INTO upload_intents(id,company_id,owner_type,owner_id,purpose,original_name,media_type,
              declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at)
             VALUES('mounted-incident-upload','company','support_incident','mounted-incident','incident_evidence',
               'incident proof.png','image/png',$1,'mounted-incident-staging','ready','fixture-a',4102444800000,0,0)",
        ).bind(ORIGINAL.len() as i64).execute(db).await.unwrap();
        sqlx::query(
            "INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,
              original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,
              source_state,scanned_at,scanner_definition_at,preview_object_key,preview_bytes,preview_checksum_sha256,preview_media_type)
             VALUES('mounted-incident-source','mounted-incident-upload','support_incident','mounted-incident','incident_evidence',
               $1,1,'incident proof.png','image/png',$2,$3,'fixture-a',0,'company','image/png',
               'available',$4,$5,$6,$7,$8,'image/webp')",
        )
        .bind(ORIGINAL_KEY).bind(ORIGINAL.len() as i64).bind(hex::encode(Sha256::digest(ORIGINAL)))
        .bind(clock.now().get()).bind(original_scan.readiness.definition_updated_at.get())
        .bind(PREVIEW_KEY).bind(PREVIEW.len() as i64).bind(hex::encode(Sha256::digest(PREVIEW)))
        .execute(db).await.unwrap();
        sqlx::query(
            "INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at,bound_at,binding_type,binding_id)
             VALUES('mounted-incident-link','mounted-incident-set','mounted-incident-source','bound','fixture-a',
                    0,4102444800000,1,'support_incident','mounted-incident')",
        ).execute(db).await.unwrap();

        let mut config = document(&prepared.system).await;
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldServiceReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldAttachmentLinks"] = json!([{"holdingId":"h001","mode":"enabled"}]);
        config["fieldAttachmentBinds"] = json!([{"holdingId":"h001","mode":"enabled"}]);
        config["fieldFilesPolicy"] = json!({"mode":"enabled","uploadsFrozen":false});
        config["fieldFilesProviders"] = json!({"targets":[{
            "holdingId":"h001", "companyId":"company", "filesBinding":"HOLDING_H001_FILES",
            "filesRoot":objects, "temporaryRoot":compute, "previewBinary":required("ERPX_FILES_PREVIEW_BIN"),
            "heifConvert":required("ERPX_HEIF_CONVERT"), "pdftoppm":required("ERPX_PDFTOPPM_BIN"),
            "clamavSocket":socket, "clamavDatabaseDirectory":definitions,
            "maximumDefinitionAgeMs":604800000, "commandTimeoutMs":5000, "scanTimeoutMs":30000,
            "concurrentScans":1
        }]});
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            const DIRECT: &str = "shared-incident-content";
            const SHARED: &str = "shared-link-content";
            const OWNER_HEADER: &str = "x-erpx-link-content-owner";
            let request = |route: &str, link: &str, variant: &str, signed: bool, public: bool, manager: bool| {
                let mut request = Request::builder()
                    .uri(format!("/api/v1/holdings/acme/attachment-links/{link}/{route}?variant={variant}"))
                    .header("host", "acme.example.test")
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", if manager { "support-fixture-b" } else { "support-fixture-a" })
                    .header("x-erpx-context-revision", "7")
                    .header("x-erpx-context-assignment-version", "3");
                if signed {
                    let token = if manager { &prepared.reviewer_token } else { &prepared.maker_token };
                    request = request.header("cookie", format!("__Host-erpx-product={}", token.expose()));
                }
                if public {
                    request = request.header("x-erpx-api-transport", "public");
                }
                request.body(Body::empty()).unwrap()
            };
            let selected = |route, variant| request(route, "mounted-incident-link", variant, true, false, false);
            let check_error = |response: axum::response::Response, expected, code: &'static str| async move {
                let actual = response.status();
                let body = to_bytes(response.into_body(), 65536).await.unwrap();
                assert_eq!(actual, expected, "{}", String::from_utf8_lossy(&body));
                let body: Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(body["error"]["code"], code, "{body}");
            };
            for route in [DIRECT, SHARED] {
                for link in ["mounted-foreign-incident-link", "missing"] {
                    let response = router.clone().oneshot(request(route, link, "original", true, false, false)).await.unwrap();
                    assert_eq!(response.status(), StatusCode::NO_CONTENT);
                    assert!(response.headers().get(OWNER_HEADER).is_none());
                }
                for (signed, public, expected) in [
                    (false, false, StatusCode::UNAUTHORIZED),
                    (true, true, StatusCode::NOT_FOUND),
                ] {
                    let response = router.clone().oneshot(request(route, "mounted-incident-link", "original", signed, public, false)).await.unwrap();
                    assert_eq!(response.status(), expected);
                    assert!(response.headers().get(OWNER_HEADER).is_none());
                }
            }

            let mut disabled = selected(SHARED, "original");
            disabled.headers_mut().insert("x-erpx-incident-link-disabled",
                axum::http::HeaderValue::from_static("1"));
            let response = router.clone().oneshot(disabled).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "support-incident");
            check_error(response, StatusCode::NOT_FOUND, "ATTACHMENTS_DISABLED").await;
            let enforced = std::env::var("ERPX_SUPPORT_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced");
            if enforced {
                let response = router.clone().oneshot(selected(SHARED, "original")).await.unwrap();
                assert_eq!(response.headers()[OWNER_HEADER], "support-incident");
                check_error(response, StatusCode::FORBIDDEN, "PACKAGE_REQUIRED").await;
            }
            sqlx::raw_sql(
                r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,
                     starts_at,version,reason,evidence,updated_at)
                   VALUES('company','support',1,'active',0,1,'Support history fixture','Synthetic evidence',0);
                   INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,
                     before_json,after_json,created_at)
                   SELECT 'mounted-incident-grant',company_id,package_id,'fixture-a','fixture',NULL,
                     jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                      'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                   FROM company_package_grants WHERE company_id='company' AND package_id='support';"#,
            ).execute(db).await.unwrap();

            let mut drift = selected(DIRECT, "original");
            drift.headers_mut().insert("x-erpx-incident-attachment-id",
                axum::http::HeaderValue::from_static("different-source"));
            check_error(router.clone().oneshot(drift).await.unwrap(), StatusCode::CONFLICT,
                "SUPPORT_INCIDENT_FILE_READ_CHANGED").await;
            for (variant, media, disposition, expected) in [
                ("original", "image/png", "attachment; filename*=UTF-8''incident%20proof.png", ORIGINAL),
                ("preview", "image/webp", "inline; filename*=UTF-8''preview-incident%20proof.png", PREVIEW),
            ] {
                for route in [DIRECT, SHARED] {
                    let mut read = selected(route, variant);
                    read.headers_mut().insert("x-erpx-incident-attachment-id",
                        axum::http::HeaderValue::from_static(if route == DIRECT { "mounted-incident-source" } else { "forged-source" }));
                    let response = router.clone().oneshot(read).await.unwrap();
                    let status = response.status();
                    let headers = response.headers().clone();
                    let body = to_bytes(response.into_body(), 65536).await.unwrap();
                    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
                    assert_eq!(body.as_ref(), expected);
                    assert_eq!(headers.get(OWNER_HEADER).map(|value| value.to_str().unwrap()),
                        (route == SHARED).then_some("support-incident"));
                    assert_eq!(headers["content-type"], media);
                    assert_eq!(headers["content-disposition"], disposition);
                    assert_eq!(headers["cache-control"], "private, no-store");
                    assert_eq!(headers["x-content-type-options"], "nosniff");
                    assert_eq!(headers["accept-ranges"], "none");
                    assert_eq!(headers.contains_key("content-security-policy"), variant == "preview");
                }
            }
            let audit_count = || sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM attachment_access_events WHERE link_id='mounted-incident-link'"
            ).fetch_one(db);
            assert_eq!(audit_count().await.unwrap(), 4 + i64::from(enforced));
            sqlx::query("UPDATE support_incidents SET owner_id='fixture-b' WHERE id='mounted-incident'")
                .execute(db).await.unwrap();
            let response = router.clone().oneshot(selected(SHARED, "original")).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "support-incident");
            check_error(response, StatusCode::FORBIDDEN, "INCIDENT_ATTACHMENT_FORBIDDEN").await;
            sqlx::query("UPDATE support_incidents SET owner_id='fixture-a' WHERE id='mounted-incident'")
                .execute(db).await.unwrap();
            std::fs::remove_file(&original_path).unwrap();
            let response = router.clone().oneshot(selected(SHARED, "original")).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "support-incident");
            check_error(response, StatusCode::SERVICE_UNAVAILABLE, "FILE_UNAVAILABLE").await;
            std::fs::write(&original_path, ORIGINAL).unwrap();
            let denials: Vec<String> = sqlx::query_scalar(
                "SELECT reason FROM attachment_access_events WHERE link_id='mounted-incident-link'
                 AND outcome='denied' AND actor_id='fixture-a' ORDER BY reason"
            ).fetch_all(db).await.unwrap();
            let mut expected_denials = vec!["FILE_UNAVAILABLE", "INCIDENT_ATTACHMENT_FORBIDDEN"];
            if enforced {
                expected_denials.push("PACKAGE_REQUIRED");
            }
            assert_eq!(denials, expected_denials);
            let before_fault = 6 + i64::from(enforced);
            assert_eq!(audit_count().await.unwrap(), before_fault);

            sqlx::raw_sql(
                "CREATE FUNCTION mutate_mounted_incident_order() RETURNS trigger LANGUAGE plpgsql AS $$
                 BEGIN UPDATE commerce_orders SET due_date='2026-01-20' WHERE id='mounted-incident-order'; RETURN NEW; END $$;
                 CREATE CONSTRAINT TRIGGER mutate_mounted_incident_order
                 AFTER INSERT ON attachment_access_events DEFERRABLE INITIALLY DEFERRED
                 FOR EACH ROW WHEN (NEW.link_id='mounted-incident-link')
                 EXECUTE FUNCTION mutate_mounted_incident_order();"
            ).execute(db).await.unwrap();
            let response = router.clone().oneshot(selected(SHARED, "original")).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "support-incident");
            check_error(response, StatusCode::CONFLICT, "SUPPORT_INCIDENT_FILE_READ_CHANGED").await;
            std::fs::remove_file(&original_path).unwrap();
            let response = router.clone().oneshot(selected(SHARED, "original")).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "support-incident");
            check_error(response, StatusCode::CONFLICT, "SUPPORT_INCIDENT_FILE_READ_CHANGED").await;
            assert_eq!(audit_count().await.unwrap(), before_fault);
            let due: String = sqlx::query_scalar("SELECT due_date FROM commerce_orders WHERE id='mounted-incident-order'")
                .fetch_one(db).await.unwrap();
            assert_eq!(due, "2026-01-09");
            sqlx::raw_sql(
                "DROP TRIGGER mutate_mounted_incident_order ON attachment_access_events;
                 DROP FUNCTION mutate_mounted_incident_order();"
            ).execute(db).await.unwrap();
            std::fs::write(&original_path, ORIGINAL).unwrap();
            let manager = request(SHARED, "mounted-incident-link", "original", true, false, true);
            let response = router.clone().oneshot(manager).await.unwrap();
            let status = response.status();
            let headers = response.headers().clone();
            let body = to_bytes(response.into_body(), 65536).await.unwrap();
            assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
            assert_eq!(headers[OWNER_HEADER], "support-incident");
            assert_eq!(body.as_ref(), ORIGINAL);
            let manager_allowed: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM attachment_access_events WHERE link_id='mounted-incident-link'
                 AND outcome='allowed' AND actor_id='fixture-b'"
            ).fetch_one(db).await.unwrap();
            assert_eq!(manager_allowed, 1);

        }).await;
    }).await;
}

#[cfg(feature = "private-field-api")]
#[tokio::test]
async fn mounted_inbox_merges_field_and_ordinary_candidates_with_visible_seek() {
    use erpx_platform_shared_server::public::Clock;
    use serde_json::{Value, json};

    files_field_facts::account::with_system(|system| async move {
        let prepared = files_field_facts::setup_workspace(system).await;
        let system = &prepared.review.system;
        let clock = &system.scenario.clock;
        let db = prepared.pool().raw();
        sqlx::raw_sql(
            r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
                 VALUES('*','mixed_inbox_reader','Synthetic Inbox reader',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,
                 grantable_json,scopes_json,created_by,created_at)
                 VALUES('*','mixed_inbox_reader',1,'["records.read","records.write","records.review",
                   "module.field_service.read","module.operations.read","module.collaboration.read","manage_erpx.access"]',
                   '[]','["holding"]','fixture-a',0);
               UPDATE assignments SET role='mixed_inbox_reader',
                 modules_json='["field_service","operations","collaboration"]',version=4
                 WHERE id='field-fixture-a';"#,
        ).execute(db).await.unwrap();
        let central = files_field_facts::account::login(system, "a@example.test", None).await;
        let child = files_field_facts::account::child(system, &central, files_field_facts::account::ACME).await;
        let credential = format!("__Host-erpx-product={}", child.token.expose());
        let mut config = fixture::document(&system.control, &system.holdings).await;
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["operationsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldServiceReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldServiceSourceRecordReads"] = json!([{"holdingId":"h001","mode":"enforced"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let selected = Request::builder().method("POST")
                .uri("/api/v1/holdings/acme/field-service/work-roles")
                .header("host", "acme.example.test")
                .header("origin", "https://acme.example.test")
                .header("cookie", &credential)
                .header("x-erpx-context-company", "company")
                .body(Body::from(r#"{"assignmentId":"field-fixture-a","assignmentVersion":4,"revision":0}"#))
                .unwrap();
            assert_eq!(router.clone().oneshot(selected).await.unwrap().status(), StatusCode::OK);

            let request = |path: &str, signed: bool, revision: &str| {
                let mut request = Request::builder().uri(path)
                    .header("host", "acme.example.test")
                    .header("origin", "https://acme.example.test")
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", "field-fixture-a")
                    .header("x-erpx-context-assignment-version", "4")
                    .header("x-erpx-context-revision", revision);
                if signed {
                    request = request.header("cookie", &credential);
                }
                request.body(Body::empty()).unwrap()
            };
            let read = |path: &str| router.clone().oneshot(request(path, true, "1"));
            let data = |response: axum::response::Response| async move {
                let status = response.status();
                let headers = response.headers().clone();
                let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
                assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
                assert_eq!(headers["cache-control"], "private, no-store");
                let body: Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(body.as_object().unwrap().len(), 1, "{body}");
                body["data"].clone()
            };
            const SUMMARY: &str = "/api/v1/holdings/acme/inbox/summary";
            const NOTIFICATIONS: &str = "/api/v1/holdings/acme/inbox/notifications";
            let baseline = data(read(SUMMARY).await.unwrap()).await;
            let long_field_id = "mixed-field-".to_owned() + &"n".repeat(201);
            let now = clock.now().get();
            for (id, source, user, message, timestamp) in [
                ("mixed-hidden", "missing-field-order", "fixture-a", "Mixed fixture hidden", now - 1),
                (long_field_id.as_str(), "reserve-order", "fixture-a", "Mixed fixture Field", now - 2),
                ("mixed-foreign-user", "reserve-order", "fixture-b", "Mixed fixture other account", now),
            ] {
                sqlx::query(
                    "INSERT INTO staff_notifications(id,company_id,user_id,record_type,record_id,record_version,message,created_at)
                     VALUES($1,'company',$2,'field_service_order',$3,1,$4,$5)"
                ).bind(id).bind(user).bind(source).bind(message).bind(timestamp)
                    .execute(db).await.unwrap();
            }
            sqlx::query(
                "INSERT INTO inbox_notices(id,company_id,sender_user_id,title,body,audience_json,recipient_count,created_at)
                 VALUES('mixed-owned-notice','company','fixture-b','Mixed fixture notice','Ordinary Inbox fixture',
                   '{\"kind\":\"company\"}',1,$1)"
            ).bind(now - 3).execute(db).await.unwrap();
            sqlx::query(
                "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,category,preview,created_at)
                 VALUES('mixed-ordinary-event','company','notice:mixed-owned-notice','notice','mixed-owned-notice',1,
                   'notice','Mixed fixture notice',$1)"
            ).bind(now - 3).execute(db).await.unwrap();
            sqlx::query(
                "INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at)
                 VALUES('mixed-ordinary','mixed-ordinary-event','company','fixture-a',$1)"
            ).bind(now - 3).execute(db).await.unwrap();

            let response = router.clone().oneshot(request(SUMMARY, false, "1")).await.unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            let response = router.clone().oneshot(request(SUMMARY, true, "0")).await.unwrap();
            assert_eq!(response.status(), StatusCode::CONFLICT);

            let page_path = format!("{NOTIFICATIONS}?view=all&search=Mixed%20fixture&limit=1");
            let page = data(read(&page_path).await.unwrap()).await;
            assert_eq!(page["items"].as_array().unwrap().len(), 1);
            assert_eq!(page["items"][0]["id"], long_field_id);
            assert_eq!(page["items"][0]["sourceType"], "field_service_order");
            assert_eq!(page["items"][0]["sourceId"], "reserve-order");
            assert_eq!(page["items"][0]["href"], "/field-service/reserve-order");
            assert_eq!(page["hasMore"], true);
            let cursor = page["nextCursor"].as_str().expect("visible Field row cursor");
            let next_path = format!("{page_path}&cursor={cursor}");
            let next = data(read(&next_path).await.unwrap()).await;
            assert_eq!(next["items"].as_array().unwrap().len(), 1);
            assert_eq!(next["items"][0]["id"], "mixed-ordinary");
            assert_eq!(next["items"][0]["sourceType"], "notice");
            assert_eq!(next["items"][0]["sourceId"], "mixed-owned-notice");
            assert_eq!(next["hasMore"], false);
            assert!(next["nextCursor"].is_null());
            let notice_only = format!("{page_path}&category=notice");
            let notice_only = data(read(&notice_only).await.unwrap()).await;
            assert_eq!(notice_only["items"], next["items"]);

            let summary = data(read(SUMMARY).await.unwrap()).await;
            assert_eq!(summary["unread"].as_i64(), baseline["unread"].as_i64().map(|value| value + 2));
            for category in ["work", "notice"] {
                assert_eq!(summary["categories"][category].as_i64(),
                    baseline["categories"][category].as_i64().map(|value| value + 1), "{summary}");
            }

            sqlx::query(
                "INSERT INTO hr_people(id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)
                 VALUES('mixed-calendar-organizer','company','Inbox fixture organizer','TH','active','fixture-b',$1,$1)"
            ).bind(now).execute(db).await.unwrap();
            sqlx::query(
                "INSERT INTO calendar_appointments(id,company_id,organizer_person_id,title,starts_at,ends_at,
                    timezone,status,version,created_by,created_at,updated_at)
                 VALUES('mixed meeting/1','company','mixed-calendar-organizer','Invited',$1,$1+1000,'UTC',
                    'scheduled',2,'fixture-b',$1,$1),
                    ('mixed-private-meeting','company','mixed-calendar-organizer','Private',$1,$1+1000,'UTC',
                    'scheduled',1,'fixture-b',$1,$1)"
            ).bind(now).execute(db).await.unwrap();
            sqlx::query(
                "INSERT INTO calendar_attendees(company_id,appointment_id,user_id)
                 VALUES('company','mixed meeting/1','fixture-a')"
            ).execute(db).await.unwrap();

            for (id, source_type, source_id) in [
                ("mixed-calendar-z-hidden", "calendar_appointment", "mixed-private-meeting"),
                ("mixed-calendar-y-invited", "calendar_appointment", "mixed meeting/1"),
                ("mixed-calendar-x-removed", "calendar_removed", "mixed-private-meeting"),
                ("mixed-calendar-w-missing", "calendar_removed", "mixed-missing-meeting"),
            ] {
                sqlx::query(
                    "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,category,preview,created_at)
                     VALUES($1,'company',$1,$2,$3,1,'calendar','Signed Calendar fixture',$4)"
                ).bind(id).bind(source_type).bind(source_id).bind(now)
                    .execute(db).await.unwrap();
                sqlx::query(
                    "INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at)
                     VALUES($1,$1,'company','fixture-a',$2)"
                ).bind(id).bind(now).execute(db).await.unwrap();
            }

            let calendar_path = format!("{NOTIFICATIONS}?view=all&category=calendar&search=Signed%20Calendar&limit=1");
            let calendar = data(read(&calendar_path).await.unwrap()).await;
            assert_eq!(calendar["items"].as_array().unwrap().len(), 1);
            let appointment = &calendar["items"][0];
            assert_eq!(appointment["id"], "mixed-calendar-y-invited");
            assert_eq!(appointment["sourceId"], "mixed meeting/1");
            assert_eq!(appointment["source"]["version"], 2);
            assert_eq!(appointment["href"], "/calendar?event=appointment:mixed%20meeting%2F1");
            assert_eq!(calendar["hasMore"], true);
            let cursor = calendar["nextCursor"].as_str().expect("visible Calendar row cursor");
            let removed_path = format!("{calendar_path}&cursor={cursor}");
            let removed = data(read(&removed_path).await.unwrap()).await;
            assert_eq!(removed["items"].as_array().unwrap().len(), 1);
            assert_eq!(removed["items"][0]["id"], "mixed-calendar-x-removed");
            assert!(removed["items"][0]["href"].is_null());
            assert!(removed["items"][0]["source"].is_null());
            assert_eq!(removed["hasMore"], false);
            assert!(removed["nextCursor"].is_null());
            sqlx::raw_sql(
                "INSERT INTO handbook_articles(id,company_id,draft_revision,published_revision,archived,created_by,created_at,updated_at)
                 VALUES('mixed-handbook','company',3,2,0,'fixture-b',1,1),
                       ('mixed-handbook-draft','company',1,NULL,0,'fixture-b',1,1);
                 INSERT INTO handbook_revisions(company_id,article_id,revision,title,category,body,created_by,created_at,published_by,published_at)
                 VALUES('company','mixed-handbook',2,'Published','general','Fixture','fixture-b',1,'fixture-b',1),
                       ('company','mixed-handbook',3,'Draft update','general','Fixture','fixture-b',1,NULL,NULL),
                       ('company','mixed-handbook-draft',1,'Unpublished','general','Fixture','fixture-b',1,NULL,NULL);
                 INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,category,preview,created_at)
                 VALUES('mixed-handbook-event','company','mixed-handbook-event','handbook','mixed-handbook',1,'work','Signed Handbook fixture',1),
                       ('mixed-draft-event','company','mixed-draft-event','handbook_article','mixed-handbook-draft',1,'work','Signed Handbook fixture',2);
                 INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at)
                 VALUES('mixed-handbook-delivery','mixed-handbook-event','company','fixture-a',1),
                       ('mixed-draft-delivery','mixed-draft-event','company','fixture-a',2);"
            ).execute(db).await.unwrap();
            let handbook_path = format!("{NOTIFICATIONS}?view=all&search=Signed%20Handbook");
            let enforced = std::env::var("ERPX_APPS_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced");
            if enforced {
                let denied = data(read(&handbook_path).await.unwrap()).await;
                assert_eq!(denied["items"], json!([]));
                sqlx::raw_sql(
                    r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,version,reason,evidence,updated_at)
                      VALUES('company','work',1,'active',0,1,'Handbook Inbox fixture','Synthetic evidence',0);
                      INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                      SELECT 'inbox-handbook-grant',company_id,package_id,'fixture-a','fixture',NULL,
                        jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                        'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                      FROM company_package_grants WHERE company_id='company' AND package_id='work';
                      INSERT INTO company_package_history_rights(company_id,package_id,package_version,source_event_id,source_image,source_grant_version,retained_at)
                      VALUES('company','work',1,'inbox-handbook-grant','after',1,0);"#,
                ).execute(db).await.unwrap();
            }

            let reader = data(read(&handbook_path).await.unwrap()).await;
            assert_eq!(reader["items"].as_array().unwrap().len(), 1);
            assert_eq!(reader["items"][0]["sourceType"], "handbook");
            assert_eq!(reader["items"][0]["source"]["kind"], "handbook_article");
            assert_eq!(reader["items"][0]["source"]["version"], 2);
            assert_eq!(reader["items"][0]["href"], "/handbook/mixed-handbook");
            sqlx::query(
                "INSERT INTO handbook_editors(company_id,user_id,granted_by,granted_at)
                 VALUES('company','fixture-a','fixture-b',1)"
            ).execute(db).await.unwrap();
            let editor = data(read(&handbook_path).await.unwrap()).await;
            assert_eq!(editor["items"].as_array().unwrap().len(), 2);
            assert_eq!(editor["items"][0]["sourceId"], "mixed-handbook-draft");
            assert_eq!(editor["items"][1]["source"]["version"], 3);
            assert_eq!(editor["items"][1]["href"], "/handbook/mixed-handbook?edit=1");
            if enforced {
                sqlx::raw_sql(
                    r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,version,reason,evidence,updated_at)
                      VALUES('company','work-social',1,'active',0,1,'Social Inbox fixture','Synthetic evidence',0);
                      INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                      SELECT 'inbox-social-grant',company_id,package_id,'fixture-a','fixture',NULL,
                        jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                        'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                      FROM company_package_grants WHERE company_id='company' AND package_id='work-social';
                      INSERT INTO company_package_history_rights(company_id,package_id,package_version,source_event_id,source_image,source_grant_version,retained_at)
                      VALUES('company','work-social',1,'inbox-social-grant','after',1,0);"#,
                ).execute(db).await.unwrap();
            }
            sqlx::raw_sql(
                "INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
                 VALUES('inbox-social-department','department','inbox-social-department','Inbox fixture department',
                    'branch','company','branch','active');
                 INSERT INTO social_posts(id,company_id,author_id,author_name,body,state,version,created_at,updated_at,
                    branch_id,department_id,audience_kind,purpose)
                 VALUES('inbox-social-open','company','fixture-b','Fixture','Company','published',1,10,10,NULL,NULL,'company','update'),
                       ('inbox-social-member','company','fixture-b','Fixture','Participants','published',1,10,10,NULL,NULL,'participants','update'),
                       ('inbox-social-private','company','fixture-b','Fixture','Other participants','published',1,10,10,NULL,NULL,'participants','update'),
                       ('inbox-social-dept','company','fixture-b','Fixture','Department','published',1,10,10,'branch','inbox-social-department','department','update'),
                       ('inbox-social-origin','company','fixture-b','Fixture','Hidden task origin','published',1,10,10,NULL,NULL,'participants','update'),
                       ('inbox-social-handover','company','fixture-b','Fixture','Unresolved handover','published',1,10,10,NULL,NULL,'participants','handover');
                 INSERT INTO social_post_participants(post_id,user_id)
                 VALUES('inbox-social-member','fixture-a'),('inbox-social-private','fixture-b'),('inbox-social-origin','fixture-b'),
                       ('inbox-social-handover','fixture-a');
                 INSERT INTO social_post_sources(post_id,ordinal,source_kind,source_id)
                 VALUES('inbox-social-handover',0,'staff_task','missing-inbox-handover-task');
                 INSERT INTO staff_tasks(id,company_id,title,creator_user_id,assignee_user_id,due_at,created_at,updated_at)
                 VALUES('inbox-social-task','company','Task','fixture-a','fixture-b',10,10,10),
                       ('inbox-social-hidden-task','company','Hidden task','fixture-a','fixture-b',10,10,10);
                 INSERT INTO social_task_origins(post_id,task_id,source_version,source_hash,created_by,created_at)
                 VALUES('inbox-social-open','inbox-social-task',1,'fixture','fixture-a',10),
                       ('inbox-social-origin','inbox-social-hidden-task',1,'fixture','fixture-a',10);"
            ).execute(db).await.unwrap();
            for (id, source_type, source_id) in [
                ("inbox-social-a", "post", "inbox-social-open"),
                ("inbox-social-b", "post", "inbox-social-member"),
                ("inbox-social-c", "post", "inbox-social-private"),
                ("inbox-social-d", "post", "inbox-social-dept"),
                ("inbox-social-e", "task", "inbox-social-task"),
                ("inbox-social-f", "task", "inbox-social-hidden-task"),
                ("inbox-social-g", "staff_task_alert", "inbox-social-task"),
                ("inbox-social-h", "staff_task_alert", "inbox-social-hidden-task"),
                ("inbox-social-i", "post", "inbox-social-handover"),
            ] {
                sqlx::query(
                    "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,category,preview,created_at)
                     VALUES($1,'company',$1,$2,$3,1,'work','Signed Social fixture',10)"
                ).bind(id).bind(source_type).bind(source_id).execute(db).await.unwrap();
                sqlx::query(
                    "INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at)
                     VALUES($1,$1,'company','fixture-a',10)"
                ).bind(id).execute(db).await.unwrap();
            }
            let social_path = format!("{NOTIFICATIONS}?view=all&search=Signed%20Social");
            let social = data(read(&social_path).await.unwrap()).await;
            let ids = social["items"].as_array().unwrap().iter()
                .map(|item| item["id"].as_str().unwrap()).collect::<Vec<_>>();
            assert_eq!(ids, ["inbox-social-g", "inbox-social-e", "inbox-social-b", "inbox-social-a"], "{social}");
            assert_eq!(social["items"][0]["href"], "/staff-tasks/inbox-social-task");
            assert_eq!(social["items"][2]["href"], "/posts/inbox-social-member");

            sqlx::raw_sql(
                "INSERT INTO collaboration_action_cards(id,company_id,source_type,source_id,source_version,
                    title,owner_id,due_at,created_by,created_at,updated_at)
                 VALUES('inbox-linked-card-ok','company','staff_task','inbox-social-task',1,'Visible task','fixture-a',10,'fixture-b',10,10),
                       ('inbox-linked-card-hidden','company','staff_task','inbox-social-hidden-task',1,'Hidden task','fixture-a',10,'fixture-b',10,10);
                 INSERT INTO operations_queue_policies(id,company_id,area,name,revision,source_kinds_json,target_minutes,created_by,created_at,updated_at)
                 VALUES('inbox-linked-policy','company','ops','Fixture queue',1,'[]',60,'fixture-a',10,10);
                 INSERT INTO operations_exceptions(id,company_id,branch_id,area,source_kind,source_id,source_version,source_reference_json,
                    policy_id,policy_snapshot_json,title,issue,priority,owner_id,status,due_at,created_by,created_at,updated_at)
                 VALUES('inbox-linked-exception-ok','company','branch','ops','staff_task','inbox-social-task',1,'{}',
                    'inbox-linked-policy','{}','Visible task','Fixture','normal','fixture-a','open',10,'fixture-a',10,10),
                       ('inbox-linked-exception-hidden','company','branch','ops','staff_task','inbox-social-hidden-task',1,'{}',
                    'inbox-linked-policy','{}','Hidden task','Fixture','normal','fixture-a','open',10,'fixture-a',10,10);"
            ).execute(db).await.unwrap();
            for (id, source_type) in [
                ("inbox-linked-card-ok", "collaboration_action"),
                ("inbox-linked-card-hidden", "collaboration_action"),
                ("inbox-linked-exception-ok", "operational_exception"),
                ("inbox-linked-exception-hidden", "operational_exception"),
            ] {
                sqlx::query(
                    "INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,category,preview,created_at)
                     VALUES($1,'company',$1,$2,$1,1,'work','Signed linked record fixture',10)"
                ).bind(id).bind(source_type).execute(db).await.unwrap();
                sqlx::query(
                    "INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at)
                     VALUES($1,$1,'company','fixture-a',10)"
                ).bind(id).execute(db).await.unwrap();
            }

            let linked_path = format!("{NOTIFICATIONS}?view=all&search=Signed%20linked%20record");
            let linked = data(read(&linked_path).await.unwrap()).await;
            let items = linked["items"].as_array().unwrap();
            assert_eq!(items.len(), 2, "{linked}");
            assert_eq!(items[0]["id"], "inbox-linked-exception-ok");
            assert_eq!(items[0]["href"], "/operations/inbox-linked-exception-ok");
            assert_eq!(items[1]["id"], "inbox-linked-card-ok");
            assert_eq!(items[1]["href"], "/collaboration");
            assert_eq!(items[1]["source"]["version"], 1);
        }).await;
    }).await;
}

#[cfg(feature = "existing-business")]
#[tokio::test]
async fn mounted_inbox_notices_preserve_signed_sender_company_and_counts() {
    use serde_json::{Value, json};

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_with_finance(system, false).await;
        let system = &prepared.system;
        let db = system.holdings[0].raw();
        sqlx::raw_sql(
            r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
                 VALUES('*','inbox_selected_only','Selected Inbox recipient',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,
                 grantable_json,scopes_json,created_by,created_at)
                 VALUES('*','inbox_selected_only',1,'[]','[]','["holding"]','fixture-a',0);
               UPDATE assignments SET role='inbox_selected_only',modules_json='[]'
                 WHERE id IN ('finance-fixture-a','finance-fixture-b');
               INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,status)
                 VALUES('inbox-secondary','company','inbox-secondary','Secondary Company','inbox-secondary','active');
               INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)
                 SELECT 'inbox-secondary-a',user_id,role,modules_json,'inbox-secondary',valid_from,valid_until,version,scope_kind
                 FROM assignments WHERE id='finance-fixture-a';
               INSERT INTO inbox_notices(id,company_id,sender_user_id,title,body,audience_json,recipient_count,created_at)
                 VALUES('notice-z','company','fixture-a','Latest Notice','Private message','{"kind":"company"}',3,100),
                       ('notice-a','company','fixture-a','Tied Notice','Tied message','{"kind":"company"}',1,100),
                       ('notice-other-sender','company','fixture-b','Other Sender','Other private message','{"kind":"company"}',1,101),
                       ('notice-secondary','inbox-secondary','fixture-a','Secondary Notice','Secondary private message','{"kind":"company"}',2,102);
               INSERT INTO inbox_notices(id,company_id,sender_user_id,title,body,audience_json,recipient_count,created_at)
                 SELECT 'notice-older-'||i,'company','fixture-a','Older Notice','Older message','{"kind":"company"}',0,i
                 FROM generate_series(1,50) AS i;
               INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,category,preview,created_at)
                 VALUES('notice-local-event','company','notice:notice-z','inbox_notice','notice-z',1,'notice','Local event',100),
                       ('notice-secondary-same-key','inbox-secondary','notice:notice-z','inbox_notice','notice-z',1,'notice','Foreign event',100),
                       ('notice-local-irrelevant','company','notice:different-key','inbox_notice','notice-z',1,'notice','Other event',100),
                       ('recipient-own-event','company','recipient:own','notice','notice-z',1,'notice','Recipient notice',200),
                       ('recipient-other-event','company','recipient:other','notice','notice-other-sender',1,'notice','Other account notice',201),
                       ('recipient-cross-event','inbox-secondary','recipient:cross','notice','notice-secondary',1,'notice','Other Company notice',202),
                       ('recipient-protected-event','company','recipient:protected','field_service_order','protected',1,'work','Protected Field source',203);
               INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at,read_at,archived_at)
                 VALUES('notice-delivery-a','notice-local-event','company','fixture-a',100,NULL,NULL),
                       ('notice-delivery-b','notice-local-event','company','fixture-b',100,101,102),
                       ('notice-delivery-foreign','notice-secondary-same-key','inbox-secondary','fixture-a',100,NULL,NULL),
                       ('notice-delivery-other','notice-local-irrelevant','company','fixture-a',100,NULL,NULL),
                       ('recipient-own','recipient-own-event','company','fixture-a',200,NULL,NULL),
                       ('recipient-other','recipient-other-event','company','fixture-b',201,NULL,NULL),
                       ('recipient-cross','recipient-cross-event','inbox-secondary','fixture-a',202,NULL,NULL),
                       ('recipient-protected','recipient-protected-event','company','fixture-a',203,NULL,NULL);
               INSERT INTO inbox_notice_targets(notice_id,company_id,user_id,delivered_at)
                 VALUES('notice-z','company','fixture-a',100),('notice-z','company','fixture-b',100),
                       ('notice-z','company','pending-fixture-user',NULL);"#,
        ).execute(db).await.unwrap();
        let mut config = document(system).await;
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["operationsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let request = |path: &str, user_a: bool, secondary: bool, signed: bool, revision: &str| {
                let company = if secondary { "inbox-secondary" } else { "company" };
                let assignment = if secondary { "inbox-secondary-a" }
                    else if user_a { "finance-fixture-a" } else { "finance-fixture-b" };
                let mut request = Request::builder().uri(path)
                    .header("host", "acme.example.test")
                    .header("x-erpx-context-company", company)
                    .header("x-erpx-context-assignment", assignment)
                    .header("x-erpx-context-revision", revision)
                    .header("x-erpx-context-assignment-version", "3");
                if signed {
                    let token = if user_a { &prepared.maker_token } else { &prepared.reviewer_token };
                    request = request.header("cookie", format!("__Host-erpx-product={}; erpx_company_h001={company}", token.expose()));
                }
                request.body(Body::empty()).unwrap()
            };
            let notice_path = |notice_id: Option<&str>| notice_id.map_or_else(
                || "/api/v1/holdings/acme/inbox/notices".to_owned(),
                |id| format!("/api/v1/holdings/acme/inbox/notices/{id}"),
            );
            let call = |notice_id, user_a, secondary| {
                router.clone().oneshot(request(&notice_path(notice_id), user_a, secondary, true, "7"))
            };
            let wire = |response: axum::response::Response| async move {
                let status = response.status();
                let cache = response.headers().get("cache-control").cloned();
                let body = to_bytes(response.into_body(), 65536).await.unwrap();
                (status, cache, serde_json::from_slice::<Value>(&body).unwrap())
            };
            let data = |response: axum::response::Response| async {
                let (status, cache, body) = wire(response).await;
                assert_eq!(status, StatusCode::OK, "{body}");
                assert_eq!(cache.unwrap(), "private, no-store");
                assert_eq!(body.as_object().unwrap().len(), 1, "{body}");
                body["data"].clone()
            };
            let hidden = |response: axum::response::Response| async {
                let (status, _, body) = wire(response).await;
                assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
                assert_eq!(body["error"]["code"], "NOTICE_NOT_FOUND");
                assert_eq!(body["error"]["message"], "Notice unavailable.");
                assert!(body.get("data").is_none());
            };

            const NOTIFICATIONS: &str = "/api/v1/holdings/acme/inbox/notifications?view=all&limit=1";
            for path in [&notice_path(None), &notice_path(Some("notice-z")), NOTIFICATIONS] {
                let response = router.clone().oneshot(request(path, true, false, false, "7")).await.unwrap();
                assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
                let response = router.clone().oneshot(request(path, true, false, true, "6")).await.unwrap();
                assert_eq!(response.status(), StatusCode::CONFLICT);
            }
            let page = data(router.clone().oneshot(request(NOTIFICATIONS, true, false, true, "7")).await.unwrap()).await;
            assert_eq!(page["items"].as_array().unwrap().len(), 1);
            assert_eq!(page["items"][0]["id"], "recipient-own");
            assert_eq!(page["items"][0]["sourceId"], "notice-z");
            assert_eq!(page["hasMore"], false);
            sqlx::raw_sql(
                "INSERT INTO hr_people(id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)
                 VALUES('recipient-organizer','company','Calendar organizer','TH','active','fixture-b',0,0);
                 INSERT INTO calendar_appointments(id,company_id,organizer_person_id,title,starts_at,ends_at,
                    timezone,status,version,created_by,created_at,updated_at)
                 VALUES('recipient-meeting','company','recipient-organizer','Invited',220,230,'UTC','scheduled',3,'fixture-c',0,0);
                 INSERT INTO calendar_attendees(company_id,appointment_id,user_id)
                 VALUES('company','recipient-meeting','fixture-a');
                 INSERT INTO inbox_events(id,company_id,event_key,source_type,source_id,source_version,category,preview,created_at)
                 VALUES('recipient-calendar-event','company','recipient:calendar','calendar_appointment','recipient-meeting',1,
                    'calendar','Signed calendar delivery',220);
                 INSERT INTO inbox_deliveries(id,event_id,company_id,user_id,delivered_at)
                 VALUES('recipient-calendar-a','recipient-calendar-event','company','fixture-a',220),
                       ('recipient-calendar-b','recipient-calendar-event','company','fixture-b',220);"
            ).execute(db).await.unwrap();
            let calendar = "/api/v1/holdings/acme/inbox/notifications?category=calendar";
            let invited = data(router.clone().oneshot(request(calendar, true, false, true, "7")).await.unwrap()).await;
            assert_eq!(invited["items"].as_array().unwrap().len(), 1);
            assert_eq!(invited["items"][0]["id"], "recipient-calendar-a");
            assert_eq!(invited["items"][0]["source"]["version"], 3);
            let uninvited = data(router.clone().oneshot(request(calendar, false, false, true, "7")).await.unwrap()).await;
            assert_eq!(uninvited["items"], json!([]));
            let summary = "/api/v1/holdings/acme/inbox/summary";
            assert_eq!(router.clone().oneshot(request(summary, true, false, true, "7")).await.unwrap().status(), StatusCode::FORBIDDEN);

            let grants: i64 = sqlx::query_scalar("SELECT count(*) FROM company_package_grants")
                .fetch_one(db).await.unwrap();
            assert_eq!(grants, 0);
            let notices = data(call(None, true, false).await.unwrap()).await;
            let notices = notices.as_array().unwrap();
            assert_eq!(notices.len(), 50);
            assert_eq!(notices[0], json!({
                "id":"notice-z","title":"Latest Notice","accepted_count":3,"created_at":100,"delivered_count":2
            }));
            assert_eq!(notices[1], json!({
                "id":"notice-a","title":"Tied Notice","accepted_count":1,"created_at":100,"delivered_count":0
            }));
            assert_eq!(notices.last().unwrap()["id"], "notice-older-3");
            let notice = data(call(Some("notice-z"), true, false).await.unwrap()).await;
            assert_eq!(notice, json!({
                "id":"notice-z","title":"Latest Notice","body":"Private message","recipient_count":3,
                "created_at":100,"acceptedCount":3,"completedCount":2
            }));
            assert_eq!(data(call(None, false, false).await.unwrap()).await, json!([{
                "id":"notice-other-sender","title":"Other Sender","accepted_count":1,"created_at":101,"delivered_count":0
            }]));
            hidden(call(Some("notice-z"), false, false).await.unwrap()).await;
            hidden(call(Some("notice-other-sender"), true, false).await.unwrap()).await;
            hidden(call(Some("notice-secondary"), true, false).await.unwrap()).await;
            hidden(call(Some("notice-missing"), true, false).await.unwrap()).await;

            sqlx::query("UPDATE active_work_contexts SET company_id='inbox-secondary',
                         assignment_id='inbox-secondary-a' WHERE user_id='fixture-a'")
                .execute(db).await.unwrap();
            assert_eq!(data(call(None, true, true).await.unwrap()).await, json!([{
                "id":"notice-secondary","title":"Secondary Notice","accepted_count":2,"created_at":102,"delivered_count":0
            }]));
            assert_eq!(data(call(Some("notice-secondary"), true, true).await.unwrap()).await, json!({
                "id":"notice-secondary","title":"Secondary Notice","body":"Secondary private message",
                "recipient_count":2,"created_at":102,"acceptedCount":2,"completedCount":0
            }));
            hidden(call(Some("notice-z"), true, true).await.unwrap()).await;
        }).await;
    }).await;
}

#[cfg(feature = "existing-business")]
#[tokio::test]
async fn mounted_messaging_members_preserves_signed_audience_scope_and_wire() {
    use serde_json::{Value, json};

    account::with_system(|system| async move {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        system.scenario.clock.0.store(now, std::sync::atomic::Ordering::SeqCst);
        let prepared = finance_facts::setup_with_finance(system, false).await;
        let system = &prepared.system;
        let db = system.holdings[0].raw();
        sqlx::raw_sql(
            r#"INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status)
                 VALUES('messaging-secondary','company','messaging-secondary','Secondary Company',NULL,'messaging-secondary','active'),
                       ('members-org-branch','branch','members-org-branch','Organization Branch','company','company','active');
               INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
                 VALUES('*','messaging_members_fixture','Messaging fixture',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,
                 grantable_json,scopes_json,created_by,created_at)
                 VALUES('*','messaging_members_fixture',1,'["records.read","module.collaboration.read"]',
                   '[]','["holding"]','fixture-a',0);
               UPDATE assignments SET role='messaging_members_fixture',modules_json='["collaboration"]'
                 WHERE id IN ('finance-fixture-a','finance-fixture-b');
               INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)
                 SELECT 'messaging-secondary-a',user_id,role,modules_json,'messaging-secondary',valid_from,valid_until,version,scope_kind
                 FROM assignments WHERE id='finance-fixture-a';
               INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)
                 VALUES('members-person-a','fixture-a','company','Local staff','TH','active','fixture-a',0,0),
                       ('members-person-b','fixture-b','company','Former staff','TH','active','fixture-a',0,0);
               INSERT INTO hr_engagements(id,person_id,company_id,branch_id,worker_type,employment_type,
                 status,start_date,end_date,job_title,currency,created_by,created_at,updated_at)
                 VALUES('members-live-a','members-person-a','company','members-org-branch','employee','salaried',
                   'active','2020-01-01',NULL,'Member','THB','fixture-a',0,0),
                   ('members-ended-b','members-person-b','company','members-org-branch','employee','salaried',
                   'active','2010-01-01','2011-01-01','Former member','THB','fixture-a',0,0);
               INSERT INTO messaging_teams(id,company_id,name,owner_id,version,created_at,organization_managed)
                 VALUES('members-team','company','Fixture Team','fixture-a',4,100,false),
                       ('members-hidden','company','Hidden Team','fixture-b',1,101,false),
                       ('members-org','company','Organization Team','fixture-a',7,102,true),
                       ('members-secondary','messaging-secondary','Secondary Team','fixture-a',2,103,false);
               INSERT INTO messaging_team_members(team_id,user_id)
                 VALUES('members-team','fixture-a'),('members-team','fixture-b'),('members-team','unknown-control-user'),
                       ('members-hidden','fixture-b'),('members-org','fixture-b'),('members-secondary','fixture-a');
               INSERT INTO messaging_rooms(id,company_id,kind,name,owner_id,team_id,private,version,last_seq,created_at,organization_node_id)
                 VALUES('members-public','company','channel','Public Channel','fixture-a','members-team',false,3,9,201,NULL),
                       ('members-private','company','channel','Private Channel','fixture-a','members-team',true,5,2,202,NULL),
                       ('members-org-channel','company','channel','Branch Channel','fixture-a','members-org',false,6,0,203,'members-org-branch');
               INSERT INTO messaging_room_members(room_id,user_id)
                 VALUES('members-public','fixture-a'),('members-private','fixture-a'),('members-org-channel','fixture-b');"#,
        ).execute(db).await.unwrap();
        sqlx::raw_sql(
            r#"UPDATE "user" SET name='Zed Fixture' WHERE id='fixture-a';
               UPDATE "user" SET name='Ada Fixture' WHERE id='fixture-b';"#,
        ).execute(system.control.raw()).await.unwrap();

        let mut config = document(system).await;
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["operationsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let request = |collection: &str, id: &str, user_a: bool, secondary: bool, signed: bool, revision: &str| {
                let company = if secondary { "messaging-secondary" } else { "company" };
                let assignment = if secondary { "messaging-secondary-a" }
                    else if user_a { "finance-fixture-a" } else { "finance-fixture-b" };
                let mut request = Request::builder()
                    .uri(format!("/api/v1/holdings/acme/messaging/{collection}/{id}/members"))
                    .header("host", "acme.example.test")
                    .header("x-erpx-context-company", company)
                    .header("x-erpx-context-assignment", assignment)
                    .header("x-erpx-context-revision", revision)
                    .header("x-erpx-context-assignment-version", "3");
                if signed {
                    let token = if user_a { &prepared.maker_token } else { &prepared.reviewer_token };
                    request = request.header("cookie", format!("__Host-erpx-product={}; erpx_company_h001={company}", token.expose()));
                }
                request.body(Body::empty()).unwrap()
            };
            let call = |collection, id, user_a| router.clone().oneshot(request(collection, id, user_a, false, true, "7"));
            let wire = |response: axum::response::Response| async move {
                let status = response.status();
                let cache = response.headers().get("cache-control").cloned();
                let body = to_bytes(response.into_body(), 65536).await.unwrap();
                (status, cache, serde_json::from_slice::<Value>(&body).unwrap())
            };
            let data = |response: axum::response::Response| async {
                let (status, cache, body) = wire(response).await;
                assert_eq!(status, StatusCode::OK, "{body}");
                assert_eq!(cache.unwrap(), "private, no-store");
                assert_eq!(body.as_object().unwrap().len(), 1, "{body}");
                body["data"].clone()
            };
            let expect_hidden = |response: axum::response::Response| async {
                let (status, _, body) = wire(response).await;
                assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
                assert_eq!(body["error"]["code"], "CHAT_NOT_FOUND", "{body}");
            };
            let (status, _, _) = wire(router.clone().oneshot(request("teams", "members-team", true, false, false, "7"))
                .await.unwrap()).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
            let (status, _, _) = wire(router.clone().oneshot(request("teams", "members-team", true, false, true, "6"))
                .await.unwrap()).await;
            assert_eq!(status, StatusCode::CONFLICT);

            if std::env::var("ERPX_APPS_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced") {
                let (status, _, body) = wire(call("teams", "members-team", true).await.unwrap()).await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
                assert_eq!(body["error"]["code"], "PACKAGE_REQUIRED");
            }
            sqlx::raw_sql(
                r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,
                     starts_at,version,reason,evidence,updated_at)
                   SELECT company_id,package_id,1,'active',0,1,'Messaging roster fixture','Synthetic evidence',0
                   FROM (VALUES ('company'),('messaging-secondary')) company(company_id)
                   CROSS JOIN (VALUES ('work'),('work-messages')) package(package_id);
                   INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,
                     before_json,after_json,created_at)
                   SELECT 'members-grant-'||company_id||'-'||package_id,company_id,package_id,'fixture-a','fixture',NULL,
                     jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                      'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                   FROM company_package_grants WHERE company_id IN ('company','messaging-secondary')
                     AND package_id IN ('work','work-messages');"#,
            ).execute(db).await.unwrap();

            let zed = json!({"id":"fixture-a","name":"Zed Fixture","email":"a@example.test"});
            let ada = json!({"id":"fixture-b","name":"Ada Fixture","email":"b@example.test"});
            let team = data(call("teams", "members-team", true).await.unwrap()).await;
            assert_eq!(team, json!({
                "id":"members-team","isTeam":true,"members":[ada,zed],
                "detail":{"id":"members-team","companyId":"company","name":"Fixture Team","ownerId":"fixture-a",
                    "version":4,"createdAt":100,"kind":"team","organizationManaged":false}
            }));
            let public = data(call("rooms", "members-public", false).await.unwrap()).await;
            assert_eq!(public, json!({
                "id":"members-public","isTeam":false,"members":[ada,zed],
                "detail":{"id":"members-public","companyId":"company","name":"Public Channel","ownerId":"fixture-a",
                    "kind":"channel","version":3,"lastSeq":9,"createdAt":201,"teamId":"members-team",
                    "organizationNodeId":null,"directKey":null,"private":false}
            }));
            let private = data(call("rooms", "members-private", true).await.unwrap()).await;
            assert_eq!(private, json!({
                "id":"members-private","isTeam":false,"members":[zed],
                "detail":{"id":"members-private","companyId":"company","name":"Private Channel","ownerId":"fixture-a",
                    "kind":"channel","version":5,"lastSeq":2,"createdAt":202,"teamId":"members-team",
                    "organizationNodeId":null,"directKey":null,"private":true}
            }));
            expect_hidden(call("rooms", "members-private", false).await.unwrap()).await;
            expect_hidden(call("teams", "members-hidden", true).await.unwrap()).await;
            expect_hidden(call("teams", "members-secondary", true).await.unwrap()).await;
            let managed = data(call("teams", "members-org", true).await.unwrap()).await;
            assert_eq!(managed["detail"]["organizationManaged"], true);
            assert_eq!(managed["members"], json!([zed]));
            let org_channel = data(call("rooms", "members-org-channel", true).await.unwrap()).await;
            assert_eq!(org_channel["detail"]["organizationNodeId"], "members-org-branch");
            assert_eq!(org_channel["members"], json!([zed]));
            expect_hidden(call("rooms", "members-org-channel", false).await.unwrap()).await;

            sqlx::raw_sql(
                r#"UPDATE company_package_grants SET state='draining',version=2
                     WHERE company_id='company' AND package_id='work-messages';
                   INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                     SELECT 'members-draining',company_id,package_id,'fixture-a','fixture',
                       (SELECT after_json FROM company_package_grant_events WHERE id='members-grant-company-work-messages'),
                       jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                         'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),1
                     FROM company_package_grants WHERE company_id='company' AND package_id='work-messages';"#,
            ).execute(db).await.unwrap();
            assert_eq!(data(call("rooms", "members-public", true).await.unwrap()).await, public);

            sqlx::query("UPDATE active_work_contexts SET company_id='messaging-secondary',
                         assignment_id='messaging-secondary-a' WHERE user_id='fixture-a'")
                .execute(db).await.unwrap();
            let secondary = router.clone().oneshot(request("teams", "members-secondary", true, true, true, "7"))
                .await.unwrap();
            let secondary = data(secondary).await;
            assert_eq!(secondary["detail"]["companyId"], "messaging-secondary");
            assert_eq!(secondary["members"], json!([zed]));
            let previous = router.clone().oneshot(request("teams", "members-team", true, true, true, "7"))
                .await.unwrap();
            expect_hidden(previous).await;
        }).await;
    }).await;
}

#[cfg(feature = "files-scan-worker")]
#[tokio::test]
async fn mounted_shared_messaging_content_reads_verified_bytes_and_audits() {
    use erpx_files_server::public::malware_scanner::{ClamAvConfig, ClamAvScanner, MalwareVerdict};
    use erpx_platform_shared_server::public::Clock;
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use std::{os::unix::fs::DirBuilderExt, path::PathBuf, time::Duration};

    const ORIGINAL: &[u8] = include_bytes!("../../../fixtures/files/preview/png-alpha.input");
    const PREVIEW: &[u8] = include_bytes!("../../../fixtures/files/preview/png-alpha.webp");
    const VERSION: &str = "00000000-0000-0000-0000-000000000001";
    const ORIGINAL_KEY: &str = "mounted-message-original";
    const PREVIEW_KEY: &str = "mounted-message-preview";

    account::with_system(|system| async move {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        system.scenario.clock.0.store(now, std::sync::atomic::Ordering::SeqCst);
        let prepared = finance_facts::setup_with_finance(system, false).await;
        let db = prepared.system.holdings[0].raw();
        let clock = &prepared.system.scenario.clock;
        let root = tempfile::tempdir().unwrap();
        let objects = root.path().join("objects");
        let compute = root.path().join("compute");
        std::fs::DirBuilder::new().mode(0o700).create(&objects).unwrap();
        std::fs::DirBuilder::new().mode(0o700).create(&compute).unwrap();
        let required = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} required"));
        let socket = required("ERPX_CLAMD_SOCKET");
        let definitions = required("ERPX_CLAMAV_DATABASE_DIR");
        let scanner = ClamAvScanner::new(ClamAvConfig {
            socket: PathBuf::from(&socket),
            database_directory: PathBuf::from(&definitions),
            maximum_definition_age: Duration::from_secs(7 * 86400),
            command_timeout: Duration::from_secs(5),
            scan_timeout: Duration::from_secs(30),
            concurrent_scans: 1,
        }).unwrap();
        let put = |key: &str, bytes: &[u8]| {
            let directory = objects.join(hex::encode(Sha256::digest(key.as_bytes())));
            std::fs::DirBuilder::new().mode(0o700).create(&directory).unwrap();
            let path = directory.join(VERSION);
            std::fs::write(&path, bytes).unwrap();
            std::fs::write(
                directory.join("current.json"),
                serde_json::to_vec(&json!({
                    "key":key, "version":VERSION, "size":bytes.len(),
                    "etag":hex::encode(Sha256::digest(bytes)),
                })).unwrap(),
            ).unwrap();
            path
        };
        let original_scan = scanner.scan(ORIGINAL, clock.as_ref()).await.unwrap();
        let preview_scan = scanner.scan(PREVIEW, clock.as_ref()).await.unwrap();
        assert_eq!(original_scan.verdict, MalwareVerdict::Clean);
        assert_eq!(preview_scan.verdict, MalwareVerdict::Clean);
        let original_path = put(ORIGINAL_KEY, ORIGINAL);
        put(PREVIEW_KEY, PREVIEW);

        sqlx::raw_sql(
            r#"INSERT INTO messaging_rooms(id,company_id,kind,name,owner_id,version,last_seq,created_at)
                 VALUES('mounted-room','company','group','Original room','fixture-a',1,0,0);
               INSERT INTO messaging_room_members(room_id,user_id) VALUES('mounted-room','fixture-a');
               INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,component_ref,purpose_key,
                 expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at)
                 VALUES('mounted-message-set','company','messaging_room','mounted-room','message','mounted-file','message_attachment',
                   1,1,'confidential','{}','draft','fixture-a',0,0),
                   ('mounted-foreign-message-set','foreign','messaging_room','mounted-room','message','mounted-file','message_attachment',
                   1,1,'confidential','{}','draft','fixture-a',0,0);
               INSERT INTO attachment_links(id,set_id,state,created_by,created_at,expires_at)
                 VALUES('mounted-foreign-message-link','mounted-foreign-message-set','draft','fixture-a',0,4102444800000);"#,
        ).execute(db).await.unwrap();
        sqlx::query(
            "INSERT INTO upload_intents(id,company_id,owner_type,owner_id,purpose,original_name,media_type,
              declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at)
             VALUES('mounted-message-upload','company','messaging_room','mounted-room','message_attachment',
               'message proof.png','image/png',$1,'mounted-message-staging','ready','fixture-a',4102444800000,0,0)",
        ).bind(ORIGINAL.len() as i64).execute(db).await.unwrap();
        sqlx::query(
            "INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,
              original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,
              source_state,scanned_at,scanner_definition_at,preview_object_key,preview_bytes,preview_checksum_sha256,preview_media_type)
             VALUES('mounted-message-source','mounted-message-upload','messaging_room','mounted-room','message_attachment',
               $1,1,'message proof.png','image/png',$2,$3,'fixture-a',0,'company','image/png',
               'quarantined',$4,$5,$6,$7,$8,'image/webp')",
        )
        .bind(ORIGINAL_KEY).bind(ORIGINAL.len() as i64).bind(hex::encode(Sha256::digest(ORIGINAL)))
        .bind(clock.now().get()).bind(original_scan.readiness.definition_updated_at.get())
        .bind(PREVIEW_KEY).bind(PREVIEW.len() as i64).bind(hex::encode(Sha256::digest(PREVIEW)))
        .execute(db).await.unwrap();
        sqlx::query(
            "INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at)
             VALUES('mounted-message-link','mounted-message-set','mounted-message-source','draft','fixture-a',0,4102444800000)",
        ).execute(db).await.unwrap();

        let mut config = document(&prepared.system).await;
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldServiceReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldAttachmentLinks"] = json!([{"holdingId":"h001","mode":"enabled"}]);
        config["fieldAttachmentBinds"] = json!([{"holdingId":"h001","mode":"enabled"}]);
        config["fieldFilesPolicy"] = json!({"mode":"enabled","uploadsFrozen":false});
        config["fieldFilesProviders"] = json!({"targets":[{
            "holdingId":"h001", "companyId":"company", "filesBinding":"HOLDING_H001_FILES",
            "filesRoot":objects, "temporaryRoot":compute, "previewBinary":required("ERPX_FILES_PREVIEW_BIN"),
            "heifConvert":required("ERPX_HEIF_CONVERT"), "pdftoppm":required("ERPX_PDFTOPPM_BIN"),
            "clamavSocket":socket, "clamavDatabaseDirectory":definitions,
            "maximumDefinitionAgeMs":604800000, "commandTimeoutMs":5000, "scanTimeoutMs":30000,
            "concurrentScans":1
        }]});
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            const DIRECT: &str = "shared-messaging-content";
            const SHARED: &str = "shared-link-content";
            const OWNER_HEADER: &str = "x-erpx-link-content-owner";
            let request = |route: &str, link: &str, variant: &str, revision: &str, signed: bool, public: bool| {
                let mut request = Request::builder()
                    .uri(format!("/api/v1/holdings/acme/attachment-links/{link}/{route}?variant={variant}"))
                    .header("host", "acme.example.test")
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", "finance-fixture-a")
                    .header("x-erpx-context-revision", revision)
                    .header("x-erpx-context-assignment-version", "3");
                if signed {
                    request = request.header("cookie", format!("__Host-erpx-product={}", prepared.maker_token.expose()));
                }
                if public {
                    request = request.header("x-erpx-api-transport", "public");
                }
                request.body(Body::empty()).unwrap()
            };
            let selected = |route, variant| request(route, "mounted-message-link", variant, "7", true, false);
            let check_error = |response: axum::response::Response, expected, code: &'static str| async move {
                let actual = response.status();
                let body = to_bytes(response.into_body(), 65536).await.unwrap();
                assert_eq!(actual, expected, "{}", String::from_utf8_lossy(&body));
                let body: Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(body["error"]["code"], code, "{body}");
            };
            for route in [DIRECT, SHARED] {
                for link in ["mounted-foreign-message-link", "missing"] {
                    let response = router.clone().oneshot(request(route, link, "original", "7", true, false)).await.unwrap();
                    assert_eq!(response.status(), StatusCode::NO_CONTENT);
                    assert!(response.headers().get(OWNER_HEADER).is_none());
                }
                for (revision, signed, public, expected) in [
                    ("7", false, false, StatusCode::UNAUTHORIZED),
                    ("6", true, false, StatusCode::CONFLICT),
                    ("7", true, true, StatusCode::NOT_FOUND),
                ] {
                    let response = router.clone().oneshot(request(route, "mounted-message-link", "original", revision, signed, public)).await.unwrap();
                    assert_eq!(response.status(), expected);
                    assert!(response.headers().get(OWNER_HEADER).is_none());
                }
            }
            let mut disabled = selected(SHARED, "original");
            disabled.headers_mut().insert("x-erpx-messaging-link-disabled",
                axum::http::HeaderValue::from_static("1"));
            let response = router.clone().oneshot(disabled).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "messaging");
            check_error(response, StatusCode::NOT_FOUND, "ATTACHMENTS_DISABLED").await;

            if std::env::var("ERPX_APPS_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced") {
                let response = router.clone().oneshot(selected(SHARED, "original")).await.unwrap();
                assert_eq!(response.headers()[OWNER_HEADER], "messaging");
                check_error(response, StatusCode::FORBIDDEN, "PACKAGE_REQUIRED").await;
            }
            sqlx::raw_sql(
                r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,
                     starts_at,version,reason,evidence,updated_at)
                   VALUES('company','work',1,'active',0,1,'Messaging history fixture','Synthetic evidence',0),
                         ('company','work-messages',1,'active',0,1,'Messaging history fixture','Synthetic evidence',0);
                   INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,
                     before_json,after_json,created_at)
                   SELECT 'mounted-message-grant-'||package_id,company_id,package_id,'fixture-a','fixture',NULL,
                     jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                      'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                   FROM company_package_grants WHERE company_id='company' AND package_id IN ('work','work-messages');"#,
            ).execute(db).await.unwrap();
            let mut drift = selected(DIRECT, "original");
            drift.headers_mut().insert("x-erpx-messaging-attachment-id",
                axum::http::HeaderValue::from_static("different-source"));
            check_error(router.clone().oneshot(drift).await.unwrap(), StatusCode::CONFLICT,
                "MESSAGING_FILE_READ_CHANGED").await;
            std::fs::remove_file(&original_path).unwrap();
            let response = router.clone().oneshot(selected(SHARED, "original")).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "messaging");
            check_error(response, StatusCode::LOCKED, "ATTACHMENT_NOT_AVAILABLE").await;
            std::fs::write(&original_path, ORIGINAL).unwrap();
            sqlx::raw_sql(
                "UPDATE attachments SET source_state='scanning' WHERE id='mounted-message-source';
                 UPDATE attachments SET source_state='available',legal_hold=1 WHERE id='mounted-message-source';"
            ).execute(db).await.unwrap();
            sqlx::raw_sql(
                r#"UPDATE company_package_grants SET state='draining',version=2
                     WHERE company_id='company' AND package_id='work-messages';
                   INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                     SELECT 'mounted-message-grant-draining',company_id,package_id,'fixture-a','fixture',
                       (SELECT after_json FROM company_package_grant_events WHERE id='mounted-message-grant-work-messages'),
                       jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                         'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),1
                     FROM company_package_grants WHERE company_id='company' AND package_id='work-messages';"#,
            ).execute(db).await.unwrap();
            for (variant, media, disposition, expected) in [
                ("original", "image/png", "attachment; filename*=UTF-8''message%20proof.png", ORIGINAL),
                ("preview", "image/webp", "inline; filename*=UTF-8''preview-message%20proof.png", PREVIEW),
            ] {
                for route in [DIRECT, SHARED] {
                    let mut read = selected(route, variant);
                    let attachment = if route == DIRECT { "mounted-message-source" } else { "forged-source" };
                    read.headers_mut().insert("x-erpx-messaging-attachment-id",
                        axum::http::HeaderValue::from_static(attachment));
                    let response = router.clone().oneshot(read).await.unwrap();
                    let status = response.status();
                    let headers = response.headers().clone();
                    let body = to_bytes(response.into_body(), 65536).await.unwrap();
                    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
                    assert_eq!(body.as_ref(), expected);
                    assert_eq!(headers.get(OWNER_HEADER).map(|value| value.to_str().unwrap()),
                        (route == SHARED).then_some("messaging"));
                    assert_eq!(headers["content-type"], media);
                    assert_eq!(headers["content-disposition"], disposition);
                    assert_eq!(headers["cache-control"], "private, no-store");
                    assert_eq!(headers["x-content-type-options"], "nosniff");
                    assert_eq!(headers["accept-ranges"], "none");
                    assert_eq!(headers.contains_key("content-security-policy"), variant == "preview");
                }
            }
            let audit_count = || sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM attachment_access_events WHERE link_id='mounted-message-link'"
            ).fetch_one(db);
            assert_eq!(audit_count().await.unwrap(), 5);
            sqlx::query("DELETE FROM messaging_room_members WHERE room_id='mounted-room'")
                .execute(db).await.unwrap();
            sqlx::raw_sql(
                "CREATE FUNCTION revoke_mounted_message_assignment() RETURNS trigger LANGUAGE plpgsql AS $$
                 BEGIN UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='finance-fixture-a'; RETURN NEW; END $$;
                 CREATE CONSTRAINT TRIGGER revoke_mounted_message_assignment
                 AFTER INSERT ON attachment_access_events DEFERRABLE INITIALLY DEFERRED
                 FOR EACH ROW WHEN (NEW.link_id='mounted-message-link' AND NEW.outcome='denied')
                 EXECUTE FUNCTION revoke_mounted_message_assignment();"
            ).execute(db).await.unwrap();
            let response = router.clone().oneshot(selected(SHARED, "original")).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "messaging");
            check_error(response, StatusCode::CONFLICT, "ATTACHMENT_FILE_READ_CHANGED").await;
            assert_eq!(audit_count().await.unwrap(), 5);
            let assignment: (Option<i64>, i64) = sqlx::query_as(
                "SELECT revoked_at,version FROM assignments WHERE id='finance-fixture-a'"
            ).fetch_one(db).await.unwrap();
            assert_eq!(assignment, (None, 3));
            sqlx::raw_sql(
                "DROP TRIGGER revoke_mounted_message_assignment ON attachment_access_events;
                 DROP FUNCTION revoke_mounted_message_assignment();"
            ).execute(db).await.unwrap();
            let response = router.clone().oneshot(selected(SHARED, "original")).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "messaging");
            check_error(response, StatusCode::NOT_FOUND, "CHAT_NOT_FOUND").await;
            sqlx::query("INSERT INTO messaging_room_members(room_id,user_id) VALUES('mounted-room','fixture-a')")
                .execute(db).await.unwrap();
            std::fs::remove_file(&original_path).unwrap();
            let response = router.clone().oneshot(selected(SHARED, "original")).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "messaging");
            check_error(response, StatusCode::SERVICE_UNAVAILABLE, "FILE_UNAVAILABLE").await;
            std::fs::write(&original_path, ORIGINAL).unwrap();
            let denials: Vec<String> = sqlx::query_scalar(
                "SELECT reason FROM attachment_access_events WHERE link_id='mounted-message-link'
                 AND outcome='denied' AND actor_id='fixture-a' ORDER BY reason"
            ).fetch_all(db).await.unwrap();
            assert_eq!(denials, ["ATTACHMENT_NOT_AVAILABLE", "CHAT_NOT_FOUND", "FILE_UNAVAILABLE"]);
            assert_eq!(audit_count().await.unwrap(), 7);

            sqlx::raw_sql(
                "CREATE FUNCTION mutate_mounted_message_room() RETURNS trigger LANGUAGE plpgsql AS $$
                 BEGIN UPDATE messaging_rooms SET name='Changed room' WHERE id='mounted-room'; RETURN NEW; END $$;
                 CREATE CONSTRAINT TRIGGER mutate_mounted_message_room
                 AFTER INSERT ON attachment_access_events DEFERRABLE INITIALLY DEFERRED
                 FOR EACH ROW WHEN (NEW.link_id='mounted-message-link')
                 EXECUTE FUNCTION mutate_mounted_message_room();"
            ).execute(db).await.unwrap();
            check_error(router.clone().oneshot(selected(SHARED, "original")).await.unwrap(),
                StatusCode::CONFLICT, "MESSAGING_FILE_READ_CHANGED").await;
            std::fs::remove_file(&original_path).unwrap();
            check_error(router.clone().oneshot(selected(SHARED, "original")).await.unwrap(),
                StatusCode::CONFLICT, "MESSAGING_FILE_READ_CHANGED").await;
            assert_eq!(audit_count().await.unwrap(), 7);
            let room: String = sqlx::query_scalar("SELECT name FROM messaging_rooms WHERE id='mounted-room'")
                .fetch_one(db).await.unwrap();
            assert_eq!(room, "Original room");
            sqlx::raw_sql(
                "DROP TRIGGER mutate_mounted_message_room ON attachment_access_events;
                 DROP FUNCTION mutate_mounted_message_room();"
            ).execute(db).await.unwrap();
            std::fs::write(&original_path, ORIGINAL).unwrap();
            let recovered = router.clone().oneshot(selected(SHARED, "original")).await.unwrap();
            assert_eq!(recovered.status(), StatusCode::OK);
            assert_eq!(recovered.headers()[OWNER_HEADER], "messaging");
            assert_eq!(to_bytes(recovered.into_body(), 65536).await.unwrap().as_ref(), ORIGINAL);
            assert_eq!(audit_count().await.unwrap(), 8);
            let held: (i64, Option<i64>) = sqlx::query_as(
                "SELECT legal_hold,revoked_at FROM attachments WHERE id='mounted-message-source'"
            ).fetch_one(db).await.unwrap();
            assert_eq!(held, (1, None));
            sqlx::query(
                "UPDATE attachment_links SET state='withdrawn',withdrawn_by=created_by,
                 withdrawn_at=1,withdrawal_reason='Fixture committed withdrawal' WHERE id='mounted-message-link'"
            ).execute(db).await.unwrap();
            let withdrawn = router.clone().oneshot(selected(SHARED, "original")).await.unwrap();
            assert_eq!(withdrawn.headers()[OWNER_HEADER], "messaging");
            check_error(withdrawn, StatusCode::NOT_FOUND, "ATTACHMENT_LINK_NOT_FOUND").await;
            let after_withdrawal = audit_count().await.unwrap();
            sqlx::query("UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='finance-fixture-a'")
                .execute(db).await.unwrap();
            let revoked = router.clone().oneshot(selected(SHARED, "original")).await.unwrap();
            assert!(matches!(revoked.status(), StatusCode::FORBIDDEN | StatusCode::CONFLICT));
            assert!(revoked.headers().get(OWNER_HEADER).is_none());
            assert_eq!(audit_count().await.unwrap(), after_withdrawal);


        }).await;
    }).await;
}

#[cfg(feature = "files-scan-worker")]
#[tokio::test]
async fn mounted_messaging_file_validates_signed_selection_and_history_purchase() {
    use serde_json::json;
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::DirBuilderExt;

    account::with_system(|system| async move {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        system.scenario.clock.0.store(now, std::sync::atomic::Ordering::SeqCst);
        let prepared = finance_facts::setup_with_finance(system, false).await;
        let db = prepared.system.holdings[0].raw();
        sqlx::raw_sql(r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
                 VALUES('*','mounted_messaging_reader','Messaging reader fixture',false,1,'active'),
                   ('*','mounted_messaging_writer','Messaging writer fixture',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,
                 grantable_json,scopes_json,created_by,created_at)
                 VALUES('*','mounted_messaging_reader',1,'["records.read","module.collaboration.read"]',
                   '[]','["holding"]','fixture-a',0),
                       ('*','mounted_messaging_writer',1,'["records.read","records.write","module.collaboration.read"]',
                   '[]','["holding"]','fixture-a',0);
               UPDATE assignments SET role='mounted_messaging_reader',modules_json='["collaboration"]'
                 WHERE id='finance-fixture-b';
               UPDATE assignments SET role='mounted_messaging_writer',modules_json='["collaboration"]'
                 WHERE id='finance-fixture-a';"#).execute(db).await.unwrap();
        let root = tempfile::tempdir().unwrap();
        let objects = root.path().join("objects");
        let compute = root.path().join("compute");
        std::fs::DirBuilder::new().mode(0o700).create(&objects).unwrap();
        std::fs::DirBuilder::new().mode(0o700).create(&compute).unwrap();
        const DATA: &[u8] = b"heading\nfixture\n";
        const KEY: &str = "native-messaging-file-object";
        const VERSION: &str = "00000000-0000-0000-0000-000000000001";
        let checksum = hex::encode(Sha256::digest(DATA));
        let directory = objects.join(hex::encode(Sha256::digest(KEY.as_bytes())));
        std::fs::DirBuilder::new().mode(0o700).create(&directory).unwrap();
        std::fs::write(directory.join(VERSION), DATA).unwrap();
        std::fs::write(directory.join("current.json"), serde_json::to_vec(&json!({
            "key": KEY, "version": VERSION, "size": DATA.len(), "etag": checksum,
        })).unwrap()).unwrap();
        sqlx::raw_sql(r#"
            INSERT INTO messaging_rooms(id,company_id,kind,name,owner_id,version,last_seq,created_at)
            VALUES('native-file-room','company','group','Fixture room','fixture-a',1,1,0);
            INSERT INTO messaging_room_members(room_id,user_id)
            VALUES('native-file-room','fixture-a'),('native-file-room','fixture-b');
            INSERT INTO messaging_messages(id,room_id,seq,sender_id,sender_name,body,created_at)
            VALUES('native-file-message','native-file-room',1,'fixture-a','Maker','Published',1);
            INSERT INTO upload_intents(id,company_id,owner_type,owner_id,purpose,original_name,media_type,
                declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at)
            VALUES('native-file-upload','company','messaging_room','native-file-room','message_attachment',
                'fixture.csv','text/csv',16,'native-file-staging','ready','fixture-a',4102444800000,0,0);
            INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,component_ref,
                purpose_key,expected_target_version,policy_version,classification,audience_json,
                state,created_by,created_at,updated_at,bound_at,bound_command_id)
            VALUES('native-file-set','company','messaging_room','native-file-room','message','native-file',
                'message_attachment',1,1,'confidential','{}','bound','fixture-a',0,0,1,'native-fixture-bind');
        "#).execute(db).await.unwrap();
        sqlx::query(r#"
            INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,
                original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,
                detected_media_type,source_state,scanned_at,scanner_definition_at)
            VALUES('native-file-source','native-file-upload','messaging_room','native-file-room','message_attachment',
                $1,1,'fixture.csv','text/csv',$2,$3,'fixture-a',0,'company','text/csv','available',$4,$4)
        "#).bind(KEY).bind(DATA.len() as i64).bind(&checksum).bind(now).execute(db).await.unwrap();
        sqlx::query(r#"
            INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,
                expires_at,bound_at,binding_type,binding_id)
            VALUES('native-file-link','native-file-set','native-file-source','bound','fixture-a',0,
                4102444800000,1,'message_attachment','native-file-room')
        "#).execute(db).await.unwrap();
        sqlx::query(r#"
            INSERT INTO messaging_files(id,room_id,created_by,original_name,media_type,bytes,
                object_key,checksum,created_at,attachment_set_id,attachment_link_id,attachment_source_id)
            VALUES('native-file','native-file-room','fixture-a','fixture.csv','text/csv',$1,$2,$3,0,
                'native-file-set','native-file-link','native-file-source')
        "#).bind(DATA.len() as i64).bind(KEY).bind(&checksum).execute(db).await.unwrap();

        let provider = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} required"));
        let mut config = document(&prepared.system).await;
        config["operationsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldServiceReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldAttachmentLinks"] = json!([{"holdingId":"h001","mode":"enabled"}]);
        config["fieldAttachmentBinds"] = json!([{"holdingId":"h001","mode":"enabled"}]);
        config["fieldFilesPolicy"] = json!({"mode":"enabled","uploadsFrozen":false});
        config["fieldFilesProviders"] = json!({"targets":[{
            "holdingId":"h001", "companyId":"company", "filesBinding":"HOLDING_H001_FILES",
            "filesRoot":objects, "temporaryRoot":compute, "previewBinary":provider("ERPX_FILES_PREVIEW_BIN"),
            "heifConvert":provider("ERPX_HEIF_CONVERT"), "pdftoppm":provider("ERPX_PDFTOPPM_BIN"),
            "clamavSocket":provider("ERPX_CLAMD_SOCKET"), "clamavDatabaseDirectory":provider("ERPX_CLAMAV_DATABASE_DIR"),
            "maximumDefinitionAgeMs":604800000, "commandTimeoutMs":5000, "scanTimeoutMs":30000,
            "concurrentScans":1
        }]});
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            prepared.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let file_read = |id: &str, revision: &str, signer: Option<bool>| {
                let reviewer = signer == Some(true);
                let mut request = Request::get(format!("/api/v1/holdings/acme/messaging/files/{id}"))
                    .header("host", "acme.example.test")
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", if reviewer {"finance-fixture-b"} else {"finance-fixture-a"})
                    .header("x-erpx-context-revision", revision)
                    .header("x-erpx-context-assignment-version", "3");
                if signer.is_some() {
                    let token = if reviewer { &prepared.reviewer_token } else { &prepared.maker_token };
                    request = request.header("cookie", format!("__Host-erpx-product={}", token.expose()));
                }
                request.body(Body::empty()).unwrap()
            };
            let mark = |key, revision, seq| {
                let (mut parts, _) = file_read("native-file", revision, Some(true)).into_parts();
                parts.method = axum::http::Method::POST;
                parts.uri = "/api/v1/holdings/acme/messaging/rooms/native-file-room/read".parse().unwrap();
                parts.headers.insert("origin", "https://acme.example.test".parse().unwrap());
                parts.headers.insert("content-type", "application/json".parse().unwrap());
                parts.headers.insert("idempotency-key", axum::http::HeaderValue::from_static(key));
                Request::from_parts(parts, Body::from(json!({"seq":seq}).to_string()))
            };
            let team = |key, revision, name: &str| {
                let (mut parts, _) = file_read("missing", revision, Some(false)).into_parts();
                parts.method = axum::http::Method::POST;
                parts.uri = "/api/v1/holdings/acme/messaging/teams".parse().unwrap();
                parts.headers.insert("origin", "https://acme.example.test".parse().unwrap());
                parts.headers.insert("content-type", "application/json".parse().unwrap());
                parts.headers.insert("idempotency-key", axum::http::HeaderValue::from_static(key));
                Request::from_parts(parts, Body::from(json!({"name":name,"members":["fixture-b"]}).to_string()))
            };
            let check = |request: Request<Body>, status: StatusCode, code: &'static str| {
                let router = router.clone();
                async move {
                    let response = router.oneshot(request).await.unwrap();
                    let actual = response.status();
                    let body = to_bytes(response.into_body(), 8192).await.unwrap();
                    assert_eq!(actual, status, "{}", String::from_utf8_lossy(&body));
                    let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
                    assert_eq!(value["error"]["code"], code);
                }
            };
            if std::env::var("ERPX_APPS_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced") {
                check(file_read("missing", "7", Some(false)), StatusCode::FORBIDDEN, "PACKAGE_REQUIRED").await;
                check(mark("reader-no-purchase", "7", 1), StatusCode::FORBIDDEN, "PACKAGE_REQUIRED").await;
                check(team("missing-purchase", "7", "No purchase"), StatusCode::FORBIDDEN, "PACKAGE_REQUIRED").await;
            }
            check(file_read("missing", "6", Some(false)), StatusCode::CONFLICT, "WORK_CONTEXT_CHANGED").await;
            let mut partial = file_read("missing", "7", Some(false));
            partial.headers_mut().remove("x-erpx-context-assignment-version");
            check(partial, StatusCode::CONFLICT, "WORK_CONTEXT_CHANGED").await;
            assert_eq!(router.clone().oneshot(file_read("missing", "bad-revision", None)).await.unwrap().status(),
                StatusCode::UNAUTHORIZED);
            sqlx::raw_sql(
                r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,
                     starts_at,version,reason,evidence,updated_at)
                   VALUES('company','work',1,'active',0,1,'Messaging history fixture','Synthetic evidence',0),
                         ('company','work-messages',1,'active',0,1,'Messaging history fixture','Synthetic evidence',0);
                   INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,
                     before_json,after_json,created_at)
                   SELECT 'mounted-message-grant-'||package_id,company_id,package_id,'fixture-a','fixture',NULL,
                     jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                      'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                   FROM company_package_grants WHERE company_id='company' AND package_id IN ('work','work-messages');"#,
            ).execute(db).await.unwrap();
            check(file_read("missing", "7", Some(false)), StatusCode::NOT_FOUND, "MESSAGING_FILE_NOT_FOUND").await;
            let read = |reviewer| {
                let router = router.clone();
                let request = file_read("native-file", "7", Some(reviewer));
                async move {
                    let response = router.oneshot(request).await.unwrap();
                    let status = response.status();
                    let body = to_bytes(response.into_body(), 8192).await.unwrap();
                    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
                    assert_eq!(body.as_ref(), DATA);
                }
            };
            check(mark("reader-stale", "6", 1), StatusCode::CONFLICT, "WORK_CONTEXT_CHANGED").await;
            let advance = |key, seq| {
                let router = router.clone();
                let request = mark(key, "7", seq);
                async move {
                    let response = router.oneshot(request).await.unwrap();
                    let status = response.status();
                    let body = to_bytes(response.into_body(), 8192).await.unwrap();
                    assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
                }
            };
            let new_team = router.clone().oneshot(team("new-team", "7", "Original team")).await.unwrap();
            let status = new_team.status();
            let body = to_bytes(new_team.into_body(), 8192).await.unwrap();
            assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
            let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(value["data"]["id"], "team-new-team");
            assert_eq!(value["data"]["status"], "created");
            check(team("stale-team", "6", "Stale"), StatusCode::CONFLICT, "WORK_CONTEXT_CHANGED").await;
            sqlx::raw_sql(r#"
                INSERT INTO messaging_teams(id,company_id,name,owner_id,created_at)
                VALUES('team-legacy-create','company','Legacy team','fixture-a',0);
                INSERT INTO messaging_rooms(id,company_id,kind,name,owner_id,team_id,created_at)
                VALUES('general-legacy-create','company','channel','General','fixture-a','team-legacy-create',0);
            "#).execute(db).await.unwrap();
            {
                use erpx_platform_shared_server::public::{AssignmentId, CompanyId, UserId};
                use erpx_workflow_server::public::commands::{CommandActor, CommandField, CommandJson, WorkAuthority, command_fingerprint};
                let session = sqlx::query_scalar::<_, String>(
                    "SELECT session_id FROM active_work_contexts WHERE assignment_id='finance-fixture-a'"
                ).fetch_one(db).await.unwrap();
                let actor = CommandActor {
                    user_id: UserId::new("fixture-a").unwrap(),
                    assignment_id: AssignmentId::new("finance-fixture-a").unwrap(),
                    role: "mounted_messaging_writer".into(),
                    company_id: CompanyId::new("company").unwrap(),
                    branch_id: CommandField::Null,
                    department_id: CommandField::Null,
                    authority: CommandField::Value(WorkAuthority { session_id:session, revision:7, assignment_version:3 }),
                    iam: CommandField::Omitted,
                    assignment_scope_kind: "holding".into(),
                    assignment_scope_node_id: None,
                };
                let input = CommandJson::parse(r#"{"name":"Legacy team","members":["fixture-b"]}"#).unwrap();
                let hash = command_fingerprint(&actor, "messaging.team-create", "team-legacy-create", &input).unwrap();
                sqlx::query(r#"INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json)
                    VALUES('legacy-create','messaging.team-create','fixture-a',$1,'team-legacy-create',
                      '{"id":"team-legacy-create","roomId":"general-legacy-create"}',1,'{"companyId":"company"}')"#)
                    .bind(hash).execute(db).await.unwrap();
            }
            advance("reader-first", 25).await;
            sqlx::raw_sql(r#"
                UPDATE company_package_grants SET state='draining',version=2
                WHERE company_id='company' AND package_id='work-messages';
                INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,
                    before_json,after_json,created_at)
                SELECT 'mounted-marker-grant-draining',company_id,package_id,'fixture-a','fixture',
                    (SELECT after_json FROM company_package_grant_events WHERE id='mounted-message-grant-work-messages'),
                    jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                      'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),1
                FROM company_package_grants WHERE company_id='company' AND package_id='work-messages';
            "#).execute(db).await.unwrap();
            advance("reader-lower", 0).await;
            for (key, name) in [("legacy-create", "Legacy team"), ("new-team", "Original team")] {
                let response = router.clone().oneshot(team(key, "7", name)).await.unwrap();
                let status = response.status();
                let body = to_bytes(response.into_body(), 8192).await.unwrap();
                assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
                let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(value["data"]["id"], format!("team-{key}"));
            }
            check(team("legacy-create", "7", "Changed"), StatusCode::CONFLICT, "IDEMPOTENCY_CONFLICT").await;
            if std::env::var("ERPX_APPS_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced") {
                check(team("draining-create", "7", "No new team"), StatusCode::FORBIDDEN, "PACKAGE_DRAINING").await;
            }

            let marker = || sqlx::query_scalar::<_, i64>(
                "SELECT seq FROM messaging_reads WHERE room_id='native-file-room' AND user_id='fixture-b'"
            ).fetch_one(db);
            assert_eq!(marker().await.unwrap(), 1);
            read(false).await;
            check(file_read("native-file", "7", Some(true)), StatusCode::NOT_FOUND, "MESSAGING_FILE_NOT_FOUND").await;
            sqlx::query("UPDATE messaging_files SET message_id='native-file-message' WHERE id='native-file'")
                .execute(db).await.unwrap();
            read(true).await;
            sqlx::query("DELETE FROM messaging_room_members WHERE room_id='native-file-room' AND user_id='fixture-b'")
                .execute(db).await.unwrap();
            check(file_read("native-file", "7", Some(true)), StatusCode::NOT_FOUND, "CHAT_NOT_FOUND").await;
            check(mark("reader-first", "7", 25), StatusCode::NOT_FOUND, "CHAT_NOT_FOUND").await;
            sqlx::raw_sql(r#"
                INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
                VALUES('native-file-branch','branch','native-file-branch','Branch','company','company','native-file-branch','active'),
                    ('native-file-dept','department','native-file-dept','Former department','native-file-branch','company','native-file-branch','active'),
                    ('native-file-other','department','native-file-other','Current department','native-file-branch','company','native-file-branch','active');
                INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)
                VALUES('native-file-person','fixture-b','company','Member','TH','active','fixture-a',0,0);
                INSERT INTO hr_engagements(id,person_id,company_id,branch_id,department_id,worker_type,employment_type,
                    status,start_date,job_title,currency,created_by,created_at,updated_at)
                VALUES('native-file-engagement','native-file-person','company','native-file-branch','native-file-dept',
                    'employee','salaried','active','2020-01-01','Member','THB','fixture-a',0,0);
                INSERT INTO messaging_teams(id,company_id,name,owner_id,created_at,organization_managed)
                VALUES('native-file-team','company','Organization','fixture-a',0,true);
                UPDATE messaging_rooms SET kind='channel',team_id='native-file-team',organization_node_id='native-file-dept'
                WHERE id='native-file-room';
            "#).execute(db).await.unwrap();
            read(true).await;
            sqlx::raw_sql(r#"
                UPDATE hr_engagements SET department_id='native-file-other' WHERE id='native-file-engagement';
                INSERT INTO messaging_room_members(room_id,user_id) VALUES('native-file-room','fixture-b');
            "#).execute(db).await.unwrap();
            check(file_read("native-file", "7", Some(true)), StatusCode::NOT_FOUND, "CHAT_NOT_FOUND").await;
            let allowed: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM attachment_access_events WHERE link_id='native-file-link' AND outcome='allowed'"
            ).fetch_one(db).await.unwrap();
            assert_eq!(allowed, 3);

        }).await;
    }).await;
}

#[cfg(feature = "files-scan-worker")]
#[tokio::test]
async fn mounted_shared_supplier_bill_content_reads_verified_bytes_and_audits() {
    use erpx_files_server::public::malware_scanner::{ClamAvConfig, ClamAvScanner, MalwareVerdict};
    use erpx_platform_shared_server::public::Clock;
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use std::{os::unix::fs::DirBuilderExt, path::PathBuf, time::Duration};

    const ORIGINAL: &[u8] = include_bytes!("../../../fixtures/files/preview/png-alpha.input");
    const PREVIEW: &[u8] = include_bytes!("../../../fixtures/files/preview/png-alpha.webp");
    const VERSION: &str = "00000000-0000-0000-0000-000000000001";
    const ORIGINAL_KEY: &str = "mounted-bill-original";
    const PREVIEW_KEY: &str = "mounted-bill-preview";

    account::with_system(|system| async move {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        system.scenario.clock.0.store(now, std::sync::atomic::Ordering::SeqCst);
        let prepared = finance_facts::setup_with_finance(system, false).await;
        let db = prepared.system.holdings[0].raw();
        let clock = &prepared.system.scenario.clock;
        let root = tempfile::tempdir().unwrap();
        let objects = root.path().join("objects");
        let compute = root.path().join("compute");
        std::fs::DirBuilder::new().mode(0o700).create(&objects).unwrap();
        std::fs::DirBuilder::new().mode(0o700).create(&compute).unwrap();
        let required = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} required"));
        let socket = required("ERPX_CLAMD_SOCKET");
        let definitions = required("ERPX_CLAMAV_DATABASE_DIR");
        let scanner = ClamAvScanner::new(ClamAvConfig {
            socket: PathBuf::from(&socket),
            database_directory: PathBuf::from(&definitions),
            maximum_definition_age: Duration::from_secs(7 * 86400),
            command_timeout: Duration::from_secs(5),
            scan_timeout: Duration::from_secs(30),
            concurrent_scans: 1,
        }).unwrap();
        let put = |key: &str, bytes: &[u8]| {
            let directory = objects.join(hex::encode(Sha256::digest(key.as_bytes())));
            std::fs::DirBuilder::new().mode(0o700).create(&directory).unwrap();
            let path = directory.join(VERSION);
            std::fs::write(&path, bytes).unwrap();
            std::fs::write(
                directory.join("current.json"),
                serde_json::to_vec(&json!({
                    "key":key, "version":VERSION, "size":bytes.len(),
                    "etag":hex::encode(Sha256::digest(bytes)),
                })).unwrap(),
            ).unwrap();
            path
        };
        let original_scan = scanner.scan(ORIGINAL, clock.as_ref()).await.unwrap();
        let preview_scan = scanner.scan(PREVIEW, clock.as_ref()).await.unwrap();
        assert_eq!(original_scan.verdict, MalwareVerdict::Clean);
        assert_eq!(preview_scan.verdict, MalwareVerdict::Clean);
        let original_path = put(ORIGINAL_KEY, ORIGINAL);
        put(PREVIEW_KEY, PREVIEW);

        sqlx::raw_sql(
            r#"INSERT INTO finance_parties(id,company_id,kind,code,name,currency,created_at,updated_at)
                 VALUES('mounted-bill-supplier','company','supplier','BILL-SUP','Fixture supplier','THB',0,0);
               INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,
                 due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,
                 debit_account_id,credit_account_id,source_type,created_by,created_at,updated_at)
                 VALUES('mounted-bill','company','mounted-bill-supplier','payable','MOUNTED-BILL',
                   '2026-01-02','2026-02-01','THB',100,0,100,100,'cash','sales','manual','fixture-a',0,0);
               INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,purpose_key,
                 expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at)
                 VALUES('mounted-bill-set','company','supplier_bill','mounted-bill','record','invoice_document',
                   1,1,'confidential','{}','draft','fixture-a',0,0),
                   ('mounted-foreign-bill-set','foreign','supplier_bill','mounted-bill','record','invoice_document',
                   1,1,'confidential','{}','draft','fixture-a',0,0),
                   ('mounted-generic-file-set','company','asset','mounted-asset','record','manual',
                   1,1,'internal','{}','draft','fixture-a',0,0);
               INSERT INTO attachment_links(id,set_id,state,created_by,created_at,expires_at)
                 VALUES('mounted-foreign-bill-link','mounted-foreign-bill-set','draft','fixture-a',0,4102444800000),
                       ('mounted-generic-file-link','mounted-generic-file-set','draft','fixture-a',0,4102444800000);"#,
        ).execute(db).await.unwrap();
        sqlx::query(
            "INSERT INTO upload_intents(id,company_id,owner_type,owner_id,purpose,original_name,media_type,
              declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at)
             VALUES('mounted-bill-upload','company','supplier_bill','mounted-bill','invoice_document',
               'supplier proof.png','image/png',$1,'mounted-bill-staging','ready','fixture-a',4102444800000,0,0)",
        ).bind(ORIGINAL.len() as i64).execute(db).await.unwrap();
        sqlx::query(
            "INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,
              original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,
              source_state,scanned_at,scanner_definition_at,preview_object_key,preview_bytes,preview_checksum_sha256,preview_media_type)
             VALUES('mounted-bill-source','mounted-bill-upload','supplier_bill','mounted-bill','invoice_document',
               $1,1,'supplier proof.png','image/png',$2,$3,'fixture-a',0,'company','image/png',
               'available',$4,$5,$6,$7,$8,'image/webp')",
        )
        .bind(ORIGINAL_KEY).bind(ORIGINAL.len() as i64).bind(hex::encode(Sha256::digest(ORIGINAL)))
        .bind(clock.now().get()).bind(original_scan.readiness.definition_updated_at.get())
        .bind(PREVIEW_KEY).bind(PREVIEW.len() as i64).bind(hex::encode(Sha256::digest(PREVIEW)))
        .execute(db).await.unwrap();
        sqlx::query(
            "INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at)
             VALUES('mounted-bill-link','mounted-bill-set','mounted-bill-source','draft','fixture-a',0,4102444800000)",
        ).execute(db).await.unwrap();

        let mut config = document(&prepared.system).await;
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldServiceReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldAttachmentLinks"] = json!([{"holdingId":"h001","mode":"enabled"}]);
        config["fieldAttachmentBinds"] = json!([{"holdingId":"h001","mode":"enabled"}]);
        config["fieldFilesPolicy"] = json!({"mode":"enabled","uploadsFrozen":false});
        config["fieldFilesProviders"] = json!({"targets":[{
            "holdingId":"h001", "companyId":"company", "filesBinding":"HOLDING_H001_FILES",
            "filesRoot":objects, "temporaryRoot":compute, "previewBinary":required("ERPX_FILES_PREVIEW_BIN"),
            "heifConvert":required("ERPX_HEIF_CONVERT"), "pdftoppm":required("ERPX_PDFTOPPM_BIN"),
            "clamavSocket":socket, "clamavDatabaseDirectory":definitions,
            "maximumDefinitionAgeMs":604800000, "commandTimeoutMs":5000, "scanTimeoutMs":30000,
            "concurrentScans":1
        }]});
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            const DIRECT: &str = "shared-supplier-bill-content";
            const SHARED: &str = "shared-link-content";
            const OWNER_HEADER: &str = "x-erpx-link-content-owner";
            let request = |route: &str, link: &str, variant: &str, revision: &str, authenticated: bool, public: bool| {
                let mut request = Request::builder()
                    .uri(format!("/api/v1/holdings/acme/attachment-links/{link}/{route}?variant={variant}"))
                    .header("host", "acme.example.test")
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", "finance-fixture-a")
                    .header("x-erpx-context-revision", revision)
                    .header("x-erpx-context-assignment-version", "3");
                if authenticated {
                    request = request.header("cookie", format!("__Host-erpx-product={}", prepared.maker_token.expose()));
                }
                if public {
                    request = request.header("x-erpx-api-transport", "public");
                }
                request.body(Body::empty()).unwrap()
            };
            let get = |route: &str, link: &str, variant: &str, revision: &str, authenticated: bool, public: bool| {
                router.clone().oneshot(request(route, link, variant, revision, authenticated, public))
            };
            async fn read_error(response: axum::response::Response) -> (StatusCode, Value) {
                let status = response.status();
                let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
                (status, serde_json::from_slice(&bytes).unwrap())
            }
            for (link, status) in [("mounted-foreign-bill-link", StatusCode::NO_CONTENT),
                ("mounted-generic-file-link", StatusCode::NO_CONTENT)] {
                assert_eq!(get(DIRECT, link, "original", "7", true, false).await.unwrap().status(), status);
            }
            let generic = get(SHARED, "mounted-generic-file-link", "original", "7", true, false).await.unwrap();
            assert_eq!(generic.status(), StatusCode::NO_CONTENT);
            assert!(generic.headers().get(OWNER_HEADER).is_none());
            for link in ["mounted-foreign-bill-link", "mounted-missing-bill-link"] {
                let hidden = get(SHARED, link, "original", "7", true, false).await.unwrap();
                assert_eq!(hidden.status(), StatusCode::NO_CONTENT, "{link}");
                assert!(hidden.headers().get(OWNER_HEADER).is_none());
            }
            for (revision, signed, public, status) in [
                ("6", true, false, StatusCode::CONFLICT),
                ("7", false, false, StatusCode::UNAUTHORIZED),
                ("7", true, true, StatusCode::NOT_FOUND),
            ] {
                for route in [DIRECT, SHARED] {
                    let response = get(route, "mounted-bill-link", "original", revision, signed, public).await.unwrap();
                    assert_eq!(response.status(), status, "{route}/{revision}/{signed}/{public}");
                    assert!(response.headers().get(OWNER_HEADER).is_none());
                }
            }
            let mut disabled = request(SHARED, "mounted-bill-link", "original", "7", true, false);
            disabled.headers_mut().insert(
                "x-erpx-supplier-bill-link-disabled",
                axum::http::HeaderValue::from_static("1"),
            );
            let response = router.clone().oneshot(disabled).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "supplier-bill");
            let (status, body) = read_error(response).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
            assert_eq!(body["error"]["code"], "ATTACHMENTS_DISABLED");
            let mut moved_link = request(DIRECT, "mounted-bill-link", "original", "7", true, false);
            moved_link.headers_mut().insert(
                "x-erpx-supplier-bill-attachment-id",
                axum::http::HeaderValue::from_static("mismatched-attachment-id"),
            );
            let response = router.clone().oneshot(moved_link).await.unwrap();
            assert!(response.headers().get(OWNER_HEADER).is_none());
            let (status, body) = read_error(response).await;
            assert_eq!(status, StatusCode::CONFLICT, "{body}");
            assert_eq!(body["error"]["code"], "SUPPLIER_BILL_FILE_READ_CHANGED");

            let enforced = std::env::var("ERPX_FINANCE_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced");
            if enforced {
                for route in [DIRECT, SHARED] {
                    let response = get(route, "mounted-bill-link", "original", "7", true, false).await.unwrap();
                    assert_eq!(
                        response.headers().get(OWNER_HEADER).map(|value| value.to_str().unwrap()),
                        (route == SHARED).then_some("supplier-bill"),
                    );
                    let (status, body) = read_error(response).await;
                    assert_eq!(status, StatusCode::FORBIDDEN, "{route}: {body}");
                    assert_eq!(body["error"]["code"], "PACKAGE_REQUIRED");
                }
            }

            sqlx::raw_sql(
                r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,
                     starts_at,version,reason,evidence,updated_at)
                   VALUES('company','finance',1,'active',0,1,'File history fixture','Synthetic evidence',0);
                   INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,
                     before_json,after_json,created_at)
                   SELECT 'mounted-bill-finance-grant',company_id,package_id,'fixture-a','fixture',NULL,
                     jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                      'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                   FROM company_package_grants WHERE company_id='company' AND package_id='finance';"#,
            ).execute(db).await.unwrap();
            for (variant, media, disposition, expected) in [
                ("original", "image/png", "attachment; filename*=UTF-8''supplier%20proof.png", ORIGINAL),
                ("preview", "image/webp", "inline; filename*=UTF-8''preview-supplier%20proof.png", PREVIEW),
            ] {
                for route in [DIRECT, SHARED] {
                    let mut read = request(route, "mounted-bill-link", variant, "7", true, false);
                    if route == SHARED {
                        read.headers_mut().insert(
                            "x-erpx-supplier-bill-attachment-id",
                            axum::http::HeaderValue::from_static("mismatched-attachment-id"),
                        );
                    }
                    let response = router.clone().oneshot(read).await.unwrap();
                    let status = response.status();
                    let headers = response.headers().clone();
                    let body = to_bytes(response.into_body(), 65536).await.unwrap();
                    assert_eq!(status, StatusCode::OK, "{variant}: {}", String::from_utf8_lossy(&body));
                    assert_eq!(
                        headers.get(OWNER_HEADER).map(|value| value.to_str().unwrap()),
                        (route == SHARED).then_some("supplier-bill"),
                    );
                    assert_eq!(headers["content-type"], media);
                    assert_eq!(headers["content-disposition"], disposition);
                    assert_eq!(headers["cache-control"], "private, no-store");
                    assert_eq!(headers["accept-ranges"], "none");
                    assert_eq!(headers["x-content-type-options"], "nosniff");
                    assert!(headers.get("x-erpx-checksum-sha256").is_none());
                    assert_eq!(body.as_ref(), expected);
                }
            }

            std::fs::write(&original_path, vec![0; ORIGINAL.len()]).unwrap();
            let response = get(SHARED, "mounted-bill-link", "original", "7", true, false).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "supplier-bill");
            let (status, body) = read_error(response).await;
            assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "{body}");
            assert_eq!(body["error"]["code"], "FILE_UNAVAILABLE");
            std::fs::write(&original_path, ORIGINAL).unwrap();

            let audit = || sqlx::query_as::<_, (String, String, Option<String>)>(
                "SELECT variant,outcome,reason FROM attachment_access_events
                 WHERE link_id='mounted-bill-link' AND actor_id='fixture-a' ORDER BY variant,outcome,reason",
            ).fetch_all(db);
            let before = audit().await.unwrap();
            let mut expected = vec![
                ("original".into(), "allowed".into(), None),
                ("original".into(), "allowed".into(), None),
                ("original".into(), "denied".into(), Some("FILE_UNAVAILABLE".into())),
                ("preview".into(), "allowed".into(), None),
                ("preview".into(), "allowed".into(), None),
            ];
            if enforced {
                expected.extend(std::iter::repeat_n(
                    ("original".into(), "denied".into(), Some("PACKAGE_REQUIRED".into())),
                    2,
                ));
            }
            expected.sort();
            assert_eq!(before, expected);
            sqlx::raw_sql(
                r#"CREATE FUNCTION mounted_bill_file_source_change() RETURNS trigger LANGUAGE plpgsql AS $$
                    BEGIN
                      UPDATE finance_invoices SET version=version+1 WHERE id='mounted-bill';
                      RETURN NEW;
                    END $$;
                   CREATE CONSTRAINT TRIGGER mounted_bill_file_source_change
                    AFTER INSERT ON attachment_access_events DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
                    WHEN (NEW.link_id='mounted-bill-link' AND NEW.outcome='allowed')
                    EXECUTE FUNCTION mounted_bill_file_source_change();"#,
            ).execute(db).await.unwrap();
            let response = get(SHARED, "mounted-bill-link", "original", "7", true, false).await.unwrap();
            assert_eq!(response.headers()[OWNER_HEADER], "supplier-bill");
            let (status, body) = read_error(response).await;
            assert_eq!(status, StatusCode::CONFLICT, "{body}");
            assert_eq!(body["error"]["code"], "SUPPLIER_BILL_FILE_READ_CHANGED");
            assert_eq!(audit().await.unwrap(), before);
            let version: i64 = sqlx::query_scalar("SELECT version FROM finance_invoices WHERE id='mounted-bill'")
                .fetch_one(db).await.unwrap();
            assert_eq!(version, 1);

            sqlx::raw_sql(
                "DROP TRIGGER mounted_bill_file_source_change ON attachment_access_events;
                 DROP FUNCTION mounted_bill_file_source_change();",
            ).execute(db).await.unwrap();

            use erpx_commercial_server::public::purchases::current_package_catalogue;
            use erpx_finance_server::public::supplier_bill::SupplierBillPostInput;
            use erpx_platform_composition::finance_journal_detail::{
                FinanceJournalDetailService, FinanceJournalReadConfiguration,
            };
            use erpx_platform_composition::finance_journal_review::FinanceJournalEnvironment;
            use erpx_platform_shared_server::public::{CommandKey, CompanyId, HoldingId};

            const AP_KEY: &str = "mounted-retained-purchase-original";
            put(AP_KEY, ORIGINAL);
            prepared.create("mounted-retained-goods", false).await.unwrap();
            prepared.review(
                "journal-mounted-retained-goods",
                "mounted-retained-goods-post",
                finance_facts::post(),
            ).await.unwrap();
            sqlx::raw_sql(
                r#"INSERT INTO finance_accounts(id,company_id,chart_id,code,name,category,currency,control_kind,
                    is_control,created_at,updated_at)
                    VALUES('mounted-bill-ap','company','chart','2100','Payables','liability','THB','payable',1,0,0),
                          ('mounted-bill-clearing','company','chart','2150','Receipt clearing','liability','THB','none',0,0,0);
                   INSERT INTO commerce_orders(id,company_id,kind,number,party_id,currency,order_date,
                     due_date,subtotal_minor,tax_minor,state,version,created_by,created_at,updated_at)
                   VALUES('mounted-purchase-order','company','purchase','MOUNTED-PO','mounted-bill-supplier',
                     'THB','2026-01-02','2026-02-01',100,0,'fulfilled',1,'fixture-a',0,0);
                   INSERT INTO commerce_fulfillments(id,order_id,number,fulfillment_date,created_by,
                     created_at,journal_id,invoice_id,version,completion_kind,completion_note)
                   VALUES('mounted-purchase-receipt','mounted-purchase-order','MOUNTED-GR','2026-01-05',
                     'fixture-a',0,'journal-mounted-retained-goods',NULL,1,'goods','');
                   INSERT INTO finance_invoices(id,company_id,party_id,kind,invoice_number,invoice_date,
                     due_date,currency,subtotal_minor,tax_minor,total_minor,outstanding_minor,
                     debit_account_id,credit_account_id,source_type,source_id,source_version,status,
                     version,line_revision,line_mode,created_by,created_at,updated_at)
                   VALUES('mounted-purchase-bill','company','mounted-bill-supplier','payable','MOUNTED-PURCHASE-AP',
                     '2026-01-02','2026-02-01','THB',100,0,100,100,'mounted-bill-clearing','mounted-bill-ap',
                     'commerce_fulfillment','mounted-purchase-receipt',2,'draft',1,1,'whole_document','fixture-a',0,0);
                   UPDATE commerce_fulfillments SET invoice_id='mounted-purchase-bill',version=version+1
                     WHERE id='mounted-purchase-receipt';
                   INSERT INTO money_transaction_snapshots(company_id,source_type,source_id,amount_kind,
                     transaction_date,currency,currency_scale,amount_units,usd_units,captured_at)
                   VALUES('company','finance_invoice','mounted-purchase-bill','draft:v1','2026-01-02','THB',2,100,100,0);
                   INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,component_ref,
                     purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,
                     state,created_by,created_at,updated_at)
                   VALUES('mounted-purchase-set','company','supplier_bill','mounted-purchase-bill','action','invoice-review',
                     'bill_match_support',1,1,'confidential','{}',1,10,'draft','fixture-a',0,0);
                   INSERT INTO upload_intents(id,company_id,owner_type,owner_id,purpose,original_name,media_type,
                     declared_bytes,actual_bytes,checksum_sha256,staging_key,final_key,status,created_by,expires_at,created_at,updated_at)
                   SELECT 'mounted-purchase-upload','company','supplier_bill','mounted-purchase-bill','bill_match_support',
                     original_name,media_type,bytes,bytes,checksum_sha256,'mounted-purchase-staging',
                     'mounted-retained-purchase-original','ready','fixture-a',4102444800000,0,0
                   FROM attachments WHERE id='mounted-bill-source';
                   INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,
                     original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,
                     detected_media_type,source_state,scanned_at,scanner_definition_at)
                   SELECT 'mounted-purchase-source','mounted-purchase-upload','supplier_bill','mounted-purchase-bill',
                     'bill_match_support','mounted-retained-purchase-original',1,original_name,media_type,bytes,
                     checksum_sha256,'fixture-a',0,'company',detected_media_type,'available',scanned_at,scanner_definition_at
                   FROM attachments WHERE id='mounted-bill-source';
                   INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at)
                   VALUES('mounted-purchase-link','mounted-purchase-set','mounted-purchase-source','draft','fixture-a',0,4102444800000);"#,
            ).execute(db).await.unwrap();

            let service = FinanceJournalDetailService::new(
                prepared.authorizer.clone(),
                FinanceJournalReadConfiguration::new(
                    FinanceJournalEnvironment::Development,
                    HoldingId::new("h001").unwrap(),
                    CompanyId::new("company").unwrap(),
                    Arc::new(current_package_catalogue().unwrap()),
                ).unwrap(),
                clock.clone(),
            );
            let review_selection = prepared.reviewer_selection.clone();
            let posted = service.post_supplier_bill(
                "acme.example.test", prepared.reviewer.clone(), move || Ok(review_selection),
                CommandKey::new("mounted-retained-purchase-post").unwrap(), "mounted-purchase-bill".into(),
                SupplierBillPostInput {
                    period_id:"period".into(), entry_date:"2026-01-10".into(), expected_version:Some(1),
                    fx_rate:None, attachment_set_ids:vec!["mounted-purchase-set".into()],
                    fx_gain_account_id:None, fx_loss_account_id:None,
                },
            ).await.unwrap();
            assert_eq!(posted.data.status, "posted");
            sqlx::query("UPDATE attachments SET legal_hold=1 WHERE id='mounted-purchase-source'")
                .execute(db).await.unwrap();

            // Apply fixture package transitions with the same durable before/after
            // evidence the native purchase reader consumes.
            let transition = |package: &'static str, state: &'static str| async move {
                let mut tx = db.begin().await.unwrap();
                let prior: Value = sqlx::query_scalar(
                    "SELECT jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',
                       package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,
                       'reason',reason,'evidence',evidence)
                     FROM company_package_grants WHERE company_id='company' AND package_id=$1",
                ).bind(package).fetch_one(&mut *tx).await.unwrap();
                sqlx::query("UPDATE company_package_grants SET state=$2,version=version+1 WHERE company_id='company' AND package_id=$1")
                    .bind(package).bind(state).execute(&mut *tx).await.unwrap();
                sqlx::query(
                    "INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,
                       before_json,after_json,created_at)
                     SELECT 'mounted-bill-'||package_id||'-'||state,company_id,package_id,'fixture-a','fixture',$2,
                       jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                         'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                     FROM company_package_grants WHERE company_id='company' AND package_id=$1",
                ).bind(package).bind(prior).execute(&mut *tx).await.unwrap();
                tx.commit().await.unwrap();
            };
            transition("finance", "draining").await;
            let standalone = get(SHARED, "mounted-bill-link", "original", "7", true, false).await.unwrap();
            assert_eq!(standalone.status(), StatusCode::OK);
            assert_eq!(to_bytes(standalone.into_body(), 65536).await.unwrap().as_ref(), ORIGINAL);
            put("mounted-bill-tax-original", ORIGINAL);
            put("mounted-bill-tax-preview", PREVIEW);
            sqlx::raw_sql(
                r#"INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,purpose_key,
                     expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at)
                   VALUES('mounted-tax-set','company','supplier_bill','mounted-bill','record','tax_document',
                     1,1,'confidential','{}','draft','fixture-a',0,0);
                   INSERT INTO upload_intents(id,company_id,owner_type,owner_id,purpose,original_name,media_type,
                     declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at)
                   SELECT 'mounted-tax-upload-'||f.id,'company','supplier_bill','mounted-bill','tax_document',
                     original_name,media_type,bytes,'mounted-tax-staging-'||f.id,f.status,'fixture-a',4102444800000,0,0
                   FROM attachments CROSS JOIN (VALUES('ready','ready'),('pending','uploaded')) f(id,status)
                   WHERE attachments.id='mounted-bill-source';
                   INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,
                     media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,
                     source_state,scanned_at,scanner_definition_at,preview_object_key,preview_bytes,preview_checksum_sha256,preview_media_type)
                   SELECT 'mounted-tax-source-'||f.id,'mounted-tax-upload-'||f.id,'supplier_bill','mounted-bill','tax_document',
                     f.object_key,1,original_name,media_type,bytes,checksum_sha256,'fixture-a',0,'company',detected_media_type,
                     f.state,CASE WHEN f.state='available' THEN scanned_at END,
                     CASE WHEN f.state='available' THEN scanner_definition_at END,
                     CASE WHEN f.state='available' THEN 'mounted-bill-tax-preview' END,
                     CASE WHEN f.state='available' THEN preview_bytes END,
                     CASE WHEN f.state='available' THEN preview_checksum_sha256 END,
                     CASE WHEN f.state='available' THEN preview_media_type END
                   FROM attachments CROSS JOIN (VALUES
                     ('ready','mounted-bill-tax-original','available'),
                     ('pending','mounted-bill-tax-quarantine','quarantined')
                   ) f(id,object_key,state) WHERE attachments.id='mounted-bill-source';
                   INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at)
                   VALUES('mounted-tax-link','mounted-tax-set','mounted-tax-source-ready','draft','fixture-a',0,4102444800000),
                         ('mounted-tax-pending-link','mounted-tax-set','mounted-tax-source-pending','draft','fixture-a',0,4102444800000);"#,
            ).execute(db).await.unwrap();
            for (variant, exact) in [("original", ORIGINAL), ("preview", PREVIEW)] {
                let tax = get(SHARED, "mounted-tax-link", variant, "7", true, false).await.unwrap();
                assert_eq!(tax.status(), StatusCode::OK);
                assert_eq!(tax.headers()[OWNER_HEADER], "supplier-bill");
                assert_eq!(to_bytes(tax.into_body(), 65536).await.unwrap().as_ref(), exact);
            }
            let pending = get(SHARED, "mounted-tax-pending-link", "original", "7", true, false).await.unwrap();
            assert_eq!(pending.headers()[OWNER_HEADER], "supplier-bill");
            let (status, body) = read_error(pending).await;
            assert_eq!(status, StatusCode::LOCKED, "{body}");
            assert_eq!(body["error"]["code"], "ATTACHMENT_NOT_AVAILABLE");
            let pending_audit: Vec<(String, Option<String>)> = sqlx::query_as(
                "SELECT outcome,reason FROM attachment_access_events WHERE link_id='mounted-tax-pending-link'",
            ).fetch_all(db).await.unwrap();
            assert_eq!(pending_audit, [("denied".into(), Some("ATTACHMENT_NOT_AVAILABLE".into()))]);
            transition("finance", "inactive").await;
            sqlx::raw_sql(
                r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,
                     starts_at,version,reason,evidence,updated_at)
                   VALUES('company','supply',1,'active',0,1,'Purchase History fixture','Synthetic evidence',0);
                   INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,
                     before_json,after_json,created_at)
                   SELECT 'mounted-bill-supply',company_id,package_id,'fixture-a','fixture',NULL,
                     jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                      'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                   FROM company_package_grants WHERE company_id='company' AND package_id='supply';"#,
            ).execute(db).await.unwrap();
            transition("supply", "draining").await;
            if enforced {
                let (status, body) = read_error(get(SHARED, "mounted-bill-link", "original", "7", true, false).await.unwrap()).await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
                assert_eq!(body["error"]["code"], "PACKAGE_REQUIRED");
            }
            sqlx::raw_sql(
                r#"CREATE FUNCTION mounted_purchase_snapshot_check() RETURNS trigger LANGUAGE plpgsql AS $$
                   BEGIN
                     IF NOT EXISTS(SELECT 1 FROM finance_invoices i JOIN attachment_sets s ON s.target_id=i.id
                       JOIN attachment_links l ON l.set_id=s.id WHERE l.id=NEW.link_id
                       AND i.status='posted' AND i.version=2 AND s.state='bound' AND l.state='bound') THEN
                       RAISE EXCEPTION 'SUPPLIER_BILL_FILE_STALE_FIRST_SNAPSHOT';
                     END IF;
                     RETURN NEW;
                   END $$;
                   CREATE CONSTRAINT TRIGGER mounted_purchase_snapshot_check AFTER INSERT ON attachment_access_events
                     DEFERRABLE INITIALLY DEFERRED FOR EACH ROW WHEN (NEW.link_id='mounted-purchase-link')
                     EXECUTE FUNCTION mounted_purchase_snapshot_check();"#,
            ).execute(db).await.unwrap();

            let purchases = || sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM attachment_access_events WHERE link_id='mounted-purchase-link' AND outcome='allowed'",
            ).fetch_one(db);
            for (fault, code) in [
                ("UPDATE commerce_orders SET due_date='2026-12-31' WHERE id='mounted-purchase-order'", "SUPPLIER_BILL_FILE_READ_CHANGED"),
                ("UPDATE finance_parties SET name='Deferred supplier edit' WHERE id='mounted-bill-supplier'", "SUPPLIER_BILL_FILE_READ_CHANGED"),
                ("UPDATE assignments SET revoked_at=1,version=version+1 WHERE id='finance-fixture-a'", "ATTACHMENT_FILE_READ_CHANGED"),
            ] {
                let change = format!(
                    "CREATE FUNCTION mounted_purchase_fault() RETURNS trigger LANGUAGE plpgsql AS $$
                     BEGIN {fault}; RETURN NEW; END $$;
                     CREATE CONSTRAINT TRIGGER mounted_purchase_fault AFTER INSERT ON attachment_access_events
                     DEFERRABLE INITIALLY DEFERRED FOR EACH ROW
                     WHEN (NEW.link_id='mounted-purchase-link' AND NEW.outcome='allowed')
                     EXECUTE FUNCTION mounted_purchase_fault();"
                );
                // The trigger body is selected from the three fixed fixture edits above.
                sqlx::raw_sql(sqlx::AssertSqlSafe(change)).execute(db).await.unwrap();
                let response = get(SHARED, "mounted-purchase-link", "original", "7", true, false).await.unwrap();
                assert_eq!(response.headers()[OWNER_HEADER], "supplier-bill");
                let (status, body) = read_error(response).await;
                assert_eq!(status, StatusCode::CONFLICT, "{fault}: {body}");
                assert_eq!(body["error"]["code"], code, "{fault}");
                assert_eq!(purchases().await.unwrap(), 0);
                sqlx::raw_sql(
                    "DROP TRIGGER mounted_purchase_fault ON attachment_access_events; DROP FUNCTION mounted_purchase_fault();",
                ).execute(db).await.unwrap();
            }
            let sources: (String, String, Option<i64>, i64) = sqlx::query_as(
                "SELECT o.due_date,p.name,a.revoked_at,a.version FROM commerce_orders o
                 JOIN finance_parties p ON p.id=o.party_id CROSS JOIN assignments a
                 WHERE o.id='mounted-purchase-order' AND a.id='finance-fixture-a'",
            ).fetch_one(db).await.unwrap();
            assert_eq!(sources, ("2026-02-01".into(), "Fixture supplier".into(), None, 3));
            let retained = get(SHARED, "mounted-purchase-link", "original", "7", true, false).await.unwrap();
            assert_eq!(retained.status(), StatusCode::OK);
            assert_eq!(retained.headers()[OWNER_HEADER], "supplier-bill");
            assert_eq!(to_bytes(retained.into_body(), 65536).await.unwrap().as_ref(), ORIGINAL);
            assert_eq!(purchases().await.unwrap(), 1);
            let hold: (i64, Option<i64>) = sqlx::query_as(
                "SELECT legal_hold,revoked_at FROM attachments WHERE id='mounted-purchase-source'",
            ).fetch_one(db).await.unwrap();
            assert_eq!(hold, (1, None));

            sqlx::query("UPDATE assignments SET revoked_at=$1,version=version+1 WHERE id='finance-fixture-a'")
                .bind(now).execute(db).await.unwrap();
            let revoked = get(SHARED, "mounted-purchase-link", "original", "7", true, false).await.unwrap();
            assert_eq!(revoked.status(), StatusCode::CONFLICT);
            assert!(revoked.headers().get(OWNER_HEADER).is_none());
            let (_, revoked) = read_error(revoked).await;
            assert!(revoked.get("error").is_some());
            assert_eq!(purchases().await.unwrap(), 1);
        }).await;
    }).await;
}

#[cfg(feature = "files-scan-worker")]
#[tokio::test]
async fn mounted_shared_project_attachment_reads_verified_local_bytes_and_audit() {
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::DirBuilderExt;

    const ORIGINAL: &[u8] = b"%PDF-synthetic-original";
    const PREVIEW: &[u8] = b"\x89PNG\r\n\x1a\nsynthetic-preview";
    const VERSION: &str = "00000000-0000-0000-0000-000000000001";
    const ORIGINAL_KEY: &str = "mounted-project-original";
    const PREVIEW_KEY: &str = "mounted-project-preview";

    account::with_system(|system| async move {
        let wall = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        system.scenario.clock.0.store(wall, std::sync::atomic::Ordering::SeqCst);
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let db = &prepared.system.holdings[0];
        let root = tempfile::tempdir().unwrap();
        let objects = root.path().join("objects");
        let compute = root.path().join("compute");
        std::fs::DirBuilder::new().mode(0o700).create(&objects).unwrap();
        std::fs::DirBuilder::new().mode(0o700).create(&compute).unwrap();
        for (key, body) in [(ORIGINAL_KEY, ORIGINAL), (PREVIEW_KEY, PREVIEW)] {
            let directory = objects.join(hex::encode(Sha256::digest(key.as_bytes())));
            std::fs::DirBuilder::new().mode(0o700).create(&directory).unwrap();
            std::fs::write(directory.join(VERSION), body).unwrap();
            std::fs::write(
                directory.join("current.json"),
                serde_json::to_vec(&json!({
                    "key": key, "version": VERSION, "size": body.len(),
                    "etag": hex::encode(Sha256::digest(body))
                })).unwrap(),
            ).unwrap();
        }
        sqlx::raw_sql(
            r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
                 VALUES('company','project-content-staff','Project content reader',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
                 VALUES('company','project-content-staff',1,'["records.read","module.projects.read"]','[]','["holding"]','fixture-a',0);
               UPDATE assignments SET role='project-content-staff',modules_json='["projects"]'
                 WHERE id IN ('finance-fixture-a','finance-fixture-b');
               INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)
                 VALUES('project-content-person','fixture-a','company','Fixture owner','TH','active','fixture-a',0,0);
               INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at)
                 VALUES('project-content-engagement','project-content-person','company','employee','salaried','active','2020-01-01','Project owner','THB','fixture-a',0,0);
               INSERT INTO staff_projects(id,company_id,title,description,owner_user_id,version,created_at,updated_at,lifecycle_status)
                 VALUES('mounted-project','company','Project','Project','fixture-a',3,0,0,'active');
               INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,state,created_by,created_at,updated_at)
                 VALUES('mounted-local-project-set','company','project','mounted-project','record','project_document',3,1,'internal','[]','draft','fixture-a',0,0),
                       ('mounted-foreign-project-set','foreign','project','foreign-project','record','project_document',3,1,'internal','[]','draft','fixture-a',0,0);
               INSERT INTO attachment_links(id,set_id,state,created_by,created_at,expires_at)
                 VALUES('mounted-foreign-project-link','mounted-foreign-project-set','draft','fixture-a',0,4102444800000);"#,
        )
        .execute(db.raw()).await.unwrap();
        sqlx::query(
            "INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,staging_key,status,created_by,expires_at,created_at,updated_at)
             VALUES('mounted-project-upload','project','mounted-project','project_document','project plan.pdf','application/pdf',$1,'staging','ready','fixture-a',4102444800000,0,0)",
        )
        .bind(ORIGINAL.len() as i64)
        .execute(db.raw()).await.unwrap();
        sqlx::query(
            "INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,source_state,scanned_at,scanner_definition_at,preview_object_key,preview_bytes,preview_checksum_sha256,preview_media_type)
             VALUES('mounted-project-attachment','mounted-project-upload','project','mounted-project','project_document',$1,1,'project plan.pdf','application/pdf',$2,$3,'fixture-a',0,'company','application/pdf','available',1,1,$4,$5,$6,'image/png')",
        )
        .bind(ORIGINAL_KEY)
        .bind(ORIGINAL.len() as i64)
        .bind(hex::encode(Sha256::digest(ORIGINAL)))
        .bind(PREVIEW_KEY)
        .bind(PREVIEW.len() as i64)
        .bind(hex::encode(Sha256::digest(PREVIEW)))
        .execute(db.raw()).await.unwrap();
        sqlx::query(
            "INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at)
             VALUES('mounted-local-project-link','mounted-local-project-set','mounted-project-attachment','draft','fixture-a',0,4102444800000)",
        )
        .execute(db.raw()).await.unwrap();

        let mut config = document(&prepared.system).await;
        config["operationsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldServiceReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldAttachmentLinks"] = json!([{"holdingId":"h001","mode":"enabled"}]);
        config["fieldAttachmentBinds"] = json!([{"holdingId":"h001","mode":"enabled"}]);
        config["fieldFilesPolicy"] = json!({"mode":"enabled","uploadsFrozen":false});
        let required = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} required"));
        config["fieldFilesProviders"] = json!({"targets":[{
            "holdingId":"h001",
            "companyId":"company",
            "filesBinding":"HOLDING_H001_FILES",
            "filesRoot":objects,
            "temporaryRoot":compute,
            "previewBinary":required("ERPX_FILES_PREVIEW_BIN"),
            "heifConvert":required("ERPX_HEIF_CONVERT"),
            "pdftoppm":required("ERPX_PDFTOPPM_BIN"),
            "clamavSocket":required("ERPX_CLAMD_SOCKET"),
            "clamavDatabaseDirectory":required("ERPX_CLAMAV_DATABASE_DIR"),
            "maximumDefinitionAgeMs":604800000,
            "commandTimeoutMs":5000,
            "scanTimeoutMs":30000,
            "concurrentScans":1
        }]});
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            prepared.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let get = |link: &str, variant: &str, reviewer: bool, public: bool, missing: bool| {
                let (token, assignment) = if reviewer {
                    (&prepared.reviewer_token, "finance-fixture-b")
                } else {
                    (&prepared.maker_token, "finance-fixture-a")
                };
                let mut request = Request::builder()
                    .uri(format!("/api/v1/holdings/acme/attachment-links/{link}/shared-project-content?variant={variant}"))
                    .header("host", "acme.example.test")
                    .header("cookie", format!("__Host-erpx-product={}", token.expose()))
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", assignment)
                    .header("x-erpx-context-revision", "7")
                    .header("x-erpx-context-assignment-version", "3");
                if public {
                    request = request.header("x-erpx-api-transport", "public");
                }
                if missing {
                    request = request.header("x-erpx-project-context-missing", "1");
                }
                router.clone().oneshot(request.body(Body::empty()).unwrap())
            };
            async fn error_code(response: axum::response::Response) -> (StatusCode, Value) {
                let status = response.status();
                let body: Value = serde_json::from_slice(
                    &to_bytes(response.into_body(), 32768).await.unwrap(),
                ).unwrap();
                (status, body["error"]["code"].clone())
            }

            let link = "mounted-local-project-link";
            for (variant, media, disposition, csp, expected) in [
                ("original", "application/pdf", "attachment; filename*=UTF-8''project%20plan.pdf", None, ORIGINAL),
                ("preview", "image/png", "inline; filename*=UTF-8''project%20plan.pdf", Some("sandbox; default-src 'none'"), PREVIEW),
            ] {
                let response = get(link, variant, false, false, false).await.unwrap();
                let status = response.status();
                let headers = response.headers().clone();
                let bytes = to_bytes(response.into_body(), 32768).await.unwrap();
                assert_eq!(status, StatusCode::OK, "{variant}: {}", String::from_utf8_lossy(&bytes));
                assert_eq!(bytes.as_ref(), expected);
                assert_eq!(headers["content-type"], media);
                assert_eq!(headers["content-disposition"], disposition);
                assert_eq!(headers["cache-control"], "private, no-store");
                assert_eq!(headers["x-content-type-options"], "nosniff");
                assert_eq!(headers["accept-ranges"], "none");
                assert_eq!(headers.get("content-security-policy").map(|value| value.to_str().unwrap()), csp);
            }

            for other in ["mounted-foreign-project-link", "missing-project-content-link"] {
                for missing in [false, true] {
                    let response = get(other, "original", false, false, missing).await.unwrap();
                    assert_eq!(response.status(), StatusCode::NO_CONTENT, "{other}");
                    assert!(to_bytes(response.into_body(), 32768).await.unwrap().is_empty());
                }
            }
            for (reviewer, public, missing, expected, code) in [
                (false, true, false, StatusCode::NOT_FOUND, "NOT_FOUND"),
                (false, false, true, StatusCode::CONFLICT, "WORK_CONTEXT_CHANGED"),
                (true, false, false, StatusCode::CONFLICT, "STAFF_LINK_REQUIRED"),
            ] {
                let response = get(link, "original", reviewer, public, missing).await.unwrap();
                assert_eq!(error_code(response).await, (expected, json!(code)));
            }

            let preview_file = objects.join(hex::encode(Sha256::digest(PREVIEW_KEY.as_bytes()))).join(VERSION);
            std::fs::write(preview_file, b"corrupt").unwrap();
            let corrupt = get(link, "preview", false, false, false).await.unwrap();
            assert_eq!(error_code(corrupt).await, (StatusCode::SERVICE_UNAVAILABLE, json!("FILE_ORIGINAL_STORAGE")));

            sqlx::query("UPDATE hr_engagements SET status='suspended' WHERE id='project-content-engagement'")
                .execute(db.raw()).await.unwrap();
            let denied = get(link, "original", false, false, false).await.unwrap();
            assert_eq!(error_code(denied).await, (StatusCode::CONFLICT, json!("STAFF_LINK_REQUIRED")));

            let audit: Vec<(String, String, String, String)> = sqlx::query_as(
                "SELECT variant,actor_id,company_id,attachment_id FROM attachment_access_events
                 WHERE link_id=$1 AND outcome='allowed' ORDER BY variant",
            )
            .bind(link)
            .fetch_all(db.raw()).await.unwrap();
            assert_eq!(audit, vec![
                ("original".into(), "fixture-a".into(), "company".into(), "mounted-project-attachment".into()),
                ("preview".into(), "fixture-a".into(), "company".into(), "mounted-project-attachment".into()),
            ]);
        })
        .await;
    })
    .await;
}

#[cfg(feature = "files-scan-worker")]
async fn verify_mounted_specialized_content(
    router: axum::Router,
    db: &sqlx::PgPool,
    request: impl Fn(&str, &str, &str, &str, Body) -> Request<Body>,
    owner: &str,
    owner_path: &str,
    link: &str,
    original: &[u8],
) {
    let shared = format!("/api/v1/holdings/acme/attachment-links/{link}/shared-link-content");
    let audit = |variant| {
        sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM attachment_access_events WHERE company_id='company' AND
             link_id=$1 AND variant=$2 AND outcome='allowed'",
        )
        .bind(link)
        .bind(variant)
        .fetch_one(db)
    };
    for (variant, media_type) in [("original", "image/png"), ("preview", "image/webp")] {
        let before = audit(variant).await.unwrap();
        let exact = format!(
            "/api/v1/holdings/acme/{owner_path}/attachment-links/{link}/content?variant={variant}"
        );
        let alias = format!("{shared}?variant={variant}");
        let direct = router
            .clone()
            .oneshot(request("GET", &exact, "", "", Body::empty()))
            .await
            .unwrap();
        let proxied = router
            .clone()
            .oneshot(request("GET", &alias, "", "", Body::empty()))
            .await
            .unwrap();
        assert_eq!(direct.status(), StatusCode::OK, "{owner}/{variant}");
        assert_eq!(proxied.status(), direct.status(), "{owner}/{variant}");
        assert_eq!(proxied.headers()["x-erpx-link-content-owner"], owner);
        assert_eq!(proxied.headers()["content-type"], media_type);
        assert!(
            proxied.headers()["cache-control"]
                .to_str()
                .unwrap()
                .split(',')
                .any(|directive| directive.trim() == "no-store")
        );
        assert_eq!(proxied.headers()["x-content-type-options"], "nosniff");
        for header in [
            "x-erpx-checksum-sha256",
            "content-type",
            "content-length",
            "content-disposition",
            "cache-control",
            "x-content-type-options",
        ] {
            assert_eq!(
                proxied.headers().get(header),
                direct.headers().get(header),
                "{owner}/{variant}: {header}"
            );
        }
        let direct = to_bytes(direct.into_body(), 2 * 1024 * 1024).await.unwrap();
        let proxied = to_bytes(proxied.into_body(), 2 * 1024 * 1024)
            .await
            .unwrap();
        assert_eq!(proxied, direct);
        assert_eq!(audit(variant).await.unwrap(), before + 2);
        if variant == "original" {
            assert_eq!(proxied.as_ref(), original);
        } else {
            assert!(proxied.starts_with(b"RIFF"));
            assert_eq!(&proxied[8..12], b"WEBP");
        }
    }
    let before = audit("original").await.unwrap();
    for (header, value, status) in [
        ("x-erpx-api-transport", "public", StatusCode::NOT_FOUND),
        ("x-erpx-project-context-missing", "1", StatusCode::CONFLICT),
        ("x-erpx-context-revision", "8", StatusCode::CONFLICT),
    ] {
        let mut denied = request("GET", &shared, "", "", Body::empty());
        denied
            .headers_mut()
            .insert(header, axum::http::HeaderValue::from_static(value));
        assert_eq!(
            router.clone().oneshot(denied).await.unwrap().status(),
            status,
            "{owner}/{header}"
        );
    }
    assert_eq!(audit("original").await.unwrap(), before);
}

async fn exercise_mounted_files_withdraw(finance_provider: bool) {
    use serde_json::{Value, json};

    files_field_facts::account::with_system(move |system| async move {
        if finance_provider {
            let wall = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_millis() as i64;
            system.scenario.clock.0.store(wall, std::sync::atomic::Ordering::SeqCst);
        }
        let field = files_field_facts::setup_workspace(system).await;
        let real_journal = if finance_provider {
            let key = "public-files-withdraw-journal-origin";
            field.issue(key).await.unwrap();
            Some(field.journal(key).await)
        } else {
            None
        };
        let prepared = &field.review;
        let system = &prepared.system;
        let db = &system.holdings[0];
        sqlx::raw_sql(
            "INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
                VALUES('company','files-fixture-writer','Files fixture writer',false,1,'active');
             INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,
                                          scopes_json,created_by,created_at)
                VALUES('company','files-fixture-writer',1,'[\"records.read\",\"records.write\",\"module.finance.read\",\"finance.read\",\"finance.write\"]','[]',
                       '[\"holding\"]','fixture-a',0);
             INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)
                SELECT 'files-fixture-a',user_id,'files-fixture-writer','[\"files\",\"field_service\",\"finance\"]',company_id,valid_from,
                       valid_until,version,scope_kind FROM assignments WHERE id='finance-fixture-a';
             UPDATE active_work_contexts SET assignment_id='files-fixture-a',revision=9 WHERE user_id='fixture-a';
             INSERT INTO finance_journals(
                id,company_id,chart_id,period_id,journal_number,entry_date,currency,source_type,
                source_id,created_by,created_at,updated_at
             ) VALUES('http-withdraw-journal','company','chart','period','HWJ','2026-01-01','THB',
                      'field_service_parts','issue-order','fixture-a',0,0);
             INSERT INTO finance_invoices(
                id,company_id,party_id,kind,invoice_number,invoice_date,due_date,currency,
                subtotal_minor,tax_minor,total_minor,outstanding_minor,debit_account_id,credit_account_id,
                source_type,source_id,created_by,created_at,updated_at
             ) VALUES('http-withdraw-invoice','company','customer','receivable','HWI','2026-01-01',
                      '2026-01-02','THB',1,0,1,1,'cash','sales','field_service','issue-order',
                      'fixture-a',0,0);
             INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at)
                 VALUES('http-withdraw-payment-origin','finance.payment.create','fixture-a','fixture',
                        'http-withdraw-payment','{\"settlementInvoiceId\":\"http-withdraw-invoice\"}',0);
             INSERT INTO attachment_sets(
                 id,company_id,target_type,target_id,component_kind,purpose_key,expected_target_version,
                 policy_version,classification,audience_json,state,created_by,created_at,updated_at
             ) VALUES
                ('http-withdraw-generic-set','company','asset','asset-http-withdraw','record','manual',1,
                 1,'internal','{}','draft','fixture-a',0,0),
                ('http-withdraw-foreign-set','foreign','asset','asset-http-withdraw','record','manual',1,
                 1,'internal','{}','draft','fixture-a',0,0),
                ('http-owner-foreign-field-set','foreign','field_service_visit','issue-order','record','site_photo',3,
                 1,'internal','{}','draft','fixture-a',0,0),
                ('http-withdraw-field-set','company','field_service_visit','issue-order','record','site_photo',3,
                 1,'internal','{}','draft','fixture-a',0,0),
                ('http-withdraw-journal-set','company','finance_journal','http-withdraw-journal','record','receipt',1,
                 1,'internal','{}','draft','fixture-a',0,0),
                ('http-withdraw-payment-set','company','finance_payment','http-withdraw-payment','record','receipt',1,
                 1,'internal','{}','draft','fixture-a',0,0),
                ('http-bind-project-set','company','project','shared-project','record','project_document',1,
                 1,'internal','{}','draft','fixture-a',0,0);
             INSERT INTO attachment_links(id,set_id,state,created_by,created_at,expires_at)
                VALUES
                ('http-withdraw-generic','http-withdraw-generic-set','draft','fixture-a',0,4102444800000),
                ('http-withdraw-foreign','http-withdraw-foreign-set','draft','fixture-a',0,4102444800000),
                ('http-owner-foreign-field','http-owner-foreign-field-set','draft','fixture-a',0,4102444800000),
                ('http-withdraw-field','http-withdraw-field-set','draft','fixture-a',0,4102444800000),
                ('http-withdraw-journal','http-withdraw-journal-set','draft','fixture-a',0,4102444800000),
                ('http-withdraw-payment','http-withdraw-payment-set','draft','fixture-a',0,4102444800000);",
        )
        .execute(db.raw())
        .await
        .unwrap();

        let mut config = fixture::document(&system.control, &system.holdings).await;
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldServiceReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["fieldAttachmentLinks"] = json!([{"holdingId":"h001","mode":"enabled"}]);
        #[cfg(feature = "files-scan-worker")]
        let provider_root = if finance_provider {
            use std::os::unix::fs::DirBuilderExt;
            let root = tempfile::tempdir().unwrap();
            let objects = root.path().join("objects");
            let compute = root.path().join("compute");
            std::fs::DirBuilder::new().mode(0o700).create(&objects).unwrap();
            std::fs::DirBuilder::new().mode(0o700).create(&compute).unwrap();
            let required = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("{name} required"));
            config["fieldFilesProviders"] = json!({"targets":[{
                "holdingId":"h001",
                "companyId":"company",
                "filesBinding":"HOLDING_H001_FILES",
                "filesRoot":objects,
                "temporaryRoot":compute,
                "previewBinary":required("ERPX_FILES_PREVIEW_BIN"),
                "heifConvert":required("ERPX_HEIF_CONVERT"),
                "pdftoppm":required("ERPX_PDFTOPPM_BIN"),
                "clamavSocket":required("ERPX_CLAMD_SOCKET"),
                "clamavDatabaseDirectory":required("ERPX_CLAMAV_DATABASE_DIR"),
                "maximumDefinitionAgeMs":604800000,
                "commandTimeoutMs":5000,
                "scanTimeoutMs":30000,
                "concurrentScans":1
            }]});
            config["fieldFilesPolicy"] = json!({"mode":"enabled","uploadsFrozen":false});
            config["fieldAttachmentBinds"] = json!([{"holdingId":"h001","mode":"enabled"}]);
            Some(root)
        } else {
            None
        };
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let router = runtime.router();
        let send = |holding: &str,
                    link: &str,
                    signed: bool,
                    revision: &str,
                    key: Option<&str>,
                    reason: &str,
                    rendered: bool| {
            let mut request = Request::builder()
                .method("POST")
                .uri(format!("/api/v1/holdings/{holding}/attachment-links/{link}/withdraw"))
                .header("host", "acme.example.test")
                .header("origin", "https://acme.example.test")
                .header("content-type", "application/json")
                .header("x-erpx-api-transport", "public")
                .header("x-erpx-context-company", "company")
                .header("x-erpx-context-assignment", "files-fixture-a")
                .header("x-erpx-context-revision", revision)
                .header("x-erpx-context-assignment-version", "3");
            if signed {
                request = request.header(
                    "cookie",
                    format!("__Host-erpx-product={}; erpx_company_h001=company", prepared.maker_token.expose()),
                );
            }
            if let Some(key) = key {
                request = request.header("idempotency-key", key);
            }
            if rendered {
                request = request.header("x-erpx-withdraw-rendered", "1");
            }
            router.clone().oneshot(
                request
                    .body(Body::from(json!({"reason":reason}).to_string()))
                    .unwrap(),
            )
        };
        check_and_close(runtime, async {
            let owner = |holding: &str, link: &str, signed: bool, revision: &str, public: bool| {
                let mut request = Request::builder()
                    .uri(format!("/api/v1/holdings/{holding}/attachment-links/{link}/content-owner"))
                    .header("host", "acme.example.test")
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", "files-fixture-a")
                    .header("x-erpx-context-revision", revision)
                    .header("x-erpx-context-assignment-version", "3");
                if signed {
                    request = request.header(
                        "cookie",
                        format!("__Host-erpx-product={}", prepared.maker_token.expose()),
                    );
                }
                if public {
                    request = request.header("x-erpx-api-transport", "public");
                }
                router.clone().oneshot(request.body(Body::empty()).unwrap())
            };
            for (id, route) in [
                ("http-withdraw-journal", "financeJournal"),
                ("http-withdraw-payment", "financePayment"),
                ("http-withdraw-field", "field"),
                ("http-withdraw-generic", "generic"),
                // The selector delegates ordinary links to their existing reader,
                // which owns the indistinguishable missing/foreign denial.
                ("http-withdraw-foreign", "generic"),
                ("missing-content-link", "generic"),
            ] {
                let response = owner("acme", id, true, "9", false).await.unwrap();
                let status = response.status();
                let body: Value =
                    serde_json::from_slice(&to_bytes(response.into_body(), 32768).await.unwrap()).unwrap();
                assert_eq!(status, StatusCode::OK, "{id}: {body}");
                assert_eq!(body["data"], json!({"route":route}));
                assert_eq!(body["context"]["companyId"], "company");
                assert_eq!(body["context"]["assignmentId"], "files-fixture-a");
                assert_eq!(body["context"]["revision"], 9);
            }
            for (holding, link, signed, revision, public, expected) in [
                ("acme", "http-owner-foreign-field", true, "9", false, StatusCode::NOT_FOUND),
                ("northstar", "http-withdraw-generic", true, "9", false, StatusCode::NOT_FOUND),
                ("acme", "http-withdraw-generic", false, "9", false, StatusCode::UNAUTHORIZED),
                ("acme", "http-withdraw-generic", true, "8", false, StatusCode::CONFLICT),
                ("acme", "http-withdraw-generic", true, "9", true, StatusCode::NOT_FOUND),
            ] {
                let response = owner(holding, link, signed, revision, public).await.unwrap();
                let status = response.status();
                let body: Value =
                    serde_json::from_slice(&to_bytes(response.into_body(), 32768).await.unwrap()).unwrap();
                assert_eq!(status, expected, "{holding}/{link}: {body}");
                assert!(body.get("data").is_none(), "{body}");
            }

            let shared = |set_id: &str| {
                router.clone().oneshot(Request::builder()
                    .method("POST")
                    .uri(format!("/api/v1/holdings/acme/attachment-sets/{set_id}/shared-bind"))
                    .header("host", "acme.example.test")
                    .header("origin", "https://acme.example.test")
                    .header("content-type", "application/json")
                    .header("cookie", format!("__Host-erpx-product={}", prepared.maker_token.expose()))
                    .header("idempotency-key", "files-bind-owner-route")
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", "files-fixture-a")
                    .header("x-erpx-context-revision", "9")
                    .header("x-erpx-context-assignment-version", "3")
                    .body(Body::from(r#"{"expectedTargetVersion":1}"#)).unwrap())
            };
            for (id, route) in [
                ("http-withdraw-journal-set", "financeJournal"),
                ("http-withdraw-field-set", "field"),
                ("http-withdraw-generic-set", "generic"),
            ] {
                let response = shared(id).await.unwrap();
                let status = response.status();
                let bytes = to_bytes(response.into_body(), 32768).await.unwrap();
                assert_eq!(status, StatusCode::OK, "{id}: {}", String::from_utf8_lossy(&bytes));
                let body: Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(body["data"], json!({"kind":"retained","route":route,"compatibilityAdapter":false}));
            }
            let project = shared("http-bind-project-set").await.unwrap();
            assert_eq!(project.status(), StatusCode::SERVICE_UNAVAILABLE);
            let body: Value = serde_json::from_slice(&to_bytes(project.into_body(), 32768).await.unwrap()).unwrap();
            assert_eq!(body["error"]["code"], "NATIVE_PROJECTS_UNAVAILABLE");
            let payment = shared("http-withdraw-payment-set").await.unwrap();
            assert_eq!(payment.status(), StatusCode::SERVICE_UNAVAILABLE);
            let body: Value = serde_json::from_slice(&to_bytes(payment.into_body(), 32768).await.unwrap()).unwrap();
            assert_eq!(body["error"]["code"], "NATIVE_SERVICE_PAYMENT_REQUIRED");
            assert_eq!(body["error"]["message"], "Bind this evidence through the current payment confirmation.");

            let key = Some("files-withdraw:key-001");
            for (holding, link, signed, revision, key, expected) in [
                ("acme", "http-withdraw-generic", false, "9", key, StatusCode::UNAUTHORIZED),
                ("acme", "http-withdraw-generic", true, "8", key, StatusCode::CONFLICT),
                ("acme", "http-withdraw-generic", true, "9", None, StatusCode::UNPROCESSABLE_ENTITY),
                ("northstar", "http-withdraw-generic", true, "9", key, StatusCode::NOT_FOUND),
                ("acme", "http-withdraw-foreign", true, "9", key, StatusCode::NOT_FOUND),
                ("acme", "http-withdraw-field", true, "9", key, StatusCode::CONFLICT),
            ] {
                let response = send(holding, link, signed, revision, key, "Duplicate evidence", false).await.unwrap();
                let actual = response.status();
                let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
                assert_eq!(actual, expected, "{holding}/{link}: {}", String::from_utf8_lossy(&bytes));
            }

            let response = send("acme", "http-withdraw-generic", true, "9", key, "  x  ", false)
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
            let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
            let error: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(error["error"]["code"], "VALIDATION_FAILED");

            #[cfg(feature = "files-scan-worker")]
            if let Some(journal) = real_journal.as_ref() {
                use erpx_files_server::public::{
                    attachment_scan::{AttachmentScanRunOutcome, AttachmentScanScope},
                    malware_scanner::ClamAvConfig, preview::PreviewToolConfiguration,
                };
                use erpx_platform_composition::{
                    files_scan_native::{
                        NativeFilesScanConfiguration, NativeFilesScannerConfig,
                        assemble_native_field_files_scan,
                    },
                    files_system_scan::DevelopmentFilesScanConfiguration,
                };
                use erpx_platform_runtime_server::public::postgres::LeasedDevelopmentDatabase;
                use erpx_platform_shared_server::public::{CompanyId, HoldingId};
                use std::{collections::BTreeMap, path::PathBuf, time::Duration};

                let lease = |database: &Value, slot: &str| {
                    LeasedDevelopmentDatabase::parse_scoped(
                        database["url"].as_str().unwrap(),
                        database["leaseToken"].as_str().unwrap(),
                        slot,
                    ).unwrap()
                };
                let databases = DevelopmentFilesScanConfiguration::new(
                    lease(&config["control"], "control_db"),
                    config["holdings"].as_array().unwrap().iter().zip(["h001_db", "h002_db"]).map(|(holding, slot)| (
                        holding["writeBinding"].as_str().unwrap().to_owned(),
                        lease(&holding["database"], slot),
                    )).collect(),
                    files_field_facts::account::fixture::account::holding_registry(),
                    AttachmentScanScope {
                        holding_id: HoldingId::new("h001").unwrap(),
                        company_id: CompanyId::new("company").unwrap(),
                    },
                ).unwrap();
                let root = provider_root.as_ref().unwrap().path();
                let provider = |name: &str| PathBuf::from(std::env::var_os(name).unwrap());
                let worker = Box::pin(assemble_native_field_files_scan(
                    databases,
                    NativeFilesScanConfiguration {
                        files_roots: BTreeMap::from([("HOLDING_H001_FILES".into(), root.join("objects"))]),
                        temporary_root: root.join("compute"),
                        preview_binary: provider("ERPX_FILES_PREVIEW_BIN"),
                        preview_tools: PreviewToolConfiguration::new(
                            &provider("ERPX_HEIF_CONVERT"), &provider("ERPX_PDFTOPPM_BIN"),
                        ).unwrap(),
                        scanner: NativeFilesScannerConfig::Clamd(ClamAvConfig {
                            socket: provider("ERPX_CLAMD_SOCKET"),
                            database_directory: provider("ERPX_CLAMAV_DATABASE_DIR"),
                            maximum_definition_age: Duration::from_secs(7 * 86400),
                            command_timeout: Duration::from_secs(5),
                            scan_timeout: Duration::from_secs(30),
                            concurrent_scans: 1,
                        }),
                    },
                    system.scenario.clock.clone(),
                )).await.unwrap();
                let version: i64 = sqlx::query_scalar("SELECT version FROM finance_journals WHERE id=$1")
                    .bind(journal)
                    .fetch_one(db.raw())
                    .await
                    .unwrap();
                let request = |method: &str, path: &str, key: &str, media: &str, body: Body| {
                    Request::builder()
                        .method(method)
                        .uri(path)
                        .header("host", "acme.example.test")
                        .header("origin", "https://acme.example.test")
                        .header("content-type", media)
                        .header("cookie", format!("__Host-erpx-product={}; erpx_company_h001=company", prepared.maker_token.expose()))
                        .header("x-erpx-context-company", "company")
                        .header("x-erpx-context-assignment", "files-fixture-a")
                        .header("x-erpx-context-revision", "9")
                        .header("x-erpx-context-assignment-version", "3")
                        .header("idempotency-key", key)
                        .body(body)
                        .unwrap()
                };
                let original = include_bytes!("../../../fixtures/files/preview/png-alpha.input");
                let field_version: i64 = sqlx::query_scalar("SELECT version FROM field_service_orders WHERE id='issue-order'")
                    .fetch_one(db.raw()).await.unwrap();
                let mut journal_link = None;
                for (owner, owner_path, target, id, purpose, version) in [
                    ("financeJournal", "finance/journal-files", "finance_journal", journal.as_str(), "journal_support", version),
                    ("field", "field-service", "field_service_visit", "issue-order", "technician_report", field_version),
                ] {
                    let json_response = |method: &str, path: &str, key: &str, media: &str, body: Body, expected| {
                        let request = request(method, path, key, media, body);
                        let router = router.clone();
                        async move {
                            let response = router.oneshot(request).await.unwrap();
                            let status = response.status();
                            let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
                            assert_eq!(status, expected, "{owner}: {}", String::from_utf8_lossy(&bytes));
                            serde_json::from_slice::<Value>(&bytes).unwrap()
                        }
                    };
                    let base = format!("/api/v1/holdings/acme/{owner_path}/attachment-sets");
                    let created = json_response("POST", &base, &format!("shared-content:{owner}:set"), "application/json",
                        Body::from(json!({"targetType":target,"targetId":id,"componentKind":"record","purposeKey":purpose,"expectedTargetVersion":version}).to_string()),
                        StatusCode::CREATED).await;
                    let set = created["data"]["id"].as_str().unwrap();
                    let reserved = json_response("POST", &format!("{base}/{set}/files"), &format!("shared-content:{owner}:reserve"), "application/json",
                        Body::from(json!({"filename":"proof.png","mediaType":"image/png","bytes":original.len()}).to_string()),
                        StatusCode::CREATED).await;
                    let link = reserved["data"]["attachmentLinkId"].as_str().unwrap();
                    let uploaded = json_response("PUT", reserved["data"]["uploadUrl"].as_str().unwrap(), "", "image/png",
                        Body::from(original.as_slice()), StatusCode::ACCEPTED).await;
                    let source = uploaded["data"]["sourceId"].as_str().unwrap();
                    let candidate = worker.next_field_candidate().await.unwrap().unwrap();
                    assert_eq!(candidate.as_str(), source);
                    assert!(matches!(
                        Box::pin(worker.run_next(Some(&candidate))).await.unwrap(),
                        AttachmentScanRunOutcome::Settled(_)
                    ));
                    Box::pin(verify_mounted_specialized_content(
                        router.clone(), db.raw(), request, owner, owner_path, link, original,
                    )).await;
                    if owner == "financeJournal" {
                        journal_link = Some(link.to_owned());
                    }
                }
                worker.close().await;
                let journal_link = journal_link.unwrap();
                let link = journal_link.as_str();
                let mut replies = Vec::new();
                for _ in 0..2 {
                    let response = send(
                        "acme", link, true, "9", Some("journal-withdraw:key-001"),
                        "Duplicate evidence", true,
                    ).await.unwrap();
                    let status = response.status();
                    let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
                    assert_eq!(status, StatusCode::OK, "{link}: {}", String::from_utf8_lossy(&bytes));
                    let body: Value = serde_json::from_slice(&bytes).unwrap();
                    assert!(body.get("context").is_none());
                    assert_eq!(body["data"]["linkId"], link);
                    assert_eq!(body["data"]["linkState"], "withdrawn");
                    replies.push(body);
                }
                assert_eq!(replies[0], replies[1]);
                let count: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM attachment_events WHERE link_id=$1 AND action='link.withdrawn'",
                ).bind(link).fetch_one(db.raw()).await.unwrap();
                assert_eq!(count, 1);
            }

            for link in ["http-withdraw-journal", "http-withdraw-payment"] {
                if finance_provider && link == "http-withdraw-journal" {
                    continue;
                }
                let response = send("acme", link, true, "9", key, "Duplicate evidence", true)
                    .await
                    .unwrap();
                let actual = response.status();
                let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
                assert_eq!(actual, StatusCode::SERVICE_UNAVAILABLE, "{link}: {}", String::from_utf8_lossy(&bytes));
                let state: String = sqlx::query_scalar("SELECT state FROM attachment_links WHERE id=$1")
                    .bind(link)
                    .fetch_one(db.raw())
                    .await
                    .unwrap();
                assert_eq!(state, "draft");
            }

            let mut responses = Vec::new();
            for _ in 0..2 {
                let response = send("acme", "http-withdraw-generic", true, "9", key, "Duplicate evidence", false).await.unwrap();
                let actual = response.status();
                let cache = response.headers().get("cache-control").cloned();
                let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
                assert_eq!(actual, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
                assert_eq!(cache.unwrap(), "private, no-store");
                let body: Value = serde_json::from_slice(&bytes).unwrap();
                assert!(body.get("context").is_none());
                assert_eq!(body["data"]["linkId"], "http-withdraw-generic");
                assert_eq!(body["data"]["linkState"], "withdrawn");
                responses.push(body);
            }
            assert_eq!(responses[0], responses[1]);
            let event_count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM attachment_events WHERE link_id='http-withdraw-generic' AND action='link.withdrawn'",
            )
            .fetch_one(db.raw())
            .await
            .unwrap();
            assert_eq!(event_count, 1);
            let mut field_responses = Vec::new();
            for _ in 0..2 {
                let response = send(
                    "acme", "http-withdraw-field", true, "9",
                    Some("field-withdraw:key-001"), "Duplicate evidence", true,
                ).await.unwrap();
                let actual = response.status();
                let cache = response.headers().get("cache-control").cloned();
                let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
                assert_eq!(actual, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
                assert_eq!(cache.unwrap(), "private, no-store");
                let body: Value = serde_json::from_slice(&bytes).unwrap();
                assert!(body.get("context").is_none());
                assert_eq!(body["data"]["linkId"], "http-withdraw-field");
                assert_eq!(body["data"]["linkState"], "withdrawn");
                field_responses.push(body);
            }
            assert_eq!(field_responses[0], field_responses[1]);
            let field_event_count: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM attachment_events WHERE link_id='http-withdraw-field' AND action='link.withdrawn'",
            )
            .fetch_one(db.raw())
            .await
            .unwrap();
            assert_eq!(field_event_count, 1);
            let foreign_state: String = sqlx::query_scalar(
                "SELECT state FROM attachment_links WHERE id='http-withdraw-foreign'",
            )
            .fetch_one(db.raw())
            .await
            .unwrap();
            assert_eq!(foreign_state, "draft");
        }).await;
    }).await;
}

#[tokio::test]
async fn mounted_platform_provision_requires_the_current_holding_and_platform_assignment() {
    use erpx_identity_access_server::public::{
        HoldingOrigin,
        account_holding_bindings::{ConfiguredAccountHolding, ConfiguredHoldingRegistry},
        account_sso::{AccountSso, PostgresAccountSso, SsoPolicy, SystemSsoCryptography},
    };
    use erpx_platform_runtime_server::public::postgres::{
        MigrationTrack, load_migrations, migrate_database,
    };
    use erpx_platform_shared_server::public::{Clock, HoldingId};
    use serde_json::{Value, json};

    account::with_system(|system| async move {
        account::database::with_database_scoped(3, "h003_db", move |internal| async move {
            const HOST: &str = "admin.jesadakorn.com";
            const ORIGIN: &str = "https://admin.jesadakorn.com";
            const AUDIENCE: &str = "holding:development:h003:admin.jesadakorn.com";
            const PATH: &str = "/api/v1/platform/operations/provision";
            let files = load_migrations(
                account::fixture::migration_root(), MigrationTrack::HoldingWrite,
            ).await.unwrap();
            migrate_database(&internal, MigrationTrack::HoldingWrite, &files).await.unwrap();
            let mut config = document(&system).await;
            config["holdings"].as_array_mut().unwrap().push(json!({
                "holdingId":"h003","slug":"erpx","host":HOST,
                "writeBinding":"HOLDING_H003_DB","readBinding":"HOLDING_H003_READ_DB",
                "filesBinding":"HOLDING_H003_FILES","database":fixture::scoped(&internal,"h003_db").await,
            }));
            config["platformAdministrationCompanies"] = json!([
                {"holdingId":"h003","companyId":"erpx"},
            ]);
            config["platformBillingForecastHoldings"] = json!(["h001"]);
            let mut invalid_forecast_config = config.clone();
            invalid_forecast_config["platformBillingForecastHoldings"] = json!(["h003"]);
            assert!(DevelopmentApiConfiguration::parse(&invalid_forecast_config.to_string()).is_err());
            sqlx::query("INSERT INTO holding_bindings(holding_id,slug,display_name,write_binding,read_binding,files_binding) VALUES('h003','erpx','Synthetic ERPX','HOLDING_H003_DB','HOLDING_H003_READ_DB','HOLDING_H003_FILES')")
                .execute(system.control.raw()).await.unwrap();
            let mut policy = account::fixture::account::policy();
            policy.holdings.push(HoldingOrigin {
                origin: ORIGIN.into(), host: HOST.into(), audience: AUDIENCE.into(),
            });
            let registry = Arc::new(ConfiguredHoldingRegistry::new(
                &policy,
                [("h001", "acme"), ("h002", "northstar"), ("h003", "erpx")]
                    .into_iter()
                    .map(|(id, slug)| {
                        let key = id.to_ascii_uppercase();
                        ConfiguredAccountHolding {
                            holding_id: HoldingId::new(id).unwrap(), slug: slug.into(),
                            write_binding: format!("HOLDING_{key}_DB"),
                            read_binding: format!("HOLDING_{key}_READ_DB"),
                            files_binding: format!("HOLDING_{key}_FILES"),
                        }
                    }).collect(),
            ).unwrap());
            let sso_policy = SsoPolicy::new(policy).unwrap();
            let sso = AccountSso::new(
                sso_policy.clone(),
                Arc::new(PostgresAccountSso::from_control_database(
                    system.control.clone(), sso_policy, system.scenario.clock.clone(), registry,
                )),
                Arc::new(SystemSsoCryptography),
                Arc::new(SystemAuthenticationSecrets),
                system.scenario.clock.clone(),
            );
            let central = account::login(&system, "a@example.test", None).await;
            let start = sso.start(AUDIENCE, None).await.unwrap();
            let grant = sso.authorize(start.transaction_id, &start.state, start.challenge, &central)
                .await.unwrap().unwrap();
            let child = sso.consume(AUDIENCE, &grant.code, &start.state, start.browser_cookie)
                .await.unwrap();
            let now = system.scenario.clock.now().get();
            sqlx::raw_sql("INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,status) VALUES('erpx','company','erpx','Synthetic ERPX','erpx','active'); INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','custom_provision','Provision fixture',false,1,'active'); INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','custom_provision',1,'[\"manage_erpx.access\",\"module.platform_administration.read\"]','[]','[\"holding\"]','synthetic-fixture',0)")
                .execute(internal.raw()).await.unwrap();
            sqlx::query("INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind) VALUES('provision-holding','fixture-a','custom_provision','[\"platform_administration\"]','erpx',$1,$2,3,'holding')")
                .bind(now-1000).bind(now+3_600_000).execute(internal.raw()).await.unwrap();
            sqlx::query("INSERT INTO active_work_contexts(session_id,user_id,company_id,assignment_id,assignment_version,revision,expires_at,updated_at) VALUES($1,'fixture-a','erpx','provision-holding',3,7,$2,$3)")
                .bind(&child.result.session_id).bind(now+3_600_000).bind(now).execute(internal.raw()).await.unwrap();
            sqlx::query("INSERT INTO platform_assignments(id,user_id,role,modules_json,valid_from,valid_until) VALUES('provision-auditor','fixture-a','platform_auditor','[]',$1,$2),('provision-admin','fixture-a','platform_admin','[]',$1,$3)")
                .bind(now-1000).bind(now+3_600_000).bind(now+7_200_000)
                .execute(system.control.raw()).await.unwrap();
            sqlx::raw_sql("INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status) VALUES('*','platform_provision_custom','Custom Platform fixture',false,1,'active'); INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at) VALUES('*','platform_provision_custom',1,'[]','[]','[\"platform\"]','synthetic-fixture',0)")
                .execute(system.control.raw()).await.unwrap();
            sqlx::query("INSERT INTO platform_assignments(id,user_id,role,modules_json,valid_from,valid_until) VALUES('provision-custom','fixture-a','platform_provision_custom','[]',$1,$2)")
                .bind(now-1000).bind(now+7_200_001).execute(system.control.raw()).await.unwrap();
            let source_month = erpx_billing_server::public::forecast_read::billing_month(now).unwrap();
            let forecast_month = erpx_billing_server::public::forecast_read::next_billing_month(now).unwrap();
            sqlx::query("INSERT INTO billing_usage_snapshots(holding_id,month,snapshot_id,refreshed_at,source_count,storage_coverage,active_seat_count,active_seat_observed_at)
                VALUES ('h001',$1,'platform-forecast-fixture',$2,1,'measured',282,$2)")
                .bind(&source_month).bind(now).execute(system.control.raw()).await.unwrap();
            sqlx::query("INSERT INTO billing_usage_meters(holding_id,month,source_key,company_id,company_name,meter_kind,funding_source,pricing_status,quantity,active_at_period_end,snapshot_id)
                VALUES ('h001',$1,repeat('a',64),'acme','Acme','storage','erpx','unpriced',1000000000,true,'platform-forecast-fixture')")
                .bind(&source_month).execute(system.control.raw()).await.unwrap();
            let runtime = assemble_development_api(
                DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
                system.scenario.clock.clone(), Arc::new(SystemAuthenticationSecrets),
            ).await.unwrap();
            let router = runtime.router();
            check_and_close(runtime, async {
                let command = r#"{"holdingId":"unknown","slug":"provision-proof","displayName":"Provision proof","reason":"Prove current Platform and Holding authority."}"#;
                let send = |method: &str, token: Option<&str>, selection: Option<&str>,
                            cookie_hint: Option<&str>, revision: Option<&str>, origin: Option<&str>, body: &'static str| {
                    let mut request = Request::builder().method(method).uri(PATH)
                        .header("host", HOST)
                        .header("x-erpx-api-transport", "public")
                        .header("idempotency-key", "public-provision-proof");
                    if let Some(origin) = origin {
                        request = request.header("origin", origin);
                    }
                    if let Some(token) = token {
                        let hint = cookie_hint.map(|id| format!("; erpx_assignment_platform={id}")).unwrap_or_default();
                        request = request.header("cookie", format!("__Host-erpx-product={token}{hint}"));
                    }
                    if let Some(id) = selection {
                        request = request.header("x-erpx-platform-assignment", id);
                    }
                    if let Some(revision) = revision {
                        request = request.header("x-erpx-context-revision", revision)
                            .header("x-erpx-context-company", "erpx")
                            .header("x-erpx-context-assignment", "provision-holding")
                            .header("x-erpx-context-assignment-version", "3");
                    }
                    let request = request.body(Body::from(body)).unwrap();
                    let router = router.clone();
                    async move {
                        let response = router.oneshot(request).await.unwrap();
                        let (parts, body) = response.into_parts();
                        let bytes = to_bytes(body, 128 * 1024).await.unwrap();
                        (parts.status, serde_json::from_slice::<Value>(&bytes).unwrap())
                    }
                };
                let forecast = |method: &str, host: &str, query: &str, token: Option<&str>,
                                 cookie_hint: Option<&str>, rendered: Option<&str>| {
                    let mut request = Request::builder().method(method)
                        .uri(format!("/api/v1/platform/billing/forecast{query}"))
                        .header("host", host)
                        .header("x-erpx-api-transport", "public");
                    if let Some(token) = token {
                        let hint = cookie_hint
                            .map(|id| format!("; erpx_assignment_platform={id}"))
                            .unwrap_or_default();
                        request = request.header("cookie", format!("__Host-erpx-product={token}{hint}"));
                    }
                    if let Some(rendered) = rendered {
                        request = request.header("x-erpx-platform-assignment", rendered);
                    }
                    let request = request.body(Body::empty()).unwrap();
                    let router = router.clone();
                    async move {
                        let response = router.oneshot(request).await.unwrap();
                        let (parts, body) = response.into_parts();
                        let bytes = to_bytes(body, 128 * 1024).await.unwrap();
                        let value: Value = if bytes.is_empty() {
                            Value::Null
                        } else {
                            serde_json::from_slice(&bytes).unwrap()
                        };
                        (parts.status, parts.headers, value)
                    }
                };
                let token = Some(child.token.expose());
                let (status, _, value) = forecast("GET", HOST, "?holdingId=h001", None, None, None).await;
                assert_eq!(status, StatusCode::UNAUTHORIZED, "{value}");
                for role in ["provision-admin", "provision-auditor"] {
                    let (status, headers, value) = forecast("GET", HOST, "?holdingId=h001", token, Some(role), Some(role)).await;
                    assert_eq!(status, StatusCode::OK, "{value}");
                    assert_eq!(headers["cache-control"], "private, no-store");
                    assert_eq!(value, json!({
                        "data": {
                            "generatedAt": now,
                            "sourceMonth": source_month,
                            "forecastMonth": forecast_month,
                            "model": "seat_what_if",
                            "price": {
                                "id": "holding-usage-2026-12-v3",
                                "effectiveMonth": "2026-12",
                                "baseMonthlySatang": 0,
                                "includedOriginalBytes": 2000000000,
                                "storageSatangPerGbMonth": 500,
                                "aiMarkupPercent": 10,
                                "seatTermsStatus": "defined",
                                "includedSeats": 0,
                                "seatMonthlySatang": 49900,
                                "storageAllowanceMode": "per_paid_seat_time",
                                "ratingEnabled": true,
                            },
                            "priceEffectiveForMonth": true,
                            "seats": {"count": 282, "observedAt": now},
                            "storage": {"originalBytes": 1000000000, "observedAt": now, "coverage": "measured"},
                        },
                    }));
                }
                let (status, _, value) = forecast("GET", HOST, "?holdingId=h001", token, Some("provision-custom"), None).await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
                assert_eq!(value["error"]["code"], "FORBIDDEN");
                let (status, _, value) = forecast("GET", HOST, "?holdingId=h001", token, None, Some("provision-admin")).await;
                assert_eq!(status, StatusCode::CONFLICT, "{value}");
                assert_eq!(value["error"]["code"], "PLATFORM_CONTEXT_CHANGED");
                for query in ["", "?holdingId=", "?holdingId=h003", "?holdingId=h003&holdingId=h001"] {
                    let (status, _, value) = forecast("GET", HOST, query, token, None, None).await;
                    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{value}");
                    assert_eq!(value["error"]["code"], "HOLDING_REQUIRED");
                }
                for query in ["?holdingId=h002", "?holdingId=h999"] {
                    let (status, _, value) = forecast("GET", HOST, query, token, None, None).await;
                    assert_eq!(status, StatusCode::NOT_FOUND, "{value}");
                    assert_eq!(value["error"]["code"], "NOT_FOUND");
                }
                let (status, headers, value) = forecast("HEAD", HOST, "?holdingId=h001", token, None, None).await;
                assert_eq!(status, StatusCode::OK);
                assert_eq!(headers["cache-control"], "private, no-store");
                assert_eq!(value, Value::Null);
                let (status, headers, _) = forecast("OPTIONS", HOST, "", None, None, None).await;
                assert_eq!(status, StatusCode::NO_CONTENT);
                assert_eq!(headers["allow"], "GET, HEAD, OPTIONS");
                let (status, _, _) = forecast("POST", HOST, "", None, None, None).await;
                assert_eq!(status, StatusCode::METHOD_NOT_ALLOWED);
                let (status, _, _) = forecast("OPTIONS", "acme.example.test", "", None, None, None).await;
                assert_eq!(status, StatusCode::NOT_FOUND);
                let (status, value) = send("GET", None, None, None, None, None, "").await;
                assert_eq!(status, StatusCode::UNAUTHORIZED, "{value}");
                let (status, value) = send("GET", token, None, None, None, None, "").await;
                assert_eq!(status, StatusCode::OK, "{value}");
                assert_eq!(value.as_object().unwrap().len(), 1);
                assert_eq!(value["data"]["rows"], json!([]));
                assert_eq!(value["data"]["availableSlots"][0]["id"], "h004");
                let (status, value) = send("GET", token, None, Some("provision-custom"), None, None, "").await;
                assert_eq!(status, StatusCode::CONFLICT, "{value}");
                assert_eq!(value["error"]["code"], "WORK_CONTEXT_CHANGED");
                let (status, value) = send("POST", None, None, None, None, None, "not json").await;
                assert_eq!(status, StatusCode::UNAUTHORIZED, "{value}");
                let (status, value) = send("POST", token, None, None, None, None, "not json").await;
                assert_eq!(status, StatusCode::CONFLICT, "{value}");
                assert_eq!(value["error"]["code"], "WORK_CONTEXT_CHANGED");
                let (status, value) = send("POST", token, Some("provision-admin"), Some("provision-admin"), Some("7"), None, command).await;
                assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{value}");
                assert_eq!(value["error"]["code"], "NATIVE_PLATFORM_ADMIN_REQUEST_INVALID");
                let (status, value) = send("POST", token, Some("provision-admin"), Some("provision-admin"), Some("7"), None, "not json").await;
                assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{value}");
                assert_eq!(value["error"]["code"], "INVALID_JSON");
                let (status, value) = send("POST", token, Some("provision-auditor"), None, Some("7"), Some(ORIGIN), command).await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{value}");
                assert_eq!(value["error"]["code"], "FORBIDDEN");
                let (status, value) = send("POST", token, Some("provision-admin"), None, Some("7"), Some(ORIGIN), command).await;
                assert_eq!(status, StatusCode::CONFLICT, "{value}");
                assert_eq!(value["error"]["code"], "PLATFORM_CONTEXT_CHANGED");
                let (status, value) = send("POST", token, Some("provision-admin"), Some("provision-admin"), Some("6"), Some(ORIGIN), command).await;
                assert_eq!(status, StatusCode::CONFLICT, "{value}");
                assert_eq!(value["error"]["code"], "WORK_CONTEXT_CHANGED");
                let (status, value) = send("POST", token, Some("provision-admin"), Some("provision-admin"), Some("7"), Some(ORIGIN), command).await;
                assert_eq!(status, StatusCode::NOT_FOUND, "{value}");
                assert_eq!(value["error"]["code"], "RESOURCE_SLOT_NOT_FOUND");
                sqlx::query("INSERT INTO iam_revoked_sessions(session_id,company_id,user_id,revoked_at) VALUES($1,'platform','fixture-a',$2)")
                    .bind(&child.result.session_id).bind(now).execute(system.control.raw()).await.unwrap();
                let (status, value) = send("GET", token, None, None, None, None, "").await;
                assert_eq!(status, StatusCode::UNAUTHORIZED, "{value}");
                assert_eq!(value["error"]["code"], "SESSION_REVOKED");

            }).await;
        }).await;
    }).await;
}

#[cfg(feature = "existing-business")]
#[tokio::test]
async fn mounted_organization_preview_preserves_relocation_scope_and_evidence() {
    use serde_json::{Value, json};
    use sha2::{Digest, Sha256};

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_with_finance(system, false).await;
        let system = &prepared.system;
        let db = system.holdings[0].raw();
        sqlx::raw_sql(
            "UPDATE assignments SET role='holding_owner' WHERE id='finance-fixture-a';
             INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
             VALUES('preview-source','branch','preview-source','Source branch','company','company','preview-source','active'),
                   ('preview-target','branch','preview-target','Target branch','company','company','preview-target','active'),
                   ('preview-department','department','preview-department','Test department','preview-source','company','preview-source','active');"
        ).execute(db).await.unwrap();

        sqlx::query(
            "INSERT INTO department_flow_versions(id,company_id,department_id,version,steps_json,
               published_by,reason,command_id,created_at)
             VALUES('preview-flow','company','preview-department',2,$1::jsonb,'fixture-a','Preview route',
               'preview-flow-command',1)"
        ).bind(r#"[{"kind":"role","role":"people_manager"}]"#).execute(db).await.unwrap();

        let mut config = document(system).await;
        config["operationsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let command = json!({
                "action":"relocate","kind":"department","slug":null,"displayName":"Test department",
                "branchId":"preview-target","targetNodeId":"preview-department","expectedNodeVersion":1,
                "expectedVersion":0,"reason":"Preview the department placement",
            });
            let request = |signed: bool, owner: bool, revision: &str, origin: &str, company: &str| {
                let (assignment, token) = if owner {
                    ("finance-fixture-a", &prepared.maker_token)
                } else {
                    ("finance-fixture-b", &prepared.reviewer_token)
                };
                let mut request = Request::builder().method("POST")
                    .uri("/api/v1/holdings/acme/people/organization/changes/preview")
                    .header("host","acme.example.test")
                    .header("origin",origin)
                    .header("content-type","application/json")
                    .header("x-erpx-context-company",company)
                    .header("x-erpx-context-assignment",assignment)
                    .header("x-erpx-context-assignment-version","3")
                    .header("x-erpx-context-revision",revision);
                if signed {
                    request = request.header("cookie",format!("__Host-erpx-product={}",token.expose()));
                }
                request.body(Body::from(command.to_string())).unwrap()
            };
            let call = |signed, owner, revision, origin, company| {
                router.clone().oneshot(request(signed, owner, revision, origin, company))
            };
            let origin = "https://acme.example.test";
            let preview = |reply: axum::response::Response| async move {
                let (parts, body) = reply.into_parts();
                let bytes = to_bytes(body, 32 * 1024).await.unwrap();
                assert_eq!(parts.status, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
                assert_eq!(parts.headers["cache-control"], "private, no-store");
                let value: Value = serde_json::from_slice(&bytes).unwrap();
                assert_eq!(value.as_object().unwrap().len(), 1);
                value["data"].clone()
            };
            let first = preview(call(true, true, "7", origin, "company").await.unwrap()).await;
            assert_eq!(first["sourceBranchId"], "preview-source");
            assert_eq!(first["destinationBranchId"], "preview-target");
            assert_eq!(first["impact"]["staff"], 0);
            assert_eq!(first["impact"]["positions"], 0);
            // The legacy Postgres adapter exposes jsonb as text before JSON.stringify.
            let evidence = r#"{"engagements":[],"positions":[],"assignments":[],"rules":[],"head":null,"legacyHead":null,"flow":{"id":"preview-flow","version":2,"steps_json":"[{\"kind\": \"role\", \"role\": \"people_manager\"}]"}}"#;
            assert_eq!(first["previewSnapshot"], format!("{:x}", Sha256::digest(evidence)));
            let repeat = preview(call(true, true, "7", origin, "company").await.unwrap()).await;
            assert_eq!(repeat, first);
            assert_eq!(call(false, true, "7", origin, "company").await.unwrap().status(), StatusCode::UNAUTHORIZED);
            assert_eq!(call(true, true, "6", origin, "company").await.unwrap().status(), StatusCode::CONFLICT);
            assert_eq!(call(true, false, "7", origin, "company").await.unwrap().status(), StatusCode::FORBIDDEN);
            assert_eq!(call(true, true, "7", "https://other.example.test", "company").await.unwrap().status(), StatusCode::FORBIDDEN);
            let branch: String = sqlx::query_scalar("SELECT branch_id FROM organization_nodes WHERE id='preview-department'")
                .fetch_one(db).await.unwrap();
            assert_eq!(branch, "preview-source");
        }).await;
    }).await;
}

#[tokio::test]
async fn mounted_admin_branding_browser_preserves_signed_reads_and_patch_targets() {
    use serde_json::{Value, json};

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let pool = &prepared.system.holdings[0];
        sqlx::raw_sql(
            r#"INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status)
               VALUES ('brand-fixture-branch','branch','brand-fixture-branch','Brand fixture branch','company','company','active');
               INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
               VALUES ('*','custom_brand_fixture','Brand fixture role',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
               VALUES ('*','custom_brand_fixture',1,'["company.owner","organization.manage","records.read","module.brand.read"]','[]','["holding"]','fixture',0);
               UPDATE assignments SET role='custom_brand_fixture', modules_json='["brand"]'
               WHERE id='finance-fixture-a';"#,
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let mut config = document(&prepared.system).await;
        config["operationsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            prepared.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let send = |method: &str, suffix: &str, token: Option<&str>, key: Option<&str>,
                        revision: &str, marker: Option<&str>, body: &'static str| {
                let mut request = Request::builder()
                    .method(method)
                    .uri(format!("/api/v1/holdings/acme/branding-browser{suffix}"))
                    .header("host", "acme.example.test")
                    .header("origin", "https://acme.example.test")
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", "finance-fixture-a")
                    .header("x-erpx-context-revision", revision)
                    .header("x-erpx-context-assignment-version", "3");
                if let Some(token) = token {
                    request = request.header("cookie", format!("__Host-erpx-product={token}"));
                }
                if let Some(key) = key {
                    request = request.header("idempotency-key", key);
                }
                if let Some(marker) = marker {
                    request = request.header("x-erpx-api-transport", marker);
                }
                let request = request.body(Body::from(body)).unwrap();
                let router = router.clone();
                async move {
                    let response = router.oneshot(request).await.unwrap();
                    let (parts, body) = response.into_parts();
                    let bytes = to_bytes(body, 128 * 1024).await.unwrap();
                    let value: Value = if bytes.is_empty() {
                        Value::Null
                    } else {
                        serde_json::from_slice(&bytes).unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into_owned()))
                    };
                    (parts.status, parts.headers, value)
                }
            };
            let token = Some(prepared.maker_token.expose());
            let public = Some("public");
            let (status, headers, workspace) = send("GET", "", token, None, "7", public, "").await;
            assert_eq!(status, StatusCode::OK, "{workspace}");
            assert_eq!(headers["cache-control"], "private, no-store");
            assert_eq!(workspace.as_object().unwrap().len(), 1);
            assert_eq!(workspace["data"]["holdingId"], "h001");
            assert_eq!(workspace["data"]["companyId"], "company");
            let (status, _, suffix) = send("GET", "/presentation/unrelated", token, None, "7", public, "").await;
            assert_eq!((status, suffix), (StatusCode::OK, workspace));
            let (status, headers, body) = send("HEAD", "/storefront", token, None, "7", public, "").await;
            assert_eq!(status, StatusCode::OK);
            assert_eq!(headers["cache-control"], "private, no-store");
            assert_eq!(body, Value::Null);
            let (status, _, _) = send("GET", "", token, None, "7", None, "").await;
            assert_eq!(status, StatusCode::NOT_FOUND);
            let (status, _, body) = send("PATCH", "/storefront", None, None, "7", public, "{}").await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
            assert_eq!(body["error"]["code"], "COMMAND_KEY_REQUIRED");
            let (status, _, body) = send("PATCH", "/storefront", None, Some("branding-absent-auth"), "6", public, "bad").await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{body}");
            let (status, _, body) = send("PATCH", "/storefront", token, Some("branding-stale"), "6", public, r#"{"shortName":"Bad"}"#).await;
            assert_eq!(status, StatusCode::CONFLICT, "{body}");
            assert_eq!(body["error"]["code"], "WORK_CONTEXT_CHANGED");
            let (status, _, body) = send("PATCH", "/unknown", token, Some("branding-unknown"), "7", public, r#"{"shortName":"Other"}"#).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
            assert_eq!(body["error"]["message"], "Branding target not found.");
            let (status, _, body) = send("PATCH", "/branches%2Fbrand-fixture-branch", token, Some("branding-encoded-segment"), "7", public, r#"{"documentMode":"both"}"#).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{body}");
            let (status, _, body) = send("PATCH", "/storefront", token, Some("branding-invalid"), "7", public, r#"{"removeLogo":false}"#).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{body}");
            assert_eq!(body["error"]["message"], "Choose a branding change.");
            let (status, _, body) = send("PATCH", "/storefront", token, Some("branding-malformed"), "7", public, "malformed").await;
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
            assert_eq!(body["error"]["code"], "INTERNAL_ERROR");

            let storefront = r##"{"shortName":"  Fixture Store  ","accentColor":"#114488","scopeId":"forged"}"##;
            let (status, _, first) = send("PATCH", "/storefront", token, Some("branding-storefront"), "7", public, storefront).await;
            assert_eq!(status, StatusCode::OK, "{first}");
            assert_eq!(first["data"]["shortName"], "Fixture Store");
            let (status, _, replay) = send("PATCH", "/storefront", token, Some("branding-storefront"), "7", public, storefront).await;
            assert_eq!((status, replay), (StatusCode::OK, first));
            let (status, _, body) = send("PATCH", "/holding", token, Some("branding-holding-invalid"), "7", public, r#"{"documentMode":"both"}"#).await;
            assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR, "{body}");
            let (status, _, body) = send("PATCH", "/holding", token, Some("branding-holding"), "7", public, r#"{"documentMode":"holding","scopeId":"forged"}"#).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body["data"]["scopeId"], "h001");
            assert_eq!(body["data"]["documentMode"], "holding");
            let (status, _, body) = send("PATCH", "/branches/brand-fixture-branch", token, Some("branding-branch"), "7", public, r#"{"documentMode":"holding"}"#).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body["data"]["documentMode"], "holding");
            let audit: i64 = sqlx::query_scalar("SELECT count(*) FROM audit_events WHERE command_id='branding-storefront'")
                .fetch_one(pool.raw()).await.unwrap();
            assert_eq!(audit, 1);
        }).await;
    }).await;
}

#[tokio::test]
async fn selected_brand_publication_binds_and_replays_without_bumping_owner() {
    use erpx_commercial_server::public::purchases::{
        PackageEnforcementMode, current_package_catalogue, lock_commercial_authority_sources,
    };
    use erpx_identity_access_server::public::effective_authority::{
        HoldingWorkSourcePreparation, WorkAuthorizationRequest,
    };
    use erpx_platform_composition::generic_attachment_bind::{
        BindReadyShared, PmsAttachmentPurchases, SharedGenericBindOutcome,
        bind_ready_shared_generic_in_unit,
    };
    use erpx_platform_runtime_server::public::postgres::PgWorkFuture;
    use erpx_platform_shared_server::public::{BusinessError, IdentifierSource, RecordId};
    use sqlx::PgConnection;

    #[derive(Clone, Copy)]
    struct Sources;
    impl HoldingWorkSourcePreparation for Sources {
        fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
            Box::pin(async move {
                lock_commercial_authority_sources(c).await?;
                erpx_platform_composition::field_attachment_link_routing::lock_bind_set_routing_sources(c).await
            })
        }
    }
    struct Ids;
    impl IdentifierSource for Ids {
        fn next(&mut self) -> RecordId {
            RecordId::new(uuid::Uuid::new_v4().to_string()).unwrap()
        }
    }

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let pool = &prepared.system.holdings[0];
        sqlx::raw_sql(
            r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
               VALUES ('*','custom_brand_files','Brand attachment fixture',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
               VALUES ('*','custom_brand_files',1,'["company.owner","records.read"]','[]','["holding"]','fixture',0);
               UPDATE assignments SET role='custom_brand_files', modules_json='["brand"]'
               WHERE id='finance-fixture-a';
               INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,
                   staging_key,status,created_by,expires_at,created_at,updated_at)
               VALUES ('brand-files-upload','holding_brand','h001','primary','brand.png','image/png',10,
                   'brand-files-staging','ready','fixture-a',10000,1000,1000);
               INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,
                   media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,
                   source_state,scanned_at,scanner_definition_at)
               VALUES ('brand-files-source','brand-files-upload','holding_brand','h001','primary',
                   'brand-files-original',1,'brand.png','image/png',10,repeat('a',64),'fixture-a',
                   1000,'company','image/png','available',1100,1100);
               INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,purpose_key,
                   expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,
                   created_by,created_at,updated_at)
               VALUES ('brand-files-set','company','holding_brand','h001','publication','primary',
                   1,1,'internal','[]',1,1,'draft','fixture-a',1000,1000);
               INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status)
               VALUES ('brand-bind-branch','branch','brand-bind-branch','Brand bind branch','company','company','active');
               UPDATE attachment_sets SET branch_id='brand-bind-branch' WHERE id='brand-files-set';
               INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at)
               VALUES ('brand-files-link','brand-files-set','brand-files-source','draft','fixture-a',1000,10000);"#,
        )
        .execute(pool.raw()).await.unwrap();
        let mut outputs = Vec::new();
        for _ in 0..2 {
            let input = prepared.maker_selection.clone();
            let clock = prepared.system.scenario.clock.clone();
            let output = prepared.authorizer.execute_with_selected_ingress_deferred(
                "acme.example.test",
                prepared.maker.clone(),
                move || Ok(input),
                (WorkAuthorizationRequest {
                    permission: "records.read".into(), module: None,
                    destination: "brand/identity".into(), api: true,
                }, Sources),
                |_| Ok::<_, BusinessError>(()),
                move |c, actor, ()| {
                    let clock = clock.clone();
                    Box::pin(async move {
                        let catalogue = current_package_catalogue().unwrap();
                        bind_ready_shared_generic_in_unit(BindReadyShared {
                            connection: c, current: actor, clock: clock.as_ref(), identifiers: &mut Ids,
                            purchases: PmsAttachmentPurchases { catalogue: &catalogue, mode: PackageEnforcementMode::Disabled },
                            set_id: "brand-files-set", key: "bind-brand-files-fixture", expected: 1,
                        }).await
                    })
                },
            ).await.unwrap().unwrap();
            let SharedGenericBindOutcome::Applied(output) = output else {
                panic!("expected native Brand bind");
            };
            assert_eq!(output.version, 1);
            assert_eq!(output.manifest[0].source_id, "brand-files-source");
            outputs.push(output);
        }
        assert_eq!(outputs[0], outputs[1]);
        let session_id: String = sqlx::query_scalar(
            "SELECT session_id FROM active_work_contexts WHERE user_id='fixture-a' AND company_id='company'",
        ).fetch_one(pool.raw()).await.unwrap();
        let legacy_input = format!(
            concat!(
                r#"{{"actor":"fixture-a","assignment":"finance-fixture-a","role":"custom_brand_files","authority":{{"sessionId":{},"revision":7,"assignmentVersion":3}},"#,
                r#""company":"company","branch":"brand-bind-branch","department":null,"operation":"attachment.publication-source.bind","recordId":"h001","input":{{"setId":"brand-files-set","expectedTargetVersion":1}}}}"#,
            ),
            serde_json::to_string(&session_id).unwrap(),
        );
        let hash_matches: bool = sqlx::query_scalar(
            "SELECT request_hash=encode(sha256(convert_to($1,'UTF8')),'hex') FROM command_receipts WHERE command_id='bind-brand-files-fixture'",
        ).bind(legacy_input).fetch_one(pool.raw()).await.unwrap();
        assert!(hash_matches);
        let version_and_writes: (String, i64, i64) = sqlx::query_as(
            "SELECT (SELECT operation FROM command_receipts WHERE command_id='bind-brand-files-fixture'),
                    (SELECT count(*) FROM attachment_events WHERE set_id='brand-files-set' AND action='set.bound'),
                    (SELECT count(*) FROM audit_events WHERE command_id='bind-brand-files-fixture' AND record_version=1)"
        ).fetch_one(pool.raw()).await.unwrap();
        assert_eq!(version_and_writes, ("attachment.publication-source.bind".to_owned(), 1, 1));
    }).await
}

#[tokio::test]
async fn selected_pms_record_bind_checks_purchase_and_retains_one_version_step() {
    use erpx_commercial_server::public::purchases::{
        PackageEnforcementMode, current_package_catalogue, lock_commercial_authority_sources,
    };
    use erpx_identity_access_server::public::effective_authority::{
        HoldingWorkSourcePreparation, WorkAuthorizationRequest,
    };
    use erpx_platform_composition::generic_attachment_bind::{
        BindReadyShared, PmsAttachmentPurchases, SharedGenericBindOutcome,
        bind_ready_shared_generic_in_unit,
    };
    use erpx_platform_runtime_server::public::postgres::PgWorkFuture;
    use erpx_platform_shared_server::public::{BusinessError, IdentifierSource, RecordId};
    use sqlx::PgConnection;

    #[derive(Clone)]
    struct Sources;
    impl HoldingWorkSourcePreparation for Sources {
        fn prepare<'c>(&'c self, c: &'c mut PgConnection) -> PgWorkFuture<'c, (), BusinessError> {
            Box::pin(async move {
                lock_commercial_authority_sources(c).await?;
                erpx_platform_composition::field_attachment_link_routing::lock_bind_set_routing_sources(c).await
            })
        }
    }
    struct Ids;
    impl IdentifierSource for Ids {
        fn next(&mut self) -> RecordId {
            RecordId::new(uuid::Uuid::new_v4().to_string()).unwrap()
        }
    }

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let pool = &prepared.system.holdings[0];
        sqlx::raw_sql(
            r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
               VALUES ('*','custom_pms_files','PMS attachment fixture',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
               VALUES ('*','custom_pms_files',1,'["pms.read","pms.reservations"]','[]','["holding"]','fixture',0);
               UPDATE assignments SET role='custom_pms_files', modules_json='["pms"]' WHERE id='finance-fixture-a';
               INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,status)
               VALUES ('files-branch','branch','files-branch','Files Branch','company','company','active');
               INSERT INTO pms_properties(id,company_id,branch_id,name,business_date,state,config_json,version,created_by,updated_at)
               VALUES ('files-property','company','files-branch','Fixture','2026-12-02','open','{}',1,'fixture-a',1);
               INSERT INTO pms_records(id,property_id,kind,data_json,version,updated_at)
               VALUES ('files-reservation','files-property','reservation','{}',1,1);
               INSERT INTO upload_intents(id,owner_type,owner_id,purpose,original_name,media_type,declared_bytes,
                   staging_key,status,created_by,expires_at,created_at,updated_at)
               VALUES ('pms-files-upload','pms_reservation','files-reservation','voucher','voucher.pdf','application/pdf',10,
                   'pms-files-staging','ready','fixture-a',10000,1000,1000);
               INSERT INTO attachments(id,upload_id,owner_type,owner_id,purpose,object_key,revision,original_name,
                   media_type,bytes,checksum_sha256,created_by,created_at,company_id,detected_media_type,
                   source_state,scanned_at,scanner_definition_at)
               VALUES ('pms-files-source','pms-files-upload','pms_reservation','files-reservation','voucher',
                   'pms-files-original',1,'voucher.pdf','application/pdf',10,repeat('a',64),'fixture-a',
                   1000,'company','application/pdf','available',1100,1100);
               INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,purpose_key,
                   expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,
                   created_by,created_at,updated_at)
               VALUES ('pms-files-set','company','pms_reservation','files-reservation','record','voucher',
                   1,1,'confidential','[]',1,10,'draft','fixture-a',1000,1000);
               UPDATE attachment_sets SET branch_id='files-branch' WHERE id='pms-files-set';
               INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at)
               VALUES ('pms-files-link','pms-files-set','pms-files-source','draft','fixture-a',1000,10000);"#,
        ).execute(pool.raw()).await.unwrap();
        let catalogue = Arc::new(current_package_catalogue().unwrap());
        let mut outputs = Vec::new();
        for mode in [PackageEnforcementMode::Enforced, PackageEnforcementMode::Disabled, PackageEnforcementMode::Disabled] {
            let input = prepared.maker_selection.clone();
            let clock = prepared.system.scenario.clock.clone();
            let catalogue = catalogue.clone();
            let result = prepared.authorizer.execute_with_selected_ingress_deferred(
                "acme.example.test",
                prepared.maker.clone(),
                move || Ok(input),
                (WorkAuthorizationRequest {
                    permission: "pms.read".into(), module: None,
                    destination: "pms".into(), api: true,
                }, Sources),
                |_| Ok::<_, BusinessError>(()),
                move |c, actor, ()| {
                    let clock = clock.clone();
                    let catalogue = catalogue.clone();
                    Box::pin(async move {
                        bind_ready_shared_generic_in_unit(BindReadyShared {
                            connection: c, current: actor, clock: clock.as_ref(), identifiers: &mut Ids, purchases: PmsAttachmentPurchases { catalogue: &catalogue, mode },
                            set_id: "pms-files-set", key: "pms-files-reservation-bind", expected: 1,
                        }).await
                    })
                },
            ).await;
            if mode == PackageEnforcementMode::Enforced {
                let Err(erpx_platform_runtime_server::public::postgres::PgTransactionError::Business(error)) = result else {
                    panic!("expected purchased-capability denial, got {result:?}");
                };
                assert_eq!(error.kind, erpx_platform_shared_server::public::FailureKind::Forbidden);
            } else {
                let SharedGenericBindOutcome::Applied(output) = result.unwrap().unwrap() else {
                    panic!("expected native PMS bind");
                };
                assert_eq!(output.version, 2);
                assert_eq!(output.manifest[0].source_id, "pms-files-source");
                outputs.push(output);
            }
        }
        assert_eq!(outputs[0], outputs[1]);
        let writes: (i64, i64, i64) = sqlx::query_as(
            "SELECT (SELECT version FROM pms_records WHERE id='files-reservation'),
                    (SELECT count(*) FROM command_receipts WHERE command_id='pms-files-reservation-bind'),
                    (SELECT count(*) FROM attachment_events WHERE set_id='pms-files-set' AND action='set.bound')",
        ).fetch_one(pool.raw()).await.unwrap();
        assert_eq!(writes, (2, 1, 1));
        let session_id: String = sqlx::query_scalar(
            "SELECT session_id FROM active_work_contexts WHERE user_id='fixture-a' AND company_id='company'",
        ).fetch_one(pool.raw()).await.unwrap();
        let old_fingerprint_input = format!(
            concat!(
                r#"{{"actor":"fixture-a","assignment":"finance-fixture-a","role":"custom_pms_files","authority":{{"sessionId":{},"revision":7,"assignmentVersion":3}},"#,
                r#""company":"company","branch":"files-branch","department":null,"operation":"attachment.record.bind","recordId":"files-reservation","input":{{"setId":"pms-files-set","expectedTargetVersion":1}}}}"#,
            ),
            serde_json::to_string(&session_id).unwrap(),
        );
        let hash_matches_old: bool = sqlx::query_scalar(
            "SELECT request_hash=encode(sha256(convert_to($1,'UTF8')),'hex') FROM command_receipts WHERE command_id='pms-files-reservation-bind'",
        ).bind(old_fingerprint_input).fetch_one(pool.raw()).await.unwrap();
        assert!(hash_matches_old);

        let mut config = document(&prepared.system).await;
        config["operationsCompanies"] = serde_json::json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            prepared.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let token = format!("__Host-erpx-product={}", prepared.maker_token.expose());
            let send_request = |set_id: &str, key: &str, expected: i64, origin: &str, signed: bool, public: bool, shared: bool| {
                let mut request = Request::builder()
                    .method("POST")
                    .uri(if shared {
                        format!("/api/v1/holdings/acme/attachment-sets/{set_id}/shared-bind")
                    } else {
                        format!("/api/v1/holdings/acme/pms/front/attachment-sets/{set_id}/bind")
                    })
                    .header("host", "acme.example.test")
                    .header("origin", origin)
                    .header("content-type", "application/json")
                    .header("idempotency-key", key)
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", "finance-fixture-a")
                    .header("x-erpx-context-assignment-version", "3")
                    .header("x-erpx-context-revision", "7");
                if signed { request = request.header("cookie", &token); }
                if public { request = request.header("x-erpx-api-transport", "public"); }
                router.clone().oneshot(request.body(Body::from(
                    serde_json::json!({"expectedTargetVersion":expected}).to_string(),
                )).unwrap())
            };
            let send = |id: &str, key: &str, expected: i64, origin: &str, signed: bool, public: bool| {
                send_request(id, key, expected, origin, signed, public, false)
            };
            let origin = "https://acme.example.test";
            let replay_key = "pms-files-reservation-bind";
            let expected_retained = serde_json::json!({
                "kind": "retained", "route": "generic", "compatibilityAdapter": false,
            });
            let retained = send_request("absent", replay_key, 1, origin, true, false, true).await.unwrap();
            assert_eq!(retained.status(), StatusCode::OK);
            let value: serde_json::Value = serde_json::from_slice(&to_bytes(retained.into_body(), 32768).await.unwrap()).unwrap();
            assert_eq!(value["data"], expected_retained);
            sqlx::raw_sql(
                r#"INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at)
                   VALUES('shared-compat-http','company','pms_reservation','files-reservation','record','voucher',4,1,'internal','[]',0,2,'draft','fixture-a',1,1);
                   INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at)
                   VALUES('shared-compat-http-event','company','shared-compat-http','fixture-a','set.created','{"compatibilityAdapter":true}',1);"#,
            ).execute(pool.raw()).await.unwrap();
            let compatibility = send_request("shared-compat-http", "shared-compat-http-key", 4, origin, true, false, true).await.unwrap();
            assert_eq!(compatibility.status(), StatusCode::OK);
            let value: serde_json::Value = serde_json::from_slice(&to_bytes(compatibility.into_body(), 32768).await.unwrap()).unwrap();
            assert_eq!(value["data"], serde_json::json!({
                "kind": "retained", "route": "generic", "compatibilityAdapter": true,
            }));
            let not_public = send_request("pms-files-set", replay_key, 1, origin, true, true, true).await.unwrap();
            assert_eq!(not_public.status(), StatusCode::NOT_FOUND);
            assert_eq!(send("pms-files-set", replay_key, 1, origin, false, false).await.unwrap().status(), StatusCode::UNAUTHORIZED);
            assert_eq!(send("pms-files-set", replay_key, 1, origin, true, true).await.unwrap().status(), StatusCode::NOT_FOUND);
            assert_eq!(send("pms-files-set", replay_key, 1, "https://northstar.example.test", true, false).await.unwrap().status(), StatusCode::FORBIDDEN);
            let replayed = send("pms-files-set", replay_key, 1, origin, true, false).await.unwrap();
            let status = replayed.status();
            let bytes = to_bytes(replayed.into_body(), 32768).await.unwrap();
            let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            if std::env::var("ERPX_ATTACHMENTS_V2").as_deref() == Ok("true") {
                assert_eq!(status, StatusCode::OK, "{value}");
                assert_eq!(value["data"], serde_json::to_value(&outputs[0]).unwrap());
                assert_eq!(value["context"]["companyId"], "company");
                assert_eq!(value["context"]["branchId"], serde_json::Value::Null);
                let routed = send_request("pms-files-set", replay_key, 1, origin, true, false, true).await.unwrap();
                let status = routed.status();
                let value: serde_json::Value = serde_json::from_slice(&to_bytes(routed.into_body(), 32768).await.unwrap()).unwrap();
                assert_eq!(status, StatusCode::OK, "{value}");
                assert_eq!(value["data"], serde_json::json!({"kind":"applied","result":outputs[0]}));
                let rejected = send_request("pms-files-set", replay_key, 2, origin, true, false, true).await.unwrap();
                assert_eq!(rejected.status(), StatusCode::CONFLICT);
                sqlx::query(
                    "INSERT INTO attachment_sets(id,company_id,branch_id,target_type,target_id,component_kind,purpose_key,expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at)
                     SELECT 'pms-fresh-set',company_id,branch_id,target_type,target_id,component_kind,purpose_key,2,policy_version,classification,audience_json,1,max_files,'draft',created_by,created_at,updated_at
                     FROM attachment_sets WHERE id='pms-files-set'",
                ).execute(pool.raw()).await.unwrap();
                let fresh = "pms-fresh-bind-command";
                let empty = send("pms-fresh-set", fresh, 2, origin, true, false).await.unwrap();
                assert_eq!(empty.status(), StatusCode::UNPROCESSABLE_ENTITY);
                let body = to_bytes(empty.into_body(), 32768).await.unwrap();
                let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(value["error"]["code"], "ATTACHMENT_SET_EMPTY");
                sqlx::raw_sql(
                    "INSERT INTO attachment_links(id,set_id,attachment_id,state,created_by,created_at,expires_at)
                     VALUES ('pms-fresh-link','pms-fresh-set','pms-files-source','draft','fixture-a',1000,10000);
                     UPDATE attachment_sets SET required_count=2 WHERE id='pms-fresh-set';",
                ).execute(pool.raw()).await.unwrap();
                let missing = send("pms-fresh-set", fresh, 2, origin, true, false).await.unwrap();
                assert_eq!(missing.status(), StatusCode::UNPROCESSABLE_ENTITY);
                let body = to_bytes(missing.into_body(), 32768).await.unwrap();
                let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(value["error"]["code"], "ATTACHMENT_REQUIRED");
                assert_eq!(value["error"]["message"], "At least 2 voucher file(s) are required.");
                sqlx::query("UPDATE attachment_sets SET required_count=1 WHERE id='pms-fresh-set'")
                    .execute(pool.raw()).await.unwrap();
                let applied = send("pms-fresh-set", fresh, 2, origin, true, false).await.unwrap();
                let status = applied.status();
                let body = to_bytes(applied.into_body(), 32768).await.unwrap();
                let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(status, StatusCode::OK, "{value}");
                assert_eq!(value["data"]["version"], 3);
                assert_eq!(value["data"]["manifest"][0]["linkId"], "pms-fresh-link");
                let count: i64 = sqlx::query_scalar("SELECT count(*) FROM command_receipts WHERE command_id=$1")
                    .bind(fresh).fetch_one(pool.raw()).await.unwrap();
                assert_eq!(count, 1);
            } else {
                assert_eq!(status, StatusCode::NOT_FOUND, "{value}");
                assert_eq!(value["error"]["code"], "ATTACHMENTS_DISABLED");
            }
        }).await;

    }).await;
}

#[tokio::test]
async fn mounted_staff_work_requires_signed_holding_session_and_serves_workspace() {
    use serde_json::{Value, json};

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let pool = &prepared.system.holdings[0];
        sqlx::raw_sql(
            r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
               VALUES ('*','custom_staff_work_mount','Staff Work mount',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
               VALUES ('*','custom_staff_work_mount',1,'["module.operations.read","records.read","records.write"]','[]','["holding"]','fixture',0);
               UPDATE assignments SET role='custom_staff_work_mount', modules_json='["operations"]'
               WHERE id='finance-fixture-a';
               INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,status)
               VALUES ('staff-secondary','company','staff-secondary','Staff Secondary','staff-secondary','active');
               INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)
               SELECT 'staff-secondary-a',user_id,role,modules_json,'staff-secondary',valid_from,valid_until,version,scope_kind
               FROM assignments WHERE id='finance-fixture-a';
               INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)
               VALUES ('staff-browser-person','fixture-a','staff-secondary','Staff browser fixture','TH','active','fixture-a',0,0);
               INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,job_title,currency,created_by,created_at,updated_at)
               VALUES ('staff-browser-employment','staff-browser-person','staff-secondary','employee','salaried','active','2020-01-01','Staff','THB','fixture-a',0,0);"#,
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let mut config = document(&prepared.system).await;
        config["operationsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            prepared.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let token = format!("__Host-erpx-product={}", prepared.maker_token.expose());
            let send = |host: &str, path: &str, session: Option<&str>| {
                let mut request = Request::builder().uri(path).header("host", host);
                if let Some(session) = session {
                    request = request.header("cookie", session);
                }
                router.clone().oneshot(request.body(Body::empty()).unwrap())
            };
            let path = "/api/v1/holdings/acme/staff-tasks";
            assert_eq!(send("acme.example.test", path, None).await.unwrap().status(), StatusCode::UNAUTHORIZED);
            assert_eq!(send("northstar.example.test", path, Some(&token)).await.unwrap().status(), StatusCode::NOT_FOUND);
            let response = send("acme.example.test", path, Some(&token)).await.unwrap();
            let status = response.status();
            assert_eq!(response.headers()["cache-control"], "private, no-store");
            let body = to_bytes(response.into_body(), 32768).await.unwrap();
            assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
            let reply: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(reply["data"], json!([]));
            assert_eq!(reply["context"]["companyId"], "company");

            sqlx::query(
                "UPDATE active_work_contexts SET company_id='staff-secondary', assignment_id='staff-secondary-a', revision=8 WHERE user_id='fixture-a'",
            )
            .execute(pool.raw())
            .await
            .unwrap();
            let rendered = |company: &str, assignment: &str, revision: &str| {
                let request = Request::builder()
                    .uri(path)
                    .header("host", "acme.example.test")
                    .header("cookie", &token)
                    .header("x-erpx-context-company", company)
                    .header("x-erpx-context-assignment", assignment)
                    .header("x-erpx-context-assignment-version", "3")
                    .header("x-erpx-context-revision", revision)
                    .body(Body::empty())
                    .unwrap();
                router.clone().oneshot(request)
            };
            let secondary = rendered("staff-secondary", "staff-secondary-a", "8")
                .await.unwrap();
            let status = secondary.status();
            let bytes = to_bytes(secondary.into_body(), 32768).await.unwrap();
            assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&bytes));
            let reply: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(reply["context"]["companyId"], "staff-secondary");
            assert_eq!(reply["context"]["assignmentId"], "staff-secondary-a");
            let stale = rendered("staff-secondary", "staff-secondary-a", "7").await.unwrap();
            assert_eq!(stale.status(), StatusCode::CONFLICT);
            let unrelated = rendered("outside", "staff-secondary-a", "8").await.unwrap();
            assert!(unrelated.status().is_client_error());

            let browser = |method: &str, route: &str, revision: &str, body: &'static str| {
                let request = Request::builder()
                    .method(method)
                    .uri(route)
                    .header("host", "acme.example.test")
                    .header("cookie", &token)
                    .header("origin", "https://acme.example.test")
                    .header("content-type", "application/json")
                    .header("idempotency-key", "staff-browser-create")
                    .header("x-erpx-api-transport", "public")
                    .header("x-erpx-context-company", "staff-secondary")
                    .header("x-erpx-context-assignment", "staff-secondary-a")
                    .header("x-erpx-context-assignment-version", "3")
                    .header("x-erpx-context-revision", revision)
                    .body(Body::from(body))
                    .unwrap();
                router.clone().oneshot(request)
            };
            let read = browser("GET", path, "8", "").await.unwrap();
            assert_eq!(read.status(), StatusCode::OK);
            let value: Value = serde_json::from_slice(&to_bytes(read.into_body(), 32768).await.unwrap()).unwrap();
            assert_eq!(value, json!({"data":[]}));
            let create = r#"{"title":"Inspect deliveries","assigneeUserId":"fixture-a"}"#;
            let stale = browser("POST", path, "7", create).await.unwrap();
            assert_eq!(stale.status(), StatusCode::CONFLICT);
            let mut receipts = Vec::new();
            for _ in 0..2 {
                let response = browser("POST", path, "8", create).await.unwrap();
                let status = response.status();
                let body = to_bytes(response.into_body(), 32768).await.unwrap();
                assert_eq!(status, StatusCode::OK, "{}", String::from_utf8_lossy(&body));
                let value: Value = serde_json::from_slice(&body).unwrap();
                assert!(value.get("context").is_none());
                assert!(value["data"]["id"].is_string());
                receipts.push(value);
            }
            assert_eq!(receipts[0], receipts[1]);
            let reroute = format!("{path}/approval/approval-1/reroute");
            let refused = browser("POST", &reroute, "8", "{}").await.unwrap();
            assert_eq!(refused.status(), StatusCode::NOT_FOUND);
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn mounted_admin_private_project_task_approval_reroute_replays_and_public_stays_hidden() {
    use serde_json::{Value, json};

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let pool = &prepared.system.holdings[0];
        sqlx::raw_sql(
            r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
               VALUES ('*','custom_reroute_admin','Reroute admin',false,1,'active'),
                      ('*','custom_reroute_writer','Reroute writer',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
               VALUES ('*','custom_reroute_admin',1,'["organization.manage","module.operations.read","records.read","records.write"]','[]','["holding"]','fixture',0),
                      ('*','custom_reroute_writer',1,'["module.operations.read","records.read","records.write"]','[]','["holding"]','fixture',0);
               UPDATE assignments SET role='custom_reroute_admin', modules_json='["operations"]', valid_from=0, valid_until=4102444800000
               WHERE id='finance-fixture-a';
               UPDATE assignments SET role='custom_reroute_writer', modules_json='["operations"]', valid_from=0, valid_until=4102444800000
               WHERE id='finance-fixture-b';
               INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)
               VALUES ('reroute-approver-person','reroute-approver','company','Reroute approver','TH','active','fixture-a',0,0);
               INSERT INTO hr_engagements(id,person_id,company_id,worker_type,employment_type,status,start_date,end_date,job_title,currency,created_by,created_at,updated_at)
               VALUES ('reroute-approver-engagement','reroute-approver-person','company','employee','salaried','active','2020-01-01','2999-12-31','Staff','THB','fixture-a',0,0);
               INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)
               VALUES ('reroute-approver-a','reroute-approver','custom_reroute_writer','[]','company',0,9000000000000,1,'holding');
               INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,version,reason,evidence,updated_at)
               VALUES ('company','projects',1,'active',0,1,'Project reroute fixture','synthetic evidence',0);
               INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
               SELECT 'reroute-project-grant',company_id,package_id,'fixture-a','fixture',NULL,
                 jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
               FROM company_package_grants WHERE company_id='company' AND package_id='projects';
               INSERT INTO staff_projects(id,company_id,title,description,owner_user_id,version,created_at,updated_at,lifecycle_status)
               VALUES ('reroute-project','company','Project reroute project','Fixture project','fixture-a',1,0,0,'active');
               INSERT INTO staff_tasks(id,company_id,project_id,title,creator_user_id,assignee_user_id,due_at,state,version,created_at,updated_at)
               VALUES ('reroute-task','company','reroute-project','Project reroute task','fixture-b','fixture-b',4102444800000,'start_approval',3,1,1);
               INSERT INTO approval_instances(id,company_id,record_type,record_id,phase,cycle,requester_user_id,assignee_user_id,state,current_step,version,created_at,updated_at)
               VALUES ('reroute-approval','company','task','reroute-task','start',1,'fixture-b','fixture-b','pending',0,2,1,1);
               INSERT INTO approval_steps(id,instance_id,ordinal,approver_user_id,authority,state)
               VALUES ('reroute-step','reroute-approval',0,'fixture-b','named','pending');
               INSERT INTO flow_routes(company_id,kind,record_id,version,defaults_revision,steps_json,created_at)
               VALUES ('company','staff_task','reroute-task',1,1,'{"start_0":{"primaryUserId":"fixture-b"}}',1);"#,
        )
        .execute(pool.raw())
        .await
        .unwrap();
        let mut config = document(&prepared.system).await;
        config["operationsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            prepared.system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            let route = "/api/v1/holdings/acme/staff-tasks/approval/reroute-approval/reroute";
            let body = r#"{"approverUserId":"reroute-approver","reason":"Current approver is unavailable","expectedVersion":3,"instanceVersion":2}"#;
            let call = |cookie: Option<String>, assignment: &str, revision: &str, public: bool| {
                let mut request = Request::builder()
                    .method("POST")
                    .uri(route)
                    .header("host", "acme.example.test")
                    .header("origin", "https://acme.example.test")
                    .header("content-type", "application/json")
                    .header("idempotency-key", "reroute-admin-private-key")
                    .header("x-erpx-context-company", "company")
                    .header("x-erpx-context-assignment", assignment)
                    .header("x-erpx-context-assignment-version", "3")
                    .header("x-erpx-context-revision", revision);
                if let Some(cookie) = cookie {
                    request = request.header("cookie", cookie);
                }
                if public {
                    request = request.header("x-erpx-api-transport", "public");
                }
                let request = request.body(Body::from(body)).unwrap();
                let router = router.clone();
                async move {
                    let response = router.oneshot(request).await.unwrap();
                    let status = response.status();
                    let bytes = to_bytes(response.into_body(), 32768).await.unwrap();
                    (status, serde_json::from_slice::<Value>(&bytes).unwrap())
                }
            };
            let counts = || {
                sqlx::query_as::<_, (i64, i64, i64, i64)>(
                    "SELECT (SELECT count(*) FROM command_receipts WHERE command_id='reroute-admin-private-key'),
                            (SELECT count(*) FROM approval_decisions WHERE command_id='reroute-admin-private-key'),
                            (SELECT count(*) FROM audit_events WHERE command_id='reroute-admin-private-key'),
                            (SELECT count(*) FROM outbox_events WHERE command_id='reroute-admin-private-key')",
                )
                .fetch_one(pool.raw())
            };
            let state = || {
                sqlx::query_as::<_, (String, i64, i64)>(
                    "SELECT (SELECT approver_user_id FROM approval_steps WHERE id='reroute-step'),
                            (SELECT version FROM staff_tasks WHERE id='reroute-task'),
                            (SELECT version FROM approval_instances WHERE id='reroute-approval')",
                )
                .fetch_one(pool.raw())
            };
            let admin = Some(format!("__Host-erpx-product={}", prepared.maker_token.expose()));
            let writer = Some(format!("__Host-erpx-product={}", prepared.reviewer_token.expose()));
            assert_eq!(state().await.unwrap(), ("fixture-b".to_owned(), 3, 2));
            let (status, denied) = call(admin.clone(), "finance-fixture-a", "7", true).await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{denied}");
            let (status, denied) = call(None, "finance-fixture-a", "7", false).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{denied}");
            let (status, denied) = call(writer, "finance-fixture-b", "7", false).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
            assert_eq!(denied["error"]["code"], "TASK_REROUTE_FORBIDDEN");
            let (status, denied) = call(admin.clone(), "finance-fixture-a", "6", false).await;
            assert_eq!(status, StatusCode::CONFLICT, "{denied}");
            assert_eq!(counts().await.unwrap(), (0, 0, 0, 0));
            assert_eq!(state().await.unwrap(), ("fixture-b".to_owned(), 3, 2));
            let (status, first) = call(admin.clone(), "finance-fixture-a", "7", false).await;
            assert_eq!(status, StatusCode::OK, "{first}");
            assert_eq!(
                first["data"],
                json!({"id":"reroute-task","instanceId":"reroute-approval","version":4})
            );
            assert_eq!(first["context"]["companyId"], "company");
            assert_eq!(first["context"]["assignmentId"], "finance-fixture-a");
            assert_eq!(
                call(admin, "finance-fixture-a", "7", false).await,
                (StatusCode::OK, first)
            );
            assert_eq!(state().await.unwrap(), ("reroute-approver".to_owned(), 4, 3));
            assert_eq!(counts().await.unwrap(), (1, 1, 1, 1));
            let decision: (String, String, String, String) = sqlx::query_as(
                "SELECT action,previous_approver_user_id,approver_user_id,reason FROM approval_decisions WHERE command_id='reroute-admin-private-key'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(
                decision,
                (
                    "reroute".into(),
                    "fixture-b".into(),
                    "reroute-approver".into(),
                    "Current approver is unavailable".into()
                )
            );
            let steps: String = sqlx::query_scalar(
                "SELECT steps_json FROM flow_routes WHERE company_id='company' AND kind='staff_task' AND record_id='reroute-task'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert!(steps.contains("reroute-approver"), "{steps}");
            let notification: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM staff_notifications WHERE record_type='task' AND record_id='reroute-task' AND user_id='reroute-approver' AND message='Approval rerouted to you'",
            )
            .fetch_one(pool.raw())
            .await
            .unwrap();
            assert_eq!(notification, 1);
        })
        .await;
    })
    .await;
}

#[tokio::test]
async fn shared_files_bind_witness_rechecks_scoped_compatibility_event() {
    use erpx_platform_composition::field_attachment_link_routing::{
        BindSetRoute, NativeGenericBindOwner, inspect_bind_set_routing,
        lock_bind_set_routing_sources,
    };
    use erpx_platform_runtime_server::public::postgres::PgTransactionError;
    use erpx_platform_shared_server::public::CompanyId;

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let pool = &prepared.system.holdings[0];
        sqlx::raw_sql(
            r#"INSERT INTO attachment_sets(id,company_id,target_type,target_id,component_kind,purpose_key,
                   expected_target_version,policy_version,classification,audience_json,required_count,max_files,state,created_by,created_at,updated_at)
               VALUES ('shared-compat-set','company','pms_reservation','reservation-1','record','voucher',
                   1,1,'confidential','[]',0,10,'draft','fixture-a',1,1),
                      ('shared-brand-set','company','holding_brand','brand-1','publication','logo',
                   1,1,'confidential','[]',0,10,'draft','fixture-a',1,1),
                      ('shared-action-set','company','pms_task','task-1','action','evidence',
                   1,1,'confidential','[]',0,10,'draft','fixture-a',1,1);
               INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at)
               VALUES ('shared-foreign-event','other-company','shared-compat-set','fixture-a','set.created','{"compatibilityAdapter":true}',1),
                      ('shared-own-event','company','shared-compat-set','fixture-a','set.created','{"compatibilityAdapter":false}',1);"#,
        ).execute(pool.raw()).await.unwrap();

        let mut tx = pool.raw().begin().await.unwrap();
        sqlx::query("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE")
            .execute(&mut *tx).await.unwrap();
        lock_bind_set_routing_sources(&mut tx).await.unwrap();
        let company = CompanyId::new("company").unwrap();
        let route = inspect_bind_set_routing(&mut tx, &company, "shared-compat-set").await.unwrap();
        assert_eq!(route.route(), BindSetRoute::Generic);
        assert_eq!(route.scoped_target(), Some(("pms_reservation", "reservation-1")));
        assert!(!route.uses_compatibility_adapter());
        assert_eq!(route.native_generic_owner(), Some(NativeGenericBindOwner::PmsRecord));
        route.require_current(&mut tx).await.unwrap();

        sqlx::query(
            r#"INSERT INTO attachment_events(id,company_id,set_id,actor_id,action,details_json,created_at)
               VALUES ('shared-later-event','company','shared-compat-set','fixture-a','set.created','{"compatibilityAdapter":true}',2)"#,
        ).execute(&mut *tx).await.unwrap();
        let changed = route.require_current(&mut tx).await.unwrap_err();
        assert!(matches!(changed, PgTransactionError::Business(error) if error.code == "FILES_BIND_SET_ROUTE_CHANGED"));
        let updated = inspect_bind_set_routing(&mut tx, &company, "shared-compat-set").await.unwrap();
        assert!(updated.uses_compatibility_adapter());
        assert_eq!(updated.native_generic_owner(), None);
        let foreign = CompanyId::new("other-company").unwrap();
        let other = inspect_bind_set_routing(&mut tx, &foreign, "shared-compat-set").await.unwrap();
        assert_eq!(other.scoped_target(), None);
        assert!(!other.uses_compatibility_adapter());
        assert_eq!(other.native_generic_owner(), None);
        let brand = inspect_bind_set_routing(&mut tx, &company, "shared-brand-set").await.unwrap();
        assert_eq!(brand.native_generic_owner(), Some(NativeGenericBindOwner::BrandPublication));
        let action = inspect_bind_set_routing(&mut tx, &company, "shared-action-set").await.unwrap();
        assert_eq!(action.native_generic_owner(), None);
        tx.rollback().await.unwrap();
    }).await;
}
#[cfg(feature = "existing-business")]
#[tokio::test]
async fn mounted_messaging_workspace_preserves_selected_scope_and_purchase() {
    use serde_json::json;

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let system = &prepared.system;
        let db = system.holdings[0].raw();
        sqlx::raw_sql(
            r#"UPDATE assignments SET modules_json='[]' WHERE id='finance-fixture-a';
               INSERT INTO messaging_teams(id,company_id,name,owner_id,created_at)
                 VALUES('workspace-visible-team','company','Visible team','fixture-a',1),
                       ('workspace-hidden-team','company','Hidden team','fixture-b',1);
               INSERT INTO messaging_team_members(team_id,user_id)
                 VALUES('workspace-visible-team','fixture-a');
               INSERT INTO messaging_rooms(id,company_id,kind,name,owner_id,team_id,private,last_seq,created_at)
                 VALUES('workspace-visible-room','company','channel','Visible room','fixture-a','workspace-visible-team',false,2,1),
                       ('workspace-hidden-room','company','channel','Hidden room','fixture-b','workspace-hidden-team',false,0,1),
                       ('workspace-private-room','company','channel','Private room','fixture-b','workspace-visible-team',true,0,1);
               INSERT INTO messaging_room_members(room_id,user_id)
                 VALUES('workspace-hidden-room','fixture-a');
               INSERT INTO messaging_messages(id,room_id,seq,sender_id,sender_name,body,created_at)
                 VALUES('workspace-own-message','workspace-visible-room',1,'fixture-a','Original actor','My message',1),
                       ('workspace-team-message','workspace-visible-room',2,'fixture-b','Other actor','Team message',2);"#,
        ).execute(db).await.unwrap();

        let mut config = document(system).await;
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["operationsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        let get = |tail: &str, version: &str| {
            Request::builder().uri(format!("/api/v1/holdings/acme/messaging{tail}"))
                .header("host", "acme.example.test")
                .header("cookie", format!("__Host-erpx-product={}", prepared.maker_token.expose()))
                .header("x-erpx-context-company", "company")
                .header("x-erpx-context-assignment", "finance-fixture-a")
                .header("x-erpx-context-revision", "7")
                .header("x-erpx-context-assignment-version", version)
                .body(Body::empty()).unwrap()
        };
        let call = |request: Request<Body>| {
            let router = router.clone();
            async move {
                let response = router.oneshot(request).await.unwrap();
                let status = response.status();
                let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
                let value = serde_json::from_slice(&bytes).unwrap_or_else(|_| json!(String::from_utf8_lossy(&bytes)));
                (status, value)
            }
        };
        let enforce = std::env::var("ERPX_APPS_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced");
        check_and_close(runtime, async {
            let (status, stale) = call(get("", "999")).await;
            assert_eq!(status, StatusCode::CONFLICT, "{stale}");
            if enforce {
                let (status, empty) = call(get("", "3")).await;
                assert_eq!(status, StatusCode::OK, "{empty}");
                assert_eq!(empty["data"]["rooms"], json!([]));
                assert_eq!(empty["data"]["purchase"]["history"], false);
                let (status, denied) = call(get("/rooms/workspace-visible-room/messages", "3")).await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
                assert_eq!(denied["error"]["code"], "PACKAGE_REQUIRED");
                sqlx::raw_sql(
                    r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,version,reason,evidence,updated_at)
                      VALUES('company','work',1,'active',0,1,'Messaging overview fixture','Synthetic evidence',0),
                            ('company','work-messages',1,'active',0,1,'Messaging overview fixture','Synthetic evidence',0);
                      INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                      SELECT 'messaging-read-grant-'||package_id,company_id,package_id,'fixture-a','fixture',NULL,
                        jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                        'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                      FROM company_package_grants WHERE company_id='company' AND package_id IN ('work','work-messages');"#,
                ).execute(db).await.unwrap();
            }
            let (status, overview) = call(get("", "3")).await;
            assert_eq!(status, StatusCode::OK, "{overview}");
            let rooms = overview["data"]["rooms"].as_array().unwrap();
            assert_eq!(rooms.iter().find(|room| room["id"] == "workspace-visible-room").unwrap()["unread"], 1);
            assert!(!rooms.iter().any(|room| room["id"] == "workspace-hidden-room" || room["id"] == "workspace-private-room"));
            assert!(!overview["data"]["teams"].as_array().unwrap().iter().any(|team| team["id"] == "workspace-hidden-team"));
            let ensured: bool = sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM messaging_rooms WHERE id='org-channel-company')")
                .fetch_one(db).await.unwrap();
            assert!(ensured);
            if enforce {
                sqlx::raw_sql(
                    r#"INSERT INTO organization_nodes(id,kind,slug,display_name,parent_id,company_id,branch_id,status)
                          VALUES('messaging-later-branch','branch','messaging-later','Later branch','company','company',NULL,'active');
                       WITH before AS MATERIALIZED (
                         SELECT jsonb_build_object('companyId',company_id,'packageId',package_id,
                           'packageVersion',package_version,'state',state,'startsAt',starts_at,
                           'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence) image
                         FROM company_package_grants
                         WHERE company_id='company' AND package_id='work-messages'
                       ), changed AS (
                         UPDATE company_package_grants SET state='draining',version=2,updated_at=1
                         WHERE company_id='company' AND package_id='work-messages' RETURNING *
                       )
                       INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                       SELECT 'messaging-read-grant-draining',company_id,package_id,'fixture-a','fixture',before.image,
                         jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                           'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),1
                       FROM changed CROSS JOIN before;"#,
                ).execute(db).await.unwrap();
                let (status, draining) = call(get("", "3")).await;
                assert_eq!(status, StatusCode::OK, "{draining}");
                assert_eq!(draining["data"]["purchase"]["newWork"], false);
                assert_eq!(draining["data"]["purchase"]["history"], true);
                let provisioned: bool = sqlx::query_scalar(
                    "SELECT EXISTS(SELECT 1 FROM messaging_rooms WHERE id='org-channel-messaging-later-branch')",
                ).fetch_one(db).await.unwrap();
                assert!(!provisioned);
            }
            let (status, history) = call(get("/rooms/workspace-visible-room/messages?limit=1", "3")).await;
            assert_eq!(status, StatusCode::OK, "{history}");
            assert_eq!(history["data"]["hasMore"], true);
            assert_eq!(history["data"]["messages"][0]["senderId"], "fixture-b");
            assert_eq!(call(get("/rooms/workspace-hidden-room/messages", "3")).await.0, StatusCode::NOT_FOUND);

            sqlx::raw_sql(
                r#"INSERT INTO messaging_messages(id,room_id,seq,sender_id,sender_name,body,created_at)
                     SELECT 'workspace-page-'||seq,'workspace-visible-room',seq,'fixture-b','Other actor',
                       'Message '||seq,seq FROM generate_series(3,56) seq;
                   UPDATE messaging_rooms SET last_seq=56 WHERE id='workspace-visible-room';
                   INSERT INTO messaging_files(id,room_id,message_id,created_by,original_name,media_type,bytes,object_key,checksum,created_at)
                     VALUES('workspace-bound-file','workspace-visible-room','workspace-team-message','fixture-b',
                       'evidence.txt','text/plain',10,'workspace-bound-file','fixture',2),
                       ('workspace-draft-file','workspace-visible-room',NULL,'fixture-b',
                        'private.txt','text/plain',8,'workspace-draft-file','fixture',2);"#,
            ).execute(db).await.unwrap();
            let route = "/rooms/workspace-visible-room/messages";
            let (status, latest) = call(get(route, "3")).await;
            assert_eq!(status, StatusCode::OK, "{latest}");
            assert_eq!(latest["data"]["hasMore"], true);
            let sequences = |payload: &serde_json::Value| {
                payload["data"]["messages"].as_array().unwrap().iter()
                    .map(|item| item["seq"].as_i64().unwrap()).collect::<Vec<_>>()
            };
            assert_eq!(sequences(&latest), (7..=56).collect::<Vec<_>>());
            let (status, earlier) = call(get(&format!("{route}?before=7"), "3")).await;
            assert_eq!(status, StatusCode::OK, "{earlier}");
            assert_eq!(earlier["data"]["hasMore"], false);
            assert_eq!(sequences(&earlier), (1..=6).collect::<Vec<_>>());
            assert_eq!(earlier["data"]["messages"][1]["files"], json!([{
                "id":"workspace-bound-file", "message_id":"workspace-team-message",
                "name":"evidence.txt", "type":"text/plain", "bytes":10, "created_at":2
            }]));
            let (status, following) = call(get(&format!("{route}?after=1"), "3")).await;
            assert_eq!(status, StatusCode::OK, "{following}");
            assert_eq!(following["data"]["hasMore"], true);
            assert_eq!(sequences(&following), (2..=51).collect::<Vec<_>>());
            let (status, invalid) = call(get(&format!("{route}?before=3&after=1"), "3")).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{invalid}");
            assert_eq!(invalid["error"]["code"], "CURSOR_INVALID");
            assert_eq!(call(get(route, "999")).await.0, StatusCode::CONFLICT);
            sqlx::query("DELETE FROM messaging_team_members WHERE team_id='workspace-visible-team' AND user_id='fixture-a'")
                .execute(db).await.unwrap();
            assert_eq!(call(get(route, "3")).await.0, StatusCode::NOT_FOUND);

            sqlx::raw_sql(
                r#"INSERT INTO organization_nodes(id,kind,slug,display_name,company_id,status)
                     VALUES('messaging-secondary','company','messaging-secondary','Messaging Secondary','messaging-secondary','active');
                   INSERT INTO assignments(id,user_id,role,modules_json,company_id,valid_from,valid_until,version,scope_kind)
                     SELECT 'messaging-secondary-a',user_id,role,modules_json,'messaging-secondary',valid_from,valid_until,version,scope_kind
                     FROM assignments WHERE id='finance-fixture-a';
                   UPDATE active_work_contexts SET company_id='messaging-secondary',assignment_id='messaging-secondary-a',revision=8
                     WHERE user_id='fixture-a';"#,
            ).execute(db).await.unwrap();
            let secondary = Request::builder()
                .uri("/api/v1/holdings/acme/messaging")
                .header("host", "acme.example.test")
                .header("cookie", format!("__Host-erpx-product={}", prepared.maker_token.expose()))
                .header("x-erpx-context-company", "messaging-secondary")
                .header("x-erpx-context-assignment", "messaging-secondary-a")
                .header("x-erpx-context-revision", "8")
                .header("x-erpx-context-assignment-version", "3")
                .body(Body::empty()).unwrap();
            let (status, payload) = call(secondary).await;
            assert_eq!(status, StatusCode::OK, "{payload}");
            assert!(!payload["data"]["rooms"].as_array().unwrap().iter().any(|room| room["id"] == "workspace-visible-room"));
            if enforce {
                assert_eq!(payload["data"]["purchase"]["history"], false);
            }
            assert_eq!(call(get("", "3")).await.0, StatusCode::CONFLICT);
        }).await;
    }).await;
}

#[tokio::test]
async fn retired_brand_statement_kinds_are_rejected_by_signed_ingress() {
    use serde_json::{Value, json};

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let system = &prepared.system;
        sqlx::raw_sql(
            r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
               VALUES('*','brand-wire-probe','Brand wire probe',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
               VALUES('*','brand-wire-probe',1,'["records.read","module.collaboration.read"]','[]','["holding"]','fixture-a',0);
               UPDATE assignments SET role='brand-wire-probe',modules_json='["collaboration"]'
               WHERE id='finance-fixture-a';"#,
        )
        .execute(system.holdings[0].raw())
        .await
        .unwrap();

        let mut config = document(system).await;
        let target = json!([{"holdingId":"h001","companyId":"company"}]);
        config["financeJournalReads"] = target.clone();
        config["operationsCompanies"] = target;
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        )
        .await
        .unwrap();
        let router = runtime.router();
        check_and_close(runtime, async {
            for kind in [None, Some("brand_attachment_image"), Some("brand_organization_image")] {
                let request = Request::builder()
                    .method("POST")
                    .uri("/api/v1/holdings/acme/collaboration/notification-statement")
                    .header("host", "acme.example.test")
                    .header("origin", "https://acme.example.test")
                    .header("cookie", format!("__Host-erpx-product={}", prepared.maker_token.expose()))
                    .body(Body::from(json!({
                        "companyId": "company",
                        "userId": "fixture-a",
                        "recordType": "holding_brand",
                        "recordId": "h001",
                        "recordVersion": 1,
                        "message": "Synthetic statement",
                        "now": 1,
                        "idempotencyKey": "retired-brand-wire",
                        "targetKind": "holding_brand",
                        "kind": kind,
                    }).to_string()))
                    .unwrap();
                let response = router.clone().oneshot(request).await.unwrap();
                let status = response.status();
                let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
                let payload: Value = serde_json::from_slice(&bytes).unwrap_or_else(|_| {
                    panic!("unexpected response {status}: {}", String::from_utf8_lossy(&bytes))
                });
                if kind.is_some() {
                    assert_eq!(status, StatusCode::BAD_REQUEST, "{payload}");
                    assert_eq!(payload["error"]["code"], "NOTIFICATION_STATEMENT_INVALID");
                    assert!(payload.get("data").is_none());
                } else {
                    assert_eq!(status, StatusCode::OK, "{payload}");
                    assert!(payload["data"]["sql"].as_str().unwrap().starts_with("INSERT"));
                }
            }
        }).await;
    }).await;
}

#[tokio::test]
async fn mounted_candidate_privacy_preserves_company_legal_authority_and_purchase() {
    use serde_json::{Value, json};

    account::with_system(|system| async move {
        let prepared = finance_facts::setup_without_finance_references(system).await;
        let system = &prepared.system;
        let db = system.holdings[0].raw();
        sqlx::raw_sql(
            r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
                 VALUES ('*','candidate_privacy_fixture','Synthetic privacy role',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
                 VALUES ('*','candidate_privacy_fixture',1,'["legal.hold","legal.hold.release","legal.destroy","people.manage"]','[]','["holding"]','fixture',0);
               UPDATE assignments SET role='candidate_privacy_fixture',modules_json='["legal"]'
                 WHERE id IN ('finance-fixture-a','finance-fixture-b');
               INSERT INTO talent_candidates(id,company_id,legal_name,email,phone,consent_evidence,
                 consented_at,retention_until,created_by,created_at,updated_at)
                 VALUES ('candidate-native','company','Synthetic candidate','candidate@example.test','12345',
                           'Synthetic consent',0,'2028-01-01','fixture-a',0,0),
                        ('candidate-retained','company','Retained candidate','retained-candidate@example.test',NULL,
                           'Synthetic consent',0,'2028-01-01','fixture-a',0,0),
                        ('candidate-foreign','foreign-company','Foreign candidate','foreign@example.test',NULL,
                           'Synthetic consent',0,'2028-01-01','fixture-b',0,0);"#,
        ).execute(db).await.unwrap();
        let mut config = document(system).await;
        config["financeJournalReads"] = json!([{"holdingId":"h001","companyId":"company"}]);
        config["operationsCompanies"] = json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble_development_api(
            DevelopmentApiConfiguration::parse(&config.to_string()).unwrap(),
            system.scenario.clock.clone(),
            Arc::new(SystemAuthenticationSecrets),
        ).await.unwrap();
        let router = runtime.router();
        let send = |reviewer: bool, candidate: &str, action: &str, version: i32, key: &str, revision: &str| {
            let token = if reviewer { &prepared.reviewer_token } else { &prepared.maker_token };
            let assignment = if reviewer { "finance-fixture-b" } else { "finance-fixture-a" };
            let request = Request::builder()
                .method("POST")
                .uri(format!("/api/v1/holdings/acme/talent/candidates/{candidate}/privacy"))
                .header("host", "acme.example.test")
                .header("cookie", format!("__Host-erpx-product={}", token.expose()))
                .header("content-type", "application/json")
                .header("idempotency-key", key)
                .header("x-erpx-context-company", "company")
                .header("x-erpx-context-assignment", assignment)
                .header("x-erpx-context-revision", revision)
                .header("x-erpx-context-assignment-version", "3")
                .body(Body::from(json!({
                    "action":action, "expectedVersion":version, "reason":"Synthetic independent privacy witness",
                }).to_string())).unwrap();
            let router = router.clone();
            async move {
                let response = router.oneshot(request).await.unwrap();
                let status = response.status();
                let bytes = to_bytes(response.into_body(), 65536).await.unwrap();
                let value = serde_json::from_slice::<Value>(&bytes)
                    .unwrap_or_else(|_| json!(String::from_utf8_lossy(&bytes)));
                (status, value)
            }
        };
        check_and_close(runtime, async {
            let (status, stale) = send(false, "candidate-native", "hold", 1, "privacy-stale", "999").await;
            assert_eq!(status, StatusCode::CONFLICT, "{stale}");
            let (status, hidden) = send(false, "candidate-foreign", "hold", 1, "privacy-hidden", "7").await;
            assert_eq!(status, StatusCode::NOT_FOUND, "{hidden}");
            let enforce = std::env::var("ERPX_TALENT_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced");
            if enforce {
                let (status, denied) = send(false, "candidate-native", "hold", 1, "privacy-hold", "7").await;
                assert_eq!(status, StatusCode::FORBIDDEN, "{denied}");
                assert_eq!(denied["error"]["code"], "PACKAGE_REQUIRED");
                sqlx::raw_sql(
                    r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,
                          starts_at,version,reason,evidence,updated_at)
                         VALUES('company','recruit',1,'active',0,1,'Recruit privacy fixture','Synthetic evidence',0);
                       INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                         SELECT 'privacy-recruit-active',company_id,package_id,'fixture-a','fixture',NULL,
                           jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                            'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
                         FROM company_package_grants WHERE company_id='company' AND package_id='recruit';
                       INSERT INTO company_package_history_rights(company_id,package_id,package_version,
                           source_event_id,source_image,source_grant_version,retained_at)
                         VALUES('company','recruit',1,'privacy-recruit-active','after',1,0);"#,
                ).execute(db).await.unwrap();
            }
            let (status, held) = send(false, "candidate-native", "hold", 1, "privacy-hold", "7").await;
            assert_eq!(status, StatusCode::OK, "{held}");
            assert_eq!(held["context"]["assignmentId"], "finance-fixture-a");
            assert_eq!(held["data"], json!({"id":"candidate-native","status":"active","version":2,"privacyHold":true}));
            let (status, withdrawn) = send(false, "candidate-native", "withdraw", 2, "privacy-withdraw", "7").await;
            assert_eq!(status, StatusCode::OK, "{withdrawn}");
            let (status, blocked) = send(true, "candidate-native", "erase", 3, "privacy-blocked", "7").await;
            assert_eq!(status, StatusCode::CONFLICT, "{blocked}");
            assert_eq!(blocked["error"]["code"], "CANDIDATE_ERASURE_BLOCKED");
            let (status, released) = send(true, "candidate-native", "release", 3, "privacy-release", "7").await;
            assert_eq!(status, StatusCode::OK, "{released}");
            let (status, same) = send(false, "candidate-native", "erase", 4, "privacy-self", "7").await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{same}");
            assert_eq!(same["error"]["code"], "SELF_APPROVAL");
            let (status, erased) = send(true, "candidate-native", "erase", 4, "privacy-erase", "7").await;
            assert_eq!(status, StatusCode::OK, "{erased}");
            assert_eq!(erased["data"], json!({"id":"candidate-native","status":"erased","version":5,"privacyHold":false}));
            assert_eq!(send(true, "candidate-native", "erase", 4, "privacy-erase", "7").await, (status, erased));

            let session: String = sqlx::query_scalar(
                "SELECT session_id FROM active_work_contexts WHERE assignment_id='finance-fixture-a'",
            ).fetch_one(db).await.unwrap();
            let session_json = serde_json::to_string(&session).unwrap();
            // Ordered JSON.stringify envelope written by the prior People Payroll Workflow ledger.
            let legacy_identity = format!(
                r#"{{"actor":"fixture-a","assignment":"finance-fixture-a","role":"candidate_privacy_fixture","authority":{{"sessionId":{session_json},"revision":7,"assignmentVersion":3}},"company":"company","branch":null,"department":null,"operation":"talent.privacy.hold","recordId":"candidate-native","input":{{"action":"hold","expectedVersion":1,"reason":"Synthetic independent privacy witness"}}}}"#,
            );
            let legacy_result = json!({"id":"candidate-native","status":"active","version":2,"privacyHold":true});
            let legacy_authority = json!({
                "role":"candidate_privacy_fixture", "assignmentId":"finance-fixture-a",
                "sessionId":session, "revision":7, "assignmentVersion":3,
                "companyId":"company", "branchId":null, "departmentId":null,
            });
            sqlx::query(
                "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,created_at,authority_json)
                 VALUES('privacy-legacy-hold','talent.privacy.hold','fixture-a',
                   encode(sha256(convert_to($1,'UTF8')),'hex'),'candidate-native',$2,0,$3)",
            )
            .bind(legacy_identity)
            .bind(legacy_result.to_string())
            .bind(legacy_authority.to_string())
            .execute(db).await.unwrap();
            let (status, replayed) = send(false, "candidate-native", "hold", 1, "privacy-legacy-hold", "7").await;
            assert_eq!(status, StatusCode::OK, "{replayed}");
            assert_eq!(replayed["data"], legacy_result);
            let (status, wrong) = send(false, "candidate-native", "hold", 2, "privacy-legacy-hold", "7").await;
            assert_eq!(status, StatusCode::CONFLICT, "{wrong}");
            assert_eq!(wrong["error"]["code"], "TALENT_CANDIDATE_IDEMPOTENCY_CONFLICT");
            let replay_write_counts: (i64, i64, i64, i64) = sqlx::query_as(
                "SELECT (SELECT version FROM talent_candidates WHERE id='candidate-native'),
                        (SELECT count(*) FROM command_receipts WHERE command_id='privacy-legacy-hold'),
                        (SELECT count(*) FROM audit_events WHERE command_id='privacy-legacy-hold'),
                        (SELECT count(*) FROM outbox_events WHERE command_id='privacy-legacy-hold')",
            ).fetch_one(db).await.unwrap();
            assert_eq!(replay_write_counts, (5, 1, 0, 0));
            let events: Vec<String> = sqlx::query_scalar(
                "SELECT action FROM talent_candidate_privacy_events WHERE candidate_id='candidate-native' ORDER BY candidate_version",
            ).fetch_all(db).await.unwrap();
            assert_eq!(events, ["hold", "withdraw", "release", "erase"]);
            let redacted: (String, String, Option<String>, i64, bool) = sqlx::query_as(
                "SELECT legal_name,email,phone,version,privacy_hold FROM talent_candidates WHERE id='candidate-native'",
            ).fetch_one(db).await.unwrap();
            assert_eq!(redacted, ("Erased recruitment contact".to_owned(), "candidate-native@erased.invalid".to_owned(), None, 5, false));
            let audit_counts: (i64, i64) = sqlx::query_as(
                "SELECT (SELECT count(*) FROM audit_events WHERE record_id='candidate-native' AND action LIKE 'talent.privacy.%'),
                        (SELECT count(*) FROM outbox_events WHERE aggregate_id='candidate-native' AND event_type LIKE 'talent.privacy.%')",
            ).fetch_one(db).await.unwrap();
            assert_eq!(audit_counts, (4, 4));

            if enforce {
                let (status, retained_hold) = send(false, "candidate-retained", "hold", 1, "privacy-retained-hold", "7").await;
                assert_eq!(status, StatusCode::OK, "{retained_hold}");
                for (state, version) in [("draining", 2_i32), ("inactive", 3_i32)] {
                    // Exact audited package transition. Commercial obligations have their own leased integration.
                    sqlx::query(
                        "WITH prior AS MATERIALIZED (
                             SELECT jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                               'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence) value
                             FROM company_package_grants WHERE company_id='company' AND package_id='recruit'
                         ), changed AS (
                             UPDATE company_package_grants SET state=$1,version=$2,updated_at=0
                             WHERE company_id='company' AND package_id='recruit' RETURNING *
                         )
                         INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                         SELECT 'privacy-recruit-'||changed.state,changed.company_id,changed.package_id,'fixture-a','fixture',prior.value,
                           jsonb_build_object('companyId',changed.company_id,'packageId',changed.package_id,'packageVersion',changed.package_version,
                            'state',changed.state,'startsAt',changed.starts_at,'endsAt',changed.ends_at,'version',changed.version,
                            'reason',changed.reason,'evidence',changed.evidence),0
                         FROM changed CROSS JOIN prior",
                    ).bind(state).bind(version).execute(db).await.unwrap();
                    let (status, withdrawal) = send(false, "candidate-retained", "withdraw", 2, "privacy-retained-withdraw", "7").await;
                    assert_eq!(status, StatusCode::OK, "{withdrawal}");
                    assert_eq!(withdrawal["data"], json!({"id":"candidate-retained","status":"withdrawn","version":3,"privacyHold":true}));
                }
                let (status, held) = send(true, "candidate-retained", "erase", 3, "privacy-retained-erase", "7").await;
                assert_eq!(status, StatusCode::CONFLICT, "{held}");
                assert_eq!(held["error"]["code"], "CANDIDATE_ERASURE_BLOCKED");
                let count: i64 = sqlx::query_scalar(
                    "SELECT count(*) FROM talent_candidate_privacy_events WHERE candidate_id='candidate-retained'",
                ).fetch_one(db).await.unwrap();
                assert_eq!(count, 2);
            }
        }).await;
    }).await;
}

#[cfg(feature = "existing-business")]
#[tokio::test]
async fn native_social_draft_commands_require_new_work_and_preserve_native_history() {
    use axum::{
        body::{Body, to_bytes},
        http::{Request, StatusCode},
    };
    use erpx_collaboration_server::public::social_http::social_router;
    use erpx_platform_composition::collaboration::{
        SocialBackend, SocialConfiguration, SocialService, social_target,
    };
    use erpx_platform_composition::finance_journal_detail_http::FinanceJournalReadScopeHeaders;
    use erpx_platform_shared_server::public::{CompanyId, HoldingId};
    use serde_json::{Value, json};
    use tower::ServiceExt;

    account::with_system(|system| async move {
        let p = finance_facts::setup_with_finance(system, false).await;
        let db = p.system.holdings[0].raw();
        sqlx::raw_sql(
            r#"INSERT INTO iam_roles(company_id,id,name,built_in,published_revision,status)
               VALUES('*','draft_purchase_fixture','Social draft fixture',false,1,'active');
               INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)
               VALUES('*','draft_purchase_fixture',1,'["records.read","records.write","module.collaboration.read"]','[]','["holding"]','fixture',0);
               UPDATE assignments SET role='draft_purchase_fixture',modules_json='["collaboration"]' WHERE id='finance-fixture-a';"#
        ).execute(db).await.unwrap();

        let backend = SocialBackend::new(
            Arc::new(account::fixture::account::policy()),
            Arc::new(FinanceJournalReadScopeHeaders),
            Arc::new(SocialService::new(
                p.authorizer.clone(),
                SocialConfiguration::new(HoldingId::new("h001").unwrap(), CompanyId::new("company").unwrap()),
                p.system.scenario.clock.clone(),
            )),
        );
        let router = social_router(vec![social_target(
            "acme.example.test".into(), "acme".into(), "https://acme.example.test".into(), Arc::new(backend),
        )]).unwrap();
        let cookie = format!("__Host-erpx-product={}", p.maker_token.expose());
        let call_body = |path: &str, key: &str, body: String| {
            let request = Request::builder().method("POST")
                .uri(format!("/api/v1/holdings/acme/feed/drafts{path}"))
                .header("host","acme.example.test")
                .header("origin","https://acme.example.test")
                .header("cookie",&cookie)
                .header("x-erpx-context-company","company")
                .header("x-erpx-context-assignment","finance-fixture-a")
                .header("x-erpx-context-assignment-version","3")
                .header("x-erpx-context-revision","7")
                .header("content-type","application/json")
                .header("idempotency-key",key)
                .body(Body::from(body)).unwrap();
            let router = router.clone();
            async move {
                let response = router.oneshot(request).await.unwrap();
                let status = response.status();
                let bytes = to_bytes(response.into_body(), 64 * 1024).await.unwrap();
                (status, serde_json::from_slice::<Value>(&bytes).unwrap())
            }
        };
        let call = |path: &str, key: &str, body: Value| call_body(path, key, body.to_string());
        let draft = json!({"body":"Purchased draft","audience":{"kind":"company"},"expectedVersion":1});
        let enforced = std::env::var("ERPX_APPS_PACKAGE_ENFORCEMENT").as_deref() == Ok("enforced");
        if enforced {
            let (status, body) = call("", "draft-purchase-missing", draft.clone()).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
            assert_eq!(body["error"]["code"], "PACKAGE_REQUIRED");
        }

        sqlx::raw_sql(
            r#"INSERT INTO company_package_grants(company_id,package_id,package_version,state,starts_at,version,reason,evidence,updated_at)
               VALUES('company','work',1,'active',0,1,'Draft fixture','Synthetic tests',0),
                     ('company','work-social',1,'active',0,1,'Draft fixture','Synthetic tests',0);
               INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
               SELECT 'draft-history-'||package_id,company_id,package_id,'fixture-a','draft-fixture',NULL,
                 jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                 'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),0
               FROM company_package_grants WHERE company_id='company' AND package_id IN ('work','work-social');
               INSERT INTO company_package_history_rights(company_id,package_id,package_version,source_event_id,source_image,source_grant_version,retained_at)
               VALUES('company','work',1,'draft-history-work','after',1,0),
                     ('company','work-social',1,'draft-history-work-social','after',1,0);"#
        ).execute(db).await.unwrap();
        let (status, saved) = call("", "draft-purchase-active", draft.clone()).await;
        assert_eq!(status, StatusCode::OK, "{saved}");
        let id = saved["data"]["id"].as_str().unwrap();
        let path = format!("/{id}/publish");
        let (status, published) = call(&path, "publish-purchase-active", json!({"version":1})).await;
        assert_eq!(status, StatusCode::OK, "{published}");

        let (status, path_draft) = call("", "draft-signed-path-create", json!({
            "body":"Path authority", "audience":{"kind":"branch","id":"original-draft-branch"}
        })).await;
        assert_eq!(status, StatusCode::OK, "{path_draft}");
        let path_id = path_draft["data"]["id"].as_str().unwrap();
        let before: Option<String> = sqlx::query_scalar("SELECT branch_id FROM social_post_drafts WHERE id=$1")
            .bind(path_id).fetch_one(db).await.unwrap();
        assert_eq!(before.as_deref(), Some("original-draft-branch"));
        let (status, updated) = call(&format!("/{path_id}"), "draft-signed-path-update", json!({
            "id":"spoofed-draft", "body":"Changed path authority",
            "audience":null, "branchId":"ignored-legacy-branch", "expectedVersion":1
        })).await;
        assert_eq!(status, StatusCode::OK, "{updated}");
        assert_eq!(updated["data"]["id"], path_id);
        assert_eq!(updated["data"]["version"], 2);
        let scope: (Option<String>, Option<String>) = sqlx::query_as(
            "SELECT branch_id,audience_kind FROM social_post_drafts WHERE id=$1",
        ).bind(path_id).fetch_one(db).await.unwrap();
        assert_eq!(scope, (None, None));

        if enforced {
            sqlx::raw_sql(
                r#"WITH previous AS MATERIALIZED (
                    SELECT jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                      'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence) image
                    FROM company_package_grants WHERE company_id='company' AND package_id='work-social'
                  ), changed AS (
                    UPDATE company_package_grants SET state='draining',version=2
                    WHERE company_id='company' AND package_id='work-social'
                    RETURNING *
                  )
                  INSERT INTO company_package_grant_events(id,company_id,package_id,actor_id,request_hash,before_json,after_json,created_at)
                  SELECT 'draft-history-draining',company_id,package_id,'fixture-a','draft-fixture-draining',previous.image,
                    jsonb_build_object('companyId',company_id,'packageId',package_id,'packageVersion',package_version,
                      'state',state,'startsAt',starts_at,'endsAt',ends_at,'version',version,'reason',reason,'evidence',evidence),1
                  FROM changed CROSS JOIN previous;"#
            ).execute(db).await.unwrap();
            let (status, body) = call("", "draft-purchase-draining", draft.clone()).await;
            assert_eq!(status, StatusCode::FORBIDDEN, "{body}");
            assert_eq!(body["error"]["code"], "PACKAGE_REQUIRED");
        }
        let (replay_status, replayed) = call(&path, "publish-purchase-active", json!({"version":1})).await;
        assert_eq!(replay_status, StatusCode::OK, "{replayed}");
        assert_eq!(replayed, published);
        let receipts: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE command_id IN ('draft-purchase-active','publish-purchase-active','draft-purchase-missing','draft-purchase-draining')"
        ).fetch_one(db).await.unwrap();
        assert_eq!(receipts, 2);

        let session: String = sqlx::query_scalar(
            "SELECT session_id FROM active_work_contexts WHERE assignment_id='finance-fixture-a'",
        ).fetch_one(db).await.unwrap();
        let legacy_saved_input = r#"{"body":"Legacy save","content":[{"type":"text","text":"Legacy save"}],"richContent":{"blocks":[{"doc":{"content":[{"content":[{"text":"Legacy save","type":"text"}],"type":"paragraph"}],"type":"doc"},"type":"text"}],"version":1},"audience":{"kind":"company"},"expectedVersion":1}"#;
        let legacy_saved_fingerprint = format!(
            r#"{{"actor":"fixture-a","assignment":"finance-fixture-a","role":"draft_purchase_fixture","authority":{{"sessionId":{},"revision":7,"assignmentVersion":3}},"company":"company","branch":null,"department":null,"operation":"social.draft.save","recordId":"post-draft-legacy-draft-save","input":{legacy_saved_input}}}"#,
            serde_json::to_string(&session).unwrap(),
        );
        sqlx::query(
            "INSERT INTO social_post_drafts(id,author_id,company_id,body,version,audience_kind,created_at,updated_at)
             VALUES('post-draft-legacy-draft-save','fixture-a','company','A later edit',2,'company',1,2)",
        ).execute(db).await.unwrap();
        sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,authority_json,created_at)
             VALUES('legacy-draft-save','social.draft.save','fixture-a',encode(sha256(convert_to($1,'UTF8')),'hex'),
                    'post-draft-legacy-draft-save',$2,$3,1)",
        ).bind(legacy_saved_fingerprint)
            .bind(json!({"id":"post-draft-legacy-draft-save","version":1}).to_string())
            .bind(json!({"companyId":"company","assignmentId":"finance-fixture-a","role":"draft_purchase_fixture",
                "sessionId":session,"revision":7,"assignmentVersion":3,"branchId":null,"departmentId":null}).to_string())
            .execute(db).await.unwrap();
        let raw = r#"{"audience":{"discard":true,"kind":"company"},"content":[{"text":"Legacy save","type":"text","drop":1}],"body":"Legacy save","richContent":{"blocks":[{"doc":{"content":[{"content":[{"text":"Legacy save","type":"text"}],"type":"paragraph"}],"type":"doc"},"type":"text"}],"version":1},"ignore":true}"#;
        let (status, replayed) = call_body("", "legacy-draft-save", raw.to_owned()).await;
        assert_eq!(status, StatusCode::OK, "{replayed}");
        assert_eq!(replayed, json!({"data":{"id":"post-draft-legacy-draft-save","version":1,"status":"draft"}}));
        let changed = raw.replace("Legacy save", "Changed body");
        let (status, conflict) = call_body("", "legacy-draft-save", changed).await;
        assert_eq!(status, StatusCode::CONFLICT, "{conflict}");
        assert_eq!(conflict["error"]["code"], "IDEMPOTENCY_CONFLICT");
        let (version, body): (i64, String) = sqlx::query_as(
            "SELECT version,body FROM social_post_drafts WHERE id='post-draft-legacy-draft-save'",
        ).fetch_one(db).await.unwrap();
        assert_eq!((version, body.as_str()), (2, "A later edit"));
        let effects: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM audit_events WHERE command_id='legacy-draft-save'),
                    (SELECT count(*) FROM outbox_events WHERE command_id='legacy-draft-save')",
        ).fetch_one(db).await.unwrap();
        assert_eq!(effects, (0, 0));

        let legacy_fingerprint = format!(
            r#"{{"actor":"fixture-a","assignment":"finance-fixture-a","role":"draft_purchase_fixture","authority":{{"sessionId":{},"revision":7,"assignmentVersion":3}},"company":"company","branch":null,"department":null,"operation":"social.post.publish","recordId":"post-legacy-draft","input":{{"id":"legacy-draft","version":1}}}}"#,
            serde_json::to_string(&session).unwrap(),
        );
        sqlx::raw_sql(
            "INSERT INTO social_posts(id,company_id,author_id,author_name,body,audience_kind,state,version,created_at,updated_at)
             VALUES('post-legacy-draft','company','fixture-a','Fixture','Legacy draft publication','company','published',1,1,1);
             INSERT INTO social_post_drafts(id,author_id,company_id,body,version,published_post_id,audience_kind,created_at,updated_at)
             VALUES('legacy-draft','fixture-a','company','Legacy draft publication',2,'post-legacy-draft','company',1,1);"
        ).execute(db).await.unwrap();
        sqlx::query(
            "INSERT INTO command_receipts(command_id,operation,actor_id,request_hash,record_id,result_json,authority_json,created_at)
             VALUES('legacy-publish-key','social.post.publish','fixture-a',encode(sha256(convert_to($1,'UTF8')),'hex'),
                    'post-legacy-draft',$2,$3,1)",
        ).bind(legacy_fingerprint)
            .bind(json!({"id":"post-legacy-draft","version":1}).to_string())
            .bind(json!({"companyId":"company","assignmentId":"finance-fixture-a","role":"draft_purchase_fixture",
                "sessionId":session,"revision":7,"assignmentVersion":3,"branchId":null,"departmentId":null}).to_string())
            .execute(db).await.unwrap();

        let legacy_path = "/legacy-draft/publish";
        let expected = json!({"data":{"id":"post-legacy-draft","version":1,"status":"published"}});
        for key in ["legacy-publish-key", "legacy-fresh-retry"] {
            let (status, body) = call(legacy_path, key, json!({"version":1})).await;
            assert_eq!(status, StatusCode::OK, "{body}");
            assert_eq!(body, expected);
        }
        for (key, version) in [("legacy-publish-key", 2), ("draft-purchase-active", 1)] {
            let (status, body) = call(legacy_path, key, json!({"version":version})).await;
            assert_eq!(status, StatusCode::CONFLICT, "{body}");
            assert_eq!(body["error"]["code"], "IDEMPOTENCY_CONFLICT");
        }
        let (version, updated_at): (i64, i64) = sqlx::query_as(
            "SELECT version,updated_at FROM social_post_drafts WHERE id='legacy-draft'",
        ).fetch_one(db).await.unwrap();
        assert_eq!((version, updated_at), (2, 1));
        let receipt_count: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM command_receipts WHERE record_id='post-legacy-draft' OR command_id='legacy-fresh-retry'",
        ).fetch_one(db).await.unwrap();
        assert_eq!(receipt_count, 1);
        let effects: (i64, i64) = sqlx::query_as(
            "SELECT (SELECT count(*) FROM audit_events WHERE record_id='post-legacy-draft'),
                    (SELECT count(*) FROM outbox_events WHERE aggregate_id='post-legacy-draft')",
        ).fetch_one(db).await.unwrap();
        assert_eq!(effects, (0, 0));
        sqlx::query("UPDATE social_posts SET state='archived' WHERE id='post-legacy-draft'")
            .execute(db).await.unwrap();
        let (status, _) = call(legacy_path, "legacy-hidden-retry", json!({"version":1})).await;
        assert!(matches!(status, StatusCode::FORBIDDEN | StatusCode::NOT_FOUND));
    }).await;
}
#[tokio::test]
async fn workspace_query_route_fails_closed_unconfigured_and_without_workspace_grants() {
    account::with_system(|system| async move {
        let central = account::login(&system, "a@example.test", None).await;
        let issued = account::child(&system, &central, account::ACME).await;
        let tenant = &system.holdings[0];
        sqlx::query("INSERT INTO hr_people(id,user_id,company_id,legal_name,country_code,status,created_by,created_at,updated_at)VALUES('workspace-query-tenant','fixture-a','company','WorkspaceQueryTenantMarker','TH','active','fixture',0,0)")
            .execute(tenant.raw())
            .await
            .unwrap();
        let seeded: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM hr_people WHERE id='workspace-query-tenant' AND company_id='company'",
        )
        .fetch_one(tenant.raw())
        .await
        .unwrap();
        assert_eq!(seeded, 1);
        let query = |cookie: Option<String>| {
            let mut request = Request::builder()
                .method("POST")
                .uri("/api/v1/holdings/acme/workspace/query")
                .header("host", "acme.example.test")
                .header("origin", "https://acme.example.test")
                .header("content-type", "application/json");
            if let Some(cookie) = cookie {
                request = request.header("cookie", cookie);
            }
            request
                .body(Body::from(
                    serde_json::json!({"target":{"app":"ops","module":"people","recordType":"person"},"fields":["id","legalName"],"limit":10})
                        .to_string(),
                ))
                .unwrap()
        };
        let holding_cookie = format!("__Host-erpx-product={}", issued.token.expose());
        let mut doc = document(&system).await;
        doc["financeJournalReads"] = serde_json::json!([{"holdingId":"h001","companyId":"company"}]);
        let assemble = |doc: &serde_json::Value| {
            let config = DevelopmentApiConfiguration::parse(&doc.to_string()).unwrap();
            let clock = system.scenario.clock.clone();
            async move {
                assemble_development_api(config, clock, Arc::new(SystemAuthenticationSecrets))
                    .await
                    .unwrap()
            }
        };
        let runtime = assemble(&doc).await;
        assert_eq!(
            runtime
                .router()
                .oneshot(query(Some(holding_cookie.clone())))
                .await
                .unwrap()
                .status(),
            StatusCode::NOT_FOUND
        );
        runtime.close().await;
        doc["supplementaryMenuExtensionFields"] = serde_json::json!([{"holdingId":"h001","companyId":"company","extensionFields":["shift.note"]}]);
        doc["workspaceQueryBindings"] = serde_json::json!([{"holdingId":"h001","companyId":"company","workspaceId":"workspace-query-test","bindings":[{"app":"ops","module":"people","recordType":"person","menuId":"people-directory"}]}]);
        let runtime = assemble(&doc).await;
        assert_eq!(
            runtime
                .router()
                .oneshot(query(Some(holding_cookie.clone())))
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        runtime.close().await;
        doc["supplementaryMenuExtensionFields"] = serde_json::json!([{"holdingId":"h001","companyId":"company","extensionFields":["shift.note"]}]);
        let runtime = assemble(&doc).await;
        let denied = runtime
            .router()
            .oneshot(query(Some(holding_cookie.clone())))
            .await
            .unwrap();
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);
        let denied_body = to_bytes(denied.into_body(), 32768).await.unwrap();
        let denied_text = String::from_utf8_lossy(&denied_body);
        assert!(
            !denied_text.contains("WorkspaceQueryTenantMarker"),
            "{denied_text}"
        );
        assert!(!denied_text.contains("workspace-query-tenant"), "{denied_text}");
        let denied_json: serde_json::Value = serde_json::from_slice(&denied_body).unwrap();
        assert!(denied_json.get("rows").is_none());
        assert!(denied_json.get("cells").is_none());
        let anonymous = runtime
            .router()
            .oneshot(query(None))
            .await
            .unwrap()
            .status();
        assert_ne!(anonymous, StatusCode::OK);
        assert_ne!(anonymous, StatusCode::NOT_FOUND);
        runtime.close().await;
    })
    .await;
}
#[tokio::test]
async fn workspace_submission_route_fails_closed_unconfigured_forged_and_without_rights() {
    finance_facts::account::with_system(|system| async move {
        use erpx_agent_server::public::workspace_revision::WorkspaceDocument;
        async fn submission_count(
            tenant: &erpx_platform_runtime_server::public::postgres::DatabasePool,
        ) -> i64 {
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM erpx_menu_form_submissions")
                .fetch_one(tenant.raw())
                .await
                .unwrap()
        }
        let prepared = finance_facts::setup(system).await;
        let system = &prepared.system;
        let tenant = &system.holdings[0];
        assert_eq!(submission_count(tenant).await, 0);
        let path = "/api/v1/holdings/acme/workspaces/workspace-submission-test/forms/form-shift/submissions";
        let submit = |company: &str, assignment: &str, key: &str, cookie: Option<String>| {
            let mut request = Request::builder()
                .method("POST")
                .uri(path)
                .header("host", "acme.example.test")
                .header("origin", "https://acme.example.test")
                .header("content-type", "application/json")
                .header("x-erpx-context-company", company)
                .header("x-erpx-context-assignment", assignment)
                .header("x-erpx-context-revision", "7")
                .header("x-erpx-context-assignment-version", "3")
                .header("idempotency-key", key);
            if let Some(cookie) = cookie {
                request = request.header("cookie", cookie);
            }
            request
                .body(Body::from(
                    serde_json::json!({"expectedMenuVersion":1,"expectedDocumentVersion":1,"values":{"note":"negative-proof"}})
                        .to_string(),
                ))
                .unwrap()
        };
        let holding_cookie = format!("__Host-erpx-product={}", prepared.maker_token.expose());
        let mut doc = fixture::document(&system.control, &system.holdings).await;
        doc["financeJournalReads"] = serde_json::json!([{"holdingId":"h001","companyId":"company"}]);
        let assemble = |doc: &serde_json::Value| {
            let config = DevelopmentApiConfiguration::parse(&doc.to_string()).unwrap();
            let clock = system.scenario.clock.clone();
            async move {
                assemble_development_api(config, clock, Arc::new(SystemAuthenticationSecrets))
                    .await
                    .unwrap()
            }
        };
        let runtime = assemble(&doc).await;
        assert_eq!(
            runtime
                .router()
                .oneshot(submit(
                    "company",
                    "finance-fixture-a",
                    "ws-submission-unregistered-01",
                    Some(holding_cookie.clone()),
                ))
                .await
                .unwrap()
                .status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(submission_count(tenant).await, 0);
        runtime.close().await;
        doc["supplementaryMenuExtensionFields"] = serde_json::json!([{"holdingId":"h001","companyId":"company","extensionFields":["shift.note"]}]);
        doc["workspaceSubmissionTargets"] = serde_json::json!([{"holdingId":"h001","companyId":"company"}]);
        let runtime = assemble(&doc).await;
        assert_eq!(
            runtime
                .router()
                .oneshot(submit(
                    "forged-company",
                    "finance-fixture-a",
                    "ws-submission-forged-company-01",
                    Some(holding_cookie.clone()),
                ))
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        let forged_actor = runtime
            .router()
            .oneshot(submit(
                "company",
                "finance-fixture-b",
                "ws-submission-forged-actor-01",
                Some(holding_cookie.clone()),
            ))
            .await
            .unwrap()
            .status();
        assert!(
            matches!(forged_actor, StatusCode::FORBIDDEN | StatusCode::CONFLICT),
            "{forged_actor}"
        );
        assert_eq!(
            runtime
                .router()
                .oneshot(submit(
                    "company",
                    "finance-fixture-a",
                    "ws-submission-missing-rights-01",
                    Some(holding_cookie.clone()),
                ))
                .await
                .unwrap()
                .status(),
            StatusCode::FORBIDDEN
        );
        sqlx::raw_sql("INSERT INTO iam_role_revisions(company_id,role_id,revision,permissions_json,grantable_json,scopes_json,created_by,created_at)VALUES('*','custom_finance_review',2,'[\"finance.read\",\"finance.write\",\"finance.approve\",\"module.finance.read\",\"workspace.submission.write\"]','[]','[\"holding\",\"branch\",\"department\"]','fixture',0);UPDATE iam_roles SET published_revision=2 WHERE company_id='*' AND id='custom_finance_review'")
            .execute(tenant.raw()).await.unwrap();
        sqlx::query("INSERT INTO iam_members(company_id,user_id,principal_id,person_id,status,login_policy,version)VALUES('company','fixture-a','local:fixture-a',NULL,'active','local',1)")
            .execute(tenant.raw()).await.unwrap();
        let menu_definition = serde_json::json!({"id":"menu-shift-note","companyId":"company","title":"Shift note","version":1,"state":"published","storage":{"collection":"ext_shift_notes"},"fields":[{"name":"note","label":"Note","kind":"text","required":false,"extensionField":"shift.note"}]});
        sqlx::query("INSERT INTO supplementary_menu_published(company_id,menu_id,version,state,definition_json,created_at,updated_at)VALUES('company','menu-shift-note',1,'published',$1::jsonb,1700000000,1700000000)")
            .bind(menu_definition.to_string()).execute(tenant.raw()).await.unwrap();
        let document_json = serde_json::json!({"id":"workspace-submission-test","companyId":"company","title":"Shift workspace","version":1,"state":"published","menuId":"menu-shift-note","pages":[{"id":"page-main","title":"Main","route":"ext/shift-record","children":[{"id":"node-main","component":"section","children":[{"id":"form-shift","component":"menu_form","children":[{"id":"node-note","component":"menu_field_value","field":"note","label":"Note","props":{"show_empty":false}}]}]}]}]});
        let content_hash = WorkspaceDocument::parse(&document_json).unwrap().content_hash();
        sqlx::query("INSERT INTO workspace_document_revisions(company_id,workspace_id,menu_id,version,state,content_hash,document_json,created_by,created_at)VALUES('company','workspace-submission-test','menu-shift-note',1,'published',$1,$2::jsonb,'fixture-a',1700000000)")
            .bind(&content_hash).bind(document_json.to_string()).execute(tenant.raw()).await.unwrap();
        sqlx::query("INSERT INTO workspace_document_active(company_id,workspace_id,menu_id,version,pointer_version,created_at,updated_at)VALUES('company','workspace-submission-test','menu-shift-note',1,1,1700000000,1700000000)")
            .execute(tenant.raw()).await.unwrap();
        let mut forged_user_request = submit(
            "company",
            "finance-fixture-a",
            "ws-submission-forged-user-receipt-01",
            Some(holding_cookie.clone()),
        );
        forged_user_request
            .headers_mut()
            .insert("x-erpx-context-user", "fixture-b".parse().unwrap());
        let forged_user = runtime.router().oneshot(forged_user_request).await.unwrap();
        assert_eq!(forged_user.status(), StatusCode::FORBIDDEN);
        let forged_user_body = to_bytes(forged_user.into_body(), 32768).await.unwrap();
        let forged_user_json: serde_json::Value =
            serde_json::from_slice(&forged_user_body).unwrap();
        assert_eq!(
            forged_user_json["error"]["code"],
            "WORKSPACE_SUBMISSION_ACTOR_FORBIDDEN"
        );
        let mut unsupported_request = submit(
            "company",
            "finance-fixture-a",
            "ws-submission-unsupported-version-01",
            Some(holding_cookie.clone()),
        );
        unsupported_request
            .headers_mut()
            .insert("x-erpx-receipt-version", "3".parse().unwrap());
        let unsupported = runtime.router().oneshot(unsupported_request).await.unwrap();
        assert_eq!(unsupported.status(), StatusCode::UNPROCESSABLE_ENTITY);
        let unsupported_body = to_bytes(unsupported.into_body(), 32768).await.unwrap();
        let unsupported_json: serde_json::Value =
            serde_json::from_slice(&unsupported_body).unwrap();
        assert_eq!(
            unsupported_json["error"]["code"],
            "WORKSPACE_SUBMISSION_HTTP_INVALID"
        );
        assert_eq!(submission_count(tenant).await, 0);
        assert_eq!(
            runtime
                .router()
                .oneshot(submit(
                    "company",
                    "finance-fixture-a",
                    "ws-submission-anonymous-01",
                    None,
                ))
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(submission_count(tenant).await, 0);
        let authorized = runtime
            .router()
            .oneshot(submit(
                "company",
                "finance-fixture-a",
                "ws-submission-authorized-01",
                Some(holding_cookie.clone()),
            ))
            .await
            .unwrap();
        assert_eq!(authorized.status(), StatusCode::CREATED);
        let authorized_body = to_bytes(authorized.into_body(), 32768).await.unwrap();
        let authorized_json: serde_json::Value =
            serde_json::from_slice(&authorized_body).unwrap();
        assert_eq!(
            authorized_json["data"]["workspaceId"],
            "workspace-submission-test"
        );
        assert_eq!(authorized_json["data"]["formId"], "form-shift");
        assert_eq!(authorized_json["data"]["companyId"], "company");
        assert_eq!(submission_count(tenant).await, 1);
        runtime.close().await;
    })
    .await;
}
